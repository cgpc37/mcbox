//! Real Horizon Minecraft 26.3 "World = Project" data model, serializable to/from
//! `Sequence.extensions["world_projects"]`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default Minecraft Superflat layer preset string (classic plains flat world).
pub const DEFAULT_SUPERFLAT_PRESET: &str =
    "minecraft:bedrock,2*minecraft:dirt,minecraft:grass_block;minecraft:plains";

/// One-click curated Studio Showcase World Project presets surfaced in the World Projects panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShowcasePreset {
    AnimationSandbox,
    NarrativeAdventure,
    SideScroller2D,
    MinecraftSurfer,
    DoomcraftFps,
    RiverfrontFishing,
    EmeraldValeRpg,
    MinecraftDungeons,
    MinecraftSurvivors,
    BlockSims,
    WheelieSkyBalance,
    CaveFallShort,
    ForestHorror,
}

impl ShowcasePreset {
    /// All showcase presets in UI card display order.
    pub const ALL: [ShowcasePreset; 13] = [
        ShowcasePreset::WheelieSkyBalance,
        ShowcasePreset::BlockSims,
        ShowcasePreset::MinecraftSurvivors,
        ShowcasePreset::ForestHorror,
        ShowcasePreset::AnimationSandbox,
        ShowcasePreset::NarrativeAdventure,
        ShowcasePreset::SideScroller2D,
        ShowcasePreset::MinecraftSurfer,
        ShowcasePreset::DoomcraftFps,
        ShowcasePreset::RiverfrontFishing,
        ShowcasePreset::EmeraldValeRpg,
        ShowcasePreset::MinecraftDungeons,
        ShowcasePreset::CaveFallShort,
    ];

