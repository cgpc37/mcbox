//! Data-driven RPG & Adventure core: stats, status effects, items, inventories, deterministic
//! loot tables, shops, multi-stage quests, enemy/NPC FSM AI, prefabs, spawners, runtime session,
//! and atomic save slots.

pub mod items;
pub mod npc_fsm;
pub mod prefab;
pub mod quests;
pub mod save_game;
pub mod session;
pub mod stats;

pub use items::{Inventory, ItemDef, ItemStack, ItemUse, LootEntry, LootTable, ShopDef, ShopError, ShopOffer};
pub use npc_fsm::{FsmAgent, FsmConfig, FsmOutput, FsmPerception, FsmState};
pub use prefab::{PrefabDef, PrefabVisual, SpawnerDef};
pub use quests::{
    HudQuestLine, ObjectiveDef, ObjectiveKind, QuestDef, QuestOutcome, QuestProgress, QuestSignal,
    QuestStage, QuestStatus, QuestTracker, Reward,
};
pub use save_game::{SAVE_SLOT_VERSION, SaveSlot, list_slots, read_slot, save_path, write_slot};
pub use session::{
    PrefabInstance, RPG_EXTENSION_KEY, RpgCommand, RpgOutcome, RpgProject, RpgSession,
    RpgSessionSnapshot,
};
pub use stats::{
    ActiveEffect, LevelCurve, StatBlock, StatChange, StatDef, StatDelta, StatHud, StatModifier,
    StatusEffectDef,
};
