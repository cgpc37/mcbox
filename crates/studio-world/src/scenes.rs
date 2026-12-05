//! Scene & World management for MC Rust Studio, serializable to/from
//! `Sequence.extensions["scenes"]`.

use crate::procgen::WorldGenParams;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The backing world source for a Studio scene.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", content = "value")]
pub enum SceneKind {
    #[default]
    CourtyardStudio,
    FlatCanvas,
    McaSave(PathBuf),
    Procedural(WorldGenParams),
}

impl SceneKind {
    /// Short badge label suitable for the Scenes list UI.
    pub fn badge(&self) -> &'static str {
        match self {
            SceneKind::CourtyardStudio => "Courtyard",
            SceneKind::FlatCanvas => "Flat",
            SceneKind::McaSave(_) => "MCA",
            SceneKind::Procedural(_) => "Procgen",
        }
    }

    /// Secondary subtitle describing this scene kind.
    pub fn subtitle(&self) -> String {
        match self {
            SceneKind::CourtyardStudio => "Built-in 3x3 courtyard set".into(),
            SceneKind::FlatCanvas => "Level creative grass canvas".into(),
            SceneKind::McaSave(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            SceneKind::Procedural(params) => {
                format!("{} • seed {}", params.preset.label(), params.seed)
            }
        }
    }
}

/// Named scene entry managed by [`SceneManager`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneDescriptor {
    pub name: String,
    pub kind: SceneKind,
}

impl Default for SceneDescriptor {
    fn default() -> Self {
        Self {
            name: "Studio Courtyard".into(),
            kind: SceneKind::CourtyardStudio,
        }
    }
}

impl SceneDescriptor {
    pub fn new(name: impl Into<String>, kind: SceneKind) -> Self {
        Self {
            name: name.into(),
            kind,
        }
    }
}

/// Manages the project's collection of scenes and the currently active scene index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneManager {
    pub scenes: Vec<SceneDescriptor>,
    pub active: usize,
}

impl Default for SceneManager {
    fn default() -> Self {
        Self {
            scenes: vec![SceneDescriptor::default()],
            active: 0,
        }
    }
}

impl SceneManager {
    /// Key under `Sequence.extensions` where [`SceneManager`] is persisted.
    pub const EXTENSION_KEY: &'static str = "scenes";

    /// Returns the currently active [`SceneDescriptor`], if any.
    pub fn active_scene(&self) -> Option<&SceneDescriptor> {
        self.scenes.get(self.active)
    }

    /// Appends a new scene and returns its index.
    pub fn add_scene(&mut self, descriptor: SceneDescriptor) -> usize {
        self.scenes.push(descriptor);
        self.scenes.len() - 1
    }

    /// Switches the active scene index if `index` is valid.
    pub fn select(&mut self, index: usize) -> bool {
        if index < self.scenes.len() {
            self.active = index;
            true
        } else {
            false
        }
    }

    /// Renames the scene at `index` when `new_name` is non-empty after trimming.
    pub fn rename(&mut self, index: usize, new_name: impl Into<String>) -> bool {
        let trimmed = new_name.into().trim().to_owned();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(scene) = self.scenes.get_mut(index) {
            scene.name = trimmed;
            true
        } else {
            false
        }
    }

    /// Removes the scene at `index`, keeping `active` in bounds.
    pub fn remove(&mut self, index: usize) -> Option<SceneDescriptor> {
        if index >= self.scenes.len() {
            return None;
        }
        let removed = self.scenes.remove(index);
        if self.scenes.is_empty() {
            self.active = 0;
        } else if self.active >= self.scenes.len() {
            self.active = self.scenes.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
        Some(removed)
    }

    /// Serializes this `SceneManager` into a `serde_json::Value` for `Sequence.extensions["scenes"]`.
    pub fn to_extension_value(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::to_value(self)
    }

    /// Deserializes a `SceneManager` from `Sequence.extensions["scenes"]`, clamping `active` safely.
    pub fn from_extension_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        let mut mgr: Self = serde_json::from_value(value.clone())?;
        if mgr.scenes.is_empty() {
            mgr.active = 0;
        } else if mgr.active >= mgr.scenes.len() {
            mgr.active = mgr.scenes.len() - 1;
        }
        Ok(mgr)
    }
}