    /// Stable machine-readable identifier for CLI flags, scripts, and save metadata.
    pub fn id(self) -> &'static str {
        match self {
            ShowcasePreset::AnimationSandbox => "animation_sandbox",
            ShowcasePreset::NarrativeAdventure => "narrative_adventure",
            ShowcasePreset::SideScroller2D => "sidescroller_2d",
            ShowcasePreset::MinecraftSurfer => "minecraft_surfer",
            ShowcasePreset::DoomcraftFps => "doomcraft_fps",
            ShowcasePreset::RiverfrontFishing => "riverfront_fishing",
            ShowcasePreset::EmeraldValeRpg => "emerald_vale_rpg",
            ShowcasePreset::MinecraftDungeons => "minecraft_dungeons",
            ShowcasePreset::MinecraftSurvivors => "mcbox_survivors",
            ShowcasePreset::BlockSims => "blocksims_suburban",
            ShowcasePreset::WheelieSkyBalance => "wheelie_sky_balance",
            ShowcasePreset::CaveFallShort => "cave_fall_short",
            ShowcasePreset::ForestHorror => "pine_hollow_horror",
        }
    }

    /// Human-friendly card title.
    pub fn label(self) -> &'static str {
        match self {
            ShowcasePreset::AnimationSandbox => "Animation Sandbox",
            ShowcasePreset::NarrativeAdventure => "Narrative Adventure",
            ShowcasePreset::SideScroller2D => "Emerald Kingdom 2D",
            ShowcasePreset::MinecraftSurfer => "Minecraft Surfer",
            ShowcasePreset::DoomcraftFps => "DOOMCRAFT: Deep Dark",
            ShowcasePreset::RiverfrontFishing => "Riverfront Fishing",
            ShowcasePreset::EmeraldValeRpg => "Emerald Vale RPG",
            ShowcasePreset::MinecraftDungeons => "Minecraft Dungeons — Creeper Woods",
            ShowcasePreset::MinecraftSurvivors => "MCBOX Survivors (Overworld Horde)",
            ShowcasePreset::BlockSims => "BlockSims — Suburban Life",
            ShowcasePreset::WheelieSkyBalance => "MCBOX Wheelie — Sky Balance",
            ShowcasePreset::CaveFallShort => "The Sign in the Dark (Animation)",
            ShowcasePreset::ForestHorror => "Pine Hollow (1st-Person Horror)",
        }
    }

    /// Concise feature summary shown under the card title.
    pub fn subtitle(self) -> &'static str {
        match self {
            ShowcasePreset::AnimationSandbox => {
                "Flat stage • 3-point Dynamic Lights • 2 Animated Actors"
            }
            ShowcasePreset::NarrativeAdventure => {
                "Built Shrine • Branching Dialogues • Triggers & Choices"
            }
            ShowcasePreset::SideScroller2D => {
                "2D Orthographic Mario-Style Level • ? Lucky Blocks • Real Mobs • Retro CRT"
            }
            ShowcasePreset::MinecraftSurfer => {
                "Infinite 3-Lane Runner • Warden Chaser • Custom Menu"
            }
            ShowcasePreset::DoomcraftFps => {
                "Classic DOOM E1M1 • 4 Weapons • Zombies, Creepers & Warden Boss"
            }
            ShowcasePreset::RiverfrontFishing => {
                "Boat Intro • Over-Shoulder 3P • Stardew Fishing Bar & Catch Showcase"
            }
            ShowcasePreset::EmeraldValeRpg => {
                "Data-Driven Quests • Villager/Trader NPCs • Shop, Loot & Crypt"
            }
            ShowcasePreset::MinecraftDungeons => {
                "Isometric ARPG • 3-Hit Combo, Dodge Roll, Artifacts, Loot & Redstone Golem Boss"
            }
            ShowcasePreset::MinecraftSurvivors => {
                "Cave-Free Overworld • 10 Auto-Weapons, Wind Charge Mace Air-Slams, 3-Card Level-Up, Chests & Warden Champions"
            }
            ShowcasePreset::BlockSims => {
                "2-Story Suburban Home • Free Isometric Camera • Cutaway Walls, Radial Pie Menu, 6 Needs & Plumbob"
            }
            ShowcasePreset::WheelieSkyBalance => {
                "Sky-High Wheel Balance • 90° Curved Bridges, Rotating Turntable Discs, Swinging Oak Pendulums & Finish Bunting"
            }
            ShowcasePreset::CaveFallShort => {
                "4-shot cinematic Steve animation: sad-face sign zoom, breaking trap floor & slow-motion dark cave spotlight fall."
            }
            ShowcasePreset::ForestHorror => {
                "2-Story Forest House & Attic • Blockbench Car/Boxes/Glitch Entity • First-Person Carry & Jumpscare"
            }
        }
    }

    /// Short category badge label.
    pub fn badge(self) -> &'static str {
        match self {
            ShowcasePreset::AnimationSandbox => "Cinema",
            ShowcasePreset::NarrativeAdventure => "Story",
            ShowcasePreset::SideScroller2D => "2D Mario",
            ShowcasePreset::MinecraftSurfer => "Arcade",
            ShowcasePreset::DoomcraftFps => "FPS",
            ShowcasePreset::RiverfrontFishing => "Cozy",
            ShowcasePreset::EmeraldValeRpg => "RPG",
            ShowcasePreset::MinecraftDungeons => "ARPG",
            ShowcasePreset::MinecraftSurvivors => "Survivors",
            ShowcasePreset::BlockSims => "Life Sim",
            ShowcasePreset::WheelieSkyBalance => "Physics",
            ShowcasePreset::CaveFallShort => "Cinema",
            ShowcasePreset::ForestHorror => "Horror",
        }
    }

    /// Deterministic Horizon `saves/<folder>` name for this showcase preset.
    pub fn folder_name(self) -> &'static str {
        match self {
            ShowcasePreset::AnimationSandbox => "showcase_animation_sandbox",
            ShowcasePreset::NarrativeAdventure => "showcase_narrative_adventure",
            ShowcasePreset::SideScroller2D => "sidescroller_2d",
            ShowcasePreset::MinecraftSurfer => "showcase_minecraft_surfer",
            ShowcasePreset::DoomcraftFps => "showcase_doomcraft_fps",
            ShowcasePreset::RiverfrontFishing => "showcase_riverfront_fishing",
            ShowcasePreset::EmeraldValeRpg => "emerald_vale_rpg",
            ShowcasePreset::MinecraftDungeons => "minecraft_dungeons",
            ShowcasePreset::MinecraftSurvivors => "mcbox_survivors",
            ShowcasePreset::BlockSims => "blocksims_suburban",
            ShowcasePreset::WheelieSkyBalance => "wheelie_sky_balance",
            ShowcasePreset::CaveFallShort => "cave_fall_short",
            ShowcasePreset::ForestHorror => "pine_hollow_horror",
        }
    }
}

/// Selector enum for the 5 authentic Horizon world project templates in the creation UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(tag = "type")]
pub enum WorldTemplateKind {
    #[default]
    VanillaOverworld,
    Superflat,
    EmptyVoid,
    FloatingIslands,
    McaImport,
}

impl WorldTemplateKind {
    /// All 5 templates in UI card display order.
    pub const ALL: [WorldTemplateKind; 5] = [
        WorldTemplateKind::VanillaOverworld,
        WorldTemplateKind::Superflat,
        WorldTemplateKind::EmptyVoid,
        WorldTemplateKind::FloatingIslands,
        WorldTemplateKind::McaImport,
    ];

