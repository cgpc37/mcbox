//! In-process Horizon `mod_api::Hooks` bridge for MC Rust Studio V4–V8.
//!
//! Captures real Minecraft 26.3 server/client events from the authoritative `horizon-client`
//! integrated server and client loop and queues them lock-safely for the main Studio render loop
//! to dispatch into `studio-logic` (`GraphRuntime` / `SignalBus`), `studio-scripting` (Rhai),
//! and `studio-gameplay` (`BehaviorRegistry` / `RpgSession`).
//!
//! Subscribed hooks (all strictly read-only, returning `Flow::Continue` / `None` / `()`):
//! - `break_block` → [`LogicEvent::BlockBroken`]
//! - `entity_place` → [`LogicEvent::BlockPlaced`]
//! - `entity_interact` (server + main hand) → [`LogicEvent::EntityInteracted`]
//! - `living_damage_post` (server) → [`LogicEvent::EntityDamaged`]
//! - `living_death` (server) → [`LogicEvent::EntityDied`]
//! - `living_heal` (server side of `LoopContext`) → [`LogicEvent::Custom`] (`"entity.healed"`)
//! - `right_click_item` (server + main hand) → [`LogicEvent::ItemUsed`]
//! - `right_click_block` (server + main hand) → [`LogicEvent::Custom`] (`"block.used"`)
//! - `attack_entity` (server) → [`LogicEvent::Custom`] (`"player.attack"`)
//! - `item_toss` (server) → [`LogicEvent::Custom`] (`"item.dropped"`)
//! - `item_picked_up_post` + `item_picked_up_partial` (server, mutually exclusive per pickup) →
//!   [`LogicEvent::ItemPickedUp`]
//! - `player_respawned` (server) → [`LogicEvent::PlayerRespawned`]
//! - `input_key` (client, `KeyAction::Press`, debounced & gated by [`WatchedKeys`]) →
//!   [`LogicEvent::KeyPressed`]
//!
//! Zero WASM runtime required; strictly read-only capture inside hooks so singleplayer
//! `Game::held_out` invariants are never violated.

