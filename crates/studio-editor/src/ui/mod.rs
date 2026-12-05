//! Modular Docking Studio UI (`egui 0.38` + `egui_dock 0.23`).
//!
//! Submodules:
//! - [`theme`] — cohesive dark charcoal theme (`#5BC236` accent, 8px grid, 6px corners)
//! - [`workspace`] — Blender-style workspaces (`Build`, `Animate`, `Logic`, `Playtest`)
//! - [`toolbar`] — decluttered top bar & status bar
//! - [`viewport`] + [`viewport_overlays`] — 3D viewport, tool rail, 9-slot hotbar, XYZ axis gizmo, HUD & Dialogue
//! - [`dope_sheet`], [`pose_library`], [`camera_inspector`], [`graph_editor`] — animation workbench
//! - [`outliner`], [`inspector`], [`block_palette`], [`scripting_panel`], [`placeholders`]

pub mod block_palette;
pub mod camera_inspector;
pub mod dope_sheet;
pub mod graph_editor;
pub mod inspector;
pub mod outliner;
pub mod placeholders;
pub mod pose_library;
pub mod scripting_panel;
pub mod theme;
pub mod toolbar;
pub mod viewport;
pub mod viewport_overlays;
pub mod workspace;

pub use dope_sheet::{DopeKeyRef, DopeSheetState, DopeTrackId, KeyClipboard, TimelineMarker};
pub use pose_library::{PoseLibrary, PosePreset};
pub use theme::apply_theme;
pub use viewport_overlays::{AxisView, axis_snap_yaw_pitch, draw_block_icon, snap_camera_to_axis};
pub use workspace::Workspace;

use crate::audio_waveform::AudioWaveform;
use crate::gizmo::{GizmoInteraction, GizmoMode, SnapStep};
use crate::play_mode::{PlaySession, PlayerInput, RecordedClip};
use crate::viewport_renderer::{EditorCamera, ViewportOverlays};
use crate::voxel_edit::{VoxelEditTool, VoxelEditorState, VoxelHit, box_fill_cells, sphere_brush_cells};
use egui::{Key, Margin, Rect};
use egui_dock::{DockArea, DockState, TabStyle, TabViewer};
use glam::{IVec3, Vec3};
use std::collections::BTreeMap;
use std::path::PathBuf;
use studio_gameplay::{
    BEHAVIORS_EXTENSION_KEY, BehaviorAction, BehaviorContext, BehaviorRegistry, Fluid, GameEvent,
    GameRules, Inventory, InventoryScreenState, PlayerStats, RULES_EXTENSION_KEY, VoxelQuery,
    BehaviorsPanelState, voxel_raycast,
};
use studio_logic::{
    DialogueView, Diagnostic, EXTENSION_KEY as LOGIC_EXTENSION_KEY, GraphRuntime, LogicEffect,
    LogicEvent, NodeEditorState, NodeGraph, NodeKind, Value, demo_graph,
};
use studio_rigging::CustomModel;
use studio_scripting::{ScriptEffect, ScriptRuntime};
use studio_timeline::{BoneId, Interpolation, Sequence};
use studio_world::{
    BlockCatalog, BlockStateSpec, CatalogPanelState, SceneManager, ScenesPanelState, WorldGenParams,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StudioTab {
    Viewport,
    Outliner,
    BlockPalette,
    Inspector,
    Timeline,
    GraphEditor,
    Scripting,
    SceneManager,
    NodeGraph,
    GameRules,
    Behaviors,
    PoseLibrary,
    LiveVariables,
    CameraInspector,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    WorldStage,
    DirectorCamera,
    ActorBone { actor: usize, bone: BoneId },
    IkTarget { actor: usize, bone: BoneId },
    CustomModel(usize),
    TriggerZone,
}

/// Commands emitted by the Studio UI for the active rendering backend (`studio-horizon`).
#[derive(Clone, Debug)]
pub enum StudioCommand {
    LoadWorldSave(PathBuf),
    ResetStudioStage,
    GenerateWorld(WorldGenParams),
    SwitchScene(usize),
    LoadShaderPack(Option<PathBuf>),
    LoadCustomSkin {
        actor: usize,
        path: PathBuf,
    },
    ExportSequence {
        output_dir: PathBuf,
        fps: u32,
        encode_mp4: bool,
    },
    VoxelApply {
        cells: Vec<IVec3>,
        /// Canonical base block ID (e.g. `"minecraft:lantern"`).
        block_id: String,
        /// Full Minecraft BlockState string (e.g. `"minecraft:lantern[hanging=true]"`).
        state: String,
        label: String,
    },
    VoxelEyedrop(IVec3),
    VoxelUndo,
    VoxelRedo,
    SaveProject(PathBuf),
    LoadProject(PathBuf),
    UploadBbModelTexture(usize),
}

/// Active interactive drag target inside the Graph Editor (F-Curves).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphDragTarget {
    Keyframe { axis: usize, key_idx: usize },
    InHandle { axis: usize, key_idx: usize },
    OutHandle { axis: usize, key_idx: usize },
}

/// An imported Blockbench `.bbmodel` placed in the scene.
#[derive(Clone, Debug)]
pub struct PlacedModel {
    pub model: CustomModel,
    pub position: Vec3,
    pub rotation_deg: Vec3,
    /// Optional GPU atlas slot name when the `.bbmodel` includes an embedded PNG texture.
    pub texture_slot: Option<String>,
}

/// Smooth runtime locomotion animation for `LogicEffect::MoveNpc`.
#[derive(Clone, Debug)]
pub struct ActiveNpcMove {
    pub actor_idx: usize,
    pub npc_key: String,
    pub target: Vec3,
    pub speed: f32,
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
    pub editor_camera: EditorCamera,
    pub use_director_camera: bool,
    pub first_person_camera: bool,
    pub overlays: ViewportOverlays,
    pub selection: Selection,
    pub active_interpolation: Interpolation,
    pub time_of_day: f32,
    pub viewport_desired_size: [u32; 2],
    pub last_fps: f32,

    // Workspaces & remembered per-workspace dock layouts
    pub workspace: Workspace,
    /// Optional workspace override (used by CLI `--workspace` / automated screenshots).
    pub forced_workspace: Option<Workspace>,
    pub workspace_docks: [DockState<StudioTab>; 4],
    pub dock_state: DockState<StudioTab>,
    theme_applied: bool,

    // Loaded Blockbench `.bbmodel` models
    pub custom_models: Vec<PlacedModel>,

    // 3D Gizmo manipulation state (Move/Rotate, Grid Snap)
    pub gizmo_mode: GizmoMode,
    pub snap_step: SnapStep,
    pub gizmo: GizmoInteraction,

    // Available vanilla & custom skins for actor dropdown
    pub available_skins: Vec<String>,
    pub custom_skin_path_input: String,

    // Play-in-Editor (F5), Flashback Recorder, Gameplay Systems & Rhai Scripting
    pub play_session: Option<PlaySession>,
    pub last_flashback_clip: Option<RecordedClip>,
    pub pending_player_input: PlayerInput,
    pub pending_play_break: bool,
    pub pending_play_place: bool,
    pub pending_play_interact: bool,
    pub world_spawn: Vec3,
    pub scripts: ScriptRuntime,
    pub game_rules: GameRules,
    pub behaviors: BehaviorRegistry,
    pub behaviors_panel_state: BehaviorsPanelState,
    pub inventory: Inventory,
    pub inventory_screen_state: InventoryScreenState,
    pub inventory_open: bool,
    pub player_stats: PlayerStats,
    pub event_log: Vec<String>,

    // Real Block Catalog, Scenes & Procedural Worlds (`studio-world`)
    pub block_catalog: BlockCatalog,
    pub catalog_state: CatalogPanelState,
    pub scene_manager: SceneManager,
    pub scenes_panel_state: ScenesPanelState,
    pub world_gen_progress: Option<String>,

    // Live Voxel Block Editor + 9-Slot BlockState Hotbar + Backend Block Icon Atlas
    pub voxel: VoxelEditorState,
    pub viewport_hover_ray: Option<(Vec3, Vec3)>,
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