    /// Human-friendly card title.
    pub fn label(self) -> &'static str {
        match self {
            WorldTemplateKind::VanillaOverworld => "Vanilla Overworld",
            WorldTemplateKind::Superflat => "Superflat",
            WorldTemplateKind::EmptyVoid => "Empty Void",
            WorldTemplateKind::FloatingIslands => "Floating Islands",
            WorldTemplateKind::McaImport => "Import .mca Save",
        }
    }

    /// Short badge label.
    pub fn badge(self) -> &'static str {
        match self {
            WorldTemplateKind::VanillaOverworld => "Overworld",
            WorldTemplateKind::Superflat => "Superflat",
            WorldTemplateKind::EmptyVoid => "Void",
            WorldTemplateKind::FloatingIslands => "Islands",
            WorldTemplateKind::McaImport => "MCA",
        }
    }

    /// Concise template description for the creator panel.
    pub fn description(self) -> &'static str {
        match self {
            WorldTemplateKind::VanillaOverworld => {
                "Full authentic Minecraft 26.3 Overworld generated natively by Horizon."
            }
            WorldTemplateKind::Superflat => {
                "Level Superflat world with customizable strata preset and biome."
            }
            WorldTemplateKind::EmptyVoid => {
                "Clean empty void dimension with an optional starter platform at Y=64."
            }
            WorldTemplateKind::FloatingIslands => {
                "Floating islands noise world or a single sky-island stamped in the void."
            }
            WorldTemplateKind::McaImport => {
                "Import an existing Minecraft save directory or .mca region world."
            }
        }
    }
}

/// Authentic Horizon Minecraft 26.3 World Project template configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum WorldTemplate {
    VanillaOverworld { seed: i64, structures: bool },
    Superflat {
        seed: i64,
        preset: String,
        structures: bool,
    },
    EmptyVoid { seed: i64, starter_platform: bool },
    FloatingIslands {
        seed: i64,
        single_island_in_void: bool,
    },
    McaImport { path: PathBuf },
}

impl Default for WorldTemplate {
    fn default() -> Self {
        Self::VanillaOverworld {
            seed: 42,
            structures: true,
        }
    }
}

impl WorldTemplate {
    /// Returns the template family kind.
    pub fn kind(&self) -> WorldTemplateKind {
        match self {
            WorldTemplate::VanillaOverworld { .. } => WorldTemplateKind::VanillaOverworld,
            WorldTemplate::Superflat { .. } => WorldTemplateKind::Superflat,
            WorldTemplate::EmptyVoid { .. } => WorldTemplateKind::EmptyVoid,
            WorldTemplate::FloatingIslands { .. } => WorldTemplateKind::FloatingIslands,
            WorldTemplate::McaImport { .. } => WorldTemplateKind::McaImport,
        }
    }

    /// Short badge label suitable for the World Projects list UI.
    pub fn badge(&self) -> &'static str {
        self.kind().badge()
    }

    /// Returns the configured seed when applicable.
    pub fn seed(&self) -> Option<i64> {
        match self {
            WorldTemplate::VanillaOverworld { seed, .. }
            | WorldTemplate::Superflat { seed, .. }
            | WorldTemplate::EmptyVoid { seed, .. }
            | WorldTemplate::FloatingIslands { seed, .. } => Some(*seed),
            WorldTemplate::McaImport { .. } => None,
        }
    }

    /// Secondary subtitle describing this template.
    pub fn subtitle(&self) -> String {
        match self {
            WorldTemplate::VanillaOverworld { seed, structures } => {
                if *structures {
                    format!("Overworld • seed {seed}")
                } else {
                    format!("Overworld (no structures) • seed {seed}")
                }
            }
            WorldTemplate::Superflat { seed, .. } => format!("Superflat • seed {seed}"),
            WorldTemplate::EmptyVoid {
                starter_platform, ..
            } => {
                if *starter_platform {
                    "Empty Void • starter platform".into()
                } else {
                    "Empty Void • blank".into()
                }
            }
            WorldTemplate::FloatingIslands {
                seed,
                single_island_in_void,
            } => {
                if *single_island_in_void {
                    format!("Single Sky Island • seed {seed}")
                } else {
                    format!("Floating Islands • seed {seed}")
                }
            }
            WorldTemplate::McaImport { path } => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
        }
    }
}

/// Sanitizes a human-facing project title into a filesystem-safe Horizon `saves/<folder>` name.
pub fn sanitize_folder_name(display_name: &str) -> String {
    let mut out = String::with_capacity(display_name.len());
    let mut prev_sep = false;
    for ch in display_name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if (ch == ' ' || ch == '-' || ch == '_') && !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "studio_world".to_owned()
    } else {
        out
    }
}