use mod_api::{
    AttackEntityEvent, BreakBlockEvent, ClientHost, EntityInteractEvent, EntityPlaceEvent, Flow,
    Hand, Hooks, HostSide, InputKeyEvent, InteractionResult, ItemPickedUpPartialEvent,
    ItemPickedUpPostEvent, ItemTossEvent, KeyAction, LevelDimension, LevelRandomHost,
    LivingDamagePostEvent, LivingDeathEvent, LivingHealEvent, LoopContext, LoopSide,
    PlayerRespawnedEvent, RightClickBlockEvent, RightClickItemEvent, ServerHost, TriState,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use studio_gameplay::EngineOverrides;
use studio_logic::event_bus::names as signal_names;
use studio_logic::{LogicEvent, Value};

/// Lock-free bitflags describing which vanilla Minecraft 26.3 interactions/GUIs are suppressed
/// while Play Mode is active. Updated every frame from [`EngineOverrides`] on the UI thread and
/// read on Horizon's integrated server & client threads with zero lock contention.
pub mod restriction_bits {
    pub const ACTIVE_IN_PLAY: u32 = 1 << 0;
    pub const BLOCK_VILLAGER_TRADING: u32 = 1 << 1;
    pub const BLOCK_CONTAINERS: u32 = 1 << 2;
    pub const BLOCK_ENTITY_INTERACT: u32 = 1 << 3;
    pub const BLOCK_ITEM_DROP: u32 = 1 << 4;
    pub const BLOCK_BREAK: u32 = 1 << 5;
    pub const BLOCK_PLACE: u32 = 1 << 6;
}

static GLOBAL_RESTRICTION_BITS: AtomicU32 = AtomicU32::new(0);

/// Returns `true` if `entity_kind` is a Minecraft trader mob whose native right-click opens
/// the vanilla Villager trading screen.
pub fn is_villager_trader_entity(entity_kind: &str) -> bool {
    let bare = entity_kind.strip_prefix("minecraft:").unwrap_or(entity_kind);
    matches!(bare, "villager" | "wandering_trader")
}

/// Returns `true` if `block_id` is a vanilla container, workstation, or GUI-opening block
/// (chest, barrel, crafting table, furnace, anvil, enchanting table, lectern, bed, etc.).
pub fn is_vanilla_container_block(block_id: &str) -> bool {
    let bare = block_id
        .strip_prefix("minecraft:")
        .unwrap_or(block_id)
        .split('[')
        .next()
        .unwrap_or(block_id);
    matches!(
        bare,
        "chest"
            | "trapped_chest"
            | "ender_chest"
            | "barrel"
            | "crafting_table"
            | "crafter"
            | "furnace"
            | "blast_furnace"
            | "smoker"
            | "anvil"
            | "chipped_anvil"
            | "damaged_anvil"
            | "enchanting_table"
            | "brewing_stand"
            | "grindstone"
            | "loom"
            | "smithing_table"
            | "stonecutter"
            | "cartography_table"
            | "beacon"
            | "hopper"
            | "dropper"
            | "dispenser"
            | "lectern"
            | "jukebox"
            | "chiseled_bookshelf"
            | "decorated_pot"
            | "shulker_box"
    ) || bare.ends_with("_shulker_box")
        || bare.ends_with("_bed")
        || bare.ends_with("_shelf")
}

/// Encodes active Play Mode restrictions from [`EngineOverrides`] into a bitmask for [`StudioHooks`].
pub fn encode_restriction_bits(in_play: bool, ov: &EngineOverrides) -> u32 {
    if !in_play {
        return 0;
    }
    let mut bits = restriction_bits::ACTIVE_IN_PLAY;
    if ov.villager_trading_blocked() {
        bits |= restriction_bits::BLOCK_VILLAGER_TRADING;
    }
    if ov.vanilla_containers_blocked() {
        bits |= restriction_bits::BLOCK_CONTAINERS;
    }
    if ov.vanilla_entity_interact_blocked() {
        bits |= restriction_bits::BLOCK_ENTITY_INTERACT;
    }
    if ov.item_drop_blocked() {
        bits |= restriction_bits::BLOCK_ITEM_DROP;
    }
    if ov.block_breaking_blocked() {
        bits |= restriction_bits::BLOCK_BREAK;
    }
    if ov.block_placing_blocked() {
        bits |= restriction_bits::BLOCK_PLACE;
    }
    bits
}

/// Maximum number of queued Horizon events buffered between Studio render frames.
pub const MAX_EVENT_QUEUE_LEN: usize = 512;

/// Default client key-press debounce cooldown in milliseconds.
pub const DEFAULT_KEY_DEBOUNCE_MS: u64 = 120;

/// Queued hook event captured from Horizon together with its optional authoritative entity ID.
#[derive(Clone, Debug)]
pub struct CapturedHookEvent {
    pub event: LogicEvent,
    pub entity_id: Option<u32>,
}

/// Thread-safe queue bridging Horizon's `"Server thread"` / client hooks to the Studio render thread.
pub type StudioEventQueue = Arc<Mutex<Vec<CapturedHookEvent>>>;

/// Thread-safe allow-list of key names watched by `input_key` (e.g. `"k"`, `"space"`, `"key.keyboard.k"`).
pub type WatchedKeys = Arc<Mutex<BTreeSet<String>>>;

static GLOBAL_WATCHED_KEYS: OnceLock<WatchedKeys> = OnceLock::new();

/// Creates an empty shared event queue.
pub fn new_event_queue() -> StudioEventQueue {
    Arc::new(Mutex::new(Vec::new()))
}

/// Drains all pending real-Minecraft events accumulated since the last Studio frame.
pub fn drain_events(queue: &StudioEventQueue) -> Vec<CapturedHookEvent> {
    let mut guard = queue
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::take(&mut *guard)
}

/// Normalizes a Minecraft / GLFW key name into a lowercase short token
/// (e.g. `"key.keyboard.K"` → `"k"`, `"  Space "` → `"space"`).
pub fn normalize_key_name(key: &str) -> String {
    let trimmed = key.trim();
    let stripped = if trimmed.len() >= 13 && trimmed[..13].eq_ignore_ascii_case("key.keyboard.") {
        &trimmed[13..]
    } else {
        trimmed
    };
    stripped.to_ascii_lowercase()
}

/// Checks whether a client key event matches any entry in `watched`, returning the matched key token.
pub fn match_watched_key(
    watched: &BTreeSet<String>,
    key: &str,
    layout_key: Option<&str>,
) -> Option<String> {
    if watched.is_empty() {
        return None;
    }
    let norm_physical = normalize_key_name(key);
    let norm_layout = layout_key.map(normalize_key_name);

    for candidate in watched {
        let norm_candidate = normalize_key_name(candidate);
        if norm_candidate.is_empty() {
            continue;
        }
        if candidate == key
            || norm_candidate == norm_physical
            || layout_key.is_some_and(|lk| candidate == lk)
            || norm_layout.as_deref() == Some(norm_candidate.as_str())
        {
            return Some(norm_candidate);
        }
    }
    None
}

/// Pure per-key cooldown debouncer preventing rapid key bounce spam from `input_key`.
#[derive(Clone, Debug)]
pub struct KeyDebouncer {
    cooldown: Duration,
    last_fired: BTreeMap<String, Instant>,
}

impl KeyDebouncer {
    /// Creates a debouncer with the given per-key minimum interval.
    pub fn new(cooldown: Duration) -> Self {
        Self {
            cooldown,
            last_fired: BTreeMap::new(),
        }
    }

    /// Returns `true` and records `now` if `key` has not fired within `self.cooldown`.
    pub fn should_emit_at(&mut self, key: &str, now: Instant) -> bool {
        let norm = normalize_key_name(key);
        if norm.is_empty() {
            return false;
        }
        if let Some(&prev) = self.last_fired.get(&norm)
            && now.saturating_duration_since(prev) < self.cooldown
        {
            return false;
        }
        self.last_fired.insert(norm, now);
        true
    }

    /// Returns `true` if `key` is allowed to emit right now.
    pub fn should_emit(&mut self, key: &str) -> bool {
        self.should_emit_at(key, Instant::now())
    }
}

impl Default for KeyDebouncer {
    fn default() -> Self {
        Self::new(Duration::from_millis(DEFAULT_KEY_DEBOUNCE_MS))
    }
}

/// In-process `mod_api::Hooks` listener registered under mod id `"mc_rust_studio"`.
pub struct StudioHooks {
    events: StudioEventQueue,
    watched_keys: WatchedKeys,
    key_debouncer: Mutex<KeyDebouncer>,
}

impl StudioHooks {
    /// Creates a [`StudioHooks`] instance bound to `events` and the shared [`WatchedKeys`] registry.
    pub fn new(events: StudioEventQueue) -> Self {
        Self {
            events,
            watched_keys: Self::shared_watched_keys(),
            key_debouncer: Mutex::new(KeyDebouncer::default()),
        }
    }

    /// Returns the process-wide shared [`WatchedKeys`] allow-list used by default.
    pub fn shared_watched_keys() -> WatchedKeys {
        Arc::clone(GLOBAL_WATCHED_KEYS.get_or_init(|| Arc::new(Mutex::new(BTreeSet::new()))))
    }

    /// Replaces the process-wide [`WatchedKeys`] allow-list read by `input_key`.
    ///
    /// Called by the host/editor whenever the active graph's `OnKeyPressed` nodes change.
    #[allow(dead_code)]
    pub fn set_watched_keys(keys: impl IntoIterator<Item = String>) {
        let shared = Self::shared_watched_keys();
        let mut guard = shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.clear();
        for key in keys {
            let norm = normalize_key_name(&key);
            if !norm.is_empty() {
                guard.insert(norm);
            }
        }
    }

    /// Updates the lock-free Play Mode vanilla restriction policy read by [`StudioHooks`].
    pub fn set_restriction_policy(in_play: bool, overrides: &EngineOverrides) {
        GLOBAL_RESTRICTION_BITS.store(encode_restriction_bits(in_play, overrides), Ordering::Relaxed);
    }

    /// Reads the current Play Mode restriction bitmask.
    fn restriction_bits() -> u32 {
        GLOBAL_RESTRICTION_BITS.load(Ordering::Relaxed)
    }

    /// Replaces this instance's [`WatchedKeys`] handle (useful for isolated tests or custom wiring).
    #[allow(dead_code)]
    pub fn with_watched_keys(mut self, watched_keys: WatchedKeys) -> Self {
        self.watched_keys = watched_keys;
        self
    }

    /// Returns a cloned handle to this instance's [`WatchedKeys`] allow-list.
    #[allow(dead_code)]
    pub fn watched_keys(&self) -> WatchedKeys {
        Arc::clone(&self.watched_keys)
    }

    fn push(&self, event: LogicEvent) {
        self.push_with_entity(event, None);
    }

    fn push_with_entity(&self, event: LogicEvent, entity_id: Option<u32>) {
        let mut guard = self
            .events
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Bound queue growth if the UI is paused or suspended.
        if guard.len() < MAX_EVENT_QUEUE_LEN {
            guard.push(CapturedHookEvent { event, entity_id });
        }
    }

    fn emit_item_pickup(&self, original: &mod_api::ItemStack, remaining: &Option<mod_api::ItemStack>) {
        let left = remaining.as_ref().map_or(0, mod_api::ItemStack::count);
        let picked = original.count().saturating_sub(left);
        if picked == 0 {
            return;
        }
        let item = mod_api::__private::item_key_id(original.item())
            .unwrap_or("minecraft:air")
            .to_owned();
        self.push(LogicEvent::ItemPickedUp {
            item,
            count: picked,
        });
    }
}

fn vanilla_dimension_name(dim: LevelDimension) -> Option<&'static str> {
    match dim {
        LevelDimension::Overworld => Some("minecraft:overworld"),
        LevelDimension::Nether => Some("minecraft:the_nether"),
        LevelDimension::End => Some("minecraft:the_end"),
        LevelDimension::Custom(_) => None,
    }
}

