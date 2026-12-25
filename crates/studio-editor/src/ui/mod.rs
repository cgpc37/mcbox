//! Modular Horizon-Native Multi-Viewport Docking Studio UI (`egui 0.38` + `egui_dock 0.23`).
//!
//! Submodules:
//! - [`theme`] — cohesive dark charcoal theme (`#5BC236` accent, 8px grid, 6px corners)
//! - [`workspace`] — Blender-style workspaces (`Build`, `Animate`, `Logic`, `UI`, `Game`, `Playtest`)
//! - [`toolbar`] — top bar with workspace tabs, Multi-Viewport layout switcher, Pause/Tick, `.mcpr` record & Play
//! - [`viewport`] + [`viewport_overlays`] — multi-viewport panes, per-pane camera bar, tool rail, hotbar, axis gizmo & Studio custom overlays
//! - [`dope_sheet`], [`pose_library`], [`camera_inspector`], [`graph_editor`] — animation workbench
//! - [`outliner`], [`inspector`], [`block_palette`], [`scripting_panel`], [`placeholders`]

pub mod ai_chat_panel;
pub mod audio_browser;
pub mod block_palette;
pub mod camera_inspector;
pub mod clip_studio;
pub mod command_palette;
pub mod dope_sheet;
pub mod graph_editor;
pub mod inspector;
pub mod mod_overlays;
pub mod outliner;
pub mod phase2_snap;
pub mod placeholders;
pub mod pose_library;
pub mod schematic_studio;
pub mod schematics_panel;
pub mod scripting_panel;
pub mod theme;
pub mod toolbar;
pub mod viewport;
pub mod viewport_overlays;
pub mod workbench;
pub mod world_hub;
pub mod workspace;

pub use crate::entity_library::{
    EntityLibraryCategory, EntityLibraryEntry, EntityLibraryState, EntitySpawnKind,
};
pub use audio_browser::{AudioBrowserTab, AudioBrowserUiState, AudioPickerTarget};
pub use clip_studio::{AnimStageState, AnimateStageMode, ClipScopeFilter};
pub use dope_sheet::{DopeKeyRef, DopeSheetState, DopeTrackId, KeyClipboard, TimelineMarker};
pub use phase2_snap::{
    AutoSnapPreview, AutoSnapState, AutoSnapTargetKind, CatalogItemEntry,
    DEFAULT_ITEM_ORBIT_PITCH, DEFAULT_ITEM_ORBIT_YAW, DEFAULT_SCHEMATIC_ORBIT_PITCH,
    DEFAULT_SCHEMATIC_ORBIT_YAW, DEFAULT_SCHEMATIC_ZOOM, ItemPreviewState, PaintingVariantEntry,
    SceneItemProp, SchematicPreviewState, WallDecorKind, WorkbenchDragPayload,
    actor_slot_to_protocol_ordinal, apply_auto_snap_drop, default_item_catalog,
    default_painting_variants, equip_item_to_selected, equipment_slot_label_from_ordinal,
    equipment_slot_ordinal_for_item, horizontal_facing_from_normal, normalize_item_id,
    pretty_item_display_name, resolve_auto_snap_target, resolve_wall_decor_block_state,
    schematic_preview_key, schematic_thumb_key, surface_name_from_normal,
};
pub use pose_library::{PoseLibrary, PosePreset};
pub use schematic_studio::{
    BlueprintLayerMode, DEFAULT_STUDIO_DISTANCE, DEFAULT_STUDIO_FOV_DEG, DEFAULT_STUDIO_PITCH,
    DEFAULT_STUDIO_YAW, MaterialsScope, SchematicStudioState, SchematicStudioTool, StageWireBox,
};
pub use theme::apply_theme;
pub use viewport_overlays::{AxisView, axis_snap_yaw_pitch, draw_block_icon, snap_camera_to_axis};
pub use workbench::{UiOutcome, WorkbenchCategory, WorkbenchState};
pub use workspace::Workspace;

use crate::audio_waveform::{AudioDecodeState, AudioWaveform, McSoundCatalogEntry};
use crate::camera::{
    EditorCamera, ViewportOverlays, director_view_proj, minecraft_player_view_proj,
    ortho_view_proj,
};
use crate::edit_history::EditHistory;
use crate::gizmo::{GizmoAxis, GizmoInteraction, GizmoMode, SnapStep};
use crate::play_mode::{RecordedClip, ReplaySample};
use crate::play_session::PlaySessionSnapshot;
use crate::runtime_bridge;
use crate::selection::SelectionSet;
use crate::voxel_edit::{
    ExtrudeMode, VoxelEditTool, VoxelEditorState, VoxelHit, box_fill_cells, compute_brush_cells,
    compute_wall_line_cells, expand_with_mirror,
};
use egui::{Key, Margin, Rect};
use egui_dock::{DockArea, DockState, TabStyle, TabViewer};
use glam::{IVec3, Mat4, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;
use studio_cinematics::{
    AspectRatioGuide, CinematicsState, LightKind, ParticleKind, PostFxPreset, SceneLight,
    kelvin_to_rgb,
};
use studio_gameplay::{
    BEHAVIORS_EXTENSION_KEY, BehaviorAction, BehaviorRegistry, BehaviorsPanelState,
    CameraOverrideMode, CollectibleItem, DUNGEONS_EXTENSION_KEY, DoomFpsEngine, DungeonsConfig,
    DungeonsEngine, DungeonsMinimapCorner, ENGINE_OVERRIDES_EXTENSION_KEY, EngineOverrides,
    ExperienceUiConfig, FishingEngine, GameDataPanelState, GameEvent, GameRules, HorrorEngine,
    HudOverrideMode,
    InteractKey, InteractionKind, NPC_WORLD_EXTENSION_KEY, NpcWorldState, PhysicsConfig,
    PhysicsSimWorld, PlayGamemode, PlayerControllerMode, RULES_EXTENSION_KEY, RpgProject,
    RpgSession, SIDESCROLLER_EXTENSION_KEY, SIMS_EXTENSION_KEY, SURVIVORS_EXTENSION_KEY,
    SideScrollerConfig, SideScrollerEngine, SimsConfig, SimsEngine, SimsSoundEvent,
    SimsTextureAtlas, SpeechBubbleState, SurferEngine, SurvivorSoundEvent, SurvivorsConfig,
    SurvivorsEngine, SurvivorsTextureAtlas, TitleCardState, TriggerAction,
    UI_CONFIG_EXTENSION_KEY, UI_DESIGNER_EXTENSION_KEY, UiMinimapCorner, UiStudioDocument,
    WHEELIE_DEFAULT_ORIGIN_Y, WHEELIE_EXTENSION_KEY, WheelieConfig, WheelieEngine,
    WheelieSoundEvent, WorldInteraction,
};
use studio_logic::{
    Blackboard, DEMO_CAVE_STORY, DIALOGUE_TREE_EXTENSION_KEY, DialogueTree,
    DialogueTreeEditorState, DialogueTreeRuntime, DialogueView, Diagnostic,
    EXTENSION_KEY as LOGIC_EXTENSION_KEY, GameSignal, GraphRuntime, LogicEffect, LogicEvent,
    NarrativeAction, NodeEditorState, NodeGraph, NodeKind, SignalBus, Value, demo_graph,
};
use studio_rigging::{CustomBone, CustomModel, ModelCube};
use studio_scripting::{ScriptEffect, ScriptRuntime};
use studio_timeline::{
    ActorAnimController, AnimationClipLibrary, BoneId, CameraPose, CutsceneFrame, CutscenePlayer,
    Interpolation, MovesetLibrary, RigPalette, RigTrack, Sequence, SequencerDoc,
};
use studio_world::{
    BlockCatalog, BlockStateSpec, CatalogPanelState, NewWorldProjectDraft, SceneRegistry,
    SchematicLibrary, WorldProject, WorldProjectManager,
};

/// Unique identifier for a docked 3D Viewport pane backed by Horizon's `Renderer` / `WorldViews`.
pub type ViewportId = u64;

/// ID of the primary hero viewport pane (always present, non-closeable).
pub const PRIMARY_VIEWPORT_ID: ViewportId = 0;

/// Camera source bound to an individual docked Viewport pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum ViewportCameraBinding {
    #[default]
    EditorPerspective,
    LiveMinecraftPlayer,
    DirectorTimeline,
    OrthoTop,
    OrthoFront,
    OrthoRight,
}

impl ViewportCameraBinding {
    pub const ALL: [Self; 6] = [
        Self::EditorPerspective,
        Self::LiveMinecraftPlayer,
        Self::DirectorTimeline,
        Self::OrthoTop,
        Self::OrthoFront,
        Self::OrthoRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::EditorPerspective => "3D Editor",
            Self::LiveMinecraftPlayer => "Live Player",
            Self::DirectorTimeline => "Director Cam",
            Self::OrthoTop => "Top Ortho",
            Self::OrthoFront => "Front Ortho",
            Self::OrthoRight => "Right Ortho",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::EditorPerspective => "3D",
            Self::LiveMinecraftPlayer => "Player",
            Self::DirectorTimeline => "Director",
            Self::OrthoTop => "Top",
            Self::OrthoFront => "Front",
            Self::OrthoRight => "Right",
        }
    }

    pub fn is_ortho(self) -> bool {
        matches!(self, Self::OrthoTop | Self::OrthoFront | Self::OrthoRight)
    }

    /// Returns `(yaw, pitch)` radians for orthographic presets, or `None` for perspective cameras.
    pub fn ortho_yaw_pitch(self) -> Option<(f32, f32)> {
        match self {
            Self::OrthoTop => Some((0.0, FRAC_PI_2)),
            Self::OrthoFront => Some((0.0, 0.0)),
            Self::OrthoRight => Some((FRAC_PI_2, 0.0)),
            _ => None,
        }
    }
}

/// One-click Multi-Viewport docking arrangement presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ViewportLayoutPreset {
    #[default]
    Single,
    DualEditorAndDirector,
    DualEditorAndTopOrtho,
    QuadView,
}

impl ViewportLayoutPreset {
    pub const ALL: [Self; 4] = [
        Self::Single,
        Self::DualEditorAndDirector,
        Self::DualEditorAndTopOrtho,
        Self::QuadView,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "1x",
            Self::DualEditorAndDirector => "Dual Cam",
            Self::DualEditorAndTopOrtho => "Top+3D",
            Self::QuadView => "Quad",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Single => "Single Hero Viewport",
            Self::DualEditorAndDirector => "Dual View: 3D Editor + Director Timeline Camera",
            Self::DualEditorAndTopOrtho => "Dual View: 3D Editor + Top Orthographic Blueprint",
            Self::QuadView => "2x2 Quad View: 3D Editor, Director, Top Ortho & Right Ortho",
        }
    }
}

/// Per-pane state for a live GPU viewport driven by `studio-engine` / Horizon `WorldViews`.
#[derive(Clone, Debug)]
pub struct ViewportSlot {
    pub id: ViewportId,
    pub title: String,
    pub camera_binding: ViewportCameraBinding,
    pub editor_camera: EditorCamera,
    pub ortho_half_height: f32,
    pub desired_size: [u32; 2],
    pub screen_rect: Rect,
    pub show_gizmos: bool,
    pub show_postfx: bool,
}

impl ViewportSlot {
    pub fn new(
        id: ViewportId,
        title: impl Into<String>,
        camera_binding: ViewportCameraBinding,
        editor_camera: EditorCamera,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            camera_binding,
            editor_camera,
            ortho_half_height: 16.0,
            desired_size: [960, 540],
            screen_rect: Rect::NOTHING,
            show_gizmos: true,
            show_postfx: !camera_binding.is_ortho(),
        }
    }

    /// Computes `(view_proj, eye_position)` for this viewport pane's active camera binding.
    pub fn view_proj(
        &self,
        sequence: &Sequence,
        telemetry: &LiveHorizonTelemetry,
        aspect: f32,
    ) -> (Mat4, Vec3) {
        match self.camera_binding {
            ViewportCameraBinding::EditorPerspective => (
                self.editor_camera.view_proj(aspect),
                self.editor_camera.eye_position(),
            ),
            ViewportCameraBinding::DirectorTimeline => {
                let pose = sequence.camera.sample(sequence.current_time);
                (director_view_proj(pose, aspect), pose.position)
            }
            ViewportCameraBinding::LiveMinecraftPlayer => {
                if telemetry.in_world {
                    let eye = telemetry.player_pos + Vec3::new(0.0, 1.62, 0.0);
                    (
                        minecraft_player_view_proj(
                            eye,
                            telemetry.player_yaw,
                            telemetry.player_pitch,
                            70.0,
                            aspect,
                        ),
                        eye,
                    )
                } else {
                    (
                        self.editor_camera.view_proj(aspect),
                        self.editor_camera.eye_position(),
                    )
                }
            }
            ViewportCameraBinding::OrthoTop => (
                ortho_view_proj(
                    self.editor_camera.target,
                    0.0,
                    FRAC_PI_2,
                    self.ortho_half_height,
                    aspect,
                ),
                self.editor_camera.target + Vec3::new(0.0, 128.0, 0.0),
            ),
            ViewportCameraBinding::OrthoFront => (
                ortho_view_proj(
                    self.editor_camera.target,
                    0.0,
                    0.0,
                    self.ortho_half_height,
                    aspect,
                ),
                self.editor_camera.target + Vec3::new(0.0, 0.0, 128.0),
            ),
            ViewportCameraBinding::OrthoRight => (
                ortho_view_proj(
                    self.editor_camera.target,
                    FRAC_PI_2,
                    0.0,
                    self.ortho_half_height,
                    aspect,
                ),
                self.editor_camera.target + Vec3::new(128.0, 0.0, 0.0),
            ),
        }
    }
}

/// Top-level runtime mode controlling whether input/camera drives the Studio Editor or real Horizon gameplay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StudioRuntimeMode {
    #[default]
    Editor,
    PlayInHorizon,
}

/// Snapshot of a real live Minecraft 26.3 entity streamed from Horizon's integrated server.
#[derive(Clone, Debug, Default)]
pub struct LiveEntityEntry {
    pub id: u32,
    pub kind: String,
    pub custom_name: Option<String>,
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub is_mob: bool,
}

/// Live read-only telemetry streamed each frame from `horizon-client` into the Studio IDE.
#[derive(Clone, Debug, Default)]
pub struct LiveHorizonTelemetry {
    pub in_world: bool,
    pub world_folder: String,
    pub world_name: String,
    pub player_pos: Vec3,
    pub player_yaw: f32,
    pub player_pitch: f32,
    pub world_time_ticks: i64,
    pub mcpr_recording: bool,
    pub entities: Vec<LiveEntityEntry>,
    pub selected_entity_id: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StudioTab {
    Viewport(ViewportId),
    Outliner,
    BlockPalette,
    EntityLibrary,
    Schematics,
    SchematicStudio,
    Workbench,
    Inspector,
    Timeline,
    GraphEditor,
    AudioBrowser,
    Scripting,
    SceneManager,
    NodeGraph,
    GameRules,
    Behaviors,
    PoseLibrary,
    LiveVariables,
    CameraInspector,
    CinematicsFx,
    StoryScript,
    DialogueTree,
    UiMenuEditor,
    UiCanvas,
    UiInspector,
    GameData,
    Regions,
    AiChat,
}

impl StudioTab {
    /// Human-readable display label for menus, command palette, and status messages.
    pub fn panel_label(self) -> &'static str {
        match self {
            Self::Viewport(_) => "Viewport",
            Self::Outliner => "Outliner",
            Self::BlockPalette => "Block Catalog",
            Self::EntityLibrary => "Entity Library",
            Self::Schematics => "Schematics",
            Self::SchematicStudio => "Schematic Studio",
            Self::Workbench => "Workbench",
            Self::Inspector => "Inspector",
            Self::Timeline => "Dope Sheet",
            Self::GraphEditor => "Graph Editor",
            Self::AudioBrowser => "Audio & MC Sounds",
            Self::Scripting => "Rhai Scripts",
            Self::SceneManager => "World Projects",
            Self::NodeGraph => "Node Graph",
            Self::GameRules => "Rules & Overrides",
            Self::Behaviors => "Behaviors",
            Self::PoseLibrary => "Pose Library",
            Self::LiveVariables => "Live Telemetry",
            Self::CameraInspector => "Camera",
            Self::CinematicsFx => "Lighting & FX",
            Self::StoryScript => "Story (Ink)",
            Self::DialogueTree => "Dialogue Tree",
            Self::UiMenuEditor => "UI & Menu",
            Self::UiCanvas => "UI Canvas",
            Self::UiInspector => "UI Inspector",
            Self::GameData => "Game Data",
            Self::Regions => "Regions & Portals",
            Self::AiChat => "AI Chat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    WorldStage,
    DirectorCamera,
    ActorBone { actor: usize, bone: BoneId },
    IkTarget { actor: usize, bone: BoneId },
    CustomModel(usize),
    TriggerZone,
    LiveEntity(u32),
    SceneLight(usize),
    ParticleEmitter(usize),
    Interaction(usize),
    /// A live Minecraft voxel block selected directly in the 3D viewport (moveable with the 3D gizmo).
    WorldBlock(IVec3),
    /// A modular audio clip selected in the Timeline Dope Sheet or Outliner (by stable clip ID).
    AudioClip(u64),
    /// An audio track lane selected in the Timeline Dope Sheet or Outliner (by stable track ID).
    AudioTrack(u64),
    /// A 3D Minecraft Item Prop placed in the Studio scene (index into `StudioState::item_props`).
    ItemProp(usize),
}

/// One-click flagship MC Rust Studio showcase experiences launchable from the top toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StudioShowcaseKind {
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

impl StudioShowcaseKind {
    pub const ALL: [Self; 13] = [
        Self::WheelieSkyBalance,
        Self::BlockSims,
        Self::MinecraftSurvivors,
        Self::ForestHorror,
        Self::AnimationSandbox,
        Self::NarrativeAdventure,
        Self::SideScroller2D,
        Self::MinecraftSurfer,
        Self::DoomcraftFps,
        Self::RiverfrontFishing,
        Self::EmeraldValeRpg,
        Self::MinecraftDungeons,
        Self::CaveFallShort,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AnimationSandbox => "Animation Sandbox (Flat Stage + Lights + Actors)",
            Self::NarrativeAdventure => "Narrative Adventure (Shrine + Dialogues + Choices)",
            Self::SideScroller2D => "Emerald Kingdom 2D (Orthographic Mario-Style Platformer)",
            Self::MinecraftSurfer => "Minecraft Surfer (Infinite Runner + Warden)",
            Self::DoomcraftFps => "DOOMCRAFT: Deep Dark (FPS)",
            Self::RiverfrontFishing => "Riverfront Fishing (Stardew Style + Forest River)",
            Self::EmeraldValeRpg => "RPG: Emerald Vale (100% Data-Driven Quests, FSM, Shop, Cutscene & Portals)",
            Self::MinecraftDungeons => "Minecraft Dungeons — Creeper Woods (Isometric ARPG + Loot + Boss)",
            Self::MinecraftSurvivors => "MCBOX Survivors (Overworld Horde)",
            Self::BlockSims => "BlockSims — Suburban Life",
            Self::WheelieSkyBalance => "MCBOX Wheelie — Sky Balance (Cloud Course + Wheel Physics)",
            Self::CaveFallShort => "The Sign in the Dark (3D Cinematic Animation)",
            Self::ForestHorror => "Pine Hollow (1st-Person Horror Adventure + 2-Story House & Attic)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::AnimationSandbox => "Animation Sandbox",
            Self::NarrativeAdventure => "Narrative Adventure",
            Self::SideScroller2D => "Emerald Kingdom 2D",
            Self::MinecraftSurfer => "Minecraft Surfer",
            Self::DoomcraftFps => "DOOMCRAFT: Deep Dark",
            Self::RiverfrontFishing => "Riverfront Fishing",
            Self::EmeraldValeRpg => "RPG: Emerald Vale",
            Self::MinecraftDungeons => "Minecraft Dungeons",
            Self::MinecraftSurvivors => "MCBOX Survivors",
            Self::BlockSims => "BlockSims — Suburban Life",
            Self::WheelieSkyBalance => "MCBOX Wheelie — Sky Balance",
            Self::CaveFallShort => "The Sign in the Dark",
            Self::ForestHorror => "Pine Hollow (Horror)",
        }
    }

    pub fn cli_slug(self) -> &'static str {
        match self {
            Self::AnimationSandbox => "sandbox",
            Self::NarrativeAdventure => "narrative",
            Self::SideScroller2D => "sidescroller",
            Self::MinecraftSurfer => "surfer",
            Self::DoomcraftFps => "doom",
            Self::RiverfrontFishing => "fishing",
            Self::EmeraldValeRpg => "rpg",
            Self::MinecraftDungeons => "dungeons",
            Self::MinecraftSurvivors => "survivors",
            Self::BlockSims => "sims",
            Self::WheelieSkyBalance => "wheelie",
            Self::CaveFallShort => "cave_fall",
            Self::ForestHorror => "pine_hollow",
        }
    }

    pub fn folder_name(self) -> &'static str {
        match self {
            Self::AnimationSandbox => "animation_sandbox",
            Self::NarrativeAdventure => "narrative_adventure",
            Self::SideScroller2D => "sidescroller_2d",
            Self::MinecraftSurfer => "minecraft_surfer",
            Self::DoomcraftFps => "doomcraft_fps",
            Self::RiverfrontFishing => "riverfront_fishing",
            Self::EmeraldValeRpg => "emerald_vale_rpg",
            Self::MinecraftDungeons => "minecraft_dungeons",
            Self::MinecraftSurvivors => "mcbox_survivors",
            Self::BlockSims => "blocksims_suburban",
            Self::WheelieSkyBalance => "wheelie_sky_balance",
            Self::CaveFallShort => "cave_fall_short",
            Self::ForestHorror => "pine_hollow_horror",
        }
    }
}

/// Built-in multi-cube 3D props insertable straight from the 3D Viewport right-click menu
/// and the searchable Entity & 3D Model Library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltinPropKind {
    GoldenRelic,
    WoodenCrate,
    Pedestal,
    SciFiCrate,
    AmmoBox,
    Medkit,
    HazardBarrier,
    SubwaySign,
}

impl BuiltinPropKind {
    pub const ALL: [Self; 8] = [
        Self::GoldenRelic,
        Self::WoodenCrate,
        Self::Pedestal,
        Self::SciFiCrate,
        Self::AmmoBox,
        Self::Medkit,
        Self::HazardBarrier,
        Self::SubwaySign,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::GoldenRelic => "Golden Relic",
            Self::WoodenCrate => "Wooden Crate",
            Self::Pedestal => "Pedestal",
            Self::SciFiCrate => "Sci-Fi Crate",
            Self::AmmoBox => "Ammo Box",
            Self::Medkit => "Medkit",
            Self::HazardBarrier => "Hazard Barrier",
            Self::SubwaySign => "Subway Sign",
        }
    }
}

/// Builds a clean multi-cube [`CustomModel`] for a built-in 3D Studio prop resting on `y = 0`.
pub fn build_builtin_prop_model(kind: BuiltinPropKind) -> CustomModel {
    let make_cube =
        |uuid: &str, name: &str, size: Vec3, center: Vec3, rotation_deg: Vec3, color: [f32; 3]| {
            ModelCube {
                uuid: uuid.to_string(),
                name: name.to_string(),
                size,
                center,
                origin: center,
                rotation_deg,
                color,
                face_colors: None,
                face_uvs: None,
            }
        };

    let (name, cubes) = match kind {
        BuiltinPropKind::GoldenRelic => (
            "Golden Relic",
            vec![
                make_cube(
                    "relic_base",
                    "base_plinth",
                    Vec3::new(0.625, 0.1875, 0.625),
                    Vec3::new(0.0, 0.09375, 0.0),
                    Vec3::ZERO,
                    [0.36, 0.34, 0.40],
                ),
                make_cube(
                    "relic_core",
                    "golden_crystal",
                    Vec3::new(0.375, 0.5625, 0.375),
                    Vec3::new(0.0, 0.5625, 0.0),
                    Vec3::new(18.0, 45.0, 12.0),
                    [0.98, 0.80, 0.22],
                ),
                make_cube(
                    "relic_crown",
                    "halo_ring",
                    Vec3::new(0.50, 0.125, 0.50),
                    Vec3::new(0.0, 0.90, 0.0),
                    Vec3::new(0.0, 45.0, 0.0),
                    [1.0, 0.92, 0.45],
                ),
            ],
        ),
        BuiltinPropKind::WoodenCrate => (
            "Wooden Crate",
            vec![
                make_cube(
                    "crate_body",
                    "oak_body",
                    Vec3::new(0.875, 0.875, 0.875),
                    Vec3::new(0.0, 0.4375, 0.0),
                    Vec3::ZERO,
                    [0.66, 0.48, 0.28],
                ),
                make_cube(
                    "crate_trim_bot",
                    "bottom_trim",
                    Vec3::new(0.94, 0.14, 0.94),
                    Vec3::new(0.0, 0.07, 0.0),
                    Vec3::ZERO,
                    [0.42, 0.28, 0.16],
                ),
                make_cube(
                    "crate_trim_top",
                    "top_trim",
                    Vec3::new(0.94, 0.14, 0.94),
                    Vec3::new(0.0, 0.805, 0.0),
                    Vec3::ZERO,
                    [0.42, 0.28, 0.16],
                ),
                make_cube(
                    "crate_brace",
                    "cross_brace",
                    Vec3::new(0.96, 0.12, 0.14),
                    Vec3::new(0.0, 0.4375, 0.39),
                    Vec3::new(0.0, 0.0, 35.0),
                    [0.48, 0.33, 0.19],
                ),
            ],
        ),
        BuiltinPropKind::Pedestal => (
            "Pedestal",
            vec![
                make_cube(
                    "ped_base",
                    "stepped_base",
                    Vec3::new(1.0, 0.22, 1.0),
                    Vec3::new(0.0, 0.11, 0.0),
                    Vec3::ZERO,
                    [0.48, 0.50, 0.54],
                ),
                make_cube(
                    "ped_pillar",
                    "column_shaft",
                    Vec3::new(0.58, 0.68, 0.58),
                    Vec3::new(0.0, 0.56, 0.0),
                    Vec3::ZERO,
                    [0.62, 0.64, 0.68],
                ),
                make_cube(
                    "ped_cap",
                    "display_slab",
                    Vec3::new(0.92, 0.18, 0.92),
                    Vec3::new(0.0, 0.99, 0.0),
                    Vec3::ZERO,
                    [0.86, 0.74, 0.38],
                ),
            ],
        ),
        BuiltinPropKind::SciFiCrate => (
            "Sci-Fi Crate",
            vec![
                make_cube(
                    "scifi_body",
                    "alloy_chassis",
                    Vec3::new(0.92, 0.86, 0.92),
                    Vec3::new(0.0, 0.43, 0.0),
                    Vec3::ZERO,
                    [0.24, 0.28, 0.34],
                ),
                make_cube(
                    "scifi_core",
                    "cyan_energy_band",
                    Vec3::new(0.96, 0.14, 0.96),
                    Vec3::new(0.0, 0.44, 0.0),
                    Vec3::ZERO,
                    [0.18, 0.88, 0.98],
                ),
                make_cube(
                    "scifi_lid",
                    "top_hatch",
                    Vec3::new(0.76, 0.10, 0.76),
                    Vec3::new(0.0, 0.91, 0.0),
                    Vec3::ZERO,
                    [0.36, 0.42, 0.50],
                ),
                make_cube(
                    "scifi_rail",
                    "side_bumper",
                    Vec3::new(1.00, 0.16, 0.24),
                    Vec3::new(0.0, 0.14, 0.0),
                    Vec3::ZERO,
                    [0.16, 0.19, 0.24],
                ),
            ],
        ),
        BuiltinPropKind::AmmoBox => (
            "Ammo Box",
            vec![
                make_cube(
                    "ammo_case",
                    "steel_case",
                    Vec3::new(0.72, 0.44, 0.46),
                    Vec3::new(0.0, 0.22, 0.0),
                    Vec3::ZERO,
                    [0.34, 0.44, 0.24],
                ),
                make_cube(
                    "ammo_lid",
                    "hinged_lid",
                    Vec3::new(0.76, 0.10, 0.50),
                    Vec3::new(0.0, 0.49, 0.0),
                    Vec3::ZERO,
                    [0.26, 0.35, 0.19],
                ),
                make_cube(
                    "ammo_stripe",
                    "stencil_band",
                    Vec3::new(0.74, 0.09, 0.48),
                    Vec3::new(0.0, 0.24, 0.0),
                    Vec3::ZERO,
                    [0.92, 0.78, 0.22],
                ),
                make_cube(
                    "ammo_handle",
                    "carry_handle",
                    Vec3::new(0.28, 0.08, 0.10),
                    Vec3::new(0.0, 0.58, 0.0),
                    Vec3::ZERO,
                    [0.62, 0.58, 0.46],
                ),
            ],
        ),
        BuiltinPropKind::Medkit => (
            "Medkit",
            vec![
                make_cube(
                    "med_body",
                    "medical_case",
                    Vec3::new(0.68, 0.24, 0.52),
                    Vec3::new(0.0, 0.12, 0.0),
                    Vec3::ZERO,
                    [0.92, 0.94, 0.96],
                ),
                make_cube(
                    "med_cross_x",
                    "cross_bar_x",
                    Vec3::new(0.32, 0.05, 0.11),
                    Vec3::new(0.0, 0.265, 0.0),
                    Vec3::ZERO,
                    [0.90, 0.18, 0.20],
                ),
                make_cube(
                    "med_cross_z",
                    "cross_bar_z",
                    Vec3::new(0.11, 0.05, 0.32),
                    Vec3::new(0.0, 0.265, 0.0),
                    Vec3::ZERO,
                    [0.90, 0.18, 0.20],
                ),
                make_cube(
                    "med_latch",
                    "front_latch",
                    Vec3::new(0.18, 0.10, 0.06),
                    Vec3::new(0.0, 0.13, 0.28),
                    Vec3::ZERO,
                    [0.44, 0.48, 0.54],
                ),
            ],
        ),
        BuiltinPropKind::HazardBarrier => (
            "Hazard Barrier",
            vec![
                make_cube(
                    "bar_foot_l",
                    "left_foot",
                    Vec3::new(0.26, 0.14, 0.62),
                    Vec3::new(-0.56, 0.07, 0.0),
                    Vec3::ZERO,
                    [0.34, 0.36, 0.40],
                ),
                make_cube(
                    "bar_foot_r",
                    "right_foot",
                    Vec3::new(0.26, 0.14, 0.62),
                    Vec3::new(0.56, 0.07, 0.0),
                    Vec3::ZERO,
                    [0.34, 0.36, 0.40],
                ),
                make_cube(
                    "bar_post_l",
                    "left_post",
                    Vec3::new(0.12, 0.86, 0.12),
                    Vec3::new(-0.56, 0.50, 0.0),
                    Vec3::ZERO,
                    [0.24, 0.26, 0.30],
                ),
                make_cube(
                    "bar_post_r",
                    "right_post",
                    Vec3::new(0.12, 0.86, 0.12),
                    Vec3::new(0.56, 0.50, 0.0),
                    Vec3::ZERO,
                    [0.24, 0.26, 0.30],
                ),
                make_cube(
                    "bar_board",
                    "warning_board",
                    Vec3::new(1.36, 0.34, 0.14),
                    Vec3::new(0.0, 0.72, 0.0),
                    Vec3::ZERO,
                    [0.96, 0.74, 0.14],
                ),
                make_cube(
                    "bar_beacon",
                    "amber_beacon",
                    Vec3::new(0.18, 0.16, 0.18),
                    Vec3::new(0.0, 0.97, 0.0),
                    Vec3::ZERO,
                    [1.0, 0.54, 0.12],
                ),
            ],
        ),
        BuiltinPropKind::SubwaySign => (
            "Subway Sign",
            vec![
                make_cube(
                    "sign_post_l",
                    "left_stanchion",
                    Vec3::new(0.12, 1.75, 0.12),
                    Vec3::new(-0.58, 0.875, 0.0),
                    Vec3::ZERO,
                    [0.46, 0.50, 0.56],
                ),
                make_cube(
                    "sign_post_r",
                    "right_stanchion",
                    Vec3::new(0.12, 1.75, 0.12),
                    Vec3::new(0.58, 0.875, 0.0),
                    Vec3::ZERO,
                    [0.46, 0.50, 0.56],
                ),
                make_cube(
                    "sign_panel",
                    "transit_board",
                    Vec3::new(1.48, 0.54, 0.14),
                    Vec3::new(0.0, 1.48, 0.0),
                    Vec3::ZERO,
                    [0.14, 0.24, 0.44],
                ),
                make_cube(
                    "sign_stripe",
                    "line_accent",
                    Vec3::new(1.42, 0.10, 0.17),
                    Vec3::new(0.0, 1.30, 0.0),
                    Vec3::ZERO,
                    [0.20, 0.84, 0.96],
                ),
                make_cube(
                    "sign_header",
                    "label_bar",
                    Vec3::new(1.10, 0.12, 0.17),
                    Vec3::new(0.0, 1.54, 0.0),
                    Vec3::ZERO,
                    [0.94, 0.96, 0.98],
                ),
            ],
        ),
    };

    let cube_indices: Vec<usize> = (0..cubes.len()).collect();
    CustomModel {
        name: name.to_string(),
        cubes,
        root_bones: vec![CustomBone {
            name: "root".to_string(),
            origin: Vec3::ZERO,
            rest_rotation_deg: Vec3::ZERO,
            cubes: cube_indices,
            children: Vec::new(),
        }],
        embedded_texture: None,
    }
}

/// Snapshot of an open 3D Viewport right-click context menu ("Insert at X, Y, Z").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportContextMenuState {
    pub world_pos: Vec3,
    pub screen_pos: egui::Pos2,
}

/// Commands emitted by the Studio UI for the real Horizon 26.3 host (`studio-engine` / `StudioGameBridge`).
#[derive(Clone, Debug)]
pub enum StudioCommand {
    CreateWorldProject(WorldProject),
    OpenWorldProject(String),
    ImportMcaWorld(PathBuf),
    RefreshWorldProjects,
    CloseWorld,
    SetRuntimeMode(StudioRuntimeMode),
    SetEditorPaused(bool),
    RunMcCommand(String),
    BulkVoxelApply {
        edits: Vec<(IVec3, String)>,
        label: String,
    },
    /// Applies Play-in-Editor world revert block states directly WITHOUT recording into `VoxelHistory`.
    RevertPieBlocks {
        edits: Vec<(IVec3, String)>,
    },
    VoxelEyedrop(IVec3),
    /// Moves a single live Minecraft block from `from` to `to` (preserves exact BlockState, undoable).
    MoveBlock {
        from: IVec3,
        to: IVec3,
        fallback_block_id: String,
    },
    VoxelUndo,
    VoxelRedo,
    /// Captures a live Minecraft bounding box `[min..=max]` into `state.schematics`.
    CaptureSchematic {
        name: String,
        min: IVec3,
        max: IVec3,
    },
    /// Extrudes a single voxel or connected coplanar surface region along `normal` by `depth` blocks.
    ExtrudeFromFace {
        cell: IVec3,
        normal: IVec3,
        depth: i32,
        coplanar: bool,
        block_id: String,
        mirror_x: bool,
        mirror_z: bool,
        mirror_origin: IVec3,
    },
    /// Flood-replaces a connected coplanar surface of matching blocks with `block_id`.
    FloodReplaceSurface {
        cell: IVec3,
        normal: IVec3,
        block_id: String,
    },
    /// Builds a clean 16×16 schematic staging platform at `origin` and frames `schematic_pos1..pos2`.
    SpawnSchematicStagingArea {
        origin: IVec3,
    },
    /// Saves the schematic at `schematic_index` to disk (Project or Global library directory).
    SaveSchematicToDisk {
        schematic_index: usize,
        to_project: bool,
    },
    /// Deletes the persisted schematic file matching `schematic_id` in `scope`.
    DeleteSchematicFromDisk {
        schematic_id: String,
        scope: studio_world::SchematicScope,
    },
    /// Opens a native OS file picker to import a `.schem`, `.nbt`, or `.mcschematic.json` file.
    BrowseImportSchematicFile,
    /// Opens a native OS save dialog to export the schematic at `schematic_index`.
    BrowseExportSchematicFile {
        schematic_index: usize,
    },
    /// Lazily loads a Vanilla Minecraft 26.3 `.nbt` structure from disk into `state.schematics`,
    /// optionally opening & focusing `StudioTab::SchematicStudio` immediately.
    LoadVanillaStructure {
        path: PathBuf,
        open_in_studio: bool,
    },
    SummonEntity {
        kind: String,
        pos: Vec3,
        custom_name: String,
    },
    SummonEntityEx {
        kind: String,
        custom_name: Option<String>,
        pos: Vec3,
        no_ai: bool,
        attach_dialogue: bool,
    },
    MoveEntity {
        id: u32,
        pos: Vec3,
        yaw: f32,
        pitch: f32,
    },
    DespawnEntity(u32),
    /// Spawns an RPG prefab agent via Horizon's native `summon_entity` and tracks `agent_id -> entity_id`.
    RpgSpawnAgent {
        agent_id: String,
        kind: String,
        display_name: Option<String>,
        pos: Vec3,
        no_ai: bool,
    },
    /// Moves a tracked RPG agent at 120 FPS via non-blocking `bridge.move_entity(...)` (zero `/tp` commands).
    RpgMoveAgent {
        agent_id: String,
        pos: Vec3,
        yaw: f32,
    },
    /// Cleanly despawns a tracked RPG agent via native `bridge.despawn_entity(...)` (zero `/kill` commands).
    RpgDespawnAgent {
        agent_id: String,
    },
    /// Despawns all tracked Play-in-Editor entities cleanly via native `bridge.despawn_entity(...)`.
    DespawnPieEntities,
    TeleportPlayer(Vec3),
    LaunchShowcase(StudioShowcaseKind),
    /// Launches either a specific showcase or the active world project in a separate Standalone
    /// Game Window (`--standalone`) with zero Studio Editor chrome.
    LaunchStandaloneWindow(Option<StudioShowcaseKind>),
    /// Temporarily overrides the live Play Mode gamemode from the Studio Editor toolbar
    /// (e.g. toggling Adventure ⇄ Creative while testing inside the Editor).
    SetPlayGamemodeOverride(PlayGamemode),
    /// Cleanly exits the application (used by Standalone Game Window pause menu).
    QuitApplication,
    StartSurferRun,
    RestartSurferRun,
    StartDoomRun,
    RestartDoomRun,
    StartFishingRun,
    RestartFishingRun,
    StartSideScrollerRun,
    RestartSideScrollerRun,
    StartHorrorRun,
    RestartHorrorRun,
    HorrorSkipIntro,
    HorrorToggleFlashlight,
    HorrorInteract,
    StartPostFxTransition {
        preset: PostFxPreset,
        duration_s: f32,
    },
    StartTimeTransition {
        target_ticks: i64,
        duration_s: f32,
    },
    ApplyCustomWgslShader(String),
    ResetCustomWgslShader,
    StartCutscene {
        name: String,
        lock_camera: bool,
        duration_s: f32,
    },
    ExportVideo {
        output_dir: PathBuf,
        width: u32,
        height: u32,
        fps: u32,
        start_s: f64,
        end_s: f64,
        encode_mp4: bool,
        aspect_label: String,
    },
    SpawnPhysicsBlock {
        pos: Vec3,
    },
    DropRagdoll {
        pos: Vec3,
    },
    PhysicsImpulse {
        pos: Vec3,
        radius: f32,
        strength: f32,
    },
    SetAudioConfig {
        muted: bool,
        volume: f32,
    },
    SetGameAudioConfig {
        master: f32,
        music: f32,
        blocks: f32,
        ambient: f32,
        entities: f32,
    },
    ApplyGameRules(Vec<String>),
    SetTimeOfDay(i64),
    LoadShaderPack(Option<PathBuf>),
    LoadCustomSkin {
        actor: usize,
        path: PathBuf,
    },
    UploadBbModelTexture(usize),
    ToggleMcprRecording,
    SaveProject(PathBuf),
    SaveWorldStudioProject,
    LoadProject(PathBuf),
    ExportSequence {
        output_dir: PathBuf,
        fps: u32,
        encode_mp4: bool,
    },
    ExportHmod {
        output_dir: PathBuf,
        name: String,
        test_in_horizon: bool,
    },
    ExportStandalone {
        output_dir: PathBuf,
        name: String,
    },
    PlaySound {
        sound: String,
        volume: f32,
    },
    /// Plays any sound cue (legal `minecraft:*`, custom file path, `StudioSfx`, or override) with
    /// pitch and optional 3D world position.
    PlaySoundPitched {
        sound: String,
        volume: f32,
        pitch: f32,
        spatial_pos: Option<[f32; 3]>,
    },
    /// Auditions any modular [`studio_timeline::AudioSource`] in the Audio Browser or Inspector.
    PreviewAudioSource {
        source: studio_timeline::AudioSource,
        volume: f32,
        pitch: f32,
    },
    /// Stops any active Browser / Inspector audio audition preview.
    StopAudioPreview,
    /// Opens a native OS file picker to select a custom `.wav`/`.ogg`/`.mp3`/`.flac` for a clip.
    BrowseAudioFileForClip {
        clip_id: Option<u64>,
        track_id: Option<u64>,
        start_time: f64,
    },
    /// Opens a native OS file picker to override a logical SFX cue key with a custom audio file.
    BrowseAudioFileForOverride {
        cue_key: String,
    },
    /// Runs the strictly legal offline local Minecraft sound importer into Horizon's local cache.
    ImportLocalMcSounds {
        custom_minecraft_dir: Option<String>,
    },
    /// Refreshes the live Minecraft sound catalog from Horizon's `SoundRegistry`.
    RefreshMcSoundCatalog,
    /// Opens a native OS file picker to select a local Java mod `.jar` (Fabric / NeoForge / Forge).
    BrowseJavaModJar,
    /// Imports a local Java mod `.jar` into `.local/imported-mods/` backed by Horizon's `[[jar]]`.
    ImportJavaMod(PathBuf),
    /// Toggles whether an imported Java mod loads automatically on Studio startup.
    SetImportedModEnabled {
        mod_id: String,
        enabled: bool,
    },
    /// Closes the active Play Mode modded block overlay (and shuts any open container door/drawer).
    CloseModOverlay,
    /// Takes an item stack out of an interactive modded container slot into the player inventory.
    ModContainerTakeSlot {
        cell: [i32; 3],
        slot: usize,
    },
    /// Stocks a sample item stack into the first empty slot of an interactive modded container.
    ModContainerAddSample {
        cell: [i32; 3],
        item_id: String,
        count: u8,
    },
    /// Starts live cooking of a real JAR recipe in a modded appliance (stove, microwave, toaster, etc.).
    ModApplianceStartCook {
        cell: [i32; 3],
        recipe_id: String,
    },
    /// Collects the completed output item from a modded appliance into the player inventory.
    ModApplianceCollectOutput {
        cell: [i32; 3],
    },
    /// Turns a modded electricity generator ON or OFF and updates powered devices in range.
    ModGeneratorSetActive {
        cell: [i32; 3],
        active: bool,
    },
    /// Refuels a modded electricity generator to 100% fuel reserve.
    ModGeneratorRefuel {
        cell: [i32; 3],
    },
    /// Remotely toggles a nearby smart-home furniture device from the Computer or Generator overlay.
    ModSmartHomeToggleDevice {
        cell: [i32; 3],
    },
    /// Re-analyzes Fase 3 mod subsystems & real JAR cooking recipes for one or all imported mods.
    RefreshModSubsystems {
        mod_id: Option<String>,
    },
    /// Scaffolds a cleanroom Horizon API 0.2 Rust/WASM companion crate under `.local/imported-mods/<mod_id>-wasm/`.
    ScaffoldModWasm {
        mod_id: String,
        subsystems: Vec<String>,
    },
    /// Opens a native OS file picker to load a custom `.ttf` / `.otf` font for in-game UIs.
    BrowseInGameFontFile,
    /// Loads a user-supplied `.ttf` / `.otf` font file and activates `InGameUiFontMode::CustomTtf`.
    LoadInGameFontFile(PathBuf),
    LoadExperience(PathBuf),
    /// Equips or clears an equipment slot (`0=MainHand..7=Saddle`) on a live MC 26.3 entity.
    EquipLiveEntity {
        entity_id: u32,
        slot_ordinal: u8,
        item_id: Option<String>,
    },
    /// Sets or clears the displayed item & rotation (`0..8`) on a live Item Frame / Glow Item Frame.
    SetItemFrameItem {
        entity_id: u32,
        item_id: Option<String>,
        rotation: u8,
    },
    /// Summons a live Minecraft 26.3 Painting onto `support_cell`'s vertical wall face `facing`.
    SummonPainting {
        support_cell: IVec3,
        facing: IVec3,
        variant: String,
    },
    /// Summons a live Item Frame or Glow Item Frame onto any face (`±X`, `±Y`, `±Z`) of `support_cell`.
    SummonItemFrame {
        support_cell: IVec3,
        facing: IVec3,
        glowing: bool,
        item_id: Option<String>,
    },
    /// Summons a live Minecraft 26.3 Armor Stand at `pos` oriented with `yaw` degrees.
    SummonArmorStand {
        pos: Vec3,
        yaw: f32,
    },
    /// Saves the animation clip `clip_id` to the user's Global Clip Library on disk.
    SaveAnimationClipToGlobal {
        clip_id: String,
    },
    /// Saves the animation clip `clip_id` into the active World Project's clips directory.
    SaveAnimationClipToProject {
        clip_id: String,
    },
    /// Opens a native OS file picker to import a `.bbmodel` or `.mcanim.json` animation clip.
    ImportAnimationClipDialog,
    /// Saves the fighting moveset `moveset_id` to the user's Global Moveset Library on disk.
    SaveMovesetToGlobal {
        moveset_id: String,
    },
    /// Saves the fighting moveset `moveset_id` into the active World Project's movesets directory.
    SaveMovesetToProject {
        moveset_id: String,
    },
    /// Applies a real combat hit (damage, 3D knockback/juggle impulse, hurt flash) to a live Horizon mob.
    ApplyCombatHit {
        entity_id: u32,
        damage: f32,
        knockback: Vec3,
        hurt_ticks: u8,
    },
}

/// UI summary of a locally imported Java `.jar` content mod (never redistributed by Studio).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedModSummary {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub loader: String,
    pub enabled: bool,
    pub blocks_registered: usize,
    pub total_block_states: usize,
    pub standalone_items: usize,
    pub sounds: usize,
    pub textures: usize,
    pub java_classes: usize,
    pub dev_mod_dir: PathBuf,
}

/// Active interactive drag target inside the Graph Editor (F-Curves).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphDragTarget {
    Keyframe { axis: usize, key_idx: usize },
    InHandle { axis: usize, key_idx: usize },
    OutHandle { axis: usize, key_idx: usize },
}

/// Serializable persistence record for a placed Blockbench `.bbmodel` in `sequence.extensions["placed_models"]`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PlacedModelPersist {
    pub name: String,
    pub source_path: String,
    pub position: [f32; 3],
    pub rotation_deg: [f32; 3],
    pub scale: f32,
    pub transform_track: studio_timeline::ObjectTransformTrack,
    pub bone_tracks: BTreeMap<String, studio_timeline::BoneTransformTrack>,
}

/// General project-level Play Mode & found-footage atmosphere settings persisted in
/// `sequence.extensions["custom_gameplay"]`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct CustomGameplayConfig {
    pub flashlight_enabled: bool,
    pub flashlight_on: bool,
    pub found_footage_hud: bool,
    pub found_footage_label: String,
}

/// Configuration for a playable 1st-person POV found-footage horror sequence
/// (forest highway approach -> deep tunnel exploration -> in-POV locked reveal ->
/// free escape run -> fake-out relief -> VHS static teleport back inside ->
/// disoriented beat -> 180° turn-around jumpscare -> end tape).
/// Persisted in `sequence.extensions["pov_horror"]`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PovHorrorConfig {
    pub enabled: bool,
    pub entity_model_name: String,
    pub entity_rest_pos: [f32; 3],
    pub start_spawn_pos: [f32; 3],
    pub start_yaw_deg: f32,
    pub intro_line: String,
    pub tunnel_mid_z: f32,
    pub tunnel_mid_line: String,
    pub spot_z: f32,
    pub spot_line: String,
    pub reveal_trigger_z: f32,
    pub reveal_line: String,
    pub reveal_duration_s: f32,
    pub escape_objective: String,
    pub escape_exit_z: f32,
    pub escaped_line: String,
    pub loop_teleport_pos: [f32; 3],
    pub loop_confusion_line: String,
    pub behind_whisper_line: String,
    pub end_title: String,
    pub end_subtitle: String,
}

impl Default for PovHorrorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            entity_model_name: String::new(),
            entity_rest_pos: [0.0, 64.0, -84.0],
            start_spawn_pos: [0.5, 64.0, 40.0],
            start_yaw_deg: 180.0,
            intro_line: String::new(),
            tunnel_mid_z: -36.0,
            tunnel_mid_line: String::new(),
            spot_z: -62.0,
            spot_line: String::new(),
            reveal_trigger_z: -74.5,
            reveal_line: String::new(),
            reveal_duration_s: 5.8,
            escape_objective: "Sal del túnel.".to_string(),
            escape_exit_z: 14.0,
            escaped_line: "Uf... eso estuvo cerca.".to_string(),
            loop_teleport_pos: [0.5, 64.0, -58.0],
            loop_confusion_line: "¿Qué...? Pero si yo ya había salido...".to_string(),
            behind_whisper_line: "...¿qué fue eso?".to_string(),
            end_title: "FIN DE LA CINTA #04".to_string(),
            end_subtitle: "SEÑAL PERDIDA — TÚNEL KM. 14".to_string(),
        }
    }
}

/// Live Play Mode state machine phase for [`PovHorrorConfig`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PovHorrorPhase {
    #[default]
    Approach,
    RevealLocked,
    EscapeRun,
    EscapedRelief,
    StaticGlitch,
    LoopConfusion,
    TurnAndJumpscare,
    Ended,
}

/// Transient Play Mode runtime state for a 1st-person POV found-footage horror sequence.
#[derive(Clone, Debug, Default)]
pub struct PovHorrorRuntime {
    pub phase: PovHorrorPhase,
    pub phase_time_s: f32,
    pub intro_shown: bool,
    pub mid_shown: bool,
    pub spot_shown: bool,
    pub reveal_roar_played: bool,
    pub reveal_scream_played: bool,
    pub teleport_done: bool,
    pub confusion_shown: bool,
    pub behind_shown: bool,
    pub jumpscare_sfx_played: bool,
    pub anchor_feet: Vec3,
    pub anchor_yaw_deg: f32,
    pub caption_text: String,
    pub caption_remaining_s: f32,
    pub static_intensity: f32,
    pub entity_pos_override: Option<Vec3>,
    pub entity_rot_override: Option<Vec3>,
    pub locked_pov_cam: Option<(Vec3, f32, f32, f32, f32)>,
    pub restart_requested: bool,
}

impl PovHorrorRuntime {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn show_caption(&mut self, text: impl Into<String>, duration_s: f32) {
        let s = text.into();
        if !s.trim().is_empty() {
            self.caption_text = s;
            self.caption_remaining_s = duration_s.max(0.5);
        }
    }

    pub fn is_input_locked(&self) -> bool {
        matches!(
            self.phase,
            PovHorrorPhase::RevealLocked
                | PovHorrorPhase::StaticGlitch
                | PovHorrorPhase::LoopConfusion
                | PovHorrorPhase::TurnAndJumpscare
                | PovHorrorPhase::Ended
        )
    }
}

/// An imported Blockbench `.bbmodel` placed in the scene.
#[derive(Clone, Debug)]
pub struct PlacedModel {
    pub model: CustomModel,
    pub position: Vec3,
    pub rotation_deg: Vec3,
    /// Uniform world scale multiplier (default `1.0`).
    pub scale: f32,
    /// Optional workspace-relative or absolute `.bbmodel` source path for project persistence.
    pub source_path: Option<String>,
    /// Optional GPU atlas slot name when the `.bbmodel` includes an embedded PNG texture.
    pub texture_slot: Option<String>,
    pub parent_track: studio_timeline::ParentConstraintTrack,
    pub transform_track: studio_timeline::ObjectTransformTrack,
    /// Per-bone continuous-time TRS keyframe tracks (position, rotation_deg, scale).
    pub bone_tracks: BTreeMap<String, studio_timeline::BoneTransformTrack>,
}

/// Smooth runtime locomotion animation for `LogicEffect::MoveNpc`.
#[derive(Clone, Debug)]
pub struct ActiveNpcMove {
    pub actor_idx: usize,
    pub npc_key: String,
    pub target: Vec3,
    pub speed: f32,
}

/// Maps any of the 9 official Minecraft character skins (`steve`, `alex`, `kai`, `ari`, `noor`,
/// `sunny`, `zuri`, `makena`, `efe`) to its display name and distinct fallback [`RigPalette`].
pub fn rig_palette_for_skin(skin: &str) -> (&'static str, RigPalette) {
    match skin.trim().to_ascii_lowercase().as_str() {
        "alex" => (
            "Alex",
            RigPalette {
                skin: [0.92, 0.75, 0.61],
                hair: [0.77, 0.41, 0.16],
                shirt: [0.38, 0.62, 0.28],
                pants: [0.34, 0.25, 0.19],
            },
        ),
        "kai" => ("Kai", RigPalette::guardian()),
        "ari" => (
            "Ari",
            RigPalette {
                skin: [0.88, 0.69, 0.54],
                hair: [0.54, 0.31, 0.18],
                shirt: [0.84, 0.50, 0.22],
                pants: [0.22, 0.34, 0.46],
            },
        ),
        "noor" => (
            "Noor",
            RigPalette {
                skin: [0.68, 0.46, 0.34],
                hair: [0.16, 0.13, 0.14],
                shirt: [0.68, 0.25, 0.28],
                pants: [0.22, 0.26, 0.32],
            },
        ),
        "sunny" => (
            "Sunny",
            RigPalette {
                skin: [0.86, 0.67, 0.51],
                hair: [0.26, 0.18, 0.12],
                shirt: [0.28, 0.62, 0.42],
                pants: [0.22, 0.38, 0.52],
            },
        ),
        "zuri" => (
            "Zuri",
            RigPalette {
                skin: [0.48, 0.30, 0.21],
                hair: [0.14, 0.11, 0.10],
                shirt: [0.78, 0.36, 0.24],
                pants: [0.34, 0.24, 0.20],
            },
        ),
        "makena" => (
            "Makena",
            RigPalette {
                skin: [0.56, 0.36, 0.25],
                hair: [0.15, 0.12, 0.11],
                shirt: [0.90, 0.74, 0.26],
                pants: [0.24, 0.32, 0.48],
            },
        ),
        "efe" => (
            "Efe",
            RigPalette {
                skin: [0.76, 0.56, 0.43],
                hair: [0.24, 0.14, 0.28],
                shirt: [0.58, 0.36, 0.78],
                pants: [0.24, 0.20, 0.34],
            },
        ),
        _ => ("Steve", RigPalette::steve()),
    }
}

/// Default 9-slot building hotbar populated with versatile Minecraft 26.3 blocks.
pub fn default_hotbar_slots() -> [Option<BlockStateSpec>; 9] {
    [
        Some(BlockStateSpec::new("minecraft:stone_bricks")),
        Some(BlockStateSpec::new("minecraft:oak_planks")),
        Some(BlockStateSpec::new("minecraft:oak_log")),
        Some(BlockStateSpec::new("minecraft:cobblestone")),
        Some(BlockStateSpec::new("minecraft:grass_block")),
        Some(BlockStateSpec::new("minecraft:lantern")),
        Some(BlockStateSpec::new("minecraft:glass")),
        Some(BlockStateSpec::new("minecraft:glowstone")),
        Some(BlockStateSpec::new("minecraft:deepslate_bricks")),
    ]
}

pub struct StudioState {
    pub sequence: Sequence,
    pub viewports: Vec<ViewportSlot>,
    pub active_viewport_id: ViewportId,
    pub viewport_layout: ViewportLayoutPreset,
    pub active_viewport_hovered: bool,
    pub viewport_hover_ray: Option<(ViewportId, Vec3, Vec3)>,
    /// Exact world hit position updated every frame by `studio-engine` from `bridge.raycast_world`
    /// (populated even when voxel sculpting is disabled so right-click placement snaps to real blocks).
    pub last_raycast_world_pos: Option<Vec3>,
    /// Live voxel block under the cursor in Editor Mode (always updated so bare clicks in Select mode
    /// can select & move individual Minecraft blocks with the 3D gizmo).
    pub hovered_world_block: Option<VoxelHit>,
    /// Cached Minecraft BlockState string for the currently selected `Selection::WorldBlock`.
    pub selected_block_id: Option<String>,
    /// World placement position for the open 3D Viewport right-click context menu.
    pub context_menu_world_pos: Option<Vec3>,
    /// Screen anchor for the open 3D Viewport right-click context menu.
    pub context_menu_screen_pos: Option<egui::Pos2>,
    pub first_person_camera: bool,
    pub overlays: ViewportOverlays,
    pub selection: Selection,
    pub active_interpolation: Interpolation,
    pub time_of_day: f32,
    pub last_fps: f32,

    // Horizon-Native Runtime Bridge State
    pub runtime_mode: StudioRuntimeMode,
    pub editor_world_paused: bool,
    pub telemetry: LiveHorizonTelemetry,
    pub world_projects: WorldProjectManager,
    pub new_world_draft: NewWorldProjectDraft,
    pub engine_overrides: EngineOverrides,
    pub summon_entity_kind: String,
    pub summon_entity_name: String,
    pub mc_command_input: String,
    pub flash_recording: bool,
    pub flash_clip: RecordedClip,
    /// Active **Minecraft Surfer** infinite 3-lane runner mode + procedural engine.
    pub surfer_active: bool,
    pub surfer_engine: SurferEngine,
    /// Active **DOOMCRAFT: Deep Dark (FPS)** arcade arena flag + live Classic DOOM engine.
    pub doom_active: bool,
    pub doom_engine: DoomFpsEngine,
    /// Active **Riverfront Fishing (Stardew Style)** showcase flag + live fishing engine.
    pub fishing_active: bool,
    pub fishing_engine: FishingEngine,
    /// Active **Emerald Kingdom 2D** orthographic Mario-style Side-Scroller platformer flag + engine.
    pub sidescroller_active: bool,
    pub sidescroller_engine: SideScrollerEngine,
    /// Active **Minecraft Dungeons — Creeper Woods** isometric ARPG showcase flag + engine.
    pub dungeons_active: bool,
    pub dungeons_engine: DungeonsEngine,
    /// Active **MCBOX Survivors — Overworld Horde** wave survival showcase flag, engine, runtime texture atlas & queued UI events.
    pub survivors_active: bool,
    pub survivors_engine: SurvivorsEngine,
    pub survivors_textures: SurvivorsTextureAtlas,
    pub pending_survivors_sounds: Vec<SurvivorSoundEvent>,
    pub pending_survivors_block_edits: Vec<(IVec3, String)>,
    /// Active **BlockSims — Suburban Life** isometric life-sim showcase flag, engine, runtime texture atlas & queued UI events.
    pub sims_active: bool,
    pub sims_engine: SimsEngine,
    pub sims_textures: SimsTextureAtlas,
    pub pending_sims_sounds: Vec<SimsSoundEvent>,
    pub pending_sims_block_edits: Vec<(IVec3, String)>,
    /// Active **MCBOX Wheelie — Sky Balance** wheel-balancing obstacle course showcase flag, engine & queued sounds.
    pub wheelie_active: bool,
    pub wheelie_engine: WheelieEngine,
    pub pending_wheelie_sounds: Vec<WheelieSoundEvent>,
    /// Unity Spark-inspired AI Chat & ACP external agent bridge state.
    pub acp_chat: crate::acp_chat::AcpChatState,
    /// Active **The Sign in the Dark** (`cave_fall`) 4-shot cinematic animation state.
    pub cave_fall_active: bool,
    pub cave_fall_origin: glam::IVec3,
    pub cave_fall_break_time: f64,
    /// Active **Pine Hollow** first-person psychological horror adventure showcase flag + engine.
    pub horror_active: bool,
    pub horror_engine: HorrorEngine,
    /// General project-level Play Mode flashlight & found-footage camcorder HUD configuration.
    pub custom_gameplay: CustomGameplayConfig,
    /// Optional playable 1st-person POV found-footage horror sequence configuration & live state.
    pub pov_horror: PovHorrorConfig,
    pub pov_horror_runtime: PovHorrorRuntime,
    /// Deferred `.bbmodel` placements restored from `sequence.extensions["placed_models"]` awaiting
    /// file load by `studio-engine`.
    pub pending_placed_models_reload: Vec<PlacedModelPersist>,
    /// Real GPU Entity Preview bridge state (populated by `studio-engine`'s `EntityPreviewPass`).
    pub entity_preview_texture: Option<egui::TextureId>,
    pub entity_preview_is_real_gpu: bool,
    pub entity_preview_request: Option<(String, f32, f32)>,
    pub entity_thumbnail_textures: BTreeMap<String, egui::TextureId>,
    pub entity_thumbnail_requests: Vec<String>,
    pub dungeons_hero_preview_texture: Option<egui::TextureId>,
    pub dungeons_hero_preview_request: Option<(String, f32, f32)>,
    /// Real GPU Minecraft 26.3 Structure Preview & 40×40 Library Thumbnail bridge state.
    pub schematic_preview: SchematicPreviewState,
    /// Dedicated isolated Schematic & Blueprint Studio tab state (3D GPU stage, layer scrubber,
    /// BlockState inspector, Materials drawer, Sub-Area tools, and lazy Vanilla browser).
    pub schematic_studio: SchematicStudioState,
    /// Deferred request to open & focus `StudioTab::SchematicStudio` alongside `Viewport(0)`
    /// (safe to set from inside docked panel callbacks while `dock_state` is borrowed).
    pub pending_open_schematic_studio: bool,
    /// Deferred request to focus/open a specific tab after `DockArea::show_inside` finishes.
    pub pending_focus_tab: Option<StudioTab>,
    /// Live Minecraft 26.3 item catalog (curated vanilla starter list replaced by `bridge.list_items()`).
    pub item_catalog: Vec<CatalogItemEntry>,
    /// Live Minecraft 26.3 painting variants (populated by `bridge.list_painting_variants()`).
    pub painting_variants: Vec<PaintingVariantEntry>,
    /// Real GPU 3D Item / Equipment preview bridge state.
    pub item_preview: ItemPreviewState,
    /// Standalone 3D Minecraft Item Props placed in the scene (supports 3D/Bounce/Spin + Parenting).
    pub item_props: Vec<SceneItemProp>,
    /// Monotonic ID allocator for `item_props`.
    pub next_item_prop_id: u64,
    /// Dynamic zero-jump parenting tracks for Lights (`"light:<id>"`) and Particles (`"particle:<id>"`).
    pub object_parenting: BTreeMap<
        String,
        (
            studio_timeline::ParentConstraintTrack,
            studio_timeline::ObjectTransformTrack,
        ),
    >,
    /// Smart Context-Aware Auto-Snap drag & click-to-place state for the 3D Viewport.
    pub auto_snap: AutoSnapState,
    /// Configurable rigid-body block & articulated 6-limb ragdoll physics world.
    pub physics_world: PhysicsSimWorld,
    /// Visual Twine-style Dialogue Tree, editor state, live runtime, and typewriter animation clock.
    pub dialogue_tree: DialogueTree,
    pub dialogue_tree_editor: DialogueTreeEditorState,
    pub dialogue_tree_runtime: DialogueTreeRuntime,
    pub dialogue_typewriter_chars: f32,
    pub dialogue_last_text_key: String,
    pub dialogue_time_s: f32,
    /// Enhanced Video Export dialog state (resolution, aspect ratio including 9:16 Vertical, FPS, shot range).
    pub video_export_open: bool,
    pub video_export_width: u32,
    pub video_export_height: u32,
    pub video_export_fps: u32,
    pub video_export_aspect: AspectRatioGuide,
    pub video_export_start_s: f64,
    pub video_export_end_s: f64,
    pub video_export_mp4: bool,
    /// Last custom WGSL PostFX compilation error (None when valid).
    pub custom_shader_error: Option<String>,
    /// Active cutscene playback metadata (supports locked Director Cam OR free player camera!).
    pub active_cutscene_name: Option<String>,
    pub active_cutscene_lock_camera: bool,
    pub active_cutscene_remaining_s: f32,
    /// Searchable Entity & 3D Model Library state (docked panel + viewport modal picker).
    pub entity_library: EntityLibraryState,
    /// Unified `+` Creation Workbench state (docked `StudioTab::Workbench` + floating `Shift+A` drawer).
    pub workbench: workbench::WorkbenchState,
    /// Master Studio + Game Audio mute toggle & normalized `[0.0..=1.0]` volume level.
    pub audio_muted: bool,
    pub audio_volume: f32,
    /// Per-category live Horizon Minecraft 26.3 game audio levels (`[0.0..=1.0]`).
    pub game_audio_music: f32,
    pub game_audio_blocks: f32,
    pub game_audio_ambient: f32,
    pub game_audio_entities: f32,
    /// Whether the bottom-right audio mixer popup is pinned open.
    pub audio_popup_open: bool,

    // Workspaces & remembered per-workspace dock layouts
    pub workspace: Workspace,
    /// Optional workspace override (used by CLI `--workspace` / automated screenshots).
    pub forced_workspace: Option<Workspace>,
    pub workspace_docks: [DockState<StudioTab>; 7],
    pub dock_state: DockState<StudioTab>,
    theme_applied: bool,

    // V8 Unified Engine Core (Event Bus, Blackboard, Data-Driven RPG, Regions, Sequencer, PIE & Universal Undo)
    pub blackboard: Blackboard,
    pub signal_bus: SignalBus,
    pub rpg_project: RpgProject,
    pub rpg_session: Option<RpgSession>,
    pub game_data_panel: GameDataPanelState,
    pub scene_registry: SceneRegistry,
    pub current_scene: String,
    pub sequencer: SequencerDoc,
    pub cutscene: CutscenePlayer,
    pub last_cutscene_frame: Option<CutsceneFrame>,
    pub edit_history: EditHistory,
    pub play_session: Option<PlaySessionSnapshot>,
    pub selection_set: SelectionSet,
    pub runtime_actor_positions: BTreeMap<usize, Vec3>,
    pub rpg_toasts: Vec<(String, f32)>,
    pub rpg_inventory_open: bool,
    pub rpg_active_shop: Option<String>,
    pub outliner_filter_override: Option<String>,
    pub undo_history_popup_open: bool,
    pub active_world_studio_dir: Option<PathBuf>,
    pub portal_cooldown_s: f32,
    pub play_frame_counter: u64,
    pub start_here_dismissed: bool,

    // Unified Shell Modals (Command Palette, Project & Showcase Hub, Shortcuts)
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub command_palette_selected: usize,
    pub command_palette_just_opened: bool,
    pub world_hub_open: bool,
    pub world_hub_tab: u8,
    pub shortcuts_modal_open: bool,
    pub show_welcome_on_startup: bool,

    // Loaded Blockbench `.bbmodel` models
    pub custom_models: Vec<PlacedModel>,

    // 3D Gizmo manipulation state (Move/Rotate, Grid Snap)
    pub gizmo_mode: GizmoMode,
    pub snap_step: SnapStep,
    pub gizmo: GizmoInteraction,

    // Available vanilla & custom skins for actor dropdown
    pub available_skins: Vec<String>,
    pub custom_skin_path_input: String,

    // Gameplay Rules, Behaviors & Embedded Rhai Scripting
    pub world_spawn: Vec3,
    pub scripts: ScriptRuntime,
    pub game_rules: GameRules,
    pub behaviors: BehaviorRegistry,
    pub behaviors_panel_state: BehaviorsPanelState,
    pub event_log: Vec<String>,

    // Real Block Catalog (`studio-world`)
    pub block_catalog: BlockCatalog,
    pub catalog_state: CatalogPanelState,
    pub world_gen_progress: Option<String>,

    // Live Voxel Block Editor + 9-Slot BlockState Hotbar + Backend Block Icon Atlas + Schematics
    pub voxel: VoxelEditorState,
    pub schematics: SchematicLibrary,
    pub box_select_start: Option<egui::Pos2>,
    pub box_select_current: Option<egui::Pos2>,
    pub active_trigger_recipe_preview: Option<usize>,
    pub hotbar: [Option<BlockStateSpec>; 9],
    pub selected_hotbar: usize,
    pub hotbar_settings_open: bool,
    /// Backend-filled block icon atlas map: `block_id -> (TextureId, UV Rect)`.
    pub block_icons: BTreeMap<String, (egui::TextureId, Rect)>,

    // Visual Node Graph & Narrative Runtime (`studio-logic`)
    pub logic_graph: NodeGraph,
    pub logic_editor_state: NodeEditorState,
    pub logic_runtime: GraphRuntime,
    pub logic_diagnostics: Vec<Diagnostic>,
    pub show_diagnostics_strip: bool,
    pub active_logic_dialogue: Option<DialogueView>,
    pub active_subtitle: Option<(String, f32)>,
    pub active_npc_moves: Vec<ActiveNpcMove>,

    // Animation Workbench: Auto-Key, Playback Range, Dope Sheet, Markers, Pose Library, Clip Studio, Moveset, Graph Editor, Audio
    pub auto_key: bool,
    pub play_range: (u32, u32),
    pub markers: Vec<TimelineMarker>,
    pub dope_sheet: DopeSheetState,
    pub pose_library: PoseLibrary,
    /// Reusable Animation Clip Library (Built-In starters + Global + Project `.mcanim.json` / `.bbmodel`).
    pub clip_library: AnimationClipLibrary,
    /// Data-driven Fighting / Action Moveset Library (Built-In `Brawler Starter` + Global + Project).
    pub moveset_library: MovesetLibrary,
    /// Live Play Mode per-actor animation state machines driven by Logic/Rhai/Trigger actions.
    pub actor_controllers: BTreeMap<String, ActorAnimController>,
    /// Persistent per-actor default moveset assignments (`actor_name -> moveset_id`).
    pub actor_moveset_bindings: BTreeMap<String, String>,
    /// Isolated 3D Animation Clip Studio & Fighting Dummy Moveset Stage state.
    pub anim_stage: AnimStageState,
    /// Active Play Mode combat hitboxes exposed for `studio-engine` world-space hit detection.
    pub active_play_hitboxes: Vec<crate::runtime_bridge::PlayActiveHitbox>,
    /// Per-swing hit deduplication keys `(actor, window_id, target_entity_id)` during Play Mode.
    pub play_hit_targets: std::collections::BTreeSet<(String, u64, u32)>,
    pub graph_drag: Option<GraphDragTarget>,
    pub graph_axis_filter: Option<usize>,
    pub audio_path_input: String,
    pub cached_waveforms: BTreeMap<String, AudioWaveform>,
    /// Asynchronous decode state keyed by `AudioSource::cache_key()` (populated by `studio-engine`).
    pub audio_decode_states: BTreeMap<String, AudioDecodeState>,
    /// Live Minecraft sound events indexed at runtime from the user's legal prepared resources.
    pub mc_sound_catalog: Vec<McSoundCatalogEntry>,
    pub mc_sounds_prepared: bool,
    pub mc_sound_prepare_busy: bool,
    pub mc_sound_prepare_status: Option<String>,
    pub mc_custom_dir_input: String,
    pub audio_browser: AudioBrowserUiState,

    // Legacy linear narrative state (kept working as fallback)
    pub narrative_mode: bool,
    pub active_dialogue_node: Option<usize>,
    pub trigger_armed: bool,

    // World / Shader Pack / Project / Export UI fields
    pub project_path_input: String,
    pub world_save_input: String,
    pub shader_pack_input: String,
    pub bbmodel_path_input: String,
    pub export_dir_input: String,
    pub export_fps: u32,
    pub export_encode_mp4: bool,
    pub active_shader_label: String,
    pub status_message: String,
    pub export_progress: Option<(u32, u32)>,
    pub pending_commands: Vec<StudioCommand>,

    // Cinematics, Narrative Ink, Modular Studio Overlays & Standalone Config
    pub cinematics: CinematicsState,
    pub ui_config: ExperienceUiConfig,
    pub ui_studio: UiStudioDocument,
    pub npc_world: NpcWorldState,
    pub story_script_source: String,
    pub story_script_status: String,
    pub show_main_menu: bool,
    pub standalone_mode: bool,
    /// True when the Esc pause menu is open in Standalone Game Window mode.
    pub standalone_pause_open: bool,
    /// Tracks which built-in showcase (if any) is currently loaded so "Launch Standalone Window"
    /// can spawn the exact experience in a clean dedicated game window.
    pub active_showcase: Option<StudioShowcaseKind>,
    /// Optional in-editor Play Mode gamemode override (e.g. flipping Adventure ⇄ Creative while testing).
    pub play_gamemode_override: Option<PlayGamemode>,
    pub title_card: Option<TitleCardState>,
    pub speech_bubble: Option<SpeechBubbleState>,
    /// Normalized viewport UV `[0..1, 0..1]` projected from `speech_bubble.world_pos`.
    pub speech_bubble_screen_pos: Option<egui::Pos2>,
    pub active_interaction_prompt: Option<String>,
    pub screen_fade_black: f32,
    pub screen_fade_target: f32,
    pub screen_fade_rate: f32,
    pub collectibles: Vec<CollectibleItem>,
    pub active_experience_name: String,
    /// True when Build First-Person fly mode has locked the OS cursor.
    pub fps_cursor_locked: bool,
    /// Raw scroll-wheel notch accumulator so 1 physical notch = 1 hotbar slot.
    pub scroll_accumulator: f32,
    pub hmod_name_input: String,
    pub last_exported_hmod_dir: Option<PathBuf>,
    /// Locally imported Java `.jar` content mods registered under `.local/imported-mods/`.
    pub imported_mods: Vec<ImportedModSummary>,
    /// Last Java `.jar` import result or status notice shown in Block Palette / Mods UI.
    pub java_mod_import_status: Option<String>,
    /// Active Play Mode interactive modal for a modded functional block (Container / Appliance / Generator / Computer).
    pub active_mod_overlay: Option<mod_overlays::ActiveModOverlay>,
    /// Native 1:1 GUI & pixel-art item textures loaded strictly at runtime from the user's
    /// locally cached mod `.jar`s and legal Minecraft 26.3 resources (`TextureOptions::NEAREST`).
    pub native_mod_textures: BTreeMap<String, (egui::TextureId, [u32; 2])>,
    /// Monotonic animation clock (seconds) driving native GUI flipbooks (stove fan, flames, etc.).
    pub mod_gui_anim_time_s: f32,
    /// Configurable font mode for in-game Minecraft & mod UIs (defaults to Mod Native / Minecraft Default).
    pub in_game_font_mode: mod_overlays::InGameUiFontMode,
    /// Display name of the user's loaded custom `.ttf`/`.otf` in-game font, if any.
    pub custom_in_game_font_name: Option<String>,
    /// Authentic Minecraft 26.3 default bitmap pixel font loaded at runtime from `prepared-26.3`.
    pub mc_default_bitmap_font: mod_overlays::NativeBitmapFont,
    /// Per-mod custom bitmap font overrides loaded at runtime from `assets/<ns>/font/*.json`.
    pub mod_bitmap_fonts: BTreeMap<String, mod_overlays::NativeBitmapFont>,
    /// Whether the Fase 3 Mod Subsystems & Horizon WASM Porting modal is currently open.
    pub mod_subsystems_open: bool,
    /// Cached Fase 3 subsystem porting overviews synced from `studio-engine`.
    pub mod_subsystem_plans: Vec<mod_overlays::ModSubsystemPlanView>,
    /// Transient bottom-center OSD toast `(message, seconds_remaining)` for TV channels, lightswitches, etc.
    pub mod_overlay_toast: Option<(String, f32)>,

    // Internal runtime helpers
    pre_play_primary_binding: ViewportCameraBinding,
    flash_record_time: f64,
    flash_record_accum: f64,
    last_flash_pos: Option<Vec3>,
    flash_walk_phase: f32,
}

impl Default for StudioState {
    fn default() -> Self {
        let sequence = Sequence::demo();
        let total_frames = sequence.total_frames().max(1);
        let actor_count = sequence.actors.len();
        let workspace = Workspace::Build;
        let mut workspace_docks = workspace::default_workspace_docks();
        let dock_state = std::mem::replace(
            &mut workspace_docks[workspace.index()],
            DockState::new(vec![]),
        );

        let block_catalog = BlockCatalog::builtin_fallback();
        let hotbar = default_hotbar_slots();
        let mut catalog_state = CatalogPanelState::default();
        let mut voxel = VoxelEditorState {
            enabled: true,
            ..Default::default()
        };
        if let Some(first) = &hotbar[0] {
            voxel.active_block_id = first.to_state_string();
            catalog_state.sync_from_state(&block_catalog, first.clone());
        }

        let logic_graph = demo_graph();
        let mut logic_editor_state = NodeEditorState::default();
        if let Some(first_node) = logic_graph.nodes.first() {
            logic_editor_state.select_only(first_node.id);
        }
        let logic_diagnostics = logic_graph.validate();
        let logic_runtime = GraphRuntime::new(&logic_graph);

        let primary_viewport = ViewportSlot::new(
            PRIMARY_VIEWPORT_ID,
            "Viewport 1",
            ViewportCameraBinding::EditorPerspective,
            EditorCamera::default(),
        );

        let state = Self {
            sequence,
            viewports: vec![primary_viewport],
            active_viewport_id: PRIMARY_VIEWPORT_ID,
            viewport_layout: ViewportLayoutPreset::Single,
            active_viewport_hovered: false,
            viewport_hover_ray: None,
            last_raycast_world_pos: None,
            hovered_world_block: None,
            selected_block_id: None,
            context_menu_world_pos: None,
            context_menu_screen_pos: None,
            first_person_camera: false,
            overlays: ViewportOverlays::default(),
            selection: Selection::ActorBone {
                actor: 0,
                bone: BoneId::RightArm,
            },
            active_interpolation: Interpolation::SmoothStep,
            time_of_day: 0.22,
            last_fps: 60.0,
            runtime_mode: StudioRuntimeMode::Editor,
            editor_world_paused: true,
            telemetry: LiveHorizonTelemetry::default(),
            world_projects: WorldProjectManager::default(),
            new_world_draft: NewWorldProjectDraft::default(),
            engine_overrides: EngineOverrides::vanilla_1to1(),
            summon_entity_kind: "minecraft:villager".to_string(),
            summon_entity_name: String::new(),
            mc_command_input: String::new(),
            flash_recording: false,
            flash_clip: RecordedClip::default(),
            surfer_active: false,
            surfer_engine: SurferEngine::new(IVec3::new(0, 64, 0), 777),
            doom_active: false,
            doom_engine: DoomFpsEngine::new(IVec3::new(0, 64, 0)),
            fishing_active: false,
            fishing_engine: FishingEngine::new(IVec3::new(0, 64, 0), 4242),
            sidescroller_active: false,
            sidescroller_engine: SideScrollerEngine::new(IVec3::new(0, 64, 0)),
            dungeons_active: false,
            dungeons_engine: DungeonsEngine::new(IVec3::new(0, 64, 0)),
            survivors_active: false,
            survivors_engine: SurvivorsEngine::new(IVec3::new(0, 64, 0)),
            survivors_textures: SurvivorsTextureAtlas::default(),
            pending_survivors_sounds: Vec::new(),
            pending_survivors_block_edits: Vec::new(),
            sims_active: false,
            sims_engine: SimsEngine::new(IVec3::new(0, 64, 0)),
            sims_textures: SimsTextureAtlas::default(),
            pending_sims_sounds: Vec::new(),
            pending_sims_block_edits: Vec::new(),
            wheelie_active: false,
            wheelie_engine: WheelieEngine::new(IVec3::new(0, WHEELIE_DEFAULT_ORIGIN_Y, 0)),
            pending_wheelie_sounds: Vec::new(),
            acp_chat: crate::acp_chat::AcpChatState::default(),
            cave_fall_active: false,
            cave_fall_origin: glam::IVec3::new(0, 64, 0),
            cave_fall_break_time: 6.2,
            horror_active: false,
            horror_engine: HorrorEngine::new(IVec3::new(0, 64, 0)),
            custom_gameplay: CustomGameplayConfig::default(),
            pov_horror: PovHorrorConfig::default(),
            pov_horror_runtime: PovHorrorRuntime::default(),
            pending_placed_models_reload: Vec::new(),
            entity_preview_texture: None,
            entity_preview_is_real_gpu: false,
            entity_preview_request: None,
            entity_thumbnail_textures: BTreeMap::new(),
            entity_thumbnail_requests: Vec::new(),
            dungeons_hero_preview_texture: None,
            dungeons_hero_preview_request: None,
            schematic_preview: SchematicPreviewState::default(),
            schematic_studio: SchematicStudioState::default(),
            pending_open_schematic_studio: false,
            pending_focus_tab: None,
            item_catalog: default_item_catalog(),
            painting_variants: default_painting_variants(),
            item_preview: ItemPreviewState::default(),
            item_props: Vec::new(),
            next_item_prop_id: 1,
            object_parenting: BTreeMap::new(),
            auto_snap: AutoSnapState::default(),
            physics_world: PhysicsSimWorld::new(),
            dialogue_tree: DialogueTree::demo_twine_story(),
            dialogue_tree_editor: DialogueTreeEditorState::new(),
            dialogue_tree_runtime: DialogueTreeRuntime::new(),
            dialogue_typewriter_chars: 0.0,
            dialogue_last_text_key: String::new(),
            dialogue_time_s: 0.0,
            video_export_open: false,
            video_export_width: 1920,
            video_export_height: 1080,
            video_export_fps: 60,
            video_export_aspect: AspectRatioGuide::Landscape16x9,
            video_export_start_s: 0.0,
            video_export_end_s: 6.0,
            video_export_mp4: true,
            custom_shader_error: None,
            active_cutscene_name: None,
            active_cutscene_lock_camera: false,
            active_cutscene_remaining_s: 0.0,
            entity_library: EntityLibraryState::default(),
            workbench: workbench::WorkbenchState::default(),
            audio_muted: false,
            audio_volume: 0.75,
            game_audio_music: 0.60,
            game_audio_blocks: 1.0,
            game_audio_ambient: 0.85,
            game_audio_entities: 1.0,
            audio_popup_open: false,
            workspace,
            forced_workspace: None,
            workspace_docks,
            dock_state,
            theme_applied: false,
            blackboard: Blackboard::new(),
            signal_bus: SignalBus::new(),
            rpg_project: RpgProject::default(),
            rpg_session: None,
            game_data_panel: GameDataPanelState::default(),
            scene_registry: SceneRegistry::default(),
            current_scene: String::new(),
            sequencer: SequencerDoc::default(),
            cutscene: CutscenePlayer::new(),
            last_cutscene_frame: None,
            edit_history: EditHistory::default(),
            play_session: None,
            selection_set: SelectionSet::new(),
            runtime_actor_positions: BTreeMap::new(),
            rpg_toasts: Vec::new(),
            rpg_inventory_open: false,
            rpg_active_shop: None,
            outliner_filter_override: None,
            undo_history_popup_open: false,
            active_world_studio_dir: None,
            portal_cooldown_s: 0.0,
            play_frame_counter: 0,
            start_here_dismissed: false,
            command_palette_open: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            command_palette_just_opened: false,
            world_hub_open: false,
            world_hub_tab: 0,
            shortcuts_modal_open: false,
            show_welcome_on_startup: true,
            custom_models: Vec::new(),
            gizmo_mode: GizmoMode::Rotate,
            snap_step: SnapStep::Off,
            gizmo: GizmoInteraction::default(),
            available_skins: vec![
                "steve".into(),
                "alex".into(),
                "ari".into(),
                "efe".into(),
                "kai".into(),
                "makena".into(),
                "noor".into(),
                "sunny".into(),
                "zuri".into(),
            ],
            custom_skin_path_input: String::new(),
            world_spawn: Vec3::new(-2.4, 64.0, 2.2),
            scripts: ScriptRuntime::default(),
            game_rules: GameRules::default(),
            behaviors: BehaviorRegistry::default_behaviors(),
            behaviors_panel_state: BehaviorsPanelState::default(),
            event_log: Vec::new(),
            block_catalog,
            catalog_state,
            world_gen_progress: None,
            voxel,
            schematics: SchematicLibrary::with_starters(),
            box_select_start: None,
            box_select_current: None,
            active_trigger_recipe_preview: None,
            hotbar,
            selected_hotbar: 0,
            hotbar_settings_open: false,
            block_icons: BTreeMap::new(),
            logic_graph,
            logic_editor_state,
            logic_runtime,
            logic_diagnostics,
            show_diagnostics_strip: false,
            active_logic_dialogue: None,
            active_subtitle: None,
            active_npc_moves: Vec::new(),
            auto_key: true,
            play_range: (0, total_frames),
            markers: Vec::new(),
            dope_sheet: DopeSheetState::with_defaults(actor_count),
            pose_library: PoseLibrary::default(),
            clip_library: AnimationClipLibrary::with_starters(),
            moveset_library: MovesetLibrary::with_starters(),
            actor_controllers: BTreeMap::new(),
            actor_moveset_bindings: BTreeMap::new(),
            anim_stage: AnimStageState::default(),
            active_play_hitboxes: Vec::new(),
            play_hit_targets: std::collections::BTreeSet::new(),
            graph_drag: None,
            graph_axis_filter: None,
            audio_path_input: ".local/demo_beat.wav".to_string(),
            cached_waveforms: BTreeMap::new(),
            audio_decode_states: BTreeMap::new(),
            mc_sound_catalog: Vec::new(),
            mc_sounds_prepared: false,
            mc_sound_prepare_busy: false,
            mc_sound_prepare_status: None,
            mc_custom_dir_input: String::new(),
            audio_browser: AudioBrowserUiState::default(),
            narrative_mode: false,
            active_dialogue_node: None,
            trigger_armed: true,
            project_path_input: ".local/scene_01.mcstudio.json".to_string(),
            world_save_input: String::new(),
            shader_pack_input: String::new(),
            bbmodel_path_input: String::new(),
            export_dir_input: ".local/export_cutscene".to_string(),
            export_fps: 60,
            export_encode_mp4: true,
            active_shader_label: "Vanilla (None)".to_string(),
            status_message: "Ready — MC Rust Studio (Horizon-Native)".to_string(),
            export_progress: None,
            pending_commands: Vec::new(),
            cinematics: CinematicsState::default(),
            ui_config: ExperienceUiConfig::default(),
            ui_studio: UiStudioDocument::default(),
            npc_world: NpcWorldState::default(),
            story_script_source: DEMO_CAVE_STORY.to_string(),
            story_script_status: String::new(),
            show_main_menu: false,
            standalone_mode: false,
            standalone_pause_open: false,
            active_showcase: None,
            play_gamemode_override: None,
            title_card: None,
            speech_bubble: None,
            speech_bubble_screen_pos: None,
            active_interaction_prompt: None,
            screen_fade_black: 0.0,
            screen_fade_target: 0.0,
            screen_fade_rate: 0.0,
            collectibles: Vec::new(),
            active_experience_name: "Studio World".to_string(),
            fps_cursor_locked: false,
            scroll_accumulator: 0.0,
            hmod_name_input: "My Studio Mod".to_string(),
            last_exported_hmod_dir: None,
            imported_mods: Vec::new(),
            java_mod_import_status: None,
            active_mod_overlay: None,
            native_mod_textures: BTreeMap::new(),
            mod_gui_anim_time_s: 0.0,
            in_game_font_mode: mod_overlays::InGameUiFontMode::ModNativeDefault,
            custom_in_game_font_name: None,
            mc_default_bitmap_font: mod_overlays::NativeBitmapFont::default(),
            mod_bitmap_fonts: BTreeMap::new(),
            mod_subsystems_open: false,
            mod_subsystem_plans: Vec::new(),
            mod_overlay_toast: None,
            pre_play_primary_binding: ViewportCameraBinding::EditorPerspective,
            flash_record_time: 0.0,
            flash_record_accum: 0.0,
            last_flash_pos: None,
            flash_walk_phase: 0.0,
        };
        // Keep `StudioState::default()` initialized with its clean default sandbox state
        // (do NOT call `sync_extensions_from_sequence()` here, since `sync_extensions_from_sequence()`
        // strictly isolates loaded/switched projects with empty defaults when keys are absent).
        state
    }
}

impl StudioState {
    /// Looks up a [`ViewportSlot`] by `id`.
    pub fn viewport(&self, id: ViewportId) -> Option<&ViewportSlot> {
        self.viewports.iter().find(|v| v.id == id)
    }

    /// Mutably looks up a [`ViewportSlot`] by `id`.
    pub fn viewport_mut(&mut self, id: ViewportId) -> Option<&mut ViewportSlot> {
        self.viewports.iter_mut().find(|v| v.id == id)
    }

    /// Returns the primary hero [`ViewportSlot`] (`id = 0`).
    pub fn primary_viewport(&self) -> &ViewportSlot {
        self.viewports
            .iter()
            .find(|v| v.id == PRIMARY_VIEWPORT_ID)
            .unwrap_or(&self.viewports[0])
    }

    /// Mutably returns the primary hero [`ViewportSlot`] (`id = 0`).
    pub fn primary_viewport_mut(&mut self) -> &mut ViewportSlot {
        if let Some(idx) = self
            .viewports
            .iter()
            .position(|v| v.id == PRIMARY_VIEWPORT_ID)
        {
            &mut self.viewports[idx]
        } else {
            &mut self.viewports[0]
        }
    }

    /// Returns the currently focused [`ViewportSlot`], falling back to the primary viewport.
    pub fn active_viewport(&self) -> &ViewportSlot {
        self.viewport(self.active_viewport_id)
            .unwrap_or_else(|| self.primary_viewport())
    }

    /// Mutably returns the currently focused [`ViewportSlot`], falling back to the primary viewport.
    pub fn active_viewport_mut(&mut self) -> &mut ViewportSlot {
        let id = self.active_viewport_id;
        if let Some(idx) = self.viewports.iter().position(|v| v.id == id) {
            &mut self.viewports[idx]
        } else {
            self.primary_viewport_mut()
        }
    }

    /// Returns the active viewport's [`EditorCamera`].
    pub fn active_camera(&self) -> &EditorCamera {
        &self.active_viewport().editor_camera
    }

    /// Mutably returns the active viewport's [`EditorCamera`].
    pub fn active_camera_mut(&mut self) -> &mut EditorCamera {
        &mut self.active_viewport_mut().editor_camera
    }

    /// Returns `true` if the active viewport is bound to [`ViewportCameraBinding::DirectorTimeline`].
    pub fn use_director_camera(&self) -> bool {
        self.active_viewport().camera_binding == ViewportCameraBinding::DirectorTimeline
    }

    /// Updates the active viewport's [`ViewportCameraBinding`].
    pub fn set_active_camera_binding(&mut self, binding: ViewportCameraBinding) {
        let vp = self.active_viewport_mut();
        vp.camera_binding = binding;
        if binding.is_ortho() {
            vp.show_postfx = false;
        }
    }

    /// Returns the ordered list of [`ViewportId`]s currently present in the active `dock_state`.
    pub fn open_viewport_ids(&self) -> Vec<ViewportId> {
        let mut ids = Vec::new();
        for (_, tab) in self.dock_state.iter_all_tabs() {
            if let StudioTab::Viewport(id) = *tab
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        ids
    }

    /// Ensures a `ViewportSlot` exists for `id`, preserving an existing slot if already tracked.
    fn upsert_viewport_slot(
        &mut self,
        id: ViewportId,
        title: &str,
        binding: ViewportCameraBinding,
        base_camera: EditorCamera,
    ) {
        if let Some(existing) = self.viewport_mut(id) {
            existing.title = title.to_string();
            existing.camera_binding = binding;
            existing.show_postfx = !binding.is_ortho();
        } else {
            self.viewports
                .push(ViewportSlot::new(id, title, binding, base_camera));
        }
    }

    /// Arranges `dock_state` and `viewports` cleanly into a Single, Dual, or 2×2 Quad layout
    /// while preserving all surrounding workspace panels (Outliner, Inspector, Timeline, Catalog).
    pub fn apply_viewport_layout(&mut self, preset: ViewportLayoutPreset) {
        // 1. Remove any secondary StudioTab::Viewport(id != 0) from dock_state so splits collapse cleanly.
        let secondary_ids: Vec<ViewportId> = self
            .open_viewport_ids()
            .into_iter()
            .filter(|&id| id != PRIMARY_VIEWPORT_ID)
            .collect();
        for id in secondary_ids {
            while let Some(loc) = self.dock_state.find_tab(&StudioTab::Viewport(id)) {
                self.dock_state.remove_tab(loc);
            }
        }

        // 2. Ensure Viewport(0) is present in dock_state.
        let primary_loc = match self
            .dock_state
            .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
        {
            Some(loc) => loc,
            None => {
                self.dock_state = workspace::default_dock_for(self.workspace);
                self.dock_state
                    .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
                    .expect("default workspace dock always contains primary viewport")
            }
        };

        let base_cam = self.primary_viewport().editor_camera;
        let primary_binding = if self.runtime_mode == StudioRuntimeMode::PlayInHorizon
            || (self.workspace == Workspace::Playtest && preset == ViewportLayoutPreset::Single)
        {
            ViewportCameraBinding::LiveMinecraftPlayer
        } else {
            ViewportCameraBinding::EditorPerspective
        };

        // 3. Configure ViewportSlot list and split Viewport(0)'s dock node.
        let surface_idx = primary_loc.surface;
        let vp0_node = primary_loc.node;
        let desired_ids: Vec<ViewportId> = match preset {
            ViewportLayoutPreset::Single => {
                self.upsert_viewport_slot(PRIMARY_VIEWPORT_ID, "Viewport 1", primary_binding, base_cam);
                vec![PRIMARY_VIEWPORT_ID]
            }
            ViewportLayoutPreset::DualEditorAndDirector => {
                self.upsert_viewport_slot(
                    PRIMARY_VIEWPORT_ID,
                    "Editor 3D",
                    ViewportCameraBinding::EditorPerspective,
                    base_cam,
                );
                self.upsert_viewport_slot(
                    1,
                    "Director Cam",
                    ViewportCameraBinding::DirectorTimeline,
                    base_cam,
                );
                let surface = &mut self.dock_state[surface_idx];
                let [_left, _right] =
                    surface.split_right(vp0_node, 0.5, vec![StudioTab::Viewport(1)]);
                vec![PRIMARY_VIEWPORT_ID, 1]
            }
            ViewportLayoutPreset::DualEditorAndTopOrtho => {
                self.upsert_viewport_slot(
                    PRIMARY_VIEWPORT_ID,
                    "Editor 3D",
                    ViewportCameraBinding::EditorPerspective,
                    base_cam,
                );
                self.upsert_viewport_slot(
                    1,
                    "Top Ortho",
                    ViewportCameraBinding::OrthoTop,
                    base_cam,
                );
                let surface = &mut self.dock_state[surface_idx];
                let [_left, _right] =
                    surface.split_right(vp0_node, 0.5, vec![StudioTab::Viewport(1)]);
                vec![PRIMARY_VIEWPORT_ID, 1]
            }
            ViewportLayoutPreset::QuadView => {
                self.upsert_viewport_slot(
                    PRIMARY_VIEWPORT_ID,
                    "Editor 3D",
                    ViewportCameraBinding::EditorPerspective,
                    base_cam,
                );
                self.upsert_viewport_slot(
                    1,
                    "Director Cam",
                    ViewportCameraBinding::DirectorTimeline,
                    base_cam,
                );
                self.upsert_viewport_slot(
                    2,
                    "Top Ortho",
                    ViewportCameraBinding::OrthoTop,
                    base_cam,
                );
                self.upsert_viewport_slot(
                    3,
                    "Right Ortho",
                    ViewportCameraBinding::OrthoRight,
                    base_cam,
                );
                let surface = &mut self.dock_state[surface_idx];
                // egui_dock split_* returns [old_node, new_node]
                let [left_col, right_col] =
                    surface.split_right(vp0_node, 0.5, vec![StudioTab::Viewport(1)]);
                let [_top_left, _bot_left] =
                    surface.split_below(left_col, 0.5, vec![StudioTab::Viewport(2)]);
                let [_top_right, _bot_right] =
                    surface.split_below(right_col, 0.5, vec![StudioTab::Viewport(3)]);
                vec![PRIMARY_VIEWPORT_ID, 1, 2, 3]
            }
        };

        self.viewports.retain(|v| desired_ids.contains(&v.id));
        self.viewports.sort_by_key(|v| v.id);
        if !desired_ids.contains(&self.active_viewport_id) {
            self.active_viewport_id = PRIMARY_VIEWPORT_ID;
        }
        self.viewport_layout = preset;
        self.status_message = format!("Viewport Layout: {}", preset.tooltip());
    }

    /// Switches to `next` workspace, preserving the current workspace's `DockState` layout.
    pub fn set_workspace(&mut self, next: Workspace) {
        if next == self.workspace {
            return;
        }
        let prev_idx = self.workspace.index();
        let next_idx = next.index();
        let old_dock = std::mem::replace(&mut self.dock_state, DockState::new(vec![]));
        self.workspace_docks[prev_idx] = old_dock;
        self.dock_state = std::mem::replace(
            &mut self.workspace_docks[next_idx],
            DockState::new(vec![]),
        );
        self.workspace = next;

        // Ensure every Viewport(id) referenced by the restored workspace dock has a ViewportSlot
        let base_cam = self.primary_viewport().editor_camera;
        for id in self.open_viewport_ids() {
            if self.viewport(id).is_none() {
                self.viewports.push(ViewportSlot::new(
                    id,
                    format!("Viewport {}", id + 1),
                    ViewportCameraBinding::EditorPerspective,
                    base_cam,
                ));
            }
        }
        if !self.open_viewport_ids().contains(&self.active_viewport_id) {
            self.active_viewport_id = PRIMARY_VIEWPORT_ID;
        }

        match next {
            Workspace::Build => {
                self.voxel.enabled = true;
                if self.runtime_mode == StudioRuntimeMode::Editor {
                    self.primary_viewport_mut().camera_binding =
                        ViewportCameraBinding::EditorPerspective;
                }
            }
            Workspace::Animate
            | Workspace::Logic
            | Workspace::Ui
            | Workspace::Game
            | Workspace::AiChat => {
                self.voxel.enabled = false;
                self.first_person_camera = false;
                if self.runtime_mode == StudioRuntimeMode::Editor
                    && self.primary_viewport().camera_binding
                        == ViewportCameraBinding::LiveMinecraftPlayer
                {
                    self.primary_viewport_mut().camera_binding =
                        ViewportCameraBinding::EditorPerspective;
                }
            }
            Workspace::Playtest => {
                self.voxel.enabled = false;
                self.first_person_camera = false;
                self.primary_viewport_mut().camera_binding =
                    ViewportCameraBinding::LiveMinecraftPlayer;
            }
        }
        self.status_message = format!("Workspace: {}", next.label());
    }

    /// Brings `target` tab to the front inside the active workspace's dock layout if present.
    pub fn focus_tab(&mut self, target: StudioTab) {
        if let Some(loc) = self.dock_state.find_tab(&target) {
            let _ = self.dock_state.set_active_tab(loc);
        }
    }

    /// Opens the `Ctrl+K` Command Palette modal (closing any competing editor modals) and resets query state.
    pub fn open_command_palette(&mut self) {
        self.world_hub_open = false;
        self.shortcuts_modal_open = false;
        self.close_viewport_context_menu();
        self.close_entity_library_picker();
        self.workbench.drawer_open = false;
        self.command_palette_open = true;
        self.command_palette_query.clear();
        self.command_palette_selected = 0;
        self.command_palette_just_opened = true;
    }

    /// Opens the 3-tab Project & Showcase Hub modal on `tab` (`0 = Showcases`, `1 = My Worlds`, `2 = New / Import`).
    pub fn open_world_hub(&mut self, tab: u8) {
        self.command_palette_open = false;
        self.command_palette_just_opened = false;
        self.shortcuts_modal_open = false;
        self.close_viewport_context_menu();
        self.close_entity_library_picker();
        self.workbench.drawer_open = false;
        self.world_hub_tab = tab.min(2);
        self.world_hub_open = true;
    }

    /// Opens & focuses `StudioTab::SchematicStudio` alongside `Viewport(0)` in the main center leaf
    /// without disturbing Outliner, Workbench, Inspector, or other docked workspace splits.
    pub fn open_schematic_studio(&mut self) {
        let active_name = schematic_studio::sync_studio_to_selected_schematic(self)
            .and_then(|idx| self.schematics.items.get(idx))
            .map(|s| s.name.clone());

        if let Some(loc) = self.dock_state.find_tab(&StudioTab::SchematicStudio) {
            let _ = self.dock_state.set_active_tab(loc);
        } else if let Some(vp_loc) = self
            .dock_state
            .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
        {
            if let egui_dock::Node::Leaf(leaf) =
                &mut self.dock_state[vp_loc.surface][vp_loc.node]
            {
                leaf.append_tab(StudioTab::SchematicStudio);
            }
            if let Some(loc) = self.dock_state.find_tab(&StudioTab::SchematicStudio) {
                let _ = self.dock_state.set_active_tab(loc);
            }
        } else {
            self.dock_state.push_to_first_leaf(StudioTab::SchematicStudio);
            if let Some(loc) = self.dock_state.find_tab(&StudioTab::SchematicStudio) {
                let _ = self.dock_state.set_active_tab(loc);
            }
        }

        self.schematic_studio.needs_render = true;
        self.status_message = match active_name {
            Some(name) => format!("Opened Schematic Studio: '{name}'"),
            None => "Opened Schematic & Blueprint Studio".to_string(),
        };
    }

    /// Opens `tab` if absent, focuses it if docked behind another tab, or closes it if already active
    /// (never closing the primary hero viewport).
    pub fn toggle_or_focus_tab(&mut self, tab: StudioTab) {
        if let Some(loc) = self.dock_state.find_tab(&tab) {
            if matches!(tab, StudioTab::Viewport(PRIMARY_VIEWPORT_ID)) {
                let _ = self.dock_state.set_active_tab(loc);
                return;
            }
            let already_active = matches!(
                &self.dock_state[loc.surface][loc.node],
                egui_dock::Node::Leaf(leaf) if leaf.active == loc.tab
            );
            if already_active {
                self.dock_state.remove_tab(loc);
                self.status_message = format!("Closed panel: {}", tab.panel_label());
            } else {
                let _ = self.dock_state.set_active_tab(loc);
                self.status_message = format!("Focused panel: {}", tab.panel_label());
            }
            return;
        }

        if tab == StudioTab::SchematicStudio {
            self.open_schematic_studio();
            return;
        }

        let target_leaf = self
            .dock_state
            .iter_all_nodes()
            .filter_map(|(path, node)| match node {
                egui_dock::Node::Leaf(leaf)
                    if !leaf.tabs.iter().any(|t| matches!(t, StudioTab::Viewport(_))) =>
                {
                    Some(path)
                }
                _ => None,
            })
            .last();

        if let Some(leaf_path) = target_leaf {
            if let egui_dock::Node::Leaf(leaf) =
                &mut self.dock_state[leaf_path.surface][leaf_path.node]
            {
                leaf.append_tab(tab);
            }
        } else if let Some(vp_loc) = self
            .dock_state
            .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
        {
            let surface = &mut self.dock_state[vp_loc.surface];
            let _ = surface.split_right(vp_loc.node, 0.74, vec![tab]);
        } else {
            self.dock_state.push_to_first_leaf(tab);
        }

        if let Some(loc) = self.dock_state.find_tab(&tab) {
            let _ = self.dock_state.set_active_tab(loc);
        }
        self.status_message = format!("Opened panel: {}", tab.panel_label());
    }

    /// Resets the current workspace's dock layout back to its clean default preset.
    pub fn reset_workspace_layout(&mut self) {
        self.dock_state = workspace::default_dock_for(self.workspace);
        self.viewport_layout = ViewportLayoutPreset::Single;
        self.viewports.retain(|v| v.id == PRIMARY_VIEWPORT_ID);
        if self.viewports.is_empty() {
            self.viewports.push(ViewportSlot::new(
                PRIMARY_VIEWPORT_ID,
                "Viewport 1",
                ViewportCameraBinding::EditorPerspective,
                EditorCamera::default(),
            ));
        }
        self.active_viewport_id = PRIMARY_VIEWPORT_ID;
        self.status_message = format!("Reset {} workspace layout to default", self.workspace.label());
    }

    /// Syncs all studio extensions and queues a save of the active Horizon world sidecar
    /// (or standalone `.mcstudio.json` project when not inside a world).
    pub fn trigger_save_project(&mut self) {
        self.sync_extensions_to_sequence();
        if self.telemetry.in_world {
            self.pending_commands
                .push(StudioCommand::SaveWorldStudioProject);
            self.status_message = "Saving world studio/ project data...".to_string();
        } else {
            let path = PathBuf::from(self.project_path_input.trim());
            self.status_message = format!("Saving project to {}...", path.display());
            self.pending_commands.push(StudioCommand::SaveProject(path));
        }
    }

    /// Returns a concise status-bar summary describing the active sculpting tool or object selection.
    pub fn selection_summary_label(&self) -> String {
        if self.voxel.is_sculpting() {
            let spec = self.active_block_spec();
            let raw_name = spec.id.strip_prefix("minecraft:").unwrap_or(&spec.id);
            let pretty_block: String = raw_name
                .split('_')
                .filter(|part| !part.is_empty())
                .map(|part| {
                    let mut chars = part.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut s = first.to_uppercase().to_string();
                            s.push_str(chars.as_str());
                            s
                        }
                        None => String::new(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            let tool_name = match self.voxel.tool {
                VoxelEditTool::Select => "Select",
                VoxelEditTool::Place => "Place",
                VoxelEditTool::Extrude => "Extrude",
                VoxelEditTool::WallLine => "Wall Line",
                VoxelEditTool::Break => "Break",
                VoxelEditTool::Paint => "Paint",
                VoxelEditTool::BrushSphere => "Brush",
                VoxelEditTool::BoxFill => "Box Fill",
                VoxelEditTool::Eyedropper => "Eyedrop",
                VoxelEditTool::SchematicSelect => "Region Select",
                VoxelEditTool::SchematicPaste => "Paste Schematic",
                VoxelEditTool::PlaceTrigger => "Place Trigger",
            };
            return match self.voxel.tool {
                VoxelEditTool::BrushSphere => format!(
                    "Tool: {tool_name} ({}) r={} · {pretty_block}",
                    self.voxel.brush_shape.label(),
                    self.voxel.brush_radius,
                ),
                VoxelEditTool::Extrude => format!(
                    "Tool: {tool_name} d={} · {pretty_block}",
                    self.voxel.extrude_depth,
                ),
                VoxelEditTool::WallLine => format!(
                    "Tool: {tool_name} h={} · {pretty_block}",
                    self.voxel.wall_height,
                ),
                VoxelEditTool::SchematicPaste => {
                    let schem_name = self
                        .schematics
                        .selected_schematic()
                        .map(|s| s.name.as_str())
                        .unwrap_or("None");
                    format!(
                        "Tool: {tool_name} · {schem_name} ({}°)",
                        u32::from(self.voxel.schematic_rotation % 4) * 90
                    )
                }
                _ => format!("Tool: {tool_name} · {pretty_block}"),
            };
        }

        if self.selection_set.len() > 1 {
            return format!("Sel: {} objects", self.selection_set.len());
        }

        match self.selection {
            Selection::WorldStage => "Sel: World Stage".to_string(),
            Selection::DirectorCamera => "Sel: Director Camera".to_string(),
            Selection::ActorBone { actor, bone } => {
                let actor_name = self
                    .sequence
                    .actors
                    .get(actor)
                    .map(|a| a.name.as_str())
                    .unwrap_or("Actor");
                format!("Sel: {actor_name} :: {}", bone.label())
            }
            Selection::IkTarget { actor, bone } => {
                let actor_name = self
                    .sequence
                    .actors
                    .get(actor)
                    .map(|a| a.name.as_str())
                    .unwrap_or("Actor");
                format!("Sel: IK {actor_name} :: {}", bone.label())
            }
            Selection::CustomModel(idx) => {
                let name = self
                    .custom_models
                    .get(idx)
                    .map(|m| m.model.name.as_str())
                    .unwrap_or("3D Model");
                format!("Sel: {name}")
            }
            Selection::TriggerZone => format!("Sel: Trigger · {}", self.sequence.trigger.name),
            Selection::LiveEntity(id) => {
                if let Some(ent) = self.telemetry.entities.iter().find(|e| e.id == id) {
                    let name = ent
                        .custom_name
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or(&ent.kind);
                    format!("Sel: {name}")
                } else {
                    format!("Sel: Entity #{id}")
                }
            }
            Selection::SceneLight(idx) => {
                let name = self
                    .cinematics
                    .lighting
                    .lights
                    .get(idx)
                    .map(|l| l.name.as_str())
                    .unwrap_or("Light");
                format!("Sel: {name}")
            }
            Selection::ParticleEmitter(idx) => {
                let name = self
                    .cinematics
                    .lighting
                    .emitters
                    .get(idx)
                    .map(|e| e.name.as_str())
                    .unwrap_or("Emitter");
                format!("Sel: {name}")
            }
            Selection::Interaction(idx) => {
                let name = self
                    .npc_world
                    .interactions
                    .get(idx)
                    .map(|i| i.label.as_str())
                    .unwrap_or("Interaction");
                format!("Sel: {name}")
            }
            Selection::WorldBlock(pos) => {
                let raw = self
                    .selected_block_id
                    .as_deref()
                    .unwrap_or("minecraft:block");
                let bare = raw.strip_prefix("minecraft:").unwrap_or(raw);
                format!("Sel: Block {bare} ({}, {}, {})", pos.x, pos.y, pos.z)
            }
            Selection::AudioClip(id) => {
                let name = self
                    .sequence
                    .audio_clip_by_id(id)
                    .map(|c| c.name.as_str())
                    .unwrap_or("Audio Clip");
                format!("Sel: Audio '{name}'")
            }
            Selection::AudioTrack(id) => {
                let name = self
                    .sequence
                    .audio_track_by_id(id)
                    .map(|t| t.name.as_str())
                    .unwrap_or("Audio Track");
                format!("Sel: Track '{name}'")
            }
            Selection::ItemProp(idx) => {
                let name = self
                    .item_props
                    .get(idx)
                    .map(|p| p.name.as_str())
                    .unwrap_or("Item Prop");
                format!("Sel: Item '{name}'")
            }
        }
    }

    /// Sets `selection` and `selection_set` to a single target cleanly.
    pub fn set_single_selection(&mut self, sel: Selection) {
        self.selection = sel;
        self.selection_set.set_only(sel);
    }

    /// Resolves the decoded waveform envelope for `clip` from the async decoder cache (preferred)
    /// or the legacy `cached_waveforms` map.
    pub fn waveform_for_clip(&self, clip: &studio_timeline::AudioTrackClip) -> Option<&AudioWaveform> {
        let key = clip.cache_key();
        if let Some(AudioDecodeState::Ready(wf)) = self.audio_decode_states.get(&key) {
            return Some(wf);
        }
        if !clip.path.is_empty()
            && let Some(wf) = self.cached_waveforms.get(&clip.path)
        {
            return Some(wf);
        }
        None
    }

    /// Opens and focuses the Audio & MC Sound Browser panel (optionally targeting a specific
    /// clip replacement or SFX override).
    pub fn open_audio_browser_for(
        &mut self,
        tab: AudioBrowserTab,
        picker: Option<AudioPickerTarget>,
    ) {
        self.audio_browser.active_tab = tab;
        self.audio_browser.picker_target = picker;
        if let Some(loc) = self.dock_state.find_tab(&StudioTab::AudioBrowser) {
            let _ = self.dock_state.set_active_tab(loc);
        } else {
            self.dock_state.push_to_first_leaf(StudioTab::AudioBrowser);
        }
    }

    /// Switches between [`StudioRuntimeMode::Editor`] and [`StudioRuntimeMode::PlayInHorizon`],
    /// emitting [`StudioCommand::SetRuntimeMode`] & [`StudioCommand::SetEditorPaused`] for `studio-engine`.
    pub fn set_runtime_mode(&mut self, mode: StudioRuntimeMode) {
        if self.runtime_mode == mode {
            return;
        }
        match mode {
            StudioRuntimeMode::PlayInHorizon => {
                self.pre_play_primary_binding = self.primary_viewport().camera_binding;
                self.runtime_mode = StudioRuntimeMode::PlayInHorizon;
                self.primary_viewport_mut().camera_binding =
                    ViewportCameraBinding::LiveMinecraftPlayer;
                self.active_viewport_id = PRIMARY_VIEWPORT_ID;
                self.first_person_camera = false;
                self.fps_cursor_locked = false;
                self.close_viewport_context_menu();
                self.close_entity_library_picker();
                self.command_palette_open = false;
                self.command_palette_just_opened = false;
                self.world_hub_open = false;
                self.shortcuts_modal_open = false;
                self.workbench.drawer_open = false;
                self.active_dialogue_node = None;
                self.active_logic_dialogue = None;
                self.active_subtitle = None;
                self.title_card = None;
                self.speech_bubble = None;
                self.speech_bubble_screen_pos = None;
                self.active_interaction_prompt = None;
                self.active_npc_moves.clear();
                self.play_gamemode_override = None;
                self.standalone_pause_open = false;
                self.npc_world.reset_triggers();
                for item in &mut self.collectibles {
                    item.collected = false;
                }
                self.logic_runtime.reload_graph(&self.logic_graph);
                self.sync_npc_positions_to_runtime();
                self.scripts.reset_vars();
                runtime_bridge::begin_play_session(self);

                self.pending_commands
                    .push(StudioCommand::SetRuntimeMode(StudioRuntimeMode::PlayInHorizon));
                self.pending_commands
                    .push(StudioCommand::SetEditorPaused(false));
                self.push_event_log("[play] Entered Play in Horizon (Shift+F5 returns to Editor)");
                self.dispatch_live_mc_event(LogicEvent::Start);
                self.status_message =
                    "Play in Horizon active — Shift+F5 returns to Studio Editor (state restored on Stop)"
                        .to_string();
            }
            StudioRuntimeMode::Editor => {
                if self.flash_recording {
                    self.stop_flash_recording();
                }
                self.runtime_mode = StudioRuntimeMode::Editor;
                let restored = if self.pre_play_primary_binding
                    == ViewportCameraBinding::LiveMinecraftPlayer
                    && self.workspace != Workspace::Playtest
                {
                    ViewportCameraBinding::EditorPerspective
                } else {
                    self.pre_play_primary_binding
                };
                self.primary_viewport_mut().camera_binding = restored;
                self.active_dialogue_node = None;
                self.active_logic_dialogue = None;
                self.active_subtitle = None;
                self.title_card = None;
                self.speech_bubble = None;
                self.speech_bubble_screen_pos = None;
                self.active_interaction_prompt = None;
                self.active_npc_moves.clear();
                self.play_gamemode_override = None;
                self.standalone_pause_open = false;
                self.fps_cursor_locked = false;
                self.scroll_accumulator = 0.0;

                runtime_bridge::end_play_session(self);

                self.pending_commands
                    .push(StudioCommand::SetRuntimeMode(StudioRuntimeMode::Editor));
                self.pending_commands
                    .push(StudioCommand::SetEditorPaused(self.editor_world_paused));
                self.push_event_log("[play] Returned to Studio Editor Mode");
            }
        }
    }

    pub fn enter_play_mode(&mut self) {
        self.set_runtime_mode(StudioRuntimeMode::PlayInHorizon);
    }

    pub fn exit_play_mode(&mut self) {
        self.set_runtime_mode(StudioRuntimeMode::Editor);
    }

    /// Returns the effective [`PlayGamemode`] active during Play Mode (honoring any temporary
    /// Studio Editor override toggle, otherwise falling back to the experience's authored default).
    pub fn effective_play_gamemode(&self) -> PlayGamemode {
        self.play_gamemode_override
            .unwrap_or(self.engine_overrides.play_gamemode)
    }

    /// Returns the active [`InteractKey`] for NPC and world interaction prompts.
    pub fn active_interact_key(&self) -> InteractKey {
        self.engine_overrides.interact_key
    }

    pub fn toggle_runtime_mode(&mut self) {
        match self.runtime_mode {
            StudioRuntimeMode::Editor => self.set_runtime_mode(StudioRuntimeMode::PlayInHorizon),
            StudioRuntimeMode::PlayInHorizon => self.set_runtime_mode(StudioRuntimeMode::Editor),
        }
    }

    pub fn set_editor_paused(&mut self, paused: bool) {
        self.editor_world_paused = paused;
        self.pending_commands
            .push(StudioCommand::SetEditorPaused(paused));
        self.status_message = if paused {
            "Editor World Paused (live block & entity edits still apply)".to_string()
        } else {
            "Editor World Live-Ticking (20 TPS simulation)".to_string()
        };
    }

    /// Starts recording live Horizon player motion into `self.flash_clip` at 20 Hz.
    pub fn start_flash_recording(&mut self) {
        self.flash_recording = true;
        self.flash_record_time = 0.0;
        self.flash_record_accum = 0.0;
        self.flash_walk_phase = 0.0;
        self.last_flash_pos = Some(self.telemetry.player_pos);
        self.flash_clip.clear();
        self.flash_clip.push_sample(ReplaySample {
            time: 0.0,
            position: self.telemetry.player_pos,
            yaw_deg: self.telemetry.player_yaw,
            pitch_deg: self.telemetry.player_pitch,
            walk_phase: 0.0,
            speed_norm: 0.0,
        });
        self.status_message = "Recording Flashback motion from live Horizon (20Hz)...".to_string();
    }

    /// Stops recording live Horizon player motion and preserves the clip in `self.flash_clip`.
    pub fn stop_flash_recording(&mut self) {
        if !self.flash_recording {
            return;
        }
        self.flash_clip.push_sample(ReplaySample {
            time: self.flash_record_time,
            position: self.telemetry.player_pos,
            yaw_deg: self.telemetry.player_yaw,
            pitch_deg: self.telemetry.player_pitch,
            walk_phase: self.flash_walk_phase,
            speed_norm: 0.0,
        });
        self.flash_recording = false;
        self.status_message = format!(
            "Flashback clip recorded ({:.1}s, {} samples) — click Bake to Timeline",
            self.flash_clip.duration(),
            self.flash_clip.samples.len()
        );
    }

    /// Advances or dismisses an active NarrativeCraft world-space speech bubble.
    pub fn advance_speech_bubble(&mut self) {
        if let Some(bubble) = &mut self.speech_bubble {
            if !bubble.is_fully_revealed() {
                bubble.skip_reveal();
            } else {
                self.speech_bubble = None;
                self.speech_bubble_screen_pos = None;
            }
        }
    }

    /// Resolves a Post-FX preset name (including natural phrases like `"Moody Horror Cave"`).
    pub fn resolve_postfx_preset(name: &str) -> Option<PostFxPreset> {
        if let Some(p) = PostFxPreset::from_name(name) {
            return Some(p);
        }
        let lower = name.trim().to_ascii_lowercase();
        if lower.contains("cave") || lower.contains("moody") || lower.contains("horror") {
            Some(PostFxPreset::MoodyCave)
        } else if lower.contains("cinema") || lower.contains("35mm") {
            Some(PostFxPreset::Cinema35mm)
        } else if lower.contains("vhs") || lower.contains("crt") || lower.contains("1994") {
            Some(PostFxPreset::Vhs1994)
        } else if lower.contains("glitch") || lower.contains("cyber") {
            Some(PostFxPreset::GlitchCyber)
        } else if lower.contains("ps1") || lower.contains("retro") || lower.contains("pixel") {
            Some(PostFxPreset::Ps1Retro)
        } else if lower.contains("noir") || lower.contains("mono") {
            Some(PostFxPreset::Noir)
        } else if lower.contains("clean") || lower.contains("none") || lower.contains("off") {
            Some(PostFxPreset::Clean)
        } else {
            None
        }
    }

    /// Returns the active [`BlockStateSpec`] (preserving BlockState properties such as `hanging=true`
    /// or `facing=north`).
    pub fn active_block_spec(&self) -> BlockStateSpec {
        if let Ok(parsed) = BlockStateSpec::parse(&self.voxel.active_block_id) {
            if parsed.id == self.catalog_state.current_state.id
                && parsed.props.is_empty()
                && !self.catalog_state.current_state.props.is_empty()
            {
                return self.catalog_state.current_state.clone();
            }
            parsed
        } else {
            self.catalog_state.current_state.clone()
        }
    }

    /// Selects hotbar slot `idx` (`0..9`) and updates the active voxel block & catalog state if occupied.
    pub fn select_hotbar_slot(&mut self, idx: usize) {
        let idx = idx % 9;
        self.selected_hotbar = idx;
        if let Some(spec) = self.hotbar[idx].clone() {
            self.voxel.active_block_id = spec.to_state_string();
            self.catalog_state
                .sync_from_state(&self.block_catalog, spec);
        }
    }

    /// Cycles the selected hotbar slot by `delta` (wrapping cleanly around 0..9).
    pub fn cycle_hotbar_slot(&mut self, delta: i32) {
        let next = (self.selected_hotbar as i32 + delta).rem_euclid(9) as usize;
        self.select_hotbar_slot(next);
    }

    /// Assigns `spec` into hotbar slot `idx` (`0..9`).
    pub fn assign_hotbar_slot(&mut self, idx: usize, spec: BlockStateSpec) {
        let idx = idx % 9;
        self.hotbar[idx] = Some(spec.clone());
        if self.selected_hotbar == idx {
            self.voxel.active_block_id = spec.to_state_string();
            self.catalog_state
                .sync_from_state(&self.block_catalog, spec);
        }
    }

    /// Sets the active voxel block from a full [`BlockStateSpec`], syncing the catalog inspector
    /// and updating the hotbar so BlockState properties survive into placement.
    pub fn set_active_block_spec(&mut self, spec: BlockStateSpec) {
        self.voxel.active_block_id = spec.to_state_string();
        self.catalog_state
            .sync_from_state(&self.block_catalog, spec.clone());
        if let Some(pos) = self.hotbar.iter().position(|slot| slot.as_ref() == Some(&spec)) {
            self.selected_hotbar = pos;
        } else {
            self.hotbar[self.selected_hotbar] = Some(spec);
        }
    }

    /// Sets the active voxel block from a block ID or full Minecraft block-state string.
    pub fn set_active_block(&mut self, block_state_str: String) {
        let spec = BlockStateSpec::parse(&block_state_str)
            .unwrap_or_else(|_| BlockStateSpec::new(block_state_str));
        self.set_active_block_spec(spec);
    }

    /// Applies the active voxel tool at `hit`, queuing [`StudioCommand::BulkVoxelApply`] with full
    /// Minecraft 26.3 BlockState strings, [`StudioCommand::ExtrudeFromFace`], [`StudioCommand::FloodReplaceSurface`],
    /// or [`StudioCommand::VoxelEyedrop`]. `VoxelEditTool::Select` NEVER places or modifies blocks.
    pub fn apply_voxel_tool_at_hit(&mut self, hit: VoxelHit, shift: bool, alt: bool) {
        if self.voxel.tool == VoxelEditTool::Select {
            return;
        }
        if alt || self.voxel.tool == VoxelEditTool::Eyedropper {
            self.pending_commands
                .push(StudioCommand::VoxelEyedrop(hit.block));
            return;
        }

        let spec = self.active_block_spec();
        let state_str = spec.to_state_string();
        let mirror_x = self.voxel.mirror_x;
        let mirror_z = self.voxel.mirror_z;
        let mirror_origin = self.voxel.mirror_origin;

        match self.voxel.tool {
            VoxelEditTool::Select => {}
            VoxelEditTool::Place => {
                let edits = expand_with_mirror(
                    vec![(hit.adjacent, state_str.clone())],
                    mirror_x,
                    mirror_z,
                    mirror_origin,
                );
                self.pending_commands.push(StudioCommand::BulkVoxelApply {
                    edits,
                    label: format!("Place {state_str}"),
                });
            }
            VoxelEditTool::Extrude => {
                let block_id = if shift {
                    "minecraft:air".to_string()
                } else {
                    state_str
                };
                self.pending_commands.push(StudioCommand::ExtrudeFromFace {
                    cell: hit.block,
                    normal: hit.normal,
                    depth: self.voxel.extrude_depth.clamp(1, 24),
                    coplanar: self.voxel.extrude_mode == ExtrudeMode::CoplanarRegion,
                    block_id,
                    mirror_x,
                    mirror_z,
                    mirror_origin,
                });
            }
            VoxelEditTool::WallLine => {
                let target = if shift { hit.block } else { hit.adjacent };
                if let Some(a) = self.voxel.wall_anchor.take() {
                    let cells = compute_wall_line_cells(a, target, self.voxel.wall_height);
                    let state = if shift {
                        "minecraft:air".to_string()
                    } else {
                        state_str
                    };
                    let raw_edits = cells.into_iter().map(|p| (p, state.clone())).collect();
                    let edits = expand_with_mirror(raw_edits, mirror_x, mirror_z, mirror_origin);
                    let label = format!("Wall Line ({} blocks)", edits.len());
                    self.pending_commands
                        .push(StudioCommand::BulkVoxelApply { edits, label });
                } else {
                    self.voxel.wall_anchor = Some(target);
                    self.status_message = format!(
                        "Wall Line: Start set at ({}, {}, {}) — click End point (h={})",
                        target.x, target.y, target.z, self.voxel.wall_height
                    );
                }
            }
            VoxelEditTool::Break => {
                let edits = expand_with_mirror(
                    vec![(hit.block, "minecraft:air".to_string())],
                    mirror_x,
                    mirror_z,
                    mirror_origin,
                );
                self.pending_commands.push(StudioCommand::BulkVoxelApply {
                    edits,
                    label: "Break block".to_string(),
                });
            }
            VoxelEditTool::Paint => {
                if self.voxel.paint_flood {
                    self.pending_commands
                        .push(StudioCommand::FloodReplaceSurface {
                            cell: hit.block,
                            normal: hit.normal,
                            block_id: state_str,
                        });
                } else {
                    let edits = expand_with_mirror(
                        vec![(hit.block, state_str.clone())],
                        mirror_x,
                        mirror_z,
                        mirror_origin,
                    );
                    self.pending_commands.push(StudioCommand::BulkVoxelApply {
                        edits,
                        label: format!("Paint {state_str}"),
                    });
                }
            }
            VoxelEditTool::BrushSphere => {
                let radius = self.voxel.brush_radius;
                let shape = self.voxel.brush_shape;
                let (center, state, label) = if shift {
                    (
                        hit.block,
                        "minecraft:air".to_string(),
                        format!("Carve {} r={radius}", shape.label()),
                    )
                } else {
                    (
                        hit.adjacent,
                        state_str,
                        format!("Brush {} r={radius}", shape.label()),
                    )
                };
                let raw_edits = compute_brush_cells(center, radius, shape)
                    .into_iter()
                    .map(|p| (p, state.clone()))
                    .collect();
                let edits = expand_with_mirror(raw_edits, mirror_x, mirror_z, mirror_origin);
                self.pending_commands
                    .push(StudioCommand::BulkVoxelApply { edits, label });
            }
            VoxelEditTool::BoxFill => {
                let target = if shift { hit.block } else { hit.adjacent };
                if let Some(a) = self.voxel.box_anchor.take() {
                    let cells = box_fill_cells(a, target, self.voxel.box_hollow);
                    if cells.is_empty() {
                        self.status_message = "Box Fill too large (max 8192 blocks)".to_string();
                    } else {
                        let state = if shift {
                            "minecraft:air".to_string()
                        } else {
                            state_str
                        };
                        let raw_edits = cells.into_iter().map(|p| (p, state.clone())).collect();
                        let edits =
                            expand_with_mirror(raw_edits, mirror_x, mirror_z, mirror_origin);
                        let label = format!("Box Fill ({} blocks)", edits.len());
                        self.pending_commands
                            .push(StudioCommand::BulkVoxelApply { edits, label });
                    }
                } else {
                    self.voxel.box_anchor = Some(target);
                    self.status_message = format!(
                        "Box Fill: Corner A set at ({}, {}, {}) — click Corner B",
                        target.x, target.y, target.z
                    );
                }
            }
            VoxelEditTool::Eyedropper => {}
            VoxelEditTool::SchematicSelect => {
                if self.voxel.schematic_pos1.is_none() || self.voxel.schematic_pos2.is_some() {
                    self.voxel.schematic_pos1 = Some(hit.block);
                    self.voxel.schematic_pos2 = None;
                    self.status_message = format!(
                        "Schematic Pos 1 set at ({}, {}, {}) — click Pos 2",
                        hit.block.x, hit.block.y, hit.block.z
                    );
                } else {
                    self.voxel.schematic_pos2 = Some(hit.block);
                    if let (Some(p1), Some(p2)) =
                        (self.voxel.schematic_pos1, self.voxel.schematic_pos2)
                    {
                        let sz = (p1.max(p2) - p1.min(p2)) + IVec3::ONE;
                        self.status_message = format!(
                            "Schematic Region ready: {}×{}×{} — open Schematics panel to Capture",
                            sz.x, sz.y, sz.z
                        );
                    }
                }
            }
            VoxelEditTool::SchematicPaste => {
                if let Some(schem) = self.schematics.selected_schematic().cloned() {
                    let xform = schem.transformed(
                        self.voxel.schematic_rotation,
                        self.voxel.schematic_flip_x,
                        self.voxel.schematic_flip_z,
                    );
                    let raw_edits = xform.to_world_edits(hit.adjacent, self.voxel.schematic_skip_air);
                    let edits = expand_with_mirror(raw_edits, mirror_x, mirror_z, mirror_origin);
                    let count = edits.len();
                    self.pending_commands.push(StudioCommand::BulkVoxelApply {
                        edits,
                        label: format!("Paste Schematic '{}'", schem.name),
                    });
                    self.status_message = format!(
                        "Pasted schematic '{}' ({count} blocks) at ({}, {}, {})",
                        schem.name, hit.adjacent.x, hit.adjacent.y, hit.adjacent.z
                    );
                } else {
                    self.status_message =
                        "No schematic selected — select one in the Schematics panel".to_string();
                }
            }
            VoxelEditTool::PlaceTrigger => {
                let pos = hit.adjacent.as_vec3() + Vec3::new(0.5, 1.5, 0.5);
                let idx = self.insert_trigger_zone_at(pos);
                if let Some(inter) = self.npc_world.interactions.get_mut(idx) {
                    inter.box_size = Some(Vec3::new(3.0, 3.0, 3.0));
                }
                self.sync_extensions_to_sequence();
                self.set_transform_tool(GizmoMode::Translate);
                self.status_message = format!(
                    "Placed 3×3×3 Trigger Volume @ ({:.1}, {:.1}, {:.1}) — use Move/Scale or Logic Graph",
                    pos.x, pos.y, pos.z
                );
            }
        }
    }

    pub fn toggle_first_person_camera(&mut self) {
        self.first_person_camera = !self.first_person_camera;
        if self.first_person_camera {
            self.active_viewport_mut().camera_binding = ViewportCameraBinding::EditorPerspective;
            self.status_message =
                "First-Person Fly — WASD Move | Space Up | C/Ctrl Down | Drag Look | Esc or F to exit"
                    .to_string();
        } else {
            self.fps_cursor_locked = false;
            self.status_message = "Exited First-Person Fly (Orbit Camera)".to_string();
        }
    }

    /// Switches into Pure 3D Object Selection mode without overwriting the active `gizmo_mode`
    /// (`Move` / `Rotate` / `Scale` stays preserved!), clears active voxel anchors, and exits
    /// voxel sculpting cleanly.
    pub fn enter_object_select_mode(&mut self) {
        self.voxel.tool = VoxelEditTool::Select;
        self.voxel.box_anchor = None;
        self.voxel.extrude_anchor = None;
        self.voxel.wall_anchor = None;
        if self.workspace != Workspace::Build {
            self.voxel.enabled = false;
        }
        self.status_message = format!(
            "Select Mode (V) · Gizmo: {} — click Actors, Lights, Triggers or Props in 3D",
            self.gizmo_mode.label()
        );
    }

    /// Switches cleanly to a 3D transform tool (`Move`, `Rotate`, or `Scale`), always exiting
    /// block sculpting (`VoxelEditTool::Select`) so gizmo mode switching NEVER gets trapped.
    pub fn set_transform_tool(&mut self, mode: GizmoMode) {
        self.voxel.tool = VoxelEditTool::Select;
        self.voxel.box_anchor = None;
        self.voxel.extrude_anchor = None;
        self.voxel.wall_anchor = None;
        if self.workspace != Workspace::Build {
            self.voxel.enabled = false;
        }
        self.gizmo_mode = mode;
        self.gizmo.clear_axis_lock();
        self.status_message = format!(
            "Transform Tool: {} (G=Move · R=Rotate · T=Scale)",
            mode.label()
        );
    }

    /// Duplicates the currently selected Actor, SceneLight, ParticleEmitter, Interaction,
    /// or CustomModel with a `+1.5 X` offset (undoable via `EditHistory`).
    pub fn duplicate_selected(&mut self) {
        let offset = Vec3::new(1.5, 0.0, 0.0);
        match self.selection {
            Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => {
                if let Some(mut copy) = self.sequence.actors.get(actor).cloned() {
                    self.begin_doc_edit("Duplicate Actor");
                    copy.name = format!("{} Copy", copy.name);
                    for kf in &mut copy.root_position.x.keys {
                        kf.value += offset.x;
                    }
                    let name = copy.name.clone();
                    self.sequence.actors.push(copy);
                    let new_idx = self.sequence.actors.len() - 1;
                    let new_sel = Selection::ActorBone {
                        actor: new_idx,
                        bone: BoneId::Root,
                    };
                    self.selection = new_sel;
                    self.selection_set.set_only(new_sel);
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated actor '{name}' (+1.5 X)");
                }
            }
            Selection::SceneLight(idx) => {
                if let Some(mut copy) = self.cinematics.lighting.lights.get(idx).cloned() {
                    self.begin_doc_edit("Duplicate Light");
                    let id = self.cinematics.lighting.next_id.max(1);
                    self.cinematics.lighting.next_id = id.saturating_add(1);
                    copy.id = id;
                    copy.name = format!("{} Copy", copy.name);
                    copy.position += offset;
                    let name = copy.name.clone();
                    self.cinematics.lighting.lights.push(copy);
                    let new_idx = self.cinematics.lighting.lights.len() - 1;
                    let new_sel = Selection::SceneLight(new_idx);
                    self.selection = new_sel;
                    self.selection_set.set_only(new_sel);
                    self.cinematics.lighting.selected_light = Some(new_idx);
                    self.engine_overrides.cinematics_fx = true;
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated light '{name}' (+1.5 X)");
                }
            }
            Selection::ParticleEmitter(idx) => {
                if let Some(mut copy) = self.cinematics.lighting.emitters.get(idx).cloned() {
                    self.begin_doc_edit("Duplicate Emitter");
                    let id = self.cinematics.lighting.next_id.max(1);
                    self.cinematics.lighting.next_id = id.saturating_add(1);
                    copy.id = id;
                    copy.name = format!("{} Copy", copy.name);
                    copy.position += offset;
                    let name = copy.name.clone();
                    self.cinematics.lighting.emitters.push(copy);
                    let new_idx = self.cinematics.lighting.emitters.len() - 1;
                    let new_sel = Selection::ParticleEmitter(new_idx);
                    self.selection = new_sel;
                    self.selection_set.set_only(new_sel);
                    self.engine_overrides.cinematics_fx = true;
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated emitter '{name}' (+1.5 X)");
                }
            }
            Selection::Interaction(idx) => {
                if let Some(mut copy) = self.npc_world.interactions.get(idx).cloned() {
                    self.begin_doc_edit("Duplicate Trigger");
                    let n = self.npc_world.interactions.len() + 1;
                    copy.id = format!("{}_copy_{n}", copy.id);
                    copy.event_name = format!("{}_copy_{n}", copy.event_name);
                    copy.label = format!("{} Copy", copy.label);
                    copy.position += offset;
                    copy.triggered = false;
                    let label = copy.label.clone();
                    self.npc_world.interactions.push(copy);
                    let new_idx = self.npc_world.interactions.len() - 1;
                    let new_sel = Selection::Interaction(new_idx);
                    self.selection = new_sel;
                    self.selection_set.set_only(new_sel);
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated trigger '{label}' (+1.5 X)");
                }
            }
            Selection::CustomModel(idx) => {
                if let Some(mut copy) = self.custom_models.get(idx).cloned() {
                    self.begin_doc_edit("Duplicate Model");
                    copy.model.name = format!("{} Copy", copy.model.name);
                    copy.position += offset;
                    let name = copy.model.name.clone();
                    self.custom_models.push(copy);
                    let new_idx = self.custom_models.len() - 1;
                    let new_sel = Selection::CustomModel(new_idx);
                    self.selection = new_sel;
                    self.selection_set.set_only(new_sel);
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated model '{name}' (+1.5 X)");
                }
            }
            Selection::WorldBlock(pos) => {
                let dst = pos + IVec3::Y;
                let block_id = self
                    .selected_block_id
                    .clone()
                    .filter(|b| !b.is_empty() && b != "minecraft:air")
                    .unwrap_or_else(|| self.active_block_spec().id.clone());
                self.pending_commands.push(StudioCommand::BulkVoxelApply {
                    label: format!("Duplicate Block ({}, {}, {})", dst.x, dst.y, dst.z),
                    edits: vec![(dst, block_id.clone())],
                });
                let next = Selection::WorldBlock(dst);
                self.selection = next;
                self.selection_set.set_only(next);
                self.selected_block_id = Some(block_id);
                self.status_message = format!("Duplicated block to ({}, {}, {})", dst.x, dst.y, dst.z);
            }
            Selection::AudioClip(id) => {
                if let Some(orig) = self.sequence.audio_clip_by_id(id).cloned() {
                    let dur = orig.effective_duration(
                        self.waveform_for_clip(&orig).map(|w| w.duration_secs),
                    );
                    self.begin_doc_edit("Duplicate Audio Clip");
                    let mut copy = orig;
                    copy.id = 0;
                    copy.name = format!("{} Copy", copy.name);
                    copy.start_time = (copy.start_time + dur.min(0.5)).min(self.sequence.duration);
                    let new_id = self.sequence.add_audio_clip(copy);
                    self.set_single_selection(Selection::AudioClip(new_id));
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated audio clip -> #{new_id}");
                }
            }
            Selection::ItemProp(idx) => {
                if let Some(mut copy) = self.item_props.get(idx).cloned() {
                    self.begin_doc_edit("Duplicate Item Prop");
                    let id = self.next_item_prop_id.max(1);
                    self.next_item_prop_id = id.saturating_add(1);
                    copy.id = id;
                    copy.name = format!("{} Copy", copy.name);
                    copy.position += offset;
                    copy.parent_track.clear();
                    copy.transform_track = studio_timeline::ObjectTransformTrack::default();
                    let name = copy.name.clone();
                    self.item_props.push(copy);
                    let new_idx = self.item_props.len() - 1;
                    self.set_single_selection(Selection::ItemProp(new_idx));
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Duplicated item prop '{name}' (+1.5 X)");
                }
            }
            _ => {}
        }
    }

    /// Deletes the currently selected Actor, SceneLight, ParticleEmitter, Interaction,
    /// CustomModel, or LiveEntity (undoable via `EditHistory`).
    pub fn delete_selected(&mut self) {
        match self.selection {
            Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => {
                if actor < self.sequence.actors.len() {
                    self.begin_doc_edit("Delete Actor");
                    let removed = self.sequence.actors.remove(actor);
                    self.cinematics.actor_fx.remove(&removed.name);
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted actor '{}'", removed.name);
                }
            }
            Selection::SceneLight(idx) => {
                if idx < self.cinematics.lighting.lights.len() {
                    self.begin_doc_edit("Delete Light");
                    let removed = self.cinematics.lighting.lights.remove(idx);
                    self.cinematics.lighting.selected_light = None;
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted light '{}'", removed.name);
                }
            }
            Selection::ParticleEmitter(idx) => {
                if idx < self.cinematics.lighting.emitters.len() {
                    self.begin_doc_edit("Delete Emitter");
                    let removed = self.cinematics.lighting.emitters.remove(idx);
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted emitter '{}'", removed.name);
                }
            }
            Selection::Interaction(idx) => {
                if idx < self.npc_world.interactions.len() {
                    self.begin_doc_edit("Delete Trigger");
                    let removed = self.npc_world.interactions.remove(idx);
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted trigger '{}'", removed.label);
                }
            }
            Selection::CustomModel(idx) => {
                if idx < self.custom_models.len() {
                    self.begin_doc_edit("Delete Model");
                    let removed = self.custom_models.remove(idx);
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted model '{}'", removed.model.name);
                }
            }
            Selection::LiveEntity(id) => {
                self.pending_commands.push(StudioCommand::DespawnEntity(id));
                self.telemetry.selected_entity_id = None;
                self.selection = Selection::WorldStage;
                self.selection_set.set_only(Selection::WorldStage);
                self.status_message = format!("Despawning live entity #{id}");
            }
            Selection::WorldBlock(pos) => {
                self.pending_commands.push(StudioCommand::BulkVoxelApply {
                    label: format!("Break Block ({}, {}, {})", pos.x, pos.y, pos.z),
                    edits: vec![(pos, "minecraft:air".to_string())],
                });
                self.selected_block_id = None;
                self.selection = Selection::WorldStage;
                self.selection_set.set_only(Selection::WorldStage);
                self.status_message = format!("Deleted block at ({}, {}, {})", pos.x, pos.y, pos.z);
            }
            Selection::AudioClip(id) => {
                if let Some(pos) = self.sequence.audio_clips.iter().position(|c| c.id == id) {
                    self.begin_doc_edit("Delete Audio Clip");
                    let removed = self.sequence.audio_clips.remove(pos);
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted audio clip '{}'", removed.name);
                }
            }
            Selection::AudioTrack(id) => {
                if self.sequence.audio_tracks.len() > 1
                    && let Some(pos) = self.sequence.audio_tracks.iter().position(|t| t.id == id)
                {
                    self.begin_doc_edit("Delete Audio Track");
                    let removed = self.sequence.audio_tracks.remove(pos);
                    self.sequence.audio_clips.retain(|c| c.track_id != id);
                    self.selection = Selection::WorldStage;
                    self.selection_set.set_only(Selection::WorldStage);
                    self.commit_doc_edit();
                    self.status_message = format!("Deleted audio track '{}'", removed.name);
                }
            }
            Selection::ItemProp(idx) if idx < self.item_props.len() => {
                self.begin_doc_edit("Delete Item Prop");
                let removed = self.item_props.remove(idx);
                self.selection = Selection::WorldStage;
                self.selection_set.set_only(Selection::WorldStage);
                self.sync_extensions_to_sequence();
                self.commit_doc_edit();
                self.status_message = format!("Deleted item prop '{}'", removed.name);
            }
            _ => {}
        }
    }

    /// Toggles visibility of the currently selected object (`H` shortcut, Blender style).
    pub fn toggle_hide_selected(&mut self) {
        match self.selection {
            Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => {
                if let Some(name) = self.sequence.actors.get(actor).map(|r| r.name.clone()) {
                    self.begin_doc_edit("Toggle Actor Visibility");
                    let fx = self.cinematics.actor_fx.entry(name.clone()).or_default();
                    let hiding = fx.opacity > 0.05;
                    fx.opacity = if hiding { 0.0 } else { 1.0 };
                    self.engine_overrides.cinematics_fx = true;
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = if hiding {
                        format!("Hidden actor '{name}' (Alt+H unhides all)")
                    } else {
                        format!("Unhid actor '{name}'")
                    };
                }
            }
            Selection::SceneLight(idx) => {
                if idx < self.cinematics.lighting.lights.len() {
                    self.begin_doc_edit("Toggle Light Visibility");
                    let light = &mut self.cinematics.lighting.lights[idx];
                    light.enabled = !light.enabled;
                    let name = light.name.clone();
                    let enabled = light.enabled;
                    self.engine_overrides.cinematics_fx = true;
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!(
                        "{} light '{name}'",
                        if enabled { "Unhid" } else { "Hidden" }
                    );
                }
            }
            Selection::ParticleEmitter(idx) => {
                if idx < self.cinematics.lighting.emitters.len() {
                    self.begin_doc_edit("Toggle Emitter Visibility");
                    let emitter = &mut self.cinematics.lighting.emitters[idx];
                    emitter.enabled = !emitter.enabled;
                    let name = emitter.name.clone();
                    let enabled = emitter.enabled;
                    self.engine_overrides.cinematics_fx = true;
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!(
                        "{} emitter '{name}'",
                        if enabled { "Unhid" } else { "Hidden" }
                    );
                }
            }
            Selection::Interaction(idx) => {
                if idx < self.npc_world.interactions.len() {
                    self.begin_doc_edit("Toggle Trigger Visibility");
                    let inter = &mut self.npc_world.interactions[idx];
                    inter.invisible_in_play = !inter.invisible_in_play;
                    let label = inter.label.clone();
                    let inv = inter.invisible_in_play;
                    self.sync_extensions_to_sequence();
                    self.commit_doc_edit();
                    self.status_message = format!(
                        "Trigger '{label}' play visibility: {}",
                        if inv { "Hidden" } else { "Visible" }
                    );
                }
            }
            Selection::TriggerZone => {
                self.overlays.show_trigger_zone = !self.overlays.show_trigger_zone;
                self.status_message = if self.overlays.show_trigger_zone {
                    "Trigger zones visible".to_string()
                } else {
                    "Trigger zones hidden (Alt+H unhides all)".to_string()
                };
            }
            _ => {}
        }
    }

    /// Restores visibility on all hidden actors, lights, particle emitters, and trigger overlays (`Alt+H`).
    pub fn unhide_all(&mut self) {
        self.begin_doc_edit("Unhide All");
        for fx in self.cinematics.actor_fx.values_mut() {
            if fx.opacity < 0.05 {
                fx.opacity = 1.0;
            }
        }
        for light in &mut self.cinematics.lighting.lights {
            light.enabled = true;
        }
        for emitter in &mut self.cinematics.lighting.emitters {
            emitter.enabled = true;
        }
        self.overlays.show_trigger_zone = true;
        self.sync_extensions_to_sequence();
        self.commit_doc_edit();
        self.status_message = "Unhid all scene objects".to_string();
    }

    /// Smoothly frames the active viewport camera's target and distance on the current selection (`.` / `Numpad .`).
    pub fn frame_selected_camera(&mut self) {
        let t = self.sequence.current_time;
        let (target, dist) = match self.selection {
            Selection::WorldStage => (self.world_spawn + Vec3::new(0.0, 1.5, 0.0), 14.0),
            Selection::DirectorCamera => (self.sequence.camera.sample(t).position, 7.0),
            Selection::TriggerZone => (
                self.sequence.trigger.center,
                (self.sequence.trigger.size.length() * 1.4).clamp(6.0, 32.0),
            ),
            Selection::SceneLight(idx) => self
                .evaluate_light_world_pose(idx, t as f32)
                .map(|(p, _)| (p, 8.0))
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::ParticleEmitter(idx) => self
                .evaluate_particle_world_pose(idx, t as f32)
                .map(|(p, _)| (p, 7.5))
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::Interaction(idx) => self
                .npc_world
                .interactions
                .get(idx)
                .map(|inter| {
                    let span = inter
                        .box_size
                        .map(|sz| sz.length())
                        .unwrap_or(inter.radius * 2.0);
                    (inter.position, (span * 1.5).clamp(6.0, 28.0))
                })
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::CustomModel(idx) => self
                .evaluate_custom_model_world_pose(idx, t as f32)
                .map(|(p, _)| (p + Vec3::new(0.0, 0.8, 0.0), 6.5))
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::ItemProp(idx) => self
                .evaluate_item_prop_world_pose(idx, t as f32)
                .map(|(p, _)| (p, 4.5))
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::LiveEntity(id) => self
                .telemetry
                .entities
                .iter()
                .find(|e| e.id == id)
                .map(|e| (e.pos + Vec3::new(0.0, 1.0, 0.0), 6.5))
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::ActorBone { actor, bone } => self
                .sequence
                .actors
                .get(actor)
                .map(|rig| {
                    let (_, bones) = rig.evaluate_full(t);
                    let pos = bones
                        .iter()
                        .find(|b| b.id == bone)
                        .map(|b| b.world_pivot)
                        .unwrap_or_else(|| rig.root_position.sample(t, Vec3::ZERO) + Vec3::Y);
                    (pos, 5.5)
                })
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::IkTarget { actor, bone } => self
                .sequence
                .actors
                .get(actor)
                .map(|rig| (rig.ik_target_at(bone, t), 5.5))
                .unwrap_or((self.world_spawn, 12.0)),
            Selection::WorldBlock(pos) => (pos.as_vec3() + Vec3::splat(0.5), 5.5),
            Selection::AudioClip(id) => {
                let p = self
                    .sequence
                    .audio_clip_by_id(id)
                    .and_then(|c| c.spatial_pos)
                    .map(Vec3::from)
                    .unwrap_or(self.world_spawn);
                (p, 7.0)
            }
            Selection::AudioTrack(_) => (self.world_spawn, 12.0),
        };

        let cam = self.active_camera_mut();
        cam.target = target;
        cam.distance = dist;
        self.status_message = format!(
            "Framed selection @ ({:.1}, {:.1}, {:.1})",
            target.x, target.y, target.z
        );
    }

    /// Applies Blender-style orthographic/perspective view presets on the active viewport:
    /// `1` = Front, `3` = Right, `7` = Top, `5` = Toggle Orthographic ↔ Perspective.
    pub fn set_blender_ortho_view(&mut self, view: u8) {
        let cur_binding = self.active_viewport().camera_binding;
        let next = match view {
            1 => {
                let cam = self.active_camera_mut();
                cam.yaw = 0.0;
                cam.pitch = 0.0;
                ViewportCameraBinding::OrthoFront
            }
            3 => {
                let cam = self.active_camera_mut();
                cam.yaw = FRAC_PI_2;
                cam.pitch = 0.0;
                ViewportCameraBinding::OrthoRight
            }
            7 => {
                let cam = self.active_camera_mut();
                cam.yaw = 0.0;
                cam.pitch = FRAC_PI_2;
                ViewportCameraBinding::OrthoTop
            }
            5 => {
                if cur_binding.is_ortho() {
                    ViewportCameraBinding::EditorPerspective
                } else {
                    ViewportCameraBinding::OrthoFront
                }
            }
            _ => return,
        };
        self.set_active_camera_binding(next);
        self.status_message = format!("Viewport Camera: {}", next.label());
    }

    /// Finds an existing `OnTriggerEnter` / `OnNpcInteract` node matching `npc_world.interactions[idx]`,
    /// or creates one wired to a starter action node, selects it, switches to `Workspace::Logic`,
    /// and focuses `StudioTab::NodeGraph`.
    pub fn open_or_wire_interaction_in_logic_graph(&mut self, idx: usize) {
        let Some(inter) = self.npc_world.interactions.get(idx).cloned() else {
            return;
        };

        let existing_id = match &inter.kind {
            InteractionKind::NpcTalk { npc_name } => {
                let short = Self::actor_short_id(npc_name);
                self.logic_graph.nodes.iter().find_map(|n| match &n.kind {
                    NodeKind::OnNpcInteract { npc }
                        if npc.eq_ignore_ascii_case(npc_name)
                            || (!short.is_empty() && Self::actor_short_id(npc) == short) =>
                    {
                        Some(n.id)
                    }
                    _ => None,
                })
            }
            _ => {
                let ev = inter.event_name.trim();
                self.logic_graph.nodes.iter().find_map(|n| match &n.kind {
                    NodeKind::OnTriggerEnter { zone }
                        if !ev.is_empty() && zone.eq_ignore_ascii_case(ev) =>
                    {
                        Some(n.id)
                    }
                    _ => None,
                })
            }
        };

        let target_node_id = if let Some(id) = existing_id {
            id
        } else {
            self.begin_doc_edit("Wire Trigger in Logic Graph");
            let base_y = self
                .logic_graph
                .nodes
                .iter()
                .map(|n| n.pos[1])
                .fold(80.0f32, f32::max)
                + 180.0;
            let (ev_node, act_node) = match &inter.kind {
                InteractionKind::NpcTalk { npc_name } => {
                    let speaker = if npc_name.trim().is_empty() {
                        inter.label.clone()
                    } else {
                        npc_name.clone()
                    };
                    let ev = self.logic_graph.add_node(
                        [80.0, base_y],
                        NodeKind::OnNpcInteract {
                            npc: speaker.clone(),
                        },
                    );
                    let dlg = self.logic_graph.add_node(
                        [380.0, base_y],
                        NodeKind::Dialogue {
                            speaker,
                            portrait_skin: "steve".to_string(),
                            text: format!("Hello from {}!", inter.label),
                        },
                    );
                    (ev, dlg)
                }
                _ => {
                    let zone = if inter.event_name.trim().is_empty() {
                        inter.id.clone()
                    } else {
                        inter.event_name.clone()
                    };
                    let ev = self.logic_graph.add_node(
                        [80.0, base_y],
                        NodeKind::OnTriggerEnter { zone },
                    );
                    let sub = self.logic_graph.add_node(
                        [380.0, base_y],
                        NodeKind::ShowSubtitle {
                            text: format!("Entered {}", inter.label),
                            seconds: 3.0,
                        },
                    );
                    (ev, sub)
                }
            };
            let _ = self.logic_graph.connect((ev_node, 0), (act_node, 0));
            self.logic_diagnostics = self.logic_graph.validate();
            self.logic_runtime.reload_graph(&self.logic_graph);
            self.sync_extensions_to_sequence();
            self.commit_doc_edit();
            ev_node
        };

        self.logic_editor_state.select_only(target_node_id);
        self.logic_editor_state.request_frame_all();
        self.set_workspace(Workspace::Logic);
        self.focus_tab(StudioTab::NodeGraph);
        self.status_message = format!("Wired '{}' in Node Graph", inter.label);
    }

    /// Test-fires an interaction's actions (including `PasteSchematic`, `PlayAnimation`,
    /// `LogicEvent`, `mc_command`, and `rhai_snippet`) directly from the Editor or Inspector.
    pub fn execute_interaction_actions(&mut self, idx: usize) {
        let Some(inter) = self.npc_world.interactions.get(idx).cloned() else {
            return;
        };
        match &inter.kind {
            InteractionKind::NpcTalk { npc_name } => {
                self.interact_with_npc(npc_name);
            }
            _ => {
                if !inter.event_name.is_empty() {
                    self.dispatch_live_mc_event(LogicEvent::TriggerEnter {
                        zone: inter.event_name.clone(),
                        entity: "player".to_string(),
                    });
                }
            }
        }
        if inter.has_actions() {
            self.execute_trigger_actions(&inter.actions, inter.position);
        }
        if inter.has_mc_command() {
            self.pending_commands
                .push(StudioCommand::RunMcCommand(inter.mc_command.clone()));
        }
        if inter.has_rhai_snippet() {
            let effs = self.scripts.eval_snippet(&inter.rhai_snippet);
            if !effs.is_empty() {
                self.apply_script_effects(effs);
            }
        }
        self.push_event_log(format!("[trigger/test] Executed '{}'", inter.label));
        self.status_message = format!("Test-fired trigger '{}'", inter.label);
    }

    /// Returns the currently open 3D Viewport right-click context menu state, if both world & screen anchors are set.
    pub fn viewport_context_menu(&self) -> Option<ViewportContextMenuState> {
        Some(ViewportContextMenuState {
            world_pos: self.context_menu_world_pos?,
            screen_pos: self.context_menu_screen_pos?,
        })
    }

    /// Opens the 3D Viewport right-click context menu anchored at `(world_pos, screen_pos)`.
    pub fn open_viewport_context_menu(&mut self, world_pos: Vec3, screen_pos: egui::Pos2) {
        self.close_entity_library_picker();
        self.context_menu_world_pos = Some(world_pos);
        self.context_menu_screen_pos = Some(screen_pos);
    }

    /// Closes any open 3D Viewport right-click context menu.
    pub fn close_viewport_context_menu(&mut self) {
        self.context_menu_world_pos = None;
        self.context_menu_screen_pos = None;
    }

    /// Opens the floating searchable Entity & 3D Model Library modal bound to `(world_pos, screen_pos)`.
    pub fn open_entity_library_picker(&mut self, world_pos: Vec3, screen_pos: egui::Pos2) {
        self.close_viewport_context_menu();
        self.entity_library.open_picker_at(world_pos, screen_pos);
    }

    /// Closes the floating Entity & 3D Model Library modal.
    pub fn close_entity_library_picker(&mut self) {
        self.entity_library.close_picker();
    }

    /// Opens the floating Creation Workbench drawer, optionally selecting `category` and binding
    /// a world-space spawn `anchor`.
    pub fn open_workbench(
        &mut self,
        category: Option<WorkbenchCategory>,
        anchor: Option<Vec3>,
    ) {
        self.close_viewport_context_menu();
        self.close_entity_library_picker();
        if let Some(cat) = category {
            self.workbench.category = cat;
        }
        self.workbench.drawer_anchor = anchor;
        self.workbench.drawer_open = true;
    }

    /// Applies edit-history and camera-focus signals emitted by Workbench / Quick Create widgets.
    pub fn apply_ui_outcome(&mut self, outcome: UiOutcome) {
        if let Some(label) = outcome.begin_edit {
            self.begin_doc_edit(label);
        }
        if outcome.commit_edit {
            self.commit_doc_edit();
        }
        if let Some(focus_pos) = outcome.focus {
            self.active_camera_mut().target = focus_pos;
        }
    }

    /// Updates Master audio settings (Studio + live Minecraft Game Audio) and emits
    /// [`StudioCommand::SetAudioConfig`] + [`StudioCommand::SetGameAudioConfig`].
    pub fn set_audio_config(&mut self, muted: bool, volume: f32) {
        let clamped = volume.clamp(0.0, 1.0);
        self.audio_muted = muted;
        self.audio_volume = clamped;
        self.pending_commands.push(StudioCommand::SetAudioConfig {
            muted,
            volume: clamped,
        });
        self.push_game_audio_command();
        self.status_message = if muted {
            "Audio (Studio + Game): Muted".to_string()
        } else {
            format!("Audio (Studio + Game): {:.0}%", clamped * 100.0)
        };
    }

    /// Updates live Horizon Minecraft 26.3 per-category audio volumes (Music, Blocks & Mods,
    /// Ambient & Weather, Entities & Player) and syncs immediately to Horizon's sound engine.
    pub fn set_game_audio_categories(
        &mut self,
        music: f32,
        blocks: f32,
        ambient: f32,
        entities: f32,
    ) {
        self.game_audio_music = music.clamp(0.0, 1.0);
        self.game_audio_blocks = blocks.clamp(0.0, 1.0);
        self.game_audio_ambient = ambient.clamp(0.0, 1.0);
        self.game_audio_entities = entities.clamp(0.0, 1.0);
        self.push_game_audio_command();
    }

    /// Emits [`StudioCommand::SetGameAudioConfig`] reflecting current Master/Mute & categories.
    pub fn push_game_audio_command(&mut self) {
        let master = if self.audio_muted {
            0.0
        } else {
            self.audio_volume.clamp(0.0, 1.0)
        };
        self.pending_commands.push(StudioCommand::SetGameAudioConfig {
            master,
            music: self.game_audio_music.clamp(0.0, 1.0),
            blocks: self.game_audio_blocks.clamp(0.0, 1.0),
            ambient: self.game_audio_ambient.clamp(0.0, 1.0),
            entities: self.game_audio_entities.clamp(0.0, 1.0),
        });
    }

    /// Computes the world-space placement coordinate used when spawning from the docked
    /// `Entity Library` panel (raycast hit -> hovered voxel -> live player -> camera target).
    pub fn entity_library_panel_spawn_pos(&self) -> Vec3 {
        if let Some(p) = self.last_raycast_world_pos
            && p.is_finite()
        {
            return p;
        }
        if let Some(hit) = self.voxel.hovered {
            return hit.adjacent.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
        }
        if self.telemetry.in_world && self.runtime_mode == StudioRuntimeMode::PlayInHorizon {
            return self.telemetry.player_pos;
        }
        self.default_insert_anchor()
    }

    /// Spawns an [`EntityLibraryEntry`] at `world_pos` using the active options in `self.entity_library`
    /// (`custom_name`, `spawn_no_ai`, `attach_talk_trigger`) and records it in `recent_ids`.
    pub fn spawn_from_entity_library(&mut self, entry: &EntityLibraryEntry, world_pos: Vec3) {
        self.entity_library.record_recent(entry.id);
        let custom_trimmed = self.entity_library.custom_name.trim().to_string();
        let custom_opt = if custom_trimmed.is_empty() {
            None
        } else {
            Some(custom_trimmed.clone())
        };
        let no_ai = self.entity_library.spawn_no_ai;
        let attach_dialogue = self.entity_library.attach_talk_trigger;

        match entry.spawn_kind {
            EntitySpawnKind::AnimatedActor(skin) => {
                let idx = self.insert_animated_actor_at(skin, world_pos);
                if let Some(ref cname) = custom_opt
                    && let Some(actor) = self.sequence.actors.get_mut(idx)
                {
                    actor.name = cname.clone();
                    self.status_message = format!(
                        "Inserted Animated Actor '{cname}' @ ({:.1}, {:.1}, {:.1})",
                        world_pos.x, world_pos.y, world_pos.z
                    );
                }
                if attach_dialogue {
                    let npc_name = self
                        .sequence
                        .actors
                        .get(idx)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| entry.display_name.to_string());
                    self.insert_npc_talk_interaction_at(&npc_name, world_pos);
                }
            }
            EntitySpawnKind::BuiltinProp(prop_kind) => {
                let idx = self.insert_builtin_prop_at(prop_kind, world_pos);
                if let Some(ref cname) = custom_opt
                    && let Some(placed) = self.custom_models.get_mut(idx)
                {
                    placed.model.name = cname.clone();
                    self.status_message = format!(
                        "Inserted 3D Prop '{cname}' @ ({:.1}, {:.1}, {:.1})",
                        world_pos.x, world_pos.y, world_pos.z
                    );
                }
                if attach_dialogue {
                    let label = custom_opt
                        .as_deref()
                        .unwrap_or(entry.display_name)
                        .to_string();
                    self.insert_npc_talk_interaction_at(&label, world_pos);
                }
            }
            EntitySpawnKind::HorizonMob(mc_id) => {
                self.pending_commands.push(StudioCommand::SummonEntityEx {
                    kind: mc_id.to_string(),
                    custom_name: custom_opt.clone(),
                    pos: world_pos,
                    no_ai,
                    attach_dialogue,
                });
                let label = custom_opt.as_deref().unwrap_or(entry.display_name);
                let ai_tag = if no_ai { "NoAI" } else { "Live AI" };
                self.push_event_log(format!(
                    "[summon] {mc_id} '{label}' ({ai_tag}) @ ({:.1}, {:.1}, {:.1})",
                    world_pos.x, world_pos.y, world_pos.z
                ));
                if attach_dialogue {
                    self.insert_npc_talk_interaction_at(label, world_pos);
                    self.status_message = format!(
                        "Summoned {label} ({mc_id}, {ai_tag}) + [F] Talk @ ({:.1}, {:.1}, {:.1})",
                        world_pos.x, world_pos.y, world_pos.z
                    );
                } else {
                    self.status_message = format!(
                        "Summoned {label} ({mc_id}, {ai_tag}) @ ({:.1}, {:.1}, {:.1})",
                        world_pos.x, world_pos.y, world_pos.z
                    );
                }
            }
        }
    }

    /// Clones a loaded custom Blockbench `.bbmodel` from `self.custom_models[source_idx]` at `world_pos`.
    pub fn spawn_custom_model_clone_at(
        &mut self,
        source_idx: usize,
        world_pos: Vec3,
    ) -> Option<usize> {
        let template = self.custom_models.get(source_idx)?.clone();
        let mut model = template.model;
        let custom_trimmed = self.entity_library.custom_name.trim().to_string();
        if !custom_trimmed.is_empty() {
            model.name = custom_trimmed;
        }
        let name = model.name.clone();
        let slug: String = name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        self.entity_library.record_recent(format!("bbmodel:{slug}"));

        self.custom_models.push(PlacedModel {
            model,
            position: world_pos,
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            source_path: None,
            texture_slot: template.texture_slot,
            parent_track: studio_timeline::ParentConstraintTrack::default(),
            transform_track: studio_timeline::ObjectTransformTrack::default(),
            bone_tracks: BTreeMap::new(),
        });
        let idx = self.custom_models.len() - 1;
        self.selection = Selection::CustomModel(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        if self.entity_library.attach_talk_trigger {
            self.insert_npc_talk_interaction_at(&name, world_pos);
        }
        self.status_message = format!(
            "Placed Custom Model '{name}' @ ({:.1}, {:.1}, {:.1})",
            world_pos.x, world_pos.y, world_pos.z
        );
        Some(idx)
    }

    /// Returns a sensible world-space insertion anchor for Outliner quick-add buttons
    /// (active viewport camera focus, falling back to `world_spawn`).
    pub fn default_insert_anchor(&self) -> Vec3 {
        let target = self.active_camera().target;
        if target.is_finite() && target.length_squared() > 1e-4 {
            target
        } else {
            self.world_spawn
        }
    }

    /// Inserts a warm 2800K Point Light at `pos + Vec3::Y * 1.5`, enables `cinematics_fx`,
    /// selects `Selection::SceneLight(idx)`, and activates the 3D Translate Gizmo.
    pub fn insert_warm_point_light_at(&mut self, pos: Vec3) -> usize {
        let light_pos = pos + Vec3::Y * 1.5;
        let id = self.cinematics.lighting.next_id.max(1);
        self.cinematics.lighting.next_id = id.saturating_add(1);
        let light = SceneLight {
            id,
            name: format!("Warm Point {id}"),
            enabled: true,
            kind: LightKind::Point,
            position: light_pos,
            color_rgb: kelvin_to_rgb(2800.0),
            kelvin: 2800.0,
            use_kelvin: true,
            intensity: 1.6,
            range: 14.0,
            volumetric_cone: false,
            volumetric_opacity: 0.25,
        };
        self.cinematics.lighting.lights.push(light);
        let idx = self.cinematics.lighting.lights.len() - 1;
        self.cinematics.lighting.selected_light = Some(idx);
        self.engine_overrides.cinematics_fx = true;
        self.selection = Selection::SceneLight(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted Warm Point Light (2800K) @ ({:.1}, {:.1}, {:.1})",
            light_pos.x, light_pos.y, light_pos.z
        );
        idx
    }

    /// Inserts a bright Neon Cyan Point Light at `pos + Vec3::Y * 1.5`, selects it, and shows its 3D Move Gizmo.
    pub fn insert_neon_cyan_point_light_at(&mut self, pos: Vec3) -> usize {
        let light_pos = pos + Vec3::Y * 1.5;
        let id = self.cinematics.lighting.next_id.max(1);
        self.cinematics.lighting.next_id = id.saturating_add(1);
        let light = SceneLight {
            id,
            name: format!("Neon Cyan {id}"),
            enabled: true,
            kind: LightKind::Point,
            position: light_pos,
            color_rgb: [0.16, 0.94, 1.0],
            kelvin: 9000.0,
            use_kelvin: false,
            intensity: 1.85,
            range: 16.0,
            volumetric_cone: false,
            volumetric_opacity: 0.25,
        };
        self.cinematics.lighting.lights.push(light);
        let idx = self.cinematics.lighting.lights.len() - 1;
        self.cinematics.lighting.selected_light = Some(idx);
        self.engine_overrides.cinematics_fx = true;
        self.selection = Selection::SceneLight(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted Neon Cyan Point Light @ ({:.1}, {:.1}, {:.1})",
            light_pos.x, light_pos.y, light_pos.z
        );
        idx
    }

    /// Inserts a downward Cinema 4D Volumetric Spotlight at `pos + Vec3::Y * 4.5` pointing straight at `pos`.
    pub fn insert_volumetric_spotlight_at(&mut self, pos: Vec3) -> usize {
        let light_pos = pos + Vec3::Y * 4.5;
        let dir = (pos - light_pos).normalize_or_zero();
        let dir = if dir.length_squared() < 1e-6 {
            -Vec3::Y
        } else {
            dir
        };
        let id = self.cinematics.lighting.next_id.max(1);
        self.cinematics.lighting.next_id = id.saturating_add(1);
        let light = SceneLight {
            id,
            name: format!("Volumetric Spot {id}"),
            enabled: true,
            kind: LightKind::Spot {
                direction: dir,
                inner_angle_deg: 18.0,
                outer_angle_deg: 36.0,
            },
            position: light_pos,
            color_rgb: kelvin_to_rgb(5400.0),
            kelvin: 5400.0,
            use_kelvin: true,
            intensity: 1.85,
            range: 20.0,
            volumetric_cone: true,
            volumetric_opacity: 0.32,
        };
        self.cinematics.lighting.lights.push(light);
        let idx = self.cinematics.lighting.lights.len() - 1;
        self.cinematics.lighting.selected_light = Some(idx);
        self.engine_overrides.cinematics_fx = true;
        self.selection = Selection::SceneLight(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted Volumetric Spotlight @ ({:.1}, {:.1}, {:.1})",
            light_pos.x, light_pos.y, light_pos.z
        );
        idx
    }

    /// Inserts a 3D [`studio_cinematics::ParticleEmitter`] of `kind` at `pos + Vec3::Y * 0.5` and selects it.
    pub fn insert_particle_emitter_at(&mut self, kind: ParticleKind, pos: Vec3) -> usize {
        let emit_pos = pos + Vec3::Y * 0.5;
        let idx = self.cinematics.lighting.add_emitter(kind, emit_pos);
        self.engine_overrides.cinematics_fx = true;
        self.selection = Selection::ParticleEmitter(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted {} Emitter @ ({:.1}, {:.1}, {:.1})",
            kind.label(),
            emit_pos.x,
            emit_pos.y,
            emit_pos.z
        );
        idx
    }

    /// Appends a new animatable Minecraft actor (`RigTrack`) with `skin` keyframed at `pos`,
    /// selects `Selection::ActorBone { actor, bone: BoneId::Root }`, and activates Move mode.
    pub fn insert_animated_actor_at(&mut self, skin: &str, pos: Vec3) -> usize {
        let skin_lower = skin.trim().to_ascii_lowercase();
        let n = self.sequence.actors.len() + 1;
        let (pretty_skin, palette) = rig_palette_for_skin(&skin_lower);
        let mut rig = RigTrack {
            name: format!("{pretty_skin}_{n:02}"),
            skin_name: if skin_lower.is_empty() {
                "steve".to_string()
            } else {
                skin_lower
            },
            palette,
            bendable_limbs: true,
            ..Default::default()
        };
        rig.root_position
            .set_key(0.0, pos, Interpolation::SmoothStep);
        if self.sequence.current_time > 1e-4 {
            rig.root_position
                .set_key(self.sequence.current_time, pos, Interpolation::SmoothStep);
        }
        rig.set_bone_rotation(
            BoneId::RightArm,
            0.0,
            Vec3::new(-14.0, 0.0, 6.0),
            Interpolation::SmoothStep,
        );
        rig.set_bone_rotation(
            BoneId::LeftArm,
            0.0,
            Vec3::new(-10.0, 0.0, -6.0),
            Interpolation::SmoothStep,
        );
        let name = rig.name.clone();
        self.sequence.actors.push(rig);
        let idx = self.sequence.actors.len() - 1;
        self.selection = Selection::ActorBone {
            actor: idx,
            bone: BoneId::Root,
        };
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.status_message = format!(
            "Inserted Animated Actor '{name}' @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
        idx
    }

    /// Inserts a built-in multi-cube 3D [`CustomModel`] prop at `pos` and selects `Selection::CustomModel(idx)`.
    pub fn insert_builtin_prop_at(&mut self, kind: BuiltinPropKind, pos: Vec3) -> usize {
        let model = build_builtin_prop_model(kind);
        let name = model.name.clone();
        self.custom_models.push(PlacedModel {
            model,
            position: pos,
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            source_path: None,
            texture_slot: None,
            parent_track: studio_timeline::ParentConstraintTrack::default(),
            transform_track: studio_timeline::ObjectTransformTrack::default(),
            bone_tracks: BTreeMap::new(),
        });
        let idx = self.custom_models.len() - 1;
        self.selection = Selection::CustomModel(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.status_message = format!(
            "Inserted 3D Prop '{name}' @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
        idx
    }

    /// Inserts a standalone 3D Minecraft Item Prop (`SceneItemProp`) at `pos` and returns its index.
    pub fn insert_item_prop_at(
        &mut self,
        item_id: &str,
        pos: Vec3,
        is_3d: bool,
        bounce: bool,
        spin: bool,
    ) -> usize {
        let normalized = normalize_item_id(item_id);
        let id = self.next_item_prop_id.max(1);
        self.next_item_prop_id = id.saturating_add(1);
        let name = pretty_item_display_name(&normalized);
        self.item_props.push(SceneItemProp {
            id,
            name,
            item_id: normalized,
            position: pos,
            rotation_deg: Vec3::ZERO,
            scale: 1.0,
            is_3d,
            bounce,
            spin,
            parent_track: studio_timeline::ParentConstraintTrack::default(),
            transform_track: studio_timeline::ObjectTransformTrack::default(),
        });
        let idx = self.item_props.len() - 1;
        self.selection = Selection::ItemProp(idx);
        self.selection_set.set_only(Selection::ItemProp(idx));
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        idx
    }

    /// Canonical `object_parenting` key for a [`SceneLight`] (`"light:<id>"`).
    pub fn object_parenting_key_for_light(light_id: u32) -> String {
        format!("light:{light_id}")
    }

    /// Canonical `object_parenting` key for a [`studio_cinematics::ParticleEmitter`] (`"particle:<id>"`).
    pub fn object_parenting_key_for_particle(emitter_id: u32) -> String {
        format!("particle:{emitter_id}")
    }

    /// Evaluates the world-space `(position, rotation_deg)` of `item_props[idx]` at `time_s`.
    pub fn evaluate_item_prop_world_pose(&self, idx: usize, time_s: f32) -> Option<(Vec3, Vec3)> {
        let prop = self.item_props.get(idx)?;
        Some(studio_timeline::evaluate_attached_transform(
            prop.position,
            prop.rotation_deg,
            &prop.transform_track,
            &prop.parent_track,
            &self.sequence,
            time_s,
        ))
    }

    /// Evaluates the world-space `(position, rotation_deg)` of `custom_models[idx]` at `time_s`.
    pub fn evaluate_custom_model_world_pose(&self, idx: usize, time_s: f32) -> Option<(Vec3, Vec3)> {
        let model = self.custom_models.get(idx)?;
        Some(studio_timeline::evaluate_attached_transform(
            model.position,
            model.rotation_deg,
            &model.transform_track,
            &model.parent_track,
            &self.sequence,
            time_s,
        ))
    }

    /// Evaluates the world-space `(position, rotation_deg)` of `cinematics.lighting.lights[idx]` at `time_s`.
    pub fn evaluate_light_world_pose(&self, idx: usize, time_s: f32) -> Option<(Vec3, Vec3)> {
        let light = self.cinematics.lighting.lights.get(idx)?;
        let key = Self::object_parenting_key_for_light(light.id);
        if let Some((parent_track, transform_track)) = self.object_parenting.get(&key) {
            Some(studio_timeline::evaluate_attached_transform(
                light.position,
                Vec3::ZERO,
                transform_track,
                parent_track,
                &self.sequence,
                time_s,
            ))
        } else {
            Some((light.position, Vec3::ZERO))
        }
    }

    /// Evaluates the world-space `(position, rotation_deg)` of `cinematics.lighting.emitters[idx]` at `time_s`.
    pub fn evaluate_particle_world_pose(&self, idx: usize, time_s: f32) -> Option<(Vec3, Vec3)> {
        let emitter = self.cinematics.lighting.emitters.get(idx)?;
        let key = Self::object_parenting_key_for_particle(emitter.id);
        if let Some((parent_track, transform_track)) = self.object_parenting.get(&key) {
            Some(studio_timeline::evaluate_attached_transform(
                emitter.position,
                Vec3::ZERO,
                transform_track,
                parent_track,
                &self.sequence,
                time_s,
            ))
        } else {
            Some((emitter.position, Vec3::ZERO))
        }
    }

    /// Shared world-pose evaluator for any parentable scene object (`ItemProp`, `CustomModel`,
    /// `SceneLight`, `ParticleEmitter`) at `time_s` so `viewport.rs`, `gizmo.rs`, and `studio-engine`
    /// evaluate 100% identical transforms.
    pub fn evaluate_scene_object_world_pose(
        &self,
        sel: Selection,
        time_s: f32,
    ) -> Option<(Vec3, Vec3)> {
        match sel {
            Selection::ItemProp(idx) => self.evaluate_item_prop_world_pose(idx, time_s),
            Selection::CustomModel(idx) => self.evaluate_custom_model_world_pose(idx, time_s),
            Selection::SceneLight(idx) => self.evaluate_light_world_pose(idx, time_s),
            Selection::ParticleEmitter(idx) => self.evaluate_particle_world_pose(idx, time_s),
            _ => None,
        }
    }

    /// Zero-jump 1-click `"Grab with nearest hand"` at `self.sequence.current_time` for any
    /// parentable scene object (`ItemProp`, `CustomModel`, `SceneLight`, `ParticleEmitter`).
    pub fn grab_selection_with_nearest_hand(
        &mut self,
        sel: Selection,
    ) -> Result<(String, BoneId), String> {
        let time_s = self.sequence.current_time as f32;
        let label = match sel {
            Selection::ItemProp(idx) => self
                .item_props
                .get(idx)
                .map(|p| p.name.clone())
                .ok_or_else(|| "Item prop not found".to_string())?,
            Selection::CustomModel(idx) => self
                .custom_models
                .get(idx)
                .map(|m| m.model.name.clone())
                .ok_or_else(|| "3D model not found".to_string())?,
            Selection::SceneLight(idx) => self
                .cinematics
                .lighting
                .lights
                .get(idx)
                .map(|l| l.name.clone())
                .ok_or_else(|| "Light not found".to_string())?,
            Selection::ParticleEmitter(idx) => self
                .cinematics
                .lighting
                .emitters
                .get(idx)
                .map(|e| e.name.clone())
                .ok_or_else(|| "Particle emitter not found".to_string())?,
            _ => return Err("Selection does not support parenting".to_string()),
        };

        self.begin_doc_edit(format!("Grab '{label}' with nearest hand"));
        let res = match sel {
            Selection::ItemProp(idx) => {
                let prop = &mut self.item_props[idx];
                studio_timeline::grab_with_nearest_hand(
                    prop.position,
                    prop.rotation_deg,
                    &mut prop.transform_track,
                    &mut prop.parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            Selection::CustomModel(idx) => {
                let model = &mut self.custom_models[idx];
                studio_timeline::grab_with_nearest_hand(
                    model.position,
                    model.rotation_deg,
                    &mut model.transform_track,
                    &mut model.parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            Selection::SceneLight(idx) => {
                let light = &self.cinematics.lighting.lights[idx];
                let key = Self::object_parenting_key_for_light(light.id);
                let base_pos = light.position;
                let (parent_track, transform_track) =
                    self.object_parenting.entry(key).or_default();
                studio_timeline::grab_with_nearest_hand(
                    base_pos,
                    Vec3::ZERO,
                    transform_track,
                    parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            Selection::ParticleEmitter(idx) => {
                let emitter = &self.cinematics.lighting.emitters[idx];
                let key = Self::object_parenting_key_for_particle(emitter.id);
                let base_pos = emitter.position;
                let (parent_track, transform_track) =
                    self.object_parenting.entry(key).or_default();
                studio_timeline::grab_with_nearest_hand(
                    base_pos,
                    Vec3::ZERO,
                    transform_track,
                    parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            _ => unreachable!(),
        };

        match res {
            Ok((actor_name, bone)) => {
                self.sync_extensions_to_sequence();
                self.commit_doc_edit();
                self.status_message = format!(
                    "Grabbed '{label}' with {actor_name} :: {} @ {time_s:.2}s",
                    bone.label()
                );
                Ok((actor_name, bone))
            }
            Err(err) => {
                self.status_message = format!("Grab failed: {err}");
                Err(err)
            }
        }
    }

    /// Zero-jump 1-click `"Release here"` at `self.sequence.current_time` for any parentable scene object.
    pub fn release_selection_here(&mut self, sel: Selection) -> Result<(Vec3, Vec3), String> {
        let time_s = self.sequence.current_time as f32;
        let label = match sel {
            Selection::ItemProp(idx) => self
                .item_props
                .get(idx)
                .map(|p| p.name.clone())
                .ok_or_else(|| "Item prop not found".to_string())?,
            Selection::CustomModel(idx) => self
                .custom_models
                .get(idx)
                .map(|m| m.model.name.clone())
                .ok_or_else(|| "3D model not found".to_string())?,
            Selection::SceneLight(idx) => self
                .cinematics
                .lighting
                .lights
                .get(idx)
                .map(|l| l.name.clone())
                .ok_or_else(|| "Light not found".to_string())?,
            Selection::ParticleEmitter(idx) => self
                .cinematics
                .lighting
                .emitters
                .get(idx)
                .map(|e| e.name.clone())
                .ok_or_else(|| "Particle emitter not found".to_string())?,
            _ => return Err("Selection does not support parenting".to_string()),
        };

        self.begin_doc_edit(format!("Release '{label}' to World"));
        let res = match sel {
            Selection::ItemProp(idx) => {
                let prop = &mut self.item_props[idx];
                studio_timeline::release_here(
                    &mut prop.position,
                    &mut prop.rotation_deg,
                    &mut prop.transform_track,
                    &mut prop.parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            Selection::CustomModel(idx) => {
                let model = &mut self.custom_models[idx];
                studio_timeline::release_here(
                    &mut model.position,
                    &mut model.rotation_deg,
                    &mut model.transform_track,
                    &mut model.parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            Selection::SceneLight(idx) => {
                let light = &mut self.cinematics.lighting.lights[idx];
                let key = Self::object_parenting_key_for_light(light.id);
                let mut dummy_rot = Vec3::ZERO;
                let (parent_track, transform_track) =
                    self.object_parenting.entry(key).or_default();
                studio_timeline::release_here(
                    &mut light.position,
                    &mut dummy_rot,
                    transform_track,
                    parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            Selection::ParticleEmitter(idx) => {
                let emitter = &mut self.cinematics.lighting.emitters[idx];
                let key = Self::object_parenting_key_for_particle(emitter.id);
                let mut dummy_rot = Vec3::ZERO;
                let (parent_track, transform_track) =
                    self.object_parenting.entry(key).or_default();
                studio_timeline::release_here(
                    &mut emitter.position,
                    &mut dummy_rot,
                    transform_track,
                    parent_track,
                    &self.sequence,
                    time_s,
                )
            }
            _ => unreachable!(),
        };

        match res {
            Ok((pos, rot)) => {
                self.sync_extensions_to_sequence();
                self.commit_doc_edit();
                self.status_message = format!(
                    "Released '{label}' to World @ ({:.2}, {:.2}, {:.2}) ({time_s:.2}s)",
                    pos.x, pos.y, pos.z
                );
                Ok((pos, rot))
            }
            Err(err) => {
                self.status_message = format!("Release failed: {err}");
                Err(err)
            }
        }
    }

    /// Zero-jump reparent of `sel` onto `target` (`World` or `ActorBone`) at `self.sequence.current_time`.
    pub fn reparent_selection_preserve_world(
        &mut self,
        sel: Selection,
        target: studio_timeline::AttachmentTarget,
    ) -> Result<(Vec3, Vec3), String> {
        let time_s = self.sequence.current_time as f32;
        let label = match sel {
            Selection::ItemProp(idx) => self
                .item_props
                .get(idx)
                .map(|p| p.name.clone())
                .ok_or_else(|| "Item prop not found".to_string())?,
            Selection::CustomModel(idx) => self
                .custom_models
                .get(idx)
                .map(|m| m.model.name.clone())
                .ok_or_else(|| "3D model not found".to_string())?,
            Selection::SceneLight(idx) => self
                .cinematics
                .lighting
                .lights
                .get(idx)
                .map(|l| l.name.clone())
                .ok_or_else(|| "Light not found".to_string())?,
            Selection::ParticleEmitter(idx) => self
                .cinematics
                .lighting
                .emitters
                .get(idx)
                .map(|e| e.name.clone())
                .ok_or_else(|| "Particle emitter not found".to_string())?,
            _ => return Err("Selection does not support parenting".to_string()),
        };

        let target_label = target.display_label();
        self.begin_doc_edit(format!("Parent '{label}' -> {target_label}"));
        let res = match sel {
            Selection::ItemProp(idx) => {
                let prop = &mut self.item_props[idx];
                studio_timeline::reparent_preserve_world(
                    &mut prop.position,
                    &mut prop.rotation_deg,
                    &mut prop.transform_track,
                    &mut prop.parent_track,
                    &self.sequence,
                    time_s,
                    target,
                )
            }
            Selection::CustomModel(idx) => {
                let model = &mut self.custom_models[idx];
                studio_timeline::reparent_preserve_world(
                    &mut model.position,
                    &mut model.rotation_deg,
                    &mut model.transform_track,
                    &mut model.parent_track,
                    &self.sequence,
                    time_s,
                    target,
                )
            }
            Selection::SceneLight(idx) => {
                let light = &mut self.cinematics.lighting.lights[idx];
                let key = Self::object_parenting_key_for_light(light.id);
                let mut dummy_rot = Vec3::ZERO;
                let (parent_track, transform_track) =
                    self.object_parenting.entry(key).or_default();
                studio_timeline::reparent_preserve_world(
                    &mut light.position,
                    &mut dummy_rot,
                    transform_track,
                    parent_track,
                    &self.sequence,
                    time_s,
                    target,
                )
            }
            Selection::ParticleEmitter(idx) => {
                let emitter = &mut self.cinematics.lighting.emitters[idx];
                let key = Self::object_parenting_key_for_particle(emitter.id);
                let mut dummy_rot = Vec3::ZERO;
                let (parent_track, transform_track) =
                    self.object_parenting.entry(key).or_default();
                studio_timeline::reparent_preserve_world(
                    &mut emitter.position,
                    &mut dummy_rot,
                    transform_track,
                    parent_track,
                    &self.sequence,
                    time_s,
                    target,
                )
            }
            _ => unreachable!(),
        };

        match res {
            Ok((pos, rot)) => {
                self.sync_extensions_to_sequence();
                self.commit_doc_edit();
                self.status_message =
                    format!("Parented '{label}' -> {target_label} @ {time_s:.2}s");
                Ok((pos, rot))
            }
            Err(err) => {
                self.status_message = format!("Reparent failed: {err}");
                Err(err)
            }
        }
    }

    /// Returns a cloned map of all persisted Studio project extensions (syncing live state first).
    pub fn to_project_extensions(&mut self) -> BTreeMap<String, serde_json::Value> {
        self.sync_extensions_to_sequence();
        self.sequence.extensions.clone()
    }

    /// Restores Studio project extensions from `exts` into `self` cleanly.
    pub fn apply_project_extensions(&mut self, exts: &BTreeMap<String, serde_json::Value>) {
        self.sequence.extensions = exts.clone();
        self.sync_extensions_from_sequence();
    }

    /// Queues `StudioCommand::SummonEntity` for a real Minecraft 26.3 entity at `pos`.
    pub fn summon_mc_entity_at(&mut self, kind: &str, custom_name: &str, pos: Vec3) {
        self.pending_commands.push(StudioCommand::SummonEntity {
            kind: kind.to_string(),
            pos,
            custom_name: custom_name.to_string(),
        });
        self.push_event_log(format!(
            "[summon] {kind} '{custom_name}' @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        ));
        self.status_message = if custom_name.is_empty() {
            format!("Summoned {kind} @ ({:.1}, {:.1}, {:.1})", pos.x, pos.y, pos.z)
        } else {
            format!(
                "Summoned {custom_name} ({kind}) @ ({:.1}, {:.1}, {:.1})",
                pos.x, pos.y, pos.z
            )
        };
    }

    /// Summons a real Minecraft 26.3 Villager NPC at `pos` AND creates a matching
    /// `[F] Talk to Villager NPC` [`WorldInteraction`] at `pos`.
    pub fn insert_villager_npc_at(&mut self, pos: Vec3) -> usize {
        let npc_name = "Villager NPC";
        self.summon_mc_entity_at("minecraft:villager", npc_name, pos);
        let idx = self.insert_npc_talk_interaction_at(npc_name, pos);
        self.status_message = format!(
            "Summoned Villager NPC + [F] Talk Trigger @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
        idx
    }

    /// Creates an `[F] Talk` [`WorldInteraction`] (`InteractionKind::NpcTalk`) at `pos` and selects it.
    pub fn insert_npc_talk_interaction_at(&mut self, npc_name: &str, pos: Vec3) -> usize {
        let n = self.npc_world.interactions.len() + 1;
        let slug = npc_name
            .trim()
            .to_ascii_lowercase()
            .replace(' ', "_");
        let id = format!("talk_{slug}_{n}");
        let interaction = WorldInteraction {
            id: id.clone(),
            label: format!("[F] Talk to {npc_name}"),
            kind: InteractionKind::NpcTalk {
                npc_name: npc_name.to_string(),
            },
            position: pos,
            radius: 3.5,
            event_name: id,
            one_shot: false,
            triggered: false,
            ..WorldInteraction::default()
        };
        self.npc_world.interactions.push(interaction);
        let idx = self.npc_world.interactions.len() - 1;
        self.selection = Selection::Interaction(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted [F] Talk Trigger for '{npc_name}' @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
        idx
    }

    /// Creates a Walk-In Trigger Zone (`InteractionKind::ZoneTrigger`, radius `2.5`) at `pos` and selects it.
    pub fn insert_trigger_zone_at(&mut self, pos: Vec3) -> usize {
        let n = self.npc_world.interactions.len() + 1;
        let event_name = format!("trigger_zone_{n}");
        let interaction = WorldInteraction {
            id: event_name.clone(),
            label: format!("Trigger Zone {n}"),
            kind: InteractionKind::ZoneTrigger,
            position: pos,
            radius: 2.5,
            event_name,
            one_shot: false,
            triggered: false,
            ..WorldInteraction::default()
        };
        self.npc_world.interactions.push(interaction);
        let idx = self.npc_world.interactions.len() - 1;
        self.selection = Selection::Interaction(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted Walk-In Trigger Zone @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
        idx
    }

    /// Creates an Interactive `[E]` Marker (`InteractionKind::InspectPoint`, radius `2.5`) at `pos` and selects it.
    pub fn insert_inspect_marker_at(&mut self, pos: Vec3) -> usize {
        let n = self.npc_world.interactions.len() + 1;
        let event_name = format!("inspect_marker_{n}");
        let interaction = WorldInteraction {
            id: event_name.clone(),
            label: format!("[E] Inspect Object {n}"),
            kind: InteractionKind::InspectPoint,
            position: pos,
            radius: 2.5,
            event_name,
            one_shot: false,
            triggered: false,
            ..WorldInteraction::default()
        };
        self.npc_world.interactions.push(interaction);
        let idx = self.npc_world.interactions.len() - 1;
        self.selection = Selection::Interaction(idx);
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.sync_extensions_to_sequence();
        self.status_message = format!(
            "Inserted Interactive Marker ([E]) @ ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
        idx
    }

    /// Keys `sequence.camera` at `current_time` looking at `look_at` from `look_at + (-4, 3, 5)`.
    pub fn set_director_camera_at(&mut self, look_at: Vec3) {
        let t = self.sequence.current_time;
        let cam_pos = look_at + Vec3::new(-4.0, 3.0, 5.0);
        let existing = self.sequence.camera.sample(t);
        self.sequence.camera.set_key(
            t,
            CameraPose {
                position: cam_pos,
                target: look_at,
                fov_degrees: existing.fov_degrees,
                roll_degrees: 0.0,
            },
            self.active_interpolation,
        );
        self.selection = Selection::DirectorCamera;
        self.voxel.enabled = false;
        self.gizmo_mode = GizmoMode::Translate;
        self.status_message = format!(
            "Director Camera keyed @ {t:.2}s looking at ({:.1}, {:.1}, {:.1})",
            look_at.x, look_at.y, look_at.z
        );
    }

    /// Queues `StudioCommand::TeleportPlayer(pos)` to move the live Minecraft player to `pos`.
    pub fn teleport_player_to(&mut self, pos: Vec3) {
        self.pending_commands.push(StudioCommand::TeleportPlayer(pos));
        self.push_event_log(format!(
            "[player] Teleport -> ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        ));
        self.status_message = format!(
            "Teleporting player to ({:.1}, {:.1}, {:.1})",
            pos.x, pos.y, pos.z
        );
    }

    /// Advances timeline playback clamped/looped inside `self.play_range`.
    pub fn advance_playback(&mut self, dt_seconds: f64) {
        if !self.sequence.playing {
            return;
        }
        let fps = self.sequence.fps.max(1.0);
        let max_frame = self.sequence.total_frames().max(1);
        let start_f = self.play_range.0.min(max_frame);
        let end_f = self.play_range.1.clamp(start_f, max_frame);
        let start_t = (start_f as f64 / fps).clamp(0.0, self.sequence.duration);
        let end_t = (end_f as f64 / fps).clamp(start_t, self.sequence.duration);
        let span = end_t - start_t;

        if span <= 1e-6 {
            self.sequence.current_time = start_t;
            return;
        }

        let prev_t = self.sequence.current_time;
        let mut next = prev_t + dt_seconds * self.sequence.time_scale;
        let mut wrapped = false;
        if next < start_t {
            next = start_t;
        } else if next > end_t {
            if self.sequence.looping {
                next = start_t + ((next - start_t) % span);
                wrapped = true;
            } else {
                next = end_t;
                self.sequence.playing = false;
            }
        }
        self.sequence.current_time = next;

        // Fire SequencerEventKind::PlaySfx cues crossed during regular timeline playback
        // (CutscenePlayer handles its own events when active).
        if !self.cutscene.is_active() && (wrapped || (next - prev_t).abs() > 1e-9) {
            let events: Vec<(String, f32)> = self
                .sequencer
                .events_crossed(prev_t, next, wrapped)
                .into_iter()
                .filter_map(|ev| match &ev.kind {
                    studio_timeline::SequencerEventKind::PlaySfx { sound, volume } => {
                        Some((sound.clone(), *volume))
                    }
                    _ => None,
                })
                .collect();
            for (sound, volume) in events {
                self.pending_commands
                    .push(StudioCommand::PlaySound { sound, volume });
            }
        }
    }

    /// Adds a named timeline marker at the current frame and persists it into `sequence.extensions["markers"]`.
    pub fn add_marker_at_playhead(&mut self) {
        let frame = self.sequence.current_frame();
        if let Some(existing) = self.markers.iter().find(|m| m.frame == frame) {
            self.dope_sheet.renaming_marker_id = Some(existing.id);
            self.dope_sheet.rename_marker_buf = existing.name.clone();
            return;
        }
        let id = self.dope_sheet.next_marker_id.max(1);
        self.dope_sheet.next_marker_id = id + 1;
        let name = format!("M{id}");
        self.markers.push(TimelineMarker {
            id,
            frame,
            name: name.clone(),
        });
        self.markers.sort_by_key(|m| m.frame);
        self.sync_extensions_to_sequence();
        self.status_message = format!("Added marker '{name}' at frame {frame}");
    }

    /// Mirrors `ui_studio` global HUD & minimap overrides onto the live Minecraft Dungeons engine.
    pub fn sync_dungeons_from_ui_studio(&mut self) {
        let corner = match self.ui_studio.minimap_corner {
            UiMinimapCorner::BottomLeft => DungeonsMinimapCorner::BottomLeft,
            UiMinimapCorner::TopRight => DungeonsMinimapCorner::TopRight,
            UiMinimapCorner::TopLeft => DungeonsMinimapCorner::TopLeft,
            UiMinimapCorner::BottomRight => DungeonsMinimapCorner::BottomRight,
            UiMinimapCorner::Hidden => DungeonsMinimapCorner::Hidden,
        };
        self.dungeons_engine.minimap_corner = corner;
        self.dungeons_engine.show_minimap = corner != DungeonsMinimapCorner::Hidden;
        self.dungeons_engine.minimap_opacity = self.ui_studio.minimap_opacity.clamp(0.25, 1.0);
        self.dungeons_engine.hud_scale = self.ui_studio.hud_scale.clamp(0.75, 1.35);
    }

    /// Mirrors live Minecraft Dungeons HUD minimap toggles back into `ui_studio` and `sequence.extensions`.
    pub fn sync_ui_studio_from_dungeons(&mut self) {
        let corner = if !self.dungeons_engine.show_minimap {
            UiMinimapCorner::Hidden
        } else {
            match self.dungeons_engine.minimap_corner {
                DungeonsMinimapCorner::BottomLeft => UiMinimapCorner::BottomLeft,
                DungeonsMinimapCorner::TopRight => UiMinimapCorner::TopRight,
                DungeonsMinimapCorner::TopLeft => UiMinimapCorner::TopLeft,
                DungeonsMinimapCorner::BottomRight => UiMinimapCorner::BottomRight,
                DungeonsMinimapCorner::Hidden => UiMinimapCorner::Hidden,
            }
        };
        self.ui_studio.minimap_corner = corner;
        self.ui_studio.sync_minimap_widget_from_overrides();
        self.sequence.extensions.insert(
            UI_DESIGNER_EXTENSION_KEY.to_string(),
            self.ui_studio.to_extension_value(),
        );
    }

    /// Writes all studio extensions (`pose_library`, `markers`, `world_projects`, `logic_graph`,
    /// `game_rules`, `behaviors`, `cinematics`, `ui_config`, `ui_studio_layout`, `npc_world`,
    /// `story_script`, `collectibles`, `rhai_script`, `studio_engine_overrides`) into `sequence.extensions`.
    pub fn sync_extensions_to_sequence(&mut self) {
        self.sequence.extensions.insert(
            "pose_library".to_string(),
            self.pose_library.to_extension_value(),
        );
        if let Ok(val) = serde_json::to_value(&self.markers) {
            self.sequence.extensions.insert("markers".to_string(), val);
        }
        if let Ok(val) = self.world_projects.to_extension_value() {
            self.sequence
                .extensions
                .insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
        }
        self.sequence
            .extensions
            .insert(LOGIC_EXTENSION_KEY.to_string(), self.logic_graph.to_value());
        self.sequence
            .extensions
            .insert(RULES_EXTENSION_KEY.to_string(), self.game_rules.to_value());
        self.sequence.extensions.insert(
            BEHAVIORS_EXTENSION_KEY.to_string(),
            self.behaviors.to_value(),
        );
        self.sequence
            .extensions
            .insert("cinematics".to_string(), self.cinematics.to_json_value());
        self.sequence.extensions.insert(
            UI_CONFIG_EXTENSION_KEY.to_string(),
            self.ui_config.to_value(),
        );
        self.sequence.extensions.insert(
            UI_DESIGNER_EXTENSION_KEY.to_string(),
            self.ui_studio.to_extension_value(),
        );
        self.sequence.extensions.insert(
            NPC_WORLD_EXTENSION_KEY.to_string(),
            self.npc_world.to_value(),
        );
        self.sequence.extensions.insert(
            "story_script".to_string(),
            serde_json::Value::String(self.story_script_source.clone()),
        );
        if let Ok(val) = serde_json::to_value(&self.collectibles) {
            self.sequence
                .extensions
                .insert("collectibles".to_string(), val);
        }
        self.sequence.extensions.insert(
            "time_of_day".to_string(),
            serde_json::json!(self.time_of_day),
        );
        self.sequence.extensions.insert(
            "world_spawn".to_string(),
            serde_json::json!(self.world_spawn.to_array()),
        );
        self.sequence.extensions.insert(
            "experience_name".to_string(),
            serde_json::Value::String(self.active_experience_name.clone()),
        );
        self.sequence.extensions.insert(
            "rhai_script".to_string(),
            serde_json::Value::String(self.scripts.source.clone()),
        );
        self.sequence.extensions.insert(
            DIALOGUE_TREE_EXTENSION_KEY.to_string(),
            self.dialogue_tree.to_extension_value(),
        );
        if let Ok(val) = serde_json::to_value(&self.physics_world.config) {
            self.sequence
                .extensions
                .insert("physics_config".to_string(), val);
        }
        if let Ok(val) = serde_json::to_value(&self.item_props) {
            self.sequence
                .extensions
                .insert("scene_item_props".to_string(), val);
        }
        if let Ok(val) = serde_json::to_value(&self.object_parenting) {
            self.sequence
                .extensions
                .insert("object_parenting".to_string(), val);
        }
        if !self.actor_moveset_bindings.is_empty()
            && let Ok(val) = serde_json::to_value(&self.actor_moveset_bindings)
        {
            self.sequence
                .extensions
                .insert("actor_movesets".to_string(), val);
        } else {
            self.sequence.extensions.remove("actor_movesets");
        }
        if self.custom_gameplay != CustomGameplayConfig::default()
            && let Ok(val) = serde_json::to_value(&self.custom_gameplay)
        {
            self.sequence
                .extensions
                .insert("custom_gameplay".to_string(), val);
        } else {
            self.sequence.extensions.remove("custom_gameplay");
        }
        if self.pov_horror.enabled
            && let Ok(val) = serde_json::to_value(&self.pov_horror)
        {
            self.sequence
                .extensions
                .insert("pov_horror".to_string(), val);
        } else {
            self.sequence.extensions.remove("pov_horror");
        }
        let persisted_models: Vec<PlacedModelPersist> = self
            .custom_models
            .iter()
            .filter_map(|p| {
                let source_path = p.source_path.as_ref()?.clone();
                Some(PlacedModelPersist {
                    name: p.model.name.clone(),
                    source_path,
                    position: p.position.to_array(),
                    rotation_deg: p.rotation_deg.to_array(),
                    scale: if p.scale > 1e-4 { p.scale } else { 1.0 },
                    transform_track: p.transform_track.clone(),
                    bone_tracks: p.bone_tracks.clone(),
                })
            })
            .collect();
        if !persisted_models.is_empty()
            && let Ok(val) = serde_json::to_value(&persisted_models)
        {
            self.sequence
                .extensions
                .insert("placed_models".to_string(), val);
        } else {
            self.sequence.extensions.remove("placed_models");
        }
        self.engine_overrides
            .save_to_extensions(&mut self.sequence.extensions);
        if self.dungeons_active || self.sequence.extensions.contains_key(DUNGEONS_EXTENSION_KEY) {
            self.dungeons_engine
                .config
                .save_to_extensions(&mut self.sequence.extensions);
        }
        if self.survivors_active || self.sequence.extensions.contains_key(SURVIVORS_EXTENSION_KEY) {
            self.survivors_engine
                .config
                .save_to_extensions(&mut self.sequence.extensions);
        }
        if self.sims_active || self.sequence.extensions.contains_key(SIMS_EXTENSION_KEY) {
            self.sims_engine
                .config
                .save_to_extensions(&mut self.sequence.extensions);
        }
        if self.wheelie_active || self.sequence.extensions.contains_key(WHEELIE_EXTENSION_KEY) {
            self.wheelie_engine
                .config
                .save_to_extensions(&mut self.sequence.extensions);
        }
        self.rpg_project
            .write_extensions(&mut self.sequence.extensions);
        self.scene_registry
            .write_extensions(&mut self.sequence.extensions);
        // Preserve any sequencer doc edited directly in Dope Sheet / Camera Inspector;
        // write cached sequencer only if `self.sequencer` has content or key already exists.
        if !self.sequencer.cameras.is_empty()
            || !self.sequencer.cuts.is_empty()
            || !self.sequencer.events.is_empty()
            || !self.sequencer.clips.is_empty()
            || !self.sequencer.env.time_of_day.keys.is_empty()
            || !self.sequencer.env.postfx_blend.keys.is_empty()
            || !self.sequencer.env.fade.keys.is_empty()
            || !self.sequencer.env.letterbox.keys.is_empty()
        {
            self.sequencer
                .write_extensions(&mut self.sequence.extensions);
        }
    }

    /// Restores all studio extensions from `sequence.extensions`.
    pub fn sync_extensions_from_sequence(&mut self) {
        if let Some(val) = self.sequence.extensions.get("pose_library") {
            self.pose_library.load_from_extension_value(val);
        } else {
            self.pose_library.user_poses.clear();
        }
        if let Some(val) = self.sequence.extensions.get("markers")
            && let Ok(mut list) = serde_json::from_value::<Vec<TimelineMarker>>(val.clone())
        {
            list.sort_by_key(|m| m.frame);
            let max_id = list.iter().map(|m| m.id).max().unwrap_or(0);
            self.dope_sheet.next_marker_id = max_id + 1;
            self.markers = list;
        } else {
            self.markers.clear();
        }

        if let Some(val) = self
            .sequence
            .extensions
            .get(WorldProjectManager::EXTENSION_KEY)
            && let Ok(mgr) = WorldProjectManager::from_extension_value(val)
        {
            self.world_projects = mgr;
        } else {
            self.world_projects = WorldProjectManager::default();
        }

        if let Some(val) = self.sequence.extensions.get(LOGIC_EXTENSION_KEY)
            && let Ok(graph) = NodeGraph::from_value(val)
        {
            self.logic_graph = graph;
        } else {
            self.logic_graph = NodeGraph::new();
        }
        self.logic_diagnostics = self.logic_graph.validate();
        self.logic_runtime.reload_graph(&self.logic_graph);
        self.logic_editor_state.request_frame_all();
        if let Some(first_node) = self.logic_graph.nodes.first() {
            self.logic_editor_state.select_only(first_node.id);
        } else {
            self.logic_editor_state.clear_selection();
        }

        if let Some(val) = self.sequence.extensions.get(RULES_EXTENSION_KEY)
            && let Ok(rules) = GameRules::from_value(val)
        {
            self.game_rules = rules;
        } else {
            self.game_rules = GameRules::default();
        }

        if let Some(val) = self.sequence.extensions.get(BEHAVIORS_EXTENSION_KEY)
            && let Ok(beh) = BehaviorRegistry::from_value(val)
        {
            self.behaviors = beh;
        } else {
            self.behaviors = BehaviorRegistry::default();
        }

        if let Some(val) = self.sequence.extensions.get("cinematics") {
            self.cinematics = CinematicsState::from_json_value(val);
        } else {
            self.cinematics = CinematicsState::default();
        }
        self.screen_fade_black = self.cinematics.postfx.fade_black;
        self.screen_fade_target = self.screen_fade_black;
        self.screen_fade_rate = 0.0;

        if let Some(val) = self.sequence.extensions.get(UI_CONFIG_EXTENSION_KEY)
            && let Ok(cfg) = ExperienceUiConfig::from_value(val)
        {
            self.ui_config = cfg;
        } else {
            self.ui_config = ExperienceUiConfig::default();
        }

        if let Some(val) = self.sequence.extensions.get(UI_DESIGNER_EXTENSION_KEY) {
            self.ui_studio = UiStudioDocument::from_extension_value(val);
        } else {
            self.ui_studio = UiStudioDocument::default();
        }
        self.sync_dungeons_from_ui_studio();

        if let Some(val) = self.sequence.extensions.get(NPC_WORLD_EXTENSION_KEY)
            && let Ok(npcs) = NpcWorldState::from_value(val)
        {
            self.npc_world = npcs;
        } else {
            self.npc_world = NpcWorldState::default();
        }

        if let Some(val) = self.sequence.extensions.get(DIALOGUE_TREE_EXTENSION_KEY)
            && let Ok(tree) = DialogueTree::from_extension_value(val)
        {
            self.dialogue_tree = tree;
        } else {
            self.dialogue_tree = DialogueTree::default();
        }
        self.dialogue_tree_editor.request_frame_all();
        self.dialogue_tree_runtime.stop();

        if let Some(val) = self.sequence.extensions.get("physics_config")
            && let Ok(cfg) = serde_json::from_value::<PhysicsConfig>(val.clone())
        {
            self.physics_world.config = cfg;
        } else {
            self.physics_world.config = PhysicsConfig::default();
        }

        if let Some(val) = self.sequence.extensions.get("scene_item_props")
            && let Ok(props) = serde_json::from_value::<Vec<SceneItemProp>>(val.clone())
        {
            let max_id = props.iter().map(|p| p.id).max().unwrap_or(0);
            self.next_item_prop_id = max_id.saturating_add(1).max(1);
            self.item_props = props;
        } else {
            self.item_props.clear();
            self.next_item_prop_id = 1;
        }

        if let Some(val) = self.sequence.extensions.get("object_parenting")
            && let Ok(map) = serde_json::from_value::<
                BTreeMap<
                    String,
                    (
                        studio_timeline::ParentConstraintTrack,
                        studio_timeline::ObjectTransformTrack,
                    ),
                >,
            >(val.clone())
        {
            self.object_parenting = map;
        } else {
            self.object_parenting.clear();
        }
        if let Some(val) = self.sequence.extensions.get("actor_movesets")
            && let Ok(map) = serde_json::from_value::<BTreeMap<String, String>>(val.clone())
        {
            self.actor_moveset_bindings = map;
        } else {
            self.actor_moveset_bindings.clear();
        }
        if let Some(val) = self.sequence.extensions.get("custom_gameplay")
            && let Ok(cfg) = serde_json::from_value::<CustomGameplayConfig>(val.clone())
        {
            self.custom_gameplay = cfg;
        } else {
            self.custom_gameplay = CustomGameplayConfig::default();
        }
        if let Some(val) = self.sequence.extensions.get("pov_horror")
            && let Ok(cfg) = serde_json::from_value::<PovHorrorConfig>(val.clone())
        {
            self.pov_horror = cfg;
        } else {
            self.pov_horror = PovHorrorConfig::default();
        }
        self.pov_horror_runtime.reset();
        if let Some(val) = self.sequence.extensions.get("placed_models")
            && let Ok(list) = serde_json::from_value::<Vec<PlacedModelPersist>>(val.clone())
        {
            self.custom_models.clear();
            self.pending_placed_models_reload = list;
        } else {
            self.pending_placed_models_reload.clear();
        }

        self.engine_overrides = EngineOverrides::load_from_extensions(&self.sequence.extensions);
        if let Some(sc_val) = self.sequence.extensions.get(SIDESCROLLER_EXTENSION_KEY)
            && let Ok(cfg) = serde_json::from_value::<SideScrollerConfig>(sc_val.clone())
        {
            self.sidescroller_engine.config = cfg;
        } else {
            self.sidescroller_engine.config = SideScrollerConfig::default();
        }
        if let Some(dg_val) = self.sequence.extensions.get(DUNGEONS_EXTENSION_KEY)
            && let Ok(cfg) = DungeonsConfig::from_value(dg_val)
        {
            self.dungeons_engine.config = cfg;
        } else {
            self.dungeons_engine.config = DungeonsConfig::default();
        }
        if self.sequence.extensions.contains_key(SURVIVORS_EXTENSION_KEY) {
            self.survivors_engine.config =
                SurvivorsConfig::load_from_extensions(&self.sequence.extensions);
        } else {
            self.survivors_engine.config = SurvivorsConfig::default();
        }
        if self.sequence.extensions.contains_key(SIMS_EXTENSION_KEY) {
            self.sims_engine.config = SimsConfig::load_from_extensions(&self.sequence.extensions);
        } else {
            self.sims_engine.config = SimsConfig::default();
        }
        if self.sequence.extensions.contains_key(WHEELIE_EXTENSION_KEY) {
            self.wheelie_engine.config =
                WheelieConfig::load_from_extensions(&self.sequence.extensions);
        } else {
            self.wheelie_engine.config = WheelieConfig::default();
        }
        if !self
            .sequence
            .extensions
            .contains_key(ENGINE_OVERRIDES_EXTENSION_KEY)
        {
            self.engine_overrides.camera_mode = match self.ui_config.player_mode {
                PlayerControllerMode::VanillaMinecraft => CameraOverrideMode::VanillaPlayer,
                PlayerControllerMode::TopDownRpg => CameraOverrideMode::TopDownRpg,
                PlayerControllerMode::SideScroller2D => CameraOverrideMode::SideScroller2D,
                PlayerControllerMode::LaneRunner3D => CameraOverrideMode::LaneRunner3D,
                PlayerControllerMode::ClassicDoomFps => CameraOverrideMode::FirstPersonDoom,
                PlayerControllerMode::OverTheShoulderFishing => {
                    CameraOverrideMode::OverTheShoulderFishing
                }
                PlayerControllerMode::IsometricArpg => CameraOverrideMode::IsometricArpg,
                PlayerControllerMode::LockedCinematic => CameraOverrideMode::DirectorCinematic,
            };
        }

        if let Some(src) = self
            .sequence
            .extensions
            .get("story_script")
            .and_then(|v| v.as_str())
        {
            self.story_script_source = src.to_string();
        } else {
            self.story_script_source.clear();
        }

        if let Some(val) = self.sequence.extensions.get("collectibles")
            && let Ok(items) = serde_json::from_value::<Vec<CollectibleItem>>(val.clone())
        {
            self.collectibles = items;
        } else {
            self.collectibles.clear();
        }

        if let Some(tod) = self
            .sequence
            .extensions
            .get("time_of_day")
            .and_then(|v| v.as_f64())
        {
            self.time_of_day = (tod as f32).clamp(0.0, 1.0);
        }

        if let Some(arr) = self
            .sequence
            .extensions
            .get("world_spawn")
            .and_then(|v| v.as_array())
            && arr.len() == 3
            && let (Some(x), Some(y), Some(z)) =
                (arr[0].as_f64(), arr[1].as_f64(), arr[2].as_f64())
        {
            self.world_spawn = Vec3::new(x as f32, y as f32, z as f32);
        }

        if let Some(name) = self
            .sequence
            .extensions
            .get("experience_name")
            .and_then(|v| v.as_str())
        {
            self.active_experience_name = name.to_string();
        } else {
            self.active_experience_name = self.sequence.name.clone();
        }

        if let Some(rhai) = self
            .sequence
            .extensions
            .get("rhai_script")
            .and_then(|v| v.as_str())
        {
            self.scripts.source = rhai.to_string();
            let _ = self.scripts.compile();
        } else {
            self.scripts.source = format!(
                "// {} — Rhai Script\nfn on_start() {{\n}}\n",
                self.sequence.name
            );
            let _ = self.scripts.compile();
        }

        self.rpg_project = RpgProject::from_extensions(&self.sequence.extensions);
        self.scene_registry = SceneRegistry::from_extensions(&self.sequence.extensions);
        // Always reset transient session state on project switch so zero state leaks between worlds.
        self.rpg_session = None;
        self.rpg_inventory_open = false;
        self.rpg_active_shop = None;
        self.active_logic_dialogue = None;
        self.active_dialogue_node = None;
        self.speech_bubble = None;
        self.title_card = None;
        self.current_scene = self.scene_registry.start_scene.clone();
        self.sequencer = SequencerDoc::from_extensions(&self.sequence.extensions);

        let total = self.sequence.total_frames().max(1);
        self.play_range = (0, total);
    }

    pub fn selected_actor_bone(&self) -> Option<(usize, BoneId)> {
        match self.selection {
            Selection::ActorBone { actor, bone } | Selection::IkTarget { actor, bone } => {
                Some((actor, bone))
            }
            _ => None,
        }
    }

    pub fn is_playing_experience(&self) -> bool {
        self.runtime_mode == StudioRuntimeMode::PlayInHorizon
    }

    pub fn has_open_dialogue(&self) -> bool {
        self.dialogue_tree_runtime.active_passage_id.is_some()
            || self.active_logic_dialogue.is_some()
            || self.active_dialogue_node.is_some()
    }

    /// Executes side-effect actions emitted by the Twine-style [`DialogueTreeRuntime`].
    pub fn execute_narrative_actions(&mut self, actions: Vec<NarrativeAction>) {
        for act in actions {
            match act {
                NarrativeAction::RunMcCommand { command } => {
                    let cmd = command.trim().to_string();
                    if !cmd.is_empty() {
                        self.push_event_log(format!("[twine/mc] {cmd}"));
                        self.pending_commands.push(StudioCommand::RunMcCommand(cmd));
                    }
                }
                NarrativeAction::RunRhai { snippet } => {
                    let effs = self.scripts.eval_snippet(&snippet);
                    if !effs.is_empty() {
                        self.apply_script_effects(effs);
                    }
                }
                NarrativeAction::SetVariable { key, value } => {
                    self.dialogue_tree.variables.insert(key.clone(), value.clone());
                    self.dialogue_tree_runtime
                        .variables
                        .insert(key.clone(), value.clone());
                    self.logic_runtime
                        .vars
                        .insert(key.clone(), Value::Text(value.clone()));
                    self.push_event_log(format!("[twine/var] {key} = {value}"));
                }
                NarrativeAction::PlayCutscene {
                    name,
                    lock_camera,
                    duration_s,
                } => {
                    self.active_cutscene_name = Some(name.clone());
                    self.active_cutscene_lock_camera = lock_camera;
                    self.active_cutscene_remaining_s = duration_s.max(0.2);
                    self.sequence.playing = true;
                    if lock_camera {
                        self.set_active_camera_binding(ViewportCameraBinding::DirectorTimeline);
                    }
                    self.pending_commands.push(StudioCommand::StartCutscene {
                        name: name.clone(),
                        lock_camera,
                        duration_s,
                    });
                    self.push_event_log(format!(
                        "[cutscene] '{name}' ({}, {duration_s:.1}s)",
                        if lock_camera { "locked cam" } else { "free cam" }
                    ));
                }
                NarrativeAction::TransitionPostFx { preset, duration_s } => {
                    let p = PostFxPreset::from_name(&preset).unwrap_or(PostFxPreset::Noir);
                    self.engine_overrides.cinematics_fx = true;
                    self.cinematics.postfx.enabled = true;
                    self.pending_commands
                        .push(StudioCommand::StartPostFxTransition {
                            preset: p,
                            duration_s: duration_s.max(0.1),
                        });
                    self.push_event_log(format!(
                        "[twine/postfx] Fade -> {} ({duration_s:.1}s)",
                        p.label()
                    ));
                }
                NarrativeAction::TransitionTimeOfDay {
                    target_ticks,
                    duration_s,
                } => {
                    self.pending_commands
                        .push(StudioCommand::StartTimeTransition {
                            target_ticks,
                            duration_s: duration_s.max(0.1),
                        });
                    self.push_event_log(format!(
                        "[twine/time] Sky transition -> tick {target_ticks} ({duration_s:.1}s)"
                    ));
                }
                NarrativeAction::PlaySound { sound } => {
                    self.pending_commands.push(StudioCommand::PlaySound {
                        sound,
                        volume: 0.85,
                    });
                }
                NarrativeAction::SetObjective { text } => {
                    self.ui_config.hud.objective_text = text.clone();
                    self.ui_config.hud.show_objective = true;
                    self.push_event_log(format!("[twine/obj] {text}"));
                }
                NarrativeAction::ShowOverlayText { text, duration_s } => {
                    self.active_subtitle = Some((text, duration_s.max(0.5)));
                }
            }
        }
    }

    /// Executes actions configured on an invisible/visible [`WorldInteraction`] trigger zone.
    pub fn execute_trigger_actions(&mut self, actions: &[TriggerAction], origin: Vec3) {
        for act in actions {
            match act {
                TriggerAction::RunMcCommand { command } => {
                    let cmd = command.trim().to_string();
                    if !cmd.is_empty() {
                        self.push_event_log(format!("[trigger/mc] {cmd}"));
                        self.pending_commands.push(StudioCommand::RunMcCommand(cmd));
                    }
                }
                TriggerAction::RunRhai { snippet } => {
                    let effs = self.scripts.eval_snippet(snippet);
                    if !effs.is_empty() {
                        self.apply_script_effects(effs);
                    }
                }
                TriggerAction::StartDialogueTree { passage_title } => {
                    let started = if passage_title.trim().is_empty() {
                        self.dialogue_tree_runtime.start(&self.dialogue_tree);
                        true
                    } else {
                        self.dialogue_tree_runtime
                            .start_by_title(&self.dialogue_tree, passage_title)
                    };
                    if started {
                        let acts = self.dialogue_tree_runtime.drain_actions();
                        self.execute_narrative_actions(acts);
                    }
                }
                TriggerAction::PlayCutscene {
                    sequence_name,
                    lock_camera,
                    duration_s,
                } => {
                    self.active_cutscene_name = Some(sequence_name.clone());
                    self.active_cutscene_lock_camera = *lock_camera;
                    self.active_cutscene_remaining_s = (*duration_s).max(0.2);
                    self.sequence.playing = true;
                    if *lock_camera {
                        self.set_active_camera_binding(ViewportCameraBinding::DirectorTimeline);
                    }
                    self.pending_commands.push(StudioCommand::StartCutscene {
                        name: sequence_name.clone(),
                        lock_camera: *lock_camera,
                        duration_s: *duration_s,
                    });
                }
                TriggerAction::TransitionPostFx { preset, duration_s } => {
                    let p = PostFxPreset::from_name(preset).unwrap_or(PostFxPreset::Noir);
                    self.engine_overrides.cinematics_fx = true;
                    self.cinematics.postfx.enabled = true;
                    self.pending_commands
                        .push(StudioCommand::StartPostFxTransition {
                            preset: p,
                            duration_s: (*duration_s).max(0.1),
                        });
                }
                TriggerAction::TransitionTimeOfDay {
                    target_ticks,
                    duration_s,
                } => {
                    self.pending_commands
                        .push(StudioCommand::StartTimeTransition {
                            target_ticks: *target_ticks,
                            duration_s: (*duration_s).max(0.1),
                        });
                }
                TriggerAction::ShowOverlayText { text, duration_s } => {
                    self.active_subtitle = Some((text.clone(), (*duration_s).max(0.5)));
                }
                TriggerAction::TriggerPhysicsImpulse { radius, strength } => {
                    self.physics_world.config.enabled = true;
                    self.pending_commands.push(StudioCommand::PhysicsImpulse {
                        pos: origin,
                        radius: *radius,
                        strength: *strength,
                    });
                }
                TriggerAction::PasteSchematic {
                    schematic_name,
                    offset,
                    rotation,
                    flip_x,
                    flip_z,
                    skip_air,
                } => {
                    let schem = if schematic_name.trim().is_empty() {
                        self.schematics.selected_schematic().cloned()
                    } else {
                        self.schematics.find_by_name(schematic_name).cloned()
                    };
                    if let Some(s) = schem {
                        let anchor = IVec3::new(
                            origin.x.floor() as i32 + offset[0],
                            origin.y.floor() as i32 + offset[1],
                            origin.z.floor() as i32 + offset[2],
                        );
                        let transformed = s.transformed(*rotation, *flip_x, *flip_z);
                        let edits = transformed.to_world_edits(anchor, *skip_air);
                        if !edits.is_empty() {
                            self.push_event_log(format!(
                                "[trigger/schematic] Pasted '{}' ({}°, {} blocks) @ ({}, {}, {})",
                                s.name,
                                u32::from(*rotation % 4) * 90,
                                edits.len(),
                                anchor.x,
                                anchor.y,
                                anchor.z
                            ));
                            self.pending_commands.push(StudioCommand::BulkVoxelApply {
                                edits,
                                label: format!("Trigger Paste '{}'", s.name),
                            });
                        }
                    }
                }
                TriggerAction::PlayAnimation {
                    sequence_name,
                    actor,
                    blend_in,
                    looping,
                } => {
                    if self.clip_library.find(sequence_name).is_some() || !actor.trim().is_empty() {
                        runtime_bridge::apply_effect(
                            self,
                            LogicEffect::PlayAnimation {
                                actor: actor.clone(),
                                clip: sequence_name.clone(),
                                blend_in: *blend_in,
                                looping: *looping,
                            },
                        );
                    } else {
                        self.sequence.playing = true;
                        self.sequence.current_time = 0.0;
                        self.push_event_log(format!("[trigger/anim] Playing '{sequence_name}'"));
                    }
                }
                TriggerAction::TriggerMovesetAction { actor, action } => {
                    runtime_bridge::apply_effect(
                        self,
                        LogicEffect::TriggerAction {
                            actor: actor.clone(),
                            action: action.clone(),
                        },
                    );
                }
                TriggerAction::PlaySound {
                    sound,
                    volume,
                    pitch,
                    spatial_pos,
                } => {
                    self.push_event_log(format!(
                        "[trigger/sound] '{sound}' (vol {volume:.2}, pitch {pitch:.2})"
                    ));
                    self.pending_commands.push(StudioCommand::PlaySoundPitched {
                        sound: sound.clone(),
                        volume: *volume,
                        pitch: *pitch,
                        spatial_pos: *spatial_pos,
                    });
                }
            }
        }
    }

    pub fn push_event_log(&mut self, line: impl Into<String>) {
        self.event_log.push(line.into());
        if self.event_log.len() > 80 {
            let drain = self.event_log.len() - 80;
            self.event_log.drain(0..drain);
        }
    }

    /// Normalizes a studio actor name such as `"NPC_Guardian_02"` into a clean short ID (`"guardian"`).
    pub fn actor_short_id(name: &str) -> String {
        let mut s = name.trim().to_ascii_lowercase();
        for prefix in ["npc_", "actor_", "character_"] {
            if let Some(rest) = s.strip_prefix(prefix) {
                s = rest.to_string();
                break;
            }
        }
        if let Some((head, tail)) = s.rsplit_once('_')
            && !head.is_empty()
            && tail.chars().all(|c| c.is_ascii_digit())
        {
            s = head.to_string();
        }
        s
    }

    /// Finds an actor index matching an exact name, case-insensitive name, or short alias.
    pub fn find_actor_index(&self, target: &str) -> Option<usize> {
        let q = target.trim();
        if q.is_empty() {
            return None;
        }
        let q_lower = q.to_ascii_lowercase();
        let q_short = Self::actor_short_id(q);
        self.sequence
            .actors
            .iter()
            .position(|a| a.name == q)
            .or_else(|| {
                self.sequence
                    .actors
                    .iter()
                    .position(|a| a.name.eq_ignore_ascii_case(q))
            })
            .or_else(|| {
                self.sequence.actors.iter().position(|a| {
                    Self::actor_short_id(&a.name) == q_short
                        || Self::actor_short_id(&a.name) == q_lower
                })
            })
    }

    fn sync_npc_positions_to_runtime(&mut self) {
        let t = self.sequence.current_time;
        for actor in &self.sequence.actors {
            let p = actor.root_position.sample(t, Vec3::ZERO).to_array();
            self.logic_runtime.set_npc_position(actor.name.clone(), p);
            let short = Self::actor_short_id(&actor.name);
            if short != actor.name {
                self.logic_runtime.set_npc_position(short, p);
            }
        }
    }

    /// Returns `true` when Editor First-Person fly camera wants OS cursor capture.
    pub fn wants_fps_cursor_lock(&self) -> bool {
        self.runtime_mode == StudioRuntimeMode::Editor
            && self.first_person_camera
            && self.fps_cursor_locked
            && !self.show_main_menu
            && !self.has_open_dialogue()
            && self.speech_bubble.is_none()
    }

    /// Triggers the built-in Guardian NPC dialogue through `GraphRuntime` (used by Logic "Test Dialogue").
    pub fn trigger_demo_dialogue(&mut self) {
        self.sync_npc_positions_to_runtime();
        let npc_id = self
            .sequence
            .actors
            .get(1)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "NPC_Guardian_02".to_string());
        self.interact_with_npc(&npc_id);
        if self.active_logic_dialogue.is_none() && !self.sequence.trigger.dialogue.is_empty() {
            self.narrative_mode = true;
            self.active_dialogue_node = Some(0);
        }
    }

    /// Fires `OnNpcInteract` for `actor_name` (matching exact name or normalized short ID),
    /// plus `GameEvent::NpcInteract` on `BehaviorRegistry`.
    pub fn interact_with_npc(&mut self, actor_name: &str) {
        let short = Self::actor_short_id(actor_name);
        let mut matched_ids: Vec<String> = Vec::new();
        for node in &self.logic_graph.nodes {
            if let NodeKind::OnNpcInteract { npc } = &node.kind {
                let is_match = npc.is_empty()
                    || npc.eq_ignore_ascii_case(actor_name)
                    || Self::actor_short_id(npc) == short;
                if is_match {
                    let fire_id = if npc.is_empty() {
                        actor_name.to_string()
                    } else {
                        npc.clone()
                    };
                    if !matched_ids.contains(&fire_id) {
                        matched_ids.push(fire_id);
                    }
                }
            }
        }
        if matched_ids.is_empty() {
            matched_ids.push(actor_name.to_string());
        }
        self.push_event_log(format!("[npc] Interacted with {actor_name} (id '{short}')"));
        for id in matched_ids {
            self.fire_logic_event(LogicEvent::NpcInteract { npc: id });
        }
        self.dispatch_game_event(GameEvent::NpcInteract {
            npc: actor_name.to_string(),
        });
    }

    /// Pushes a real live Horizon 26.3 gameplay event straight into the unified V8 SignalBus,
    /// Blackboard, Node Graph, Rhai Scripting, Behaviors, and RPG Session.
    pub fn dispatch_live_mc_event(&mut self, event: LogicEvent) {
        runtime_bridge::dispatch_logic_event(self, event);
    }

    /// Dispatches a canonical V8 [`GameSignal`] through the unified reactive bus.
    pub fn dispatch_signal(&mut self, signal: GameSignal) {
        runtime_bridge::dispatch_signal(self, signal);
    }

    /// Captures a pre-edit project snapshot for universal undo/redo.
    pub fn begin_doc_edit(&mut self, label: impl Into<String>) {
        runtime_bridge::begin_doc_edit(self, label);
    }

    /// Commits a pending universal undo/redo snapshot if the document changed.
    pub fn commit_doc_edit(&mut self) -> bool {
        runtime_bridge::commit_doc_edit(self)
    }

    /// Performs a unified Undo across both Document edits and Voxel edits.
    pub fn universal_undo(&mut self) {
        runtime_bridge::perform_universal_undo(self);
    }

    /// Performs a unified Redo across both Document edits and Voxel edits.
    pub fn universal_redo(&mut self) {
        runtime_bridge::perform_universal_redo(self);
    }

    /// Selects option `option_idx` on the currently active `studio-logic` dialogue view.
    pub fn choose_logic_dialogue(&mut self, option_idx: usize) {
        let effects = self.logic_runtime.choose(option_idx);
        self.apply_logic_effects(effects);
    }

    /// Fires a [`LogicEvent`] on `logic_runtime` and executes every resulting [`LogicEffect`].
    pub fn fire_logic_event(&mut self, event: LogicEvent) {
        let effects = self.logic_runtime.fire(event);
        self.apply_logic_effects(effects);
    }

    /// Dispatches a [`GameEvent`] through `BehaviorRegistry` and executes all matching actions.
    pub fn dispatch_game_event(&mut self, event: GameEvent) {
        runtime_bridge::dispatch_behavior_event(self, event);
    }

    /// Ticks live Studio runtimes (logic timers, subtitles, speech bubbles, title cards,
    /// fade curtain, NPC moves, Rhai `on_update`, and 20 Hz Flashback motion sampling).
    pub fn tick_runtime(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return;
        }

        // Advance dialogue typewriter clock & Twine runtime
        self.dialogue_time_s += dt;
        let cps = if self.ui_config.text_style.typewriter_enabled {
            self.ui_config.text_style.chars_per_sec.max(4.0)
        } else {
            10_000.0
        };
        if self.dialogue_tree_runtime.active_passage_id.is_some() {
            let revealed_new = self.dialogue_tree_runtime.tick(dt, cps);
            if revealed_new && self.ui_config.text_style.typewriter_blip_sound {
                self.pending_commands.push(StudioCommand::PlaySound {
                    sound: "typewriter_tick".to_string(),
                    volume: 0.42,
                });
            }
            let pending = self.dialogue_tree_runtime.drain_actions();
            if !pending.is_empty() {
                self.execute_narrative_actions(pending);
            }
        } else if let Some(view) = &self.active_logic_dialogue {
            let key = format!("{}::{}", view.speaker, view.text);
            if key != self.dialogue_last_text_key {
                self.dialogue_last_text_key = key;
                self.dialogue_typewriter_chars = 0.0;
            }
            let total = view.text.chars().count() as f32;
            let prev_c = self.dialogue_typewriter_chars.floor() as usize;
            self.dialogue_typewriter_chars = (self.dialogue_typewriter_chars + cps * dt).min(total);
            let next_c = self.dialogue_typewriter_chars.floor() as usize;
            if next_c > prev_c
                && self.ui_config.text_style.typewriter_enabled
                && self.ui_config.text_style.typewriter_blip_sound
            {
                self.pending_commands.push(StudioCommand::PlaySound {
                    sound: "typewriter_tick".to_string(),
                    volume: 0.42,
                });
            }
        } else if !self.dialogue_last_text_key.is_empty() {
            self.dialogue_last_text_key.clear();
            self.dialogue_typewriter_chars = 0.0;
        }

        if self.active_cutscene_remaining_s > 0.0 {
            self.active_cutscene_remaining_s = (self.active_cutscene_remaining_s - dt).max(0.0);
            if self.active_cutscene_remaining_s <= 0.0 {
                self.active_cutscene_name = None;
                self.active_cutscene_lock_camera = false;
            }
        }

        // Screen fade interpolation
        if self.screen_fade_rate > 0.0 {
            let delta = self.screen_fade_target - self.screen_fade_black;
            let step = self.screen_fade_rate * dt;
            if delta.abs() <= step {
                self.screen_fade_black = self.screen_fade_target;
                self.screen_fade_rate = 0.0;
            } else {
                self.screen_fade_black += delta.signum() * step;
            }
            self.cinematics.postfx.fade_black = self.screen_fade_black;
        }

        if let Some(card) = &mut self.title_card {
            card.fade_black = self.screen_fade_black;
            card.step(dt);
            if !card.is_active() {
                self.title_card = None;
            }
        }

        if let Some(bubble) = &mut self.speech_bubble {
            bubble.step(dt);
            if bubble.is_expired() {
                self.speech_bubble = None;
                self.speech_bubble_screen_pos = None;
            }
        }

        let tick_effs = self.logic_runtime.tick(dt);
        if !tick_effs.is_empty() {
            self.apply_logic_effects(tick_effs);
        }

        self.play_frame_counter = self.play_frame_counter.saturating_add(1);
        runtime_bridge::tick_v8_runtime(self, dt);
        self.tick_npc_moves_and_subtitles(dt);

        if self.runtime_mode == StudioRuntimeMode::PlayInHorizon {
            let upd = self.scripts.call_on_update(dt as f64);
            if !upd.is_empty() {
                self.apply_script_effects(upd);
            }

            if self.flash_recording {
                let cur_pos = self.telemetry.player_pos;
                let prev = self.last_flash_pos.replace(cur_pos).unwrap_or(cur_pos);
                let horiz_dist = Vec3::new(cur_pos.x - prev.x, 0.0, cur_pos.z - prev.z).length();
                let horiz_speed = horiz_dist / dt.max(1e-4);
                let speed_norm = (horiz_speed / 4.317).clamp(0.0, 1.35);
                self.flash_walk_phase += horiz_dist * 2.3;
                self.flash_record_time += dt as f64;
                self.flash_record_accum += dt as f64;
                if self.flash_record_accum >= 0.05 {
                    self.flash_record_accum -= 0.05;
                    self.flash_clip.push_sample(ReplaySample {
                        time: self.flash_record_time,
                        position: cur_pos,
                        yaw_deg: self.telemetry.player_yaw,
                        pitch_deg: self.telemetry.player_pitch,
                        walk_phase: self.flash_walk_phase,
                        speed_norm,
                    });
                }
            }
        }
    }

    pub(crate) fn apply_vanilla_hud_visibility(&mut self, layer: &str, visible: bool) {
        let trimmed = layer.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
            if visible {
                self.engine_overrides.hud_mode = HudOverrideMode::Vanilla1To1;
                self.engine_overrides.hidden_vanilla_layers.clear();
            } else {
                self.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
            }
            self.push_event_log(format!("[hud] Vanilla HUD all layers visible={visible}"));
            return;
        }
        let norm = if trimmed.contains(':') {
            trimmed.to_ascii_lowercase()
        } else {
            format!("minecraft:{}", trimmed.to_ascii_lowercase())
        };
        self.engine_overrides.set_layer_hidden(&norm, !visible);
        if !visible && self.engine_overrides.hud_mode == HudOverrideMode::Vanilla1To1 {
            self.engine_overrides.hud_mode = HudOverrideMode::SelectiveLayers;
        }
        self.push_event_log(format!("[hud] Layer '{norm}' visible={visible}"));
    }

    /// Executes every [`LogicEffect`] emitted by `studio_logic::GraphRuntime` via the unified V8 funnel.
    pub fn apply_logic_effects(&mut self, effects: Vec<LogicEffect>) {
        runtime_bridge::apply_effects(self, effects);
    }

    /// Executes declarative [`BehaviorAction`]s returned by `BehaviorRegistry::dispatch` via the unified V8 funnel.
    pub fn apply_behavior_actions(&mut self, actions: Vec<BehaviorAction>) {
        runtime_bridge::apply_behavior_actions(self, actions);
    }

    fn tick_npc_moves_and_subtitles(&mut self, dt: f32) {
        if let Some((_, rem)) = &mut self.active_subtitle {
            *rem -= dt;
            if *rem <= 0.0 {
                self.active_subtitle = None;
            }
        }

        if self.active_npc_moves.is_empty() {
            return;
        }
        let t = self.sequence.current_time;
        let in_play = self.runtime_mode == StudioRuntimeMode::PlayInHorizon;
        let mut remaining = Vec::with_capacity(self.active_npc_moves.len());
        for mv in std::mem::take(&mut self.active_npc_moves) {
            if let Some(rig) = self.sequence.actors.get_mut(mv.actor_idx) {
                let cur = if in_play {
                    self.runtime_actor_positions
                        .get(&mv.actor_idx)
                        .copied()
                        .unwrap_or_else(|| rig.root_position.sample(t, Vec3::ZERO))
                } else {
                    rig.root_position.sample(t, Vec3::ZERO)
                };
                let delta = mv.target - cur;
                let dist = delta.length();
                let step = mv.speed * dt;
                let (next_pos, done) = if dist <= step + 1e-3 {
                    (mv.target, true)
                } else {
                    (cur + (delta / dist) * step, false)
                };
                if in_play {
                    // Non-destructive PIE: update runtime override map, NEVER pollute authored keyframes!
                    self.runtime_actor_positions.insert(mv.actor_idx, next_pos);
                } else {
                    rig.root_position
                        .set_key(t, next_pos, Interpolation::Linear);
                }
                self.logic_runtime
                    .set_npc_position(mv.npc_key.clone(), next_pos.to_array());
                if !done {
                    remaining.push(mv);
                }
            }
        }
        self.active_npc_moves = remaining;
    }

    /// Converts `self.flash_clip` into an editable keyframed Actor on the Timeline.
    pub fn bake_flashback_clip_to_timeline(&mut self) {
        if self.flash_clip.is_empty() {
            return;
        }
        let clip = self.flash_clip.clone();
        let n = self.sequence.actors.len() + 1;
        let name = format!("Flashback_Actor_{n:02}");
        let rig = clip.bake_to_rig_track(&name, "alex");
        let clip_dur = clip.duration();
        if clip_dur > self.sequence.duration {
            self.sequence.duration = clip_dur;
            self.play_range.1 = self.sequence.total_frames().max(1);
        }
        self.sequence.actors.push(rig);
        let idx = self.sequence.actors.len() - 1;
        self.selection = Selection::ActorBone {
            actor: idx,
            bone: BoneId::Root,
        };
        self.sequence.current_time = 0.0;
        self.status_message = format!(
            "Flashback baked to Timeline: '{name}' ({} keys, {:.2}s)",
            clip.samples.len(),
            clip_dur
        );
    }

    /// Executes every [`ScriptEffect`] emitted by `studio_scripting::ScriptRuntime` via the unified V8 funnel.
    pub fn apply_script_effects(&mut self, effects: Vec<ScriptEffect>) {
        runtime_bridge::apply_script_effects(self, effects);
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let in_play = self.is_playing_experience();
        let standalone = self.standalone_mode;

        // Phase A (before `egui_wants_keyboard_input`): Global editor modals & modified shortcuts.
        // Strictly gated by `!in_play && !standalone` so Play Mode and Standalone are never interrupted.
        if !in_play && !standalone {
            let mut toggle_palette = false;
            let mut toggle_hub = false;
            let mut trigger_save = false;
            let mut switch_ws_global: Option<Workspace> = None;
            let mut close_modal = false;
            let modal_open = self.command_palette_open
                || self.world_hub_open
                || self.shortcuts_modal_open
                || self.mod_subsystems_open
                || self.active_mod_overlay.is_some();

            let consume_exact = |i: &mut egui::InputState,
                                 need_ctrl: bool,
                                 need_shift: bool,
                                 need_alt: bool,
                                 target_key: Key|
             -> bool {
                let mut matched = false;
                i.events.retain(|ev| {
                    let is_match = matches!(
                        ev,
                        egui::Event::Key {
                            key: ev_key,
                            modifiers: ev_mods,
                            pressed: true,
                            ..
                        } if *ev_key == target_key
                            && (ev_mods.ctrl || ev_mods.command) == need_ctrl
                            && ev_mods.shift == need_shift
                            && ev_mods.alt == need_alt
                    );
                    if is_match {
                        matched = true;
                    }
                    !is_match
                });
                matched
            };

            ctx.input_mut(|i| {
                if consume_exact(i, true, false, false, Key::K)
                    || consume_exact(i, true, true, false, Key::P)
                {
                    toggle_palette = true;
                } else if consume_exact(i, true, false, false, Key::O) {
                    toggle_hub = true;
                } else if consume_exact(i, true, false, false, Key::S) {
                    trigger_save = true;
                } else if consume_exact(i, true, false, false, Key::Num1) {
                    switch_ws_global = Some(Workspace::Build);
                } else if consume_exact(i, true, false, false, Key::Num2) {
                    switch_ws_global = Some(Workspace::Animate);
                } else if consume_exact(i, true, false, false, Key::Num3) {
                    switch_ws_global = Some(Workspace::Logic);
                } else if consume_exact(i, true, false, false, Key::Num4) {
                    switch_ws_global = Some(Workspace::Ui);
                } else if consume_exact(i, true, false, false, Key::Num5) {
                    switch_ws_global = Some(Workspace::Game);
                } else if consume_exact(i, true, false, false, Key::Num6) {
                    switch_ws_global = Some(Workspace::Playtest);
                } else if consume_exact(i, true, false, false, Key::Num0)
                    || consume_exact(i, true, false, false, Key::Num7)
                {
                    switch_ws_global = Some(Workspace::AiChat);
                } else if modal_open && consume_exact(i, false, false, false, Key::Escape) {
                    close_modal = true;
                }
            });

            if toggle_palette {
                if self.command_palette_open {
                    self.command_palette_open = false;
                    self.command_palette_just_opened = false;
                } else {
                    self.open_command_palette();
                }
                return;
            }
            if toggle_hub {
                if self.world_hub_open {
                    self.world_hub_open = false;
                } else {
                    self.open_world_hub(0);
                }
                return;
            }
            if trigger_save {
                self.trigger_save_project();
                return;
            }
            if let Some(ws) = switch_ws_global {
                self.forced_workspace = None;
                self.set_workspace(ws);
                return;
            }
            if close_modal {
                self.command_palette_open = false;
                self.command_palette_just_opened = false;
                self.world_hub_open = false;
                self.shortcuts_modal_open = false;
                self.workbench.drawer_open = false;
                self.mod_subsystems_open = false;
                if self.active_mod_overlay.is_some() {
                    self.pending_commands.push(StudioCommand::CloseModOverlay);
                }
                return;
            }
            if modal_open {
                // Keep background editor single-key shortcuts quiet while a top-level modal is open.
                return;
            }
        }

        // Phase B (after `egui_wants_keyboard_input`): preserves native TextEdit editing/Ctrl+Z
        // and all existing Dialogue, PlayInHorizon, Hotbar, Fly, Gizmo, and Keyframe shortcuts.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut enter_play_mode = false;
        let mut exit_play_mode = false;
        let mut toggle_fp = false;
        let mut dialogue_choice: Option<usize> = None;
        let mut dismiss_dialogue = false;
        let mut advance_speech = false;
        let mut toggle_standalone_menu = false;
        let mut toggle_director_tab = false;
        let mut trigger_undo = false;
        let mut trigger_redo = false;
        let mut trigger_duplicate = false;
        let mut toggle_workbench_drawer = false;
        let mut trigger_delete = false;
        let mut trigger_hide = false;
        let mut trigger_unhide_all = false;
        let mut trigger_frame_selected = false;
        let mut trigger_frame_all = false;
        let mut toggle_rpg_inventory = false;
        let mut close_rpg_overlays = false;
        let mut skip_cutscene = false;

        let dialogue_open = self.has_open_dialogue();
        let speech_open = self.speech_bubble.is_some();
        let menu_open = self.show_main_menu;

        ctx.input(|i| {
            // Standalone Main Menu: Esc toggles menu
            if standalone && menu_open {
                if i.key_pressed(Key::Escape) {
                    toggle_standalone_menu = true;
                }
                return;
            }

            // 1. While Studio Dialogue is open, 1-9 select dialogue choices, Esc dismisses.
            if dialogue_open {
                if i.key_pressed(Key::Escape) {
                    dismiss_dialogue = true;
                } else if !i.modifiers.ctrl && !i.modifiers.alt {
                    let num_keys = [
                        Key::Num1,
                        Key::Num2,
                        Key::Num3,
                        Key::Num4,
                        Key::Num5,
                        Key::Num6,
                        Key::Num7,
                        Key::Num8,
                        Key::Num9,
                    ];
                    for (idx, key) in num_keys.into_iter().enumerate() {
                        if i.key_pressed(key) {
                            dialogue_choice = Some(idx);
                            break;
                        }
                    }
                    if dialogue_choice.is_none()
                        && (i.key_pressed(Key::Space) || i.key_pressed(Key::Enter))
                        && (self.dialogue_tree_runtime.active_passage_id.is_some()
                            || self
                                .active_logic_dialogue
                                .as_ref()
                                .is_some_and(|v| v.choices.is_empty()))
                    {
                        dialogue_choice = Some(0);
                    }
                }
                return;
            }

            // 2. PlayInHorizon Mode: leave WASD/E/1-9/bare F5 untouched for real Horizon!
            //    Only intercept Shift+F5 (return to Editor), speech bubble advance, or standalone Esc.
            if in_play {
                if i.key_pressed(Key::F5) && i.modifiers.shift {
                    exit_play_mode = true;
                    return;
                }
                if self.cutscene.is_active()
                    && (i.key_pressed(Key::Escape) || i.key_pressed(Key::Space))
                {
                    skip_cutscene = true;
                    return;
                }
                if self.rpg_session.is_some()
                    && !i.modifiers.ctrl
                    && !i.modifiers.alt
                    && i.key_pressed(Key::Tab)
                {
                    toggle_rpg_inventory = true;
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    if self.rpg_inventory_open || self.rpg_active_shop.is_some() {
                        close_rpg_overlays = true;
                        return;
                    }
                    if standalone {
                        toggle_standalone_menu = true;
                        return;
                    }
                }
                if speech_open && (i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)) {
                    advance_speech = true;
                }
                return;
            }

            // 3. Editor Mode shortcuts
            let in_anim_stage = self.workspace == Workspace::Animate
                && self.anim_stage.mode != AnimateStageMode::Scene;
            if i.key_pressed(Key::F5) {
                enter_play_mode = true;
            }
            if i.key_pressed(Key::Escape) {
                if self.workbench.drawer_open {
                    self.workbench.drawer_open = false;
                } else if self.entity_library.picker_open_at.is_some() {
                    self.close_entity_library_picker();
                } else if self.context_menu_world_pos.is_some() {
                    self.close_viewport_context_menu();
                } else if self.gizmo.axis_lock.is_some() {
                    self.gizmo.clear_axis_lock();
                    self.status_message = "Axis constraint cleared".to_string();
                } else if self.first_person_camera {
                    toggle_fp = true;
                } else if self.voxel.box_anchor.is_some()
                    || self.voxel.extrude_anchor.is_some()
                    || self.voxel.wall_anchor.is_some()
                {
                    self.voxel.box_anchor = None;
                    self.voxel.extrude_anchor = None;
                    self.voxel.wall_anchor = None;
                    self.status_message = "Voxel tool anchor cancelled".to_string();
                } else if self.voxel.is_sculpting() {
                    self.enter_object_select_mode();
                }
            }

            // Build Hotbar keys 1-9 (without Ctrl/Alt/Cmd)
            if !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.command
                && (self.workspace == Workspace::Build
                    || self.workspace == Workspace::Playtest
                    || self.voxel.enabled)
            {
                let num_keys = [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                    Key::Num8,
                    Key::Num9,
                ];
                for (slot_idx, key) in num_keys.into_iter().enumerate() {
                    if i.key_pressed(key) {
                        self.select_hotbar_slot(slot_idx);
                    }
                }
            }

            // First-person fly toggle (F) + ALWAYS-ON free-space 3D Editor WASD + Space(Up) / C or solo Ctrl(Down)!
            if !in_anim_stage
                && !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.shift
                && i.key_pressed(Key::F)
            {
                toggle_fp = true;
            }
            let ctrl_shortcut_pressed = i.modifiers.ctrl
                && [
                    Key::Z,
                    Key::Y,
                    Key::S,
                    Key::K,
                    Key::O,
                    Key::P,
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num0,
                    Key::Num7,
                    Key::A,
                    Key::C,
                    Key::V,
                    Key::X,
                    Key::D,
                ]
                .into_iter()
                .any(|k| i.key_pressed(k));
            let ctrl_only_down = i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.shift
                && !ctrl_shortcut_pressed;
            let shift_d_pressed =
                i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::D);
            let shift_a_pressed = i.modifiers.shift
                && !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.command
                && i.key_pressed(Key::A);

            let viewport_nav_active = self.first_person_camera
                || self.active_viewport_hovered
                || i.pointer.secondary_down();
            let editor_cam_free = (!i.modifiers.ctrl || ctrl_only_down)
                && !i.modifiers.alt
                && self.context_menu_world_pos.is_none()
                && self.entity_library.picker_open_at.is_none()
                && viewport_nav_active;
            if editor_cam_free {
                let dt = i.unstable_dt.clamp(1.0 / 240.0, 0.05);
                let dist_boost = (self.active_camera().distance * 0.08).clamp(1.0, 3.5);
                let base_speed = if i.modifiers.shift { 14.0 * 2.4 } else { 14.0 };
                let step = base_speed * dist_boost * dt;
                let mut fwd = 0.0f32;
                let mut right = 0.0f32;
                let mut up = 0.0f32;
                if i.key_down(Key::W) || i.key_down(Key::ArrowUp) {
                    fwd += step;
                }
                if i.key_down(Key::S) || i.key_down(Key::ArrowDown) {
                    fwd -= step;
                }
                if !shift_d_pressed && (i.key_down(Key::D) || i.key_down(Key::ArrowRight)) {
                    right += step;
                }
                if !shift_a_pressed && (i.key_down(Key::A) || i.key_down(Key::ArrowLeft)) {
                    right -= step;
                }
                // Space moves UP (+Y) in Editor viewport (NO first-person mode required!);
                // E also ascends while RMB-flying or in FP mode so bare E stays free for Extrude in Build!
                let rmb_or_fp = self.first_person_camera || i.pointer.secondary_down();
                if (!i.modifiers.shift && i.key_down(Key::Space))
                    || (rmb_or_fp && i.key_down(Key::E))
                {
                    up += step;
                }
                // C or solo Ctrl moves DOWN (-Y) (NO first-person mode required!)
                if i.key_down(Key::C) || ctrl_only_down || (rmb_or_fp && i.key_down(Key::Q)) {
                    up -= step;
                }
                if fwd != 0.0 || right != 0.0 || up != 0.0 {
                    self.active_camera_mut()
                        .free_fly(fwd, right, up, rmb_or_fp);
                }
                if self.first_person_camera {
                    return;
                }
            }

            // Blender-style X / Y / Z axis constraint while dragging a 3D gizmo
            if self.gizmo.dragging.is_some() && !i.modifiers.ctrl && !i.modifiers.alt {
                if i.key_pressed(Key::X) {
                    self.gizmo.toggle_axis_lock(GizmoAxis::X);
                } else if i.key_pressed(Key::Y) {
                    self.gizmo.toggle_axis_lock(GizmoAxis::Y);
                } else if i.key_pressed(Key::Z) {
                    self.gizmo.toggle_axis_lock(GizmoAxis::Z);
                }
            }

            // Select 3D Objects mode (V): exits sculpting without overwriting gizmo_mode
            if !in_anim_stage
                && !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.shift
                && i.key_pressed(Key::V)
            {
                self.enter_object_select_mode();
            }

            // Voxel Block Editor shortcuts (B toggle, Alt+1..6 tools, Ctrl+Z/Y undo/redo, [ ] radius)
            if !in_anim_stage && !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::B) {
                self.voxel.enabled = !self.voxel.enabled;
                self.voxel.box_anchor = None;
                self.voxel.extrude_anchor = None;
                self.voxel.wall_anchor = None;
                self.status_message = if self.voxel.enabled {
                    format!(
                        "Block Editor ON — {} ({})",
                        self.voxel.tool.label(),
                        self.voxel.active_block_id
                    )
                } else {
                    "Block Editor OFF (Rig/Scene mode)".to_string()
                };
            }
            if i.modifiers.ctrl && i.key_pressed(Key::Z) {
                if i.modifiers.shift {
                    trigger_redo = true;
                } else {
                    trigger_undo = true;
                }
            } else if i.modifiers.ctrl && i.key_pressed(Key::Y) {
                trigger_redo = true;
            }
            if self.voxel.enabled {
                if i.modifiers.alt {
                    if i.key_pressed(Key::Num1) {
                        self.voxel.tool = VoxelEditTool::Place;
                    } else if i.key_pressed(Key::Num2) {
                        self.voxel.tool = VoxelEditTool::Break;
                    } else if i.key_pressed(Key::Num3) {
                        self.voxel.tool = VoxelEditTool::Paint;
                    } else if i.key_pressed(Key::Num4) {
                        self.voxel.tool = VoxelEditTool::BrushSphere;
                    } else if i.key_pressed(Key::Num5) {
                        self.voxel.tool = VoxelEditTool::BoxFill;
                    } else if i.key_pressed(Key::Num6) {
                        self.voxel.tool = VoxelEditTool::Eyedropper;
                    }
                }
                if i.key_pressed(Key::OpenBracket) {
                    self.voxel.brush_radius = (self.voxel.brush_radius - 1).max(1);
                } else if i.key_pressed(Key::CloseBracket) {
                    self.voxel.brush_radius = (self.voxel.brush_radius + 1).min(5);
                }
            }

            // Timeline Play/Pause: Shift+Space everywhere in Editor Mode, OR bare Space when NOT over the 3D viewport
            if !in_anim_stage
                && ((i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::Space))
                    || (!i.modifiers.ctrl
                        && !i.modifiers.alt
                        && !i.modifiers.shift
                        && !self.active_viewport_hovered
                        && !self.first_person_camera
                        && !i.pointer.secondary_down()
                        && i.key_pressed(Key::Space)))
            {
                self.sequence.playing = !self.sequence.playing;
            }

            // Blender manipulation shortcuts (G=Move, R=Rotate or Schematic +90°, T/Alt+S=Scale, E=Extrude)
            if !in_anim_stage
                && !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.shift
                && i.key_pressed(Key::G)
            {
                self.set_transform_tool(GizmoMode::Translate);
            }
            if !in_anim_stage
                && !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.shift
                && i.key_pressed(Key::R)
            {
                if self.voxel.is_sculpting() && self.voxel.tool == VoxelEditTool::SchematicPaste {
                    self.voxel.schematic_rotation = (self.voxel.schematic_rotation + 1) % 4;
                    self.status_message = format!(
                        "Schematic Rotation: {}°",
                        u32::from(self.voxel.schematic_rotation) * 90
                    );
                } else {
                    self.set_transform_tool(GizmoMode::Rotate);
                }
            }
            let scale_shortcut = !i.modifiers.ctrl
                && !i.modifiers.shift
                && if i.modifiers.alt {
                    i.key_pressed(Key::S)
                } else {
                    i.key_pressed(Key::T) || (!editor_cam_free && i.key_pressed(Key::S))
                };
            if scale_shortcut {
                self.set_transform_tool(GizmoMode::Scale);
            }
            if self.workspace == Workspace::Build
                && !i.pointer.secondary_down()
                && !self.first_person_camera
                && !i.modifiers.ctrl
                && !i.modifiers.alt
                && !i.modifiers.shift
                && i.key_pressed(Key::E)
            {
                self.voxel.enabled = true;
                self.voxel.tool = VoxelEditTool::Extrude;
                self.status_message = format!(
                    "Extrude Tool (E) · {} · depth={}",
                    self.voxel.extrude_mode.label(),
                    self.voxel.extrude_depth
                );
            }

            // Blender scene management shortcuts (Shift+A Workbench, Shift+D duplicate, Delete, H/Alt+H hide/unhide, . frame, Home reset)
            if shift_a_pressed {
                toggle_workbench_drawer = true;
            }
            if shift_d_pressed {
                trigger_duplicate = true;
            }
            if !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::Delete) {
                trigger_delete = true;
            }
            if !i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(Key::H) {
                if i.modifiers.alt {
                    trigger_unhide_all = true;
                } else {
                    trigger_hide = true;
                }
            }
            if !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::Period) {
                trigger_frame_selected = true;
            }
            if !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::Home) {
                trigger_frame_all = true;
            }
            if i.key_pressed(Key::Tab) {
                toggle_director_tab = true;
            }
            if i.key_pressed(Key::I) {
                let t = self.sequence.current_time;
                let interp = self.active_interpolation;
                match self.selection {
                    Selection::DirectorCamera => {
                        let pose = self.sequence.camera.sample(t);
                        self.sequence.camera.set_key(t, pose, interp);
                        self.status_message =
                            format!("Keyframe inserted: Director Camera @ {t:.2}s");
                    }
                    Selection::ActorBone { actor, bone } => {
                        if let Some(rig) = self.sequence.actors.get_mut(actor) {
                            let rot = rig.bone_rotation_at(bone, t);
                            rig.set_bone_rotation(bone, t, rot, interp);
                            if bone == BoneId::Root {
                                let p = rig.root_position.sample(t, Vec3::ZERO);
                                rig.root_position.set_key(t, p, interp);
                            }
                            self.status_message = format!(
                                "Keyframe inserted: {}::{} @ {t:.2}s",
                                rig.name,
                                bone.label()
                            );
                        }
                    }
                    Selection::IkTarget { actor, bone } => {
                        if let Some(rig) = self.sequence.actors.get_mut(actor) {
                            let target = rig.ik_target_at(bone, t);
                            rig.set_ik_target(bone, t, target, interp);
                            self.status_message = format!(
                                "IK Keyframe inserted: {}::{} @ {t:.2}s",
                                rig.name,
                                bone.label()
                            );
                        }
                    }
                    _ => {}
                }
            }
        });

        if dismiss_dialogue {
            self.dialogue_tree_runtime.stop();
            self.active_logic_dialogue = None;
            self.active_dialogue_node = None;
        } else if let Some(choice_idx) = dialogue_choice {
            if self.dialogue_tree_runtime.active_passage_id.is_some() {
                let choices_len = self
                    .dialogue_tree_runtime
                    .available_choices(&self.dialogue_tree)
                    .len();
                if choices_len == 0 || !self.dialogue_tree_runtime.line_complete {
                    self.dialogue_tree_runtime
                        .advance_or_finish(&self.dialogue_tree);
                    let acts = self.dialogue_tree_runtime.drain_actions();
                    self.execute_narrative_actions(acts);
                } else if choice_idx < choices_len {
                    let acts = self
                        .dialogue_tree_runtime
                        .choose(&self.dialogue_tree, choice_idx);
                    self.execute_narrative_actions(acts);
                    let more = self.dialogue_tree_runtime.drain_actions();
                    self.execute_narrative_actions(more);
                }
            } else if let Some(view) = &self.active_logic_dialogue {
                if view.choices.is_empty() || choice_idx < view.choices.len() {
                    self.choose_logic_dialogue(choice_idx);
                }
            } else if let Some(node_idx) = self.active_dialogue_node
                && let Some(choice) = self
                    .sequence
                    .trigger
                    .dialogue
                    .get(node_idx)
                    .and_then(|n| n.choices.get(choice_idx))
                    .cloned()
            {
                if let Some(act) = &choice.action {
                    self.apply_dialogue_action(act);
                }
                self.active_dialogue_node = choice.next_node;
            }
        }

        if toggle_standalone_menu {
            self.show_main_menu = !self.show_main_menu;
        }
        if advance_speech {
            self.advance_speech_bubble();
        }
        if toggle_fp {
            self.toggle_first_person_camera();
        }
        if toggle_director_tab {
            let next = if self.use_director_camera() {
                ViewportCameraBinding::EditorPerspective
            } else {
                ViewportCameraBinding::DirectorTimeline
            };
            self.set_active_camera_binding(next);
        }
        if skip_cutscene {
            self.cutscene.skip();
        }
        if toggle_rpg_inventory {
            self.rpg_inventory_open = !self.rpg_inventory_open;
            if self.rpg_inventory_open {
                self.rpg_active_shop = None;
            }
        }
        if close_rpg_overlays {
            self.rpg_inventory_open = false;
            self.rpg_active_shop = None;
        }
        if trigger_undo {
            self.universal_undo();
        } else if trigger_redo {
            self.universal_redo();
        }
        if toggle_workbench_drawer {
            if self.workbench.drawer_open {
                self.workbench.drawer_open = false;
            } else {
                let anchor = self
                    .hovered_world_block
                    .map(|h| h.adjacent.as_vec3() + Vec3::new(0.5, 0.0, 0.5))
                    .or(self.last_raycast_world_pos.filter(|p| p.is_finite()))
                    .unwrap_or_else(|| self.active_camera().target);
                self.open_workbench(None, Some(anchor));
            }
        }
        if trigger_duplicate {
            self.duplicate_selected();
        }
        if trigger_delete {
            self.delete_selected();
        }
        if trigger_hide {
            self.toggle_hide_selected();
        } else if trigger_unhide_all {
            self.unhide_all();
        }
        if trigger_frame_selected {
            self.frame_selected_camera();
        } else if trigger_frame_all {
            let spawn = self.world_spawn;
            let cam = self.active_camera_mut();
            cam.target = spawn + Vec3::new(0.0, 1.5, 0.0);
            cam.distance = 14.0;
            cam.yaw = 0.65;
            cam.pitch = 0.36;
            self.status_message = "Camera reset to frame scene (Home)".to_string();
        }
        if exit_play_mode {
            self.exit_play_mode();
        } else if enter_play_mode {
            self.enter_play_mode();
        }
    }

    pub fn take_commands(&mut self) -> Vec<StudioCommand> {
        std::mem::take(&mut self.pending_commands)
    }

    /// Updates narrative trigger proximity detection when Narrative Preview is enabled in Editor/Logic mode.
    pub fn tick_narrative(&mut self) {
        if !self.narrative_mode || self.is_playing_experience() {
            return;
        }
        let Some(hero) = self.sequence.actors.first() else {
            return;
        };
        let pos = hero
            .root_position
            .sample(self.sequence.current_time, Vec3::ZERO)
            + Vec3::new(0.0, 0.9, 0.0);
        let inside = self.sequence.trigger.contains(pos);
        if inside && self.trigger_armed && !self.has_open_dialogue() {
            self.trigger_armed = false;
            let zone = self.sequence.trigger.name.clone();
            let hero_name = hero.name.clone();
            self.fire_logic_event(LogicEvent::TriggerEnter {
                zone: zone.clone(),
                entity: hero_name.clone(),
            });
            self.status_message = format!("Trigger '{zone}' activated by {hero_name}");
        } else if !inside {
            self.trigger_armed = true;
        }
    }

    pub(crate) fn apply_dialogue_action(&mut self, action: &str) {
        let eff = self.scripts.call_on_dialogue_action(action);
        if !eff.is_empty() {
            self.apply_script_effects(eff);
            return;
        }
        match action {
            "play_cutscene" => {
                self.set_active_camera_binding(ViewportCameraBinding::DirectorTimeline);
                self.sequence.playing = true;
                self.status_message = "Narrative action: Director Cam active".to_string();
            }
            "set_sunset" => {
                self.time_of_day = 0.51;
                self.pending_commands
                    .push(StudioCommand::SetTimeOfDay((0.51 * 24_000.0) as i64));
                self.status_message = "Narrative action: Sunset".to_string();
            }
            "set_day" => {
                self.time_of_day = 0.18;
                self.pending_commands
                    .push(StudioCommand::SetTimeOfDay((0.18 * 24_000.0) as i64));
                self.status_message = "Narrative action: Morning".to_string();
            }
            _ => {}
        }
    }

    /// Renders the complete Multi-Viewport Studio IDE inside an `egui 0.38` root `Ui`.
    pub fn draw_ui(
        &mut self,
        ui: &mut egui::Ui,
        viewport_textures: &BTreeMap<ViewportId, egui::TextureId>,
    ) {
        if !self.theme_applied {
            theme::apply_theme(ui.ctx());
            self.theme_applied = true;
        }
        if let Some(ws) = self.forced_workspace
            && ws != self.workspace
        {
            self.set_workspace(ws);
        }

        // Reset per-frame viewport pointer routing & Schematic / Animation Studio visibility before dock render.
        self.active_viewport_hovered = false;
        self.viewport_hover_ray = None;
        self.schematic_studio.is_visible_this_frame = false;
        self.anim_stage.is_visible_this_frame = false;
        if self.pending_open_schematic_studio {
            self.pending_open_schematic_studio = false;
            self.open_schematic_studio();
        }

        self.handle_shortcuts(ui.ctx());
        self.tick_narrative();

        // OS Drag-and-Drop audio files (.wav, .ogg, .mp3, .flac) straight onto the Timeline.
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| {
                            matches!(
                                ext.to_ascii_lowercase().as_str(),
                                "wav" | "ogg" | "mp3" | "flac"
                            )
                        })
                })
                .collect()
        });
        if !dropped.is_empty() {
            self.sequence.ensure_audio_tracks_and_ids();
            let track_id = self.sequence.audio_tracks.first().map_or(1, |t| t.id);
            let start_t = self.sequence.current_time.max(0.0);
            self.begin_doc_edit("Drop Audio File(s) onto Timeline");
            let mut last_id = None;
            for (idx, path) in dropped.iter().enumerate() {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Audio Clip")
                    .to_owned();
                let clip = studio_timeline::AudioTrackClip::new_custom(
                    0,
                    track_id,
                    name,
                    path.display().to_string(),
                    start_t + idx as f64 * 0.25,
                );
                last_id = Some(self.sequence.add_audio_clip(clip));
            }
            if let Some(id) = last_id {
                self.set_single_selection(Selection::AudioClip(id));
            }
            self.commit_doc_edit();
            self.status_message = format!("Dropped {} audio file(s) @ {start_t:.2}s", dropped.len());
        }

        if self.standalone_mode {
            let primary_tex = viewport_textures.get(&PRIMARY_VIEWPORT_ID).copied();
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    viewport::draw_viewport_slot(self, ui, PRIMARY_VIEWPORT_ID, primary_tex);
                });
            return;
        }

        toolbar::draw_top_bar(self, ui);
        toolbar::draw_status_bar(self, ui);

        let dock_style = theme::dock_style(ui.style().as_ref());
        let mut dock_state = std::mem::replace(&mut self.dock_state, DockState::new(vec![]));
        let mut viewer = StudioTabViewer {
            state: self,
            viewport_textures,
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                DockArea::new(&mut dock_state)
                    .style(dock_style)
                    .show_inside(ui, &mut viewer);
            });
        self.dock_state = dock_state;

        // Fulfill deferred tab focus/open actions queued from inside docked panels (e.g. Blueprint Studio / Paste in World).
        if self.pending_open_schematic_studio {
            self.pending_open_schematic_studio = false;
            self.open_schematic_studio();
            ui.ctx().request_repaint();
        }
        if let Some(tab) = self.pending_focus_tab.take() {
            toolbar::ensure_tab_open_and_focused(self, tab);
            ui.ctx().request_repaint();
        }

        if !self.is_playing_experience() && self.workbench.drawer_open {
            let primary_rect = self.primary_viewport().screen_rect;
            let mut drawer_outcome = workbench::UiOutcome::default();
            workbench::draw_workbench_drawer(ui.ctx(), self, &mut drawer_outcome, primary_rect);
            self.apply_ui_outcome(drawer_outcome);
        }

        if self.video_export_open {
            draw_video_export_window(self, ui.ctx());
        }
        if self.undo_history_popup_open {
            draw_undo_history_window(self, ui.ctx());
        }
        command_palette::draw_command_palette(self, ui.ctx());
        command_palette::draw_shortcuts_modal(self, ui.ctx());
        world_hub::draw_world_hub(self, ui.ctx());
        mod_overlays::draw_active_mod_overlay(self, ui.ctx());
        mod_overlays::draw_mod_subsystems_modal(self, ui.ctx());
        mod_overlays::draw_mod_overlay_toast(self, ui.ctx());

        // Smart Auto-Snap global drag lifecycle: cancel on Esc or release outside viewport,
        // and paint a compact floating cursor badge while dragging from Workbench toward 3D Viewport.
        if self.auto_snap.is_active() {
            let (esc, released, pointer_pos) = ui.ctx().input(|i| {
                (
                    i.key_pressed(Key::Escape),
                    i.pointer.primary_released(),
                    i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
                )
            });
            if esc || (!self.auto_snap.click_armed && released) {
                self.auto_snap.cancel();
            } else if !self.active_viewport_hovered
                && let Some(pos) = pointer_pos
                && let Some(payload) = &self.auto_snap.active_payload
            {
                let label = format!("Drag to 3D Viewport: {}", payload.display_label());
                egui::Area::new(egui::Id::unique("studio_autosnap_drag_ghost"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos + egui::vec2(14.0, 14.0))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(egui::Color32::from_rgba_unmultiplied(24, 28, 34, 236))
                            .stroke(egui::Stroke::new(1.0, theme::ACCENT_BLUE))
                            .corner_radius(egui::CornerRadius::same(theme::CORNER_RADIUS_U8))
                            .inner_margin(Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(label)
                                        .size(11.0)
                                        .strong()
                                        .color(egui::Color32::WHITE),
                                );
                            });
                    });
            }
        }
    }

    /// Single-viewport convenience helper wrapping [`Self::draw_ui`].
    pub fn draw_ui_single(&mut self, ui: &mut egui::Ui, viewport_tex: egui::TextureId) {
        let mut map = BTreeMap::new();
        map.insert(PRIMARY_VIEWPORT_ID, viewport_tex);
        self.draw_ui(ui, &map);
    }
}

/// Renders the Multi-Viewport Studio IDE onto `ctx` using zero-copy GPU textures per open `ViewportId`.
///
/// Designed for `egui::Context::begin_pass` / `end_pass` or `egui::Context::run` hosts (such as `studio-engine`).
/// When calling from `egui::Context::run_ui(|ui| ...)`, call [`StudioState::draw_ui`] directly.
pub fn draw_studio_ui(
    state: &mut StudioState,
    ctx: &egui::Context,
    viewport_textures: &BTreeMap<ViewportId, egui::TextureId>,
) {
    ctx.root_ui(|ui| {
        state.draw_ui(ui, viewport_textures);
    });
}

/// Convenience single-viewport entry point wrapping [`draw_studio_ui`].
pub fn draw_studio_ui_single(
    state: &mut StudioState,
    ctx: &egui::Context,
    viewport_tex: egui::TextureId,
) {
    let mut map = BTreeMap::new();
    map.insert(PRIMARY_VIEWPORT_ID, viewport_tex);
    draw_studio_ui(state, ctx, &map);
}

/// Renders the floating Video Export Dialog (Resolution, Aspect Ratio including 9:16 Vertical,
/// FPS, Shot Time Range `[start..end]`, and PNG Sequence + FFmpeg MP4 muxing).
fn draw_video_export_window(state: &mut StudioState, ctx: &egui::Context) {
    let mut open = state.video_export_open;
    let mut trigger_export = false;
    let mut cancel_clicked = false;
    let dur = state.sequence.duration.max(0.5);

    egui::Window::new("Export Video / Sequence (MP4 & PNG)")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(390.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.small(
                egui::RichText::new(
                    "Export full animation or individual shot ranges with custom FPS, resolution & vertical/cinematic aspect ratios.",
                )
                .color(theme::TEXT_MUTED),
            );
            ui.add_space(6.0);

            ui.strong("Aspect Ratio & Resolution Preset");
            ui.horizontal_wrapped(|ui| {
                for &guide in AspectRatioGuide::ALL {
                    if guide == AspectRatioGuide::Free {
                        continue;
                    }
                    let active = state.video_export_aspect == guide;
                    if ui
                        .selectable_label(active, guide.label())
                        .clicked()
                    {
                        state.video_export_aspect = guide;
                        let [w, h] = guide.recommended_resolution();
                        state.video_export_width = w;
                        state.video_export_height = h;
                        state.cinematics.lens.aspect_guide = guide;
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Resolution:");
                ui.add(
                    egui::DragValue::new(&mut state.video_export_width)
                        .range(320..=3840)
                        .speed(16)
                        .suffix(" px"),
                );
                ui.label("×");
                ui.add(
                    egui::DragValue::new(&mut state.video_export_height)
                        .range(320..=3840)
                        .speed(16)
                        .suffix(" px"),
                );
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Frame Rate (FPS):");
                for fps in [24u32, 30, 60, 120] {
                    ui.selectable_value(&mut state.video_export_fps, fps, format!("{fps} FPS"));
                }
            });

            ui.add_space(4.0);
            ui.strong("Shot / Time Range (Seconds)");
            ui.horizontal(|ui| {
                ui.add(
                    egui::DragValue::new(&mut state.video_export_start_s)
                        .range(0.0..=dur)
                        .speed(0.1)
                        .prefix("Start: ")
                        .suffix("s"),
                );
                ui.add(
                    egui::DragValue::new(&mut state.video_export_end_s)
                        .range(0.05..=dur.max(60.0))
                        .speed(0.1)
                        .prefix("End: ")
                        .suffix("s"),
                );
                if ui.small_button("Full Seq").clicked() {
                    state.video_export_start_s = 0.0;
                    state.video_export_end_s = dur;
                }
                if ui.small_button("2s Shot").clicked() {
                    let s = state.sequence.current_time.clamp(0.0, dur);
                    state.video_export_start_s = s;
                    state.video_export_end_s = (s + 2.0).min(dur.max(s + 0.5));
                }
            });
            if state.video_export_end_s <= state.video_export_start_s {
                state.video_export_end_s = state.video_export_start_s + 0.5;
            }

            let span = (state.video_export_end_s - state.video_export_start_s).max(0.05);
            let total_frames = ((span * state.video_export_fps as f64).ceil() as u32).max(1);
            ui.small(
                egui::RichText::new(format!(
                    "Estimated output: {} frames ({span:.2}s @ {} FPS) -> {}x{} ({})",
                    total_frames,
                    state.video_export_fps,
                    state.video_export_width,
                    state.video_export_height,
                    state.video_export_aspect.short_label()
                ))
                .color(theme::CYAN),
            );

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Output Folder:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.export_dir_input)
                        .desired_width(f32::INFINITY),
                );
            });
            ui.checkbox(
                &mut state.video_export_mp4,
                "Encode H.264 MP4 via FFmpeg (with exact aspect-ratio scaling/crop)",
            );

            ui.add_space(8.0);
            ui.separator();
            ui.horizontal(|ui| {
                let start_btn = egui::Button::new(
                    egui::RichText::new("Start Video Export")
                        .strong()
                        .color(egui::Color32::from_rgb(15, 24, 14)),
                )
                .fill(theme::ACCENT_GREEN)
                .stroke(egui::Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT));
                if ui.add(start_btn).clicked() {
                    trigger_export = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel_clicked = true;
                }
            });
        });

    if cancel_clicked {
        open = false;
    }

    if trigger_export {
        let dir = PathBuf::from(state.export_dir_input.trim());
        state.export_fps = state.video_export_fps;
        state.export_encode_mp4 = state.video_export_mp4;
        state.pending_commands.push(StudioCommand::ExportVideo {
            output_dir: dir,
            width: state.video_export_width,
            height: state.video_export_height,
            fps: state.video_export_fps,
            start_s: state.video_export_start_s,
            end_s: state.video_export_end_s,
            encode_mp4: state.video_export_mp4,
            aspect_label: state.video_export_aspect.short_label().to_string(),
        });
        state.status_message = format!(
            "Exporting {}×{} @ {} FPS ({:.2}s..{:.2}s)...",
            state.video_export_width,
            state.video_export_height,
            state.video_export_fps,
            state.video_export_start_s,
            state.video_export_end_s
        );
        open = false;
    }
    state.video_export_open = open;
}

struct StudioTabViewer<'a> {
    state: &'a mut StudioState,
    viewport_textures: &'a BTreeMap<ViewportId, egui::TextureId>,
}

impl TabViewer for StudioTabViewer<'_> {
    type Tab = StudioTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::unique(*tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            StudioTab::Viewport(id) => {
                if let Some(slot) = self.state.viewport(*id) {
                    format!("{} ({})", slot.title, slot.camera_binding.short_label()).into()
                } else {
                    format!("Viewport {}", *id + 1).into()
                }
            }
            StudioTab::Outliner => "Outliner".into(),
            StudioTab::BlockPalette => "Block Catalog".into(),
            StudioTab::EntityLibrary => "Entity Library".into(),
            StudioTab::Schematics => "Schematics".into(),
            StudioTab::SchematicStudio => "Schematic Studio".into(),
            StudioTab::Workbench => "Workbench".into(),
            StudioTab::Inspector => {
                if self.state.workspace == Workspace::Logic {
                    "Node Inspector".into()
                } else {
                    "Inspector".into()
                }
            }
            StudioTab::Timeline => "Dope Sheet".into(),
            StudioTab::GraphEditor => "Graph Editor".into(),
            StudioTab::Scripting => "Rhai Scripts".into(),
            StudioTab::SceneManager => "World Projects".into(),
            StudioTab::NodeGraph => "Node Graph".into(),
            StudioTab::GameRules => "Rules & Overrides".into(),
            StudioTab::Behaviors => "Behaviors".into(),
            StudioTab::PoseLibrary => "Pose Library".into(),
            StudioTab::LiveVariables => "Live Telemetry".into(),
            StudioTab::CameraInspector => "Camera".into(),
            StudioTab::CinematicsFx => "Lighting & FX".into(),
            StudioTab::StoryScript => "Story (Ink)".into(),
            StudioTab::DialogueTree => "Dialogue Tree".into(),
            StudioTab::UiMenuEditor => {
                if self.state.workspace == Workspace::Ui {
                    "UI Hierarchy".into()
                } else {
                    "UI & Menu".into()
                }
            }
            StudioTab::UiCanvas => "UI Canvas".into(),
            StudioTab::UiInspector => "UI Inspector".into(),
            StudioTab::GameData => "Game Data".into(),
            StudioTab::Regions => "Regions & Portals".into(),
            StudioTab::AiChat => "AI Chat".into(),
            StudioTab::AudioBrowser => "Audio & MC Sounds".into(),
        }
    }

    fn is_closeable(&self, tab: &Self::Tab) -> bool {
        !matches!(tab, StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
    }

    fn scroll_bars(&self, tab: &Self::Tab) -> [bool; 2] {
        match tab {
            StudioTab::Viewport(_)
            | StudioTab::Timeline
            | StudioTab::GraphEditor
            | StudioTab::NodeGraph
            | StudioTab::BlockPalette
            | StudioTab::EntityLibrary
            | StudioTab::Schematics
            | StudioTab::SchematicStudio
            | StudioTab::Workbench
            | StudioTab::Outliner
            | StudioTab::Inspector
            | StudioTab::PoseLibrary
            | StudioTab::CameraInspector
            | StudioTab::Scripting
            | StudioTab::SceneManager
            | StudioTab::GameRules
            | StudioTab::Behaviors
            | StudioTab::LiveVariables
            | StudioTab::CinematicsFx
            | StudioTab::StoryScript
            | StudioTab::DialogueTree
            | StudioTab::UiMenuEditor
            | StudioTab::UiCanvas
            | StudioTab::UiInspector
            | StudioTab::GameData
            | StudioTab::Regions
            | StudioTab::AiChat
            | StudioTab::AudioBrowser => [false, false],
        }
    }

    fn tab_style_override(&self, tab: &Self::Tab, global_style: &TabStyle) -> Option<TabStyle> {
        if matches!(
            tab,
            StudioTab::Viewport(_)
                | StudioTab::NodeGraph
                | StudioTab::AiChat
                | StudioTab::Workbench
                | StudioTab::SchematicStudio
        ) {
            let mut s = global_style.clone();
            s.tab_body.inner_margin = Margin::ZERO;
            Some(s)
        } else {
            None
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            StudioTab::Viewport(id) => {
                let tex = self.viewport_textures.get(id).copied();
                viewport::draw_viewport_slot(self.state, ui, *id, tex);
            }
            StudioTab::Outliner => {
                let mut sel = std::mem::take(&mut self.state.selection_set);
                let filter_ov = self.state.outliner_filter_override.clone();
                let outcome = outliner::draw_outliner_v2(
                    self.state,
                    &mut sel,
                    ui,
                    filter_ov.as_deref(),
                );
                self.state.selection_set = sel;
                if let Some(label) = outcome.begin_edit {
                    self.state.begin_doc_edit(label);
                }
                if outcome.commit_edit {
                    self.state.commit_doc_edit();
                }
                if let Some(focus_pos) = outcome.focus {
                    self.state.active_camera_mut().target = focus_pos;
                }
            }
            StudioTab::BlockPalette => block_palette::draw_block_palette(self.state, ui),
            StudioTab::EntityLibrary => {
                crate::entity_library::draw_entity_library_panel(self.state, ui);
            }
            StudioTab::Schematics => schematics_panel::draw_schematics_panel(self.state, ui),
            StudioTab::SchematicStudio => {
                schematic_studio::draw_schematic_studio_panel(self.state, ui);
            }
            StudioTab::Workbench => {
                let mut outcome = workbench::UiOutcome::default();
                workbench::draw_workbench_panel(ui, self.state, &mut outcome);
                self.state.apply_ui_outcome(outcome);
            }
            StudioTab::Inspector => {
                let outcome = inspector::draw_inspector_v2(self.state, ui);
                if let Some(label) = outcome.begin_edit {
                    self.state.begin_doc_edit(label);
                }
                if outcome.commit_edit {
                    self.state.commit_doc_edit();
                }
            }
            StudioTab::Timeline => {
                dope_sheet::draw_dope_sheet(self.state, ui);
                runtime_bridge::refresh_sequencer_cache(self.state);
            }
            StudioTab::GraphEditor => {
                graph_editor::draw_graph_editor(self.state, ui);
                runtime_bridge::refresh_sequencer_cache(self.state);
            }
            StudioTab::Scripting => scripting_panel::draw_scripting(self.state, ui),
            StudioTab::SceneManager => placeholders::draw_scene_manager(self.state, ui),
            StudioTab::NodeGraph => placeholders::draw_node_graph(self.state, ui),
            StudioTab::GameRules => placeholders::draw_game_rules(self.state, ui),
            StudioTab::Behaviors => placeholders::draw_behaviors(self.state, ui),
            StudioTab::PoseLibrary => pose_library::draw_pose_library(self.state, ui),
            StudioTab::LiveVariables => placeholders::draw_live_variables(self.state, ui),
            StudioTab::CameraInspector => {
                camera_inspector::draw_camera_inspector(self.state, ui);
                runtime_bridge::refresh_sequencer_cache(self.state);
            }
            StudioTab::CinematicsFx => placeholders::draw_cinematics_fx(self.state, ui),
            StudioTab::StoryScript => placeholders::draw_story_script(self.state, ui),
            StudioTab::DialogueTree => placeholders::draw_dialogue_tree(self.state, ui),
            StudioTab::UiMenuEditor => placeholders::draw_ui_menu_editor(self.state, ui),
            StudioTab::UiCanvas => placeholders::draw_ui_canvas(self.state, ui),
            StudioTab::UiInspector => placeholders::draw_ui_inspector(self.state, ui),
            StudioTab::GameData => placeholders::draw_game_data(self.state, ui),
            StudioTab::Regions => placeholders::draw_regions(self.state, ui),
            StudioTab::AiChat => placeholders::draw_ai_chat(ui, self.state),
            StudioTab::AudioBrowser => audio_browser::draw_audio_browser(self.state, ui),
        }
    }
}

/// Floating Undo/Redo History Inspector popup window showing the unified document + voxel stack.
fn draw_undo_history_window(state: &mut StudioState, ctx: &egui::Context) {
    let mut open = state.undo_history_popup_open;
    let mut do_undo = false;
    let mut do_redo = false;
    egui::Window::new("Edit History (Universal Undo / Redo)")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(320.0)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 48.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(state.edit_history.can_undo(), egui::Button::new("Undo (Ctrl+Z)"))
                    .clicked()
                {
                    do_undo = true;
                }
                if ui
                    .add_enabled(state.edit_history.can_redo(), egui::Button::new("Redo (Ctrl+Y)"))
                    .clicked()
                {
                    do_redo = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.small(
                        egui::RichText::new(format!(
                            "{} undo · {} redo",
                            state.edit_history.undo_len(),
                            state.edit_history.redo_len()
                        ))
                        .color(theme::TEXT_MUTED),
                    );
                });
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                let redo_list = state.edit_history.redo_entries();
                if !redo_list.is_empty() {
                    ui.small(egui::RichText::new("Redo Stack").color(theme::AMBER));
                    for label in redo_list.iter().rev() {
                        ui.label(
                            egui::RichText::new(format!("  ↪ {label}"))
                                .monospace()
                                .color(theme::TEXT_MUTED),
                        );
                    }
                    ui.separator();
                }
                let undo_list = state.edit_history.undo_entries();
                ui.small(egui::RichText::new("Undo Stack (Latest First)").color(theme::ACCENT_GREEN_BRIGHT));
                if undo_list.is_empty() {
                    ui.small(egui::RichText::new("  (no edits recorded yet)").color(theme::TEXT_MUTED));
                } else {
                    for (idx, label) in undo_list.iter().rev().enumerate() {
                        let prefix = if idx == 0 { "● " } else { "  " };
                        let col = if idx == 0 {
                            egui::Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        };
                        ui.label(
                            egui::RichText::new(format!("{prefix}{label}"))
                                .monospace()
                                .color(col),
                        );
                    }
                }
            });
        });
    if do_undo {
        state.universal_undo();
    } else if do_redo {
        state.universal_redo();
    }
    state.undo_history_popup_open = open;
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use dope_sheet::{
        copy_selected_keys, delete_selected_keys, paste_keys_at_frame, retime_selected_keys,
    };
    use pose_library::{apply_pose_to_actor, default_builtin_poses};
    use std::collections::BTreeSet;
    use studio_gameplay::{BehaviorDef, GameEventKind};
    use studio_world::WorldTemplate;
    use viewport_overlays::project_axis_endpoints;

    #[test]
    fn dope_sheet_retime_copy_paste_and_delete() {
        let mut seq = Sequence::demo();
        let fps = seq.fps;
        let k0 = DopeKeyRef {
            track: DopeTrackId::ActorBoneRot {
                actor: 0,
                bone: BoneId::Head,
            },
            frame: 0,
        };
        let mut sel = BTreeSet::new();
        sel.insert(k0);

        let orig_val = seq.actors[0].bone_rotation_at(BoneId::Head, 0.0);
        let clip = copy_selected_keys(&seq, &sel);
        assert_eq!(clip.entries.len(), 1);
        let pasted = paste_keys_at_frame(&mut seq, &clip, 60);
        assert!(pasted.contains(&DopeKeyRef {
            track: k0.track,
            frame: 60,
        }));
        let at_60 = seq.actors[0].bone_rotation_at(BoneId::Head, 60.0 / fps);
        assert!((at_60 - orig_val).length() < 1e-3);

        let retimed = retime_selected_keys(&mut seq, &pasted, 30);
        assert!(retimed.contains(&DopeKeyRef {
            track: k0.track,
            frame: 90,
        }));
        let head_times = seq.actors[0].bone_rotations_deg[&BoneId::Head].key_times();
        assert!(
            head_times.iter().any(|&t| ((t * fps).round() as u32) == 90),
            "retimed key should exist at frame 90"
        );
        assert!(
            !head_times.iter().any(|&t| ((t * fps).round() as u32) == 60),
            "old key at frame 60 should be removed after retime"
        );

        let removed = delete_selected_keys(&mut seq, &retimed);
        assert_eq!(removed, 1);
        let after_times = seq.actors[0].bone_rotations_deg[&BoneId::Head].key_times();
        assert!(!after_times.iter().any(|&t| ((t * fps).round() as u32) == 90));
    }

    #[test]
    fn pose_library_apply_and_extensions_roundtrip() {
        let mut state = StudioState::default();
        let presets = default_builtin_poses();
        assert_eq!(presets.len(), 7);

        let t_pose = presets.iter().find(|p| p.name == "T-Pose").expect("T-Pose");
        apply_pose_to_actor(
            &mut state.sequence.actors[0],
            t_pose,
            2.0,
            Interpolation::Linear,
        );
        let right_arm = state.sequence.actors[0].bone_rotation_at(BoneId::RightArm, 2.0);
        assert!((right_arm.z - 90.0).abs() < 1e-3);

        let walk = presets
            .iter()
            .find(|p| p.name.starts_with("Walk"))
            .expect("Walk");
        apply_pose_to_actor(
            &mut state.sequence.actors[0],
            walk,
            1.0,
            Interpolation::SmoothStep,
        );
        let leg_t1 = state.sequence.actors[0].bone_rotation_at(BoneId::LeftLeg, 1.0);
        let leg_t2 = state.sequence.actors[0]
            .bone_rotation_at(BoneId::LeftLeg, 1.0 + walk.cycle_offset_secs);
        assert!(leg_t1.x > 20.0 && leg_t2.x < -20.0);

        let saved = PoseLibrary::capture_from_actor(
            "CustomHero".into(),
            &state.sequence.actors[0],
            2.0,
        );
        state.pose_library.user_poses.push(saved);
        state.sequence.current_time = 1.5;
        state.add_marker_at_playhead();
        state.sync_extensions_to_sequence();

        assert!(state.sequence.extensions.contains_key("pose_library"));
        assert!(state.sequence.extensions.contains_key("markers"));

        let mut restored = StudioState::default();
        restored.sequence = state.sequence.clone();
        restored.sync_extensions_from_sequence();
        assert_eq!(restored.pose_library.user_poses.len(), 1);
        assert_eq!(restored.pose_library.user_poses[0].name, "CustomHero");
        assert_eq!(restored.markers.len(), 1);
        assert_eq!(restored.markers[0].frame, 90);
    }

    #[test]
    fn hotbar_selection_cycling_and_assignment() {
        let mut state = StudioState::default();
        assert_eq!(state.selected_hotbar, 0);
        assert_eq!(state.voxel.active_block_id, "minecraft:stone_bricks");

        state.select_hotbar_slot(1);
        assert_eq!(state.selected_hotbar, 1);
        assert_eq!(state.voxel.active_block_id, "minecraft:oak_planks");

        state.select_hotbar_slot(0);
        state.cycle_hotbar_slot(-1);
        assert_eq!(state.selected_hotbar, 8);
        assert_eq!(state.voxel.active_block_id, "minecraft:deepslate_bricks");

        state.cycle_hotbar_slot(1);
        assert_eq!(state.selected_hotbar, 0);

        state.assign_hotbar_slot(0, BlockStateSpec::new("minecraft:diamond_block"));
        assert_eq!(state.voxel.active_block_id, "minecraft:diamond_block");
    }

    #[test]
    fn hotbar_block_state_spec_emits_bulk_voxel_apply_with_properties() {
        let mut state = StudioState::default();
        let hanging_lantern = BlockStateSpec::new("minecraft:lantern")
            .with_prop("hanging", "true")
            .with_prop("waterlogged", "false");
        state.assign_hotbar_slot(5, hanging_lantern.clone());
        state.select_hotbar_slot(5);

        assert_eq!(
            state.voxel.active_block_id,
            "minecraft:lantern[hanging=true,waterlogged=false]"
        );
        assert_eq!(state.catalog_state.current_state, hanging_lantern);

        let hit = VoxelHit {
            block: IVec3::new(0, 64, -4),
            normal: IVec3::NEG_Y,
            adjacent: IVec3::new(0, 63, -4),
        };
        state.voxel.tool = VoxelEditTool::Place;
        state.apply_voxel_tool_at_hit(hit, false, false);

        let cmds = state.take_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            StudioCommand::BulkVoxelApply { edits, .. } => {
                assert_eq!(
                    edits,
                    &[(
                        IVec3::new(0, 63, -4),
                        "minecraft:lantern[hanging=true,waterlogged=false]".to_string()
                    )]
                );
            }
            other => panic!("expected BulkVoxelApply, got {other:?}"),
        }

        state.voxel.tool = VoxelEditTool::Break;
        state.apply_voxel_tool_at_hit(hit, false, false);
        let break_cmds = state.take_commands();
        assert!(matches!(
            &break_cmds[0],
            StudioCommand::BulkVoxelApply { edits, .. }
                if edits == &[(IVec3::new(0, 64, -4), "minecraft:air".to_string())]
        ));
    }

    #[test]
    fn multi_viewport_layouts_cycle_cleanly_across_single_dual_and_quad() {
        let mut state = StudioState::default();
        assert_eq!(state.viewports.len(), 1);
        assert_eq!(state.open_viewport_ids(), vec![PRIMARY_VIEWPORT_ID]);

        state.apply_viewport_layout(ViewportLayoutPreset::DualEditorAndDirector);
        assert_eq!(state.viewports.len(), 2);
        assert_eq!(
            state.viewport(0).unwrap().camera_binding,
            ViewportCameraBinding::EditorPerspective
        );
        assert_eq!(
            state.viewport(1).unwrap().camera_binding,
            ViewportCameraBinding::DirectorTimeline
        );
        assert_eq!(state.open_viewport_ids().len(), 2);

        state.apply_viewport_layout(ViewportLayoutPreset::DualEditorAndTopOrtho);
        assert_eq!(state.viewports.len(), 2);
        assert_eq!(
            state.viewport(1).unwrap().camera_binding,
            ViewportCameraBinding::OrthoTop
        );

        state.apply_viewport_layout(ViewportLayoutPreset::QuadView);
        assert_eq!(state.viewports.len(), 4);
        assert_eq!(
            state.viewport(0).unwrap().camera_binding,
            ViewportCameraBinding::EditorPerspective
        );
        assert_eq!(
            state.viewport(1).unwrap().camera_binding,
            ViewportCameraBinding::DirectorTimeline
        );
        assert_eq!(
            state.viewport(2).unwrap().camera_binding,
            ViewportCameraBinding::OrthoTop
        );
        assert_eq!(
            state.viewport(3).unwrap().camera_binding,
            ViewportCameraBinding::OrthoRight
        );
        assert_eq!(state.open_viewport_ids().len(), 4);
        // Surrounding Build panels remain intact
        assert!(state.dock_state.find_tab(&StudioTab::Workbench).is_some());
        assert!(state.dock_state.find_tab(&StudioTab::Inspector).is_some());
        assert!(state.dock_state.find_tab(&StudioTab::Outliner).is_some());

        state.apply_viewport_layout(ViewportLayoutPreset::Single);
        assert_eq!(state.viewports.len(), 1);
        assert_eq!(state.open_viewport_ids(), vec![PRIMARY_VIEWPORT_ID]);
        assert!(state.dock_state.find_tab(&StudioTab::Workbench).is_some());
    }

    #[test]
    fn live_horizon_events_bridge_logic_rhai_and_behaviors_to_studio_commands() {
        let mut state = StudioState::default();
        state.scripts.source = r#"
            fn on_block_break(block_id, x, y, z) {
                if block_id == "minecraft:diamond_ore" {
                    run_command("/say Found diamond!");
                    set_block(x, y + 1, z, "minecraft:torch");
                    summon("minecraft:allay", x, y + 2, z, "Spark");
                    set_gamerule("doDaylightCycle", false);
                    set_hud_layer("crosshair", false);
                    set_postfx("Cinema 35mm");
                }
            }
        "#
        .to_string();
        state.scripts.compile().expect("script compiles");

        state.dispatch_live_mc_event(LogicEvent::BlockBroken {
            block: "minecraft:diamond_ore".into(),
            pos: [10, 64, -5],
        });

        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::RunMcCommand(s) if s == "/say Found diamond!"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::BulkVoxelApply { edits, .. }
                if edits == &[(IVec3::new(10, 65, -5), "minecraft:torch".to_string())]
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntity { kind, custom_name, .. }
                if kind == "minecraft:allay" && custom_name == "Spark"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::RunMcCommand(s) if s == "/gamerule doDaylightCycle false"
        )));
        // BehaviorRegistry default "diamond_pickup_reward" also fires /give @p minecraft:diamond 1
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::RunMcCommand(s) if s == "/give @p minecraft:diamond 1"
        )));
        assert!(state
            .engine_overrides
            .should_hide_vanilla_layer("minecraft:crosshair"));
        assert!(state.cinematics.postfx.enabled);
    }

    #[test]
    fn logic_effects_cover_all_horizon_native_variants_and_dialogue_flow() {
        let mut state = StudioState::default();
        state.enter_play_mode();
        assert_eq!(state.runtime_mode, StudioRuntimeMode::PlayInHorizon);
        assert_eq!(
            state.primary_viewport().camera_binding,
            ViewportCameraBinding::LiveMinecraftPlayer
        );
        let _ = state.take_commands();

        state.interact_with_npc("guardian");
        let dlg = state
            .active_logic_dialogue
            .as_ref()
            .expect("Guardian dialogue should be open");
        assert_eq!(dlg.speaker, "Guardian");
        assert_eq!(dlg.choices.len(), 3);

        state.choose_logic_dialogue(1);
        assert!(state.active_logic_dialogue.is_none());
        assert_eq!(
            state.logic_runtime.vars.get("quest_state"),
            Some(&Value::Text("Active".to_string()))
        );
        assert!(state.use_director_camera());
        assert!(state.sequence.playing);

        state.apply_logic_effects(vec![
            LogicEffect::RunMcCommand {
                command: "/weather clear".into(),
            },
            LogicEffect::SetBlock {
                pos: [2, 65, 2],
                block_state: "minecraft:lantern[hanging=true]".into(),
            },
            LogicEffect::SummonEntity {
                kind: "minecraft:villager".into(),
                pos: [3.5, 65.0, 2.5],
                custom_name: "Guide".into(),
            },
            LogicEffect::SetGamerule {
                rule: "keep_inventory".into(),
                value: "true".into(),
            },
            LogicEffect::SetVanillaHudVisible {
                layer: "hotbar".into(),
                visible: false,
            },
        ]);

        assert!(state
            .engine_overrides
            .should_hide_vanilla_layer("minecraft:hotbar"));
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(c, StudioCommand::RunMcCommand(s) if s == "/weather clear")));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::BulkVoxelApply { edits, .. }
                if edits == &[(IVec3::new(2, 65, 2), "minecraft:lantern[hanging=true]".to_string())]
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntity { kind, custom_name, .. }
                if kind == "minecraft:villager" && custom_name == "Guide"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::RunMcCommand(s) if s == "/gamerule keep_inventory true"
        )));
    }

    #[test]
    fn extensions_save_load_roundtrip_world_projects_overrides_and_logic() {
        let mut state = StudioState::default();
        let pose = PoseLibrary::capture_from_actor("Heroic".into(), &state.sequence.actors[0], 0.5);
        state.pose_library.user_poses.push(pose);
        state.sequence.current_time = 2.0;
        state.add_marker_at_playhead();

        let proj = WorldProject::new(
            "Sky Citadel",
            WorldTemplate::FloatingIslands {
                seed: 777,
                single_island_in_void: true,
            },
        );
        let idx = state.world_projects.add_or_update(proj);
        state.world_projects.select(idx);

        state.engine_overrides.hud_mode = HudOverrideMode::SelectiveLayers;
        state
            .engine_overrides
            .set_layer_hidden("minecraft:chat", true);
        state.engine_overrides.cinematics_fx = true;

        state
            .logic_graph
            .variables
            .insert("chapter".into(), Value::Number(2.0));
        let extra_node = state.logic_graph.add_node(
            [120.0, 960.0],
            NodeKind::ShowSubtitle {
                text: "Custom node".into(),
                seconds: 2.0,
            },
        );

        state.game_rules.gravity = 16.5;
        state.game_rules.fly_allowed = true;
        state.game_rules.reach = 7.0;

        state.behaviors.add(BehaviorDef {
            id: "test_custom_rule".into(),
            description: "Roundtrip test".into(),
            trigger: GameEventKind::ItemUsed,
            conditions: Vec::new(),
            actions: vec![BehaviorAction::RunMcCommand {
                command: "/say hello".into(),
            }],
            rhai_hook: None,
            enabled: true,
        });

        state.sync_extensions_to_sequence();
        let json = serde_json::to_string(&state.sequence).expect("serialize sequence");
        let loaded_seq: Sequence = serde_json::from_str(&json).expect("deserialize sequence");

        let mut restored = StudioState::default();
        restored.sequence = loaded_seq;
        restored.sync_extensions_from_sequence();

        assert_eq!(restored.pose_library.user_poses.len(), 1);
        assert_eq!(restored.markers.len(), 1);
        assert_eq!(
            restored.world_projects.active_project().unwrap().display_name,
            "Sky Citadel"
        );
        assert!(restored
            .engine_overrides
            .should_hide_vanilla_layer("minecraft:chat"));
        assert!(restored.engine_overrides.cinematics_fx);
        assert!(restored.logic_graph.node(extra_node).is_some());
        assert!((restored.game_rules.gravity - 16.5).abs() < 1e-4);
        assert!(restored
            .behaviors
            .behaviors
            .iter()
            .any(|b| b.id == "test_custom_rule"));
    }

    #[test]
    fn axis_gizmo_snap_and_depth_sorting_math() {
        let mut cam = EditorCamera::default();
        cam.target = Vec3::ZERO;
        cam.distance = 10.0;

        snap_camera_to_axis(&mut cam, AxisView::PosX);
        let eye_x = cam.eye_position();
        assert!((eye_x - Vec3::new(10.0, 0.0, 0.0)).length() < 1e-3);

        snap_camera_to_axis(&mut cam, AxisView::NegZ);
        let eye_nz = cam.eye_position();
        assert!((eye_nz - Vec3::new(0.0, 0.0, -10.0)).length() < 1e-3);

        snap_camera_to_axis(&mut cam, AxisView::PosY);
        let eye_y = cam.eye_position();
        assert!(eye_y.y > 9.9, "Top (+Y) view should place camera above target");

        snap_camera_to_axis(&mut cam, AxisView::PosZ);
        let (right, up, forward) = cam.basis();
        let projected = project_axis_endpoints(right, up, forward, 25.0);
        assert_eq!(projected[0].0, AxisView::NegZ);
        assert_eq!(projected[5].0, AxisView::PosZ);
        assert!(projected[5].2 > projected[0].2);
    }

    #[test]
    fn playback_range_loops_within_start_end() {
        let mut state = StudioState::default();
        state.sequence.fps = 60.0;
        state.sequence.playing = true;
        state.sequence.looping = true;
        state.play_range = (60, 120);
        state.sequence.current_time = 1.9;
        state.advance_playback(0.25);
        assert!(
            state.sequence.current_time >= 1.0 && state.sequence.current_time <= 2.0,
            "playback should wrap within [1.0, 2.0], got {}",
            state.sequence.current_time
        );
    }

    #[test]
    fn workspace_switching_remembers_dock_state_and_camera_bindings() {
        let mut state = StudioState::default();
        assert_eq!(state.workspace, Workspace::Build);
        assert!(state.voxel.enabled);
        assert_eq!(
            state.primary_viewport().camera_binding,
            ViewportCameraBinding::EditorPerspective
        );

        state.set_workspace(Workspace::Animate);
        assert_eq!(state.workspace, Workspace::Animate);
        assert!(!state.voxel.enabled);

        state.set_workspace(Workspace::Logic);
        assert_eq!(state.workspace, Workspace::Logic);

        state.set_workspace(Workspace::Playtest);
        assert_eq!(state.workspace, Workspace::Playtest);
        assert_eq!(
            state.primary_viewport().camera_binding,
            ViewportCameraBinding::LiveMinecraftPlayer
        );

        state.set_workspace(Workspace::Build);
        assert_eq!(state.workspace, Workspace::Build);
        assert!(state.voxel.enabled);
        assert_eq!(
            state.primary_viewport().camera_binding,
            ViewportCameraBinding::EditorPerspective
        );
    }

    #[test]
    fn headless_draw_studio_ui_renders_all_workspaces_and_quad_view_cleanly() {
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        state.telemetry.in_world = true;
        state.telemetry.world_name = "Horizon Demo".into();
        state.telemetry.world_folder = "horizon_demo".into();
        state.telemetry.entities.push(LiveEntityEntry {
            id: 42,
            kind: "minecraft:villager".into(),
            custom_name: Some("Blacksmith".into()),
            pos: Vec3::new(3.0, 64.0, -2.0),
            yaw: 90.0,
            pitch: 0.0,
            is_mob: true,
        });
        let textures = BTreeMap::from([
            (0, egui::TextureId::Managed(1)),
            (1, egui::TextureId::Managed(2)),
            (2, egui::TextureId::Managed(3)),
            (3, egui::TextureId::Managed(4)),
        ]);

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1440.0, 860.0),
            )),
            ..Default::default()
        };

        // Test draw_studio_ui via ctx.begin_pass / end_pass in QuadView
        state.apply_viewport_layout(ViewportLayoutPreset::QuadView);
        ctx.begin_pass(raw.clone());
        draw_studio_ui(&mut state, &ctx, &textures);
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
        assert_eq!(state.viewports.len(), 4);
        assert!(state.viewports.iter().all(|v| v.desired_size[0] >= 64));

        // Test all 4 workspaces + PlayInHorizon mode via ctx.run_ui
        for ws in Workspace::ALL {
            state.set_workspace(ws);
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                state.draw_ui(ui, &textures);
            });
            out.textures_delta.clear();
        }
        state.enter_play_mode();
        state.ui_config.hud.objective_text = "Explore Horizon".into();
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            state.draw_ui(ui, &textures);
        });
        out.textures_delta.clear();

        // Exercise Inspector panels for SceneLight, ParticleEmitter, Interaction + open context menu
        state.exit_play_mode();
        state.set_workspace(Workspace::Build);
        let pt = Vec3::new(12.0, 65.0, -4.0);
        let l_idx = state.insert_volumetric_spotlight_at(pt);
        let e_idx = state.insert_particle_emitter_at(ParticleKind::Fire, pt);
        let i_idx = state.insert_trigger_zone_at(pt);
        state.open_viewport_context_menu(pt, egui::Pos2::new(420.0, 260.0));
        for sel in [
            Selection::SceneLight(l_idx),
            Selection::ParticleEmitter(e_idx),
            Selection::Interaction(i_idx),
        ] {
            state.selection = sel;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                state.draw_ui(ui, &textures);
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn viewport_context_menu_insert_helpers_at_arbitrary_world_point() {
        let mut state = StudioState::default();
        let target = Vec3::new(12.0, 65.0, -4.0);

        // 1. Dynamic lights (Warm Point, Neon Cyan, Volumetric Spotlight)
        let warm_idx = state.insert_warm_point_light_at(target);
        assert_eq!(state.selection, Selection::SceneLight(warm_idx));
        assert_eq!(state.cinematics.lighting.selected_light, Some(warm_idx));
        assert!(state.engine_overrides.cinematics_fx);
        assert!(!state.voxel.enabled);
        assert_eq!(state.gizmo_mode, GizmoMode::Translate);
        assert!(
            (state.cinematics.lighting.lights[warm_idx].position - (target + Vec3::Y * 1.5))
                .length()
                < 1e-4
        );

        let cyan_idx = state.insert_neon_cyan_point_light_at(target);
        assert_eq!(state.selection, Selection::SceneLight(cyan_idx));
        assert!(!state.cinematics.lighting.lights[cyan_idx].use_kelvin);

        let spot_idx = state.insert_volumetric_spotlight_at(target);
        assert_eq!(state.selection, Selection::SceneLight(spot_idx));
        assert!(state.cinematics.lighting.lights[spot_idx].volumetric_cone);
        assert!(matches!(
            state.cinematics.lighting.lights[spot_idx].kind,
            LightKind::Spot { .. }
        ));
        assert!(
            (state.cinematics.lighting.lights[spot_idx].position - (target + Vec3::Y * 4.5))
                .length()
                < 1e-4
        );

        // 2. Particle Emitter
        let emit_idx = state.insert_particle_emitter_at(ParticleKind::Magic, target);
        assert_eq!(state.selection, Selection::ParticleEmitter(emit_idx));
        assert!(
            (state.cinematics.lighting.emitters[emit_idx].position - (target + Vec3::Y * 0.5))
                .length()
                < 1e-4
        );

        // 3. Animated Actor
        let actor_idx = state.insert_animated_actor_at("alex", target);
        assert_eq!(
            state.selection,
            Selection::ActorBone {
                actor: actor_idx,
                bone: BoneId::Root,
            }
        );
        assert_eq!(state.sequence.actors[actor_idx].skin_name, "alex");
        assert!(
            (state.sequence.actors[actor_idx]
                .root_position
                .sample(0.0, Vec3::ZERO)
                - target)
                .length()
                < 1e-4
        );

        // 4. Built-in 3D Props (Golden Relic, Wooden Crate, Pedestal)
        for kind in [
            BuiltinPropKind::GoldenRelic,
            BuiltinPropKind::WoodenCrate,
            BuiltinPropKind::Pedestal,
        ] {
            let prop_idx = state.insert_builtin_prop_at(kind, target);
            assert_eq!(state.selection, Selection::CustomModel(prop_idx));
            let placed = &state.custom_models[prop_idx];
            assert!((placed.position - target).length() < 1e-4);
            let posed = placed
                .model
                .evaluate(placed.position, placed.rotation_deg, &BTreeMap::new());
            assert!(posed.len() >= 3, "built-in prop should contain multiple 3D cubes");
        }

        // 5. Trigger Zone + Inspect Marker
        let zone_idx = state.insert_trigger_zone_at(target);
        assert_eq!(state.selection, Selection::Interaction(zone_idx));
        let zone = &state.npc_world.interactions[zone_idx];
        assert_eq!(zone.kind, InteractionKind::ZoneTrigger);
        assert!((zone.radius - 2.5).abs() < 1e-4);
        assert!((zone.position - target).length() < 1e-4);

        let inspect_idx = state.insert_inspect_marker_at(target);
        assert_eq!(state.selection, Selection::Interaction(inspect_idx));
        assert_eq!(
            state.npc_world.interactions[inspect_idx].kind,
            InteractionKind::InspectPoint
        );

        // 6. Villager NPC (summon + automatic [E] Talk trigger) & Warden & Teleport
        let talk_idx = state.insert_villager_npc_at(target);
        assert_eq!(state.selection, Selection::Interaction(talk_idx));
        assert!(matches!(
            &state.npc_world.interactions[talk_idx].kind,
            InteractionKind::NpcTalk { npc_name } if npc_name == "Villager NPC"
        ));

        state.summon_mc_entity_at("minecraft:warden", "Officer Warden", target);
        state.teleport_player_to(target);
        state.set_director_camera_at(target);
        assert_eq!(state.selection, Selection::DirectorCamera);
        let cam_pose = state.sequence.camera.sample(state.sequence.current_time);
        assert!((cam_pose.target - target).length() < 1e-4);
        assert!((cam_pose.position - (target + Vec3::new(-4.0, 3.0, 5.0))).length() < 1e-4);

        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntity { kind, pos, custom_name }
                if kind == "minecraft:villager"
                    && custom_name == "Villager NPC"
                    && (*pos - target).length() < 1e-4
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SummonEntity { kind, pos, custom_name }
                if kind == "minecraft:warden"
                    && custom_name == "Officer Warden"
                    && (*pos - target).length() < 1e-4
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::TeleportPlayer(p) if (*p - target).length() < 1e-4
        )));

        // 7. Context menu world pos resolution prefers `last_raycast_world_pos` and falls back to plane clamp
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(800.0, 600.0));
        let (vp, _) = state
            .primary_viewport()
            .view_proj(&state.sequence, &state.telemetry, 800.0 / 600.0);
        state.last_raycast_world_pos = Some(target);
        let resolved = viewport::resolve_context_menu_world_pos(
            &state,
            PRIMARY_VIEWPORT_ID,
            vp,
            rect,
            rect.center(),
        );
        assert!((resolved - target).length() < 1e-4);

        state.last_raycast_world_pos = None;
        state.voxel.hovered = None;
        state.world_spawn = Vec3::new(0.0, 64.0, 0.0);
        let fallback = viewport::ray_intersect_horizontal_plane(
            Vec3::new(0.0, 74.0, 10.0),
            Vec3::new(0.0, -0.05, -1.0).normalize(),
            64.0,
            Vec3::new(0.0, 64.0, 0.0),
            48.0,
        );
        assert!((fallback.y - 64.0).abs() < 1e-4);
        assert!(
            Vec3::new(fallback.x, 0.0, fallback.z).length() <= 48.01,
            "fallback plane intersection should clamp within 48 blocks of anchor"
        );
    }

    #[test]
    fn workspace_ctrl4_ctrl5_order_and_indices_are_aligned() {
        assert_eq!(
            Workspace::ALL,
            [
                Workspace::Build,
                Workspace::Animate,
                Workspace::Logic,
                Workspace::Ui,
                Workspace::Game,
                Workspace::Playtest,
                Workspace::AiChat,
            ]
        );
        for (expected_idx, ws) in Workspace::ALL.into_iter().enumerate() {
            assert_eq!(ws.index(), expected_idx);
            if ws == Workspace::AiChat {
                assert_eq!(ws.shortcut_hint(), "Ctrl+0");
            } else {
                assert_eq!(ws.shortcut_hint(), format!("Ctrl+{}", expected_idx + 1));
            }
        }
        assert_eq!(Workspace::Ui.shortcut_hint(), "Ctrl+4");
        assert_eq!(Workspace::Game.shortcut_hint(), "Ctrl+5");
        assert_eq!(Workspace::Playtest.shortcut_hint(), "Ctrl+6");
        assert_eq!(Workspace::AiChat.shortcut_hint(), "Ctrl+0");
        assert_eq!(Workspace::from_cli("ui"), Some(Workspace::Ui));
        assert_eq!(Workspace::from_cli("uidesigner"), Some(Workspace::Ui));
        assert_eq!(Workspace::from_cli("hud"), Some(Workspace::Ui));
        assert_eq!(Workspace::from_cli("chat"), Some(Workspace::AiChat));
        assert_eq!(Workspace::from_cli("ai"), Some(Workspace::AiChat));
        assert_eq!(Workspace::from_cli("acp"), Some(Workspace::AiChat));
        assert_eq!(Workspace::from_cli("spark"), Some(Workspace::AiChat));

        let docks = workspace::default_workspace_docks();
        assert!(docks[Workspace::Build.index()].find_tab(&StudioTab::Workbench).is_some());
        assert!(docks[Workspace::Build.index()].find_tab(&StudioTab::Inspector).is_some());
        assert!(docks[Workspace::Build.index()].find_tab(&StudioTab::Outliner).is_some());
        assert!(docks[Workspace::Animate.index()].find_tab(&StudioTab::PoseLibrary).is_some());
        assert!(docks[Workspace::Animate.index()].find_tab(&StudioTab::EntityLibrary).is_none());
        assert!(docks[Workspace::Animate.index()].find_tab(&StudioTab::AudioBrowser).is_none());
        assert!(docks[Workspace::Logic.index()].find_tab(&StudioTab::Inspector).is_some());
        assert!(docks[Workspace::Logic.index()].find_tab(&StudioTab::Scripting).is_some());
        assert!(docks[Workspace::Logic.index()].find_tab(&StudioTab::EntityLibrary).is_none());
        assert!(docks[Workspace::Ui.index()].find_tab(&StudioTab::UiMenuEditor).is_some());
        assert!(docks[Workspace::Ui.index()].find_tab(&StudioTab::UiCanvas).is_some());
        assert!(docks[Workspace::Ui.index()].find_tab(&StudioTab::UiInspector).is_some());
        assert!(
            docks[Workspace::Ui.index()]
                .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
                .is_some()
        );
        assert!(docks[Workspace::Game.index()].find_tab(&StudioTab::GameData).is_some());
        assert!(docks[Workspace::Playtest.index()].find_tab(&StudioTab::LiveVariables).is_some());
        assert!(docks[Workspace::AiChat.index()].find_tab(&StudioTab::AiChat).is_some());
        assert!(
            docks[Workspace::AiChat.index()]
                .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
                .is_some()
        );

        // Verify handle_shortcuts routes Ctrl+4 -> Ui, Ctrl+5 -> Game, Ctrl+6 -> Playtest,
        // Ctrl+0 -> AiChat, Ctrl+K/O/S, modal Esc, and ignores global editor shortcuts in Play Mode.
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        let run_key = |state: &mut StudioState, modifiers: egui::Modifiers, key: Key| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 760.0),
                )),
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                state.handle_shortcuts(ui.ctx());
            });
            out.textures_delta.clear();
        };

        run_key(&mut state, egui::Modifiers::CTRL, Key::Num0);
        assert_eq!(state.workspace, Workspace::AiChat);

        run_key(&mut state, egui::Modifiers::CTRL, Key::Num4);
        assert_eq!(state.workspace, Workspace::Ui);

        run_key(&mut state, egui::Modifiers::CTRL, Key::Num5);
        assert_eq!(state.workspace, Workspace::Game);

        run_key(&mut state, egui::Modifiers::CTRL, Key::Num6);
        assert_eq!(state.workspace, Workspace::Playtest);

        run_key(&mut state, egui::Modifiers::CTRL, Key::K);
        assert!(state.command_palette_open);

        run_key(&mut state, egui::Modifiers::NONE, Key::Escape);
        assert!(!state.command_palette_open);

        run_key(&mut state, egui::Modifiers::CTRL, Key::O);
        assert!(state.world_hub_open);

        run_key(&mut state, egui::Modifiers::NONE, Key::Escape);
        assert!(!state.world_hub_open);

        let _ = state.take_commands();
        run_key(&mut state, egui::Modifiers::CTRL, Key::S);
        assert!(state
            .take_commands()
            .iter()
            .any(|c| matches!(c, StudioCommand::SaveProject(_))));

        // In PlayInHorizon mode, Ctrl+1 and Ctrl+K must NOT fire
        state.enter_play_mode();
        run_key(&mut state, egui::Modifiers::CTRL, Key::Num1);
        assert_eq!(state.workspace, Workspace::Playtest);
        run_key(&mut state, egui::Modifiers::CTRL, Key::K);
        assert!(!state.command_palette_open);
    }

    #[test]
    fn shell_modals_toggle_tab_reset_save_and_selection_summary() {
        let mut state = StudioState::default();
        assert!(state.show_welcome_on_startup);
        assert!(!state.command_palette_open);
        assert!(!state.world_hub_open);
        assert!(!state.shortcuts_modal_open);

        // 1. Command Palette & World Hub mutual exclusion + Play Mode auto-close
        state.command_palette_query = "stale".into();
        state.command_palette_selected = 4;
        state.open_command_palette();
        assert!(state.command_palette_open);
        assert!(state.command_palette_just_opened);
        assert!(state.command_palette_query.is_empty());
        assert_eq!(state.command_palette_selected, 0);
        assert!(!state.world_hub_open);

        state.open_world_hub(9);
        assert!(state.world_hub_open);
        assert_eq!(state.world_hub_tab, 2);
        assert!(!state.command_palette_open);

        state.shortcuts_modal_open = true;
        state.enter_play_mode();
        assert!(!state.world_hub_open);
        assert!(!state.command_palette_open);
        assert!(!state.shortcuts_modal_open);
        state.exit_play_mode();

        // 2. toggle_or_focus_tab: open absent panel -> close when already active -> never close primary viewport
        assert!(state.dock_state.find_tab(&StudioTab::Behaviors).is_none());
        state.toggle_or_focus_tab(StudioTab::Behaviors);
        assert!(state.dock_state.find_tab(&StudioTab::Behaviors).is_some());
        state.toggle_or_focus_tab(StudioTab::Behaviors);
        assert!(state.dock_state.find_tab(&StudioTab::Behaviors).is_none());

        // Buried tab (`Inspector` behind `Workbench` in Build) focuses first, then closes on 2nd toggle
        assert!(state.dock_state.find_tab(&StudioTab::Inspector).is_some());
        state.toggle_or_focus_tab(StudioTab::Inspector);
        assert!(state.dock_state.find_tab(&StudioTab::Inspector).is_some());
        state.toggle_or_focus_tab(StudioTab::Inspector);
        assert!(state.dock_state.find_tab(&StudioTab::Inspector).is_none());

        // Primary viewport is never closed
        state.toggle_or_focus_tab(StudioTab::Viewport(PRIMARY_VIEWPORT_ID));
        assert!(
            state
                .dock_state
                .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
                .is_some()
        );

        // 3. reset_workspace_layout restores closed tabs and collapses QuadView back to Single
        state.apply_viewport_layout(ViewportLayoutPreset::QuadView);
        assert_eq!(state.viewports.len(), 4);
        state.reset_workspace_layout();
        assert_eq!(state.viewport_layout, ViewportLayoutPreset::Single);
        assert_eq!(state.viewports.len(), 1);
        assert!(state.dock_state.find_tab(&StudioTab::Workbench).is_some());
        assert!(state.dock_state.find_tab(&StudioTab::Inspector).is_some());
        assert!(state.dock_state.find_tab(&StudioTab::Outliner).is_some());

        // 4. trigger_save_project emits SaveProject offline & SaveWorldStudioProject in-world
        state.telemetry.in_world = false;
        let _ = state.take_commands();
        state.trigger_save_project();
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(c, StudioCommand::SaveProject(_))));

        state.telemetry.in_world = true;
        state.trigger_save_project();
        let cmds = state.take_commands();
        assert!(cmds
            .iter()
            .any(|c| matches!(c, StudioCommand::SaveWorldStudioProject)));

        // 5. selection_summary_label covers voxel tools, multi-select, and single object selection
        state.voxel.enabled = true;
        state.voxel.tool = VoxelEditTool::Place;
        assert_eq!(state.selection_summary_label(), "Tool: Place · Stone Bricks");

        state.voxel.enabled = false;
        state.selection = Selection::ActorBone {
            actor: 0,
            bone: BoneId::RightArm,
        };
        let bone_summary = state.selection_summary_label();
        assert!(bone_summary.starts_with("Sel: ") && bone_summary.contains("Right Arm"));

        state.selection_set.set_only(Selection::WorldStage);
        state.selection_set.toggle(Selection::DirectorCamera);
        assert_eq!(state.selection_summary_label(), "Sel: 2 objects");
    }

    #[test]
    fn build_workspace_consolidation_workbench_inspector_and_shift_a_shortcut() {
        // 1. ALL_DOCKABLE_PANELS places Workbench right after Inspector and drops Behaviors & SceneManager
        let panels = workspace::all_dockable_panels();
        let insp_idx = panels
            .iter()
            .position(|&t| t == StudioTab::Inspector)
            .expect("Inspector in ALL_DOCKABLE_PANELS");
        assert_eq!(panels.get(insp_idx + 1), Some(&StudioTab::Workbench));
        assert!(!panels.contains(&StudioTab::Behaviors));
        assert!(!panels.contains(&StudioTab::SceneManager));

        // 2. Workspace::Build has Outliner, Viewport(0), Workbench (active), and Inspector
        let build_dock = workspace::default_dock_for(Workspace::Build);
        assert!(build_dock.find_tab(&StudioTab::Outliner).is_some());
        assert!(build_dock.find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID)).is_some());
        let wb_loc = build_dock
            .find_tab(&StudioTab::Workbench)
            .expect("Workbench in Build workspace");
        let insp_loc = build_dock
            .find_tab(&StudioTab::Inspector)
            .expect("Inspector in Build workspace");
        assert_eq!(wb_loc.node, insp_loc.node);
        assert!(
            matches!(
                &build_dock[wb_loc.surface][wb_loc.node],
                egui_dock::Node::Leaf(leaf) if leaf.active == wb_loc.tab
            ),
            "Workbench must be the active tab alongside Inspector in Build workspace"
        );

        // 3. Shift+A toggles floating Workbench drawer anchored to hovered world block
        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        state.hovered_world_block = Some(VoxelHit {
            block: IVec3::new(5, 63, -2),
            normal: IVec3::Y,
            adjacent: IVec3::new(5, 64, -2),
        });
        assert!(!state.workbench.drawer_open);

        let press_shift_a = |state: &mut StudioState| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::Vec2::new(1280.0, 760.0),
                )),
                events: vec![egui::Event::Key {
                    key: Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::SHIFT,
                }],
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                ui.ctx().input_mut(|i| i.modifiers = egui::Modifiers::SHIFT);
                state.handle_shortcuts(ui.ctx());
            });
            out.textures_delta.clear();
        };

        press_shift_a(&mut state);
        assert!(state.workbench.drawer_open);
        assert_eq!(state.workbench.drawer_anchor, Some(Vec3::new(5.5, 64.0, -1.5)));

        press_shift_a(&mut state);
        assert!(!state.workbench.drawer_open);
    }

    #[test]
    fn blender_camera_space_up_and_ctrl_c_down_without_fp_mode() {
        use egui::{Event, Key, Modifiers, RawInput};

        let ctx = egui::Context::default();
        let mut state = StudioState::default();
        state.show_welcome_on_startup = false;
        state.sequence.playing = false;
        state.first_person_camera = false;
        state.active_viewport_hovered = true;
        assert!(!state.first_person_camera);

        let run_step = |raw: RawInput, body: &mut dyn FnMut(&egui::Context)| {
            let mut out = ctx.run_ui(raw, |ui| body(ui.ctx()));
            out.textures_delta.clear();
        };

        // 1. Holding Space over hovered viewport lifts editor camera UP (+Y) without FP mode!
        let y0 = state.active_viewport().editor_camera.target.y;
        run_step(
            RawInput {
                predicted_dt: 0.1,
                events: vec![Event::Key {
                    key: Key::Space,
                    physical_key: Some(Key::Space),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            &mut |c| state.handle_shortcuts(c),
        );
        let y_after_space = state.active_viewport().editor_camera.target.y;
        assert!(
            y_after_space > y0 + 0.1,
            "Space should move camera UP without FP mode: before={y0}, after={y_after_space}"
        );
        assert!(
            !state.sequence.playing,
            "Space over hovered viewport should fly UP instead of toggling timeline"
        );

        // Release Space, hold C -> moves camera DOWN (-Y)
        run_step(
            RawInput {
                predicted_dt: 0.1,
                events: vec![
                    Event::Key {
                        key: Key::Space,
                        physical_key: Some(Key::Space),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::C,
                        physical_key: Some(Key::C),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            &mut |c| state.handle_shortcuts(c),
        );
        let y_after_c = state.active_viewport().editor_camera.target.y;
        assert!(
            y_after_c < y_after_space - 0.1,
            "C should move camera DOWN without FP mode: before={y_after_space}, after={y_after_c}"
        );

        // Release C, hold solo Ctrl (no chord key!) -> moves camera DOWN (-Y)
        run_step(
            RawInput {
                predicted_dt: 0.1,
                events: vec![Event::Key {
                    key: Key::C,
                    physical_key: Some(Key::C),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                }],
                ..Default::default()
            },
            &mut |c| {
                c.input_mut(|i| i.modifiers = Modifiers::CTRL);
                state.handle_shortcuts(c);
            },
        );
        let y_after_ctrl = state.active_viewport().editor_camera.target.y;
        assert!(
            y_after_ctrl < y_after_c - 0.1,
            "Solo Ctrl should move camera DOWN without FP mode: before={y_after_c}, after={y_after_ctrl}"
        );

        // Ctrl+K must still open Command Palette and NOT fly down
        let y_before_chord = state.active_viewport().editor_camera.target.y;
        run_step(
            RawInput {
                predicted_dt: 0.1,
                events: vec![Event::Key {
                    key: Key::K,
                    physical_key: Some(Key::K),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                }],
                ..Default::default()
            },
            &mut |c| {
                c.input_mut(|i| i.modifiers = Modifiers::CTRL);
                state.handle_shortcuts(c);
            },
        );
        assert!(state.command_palette_open);
        assert!(
            (state.active_viewport().editor_camera.target.y - y_before_chord).abs() < 1e-4,
            "Ctrl+K chord must NOT descend camera"
        );
        state.command_palette_open = false;

        // Shift+Space toggles timeline playback even over hovered viewport
        run_step(
            RawInput {
                predicted_dt: 0.016,
                events: vec![
                    Event::Key {
                        key: Key::K,
                        physical_key: Some(Key::K),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                    Event::Key {
                        key: Key::Space,
                        physical_key: Some(Key::Space),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    },
                ],
                ..Default::default()
            },
            &mut |c| {
                c.input_mut(|i| i.modifiers = Modifiers::SHIFT);
                state.handle_shortcuts(c);
            },
        );
        assert!(
            state.sequence.playing,
            "Shift+Space should toggle timeline playback"
        );
    }

    #[test]
    fn blender_scene_ops_schematics_tab_and_trigger_logic_wiring() {
        let mut state = StudioState::default();
        assert!(
            state.dock_state.find_tab(&StudioTab::Workbench).is_some(),
            "StudioTab::Workbench (housing Schematics) should be docked in Workspace::Build"
        );
        assert!(
            state.dock_state.find_tab(&StudioTab::Inspector).is_some(),
            "StudioTab::Inspector should be docked alongside Workbench in Workspace::Build"
        );
        assert_eq!(state.schematics.items.len(), 4);
        assert_eq!(state.voxel.tool, VoxelEditTool::Select);
        assert!(!state.voxel.is_sculpting());

        // Switching to transform tools exits sculpting and sets gizmo_mode cleanly
        state.voxel.tool = VoxelEditTool::Place;
        assert!(state.voxel.is_sculpting());
        state.set_transform_tool(GizmoMode::Rotate);
        assert_eq!(state.voxel.tool, VoxelEditTool::Select);
        assert_eq!(state.gizmo_mode, GizmoMode::Rotate);

        // enter_object_select_mode preserves gizmo_mode
        state.voxel.tool = VoxelEditTool::Extrude;
        state.enter_object_select_mode();
        assert_eq!(state.voxel.tool, VoxelEditTool::Select);
        assert_eq!(state.gizmo_mode, GizmoMode::Rotate);

        // Duplicate & Delete selected actor
        let actor_count = state.sequence.actors.len();
        state.selection = Selection::ActorBone {
            actor: 0,
            bone: BoneId::Root,
        };
        state.duplicate_selected();
        assert_eq!(state.sequence.actors.len(), actor_count + 1);
        state.delete_selected();
        assert_eq!(state.sequence.actors.len(), actor_count);

        // Hide / Unhide selected actor
        let actor0_name = state.sequence.actors[0].name.clone();
        state.selection = Selection::ActorBone {
            actor: 0,
            bone: BoneId::Root,
        };
        state.toggle_hide_selected();
        assert!(
            state
                .cinematics
                .actor_fx
                .get(&actor0_name)
                .is_some_and(|fx| fx.opacity < 0.05)
        );
        state.unhide_all();
        assert!(
            state
                .cinematics
                .actor_fx
                .get(&actor0_name)
                .is_some_and(|fx| fx.opacity > 0.95)
        );

        // Frame selected & Blender orthographic views
        state.frame_selected_camera();
        state.set_blender_ortho_view(1);
        assert_eq!(
            state.active_viewport().camera_binding,
            ViewportCameraBinding::OrthoFront
        );
        state.set_blender_ortho_view(3);
        assert_eq!(
            state.active_viewport().camera_binding,
            ViewportCameraBinding::OrthoRight
        );
        state.set_blender_ortho_view(7);
        assert_eq!(
            state.active_viewport().camera_binding,
            ViewportCameraBinding::OrthoTop
        );
        state.set_blender_ortho_view(5);
        assert_eq!(
            state.active_viewport().camera_binding,
            ViewportCameraBinding::EditorPerspective
        );

        // Trigger volume PasteSchematic + open_or_wire_interaction_in_logic_graph
        let idx = state.insert_trigger_zone_at(Vec3::new(10.0, 64.0, 10.0));
        state.npc_world.interactions[idx].box_size = Some(Vec3::new(4.0, 3.0, 4.0));
        state.npc_world.interactions[idx]
            .actions
            .push(TriggerAction::PasteSchematic {
                schematic_name: "Stone Archway".into(),
                offset: [0, 0, 0],
                rotation: 1,
                flip_x: false,
                flip_z: false,
                skip_air: true,
            });
        let _ = state.take_commands();
        state.execute_interaction_actions(idx);
        let cmds = state.take_commands();
        assert!(
            cmds.iter()
                .any(|c| matches!(c, StudioCommand::BulkVoxelApply { edits, .. } if !edits.is_empty())),
            "execute_interaction_actions should emit BulkVoxelApply for PasteSchematic"
        );

        let before_nodes = state.logic_graph.nodes.len();
        state.open_or_wire_interaction_in_logic_graph(idx);
        assert_eq!(state.workspace, Workspace::Logic);
        assert!(state.dock_state.find_tab(&StudioTab::NodeGraph).is_some());
        assert!(
            state.logic_graph.nodes.len() > before_nodes,
            "open_or_wire_interaction_in_logic_graph should wire new nodes when absent"
        );
    }

    #[test]
    fn project_isolation_sync_extensions_never_leaks_previous_project_state() {
        let mut state = StudioState::default();
        // Seed populated project A state (demo graph, Twine story, behaviors, Ink, Rhai, physics, transient UI)
        assert!(!state.logic_graph.nodes.is_empty());
        assert!(!state.dialogue_tree.passages.is_empty());
        assert!(!state.behaviors.behaviors.is_empty());
        assert!(!state.story_script_source.is_empty());
        state.scripts.source = "// Eldergrove secret script\nfn on_start() {}".to_string();
        state.ui_studio = UiStudioDocument::dungeons_preset();
        state.ui_studio.minimap_corner = UiMinimapCorner::TopRight;
        state.ui_studio.minimap_opacity = 0.55;
        state.ui_studio.hud_scale = 1.2;
        state.sync_dungeons_from_ui_studio();
        assert_eq!(
            state.dungeons_engine.minimap_corner,
            DungeonsMinimapCorner::TopRight
        );
        assert!((state.dungeons_engine.minimap_opacity - 0.55).abs() < 1e-4);
        assert!((state.dungeons_engine.hud_scale - 1.2).abs() < 1e-4);
        state.physics_world.config.gravity = -42.0;
        state.rpg_inventory_open = true;
        state.rpg_active_shop = Some("eldergrove_shop".into());
        state.active_dialogue_node = Some(2);
        state.speech_bubble = Some(SpeechBubbleState::new(
            "Elder",
            "Welcome",
            Vec3::ZERO,
            3.0,
        ));
        state.title_card = Some(TitleCardState::show("Old", "Project", 2.0));
        state.current_scene = "crypt_interior".to_string();

        // Switch to a clean new project B with NO extension keys
        let mut fresh = Sequence::demo();
        fresh.name = "Blank Sky Island".to_string();
        fresh.extensions.clear();
        state.sequence = fresh;
        state.sync_extensions_from_sequence();

        assert!(state.logic_graph.nodes.is_empty(), "logic_graph must not leak demo_graph()");
        assert!(state.dialogue_tree.passages.is_empty(), "dialogue_tree must not leak demo_twine_story()");
        assert!(state.behaviors.behaviors.is_empty(), "behaviors must not leak default_behaviors()");
        assert!(state.story_script_source.is_empty(), "story_script_source must not leak DEMO_CAVE_STORY");
        assert!(
            state.scripts.source.contains("Blank Sky Island")
                && !state.scripts.source.contains("Eldergrove"),
            "rhai script must reset cleanly: {}",
            state.scripts.source
        );
        assert_eq!(state.physics_world.config, PhysicsConfig::default());
        assert_eq!(state.ui_studio, UiStudioDocument::default());
        assert_eq!(
            state.dungeons_engine.minimap_corner,
            DungeonsMinimapCorner::BottomLeft
        );
        assert!(state.dungeons_engine.show_minimap);
        assert!(state.rpg_session.is_none());
        assert!(!state.rpg_inventory_open);
        assert!(state.rpg_active_shop.is_none());
        assert!(state.active_logic_dialogue.is_none());
        assert!(state.active_dialogue_node.is_none());
        assert!(state.speech_bubble.is_none());
        assert!(state.title_card.is_none());
        assert_eq!(state.current_scene, state.scene_registry.start_scene);
    }

    #[test]
    fn master_and_game_audio_controls_sync_both_studio_and_horizon() {
        let mut state = StudioState::default();
        state.pending_commands.clear();

        state.set_audio_config(false, 0.50);
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SetAudioConfig { muted: false, volume } if (*volume - 0.50).abs() < 1e-4
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SetGameAudioConfig { master, .. } if (*master - 0.50).abs() < 1e-4
        )));

        // Muting master must immediately drive Horizon game master volume to 0.0
        state.set_audio_config(true, 0.50);
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SetGameAudioConfig { master, .. } if master.abs() < 1e-4
        )));

        // Per-category sliders preserve master mute state and clamp to [0, 1]
        state.set_audio_config(false, 0.80);
        state.pending_commands.clear();
        state.set_game_audio_categories(0.25, 0.90, 0.40, 1.50);
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::SetGameAudioConfig {
                master,
                music,
                blocks,
                ambient,
                entities,
            } if (*master - 0.80).abs() < 1e-4
                && (*music - 0.25).abs() < 1e-4
                && (*blocks - 0.90).abs() < 1e-4
                && (*ambient - 0.40).abs() < 1e-4
                && (*entities - 1.0).abs() < 1e-4
        )));
    }
}
