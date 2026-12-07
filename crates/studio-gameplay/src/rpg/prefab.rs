//! Data-driven entity prefabs and world spawner definitions.

use crate::rpg::npc_fsm::FsmConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Visual representation used when spawning a [`PrefabDef`] in Horizon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrefabVisual {
    McEntity { kind: String },
    Actor { skin: String },
    BbModel { path: String },
}

impl Default for PrefabVisual {
    fn default() -> Self {
        Self::McEntity {
            kind: "minecraft:zombie".to_string(),
        }
    }
}

impl PrefabVisual {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::McEntity { .. } => "Minecraft Entity",
            Self::Actor { .. } => "Studio Actor",
            Self::BbModel { .. } => "Blockbench Model",
        }
    }
}

/// Reusable RPG entity blueprint combining visuals, stats, AI, loot, dialogue, and events.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrefabDef {
    pub id: String,
    pub display_name: String,
    pub visual: PrefabVisual,
    pub stats: BTreeMap<String, f64>,
    pub fsm: Option<FsmConfig>,
    pub loot_table: Option<String>,
    pub dialogue: Option<String>,
    pub on_interact_event: Option<String>,
    pub on_death_event: Option<String>,
    pub respawn_s: Option<f32>,
}

/// Placed world spawner that populates instances of a [`PrefabDef`] on session start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpawnerDef {
    pub id: String,
    pub prefab: String,
    pub pos: [f32; 3],
    pub count: u32,
    pub radius: f32,
}

impl Default for SpawnerDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            prefab: String::new(),
            pos: [0.0, 64.0, 0.0],
            count: 1,
            radius: 4.0,
        }
    }
}