#[mod_api::__subscriptions]
impl Hooks for StudioHooks {
    fn break_block(&self, _host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let bits = Self::restriction_bits();
        if (bits & restriction_bits::ACTIVE_IN_PLAY) != 0
            && (bits & restriction_bits::BLOCK_BREAK) != 0
        {
            return Flow::Cancel;
        }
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
        let bits = Self::restriction_bits();
        if (bits & restriction_bits::ACTIVE_IN_PLAY) != 0
            && (bits & restriction_bits::BLOCK_PLACE) != 0
        {
            return Flow::Cancel;
        }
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
        // Fire once per right-click (Server side + Main hand) to avoid duplicate events,
        // even when the vanilla GUI/trade screen is cancelled below so custom Studio
        // Dialogues & RPG Shops still respond immediately to right-clicking the NPC!
        if let HostSide::Server(server) = host
            && event.hand == Hand::Main
        {
            let entity_id = u32::try_from(event.entity).ok();
            let custom_name = entity_id
                .and_then(|id| server.entity(id))
                .and_then(|ent| ent.name(server))
                .unwrap_or_default();
            self.push_with_entity(
                LogicEvent::EntityInteracted {
                    entity: event.kind.to_owned(),
                    custom_name,
                },
                entity_id,
            );
        }
        let bits = Self::restriction_bits();
        if (bits & restriction_bits::ACTIVE_IN_PLAY) != 0 {
            let block_all = (bits & restriction_bits::BLOCK_ENTITY_INTERACT) != 0;
            let block_trade = (bits & restriction_bits::BLOCK_VILLAGER_TRADING) != 0
                && is_villager_trader_entity(event.kind);
            if block_all || block_trade {
                return Some(InteractionResult::Consume);
            }
        }
        None
    }