    // Animation Workbench: Auto-Key, Playback Range, Dope Sheet, Markers, Pose Library, Graph Editor, Audio
    pub auto_key: bool,
    pub play_range: (u32, u32),
    pub markers: Vec<TimelineMarker>,
    pub dope_sheet: DopeSheetState,
    pub pose_library: PoseLibrary,
    pub graph_drag: Option<GraphDragTarget>,
    pub graph_axis_filter: Option<usize>,
    pub audio_path_input: String,
    pub cached_waveforms: BTreeMap<String, AudioWaveform>,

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
        // Build is the default workspace, so voxel editing is immediately ready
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

        let game_rules = GameRules::default();
        let player_stats = PlayerStats::new(&game_rules);
        let behaviors = BehaviorRegistry::default_behaviors();
        let inventory = Inventory::demo();

        let mut state = Self {
            sequence,
            editor_camera: EditorCamera::default(),
            use_director_camera: false,
            first_person_camera: false,
            overlays: ViewportOverlays::default(),
            selection: Selection::ActorBone {
                actor: 0,
                bone: BoneId::RightArm,
            },
            active_interpolation: Interpolation::SmoothStep,
            time_of_day: 0.22,
            viewport_desired_size: [960, 540],
            last_fps: 60.0,
            workspace,
            forced_workspace: None,
            workspace_docks,
            dock_state,
            theme_applied: false,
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
            play_session: None,
            last_flashback_clip: None,
            pending_player_input: PlayerInput::default(),
            pending_play_break: false,
            pending_play_place: false,
            pending_play_interact: false,
            world_spawn: Vec3::new(-2.4, 0.0, 2.2),
            scripts: ScriptRuntime::default(),
            game_rules,
            behaviors,
            behaviors_panel_state: BehaviorsPanelState::default(),
            inventory,
            inventory_screen_state: InventoryScreenState::default(),
            inventory_open: false,
            player_stats,
            event_log: Vec::new(),
            block_catalog,
            catalog_state,
            scene_manager: SceneManager::default(),
            scenes_panel_state: ScenesPanelState::default(),
            world_gen_progress: None,
            voxel,
            viewport_hover_ray: None,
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
            graph_drag: None,
            graph_axis_filter: None,
            audio_path_input: ".local/demo_beat.wav".to_string(),
            cached_waveforms: BTreeMap::new(),
            narrative_mode: false,
            active_dialogue_node: None,
            trigger_armed: true,
            project_path_input: ".local/scene_01.mcstudio.json".to_string(),
            world_save_input: String::new(),
            shader_pack_input: r"E:\Games\Minecraft\Instances\1.20.1 bbs\shaderpacks\ComplementaryReimagined_r5.5.1.zip".to_string(),
            bbmodel_path_input: String::new(),
            export_dir_input: ".local/export_cutscene".to_string(),
            export_fps: 60,
            export_encode_mp4: true,
            active_shader_label: "Vanilla (None)".to_string(),
            status_message: "Ready — MC Rust Studio (Build Workspace)".to_string(),
            export_progress: None,
            pending_commands: Vec::new(),
        };
        state.sync_extensions_from_sequence();
        state
    }
}

impl StudioState {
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

        match next {
            Workspace::Build => {
                self.voxel.enabled = true;
                self.use_director_camera = false;
            }
            Workspace::Animate | Workspace::Logic | Workspace::Playtest => {
                self.voxel.enabled = false;
                self.first_person_camera = false;
            }
        }
        self.status_message = format!("Workspace: {}", next.label());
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

