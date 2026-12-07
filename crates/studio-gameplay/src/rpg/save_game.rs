//! Atomic JSON save-slot persistence under `<world>/studio/saves/slot_{n}.json`.

use crate::rpg::session::RpgSessionSnapshot;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Current schema version stored in [`SaveSlot::version`].
pub const SAVE_SLOT_VERSION: u32 = 1;

/// Complete player save slot capturing position, scene, typed blackboard vars, and RPG runtime state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveSlot {
    pub version: u32,
    pub slot: u8,
    pub label: String,
    pub saved_unix_s: u64,
    pub scene_id: String,
    pub player_pos: [f32; 3],
    pub player_yaw: f32,
    pub blackboard: BTreeMap<String, serde_json::Value>,
    pub rpg: RpgSessionSnapshot,
}

impl Default for SaveSlot {
    fn default() -> Self {
        Self {
            version: SAVE_SLOT_VERSION,
            slot: 0,
            label: String::new(),
            saved_unix_s: 0,
            scene_id: String::new(),
            player_pos: [0.0, 64.0, 0.0],
            player_yaw: 0.0,
            blackboard: BTreeMap::new(),
            rpg: RpgSessionSnapshot::default(),
        }
    }
}

/// Returns `<world_studio_dir>/saves/slot_{slot}.json`.
pub fn save_path(world_studio_dir: &Path, slot: u8) -> PathBuf {
    world_studio_dir
        .join("saves")
        .join(format!("slot_{slot}.json"))
}

/// Atomically writes `save` to `path` via a sibling `.tmp` file + rename.
pub fn write_slot(path: &Path, save: &SaveSlot) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_vec_pretty(save)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    let tmp_name = format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("slot"),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    fs::write(&tmp_path, &json)?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        // Fallback if destination replacement needed cleanup on an unusual filesystem
        if path.exists() {
            let _ = fs::remove_file(path);
            fs::rename(&tmp_path, path)?;
        } else {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    }
    Ok(())
}

/// Reads and deserializes a [`SaveSlot`] JSON file from `path`.
pub fn read_slot(path: &Path) -> io::Result<SaveSlot> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Lists all valid `slot_*.json` save slots under `<world_studio_dir>/saves`, sorted by `slot`.
pub fn list_slots(world_studio_dir: &Path) -> io::Result<Vec<SaveSlot>> {
    let saves_dir = world_studio_dir.join("saves");
    if !saves_dir.exists() {
        return Ok(Vec::new());
    }
    let mut slots = Vec::new();
    for entry in fs::read_dir(&saves_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !(name.starts_with("slot_") && name.ends_with(".json")) {
            continue;
        }
        if let Ok(slot) = read_slot(&path) {
            slots.push(slot);
        }
    }
    slots.sort_by_key(|s| s.slot);
    Ok(slots)
}