/// A real Horizon Minecraft 26.3 save folder paired with optional co-located `studio/` data.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldProject {
    pub id: String,
    pub folder_name: String,
    pub display_name: String,
    pub template: WorldTemplate,
    pub creative: bool,
    pub freeze_time_and_weather: bool,
    pub has_studio_dir: bool,
}

impl Default for WorldProject {
    fn default() -> Self {
        Self {
            id: "new_world".into(),
            folder_name: "new_world".into(),
            display_name: "New World".into(),
            template: WorldTemplate::default(),
            creative: true,
            freeze_time_and_weather: true,
            has_studio_dir: true,
        }
    }
}

impl WorldProject {
    /// Creates a new [`WorldProject`] deriving a clean folder name and ID from `display_name`.
    pub fn new(display_name: impl Into<String>, template: WorldTemplate) -> Self {
        let display_name = display_name.into();
        let trimmed = display_name.trim();
        let clean_name = if trimmed.is_empty() {
            "New Studio World".to_owned()
        } else {
            trimmed.to_owned()
        };
        let folder = sanitize_folder_name(&clean_name);
        Self {
            id: folder.clone(),
            folder_name: folder,
            display_name: clean_name,
            template,
            creative: true,
            freeze_time_and_weather: true,
            has_studio_dir: true,
        }
    }
}

/// Manages the workspace's discovered & created Horizon world projects and the active index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WorldProjectManager {
    pub projects: Vec<WorldProject>,
    pub active: usize,
}

impl WorldProjectManager {
    /// Key under `Sequence.extensions` where [`WorldProjectManager`] is persisted.
    pub const EXTENSION_KEY: &'static str = "world_projects";

    /// Returns the currently active [`WorldProject`], if any.
    pub fn active_project(&self) -> Option<&WorldProject> {
        self.projects.get(self.active)
    }

    /// Returns a mutable reference to the currently active [`WorldProject`], if any.
    pub fn active_project_mut(&mut self) -> Option<&mut WorldProject> {
        self.projects.get_mut(self.active)
    }

    /// Synchronizes the project list from Horizon's on-disk `saves/` scan while preserving
    /// the currently active project selection (by `id` or `folder_name`) when still present.
    pub fn sync_from_disk_list(&mut self, disk_projects: Vec<WorldProject>) {
        let active_id = self.active_project().map(|p| p.id.clone());
        let active_folder = self.active_project().map(|p| p.folder_name.clone());

        self.projects = disk_projects;

        if self.projects.is_empty() {
            self.active = 0;
            return;
        }

        if let Some(target_id) = active_id
            && let Some(idx) = self.projects.iter().position(|p| p.id == target_id)
        {
            self.active = idx;
            return;
        }
        if let Some(target_folder) = active_folder
            && let Some(idx) = self
                .projects
                .iter()
                .position(|p| p.folder_name == target_folder)
        {
            self.active = idx;
            return;
        }

        if self.active >= self.projects.len() {
            self.active = self.projects.len() - 1;
        }
    }

    /// Selects a project by index when in bounds.
    pub fn select(&mut self, index: usize) -> bool {
        if index < self.projects.len() {
            self.active = index;
            true
        } else {
            false
        }
    }

    /// Selects a project by its unique `id` (or `folder_name`).
    pub fn select_by_id(&mut self, id: &str) -> bool {
        if let Some(idx) = self
            .projects
            .iter()
            .position(|p| p.id == id || p.folder_name == id)
        {
            self.active = idx;
            true
        } else {
            false
        }
    }

    /// Adds a new project or updates an existing entry with the same `id`, returning its index.
    pub fn add_or_update(&mut self, project: WorldProject) -> usize {
        if let Some(idx) = self.projects.iter().position(|p| p.id == project.id) {
            self.projects[idx] = project;
            idx
        } else {
            self.projects.push(project);
            self.projects.len() - 1
        }
    }

    /// Serializes this `WorldProjectManager` into a `serde_json::Value` for
    /// `Sequence.extensions["world_projects"]`.
    pub fn to_extension_value(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::to_value(self)
    }

    /// Deserializes a `WorldProjectManager` from `Sequence.extensions["world_projects"]`,
    /// clamping `active` safely.
    pub fn from_extension_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        let mut mgr: Self = serde_json::from_value(value.clone())?;
        if mgr.projects.is_empty() {
            mgr.active = 0;
        } else if mgr.active >= mgr.projects.len() {
            mgr.active = mgr.projects.len() - 1;
        }
        Ok(mgr)
    }
}