    /// Applies the active voxel tool at `hit`, queuing [`StudioCommand::VoxelApply`] with full
    /// BlockState strings or [`StudioCommand::VoxelEyedrop`].
    pub fn apply_voxel_tool_at_hit(&mut self, hit: VoxelHit, shift: bool, alt: bool) {
        if alt || self.voxel.tool == VoxelEditTool::Eyedropper {
            self.pending_commands
                .push(StudioCommand::VoxelEyedrop(hit.block));
            return;
        }

        let spec = self.active_block_spec();
        let state_str = spec.to_state_string();

        match self.voxel.tool {
            VoxelEditTool::Place => {
                self.pending_commands.push(StudioCommand::VoxelApply {
                    cells: vec![hit.adjacent],
                    block_id: spec.id.clone(),
                    label: format!("Place {state_str}"),
                    state: state_str,
                });
            }
            VoxelEditTool::Break => {
                self.pending_commands.push(StudioCommand::VoxelApply {
                    cells: vec![hit.block],
                    block_id: "minecraft:air".to_string(),
                    state: "minecraft:air".to_string(),
                    label: "Break block".to_string(),
                });
            }
            VoxelEditTool::Paint => {
                self.pending_commands.push(StudioCommand::VoxelApply {
                    cells: vec![hit.block],
                    block_id: spec.id.clone(),
                    label: format!("Paint {state_str}"),
                    state: state_str,
                });
            }
            VoxelEditTool::BrushSphere => {
                let radius = self.voxel.brush_radius;
                let (center, block_id, state, label) = if shift {
                    (
                        hit.block,
                        "minecraft:air".to_string(),
                        "minecraft:air".to_string(),
                        format!("Carve Sphere r={radius}"),
                    )
                } else {
                    (
                        hit.adjacent,
                        spec.id.clone(),
                        state_str,
                        format!("Brush Sphere r={radius}"),
                    )
                };
                let cells = sphere_brush_cells(center, radius);
                self.pending_commands.push(StudioCommand::VoxelApply {
                    cells,
                    block_id,
                    state,
                    label,
                });
            }
            VoxelEditTool::BoxFill => {
                let target = if shift { hit.block } else { hit.adjacent };
                if let Some(a) = self.voxel.box_anchor.take() {
                    let cells = box_fill_cells(a, target, self.voxel.box_hollow);
                    if cells.is_empty() {
                        self.status_message = "Box Fill too large (max 8192 blocks)".to_string();
                    } else {
                        let (block_id, state) = if shift {
                            ("minecraft:air".to_string(), "minecraft:air".to_string())
                        } else {
                            (spec.id.clone(), state_str)
                        };
                        let label = format!("Box Fill ({} blocks)", cells.len());
                        self.pending_commands.push(StudioCommand::VoxelApply {
                            cells,
                            block_id,
                            state,
                            label,
                        });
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
        }
    }

    pub fn toggle_first_person_camera(&mut self) {
        self.first_person_camera = !self.first_person_camera;
        if self.first_person_camera {
            self.use_director_camera = false;
            self.status_message =
                "First-Person Mode — WASD Move | Drag Look | Esc or F to exit".to_string();
        } else {
            self.status_message = "Exited First-Person Mode (Orbit Camera)".to_string();
        }
    }

    /// Advances timeline playback clamped/looped inside `self.play_range` (without modifying `studio-timeline`).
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

        let mut next = self.sequence.current_time + dt_seconds * self.sequence.time_scale;
        if next < start_t {
            next = start_t;
        } else if next > end_t {
            if self.sequence.looping {
                next = start_t + ((next - start_t) % span);
            } else {
                next = end_t;
                self.sequence.playing = false;
            }
        }
        self.sequence.current_time = next;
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

    /// Writes all studio extensions (`pose_library`, `markers`, `scenes`, `logic_graph`,
    /// `game_rules`, `behaviors`) into `sequence.extensions`.
    pub fn sync_extensions_to_sequence(&mut self) {
        self.sequence.extensions.insert(
            "pose_library".to_string(),
            self.pose_library.to_extension_value(),
        );
        if let Ok(val) = serde_json::to_value(&self.markers) {
            self.sequence.extensions.insert("markers".to_string(), val);
        }
        if let Ok(val) = self.scene_manager.to_extension_value() {
            self.sequence
                .extensions
                .insert(SceneManager::EXTENSION_KEY.to_string(), val);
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
    }

    /// Restores all studio extensions (`pose_library`, `markers`, `scenes`, `logic_graph`,
    /// `game_rules`, `behaviors`) from `sequence.extensions` (e.g. after loading a project).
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

        if let Some(val) = self.sequence.extensions.get(SceneManager::EXTENSION_KEY)
            && let Ok(mgr) = SceneManager::from_extension_value(val)
        {
            self.scene_manager = mgr;
        } else {
            self.scene_manager = SceneManager::default();
        }

        if let Some(val) = self.sequence.extensions.get(LOGIC_EXTENSION_KEY)
            && let Ok(graph) = NodeGraph::from_value(val)
        {
            self.logic_graph = graph;
        } else {
            self.logic_graph = demo_graph();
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
        self.player_stats = PlayerStats::new(&self.game_rules);

        if let Some(val) = self.sequence.extensions.get(BEHAVIORS_EXTENSION_KEY)
            && let Ok(beh) = BehaviorRegistry::from_value(val)
        {
            self.behaviors = beh;
        } else {
            self.behaviors = BehaviorRegistry::default_behaviors();
        }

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
        self.play_session.is_some()
    }

    pub fn has_open_dialogue(&self) -> bool {
        self.active_logic_dialogue.is_some() || self.active_dialogue_node.is_some()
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

    /// Finds an actor index matching an exact name, case-insensitive name, or short alias
    /// (e.g. `"guardian"` matches `"NPC_Guardian_02"`).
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
                self.sequence
                    .actors
                    .iter()
                    .position(|a| Self::actor_short_id(&a.name) == q_short || Self::actor_short_id(&a.name) == q_lower)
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

    pub fn enter_play_mode(&mut self) {
        if self.play_session.is_some() {
            return;
        }
        let session = PlaySession::start(
            &self.sequence,
            self.time_of_day,
            self.use_director_camera,
            self.world_spawn,
        );
        self.play_session = Some(session);
        self.use_director_camera = false;
        self.first_person_camera = false;
        self.inventory_open = false;
        self.active_dialogue_node = None;
        self.active_logic_dialogue = None;
        self.active_subtitle = None;
        self.active_npc_moves.clear();
        self.pending_play_break = false;
        self.pending_play_place = false;
        self.pending_play_interact = false;

        self.player_stats = PlayerStats::new(&self.game_rules);
        self.logic_runtime.reload_graph(&self.logic_graph);
        self.logic_runtime
            .set_inventory_snapshot(self.inventory.to_count_map());
        self.sync_npc_positions_to_runtime();

        self.push_event_log("[play] Entered Play Mode (F5 toggles 1st/3rd, E inventory/talk, Esc exits)");
        self.fire_logic_event(LogicEvent::Start);

        self.scripts.reset_vars();
        let effects = self.scripts.call_on_start();
        self.apply_script_effects(effects);
        self.status_message =
            "Play Mode active — WASD Move | Space Jump | LMB Break | RMB Place | E Inv/Talk | F5 View | Esc Stop"
                .to_string();
    }

    pub fn exit_play_mode(&mut self) {
        let Some(mut session) = self.play_session.take() else {
            return;
        };
        if session.recording {
            let clip = session.stop_recording();
            if !clip.samples.is_empty() {
                self.last_flashback_clip = Some(clip);
            }
        }
        self.sequence = session.snapshot.sequence;
        self.time_of_day = session.snapshot.time_of_day;
        self.use_director_camera = session.snapshot.use_director_camera;
        self.inventory_open = false;
        self.active_dialogue_node = None;
        self.active_logic_dialogue = None;
        self.active_subtitle = None;
        self.active_npc_moves.clear();
        self.push_event_log("[play] Exited Play Mode (scene restored)");
        self.status_message = "Play-in-Editor stopped (scene restored)".to_string();
    }

    /// Triggers the built-in Guardian NPC dialogue through `GraphRuntime` (used by Logic "Test Dialogue"
    /// button and CLI `--demo-dialogue`).
    pub fn trigger_demo_dialogue(&mut self) {
        self.logic_runtime
            .set_inventory_snapshot(self.inventory.to_count_map());
        self.sync_npc_positions_to_runtime();
        let npc_id = self
            .sequence
            .actors
            .get(1)
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "NPC_Guardian_02".to_string());
        self.interact_with_npc(&npc_id);
        // Fallback to legacy dialogue only if the user cleared all OnNpcInteract nodes from the graph
        if self.active_logic_dialogue.is_none() && !self.sequence.trigger.dialogue.is_empty() {
            self.narrative_mode = true;
            self.active_dialogue_node = Some(0);
        }
    }

    /// Fires `OnNpcInteract` for `actor_name` (matching exact name OR normalized short ID like `"guardian"`),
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

    /// Selects option `option_idx` on the currently active `studio-logic` dialogue view.
    pub fn choose_logic_dialogue(&mut self, option_idx: usize) {
        let inv = self.inventory.clone();
        let effects = self
            .logic_runtime
            .choose_with_inventory(option_idx, &|item, count| inv.has_item(item, count));
        self.apply_logic_effects(effects);
    }

    /// Fires a [`LogicEvent`] on `logic_runtime` using the live player `Inventory` and executes
    /// every resulting [`LogicEffect`].
    pub fn fire_logic_event(&mut self, event: LogicEvent) {
        let inv = self.inventory.clone();
        let effects = self
            .logic_runtime
            .fire_with_inventory(event, &|item, count| inv.has_item(item, count));
        self.apply_logic_effects(effects);
    }

    /// Dispatches a [`GameEvent`] through `BehaviorRegistry` and executes all matching actions.
    pub fn dispatch_game_event(&mut self, event: GameEvent) {
        let in_fluid = self
            .play_session
            .as_ref()
            .map(|s| s.controller.in_fluid)
            .unwrap_or(Fluid::None);
        let flags: BTreeMap<String, String> = self
            .logic_runtime
            .vars
            .iter()
            .map(|(k, v)| (k.clone(), v.as_text()))
            .collect();
        let ctx = BehaviorContext {
            inventory: Some(&self.inventory),
            stats: Some(&self.player_stats),
            rules: Some(&self.game_rules),
            in_fluid,
            flags,
        };
        let actions = self.behaviors.dispatch(&event, &ctx);
        if !actions.is_empty() {
            self.apply_behavior_actions(actions);
        }
    }

    /// Host callback invoked by `studio-horizon` after a block is placed during Play Mode.
    pub fn on_play_block_placed(&mut self, pos: IVec3, state_str: String) {
        self.push_event_log(format!(
            "[block] Placed {state_str} at ({},{},{})",
            pos.x, pos.y, pos.z
        ));
        self.dispatch_game_event(GameEvent::BlockPlaced {
            pos: pos.to_array(),
            state: state_str.clone(),
        });
        self.fire_logic_event(LogicEvent::BlockPlaced {
            block: state_str,
            pos: pos.to_array(),
        });
    }

    /// Host callback invoked by `studio-horizon` after a block is broken during Play Mode.
    pub fn on_play_block_broken(&mut self, pos: IVec3, old_state_str: String) {
        self.push_event_log(format!(
            "[block] Broke {old_state_str} at ({},{},{})",
            pos.x, pos.y, pos.z
        ));
        self.dispatch_game_event(GameEvent::BlockBroken {
            pos: pos.to_array(),
            state: old_state_str,
        });
    }

    /// Executes every [`LogicEffect`] emitted by `studio_logic::GraphRuntime`.
    pub fn apply_logic_effects(&mut self, effects: Vec<LogicEffect>) {
        for eff in effects {
            match eff {
                LogicEffect::ShowDialogue(view) => {
                    self.inventory_open = false;
                    self.active_dialogue_node = None;
                    self.push_event_log(format!(
                        "[dialogue] {}: {}",
                        view.speaker,
                        view.text.chars().take(48).collect::<String>()
                    ));
                    self.active_logic_dialogue = Some(view);
                }
                LogicEffect::HideDialogue => {
                    self.active_logic_dialogue = None;
                }
                LogicEffect::ShowSubtitle { text, seconds } => {
                    self.push_event_log(format!("[subtitle] {text}"));
                    self.status_message = text.clone();
                    self.active_subtitle = Some((text, seconds.max(0.5)));
                }
                LogicEffect::SetTimeOfDay { time } => {
                    self.time_of_day = time.clamp(0.0, 1.0);
                    self.push_event_log(format!("[world] Time of day set to {:.2}", self.time_of_day));
                }
                LogicEffect::GiveItem { item, count } => {
                    self.inventory.add_item(item.clone(), count);
                    self.logic_runtime
                        .set_inventory_snapshot(self.inventory.to_count_map());
                    let msg = format!("Received +{count} {item}");
                    self.push_event_log(format!("[item] {msg}"));
                    self.status_message = msg;
                }
                LogicEffect::PlaceBlock { pos, state } => {
                    let spec = BlockStateSpec::parse(&state)
                        .unwrap_or_else(|_| BlockStateSpec::new(&state));
                    let full = spec.to_state_string();
                    self.push_event_log(format!(
                        "[logic] PlaceBlock {full} @ ({},{},{})",
                        pos[0], pos[1], pos[2]
                    ));
                    self.pending_commands.push(StudioCommand::VoxelApply {
                        cells: vec![IVec3::from_array(pos)],
                        block_id: spec.id,
                        state: full.clone(),
                        label: format!("Logic Place {full}"),
                    });
                }
                LogicEffect::RunRhaiScript { source } => {
                    self.push_event_log("[logic] Running inline Rhai snippet");
                    let script_effs = self.scripts.eval_snippet(&source);
                    self.apply_script_effects(script_effs);
                }
                LogicEffect::PlayCutscene { sequence } => {
                    self.use_director_camera = true;
                    self.sequence.playing = true;
                    self.sequence.current_time = 0.0;
                    self.push_event_log(format!("[cutscene] Playing '{sequence}' (Director Cam)"));
                    self.status_message = format!("Playing cutscene: {sequence}");
                }
                LogicEffect::SwitchCamera { camera } => {
                    let c = camera.to_ascii_lowercase();
                    if c.contains("player") || c.contains("first") || c.contains("third") {
                        self.use_director_camera = false;
                        if let Some(session) = &mut self.play_session {
                            if c.contains("first") {
                                session.third_person = false;
                            } else if c.contains("third") {
                                session.third_person = true;
                            }
                        }
                    } else {
                        self.use_director_camera = true;
                    }
                    self.push_event_log(format!("[camera] Switched camera to '{camera}'"));
                }
                LogicEffect::MoveNpc { npc, target, speed } => {
                    if let Some(actor_idx) = self.find_actor_index(&npc) {
                        self.active_npc_moves.retain(|m| m.actor_idx != actor_idx);
                        self.active_npc_moves.push(ActiveNpcMove {
                            actor_idx,
                            npc_key: npc.clone(),
                            target: Vec3::from_array(target),
                            speed: speed.max(0.25),
                        });
                        self.push_event_log(format!(
                            "[npc] Moving '{npc}' to ({:.1}, {:.1}, {:.1})",
                            target[0], target[1], target[2]
                        ));
                    }
                }
                LogicEffect::PlayAnimation { actor, clip } => {
                    if let Some(actor_idx) = self.find_actor_index(&actor) {
                        let q = clip.trim().to_ascii_lowercase();
                        let pose = self
                            .pose_library
                            .built_in
                            .iter()
                            .chain(self.pose_library.user_poses.iter())
                            .find(|p| {
                                let name = p.name.to_ascii_lowercase();
                                name == q || name.starts_with(&q) || name.contains(&q)
                            })
                            .cloned();
                        if let Some(pose) = pose {
                            let t = self.sequence.current_time;
                            let interp = self.active_interpolation;
                            if let Some(rig) = self.sequence.actors.get_mut(actor_idx) {
                                pose_library::apply_pose_to_actor(rig, &pose, t, interp);
                                let rig_name = rig.name.clone();
                                self.push_event_log(format!(
                                    "[anim] Applied pose '{}' to {rig_name}",
                                    pose.name
                                ));
                            }
                        }
                    }
                }
                LogicEffect::VarChanged { name, value } => {
                    self.push_event_log(format!("[var] {name} = {}", value.as_text()));
                }
            }
        }
    }

    /// Executes declarative [`BehaviorAction`]s returned by `BehaviorRegistry::dispatch`.
    pub fn apply_behavior_actions(&mut self, actions: Vec<BehaviorAction>) {
        for act in actions {
            match act {
                BehaviorAction::ShowMessage { text, seconds } => {
                    self.push_event_log(format!("[behavior] {text}"));
                    self.status_message = text.clone();
                    self.active_subtitle = Some((text, seconds.max(0.5)));
                }
                BehaviorAction::GiveItem { item, count } => {
                    self.inventory.add_item(item.clone(), count);
                    self.logic_runtime
                        .set_inventory_snapshot(self.inventory.to_count_map());
                    self.push_event_log(format!("[behavior] +{count} {item}"));
                }
                BehaviorAction::RemoveItem { item, count } => {
                    self.inventory.remove(&item, count);
                    self.logic_runtime
                        .set_inventory_snapshot(self.inventory.to_count_map());
                    self.push_event_log(format!("[behavior] -{count} {item}"));
                }
                BehaviorAction::DamagePlayer { amount, cause } => {
                    let lost = self.player_stats.damage(amount);
                    if lost > 0.0 {
                        self.push_event_log(format!(
                            "[damage] -{lost:.1} HP ({cause}) -> {:.1}/{:.1}",
                            self.player_stats.health, self.game_rules.max_health
                        ));
                    }
                }
                BehaviorAction::HealPlayer { amount } => {
                    let gained = self.player_stats.heal(amount, &self.game_rules);
                    if gained > 0.0 {
                        self.push_event_log(format!("[heal] +{gained:.1} HP"));
                    }
                }
                BehaviorAction::SetFlag { key, value } => {
                    self.logic_runtime
                        .vars
                        .insert(key.clone(), Value::Text(value.clone()));
                    self.push_event_log(format!("[flag] {key} = {value}"));
                }
                BehaviorAction::PlaceBlock { pos, state } => {
                    let spec = BlockStateSpec::parse(&state)
                        .unwrap_or_else(|_| BlockStateSpec::new(&state));
                    let full = spec.to_state_string();
                    self.pending_commands.push(StudioCommand::VoxelApply {
                        cells: vec![IVec3::from_array(pos)],
                        block_id: spec.id,
                        state: full.clone(),
                        label: format!("Behavior Place {full}"),
                    });
                }
                BehaviorAction::SetTimeOfDay { time } => {
                    self.time_of_day = time.clamp(0.0, 1.0);
                }
                BehaviorAction::PlaySound { sound } => {
                    self.push_event_log(format!("[sound] {sound}"));
                }
                BehaviorAction::RunRhaiHook { hook } => {
                    let effs = self.scripts.call_hook(&hook);
                    self.apply_script_effects(effs);
                }
            }
        }
    }

    /// Detects the closest NPC actor within `3.0` blocks that the player is facing (`dot >= 0.35`).
    fn find_faced_npc(&self, eye: Vec3, look_dir: Vec3) -> Option<(usize, String)> {
        let t = self.sequence.current_time;
        let mut best: Option<(f32, usize, String)> = None;
        for (idx, actor) in self.sequence.actors.iter().enumerate() {
            let chest = actor.root_position.sample(t, Vec3::ZERO) + Vec3::new(0.0, 1.1, 0.0);
            let delta = chest - eye;
            let dist = delta.length();
            if !(0.05..=3.2).contains(&dist) {
                continue;
            }
            let facing_dot = (delta / dist).dot(look_dir);
            if facing_dot >= 0.35 && best.as_ref().is_none_or(|(d, _, _)| dist < *d) {
                best = Some((dist, idx, actor.name.clone()));
            }
        }
        best.map(|(_, idx, name)| (idx, name))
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
        let mut remaining = Vec::with_capacity(self.active_npc_moves.len());
        for mv in std::mem::take(&mut self.active_npc_moves) {
            if let Some(rig) = self.sequence.actors.get_mut(mv.actor_idx) {
                let cur = rig.root_position.sample(t, Vec3::ZERO);
                let delta = mv.target - cur;
                let dist = delta.length();
                let step = mv.speed * dt;
                let (next_pos, done) = if dist <= step + 1e-3 {
                    (mv.target, true)
                } else {
                    (cur + (delta / dist) * step, false)
                };
                rig.root_position
                    .set_key(t, next_pos, Interpolation::Linear);
                self.logic_runtime
                    .set_npc_position(mv.npc_key.clone(), next_pos.to_array());
                if !done {
                    remaining.push(mv);
                }
            }
        }
        self.active_npc_moves = remaining;
    }

    /// Steps Play-in-Editor physics (`studio_gameplay::PlayerController`), voxel raycast
    /// break/place/NPC interact, `PlayerStats`, daylight cycle, `BehaviorRegistry`,
    /// `GraphRuntime`, Flashback recording, and Rhai `on_update`.
    pub fn step_play_mode(&mut self, dt: f64, world: &dyn VoxelQuery) {
        let dt_f32 = (dt as f32).clamp(0.0001, 0.1);
        let input = std::mem::take(&mut self.pending_player_input);
        let want_break = std::mem::take(&mut self.pending_play_break);
        let want_place = std::mem::take(&mut self.pending_play_place);
        let want_interact = std::mem::take(&mut self.pending_play_interact);

        let paused_controls =
            self.has_open_dialogue() || self.inventory_open || self.use_director_camera;

        let mut physics_events: Vec<GameEvent> = Vec::new();
        let mut trigger_fired: Option<String> = None;
        let mut run_behavior_tick = false;
        let mut sprinting = false;
        let mut head_submerged = false;
        let mut eye_and_look: Option<(Vec3, Vec3)> = None;
        let mut player_aabb: Option<(Vec3, Vec3)> = None;

        if let Some(session) = &mut self.play_session {
            if !paused_controls {
                physics_events = session.step(dt_f32, input, &self.game_rules, world);
            }
            sprinting = session.controller.sprinting;
            head_submerged = session.controller.head_in_fluid == Fluid::Water;
            let eye = session.eye_position();
            let look = session.look_direction();
            eye_and_look = Some((eye, look));
            player_aabb = Some(session.controller.aabb());

            // Live block raycast within rules.reach
            session.hovered_block = voxel_raycast(eye, look, self.game_rules.reach, world);

            let chest = session.player_pos() + Vec3::new(0.0, 0.9, 0.0);
            let inside = self.sequence.trigger.contains(chest);
            if inside && !session.trigger_was_inside {
                trigger_fired = Some(self.sequence.trigger.name.clone());
            }
            session.trigger_was_inside = inside;

            // 2 Hz periodic tick for behaviors (e.g. lava_hurts)
            session.tick_event_accum += dt_f32;
            if session.tick_event_accum >= 0.5 {
                session.tick_event_accum -= 0.5;
                run_behavior_tick = true;
            }
        }

        if self.play_session.is_none() {
            return;
        }

        // Update nearby faced NPC for interaction prompt
        let faced_npc = eye_and_look.and_then(|(eye, look)| self.find_faced_npc(eye, look));
        if let Some(session) = &mut self.play_session {
            session.nearby_npc = faced_npc.clone();
        }

        // 1. Apply physics events (FallDamage) -> PlayerStats + BehaviorRegistry
        for ev in physics_events {
            if let GameEvent::FallDamage { distance, damage } = &ev {
                let lost = self.player_stats.damage(*damage);
                self.push_event_log(format!(
                    "[fall] Fell {:.1}m -> -{:.1} HP ({:.1}/{:.1})",
                    distance, lost, self.player_stats.health, self.game_rules.max_health
                ));
            }
            self.dispatch_game_event(ev);
        }

        // 2. Player stats tick (hunger, regen, starvation, underwater air/drowning)
        let drown_dmg = self.player_stats.tick_with_submerged(
            dt_f32,
            &self.game_rules,
            sprinting,
            head_submerged,
        );
        if drown_dmg > 0.0 {
            self.dispatch_game_event(GameEvent::Damage {
                amount: drown_dmg,
                cause: "drowning".to_string(),
            });
        }

        if run_behavior_tick {
            self.dispatch_game_event(GameEvent::Tick { dt: 0.5 });
        }

        // 3. Daylight cycle driven by GameRules
        if self.game_rules.daylight_cycle && self.game_rules.day_length_seconds > 0.0 {
            self.time_of_day =
                (self.time_of_day + dt_f32 / self.game_rules.day_length_seconds).rem_euclid(1.0);
        }

        // 4. Play Mode interactions (Break / Place / Eat / NPC Interact)
        if !paused_controls {
            if want_interact {
                if let Some((_, npc_name)) = &faced_npc {
                    self.interact_with_npc(npc_name);
                } else {
                    self.inventory_open = !self.inventory_open;
                }
            }

            if want_break
                && self.game_rules.can_break
                && let Some(hit) = self.play_session.as_ref().and_then(|s| s.hovered_block)
            {
                self.pending_commands.push(StudioCommand::VoxelApply {
                    cells: vec![hit.cell],
                    block_id: "minecraft:air".to_string(),
                    state: "minecraft:air".to_string(),
                    label: "Play Break".to_string(),
                });
            }

            if want_place {
                if let Some((_, npc_name)) = &faced_npc {
                    self.interact_with_npc(npc_name);
                } else if let Some(held) = self.inventory.selected_item().cloned() {
                    // Edible items (e.g. bread) restore hunger on right-click
                    if held.id == "minecraft:bread" {
                        self.player_stats.eat(5.0, 6.0, &self.game_rules);
                        if let Some(slot) = self.inventory.selected_item_mut() {
                            slot.count = slot.count.saturating_sub(1);
                            if slot.count == 0 {
                                let idx = self.inventory.selected_hotbar;
                                self.inventory.slots[idx] = None;
                            }
                        }
                        self.logic_runtime
                            .set_inventory_snapshot(self.inventory.to_count_map());
                        self.push_event_log("[item] Ate Bread (+5 hunger)");
                        self.dispatch_game_event(GameEvent::ItemUsed {
                            item: held.id.clone(),
                        });
                        self.fire_logic_event(LogicEvent::ItemUsed { item: held.id });
                    } else if self.game_rules.can_place
                        && let Some(hit) = self.play_session.as_ref().and_then(|s| s.hovered_block)
                    {
                        let place_cell = hit.place_cell();
                        let overlaps_player = player_aabb.is_some_and(|(pmin, pmax)| {
                            let bmin = place_cell.as_vec3();
                            let bmax = bmin + Vec3::ONE;
                            pmin.x < bmax.x
                                && pmax.x > bmin.x
                                && pmin.y < bmax.y
                                && pmax.y > bmin.y
                                && pmin.z < bmax.z
                                && pmax.z > bmin.z
                        });
                        if !overlaps_player {
                            let state_str = held.state.clone().unwrap_or_else(|| held.id.clone());
                            let spec = BlockStateSpec::parse(&state_str)
                                .unwrap_or_else(|_| BlockStateSpec::new(&held.id));
                            let full_state = spec.to_state_string();
                            self.pending_commands.push(StudioCommand::VoxelApply {
                                cells: vec![place_cell],
                                block_id: spec.id,
                                state: full_state,
                                label: format!("Play Place {}", held.display_name()),
                            });
                            // Consume 1 block in Survival (infinite in Creative)
                            if !self.game_rules.instant_break && !self.game_rules.fly_allowed {
                                let idx = self.inventory.selected_hotbar;
                                if let Some(slot) = self.inventory.slots[idx].as_mut() {
                                    slot.count = slot.count.saturating_sub(1);
                                    if slot.count == 0 {
                                        self.inventory.slots[idx] = None;
                                    }
                                }
                                self.logic_runtime
                                    .set_inventory_snapshot(self.inventory.to_count_map());
                            }
                            self.dispatch_game_event(GameEvent::ItemUsed {
                                item: held.id.clone(),
                            });
                            self.fire_logic_event(LogicEvent::ItemUsed { item: held.id });
                        }
                    }
                }
            }
        }

        // 5. Trigger zone entry -> Logic graph + Behaviors + Rhai script
        if let Some(zone) = trigger_fired {
            self.push_event_log(format!("[zone] Entered '{zone}'"));
            let graph_handles_zone = self.logic_graph.nodes.iter().any(|n| {
                matches!(&n.kind, NodeKind::OnTriggerEnter { zone: z } if z.is_empty() || z == &zone)
            });
            self.fire_logic_event(LogicEvent::TriggerEnter {
                zone: zone.clone(),
                entity: "player".to_string(),
            });
            self.dispatch_game_event(GameEvent::EnterZone { zone: zone.clone() });
            let eff = self.scripts.call_on_trigger_enter(&zone);
            // If the visual logic graph handles this zone (or already opened a dialogue),
            // suppress legacy Rhai linear ShowDialogue so it does not collide with the graph.
            let suppress_legacy_dlg = graph_handles_zone || self.active_logic_dialogue.is_some();
            let filtered: Vec<ScriptEffect> = eff
                .into_iter()
                .filter(|e| !(suppress_legacy_dlg && matches!(e, ScriptEffect::ShowDialogue(_))))
                .collect();
            self.apply_script_effects(filtered);
        }

        // 6. Tick Logic Graph runtime (timers, waits, moves, highlight trail)
        let inv_snap = self.inventory.clone();
        let tick_effs = self
            .logic_runtime
            .tick_with_inventory(dt_f32, &|item, count| inv_snap.has_item(item, count));
        self.apply_logic_effects(tick_effs);

        // 7. Smooth NPC movement & subtitle timers
        self.tick_npc_moves_and_subtitles(dt_f32);

        // 8. Rhai per-frame hook
        let upd = self.scripts.call_on_update(dt);
        self.apply_script_effects(upd);
    }

    /// Converts the last recorded Flashback clip into an editable keyframed Actor on the Timeline.
    pub fn bake_flashback_clip_to_timeline(&mut self) {
        let Some(clip) = self.last_flashback_clip.clone() else {
            return;
        };
        if clip.samples.is_empty() {
            return;
        }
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

    pub(crate) fn apply_script_effects(&mut self, effects: Vec<ScriptEffect>) {
        let t = self.sequence.current_time;
        for eff in effects {
            match eff {
                ScriptEffect::Log(msg) => {
                    self.push_event_log(format!("[rhai] {msg}"));
                    self.status_message = msg;
                }
                ScriptEffect::SetTimeOfDay(val) => {
                    self.time_of_day = val;
                }
                ScriptEffect::PlayCutscene => {
                    self.use_director_camera = true;
                    self.sequence.playing = true;
                }
                ScriptEffect::StopCutscene => {
                    self.use_director_camera = false;
                }
                ScriptEffect::ShowDialogue(node) => {
                    self.active_dialogue_node = Some(node);
                }
                ScriptEffect::SetActorPos { actor, x, y, z } => {
                    if let Some(rig) = self.sequence.actors.get_mut(actor) {
                        rig.root_position
                            .set_key(t, Vec3::new(x, y, z), Interpolation::Linear);
                    }
                }
                ScriptEffect::SetActorYaw { actor, yaw_deg } => {
                    if let Some(rig) = self.sequence.actors.get_mut(actor) {
                        let mut rot = rig.bone_rotation_at(BoneId::Root, t);
                        rot.y = yaw_deg;
                        rig.set_bone_rotation(BoneId::Root, t, rot, Interpolation::Linear);
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut enter_play_mode = false;
        let mut exit_play_mode = false;
        let mut toggle_play_view = false;
        let mut set_play_first_person = false;
        let mut switch_ws: Option<Workspace> = None;
        let mut toggle_fp = false;
        let mut dialogue_choice: Option<usize> = None;
        let mut dismiss_dialogue = false;
        let mut toggle_inventory = false;

        let dialogue_open = self.has_open_dialogue();
        let inv_open = self.inventory_open;
        let in_play = self.play_session.is_some();

        ctx.input(|i| {
            // Ctrl+1..4 switches workspaces globally
            if i.modifiers.ctrl && !i.modifiers.alt {
                if i.key_pressed(Key::Num1) {
                    switch_ws = Some(Workspace::Build);
                } else if i.key_pressed(Key::Num2) {
                    switch_ws = Some(Workspace::Animate);
                } else if i.key_pressed(Key::Num3) {
                    switch_ws = Some(Workspace::Logic);
                } else if i.key_pressed(Key::Num4) {
                    switch_ws = Some(Workspace::Playtest);
                }
            }

            // 1. While Dialogue is open, 1-9 select dialogue choices (never hotbar!), Esc dismisses.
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
                        && self
                            .active_logic_dialogue
                            .as_ref()
                            .is_some_and(|v| v.choices.is_empty())
                    {
                        dialogue_choice = Some(0);
                    }
                }
                return;
            }

            // 2. While Play Mode Inventory modal is open, E or Esc closes it; pause look/WASD.
            if in_play && inv_open {
                if i.key_pressed(Key::Escape) || i.key_pressed(Key::E) || i.key_pressed(Key::I) {
                    toggle_inventory = true;
                }
                return;
            }

            // 3. Play Mode controls (F5 toggles 1st/3rd view like Minecraft, F first-person, E inv/interact, Esc exits)
            if in_play {
                if i.key_pressed(Key::Escape) {
                    exit_play_mode = true;
                    return;
                }
                if i.key_pressed(Key::F5) || i.key_pressed(Key::C) {
                    toggle_play_view = true;
                } else if i.key_pressed(Key::F) {
                    set_play_first_person = true;
                }
                if i.key_pressed(Key::E) {
                    self.pending_play_interact = true;
                } else if i.key_pressed(Key::I) {
                    toggle_inventory = true;
                }

                // Hotbar keys 1-9 select Play Mode inventory hotbar
                if !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command {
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
                            self.inventory.select_hotbar(slot_idx);
                        }
                    }
                }

                let mut fwd = 0.0f32;
                let mut strafe = 0.0f32;
                if i.key_down(Key::W) {
                    fwd += 1.0;
                }
                if i.key_down(Key::S) {
                    fwd -= 1.0;
                }
                if i.key_down(Key::D) {
                    strafe += 1.0;
                }
                if i.key_down(Key::A) {
                    strafe -= 1.0;
                }
                self.pending_player_input.forward = fwd;
                self.pending_player_input.strafe = strafe;
                self.pending_player_input.jump = i.key_down(Key::Space);
                self.pending_player_input.sprint = i.modifiers.shift;
                self.pending_player_input.sneak = i.modifiers.ctrl;
                self.pending_player_input.fly_toggle = i.key_pressed(Key::V);
                return;
            }

            // 4. Editor Mode shortcuts
            if i.key_pressed(Key::F5) {
                enter_play_mode = true;
            }
            if i.key_pressed(Key::Escape) {
                if self.first_person_camera {
                    toggle_fp = true;
                } else if self.voxel.box_anchor.is_some() {
                    self.voxel.box_anchor = None;
                    self.status_message = "Box Fill cancelled".to_string();
                } else if self.voxel.enabled && self.workspace != Workspace::Build {
                    self.voxel.enabled = false;
                    self.status_message = "Block Editor disabled".to_string();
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

            // First-person toggle (F) and WASD fly while active
            if !i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(Key::F) {
                toggle_fp = true;
            }
            if self.first_person_camera {
                let speed = if i.modifiers.shift { 0.24 } else { 0.12 };
                let mut fwd = 0.0f32;
                let mut right = 0.0f32;
                let mut up = 0.0f32;
                if i.key_down(Key::W) {
                    fwd += speed;
                }
                if i.key_down(Key::S) {
                    fwd -= speed;
                }
                if i.key_down(Key::D) {
                    right += speed;
                }
                if i.key_down(Key::A) {
                    right -= speed;
                }
                if i.key_down(Key::Space) {
                    up += speed;
                }
                if i.key_down(Key::Q) {
                    up -= speed;
                }
                if fwd != 0.0 || right != 0.0 || up != 0.0 {
                    self.editor_camera.first_person_move(fwd, right, up);
                }
                return;
            }

            // Voxel Block Editor shortcuts (B toggle, Alt+1..6 tools, Ctrl+Z/Y undo/redo, [ ] radius)
            if i.key_pressed(Key::B) {
                self.voxel.enabled = !self.voxel.enabled;
                self.voxel.box_anchor = None;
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
                    self.pending_commands.push(StudioCommand::VoxelRedo);
                } else {
                    self.pending_commands.push(StudioCommand::VoxelUndo);
                }
            } else if i.modifiers.ctrl && i.key_pressed(Key::Y) {
                self.pending_commands.push(StudioCommand::VoxelRedo);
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

            if i.key_pressed(Key::Space) {
                self.sequence.playing = !self.sequence.playing;
            }
            if i.key_pressed(Key::G) || i.key_pressed(Key::W) {
                self.gizmo_mode = GizmoMode::Translate;
                self.status_message = "3D Gizmo: Move (Translate)".to_string();
            }
            if i.key_pressed(Key::R) || i.key_pressed(Key::E) {
                self.gizmo_mode = GizmoMode::Rotate;
                self.status_message = "3D Gizmo: Rotate".to_string();
            }
            if i.key_pressed(Key::Tab) {
                self.use_director_camera = !self.use_director_camera;
            }
            if i.key_pressed(Key::I) {
                let t = self.sequence.current_time;
                let interp = self.active_interpolation;
                match self.selection {
                    Selection::DirectorCamera => {
                        let pose = self.sequence.camera.sample(t);
                        self.sequence.camera.set_key(t, pose, interp);
                        self.status_message = format!("Keyframe inserted: Director Camera @ {t:.2}s");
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
            self.active_logic_dialogue = None;
            self.active_dialogue_node = None;
        } else if let Some(choice_idx) = dialogue_choice {
            if let Some(view) = &self.active_logic_dialogue {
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

        if toggle_inventory {
            self.inventory_open = !self.inventory_open;
        }
        if let Some(ws) = switch_ws {
            self.forced_workspace = None;
            self.set_workspace(ws);
        }
        if toggle_fp {
            self.toggle_first_person_camera();
        }
        if let Some(session) = &mut self.play_session {
            if toggle_play_view {
                session.third_person = !session.third_person;
                self.status_message = if session.third_person {
                    "Play Camera: Third-Person (F5)".to_string()
                } else {
                    "Play Camera: First-Person (F5)".to_string()
                };
            } else if set_play_first_person {
                session.third_person = false;
                self.status_message = "Play Camera: First-Person (F)".to_string();
            }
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
        if !self.narrative_mode || self.play_session.is_some() {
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
                self.use_director_camera = true;
                self.sequence.playing = true;
                self.status_message = "Narrative action: Director Cam active".to_string();
            }
            "set_sunset" => {
                self.time_of_day = 0.51;
                self.status_message = "Narrative action: Sunset".to_string();
            }
            "set_day" => {
                self.time_of_day = 0.18;
                self.status_message = "Narrative action: Morning".to_string();
            }
            _ => {}
        }
    }

    pub fn draw_ui(&mut self, ui: &mut egui::Ui, viewport_tex: egui::TextureId) {
        if !self.theme_applied {
            theme::apply_theme(ui.ctx());
            self.theme_applied = true;
        }
        if let Some(ws) = self.forced_workspace
            && ws != self.workspace
        {
            self.set_workspace(ws);
        }

        self.handle_shortcuts(ui.ctx());
        self.tick_narrative();

        toolbar::draw_top_bar(self, ui);
        toolbar::draw_status_bar(self, ui);

        let dock_style = theme::dock_style(ui.style().as_ref());
        let mut dock_state = std::mem::replace(&mut self.dock_state, DockState::new(vec![]));
        let mut viewer = StudioTabViewer {
            state: self,
            viewport_tex,
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                DockArea::new(&mut dock_state)
                    .style(dock_style)
                    .show_inside(ui, &mut viewer);
            });
        self.dock_state = dock_state;
    }
}

struct StudioTabViewer<'a> {
    state: &'a mut StudioState,
    viewport_tex: egui::TextureId,
}

impl TabViewer for StudioTabViewer<'_> {
    type Tab = StudioTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::unique(*tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            StudioTab::Viewport => "Viewport 3D".into(),
            StudioTab::Outliner => "Outliner".into(),
            StudioTab::BlockPalette => "Block Catalog".into(),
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
            StudioTab::SceneManager => "Scenes & Worlds".into(),
            StudioTab::NodeGraph => "Node Graph".into(),
            StudioTab::GameRules => "Game Rules".into(),
            StudioTab::Behaviors => "Behaviors".into(),
            StudioTab::PoseLibrary => "Pose Library".into(),
            StudioTab::LiveVariables => "Live Variables".into(),
            StudioTab::CameraInspector => "Camera".into(),
        }
    }

    fn is_closeable(&self, tab: &Self::Tab) -> bool {
        !matches!(tab, StudioTab::Viewport)
    }

    fn scroll_bars(&self, tab: &Self::Tab) -> [bool; 2] {
        match tab {
            StudioTab::Viewport
            | StudioTab::Timeline
            | StudioTab::GraphEditor
            | StudioTab::NodeGraph
            | StudioTab::BlockPalette
            | StudioTab::Outliner
            | StudioTab::Inspector
            | StudioTab::PoseLibrary
            | StudioTab::CameraInspector
            | StudioTab::Scripting
            | StudioTab::SceneManager
            | StudioTab::GameRules
            | StudioTab::Behaviors
            | StudioTab::LiveVariables => [false, false],
        }
    }

    fn tab_style_override(&self, tab: &Self::Tab, global_style: &TabStyle) -> Option<TabStyle> {
        if matches!(tab, StudioTab::Viewport | StudioTab::NodeGraph) {
            let mut s = global_style.clone();
            s.tab_body.inner_margin = Margin::ZERO;
            Some(s)
        } else {
            None
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            StudioTab::Viewport => viewport::draw_viewport(self.state, ui, self.viewport_tex),
            StudioTab::Outliner => outliner::draw_outliner(self.state, ui),
            StudioTab::BlockPalette => block_palette::draw_block_palette(self.state, ui),
            StudioTab::Inspector => inspector::draw_inspector(self.state, ui),
            StudioTab::Timeline => dope_sheet::draw_dope_sheet(self.state, ui),
            StudioTab::GraphEditor => graph_editor::draw_graph_editor(self.state, ui),
            StudioTab::Scripting => scripting_panel::draw_scripting(self.state, ui),
            StudioTab::SceneManager => placeholders::draw_scene_manager(self.state, ui),
            StudioTab::NodeGraph => placeholders::draw_node_graph(self.state, ui),
            StudioTab::GameRules => placeholders::draw_game_rules(self.state, ui),
            StudioTab::Behaviors => placeholders::draw_behaviors(self.state, ui),
            StudioTab::PoseLibrary => pose_library::draw_pose_library(self.state, ui),
            StudioTab::LiveVariables => placeholders::draw_live_variables(self.state, ui),
            StudioTab::CameraInspector => camera_inspector::draw_camera_inspector(self.state, ui),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play_mode::FlatFloorVoxelQuery;
    use dope_sheet::{
        copy_selected_keys, delete_selected_keys, paste_keys_at_frame, retime_selected_keys,
    };
    use pose_library::{apply_pose_to_actor, default_builtin_poses};
    use std::collections::BTreeSet;
    use studio_gameplay::{BehaviorDef, GameEventKind};
    use studio_world::{SceneDescriptor, SceneKind, WorldPreset};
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

        // Wrap backwards from 0 -> 8
        state.select_hotbar_slot(0);
        state.cycle_hotbar_slot(-1);
        assert_eq!(state.selected_hotbar, 8);
        assert_eq!(state.voxel.active_block_id, "minecraft:deepslate_bricks");

        // Wrap forwards from 8 -> 0
        state.cycle_hotbar_slot(1);
        assert_eq!(state.selected_hotbar, 0);

        // Drag-drop assignment to active slot updates active_block_id
        state.assign_hotbar_slot(0, BlockStateSpec::new("minecraft:diamond_block"));
        assert_eq!(state.voxel.active_block_id, "minecraft:diamond_block");
    }

    #[test]
    fn hotbar_block_state_spec_placement_command_preserves_properties() {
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
            block: IVec3::new(0, 3, -4),
            normal: IVec3::NEG_Y,
            adjacent: IVec3::new(0, 2, -4),
        };
        state.voxel.tool = VoxelEditTool::Place;
        state.apply_voxel_tool_at_hit(hit, false, false);

        let cmds = state.take_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            StudioCommand::VoxelApply {
                cells,
                block_id,
                state: st,
                ..
            } => {
                assert_eq!(cells, &[IVec3::new(0, 2, -4)]);
                assert_eq!(block_id, "minecraft:lantern");
                assert_eq!(st, "minecraft:lantern[hanging=true,waterlogged=false]");
            }
            other => panic!("expected VoxelApply, got {other:?}"),
        }

        // Break emits air cleanly
        state.voxel.tool = VoxelEditTool::Break;
        state.apply_voxel_tool_at_hit(hit, false, false);
        let break_cmds = state.take_commands();
        assert!(matches!(
            &break_cmds[0],
            StudioCommand::VoxelApply { cells, state: st, .. }
                if cells == &[IVec3::new(0, 3, -4)] && st == "minecraft:air"
        ));
    }

    #[test]
    fn play_mode_controller_mock_voxel_query_fall_damage_and_raycast() {
        let mut state = StudioState::default();
        state.world_spawn = Vec3::new(5.5, 8.0, 5.5);
        state.enter_play_mode();
        state.play_session.as_mut().unwrap().controller.on_ground = false;

        let world = FlatFloorVoxelQuery { floor_y: -1 };
        let initial_hp = state.player_stats.health;
        for _ in 0..90 {
            state.step_play_mode(1.0 / 60.0, &world);
        }

        let pos = state.play_session.as_ref().unwrap().player_pos();
        assert!(pos.y.abs() < 1e-2, "player should land on y=0 floor, got {pos:?}");
        assert!(
            state.player_stats.health < initial_hp,
            "8-block fall should apply fall damage: {} vs {initial_hp}",
            state.player_stats.health
        );

        // Aim downward at floor (pitch = +60 deg looks down) and break + place within reach
        {
            let session = state.play_session.as_mut().unwrap();
            session.yaw_deg = 0.0;
            session.pitch_deg = 60.0;
        }
        state.step_play_mode(1.0 / 60.0, &world);
        assert!(
            state.play_session.as_ref().unwrap().hovered_block.is_some(),
            "looking down at floor should find a raycast target within reach"
        );

        state.pending_play_break = true;
        state.step_play_mode(1.0 / 60.0, &world);
        let cmds = state.take_commands();
        assert!(
            cmds.iter().any(|c| matches!(c, StudioCommand::VoxelApply { state, .. } if state == "minecraft:air")),
            "left-click in Play Mode should emit air VoxelApply"
        );

        // Disable can_break -> should emit no break command
        state.game_rules.can_break = false;
        state.pending_play_break = true;
        state.step_play_mode(1.0 / 60.0, &world);
        assert!(state.take_commands().is_empty());
    }

    #[test]
    fn logic_effects_give_item_and_dialogue_choice_flow() {
        let mut state = StudioState::default();
        state.enter_play_mode();
        let before_lanterns = state.inventory.count("minecraft:lantern");

        // Interact with Guardian using short alias "guardian" (should match NPC_Guardian_02 in demo_graph)
        state.interact_with_npc("guardian");
        let dlg = state
            .active_logic_dialogue
            .as_ref()
            .expect("Guardian dialogue should be open");
        assert_eq!(dlg.speaker, "Guardian");
        assert_eq!(dlg.choices.len(), 3);

        // Pick choice 1 ("Give me a quest") -> sets quest_state=Active, gives 1 lantern, plays cutscene
        state.choose_logic_dialogue(1);
        assert!(state.active_logic_dialogue.is_none());
        assert_eq!(
            state.logic_runtime.vars.get("quest_state"),
            Some(&Value::Text("Active".to_string()))
        );
        assert_eq!(
            state.inventory.count("minecraft:lantern"),
            before_lanterns + 1,
            "GiveItem effect should add 1 lantern to inventory"
        );
        assert!(state.use_director_camera);
        assert!(state.sequence.playing);

        // Verify PlaceBlock, SetTimeOfDay, RunRhaiScript, and PlayAnimation effects
        state.apply_logic_effects(vec![
            LogicEffect::SetTimeOfDay { time: 0.72 },
            LogicEffect::PlaceBlock {
                pos: [2, 1, 2],
                state: "minecraft:lantern[hanging=true]".into(),
            },
            LogicEffect::RunRhaiScript {
                source: r#"set_var("from_logic", "yes");"#.into(),
            },
            LogicEffect::PlayAnimation {
                actor: "guardian".into(),
                clip: "wave".into(),
            },
            LogicEffect::ShowSubtitle {
                text: "Quest started".into(),
                seconds: 2.5,
            },
        ]);
        assert!((state.time_of_day - 0.72).abs() < 1e-4);
        assert_eq!(
            state.scripts.vars_snapshot().get("from_logic").map(String::as_str),
            Some("yes")
        );
        assert!(state.active_subtitle.is_some());
        let cmds = state.take_commands();
        assert!(cmds.iter().any(|c| matches!(
            c,
            StudioCommand::VoxelApply { cells, state, .. }
                if cells == &[IVec3::new(2, 1, 2)] && state == "minecraft:lantern[hanging=true]"
        )));
    }

    #[test]
    fn extensions_save_load_roundtrip_all_six_keys() {
        let mut state = StudioState::default();
        // 1. Pose library + 2. Markers
        let pose = PoseLibrary::capture_from_actor("Heroic".into(), &state.sequence.actors[0], 0.5);
        state.pose_library.user_poses.push(pose);
        state.sequence.current_time = 2.0;
        state.add_marker_at_playhead();

        // 3. Scenes
        let params = WorldGenParams {
            seed: 777,
            preset: WorldPreset::DesertRuins,
            radius_chunks: 2,
            sea_level: 60,
        };
        let scene_idx = state
            .scene_manager
            .add_scene(SceneDescriptor::new("Desert Set", SceneKind::Procedural(params)));
        state.scene_manager.select(scene_idx);

        // 4. Logic Graph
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

        // 5. GameRules
        state.game_rules.gravity = 16.5;
        state.game_rules.fly_allowed = true;
        state.game_rules.reach = 7.0;

        // 6. Behaviors
        state.behaviors.add(BehaviorDef {
            id: "test_custom_rule".into(),
            description: "Roundtrip test".into(),
            trigger: GameEventKind::ItemUsed,
            conditions: Vec::new(),
            actions: vec![BehaviorAction::HealPlayer { amount: 4.0 }],
            rhai_hook: None,
            enabled: true,
        });

        state.sync_extensions_to_sequence();
        let json = serde_json::to_string(&state.sequence).expect("serialize sequence with extensions");
        let loaded_seq: Sequence = serde_json::from_str(&json).expect("deserialize sequence");

        let mut restored = StudioState::default();
        restored.sequence = loaded_seq;
        restored.sync_extensions_from_sequence();

        assert_eq!(restored.pose_library.user_poses.len(), 1);
        assert_eq!(restored.pose_library.user_poses[0].name, "Heroic");
        assert_eq!(restored.markers.len(), 1);
        assert_eq!(restored.scene_manager.active, scene_idx);
        assert_eq!(restored.scene_manager.scenes[scene_idx].name, "Desert Set");
        assert!(restored.logic_graph.node(extra_node).is_some());
        assert_eq!(
            restored.logic_graph.variables.get("chapter"),
            Some(&Value::Number(2.0))
        );
        assert!((restored.game_rules.gravity - 16.5).abs() < 1e-4);
        assert!(restored.game_rules.fly_allowed);
        assert!((restored.game_rules.reach - 7.0).abs() < 1e-4);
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
    fn workspace_switching_remembers_dock_state() {
        let mut state = StudioState::default();
        assert_eq!(state.workspace, Workspace::Build);
        assert!(state.voxel.enabled);

        state.set_workspace(Workspace::Animate);
        assert_eq!(state.workspace, Workspace::Animate);
        assert!(!state.voxel.enabled);

        state.set_workspace(Workspace::Logic);
        assert_eq!(state.workspace, Workspace::Logic);

        state.set_workspace(Workspace::Playtest);
        assert_eq!(state.workspace, Workspace::Playtest);

        state.set_workspace(Workspace::Build);
        assert_eq!(state.workspace, Workspace::Build);
        assert!(state.voxel.enabled);
    }
}