    fn living_damage_post(
        &self,
        _level: &mut dyn LevelRandomHost,
        event: &mut LivingDamagePostEvent<'_>,
    ) {
        let entity_id = u32::try_from(event.entity).ok();
        self.push_with_entity(
            LogicEvent::EntityDamaged {
                entity: event.kind.to_owned(),
                amount: event.container.health_damage(),
                cause: event.source.damage_type.to_owned(),
            },
            entity_id,
        );
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        let killer = u32::try_from(event.source.causing)
            .ok()
            .filter(|&id| id > 0)
            .and_then(|id| host.entity(id))
            .and_then(|ent| {
                ent.name(host).or_else(|| {
                    ent.kind(host)
                        .and_then(mod_api::__private::entity_type_key_id)
                })
            })
            .unwrap_or_else(|| event.source.damage_type.to_owned());

        let entity_name = host
            .entity(event.entity)
            .and_then(|ent| ent.name(host))
            .unwrap_or_else(|| event.kind.to_owned());

        self.push_with_entity(
            LogicEvent::EntityDied {
                entity: entity_name,
                killer,
            },
            Some(event.entity),
        );
        Flow::Continue
    }

    fn living_heal(&self, context: &dyn LoopContext, event: &mut LivingHealEvent) -> Flow {
        if context.side() == LoopSide::Server && event.amount > 0.0 {
            let mut payload = BTreeMap::new();
            payload.insert(
                "entity_id".to_owned(),
                Value::Number(f64::from(event.entity)),
            );
            payload.insert("amount".to_owned(), Value::Number(f64::from(event.amount)));
            self.push(LogicEvent::Custom {
                name: signal_names::ENTITY_HEALED.to_owned(),
                payload,
            });
        }
        Flow::Continue
    }

    fn right_click_item(
        &self,
        host: HostSide<'_>,
        event: &mut RightClickItemEvent<'_>,
    ) -> Flow {
        // Server side + Main hand dedupe to avoid firing twice per right-click.
        if matches!(host, HostSide::Server(_)) && event.click.hand == Hand::Main {
            let item = mod_api::__private::item_key_id(event.click.stack.item())
                .unwrap_or("minecraft:air")
                .to_owned();
            self.push(LogicEvent::ItemUsed { item });
        }
        Flow::Continue
    }

    fn right_click_block(
        &self,
        host: HostSide<'_>,
        event: &mut RightClickBlockEvent<'_>,
    ) -> Flow {
        let mut clicked_block_id: Option<String> = None;
        if let HostSide::Server(server) = host {
            if let Some(dim) = vanilla_dimension_name(event.click.dimension)
                && let Some(level) = server.level(dim)
                && let Some(block_key) = level.block(server, event.click.pos)
                && let Some(block_id) = mod_api::__private::block_key_id(block_key)
            {
                clicked_block_id = Some(block_id.to_owned());
            }

            if event.click.hand == Hand::Main {
                let mut payload = BTreeMap::new();
                let pos = event.click.pos;
                payload.insert("x".to_owned(), Value::Number(f64::from(pos[0])));
                payload.insert("y".to_owned(), Value::Number(f64::from(pos[1])));
                payload.insert("z".to_owned(), Value::Number(f64::from(pos[2])));

                if let Some(block_id) = &clicked_block_id {
                    payload.insert("block".to_owned(), Value::Text(block_id.clone()));
                }
                if let Some(stack) = event.click.stack
                    && let Some(item_id) = mod_api::__private::item_key_id(stack.item())
                {
                    payload.insert("item".to_owned(), Value::Text(item_id.to_owned()));
                }

                self.push(LogicEvent::Custom {
                    name: signal_names::BLOCK_USED.to_owned(),
                    payload,
                });
            }
        }

        let bits = Self::restriction_bits();
        if (bits & restriction_bits::ACTIVE_IN_PLAY) != 0
            && (bits & restriction_bits::BLOCK_CONTAINERS) != 0
            && clicked_block_id
                .as_deref()
                .is_some_and(is_vanilla_container_block)
        {
            *event.use_block = TriState::False;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn attack_entity(&self, _host: &mut dyn ServerHost, event: &mut AttackEntityEvent<'_>) -> Flow {
        let mut payload = BTreeMap::new();
        payload.insert("entity".to_owned(), Value::Entity(event.kind.to_owned()));
        payload.insert(
            "entity_id".to_owned(),
            Value::Number(f64::from(event.entity)),
        );
        payload.insert("x".to_owned(), Value::Number(event.pos[0]));
        payload.insert("y".to_owned(), Value::Number(event.pos[1]));
        payload.insert("z".to_owned(), Value::Number(event.pos[2]));
        self.push_with_entity(
            LogicEvent::Custom {
                name: signal_names::PLAYER_ATTACK.to_owned(),
                payload,
            },
            u32::try_from(event.entity).ok(),
        );
        Flow::Continue
    }

    fn item_toss(&self, host: &mut dyn ServerHost, event: &mut ItemTossEvent) -> Flow {
        let bits = Self::restriction_bits();
        if (bits & restriction_bits::ACTIVE_IN_PLAY) != 0
            && (bits & restriction_bits::BLOCK_ITEM_DROP) != 0
        {
            return Flow::Cancel;
        }
        let mut payload = BTreeMap::new();
        if let Some(stack) = event.item.stack(host) {
            let item = mod_api::__private::item_key_id(stack.item())
                .unwrap_or("minecraft:air")
                .to_owned();
            payload.insert("item".to_owned(), Value::Text(item));
            payload.insert("count".to_owned(), Value::Number(f64::from(stack.count())));
        }
        self.push(LogicEvent::Custom {
            name: signal_names::ITEM_DROPPED.to_owned(),
            payload,
        });
        Flow::Continue
    }

    fn item_picked_up_post(
        &self,
        _host: &mut dyn ServerHost,
        event: &mut ItemPickedUpPostEvent<'_>,
    ) {
        self.emit_item_pickup(event.original, event.remaining);
    }

    fn item_picked_up_partial(
        &self,
        _host: &mut dyn ServerHost,
        event: &mut ItemPickedUpPartialEvent<'_>,
    ) {
        self.emit_item_pickup(event.original, event.remaining);
    }

    fn player_respawned(
        &self,
        _host: &mut dyn ServerHost,
        _event: &mut PlayerRespawnedEvent<'_>,
    ) {
        self.push(LogicEvent::PlayerRespawned);
    }

    fn input_key(&self, _host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        if event.action != KeyAction::Press {
            return;
        }
        let matched = {
            let guard = self
                .watched_keys
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match_watched_key(&guard, event.key, event.layout_key)
        };
        let Some(key_token) = matched else {
            return;
        };
        let allow = {
            let mut debouncer = self
                .key_debouncer
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            debouncer.should_emit(&key_token)
        };
        if allow {
            self.push(LogicEvent::KeyPressed { key: key_token });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_debouncer_enforces_cooldown_and_normalizes_names() {
        let mut debouncer = KeyDebouncer::new(Duration::from_millis(100));
        let t0 = Instant::now();
        assert!(debouncer.should_emit_at("key.keyboard.K", t0));
        assert!(!debouncer.should_emit_at("k", t0 + Duration::from_millis(50)));
        assert!(debouncer.should_emit_at("K", t0 + Duration::from_millis(120)));
        // Independent key is unaffected by "k"'s cooldown.
        assert!(debouncer.should_emit_at("space", t0 + Duration::from_millis(125)));
    }

    #[test]
    fn match_watched_key_matches_short_and_minecraft_names() {
        let watched: BTreeSet<String> = ["k".to_owned(), "space".to_owned()].into_iter().collect();
        assert_eq!(
            match_watched_key(&watched, "key.keyboard.k", None).as_deref(),
            Some("k")
        );
        assert_eq!(
            match_watched_key(&watched, "key.keyboard.unknown", Some("key.keyboard.space"))
                .as_deref(),
            Some("space")
        );
        assert_eq!(match_watched_key(&watched, "key.keyboard.w", None), None);
    }

    #[test]
    fn vanilla_restriction_helpers_classify_traders_and_containers() {
        assert!(is_villager_trader_entity("minecraft:villager"));
        assert!(is_villager_trader_entity("wandering_trader"));
        assert!(!is_villager_trader_entity("minecraft:zombie"));

        assert!(is_vanilla_container_block("minecraft:chest"));
        assert!(is_vanilla_container_block("minecraft:barrel[facing=up]"));
        assert!(is_vanilla_container_block("minecraft:crafting_table"));
        assert!(is_vanilla_container_block("minecraft:red_bed"));
        assert!(is_vanilla_container_block("minecraft:blue_shulker_box"));
        assert!(!is_vanilla_container_block("minecraft:grass_block"));
        assert!(!is_vanilla_container_block("minecraft:gold_block"));

        let mut ov = EngineOverrides::vanilla_1to1();
        assert_eq!(encode_restriction_bits(false, &ov), 0);
        assert_eq!(
            encode_restriction_bits(true, &ov),
            restriction_bits::ACTIVE_IN_PLAY
        );

        ov.allow_villager_trading = false;
        ov.allow_vanilla_containers = false;
        let bits = encode_restriction_bits(true, &ov);
        assert_ne!(bits & restriction_bits::BLOCK_VILLAGER_TRADING, 0);
        assert_ne!(bits & restriction_bits::BLOCK_CONTAINERS, 0);
        assert_eq!(bits & restriction_bits::BLOCK_BREAK, 0);
    }
}
