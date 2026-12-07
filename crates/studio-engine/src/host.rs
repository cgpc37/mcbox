//! Unified Horizon-Native `StudioHost` implementation for MC Rust Studio V4/V5 (`studio-engine`).
//!
//! Runs the real `horizon-client` Minecraft 26.3 engine in-process inside an `egui_dock 0.23`
//! Multi-Viewport IDE sharing a single `winit 0.30.13` window and `wgpu 30.0.1` `Device`/`Queue`
//! with zero CPU frame copies, live 3D animated actors, dynamic colored lights, right-click
//! scene insertion, live narrative triggers/dialogues, and the infinite **Minecraft Surfer** runner.

use crate::audio_engine::{MusicMode, StudioAudioEngine, StudioSfx};
use crate::block_catalog_bridge::{bake_block_icons, build_block_catalog};
use crate::ffmpeg_export::{
    ExportJob, ExportStatus, VideoExportConfig, encode_mp4_for_job,
};
use crate::hooks::{StudioEventQueue, StudioHooks, drain_events};
use crate::overlay_geometry::{
    pack_rgba8, push_agent_health_bar, push_camera_frustum, push_camera_path, push_dashed_line,
    push_doom_pickup, push_doom_projectile, push_dynamic_light_bulb, push_entity_box_uv,
    push_fishing_rod_and_line, push_line, push_named_camera_gizmos, push_onion_skin_ghost,
    push_particle_emitter_quads, push_physics_block, push_portal_gizmo, push_ragdoll_body,
    push_rpg_agent_and_health_bar, push_scene_light_gizmos, push_seated_fishing_angler,
    push_skeleton_gizmos, push_spawn_point_gizmo, push_spawner_gizmo, push_spinning_golden_coin,
    push_stylized_timeline_actor, push_trigger_box_gizmo, push_trigger_zone_gizmo,
    push_volumetric_spot_cone, push_voxel_fish, push_wire_box, push_wooden_fishing_boat,
    push_world_grid,
};
use crate::postfx_pass::{PostFxGpuParams, PostFxPool};
use crate::standalone_export::{export_standalone_bundle, export_world_standalone_bundle};
use crate::world_project::{load_world_studio_project, save_world_studio_project};
use glam::{DVec3, IVec3, Vec3};
use horizon_client::studio_host::{
    StudioCameraOverride, StudioFrameInject, StudioGameBridge, StudioHost, StudioWorldProjectInfo,
    StudioWorldProjectRequest, StudioWorldTemplate,
};
use horizon_client_render::dynamic_light;
use horizon_client_render::render_views::WorldView;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use studio_cinematics::{
    AspectRatioGuide, LightKind, PostFxPreset, PostFxStack, PostFxTransition, TimeOfDayTransition,
};
use studio_editor::gizmo::GizmoMode;
use studio_editor::play_session::PLAY_SUMMON_TAG;
use studio_editor::runtime_bridge;
use studio_editor::showcase_experiences::{
    build_animation_sandbox_experience, build_doomcraft_fps_experience, build_emerald_vale_blocks,
    build_emerald_vale_rpg_experience, build_narrative_adventure_experience,
    build_riverfront_fishing_experience, build_sidescroller_2d_experience,
    build_subway_surfer_experience,
};
use studio_editor::ui::{
    LiveEntityEntry, PRIMARY_VIEWPORT_ID, Selection, StudioCommand, StudioRuntimeMode,
    StudioShowcaseKind, StudioState, StudioTab, ViewportCameraBinding, ViewportId,
    ViewportLayoutPreset, ViewportSlot, Workspace, apply_theme,
};
use studio_editor::voxel_edit::{
    ExtrudeMode, VoxelDelta, VoxelEditTool, VoxelHit, VoxelTransaction, compute_coplanar_region,
    compute_extrude_cells, compute_wall_line_cells, expand_with_mirror,
};
use studio_gameplay::{
    CameraOverrideMode, DoomEnemyKind, DoomFpsEngine, DoomInput, DoomPhase, DoomProjectileKind,
    DoomWeaponKind, FishSpecies, FishingEngine, FishingInput, FishingPhase, GameDataSubTab,
    HudOverrideMode, InteractKey, InteractionKind, LaneRunnerConfig, PlayGamemode,
    PlayerControllerMode, RpgCommand, SideScrollerEngine, SideScrollerInput, SideScrollerPhase,
    SurferEngine, SurferInput, SurferObstacleKind, SurferPhase, WorldInteraction,
    build_fishing_river_blocks, build_sidescroller_world_blocks, compute_mode_camera_override,
};
use studio_hmod::{StudioModProject, export_dev_mod_dir, export_hmod_archive};
use studio_logic::{LogicEffect, LogicEvent, NodeKind};
use studio_rigging::skin::SkinAtlas;
use studio_timeline::Sequence;
use studio_world::{Schematic, WorldProject, WorldTemplate, sanitize_folder_name};
use winit::event::{DeviceEvent, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

/// Synthetic `WorldView` ID used if the primary viewport (`id = 0`) is switched to an
/// orthographic binding (`OrthoTop` / `OrthoFront` / `OrthoRight`).
const ORTHO_PRIMARY_VIEW_ID: u64 = 9_999;

/// Studio-level CLI launch options parsed before handing Horizon flags to `entry::prepare_with_args`.
#[derive(Clone, Debug)]
pub struct StudioLaunchConfig {
    pub world_name: Option<String>,
    pub world_template: String,
    pub world_seed: i64,
    pub play_project_dir: Option<PathBuf>,
    pub showcase: Option<StudioShowcaseKind>,
    pub shader_pack: Option<PathBuf>,
    pub workspace: Option<Workspace>,
    pub layout: Option<ViewportLayoutPreset>,
    pub start_in_play_mode: bool,
    pub standalone_mode: bool,
    pub demo_cinematics: bool,
    pub open_context_menu_on_settle: bool,
    pub open_entity_library_on_settle: bool,
    pub open_dialogue_on_settle: bool,
    pub surfer_capture_intro: bool,
    pub surfer_autoplay_frames: u32,
    pub surfer_trigger_bust: bool,
    pub doom_autoplay_frames: u32,
    pub doom_capture_boss: bool,
    pub fishing_capture_intro: bool,
    pub fishing_capture_reel: bool,
    pub fishing_capture_catch: bool,
    pub open_dialogue_tree_on_settle: bool,
    pub open_video_export_on_settle: bool,
    pub open_command_palette_on_settle: bool,
    pub open_world_hub_on_settle: bool,
    pub demo_bw_transition: bool,
    pub demo_physics: bool,
    pub outliner_filter: Option<String>,
    pub rpg_autoplay: Option<String>,
    pub sidescroller_autoplay_frames: u32,
    pub postfx_preset: Option<PostFxPreset>,
    pub smoke_mode: bool,
    pub ui_screenshot: Option<PathBuf>,
    pub screenshot_settle_frames: u32,
}

impl Default for StudioLaunchConfig {
    fn default() -> Self {
        Self {
            world_name: None,
            world_template: "overworld".to_owned(),
            world_seed: 42,
            play_project_dir: None,
            showcase: None,
            shader_pack: None,
            workspace: None,
            layout: None,
            start_in_play_mode: false,
            standalone_mode: false,
            demo_cinematics: false,
            open_context_menu_on_settle: false,
            open_entity_library_on_settle: false,
            open_dialogue_on_settle: false,
            surfer_capture_intro: false,
            surfer_autoplay_frames: 0,
            surfer_trigger_bust: false,
            doom_autoplay_frames: 0,
            doom_capture_boss: false,
            fishing_capture_intro: false,
            fishing_capture_reel: false,
            fishing_capture_catch: false,
            open_dialogue_tree_on_settle: false,
            open_video_export_on_settle: false,
            open_command_palette_on_settle: false,
            open_world_hub_on_settle: false,
            demo_bw_transition: false,
            demo_physics: false,
            outliner_filter: None,
            rpg_autoplay: None,
            sidescroller_autoplay_frames: 0,
            postfx_preset: None,
            smoke_mode: false,
            ui_screenshot: None,
            screenshot_settle_frames: 90,
        }
    }
}

impl StudioLaunchConfig {
    /// Returns `true` when `studio-engine` was launched interactively with no explicit
    /// world, showcase, workspace, play/standalone, demo, modal, screenshot, or smoke flags.
    pub fn is_interactive_bare_launch(&self) -> bool {
        self.world_name.is_none()
            && self.play_project_dir.is_none()
            && self.showcase.is_none()
            && self.workspace.is_none()
            && self.layout.is_none()
            && !self.start_in_play_mode
            && !self.standalone_mode
            && !self.smoke_mode
            && self.ui_screenshot.is_none()
            && !self.demo_cinematics
            && !self.open_context_menu_on_settle
            && !self.open_entity_library_on_settle
            && !self.open_dialogue_on_settle
            && !self.open_dialogue_tree_on_settle
            && !self.open_video_export_on_settle
            && !self.open_command_palette_on_settle
            && !self.open_world_hub_on_settle
            && !self.demo_bw_transition
            && !self.demo_physics
            && self.outliner_filter.is_none()
            && self.rpg_autoplay.is_none()
            && self.sidescroller_autoplay_frames == 0
            && !self.surfer_capture_intro
            && self.surfer_autoplay_frames == 0
            && !self.surfer_trigger_bust
            && self.doom_autoplay_frames == 0
            && !self.doom_capture_boss
            && !self.fishing_capture_intro
            && !self.fishing_capture_reel
            && !self.fishing_capture_catch
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct DoomHeldKeys {
    w: bool,
    s: bool,
    a: bool,
    d: bool,
    turn_left: bool,
    turn_right: bool,
    sprint: bool,
    fire_key: bool,
    fire_mouse: bool,
}

struct GpuUiRuntime {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    postfx_pool: PostFxPool,
    viewport_textures: BTreeMap<ViewportId, egui::TextureId>,
    /// Keep the baked block icon atlas alive inside egui's texture manager.
    _block_icon_handle: Option<egui::TextureHandle>,
}

/// Main MC Rust Studio V4/V5 host embedding real `horizon-client` Minecraft 26.3 in-process.
pub struct McRustStudioHost {
    config: StudioLaunchConfig,
    events: StudioEventQueue,
    state: StudioState,
    gpu: Option<GpuUiRuntime>,
    skin_atlas: SkinAtlas,

    // Input & Play Mode state
    modifiers: ModifiersState,
    play_cursor_captured: bool,
    cursor_pos_px: [f64; 2],

    // World synchronization & telemetry throttling
    synced_world_dir: Option<PathBuf>,
    world_camera_initialized: bool,
    editor_pause_applied: bool,
    pending_showcase: Option<StudioShowcaseKind>,
    frame_counter: u64,
    in_world_frames: u32,
    elapsed_time: f32,
    last_viewport_rect_px: [u32; 4],

    // Live Minecraft Surfer runner runtime state
    surfer_warden_entity_id: Option<u32>,
    // Native Horizon entity tracking for V8 RPG agents, Narrative NPCs & Play-in-Editor cleanup
    rpg_agent_entities: BTreeMap<String, u32>,
    /// Last applied yaw (deg) for stationary friendly RPG NPCs that smoothly look at nearby players.
    rpg_static_npc_yaw: BTreeMap<String, f32>,
    /// Friendly static Horizon NPCs (`(actor_name, entity_id, world_pos, last_yaw_deg)`) that turn smoothly toward the player.
    narrative_npc_entities: Vec<(String, u32, Vec3, f32)>,
    pie_spawned_entity_ids: Vec<u32>,
    /// Tracks active shader pack path so "Launch Standalone Window" inherits the exact loaded shader pack.
    active_shader_pack_path: Option<PathBuf>,
    /// True while Horizon's Iris shader pack is temporarily suspended so orthographic `WorldView`
    /// renders Horizon's native PBR entity pipeline (Steve, Zombies, Slimes, Creepers & Emerald Coins).
    ortho_shader_suspended: bool,
    surfer_input: SurferInput,
    surfer_duck_held: bool,
    surfer_duck_was_held: bool,
    surfer_autoplay_elapsed: u32,
    pending_block_edits: VecDeque<(IVec3, String)>,

    // Live DOOMCRAFT: Deep Dark FPS runtime state
    doom_keys: DoomHeldKeys,
    doom_yaw_accum: f32,
    doom_pitch_accum: f32,
    doom_select_weapon: Option<u8>,
    doom_wheel_delta: i8,
    doom_autoplay_elapsed: u32,
    doom_creeper_was_fusing: bool,
    doom_last_boss_hp: f32,

    // Live Riverfront Fishing (Stardew Style) input & demo state
    fishing_action_held: bool,
    fishing_action_pressed: bool,
    fishing_action_released: bool,
    fishing_yaw_nudge: f32,
    fishing_demo_elapsed: u32,
    // Live Emerald Kingdom 2D Orthographic Side-Scroller input & Horizon mob tracking
    sidescroller_input: SideScrollerInput,
    sidescroller_enemy_entities: BTreeMap<u32, u32>,
    sidescroller_autoplay_elapsed: u32,
    physics_demo_elapsed: u32,

    // Real-time non-blocking PostFX & Day/Night transitions + pending live WGSL shader update
    postfx_transition: Option<PostFxTransition>,
    time_transition: Option<TimeOfDayTransition>,
    pending_custom_wgsl: Option<Option<String>>,

    // Real-time stereo procedural audio synthesizer (`cpal 0.16`)
    audio: StudioAudioEngine,
    current_music_mode: MusicMode,

    // Automated screenshot / smoke / offline FFmpeg export state
    pending_ui_screenshot: Option<PathBuf>,
    screenshot_taken: bool,
    auto_demo_triggered: bool,
    welcome_hub_triggered: bool,
    export_job: Option<ExportJob>,
    export_status: ExportStatus,
}

impl McRustStudioHost {
    pub fn new(config: StudioLaunchConfig, events: StudioEventQueue) -> Self {
        let pending_ui_screenshot = config.ui_screenshot.clone();
        let active_shader_pack_path = config.shader_pack.clone();
        let audio = StudioAudioEngine::new();
        let mut state = StudioState::default();
        state.standalone_mode = config.standalone_mode;
        audio.set_volume(state.audio_volume);
        audio.set_muted(state.audio_muted);
        Self {
            config,
            events,
            state,
            gpu: None,
            skin_atlas: SkinAtlas::new(),
            modifiers: ModifiersState::empty(),
            play_cursor_captured: false,
            cursor_pos_px: [0.0, 0.0],
            synced_world_dir: None,
            world_camera_initialized: false,
            editor_pause_applied: false,
            pending_showcase: None,
            frame_counter: 0,
            in_world_frames: 0,
            elapsed_time: 0.0,
            last_viewport_rect_px: [0, 0, 0, 0],
            surfer_warden_entity_id: None,
            rpg_agent_entities: BTreeMap::new(),
            rpg_static_npc_yaw: BTreeMap::new(),
            narrative_npc_entities: Vec::new(),
            pie_spawned_entity_ids: Vec::new(),
            active_shader_pack_path,
            ortho_shader_suspended: false,
            surfer_input: SurferInput::default(),
            surfer_duck_held: false,
            surfer_duck_was_held: false,
            surfer_autoplay_elapsed: 0,
            pending_block_edits: VecDeque::new(),
            doom_keys: DoomHeldKeys::default(),
            doom_yaw_accum: 0.0,
            doom_pitch_accum: 0.0,
            doom_select_weapon: None,
            doom_wheel_delta: 0,
            doom_autoplay_elapsed: 0,
            doom_creeper_was_fusing: false,
            doom_last_boss_hp: 0.0,
            fishing_action_held: false,
            fishing_action_pressed: false,
            fishing_action_released: false,
            fishing_yaw_nudge: 0.0,
            fishing_demo_elapsed: 0,
            sidescroller_input: SideScrollerInput::default(),
            sidescroller_enemy_entities: BTreeMap::new(),
            sidescroller_autoplay_elapsed: 0,
            physics_demo_elapsed: 0,
            postfx_transition: None,
            time_transition: None,
            pending_custom_wgsl: None,
            audio,
            current_music_mode: MusicMode::Off,
            pending_ui_screenshot,
            screenshot_taken: false,
            auto_demo_triggered: false,
            welcome_hub_triggered: false,
            export_job: None,
            export_status: ExportStatus::Idle,
        }
    }

    fn despawn_all_non_player_entities(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        for ent in bridge.list_entities() {
            let _ = bridge.despawn_entity(ent.id);
        }
        self.rpg_agent_entities.clear();
        self.rpg_static_npc_yaw.clear();
        self.narrative_npc_entities.clear();
        self.sidescroller_enemy_entities.clear();
        self.pie_spawned_entity_ids.clear();
    }

    fn despawn_tracked_pie_entities(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        for (_, entity_id) in std::mem::take(&mut self.rpg_agent_entities) {
            let _ = bridge.despawn_entity(entity_id);
        }
        for entity_id in self.pie_spawned_entity_ids.drain(..) {
            let _ = bridge.despawn_entity(entity_id);
        }
    }

    /// Applies the active experience's configured Play Mode gamemode (`Adventure`, `Survival`,
    /// `Creative`, `Spectator`, or `CustomLocked` -> `adventure`) without stalling the render loop.
    fn apply_effective_play_gamemode(&self, bridge: &mut StudioGameBridge<'_, '_>) {
        let gm = self.state.effective_play_gamemode();
        if let Some(token) = gm.mc_gamemode_token() {
            bridge.set_gamemode(token);
        } else if self.state.surfer_active
            || self.state.doom_active
            || self.state.fishing_active
            || self.state.sidescroller_active
        {
            bridge.set_gamemode("adventure");
        }
    }

    /// Returns `true` when the primary viewport should render via Horizon's true reversed-Z
    /// orthographic `WorldView` (`ORTHO_PRIMARY_VIEW_ID`) for Mario-style 2D side-scrolling.
    fn primary_uses_sidescroller_ortho(&self) -> bool {
        self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.engine_overrides.sidescroller_orthographic
            && (self.state.sidescroller_active
                || self.state.engine_overrides.camera_mode == CameraOverrideMode::SideScroller2D)
    }

    /// Spawns a completely separate OS window running the chosen showcase or active world project
    /// in pure `--standalone` Game Mode (zero Studio Editor panels, toolbars, or admin chrome).
    fn spawn_standalone_game_window(
        &mut self,
        showcase: Option<StudioShowcaseKind>,
        bridge: &StudioGameBridge<'_, '_>,
    ) {
        let Ok(exe) = std::env::current_exe() else {
            self.state.status_message =
                "Could not locate studio-engine executable for Standalone Game Window".to_owned();
            return;
        };
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg("--standalone");
        if let Some(kind) = showcase {
            cmd.arg("--showcase").arg(kind.cli_slug());
        } else if let Some(world_dir) = bridge.active_world_dir() {
            self.state.sync_extensions_to_sequence();
            let _ = save_world_studio_project(
                &world_dir,
                &self.state.sequence,
                &self.state.scripts.source,
            );
            cmd.arg("--play-project").arg(world_dir);
        } else {
            cmd.arg("--play");
        }
        if let Some(shader) = &self.active_shader_pack_path {
            cmd.arg("--shader-pack").arg(shader);
        }
        if self.state.cinematics.postfx.enabled
            && self.state.cinematics.postfx.preset != PostFxPreset::Clean
            && self.state.cinematics.postfx.preset != PostFxPreset::Custom
        {
            let fx_slug = match self.state.cinematics.postfx.preset {
                PostFxPreset::RetroCrt => "retro_crt",
                PostFxPreset::FisheyeArcade => "fisheye",
                PostFxPreset::Vhs1994 => "vhs",
                PostFxPreset::Ps1Retro => "ps1",
                PostFxPreset::GameBoyLcd => "gameboy",
                PostFxPreset::Noir => "noir",
                PostFxPreset::Cinema35mm => "cinema",
                PostFxPreset::MoodyCave => "moody",
                PostFxPreset::GlitchCyber => "glitch",
                PostFxPreset::DreamBlur => "blur",
                PostFxPreset::CensoredMosaic => "censor",
                PostFxPreset::Clean | PostFxPreset::Custom => "clean",
            };
            cmd.arg("--postfx").arg(fx_slug);
        }
        match cmd.spawn() {
            Ok(child) => {
                self.state.status_message = format!(
                    "Launched Standalone Game Window (PID {}) — clean experience without Editor UI!",
                    child.id()
                );
            }
            Err(err) => {
                self.state.status_message =
                    format!("Failed to launch Standalone Game Window: {err}");
            }
        }
    }

    fn refresh_world_projects(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        let disk_infos = bridge.list_world_projects();
        let disk_projects: Vec<WorldProject> = disk_infos
            .into_iter()
            .map(world_project_from_info)
            .collect();
        self.state.world_projects.sync_from_disk_list(disk_projects);
        if let Some(active_dir) = bridge.active_world_dir()
            && let Some(folder) = active_dir.file_name().and_then(|s| s.to_str())
        {
            self.state.world_projects.select_by_id(folder);
        }
    }

    /// Launches one of the 3 flagship real-Horizon Studio Showcase Worlds (`AnimationSandbox`,
    /// `NarrativeAdventure`, or `MinecraftSurfer`) in a single click or CLI flag.
    fn launch_showcase_world(
        &mut self,
        kind: StudioShowcaseKind,
        bridge: &mut StudioGameBridge<'_, '_>,
    ) {
        self.play_cursor_captured = false;
        bridge.set_cursor_captured(false);
        self.surfer_warden_entity_id = None;
        self.rpg_agent_entities.clear();
        self.rpg_static_npc_yaw.clear();
        self.narrative_npc_entities.clear();
        self.sidescroller_enemy_entities.clear();
        self.pie_spawned_entity_ids.clear();
        self.state.active_showcase = Some(kind);
        self.state.play_gamemode_override = None;
        self.state.standalone_pause_open = false;
        self.surfer_autoplay_elapsed = 0;
        self.doom_autoplay_elapsed = 0;
        self.doom_keys = DoomHeldKeys::default();
        self.pending_block_edits.clear();
        self.auto_demo_triggered = false;
        self.audio.play(StudioSfx::UiClick);

        let (folder_name, display_name, sequence, template) = match kind {
            StudioShowcaseKind::AnimationSandbox => (
                "animation_sandbox",
                "Animation Sandbox",
                build_animation_sandbox_experience(),
                surface_y64_superflat_template(101),
            ),
            StudioShowcaseKind::NarrativeAdventure => (
                "narrative_adventure",
                "Narrative Adventure — Eldergrove",
                build_narrative_adventure_experience(),
                surface_y64_superflat_template(202),
            ),
            StudioShowcaseKind::MinecraftSurfer => (
                "minecraft_surfer",
                "Minecraft Surfer",
                build_subway_surfer_experience(),
                StudioWorldTemplate::EmptyVoid {
                    seed: 777,
                    starter_platform: false,
                },
            ),
            StudioShowcaseKind::DoomcraftFps => (
                "doomcraft_fps",
                "DOOMCRAFT: Deep Dark",
                build_doomcraft_fps_experience(),
                surface_y64_superflat_template(666),
            ),
            StudioShowcaseKind::RiverfrontFishing => (
                "riverfront_fishing",
                "Riverfront Fishing",
                build_riverfront_fishing_experience(),
                surface_y64_superflat_template(4242),
            ),
            StudioShowcaseKind::SideScroller2D => (
                "sidescroller_2d",
                "Emerald Kingdom 2D",
                build_sidescroller_2d_experience(),
                StudioWorldTemplate::EmptyVoid {
                    seed: 1985,
                    starter_platform: false,
                },
            ),
            StudioShowcaseKind::EmeraldValeRpg => (
                "emerald_vale_rpg",
                "Emerald Vale RPG",
                build_emerald_vale_rpg_experience(),
                surface_y64_superflat_template(202608),
            ),
        };

        self.state.sequence = sequence;
        self.state.sync_extensions_from_sequence();
        self.state.active_experience_name = display_name.to_owned();
        self.state.surfer_active = kind == StudioShowcaseKind::MinecraftSurfer;
        self.state.doom_active = kind == StudioShowcaseKind::DoomcraftFps;
        self.state.fishing_active = kind == StudioShowcaseKind::RiverfrontFishing;
        self.state.sidescroller_active = kind == StudioShowcaseKind::SideScroller2D;
        self.fishing_demo_elapsed = 0;
        self.sidescroller_autoplay_elapsed = 0;
        self.pending_showcase = Some(kind);

        // Recreate cleanly when launching a showcase so blocks, actors & tracks always start crisp
        let saves_dir = bridge.game_dir().join("saves").join(folder_name);
        if saves_dir.is_dir() {
            bridge.close_world();
            let _ = std::fs::remove_dir_all(&saves_dir);
        }

        let req = StudioWorldProjectRequest {
            folder_name: folder_name.to_owned(),
            display_name: display_name.to_owned(),
            template,
            creative: true,
            allow_commands: true,
            freeze_time_and_weather: true,
        };
        match bridge.create_and_open_world_project(req) {
            Ok(path) => {
                self.state.status_message = format!(
                    "Launching showcase `{display_name}` in {}...",
                    path.display()
                );
            }
            Err(err) => {
                self.pending_showcase = None;
                self.state.status_message = format!("Showcase launch failed: {err}");
                eprintln!("[studio-engine] Showcase launch failed: {err}");
            }
        }
        self.refresh_world_projects(bridge);
    }

    /// Completes live world block stamping, entity summoning, and camera framing once the newly
    /// launched showcase world's origin chunks are resident in Horizon.
    fn finish_pending_showcase_setup(
        &mut self,
        kind: StudioShowcaseKind,
        bridge: &mut StudioGameBridge<'_, '_>,
    ) {
        match kind {
            StudioShowcaseKind::AnimationSandbox => {
                self.state.surfer_active = false;
                let edits: Vec<(IVec3, String)> = self
                    .state
                    .sequence
                    .world_edits
                    .iter()
                    .map(|p| (IVec3::new(p.x, p.y, p.z), p.block_id.clone()))
                    .collect();
                if !edits.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&edits);
                }
                bridge.set_time_of_day(4500);
                // Step local player gently off the center mark so Steve & Alex own the stage
                bridge.set_player_pose(DVec3::new(7.5, 64.0, 7.5), 135.0, 5.0, None);
                self.state.world_spawn = Vec3::new(0.0, 64.0, 0.0);

                // Select first Cinema 4D spotlight and enable object gizmos (V) immediately
                self.state.voxel.enabled = false;
                self.state.gizmo_mode = GizmoMode::Translate;
                if !self.state.cinematics.lighting.lights.is_empty() {
                    self.state.selection = Selection::SceneLight(0);
                    self.state.cinematics.lighting.selected_light = Some(0);
                }
                self.state.engine_overrides.cinematics_fx = true;
                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.8, 65.8, -0.6);
                    vp.editor_camera.distance = 13.8;
                    vp.editor_camera.yaw = 0.56;
                    vp.editor_camera.pitch = 0.28;
                }
                self.state.sequence.playing = true;
                self.state.status_message =
                    "Animation Sandbox ready — Right-click anywhere to insert lights, actors, entities or triggers!"
                        .to_owned();
            }
            StudioShowcaseKind::NarrativeAdventure => {
                self.state.surfer_active = false;
                let edits: Vec<(IVec3, String)> = self
                    .state
                    .sequence
                    .world_edits
                    .iter()
                    .map(|p| (IVec3::new(p.x, p.y, p.z), p.block_id.clone()))
                    .collect();
                if !edits.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&edits);
                }
                let _ = bridge.run_command("gamerule send_command_feedback false");
                bridge.set_time_of_day(11800); // Golden sunset lighting over Eldergrove Shrine
                self.despawn_all_non_player_entities(bridge);
                // Summon real Minecraft 26.3 textured Villager Guardian & Wandering Trader Scholar (NoAI)
                let guardian_pos = Vec3::new(1.6, 64.0, -1.2);
                if let Ok(id) = bridge.summon_entity(
                    "minecraft:villager",
                    guardian_pos.as_dvec3(),
                    Some("Eldergrove Guardian"),
                ) {
                    let _ = bridge.set_entity_no_ai(id, true);
                    let _ = bridge.move_entity(id, guardian_pos.as_dvec3(), -18.0, 0.0);
                    self.narrative_npc_entities.push((
                        "NPC_Guardian_02".to_owned(),
                        id,
                        guardian_pos,
                        -18.0,
                    ));
                }
                let scholar_pos = Vec3::new(-4.0, 64.0, -0.8);
                if let Ok(id) = bridge.summon_entity(
                    "minecraft:wandering_trader",
                    scholar_pos.as_dvec3(),
                    Some("Shrine Scholar"),
                ) {
                    let _ = bridge.set_entity_no_ai(id, true);
                    let _ = bridge.move_entity(id, scholar_pos.as_dvec3(), 62.0, 0.0);
                    self.narrative_npc_entities.push((
                        "Hero_Explorer".to_owned(),
                        id,
                        scholar_pos,
                        62.0,
                    ));
                }
                // Position real player looking North straight through the glowing archway at the shrine
                bridge.set_player_pose(DVec3::new(0.0, 64.0, 6.2), 180.0, 4.0, None);
                self.state.world_spawn = Vec3::new(0.0, 64.0, 0.0);
                self.state.engine_overrides.cinematics_fx = true;
                self.state.engine_overrides.logic_and_scripts = true;
                self.state.voxel.enabled = false;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.0, 65.4, 0.2);
                    vp.editor_camera.distance = 12.5;
                    vp.editor_camera.yaw = 0.36;
                    vp.editor_camera.pitch = 0.32;
                }
                if self.config.start_in_play_mode
                    || self.config.standalone_mode
                    || self.config.open_dialogue_on_settle
                {
                    if !self.state.standalone_mode {
                        self.state.set_workspace(Workspace::Playtest);
                    }
                    self.state.enter_play_mode();
                    self.apply_effective_play_gamemode(bridge);
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                }
                self.state.status_message =
                    "Narrative Adventure (Eldergrove Shrine) ready — Adventure Mode, press [F] at Guardian!"
                        .to_owned();
            }
            StudioShowcaseKind::MinecraftSurfer => {
                self.state.surfer_active = true;
                self.state.doom_active = false;
                self.pending_block_edits.clear();
                self.state.surfer_engine = SurferEngine::new(IVec3::new(0, 64, 0), 777);

                // Stamp permanent Start Plaza immediately so the player NEVER falls into void
                let plaza = self.state.surfer_engine.build_start_plaza_blocks();
                if !plaza.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&plaza);
                }
                // Stream initial dynamic segments ONLY into confirmed loaded chunks (queued smoothly)
                let delta = self
                    .state
                    .surfer_engine
                    .stream_segments_if_loaded(|cx, cz| bridge.is_chunk_loaded(cx, cz));
                self.enqueue_block_edits(delta.place_blocks);
                self.flush_pending_block_edits(bridge, 480);

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                bridge.set_time_of_day(1800); // Crisp daylight subway skyline
                bridge.set_editor_paused(false);

                let p = self.state.surfer_engine.player_pos();
                let pyaw = self.state.surfer_engine.player_yaw();
                bridge.set_player_pose(p.as_dvec3(), pyaw, 0.0, Some(DVec3::ZERO));
                self.spawn_surfer_warden(bridge);

                self.state.world_spawn = Vec3::new(0.5, 65.0, 4.0);
                self.state.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
                self.state.engine_overrides.camera_mode = CameraOverrideMode::LaneRunner3D;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.show_main_menu = false; // Surfer has its own dedicated MINECRAFT SURFER menu

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = p + Vec3::new(0.0, 2.0, 8.0);
                    vp.editor_camera.distance = 14.0;
                    vp.editor_camera.yaw = 2.6;
                    vp.editor_camera.pitch = 0.35;
                }

                if self.config.workspace.is_none() && !self.state.standalone_mode {
                    self.state.set_workspace(Workspace::Playtest);
                }
                self.state.enter_play_mode();
                self.apply_effective_play_gamemode(bridge);
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "MINECRAFT SURFER ready — Click PLAY (or Space) for the Warden intro & infinite run!"
                        .to_owned();
            }
            StudioShowcaseKind::DoomcraftFps => {
                self.state.surfer_active = false;
                self.state.doom_active = true;
                self.pending_block_edits.clear();
                self.state.doom_engine = DoomFpsEngine::new(IVec3::new(0, 64, 0));

                // Stamp complete 4-room E1M1 "SCULK HANGAR" facility with ceilings & glowing lights!
                let blocks = self.state.doom_engine.build_e1m1_blocks();
                if !blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&blocks);
                }

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                bridge.set_time_of_day(15500); // Moody night contrast so interior Doom lights pop!
                bridge.set_editor_paused(false);

                let spawn = self.state.doom_engine.player_pos;
                bridge.set_player_pose(spawn.as_dvec3(), 0.0, 0.0, Some(DVec3::ZERO));
                self.sync_doom_horizon_enemies(bridge);

                self.state.world_spawn = spawn;
                self.state.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
                self.state.engine_overrides.camera_mode = CameraOverrideMode::FirstPersonDoom;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.show_main_menu = false; // DOOMCRAFT has its own dedicated Title Menu

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = spawn + Vec3::new(0.0, 1.5, 10.0);
                    vp.editor_camera.distance = 12.0;
                    vp.editor_camera.yaw = 2.8;
                    vp.editor_camera.pitch = 0.25;
                }

                if self.config.workspace.is_none() && !self.state.standalone_mode {
                    self.state.set_workspace(Workspace::Playtest);
                }
                self.state.enter_play_mode();
                self.apply_effective_play_gamemode(bridge);
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "DOOMCRAFT: Deep Dark (E1M1 Sculk Hangar) ready — Click PLAY E1M1 (WASD + Mouse/Arrows + LMB/Space + 1-4 Weapons)!"
                        .to_owned();
            }
            StudioShowcaseKind::RiverfrontFishing => {
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = true;
                self.pending_block_edits.clear();
                self.state.fishing_engine = FishingEngine::new(IVec3::new(0, 64, 0), 4242);

                // Stamp complete scenic river channel (water top surface flush at y = 64.0),
                // cozy oak fishing dock with lanterns, wildflower banks, and 26-tree Spruce/Oak forest!
                let river_blocks = build_fishing_river_blocks(IVec3::new(0, 63, 0));
                if !river_blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&river_blocks);
                }

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                bridge.set_time_of_day(9200); // Warm golden afternoon light shimmering on the water!
                bridge.set_editor_paused(false);

                let p = self.state.fishing_engine.player_pos();
                let pyaw = self.state.fishing_engine.player_yaw();
                bridge.set_player_pose(p.as_dvec3(), pyaw, 6.0, Some(DVec3::ZERO));

                self.state.world_spawn = p;
                self.state.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
                self.state.engine_overrides.camera_mode =
                    CameraOverrideMode::OverTheShoulderFishing;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.show_main_menu = false;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.5, 65.4, 8.0);
                    vp.editor_camera.distance = 14.0;
                    vp.editor_camera.yaw = 2.85;
                    vp.editor_camera.pitch = 0.25;
                }

                if self.config.workspace.is_none() && !self.state.standalone_mode {
                    self.state.set_workspace(Workspace::Playtest);
                }
                self.state.enter_play_mode();
                self.apply_effective_play_gamemode(bridge);
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "Riverfront Fishing ready — Click START FISHING (Space/LMB Cast & Reel • Catch all 8 species!)"
                        .to_owned();
            }
            StudioShowcaseKind::SideScroller2D => {
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = false;
                self.state.sidescroller_active = true;
                self.pending_block_edits.clear();
                self.sidescroller_input = SideScrollerInput::default();
                let sc_cfg = self.state.sidescroller_engine.config.clone();
                self.state.sidescroller_engine =
                    SideScrollerEngine::with_config(IVec3::new(0, 64, 0), sc_cfg);

                let level_blocks = build_sidescroller_world_blocks(IVec3::new(0, 64, 0));
                if !level_blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&level_blocks);
                }

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                bridge.set_time_of_day(4800);
                bridge.set_editor_paused(false);

                let p = self.state.sidescroller_engine.player_pos;
                bridge.set_player_pose(p.as_dvec3(), -90.0, 0.0, Some(DVec3::ZERO));
                self.sync_sidescroller_horizon_enemies(bridge);

                self.state.world_spawn = p;
                self.state.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
                self.state.engine_overrides.camera_mode = CameraOverrideMode::SideScroller2D;
                self.state.engine_overrides.sidescroller_orthographic = true;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.show_main_menu = false;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(12.0, 67.0, 0.5);
                    vp.editor_camera.distance = 22.0;
                    vp.editor_camera.yaw = 0.0;
                    vp.editor_camera.pitch = 0.10;
                }

                if self.config.workspace.is_none() && !self.state.standalone_mode {
                    self.state.set_workspace(Workspace::Playtest);
                }
                if self.config.start_in_play_mode
                    || self.config.standalone_mode
                    || self.config.sidescroller_autoplay_frames > 0
                {
                    self.state.enter_play_mode();
                    self.apply_effective_play_gamemode(bridge);
                }
                if let Some(preset) = self.config.postfx_preset {
                    self.state.cinematics.postfx = PostFxStack::from_preset(preset);
                    self.state.cinematics.postfx.enabled = true;
                    self.state.engine_overrides.cinematics_fx = true;
                }
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "Emerald Kingdom 2D (Orthographic Side-Scroller) ready — A/D Move • Space Jump • [C] Retro CRT!"
                        .to_owned();
            }
            StudioShowcaseKind::EmeraldValeRpg => {
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = false;
                self.state.sidescroller_active = false;
                self.pending_block_edits.clear();

                let rpg_blocks = build_emerald_vale_blocks(IVec3::new(0, 64, 0));
                if !rpg_blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&rpg_blocks);
                }

                let _ = bridge.run_command("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                bridge.set_time_of_day(4200);
                bridge.set_editor_paused(true);

                let spawn = Vec3::new(0.5, 64.0, -4.5);
                bridge.set_player_pose(spawn.as_dvec3(), 0.0, 4.0, Some(DVec3::ZERO));
                self.state.world_spawn = spawn;
                self.state.engine_overrides.hud_mode = HudOverrideMode::Vanilla1To1;
                self.state.engine_overrides.camera_mode = CameraOverrideMode::VanillaPlayer;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.engine_overrides.logic_and_scripts = true;
                self.state.show_main_menu = false;
                self.state.game_data_panel.sub_tab = GameDataSubTab::Quests;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.0, 65.5, 5.5);
                    vp.editor_camera.distance = 17.5;
                    vp.editor_camera.yaw = 0.52;
                    vp.editor_camera.pitch = 0.36;
                }

                if self.config.workspace.is_none() {
                    self.state.set_workspace(Workspace::Game);
                }
                if let Some(ws) = self.config.workspace {
                    self.state.set_workspace(ws);
                }
                if self.config.start_in_play_mode || self.config.standalone_mode {
                    self.state.enter_play_mode();
                    self.apply_effective_play_gamemode(bridge);
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                }
                if self.state.standalone_mode
                    && let Some(win) = bridge.window()
                {
                    win.set_title("Emerald Vale RPG — MC Rust Studio");
                }
                self.state.status_message =
                    "Emerald Vale RPG loaded (100% Data-Driven V8: Quests, Stats, Items, Shop, FSM, Sequencer & Portals)!"
                        .to_owned();
            }
        }

        // Persist the Studio sidecar inside saves/<world>/studio/ immediately!
        if let Some(world_dir) = bridge.active_world_dir() {
            self.state.active_world_studio_dir = Some(world_dir.join("studio"));
            self.state.sync_extensions_to_sequence();
            let _ = save_world_studio_project(
                &world_dir,
                &self.state.sequence,
                &self.state.scripts.source,
            );
            self.refresh_world_projects(bridge);
        }
        self.world_camera_initialized = true;
    }

    fn spawn_surfer_warden(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        if let Some(old_id) = self.surfer_warden_entity_id.take() {
            let _ = bridge.despawn_entity(old_id);
        }
        let wpos = self.state.surfer_engine.warden_pos;
        match bridge.summon_entity(
            "minecraft:warden",
            wpos.as_dvec3(),
            Some("Officer Warden"),
        ) {
            Ok(id) => {
                let _ = bridge.set_entity_no_ai(id, true);
                let _ = bridge.move_entity(id, wpos.as_dvec3(), 0.0, 0.0);
                self.surfer_warden_entity_id = Some(id);
            }
            Err(err) => {
                eprintln!("[studio-engine] Warden summon warning: {err}");
            }
        }
    }

    fn open_or_create_initial_world(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        // 0. Explicit `--showcase <sandbox|narrative|surfer>` CLI mode
        if let Some(kind) = self.config.showcase {
            self.launch_showcase_world(kind, bridge);
            return;
        }

        // 1. Standalone `--play-project <world_dir>` launcher mode
        if let Some(project_dir) = self.config.play_project_dir.clone() {
            self.state.standalone_mode = true;
            let folder_name = project_dir
                .file_name()
                .and_then(|n| n.to_str())
                .map(sanitize_folder_name)
                .unwrap_or_else(|| "standalone_world".to_owned());

            let saves_dir = bridge.game_dir().join("saves");
            let open_res = if project_dir.starts_with(&saves_dir) {
                bridge.open_world_project(&folder_name)
            } else if project_dir.join("level.dat").is_file()
                || project_dir.join("region").is_dir()
                || project_dir.join("dimensions").is_dir()
            {
                let req = StudioWorldProjectRequest {
                    folder_name: folder_name.clone(),
                    display_name: folder_name.clone(),
                    template: StudioWorldTemplate::ImportMca {
                        source_path: project_dir.clone(),
                    },
                    creative: true,
                    allow_commands: true,
                    freeze_time_and_weather: false,
                };
                bridge.create_and_open_world_project(req)
            } else {
                let req = StudioWorldProjectRequest {
                    folder_name: folder_name.clone(),
                    display_name: folder_name.clone(),
                    template: surface_y64_superflat_template(self.config.world_seed),
                    creative: true,
                    allow_commands: true,
                    freeze_time_and_weather: false,
                };
                bridge.create_and_open_world_project(req)
            };

            match open_res {
                Ok(opened_dir) => {
                    self.load_sidecar_if_present(&project_dir);
                    if project_dir != opened_dir {
                        self.load_sidecar_if_present(&opened_dir);
                    }
                    self.state.enter_play_mode();
                    self.state.status_message = format!(
                        "Standalone Experience running: {}",
                        opened_dir.display()
                    );
                }
                Err(err) => {
                    self.state.status_message =
                        format!("Failed to open standalone project: {err}");
                    eprintln!("[studio-engine] {err}");
                }
            }
            self.refresh_world_projects(bridge);
            return;
        }

        // 2. Explicit `--world <name>` CLI override
        let existing = bridge.list_world_projects();
        if let Some(requested) = self.config.world_name.clone() {
            let folder = sanitize_folder_name(&requested);
            let res = if existing.iter().any(|w| w.folder_name == folder) {
                bridge.open_world_project(&folder)
            } else {
                let req = StudioWorldProjectRequest {
                    folder_name: folder.clone(),
                    display_name: requested,
                    template: default_template_from_str(
                        &self.config.world_template,
                        self.config.world_seed,
                    ),
                    creative: true,
                    allow_commands: true,
                    freeze_time_and_weather: !self.config.start_in_play_mode,
                };
                bridge.create_and_open_world_project(req)
            };
            match res {
                Ok(path) => {
                    self.state.status_message =
                        format!("Opened Horizon world project: {}", path.display());
                }
                Err(err) => {
                    self.state.status_message = format!("World open failed: {err}");
                    eprintln!("[studio-engine] World open failed: {err}");
                }
            }
            self.refresh_world_projects(bridge);
            return;
        }

        // 3. Default Studio startup: open first existing Studio world, or create a fresh
        //    real Minecraft 26.3 Overworld project so the viewport immediately shows live terrain.
        if let Some(first) = existing.first() {
            match bridge.open_world_project(&first.folder_name) {
                Ok(path) => {
                    self.state.status_message =
                        format!("Loaded Horizon World Project: {}", path.display());
                }
                Err(err) => {
                    self.state.status_message = format!("World open failed: {err}");
                }
            }
        } else {
            let req = StudioWorldProjectRequest {
                folder_name: "studio_overworld".to_owned(),
                display_name: "Studio Overworld".to_owned(),
                template: default_template_from_str(
                    &self.config.world_template,
                    self.config.world_seed,
                ),
                creative: true,
                allow_commands: true,
                freeze_time_and_weather: !self.config.start_in_play_mode,
            };
            match bridge.create_and_open_world_project(req) {
                Ok(path) => {
                    self.state.status_message =
                        format!("Created Horizon Overworld Project: {}", path.display());
                }
                Err(err) => {
                    self.state.status_message = format!("World creation failed: {err}");
                    eprintln!("[studio-engine] World creation failed: {err}");
                }
            }
        }
        self.refresh_world_projects(bridge);
    }

    fn load_sidecar_if_present(&mut self, world_dir: &Path) -> bool {
        match load_world_studio_project(world_dir) {
            Ok(Some((sequence, rhai_script))) => {
                self.state.sequence = sequence;
                self.state.sync_extensions_from_sequence();
                if !rhai_script.trim().is_empty() {
                    self.state.scripts.source = rhai_script;
                    let _ = self.state.scripts.compile();
                }
                self.state.status_message =
                    format!("Loaded Studio sidecar from {}/studio", world_dir.display());
                true
            }
            Ok(None) => false,
            Err(err) => {
                self.state.status_message = format!("Studio sidecar load warning: {err}");
                false
            }
        }
    }

    fn sync_newly_opened_world(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        if !bridge.is_in_world() {
            self.synced_world_dir = None;
            self.world_camera_initialized = false;
            self.editor_pause_applied = false;
            self.in_world_frames = 0;
            return;
        }

        let current_dir = bridge.active_world_dir();
        if current_dir != self.synced_world_dir {
            self.synced_world_dir = current_dir.clone();
            self.world_camera_initialized = false;
            self.editor_pause_applied = false;
            self.in_world_frames = 0;
            bridge.set_editor_paused(false);
            self.state.voxel.history.clear();
            self.state.voxel.box_anchor = None;
            self.refresh_world_projects(bridge);

            // If we're NOT initializing a fresh showcase right now, check for a saved sidecar
            if self.pending_showcase.is_none() {
                let had_sidecar = current_dir
                    .as_deref()
                    .is_some_and(|dir| self.load_sidecar_if_present(dir));
                let folder_name = current_dir
                    .as_deref()
                    .and_then(|d| d.file_name())
                    .and_then(|n| n.to_str());
                self.state.surfer_active = folder_name == Some("minecraft_surfer");
                self.state.doom_active = folder_name == Some("doomcraft_fps");
                self.state.fishing_active = folder_name == Some("riverfront_fishing");
                self.state.sidescroller_active = folder_name == Some("sidescroller_2d");

                if let Some(name) = bridge.active_world_name() {
                    self.state.active_experience_name = name;
                }
                if had_sidecar && self.config.demo_cinematics {
                    self.apply_demo_cinematics_preset();
                }
            }
        }

        // Complete pending showcase world stamping once origin chunks are resident
        if let Some(kind) = self.pending_showcase
            && self.in_world_frames >= 8
            && bridge.player_pose().is_some()
        {
            self.pending_showcase = None;
            self.finish_pending_showcase_setup(kind, bridge);
            if let Some(preset) = self.config.postfx_preset {
                self.state.cinematics.postfx = PostFxStack::from_preset(preset);
                self.state.cinematics.postfx.enabled = true;
                self.state.engine_overrides.cinematics_fx = true;
            }
            return;
        }

        // Standard world open: frame the editor cameras cleanly above the real terrain surface
        if !self.world_camera_initialized
            && self.pending_showcase.is_none()
            && let Some((player_pos, _yaw, _pitch)) = bridge.player_pose()
        {
            let focus = Vec3::new(
                player_pos.x as f32,
                player_pos.y as f32 + 1.5,
                player_pos.z as f32,
            );
            self.state.world_spawn = Vec3::new(
                player_pos.x as f32,
                player_pos.y as f32,
                player_pos.z as f32,
            );
            for vp in &mut self.state.viewports {
                vp.editor_camera.target = focus;
                vp.editor_camera.distance = 16.0;
                vp.editor_camera.yaw = 0.65;
                vp.editor_camera.pitch = 0.42;
            }

            self.reanchor_demo_stage_to_spawn(focus);
            if self.config.demo_cinematics {
                self.apply_demo_cinematics_preset();
            }

            bridge.set_editor_paused(false);
            self.world_camera_initialized = true;
        }

        if self.world_camera_initialized
            && !self.editor_pause_applied
            && self.in_world_frames >= 45
        {
            self.editor_pause_applied = true;
            let should_pause = !self.state.surfer_active
                && self.state.runtime_mode == StudioRuntimeMode::Editor
                && self.state.editor_world_paused;
            bridge.set_editor_paused(should_pause);
        }
    }

    fn reanchor_demo_stage_to_spawn(&mut self, focus: Vec3) {
        let base_y = focus.y - 1.5;
        let base = Vec3::new(focus.x, base_y, focus.z);

        // Anchor timeline actors relative to world spawn if still near Y=0 demo default
        for actor in &mut self.state.sequence.actors {
            if let Some(first_y) = actor.root_position.y.keys.first()
                && first_y.value < 16.0
                && base_y > 24.0
            {
                for kf in &mut actor.root_position.x.keys {
                    kf.value += base.x;
                }
                for kf in &mut actor.root_position.y.keys {
                    kf.value += base.y;
                }
                for kf in &mut actor.root_position.z.keys {
                    kf.value += base.z;
                }
            }
        }

        if let Some(first_y) = self.state.sequence.camera.position.y.keys.first()
            && first_y.value < 16.0
            && base_y > 24.0
        {
            for kf in &mut self.state.sequence.camera.position.x.keys {
                kf.value += base.x;
            }
            for kf in &mut self.state.sequence.camera.position.y.keys {
                kf.value += base.y;
            }
            for kf in &mut self.state.sequence.camera.position.z.keys {
                kf.value += base.z;
            }
            for kf in &mut self.state.sequence.camera.target.x.keys {
                kf.value += base.x;
            }
            for kf in &mut self.state.sequence.camera.target.y.keys {
                kf.value += base.y;
            }
            for kf in &mut self.state.sequence.camera.target.z.keys {
                kf.value += base.z;
            }
        }

        if self
            .state
            .cinematics
            .lighting
            .lights
            .first()
            .is_some_and(|l| l.position.y < 16.0 && base_y > 24.0)
        {
            for light in &mut self.state.cinematics.lighting.lights {
                light.position += base;
            }
            for emitter in &mut self.state.cinematics.lighting.emitters {
                emitter.position += base;
            }
        }
    }

    fn apply_demo_cinematics_preset(&mut self) {
        self.state.engine_overrides.cinematics_fx = true;
        self.state.cinematics.postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
        self.state.cinematics.postfx.enabled = true;
        self.state.cinematics.postfx.vignette = 0.28;
        self.state.cinematics.postfx.temperature = 0.16;
        self.state.cinematics.postfx.saturation = 1.18;
        for light in &mut self.state.cinematics.lighting.lights {
            light.enabled = true;
            light.volumetric_cone = true;
        }
        for vp in &mut self.state.viewports {
            if !vp.camera_binding.is_ortho() {
                vp.show_postfx = true;
            }
        }
    }

    fn sync_telemetry(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        self.state.telemetry.in_world = bridge.is_in_world();
        if let Some(dir) = bridge.active_world_dir()
            && let Some(folder) = dir.file_name().and_then(|s| s.to_str())
        {
            self.state.telemetry.world_folder = folder.to_owned();
        }
        if let Some(name) = bridge.active_world_name() {
            self.state.telemetry.world_name = name;
        }
        if let Some((pos, yaw, pitch)) = bridge.player_pose() {
            self.state.telemetry.player_pos =
                Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32);
            self.state.telemetry.player_yaw = yaw;
            self.state.telemetry.player_pitch = pitch;
        }
        let ticks = bridge.time_of_day();
        self.state.telemetry.world_time_ticks = ticks;
        self.state.time_of_day = ((ticks.rem_euclid(24_000)) as f32) / 24_000.0;
        self.state.telemetry.mcpr_recording = bridge.is_mcpr_recording();

        if self.frame_counter.is_multiple_of(6) && bridge.is_in_world() {
            self.state.telemetry.entities = bridge
                .list_entities()
                .into_iter()
                .map(|e| LiveEntityEntry {
                    id: e.id,
                    kind: e.kind,
                    custom_name: e.custom_name,
                    pos: Vec3::new(e.position.x as f32, e.position.y as f32, e.position.z as f32),
                    yaw: e.yaw,
                    pitch: e.pitch,
                    is_mob: e.is_mob,
                })
                .collect();
        }
    }

    /// Queues world block edits for smooth, frame-budgeted streaming (eliminates chunk-remesh FPS spikes).
    fn enqueue_block_edits(&mut self, edits: Vec<(IVec3, String)>) {
        self.pending_block_edits.extend(edits);
    }

    /// Flushes up to `budget` queued block edits per frame to keep Horizon locked at 100–120+ FPS.
    fn flush_pending_block_edits(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        budget: usize,
    ) {
        if self.pending_block_edits.is_empty() || !bridge.is_in_world() {
            return;
        }
        let n = self.pending_block_edits.len().min(budget);
        let batch: Vec<(IVec3, String)> = self.pending_block_edits.drain(..n).collect();
        let _ = bridge.bulk_edit_blocks_fast(&batch);
    }

    /// Synchronizes procedural background music with the active Studio showcase & phase.
    fn sync_audio_music_mode(&mut self) {
        let desired = if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
            MusicMode::Off
        } else if self.state.fishing_active {
            MusicMode::RiverFishing
        } else if self.state.sidescroller_active {
            match self.state.sidescroller_engine.phase {
                SideScrollerPhase::Playing | SideScrollerPhase::FlagpoleSlide => {
                    MusicMode::SurferArcade
                }
                SideScrollerPhase::TitleMenu
                | SideScrollerPhase::CourseClear
                | SideScrollerPhase::GameOver => MusicMode::Off,
            }
        } else if self.state.surfer_active {
            match self.state.surfer_engine.phase {
                SurferPhase::IntroCutscene | SurferPhase::Running => MusicMode::SurferArcade,
                SurferPhase::TitleMenu | SurferPhase::BustedByWarden => MusicMode::Off,
            }
        } else if self.state.doom_active {
            match self.state.doom_engine.phase {
                DoomPhase::Playing => MusicMode::DoomMetal,
                DoomPhase::TitleMenu | DoomPhase::Victory | DoomPhase::Dead => MusicMode::Off,
            }
        } else {
            MusicMode::NarrativeAmbient
        };

        if desired != self.current_music_mode {
            self.current_music_mode = desired;
            self.audio.set_music(desired);
        }
    }

    /// Spawns any `DoomFpsEngine` enemies marked `needs_spawn` as real Horizon 26.3 mobs (`NoAI`)
    /// and despawns any killed/reset enemy IDs.
    fn sync_doom_horizon_enemies(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        for dead_id in self.state.doom_engine.drain_dead_to_despawn() {
            let _ = bridge.despawn_entity(dead_id as u32);
        }

        let to_spawn: Vec<(u64, &'static str, &'static str, Vec3, f32)> = self
            .state
            .doom_engine
            .enemies_needing_spawn()
            .into_iter()
            .map(|e| {
                (
                    e.id,
                    e.kind.entity_id(),
                    e.kind.display_name(),
                    e.pos,
                    e.yaw_deg,
                )
            })
            .collect();

        for (enemy_id, mc_kind, display_name, pos, yaw) in to_spawn {
            match bridge.summon_entity(mc_kind, pos.as_dvec3(), Some(display_name)) {
                Ok(host_id) => {
                    let _ = bridge.set_entity_no_ai(host_id, true);
                    let _ = bridge.move_entity(host_id, pos.as_dvec3(), yaw, 0.0);
                    self.state
                        .doom_engine
                        .mark_enemy_spawned(enemy_id, u64::from(host_id));
                }
                Err(err) => {
                    eprintln!("[studio-engine] DOOMCRAFT enemy summon warning ({mc_kind}): {err}");
                }
            }
        }
    }

    /// Drives the live **DOOMCRAFT: Deep Dark** first-person engine at 120 FPS with real Horizon
    /// Zombies, Skeletons, Creepers, and Cyber-Warden Boss!
    fn step_doom_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.doom_active
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
            || !self.world_camera_initialized
        {
            return;
        }

        bridge.set_editor_paused(false);
        self.state.cinematics.postfx.letterbox_aspect = 0.0;
        self.sync_doom_horizon_enemies(bridge);

        // Automated CLI showcase verification (`--doom-autoplay` / `--doom-boss`)
        let mut auto_input: Option<DoomInput> = None;
        if self.config.doom_autoplay_frames > 0 || self.config.doom_capture_boss {
            if self.state.doom_engine.phase == DoomPhase::TitleMenu && self.in_world_frames >= 24 {
                self.state.doom_engine.start_game();
                self.sync_doom_horizon_enemies(bridge);
                if self.config.doom_capture_boss {
                    // Place player dramatically inside Room 4 (Deep Dark Boss Vault) facing Cyber-Warden!
                    let origin = self.state.doom_engine.config.origin;
                    self.state.doom_engine.has_red_keycard = true;
                    self.state.doom_engine.owned_weapons = [true, true, true, true];
                    self.state.doom_engine.cells = 80;
                    self.state.doom_engine.active_weapon = DoomWeaponKind::BfgWardenBuster;
                    self.state.doom_engine.player_pos = Vec3::new(
                        origin.x as f32 + 0.5,
                        origin.y as f32 + 1.0,
                        origin.z as f32 + 42.5,
                    );
                    self.state.doom_engine.player_yaw_deg = 0.0;
                    self.state.doom_engine.player_pitch_deg = -4.0;
                    // Awaken Cyber-Warden Boss and place him right down the vault center!
                    for e in &mut self.state.doom_engine.enemies {
                        if e.kind == DoomEnemyKind::WardenBoss {
                            e.alert = true;
                            e.pos = Vec3::new(
                                origin.x as f32 + 0.5,
                                origin.y as f32 + 1.0,
                                origin.z as f32 + 50.0,
                            );
                            e.yaw_deg = 180.0;
                        }
                    }
                    self.audio.play(StudioSfx::DoomWardenRoar);
                }
            } else {
                self.doom_autoplay_elapsed = self.doom_autoplay_elapsed.saturating_add(1);
                if self.state.doom_engine.phase == DoomPhase::Playing {
                    let mut inp = DoomInput::default();
                    if self.config.doom_capture_boss {
                        // Aim at the Cyber-Warden Boss and fire a glowing BFG-9000 orb!
                        if let Some(boss) = self
                            .state
                            .doom_engine
                            .enemies
                            .iter()
                            .find(|e| e.kind == DoomEnemyKind::WardenBoss && e.alive)
                        {
                            let d = boss.pos - self.state.doom_engine.player_pos;
                            let target_yaw = (-d.x).atan2(d.z).to_degrees();
                            self.state.doom_engine.player_yaw_deg = target_yaw;
                            self.state.doom_engine.player_pitch_deg = -4.0;
                            if self.doom_autoplay_elapsed == 25 || self.doom_autoplay_elapsed == 60
                            {
                                inp.fire_held = true;
                            }
                        }
                    } else {
                        // Walk forward into Room 2 (Tech Hall) and fire Combat Shotgun at nearest enemy!
                        let rel_z =
                            self.state.doom_engine.player_pos.z - self.state.doom_engine.config.origin.z as f32;
                        if rel_z < 12.5 {
                            inp.move_forward = 1.0;
                        }
                        if let Some(target) = self
                            .state
                            .doom_engine
                            .enemies
                            .iter()
                            .filter(|e| e.alive)
                            .min_by(|a, b| {
                                let da = a.pos.distance_squared(self.state.doom_engine.player_pos);
                                let db = b.pos.distance_squared(self.state.doom_engine.player_pos);
                                da.total_cmp(&db)
                            })
                        {
                            let d = target.pos - self.state.doom_engine.player_pos;
                            let target_yaw = (-d.x).atan2(d.z).to_degrees();
                            self.state.doom_engine.player_yaw_deg = target_yaw;
                            self.state.doom_engine.player_pitch_deg = 0.0;
                            if rel_z >= 9.0 && self.doom_autoplay_elapsed >= self.config.doom_autoplay_frames.saturating_sub(14) {
                                inp.fire_held = true;
                            }
                        }
                    }
                    auto_input = Some(inp);
                }
            }
        }

        let input = if let Some(inp) = auto_input {
            inp
        } else {
            let fwd = (if self.doom_keys.w { 1.0 } else { 0.0 })
                - (if self.doom_keys.s { 1.0 } else { 0.0 });
            let strafe = (if self.doom_keys.d { 1.0 } else { 0.0 })
                - (if self.doom_keys.a { 1.0 } else { 0.0 });
            let inp = DoomInput {
                move_forward: fwd,
                move_strafe: strafe,
                turn_left: self.doom_keys.turn_left,
                turn_right: self.doom_keys.turn_right,
                yaw_delta_deg: self.doom_yaw_accum,
                pitch_delta_deg: self.doom_pitch_accum,
                fire_held: self.doom_keys.fire_key || self.doom_keys.fire_mouse,
                select_weapon: self.doom_select_weapon.take(),
                weapon_wheel_delta: std::mem::take(&mut self.doom_wheel_delta),
                sprint_held: self.doom_keys.sprint,
            };
            self.doom_yaw_accum = 0.0;
            self.doom_pitch_accum = 0.0;
            inp
        };

        let origin = self.state.doom_engine.config.origin;
        let pre_boss_hp = self
            .state
            .doom_engine
            .active_boss()
            .map_or(0.0, |b| b.hp);

        let events = self.state.doom_engine.step(dt, input, |cell| {
            // Fast O(1) collision against both E1M1 architecture & live Horizon blocks
            if cell.y <= origin.y {
                return true;
            }
            bridge.is_block_solid(cell)
        });

        // Sync real Horizon player pose & all alive Horizon enemy mobs (100% NON-BLOCKING at 120 FPS!)
        let p = self.state.doom_engine.player_pos;
        let vel = self.state.doom_engine.player_vel / 20.0;
        bridge.set_player_pose(
            p.as_dvec3(),
            self.state.doom_engine.player_yaw_deg,
            self.state.doom_engine.player_pitch_deg,
            Some(vel.as_dvec3()),
        );

        for dead_id in self.state.doom_engine.drain_dead_to_despawn() {
            let _ = bridge.despawn_entity(dead_id as u32);
        }

        for enemy in &self.state.doom_engine.enemies {
            if enemy.alive
                && let Some(hid) = enemy.host_entity_id
            {
                let _ = bridge.move_entity(hid as u32, enemy.pos.as_dvec3(), enemy.yaw_deg, 0.0);
            }
        }

        // Release mouse cleanly when Victory/Dead/TitleMenu screen appears so Play Again is clickable
        if self.state.doom_engine.phase != DoomPhase::Playing && self.play_cursor_captured {
            self.play_cursor_captured = false;
            bridge.set_cursor_captured(false);
            self.doom_keys = DoomHeldKeys::default();
        }

        // Trigger crisp procedural DOOMCRAFT SFX!
        if let Some(weapon) = events.fired_weapon {
            match weapon {
                DoomWeaponKind::ChainsawAxe => self.audio.play(StudioSfx::DoomChainsaw),
                DoomWeaponKind::CombatShotgun => self.audio.play(StudioSfx::DoomShotgun),
                DoomWeaponKind::SculkPlasma => self.audio.play(StudioSfx::DoomPlasma),
                DoomWeaponKind::BfgWardenBuster => self.audio.play(StudioSfx::DoomBfg),
            }
        }
        if events.weapon_switched.is_some() {
            self.audio.play(StudioSfx::UiClick);
        }
        if events.enemy_hit {
            self.audio.play(StudioSfx::DoomEnemyHit);
        }
        if events.enemies_killed > 0 {
            self.audio.play(if events.boss_defeated {
                StudioSfx::DoomWardenRoar
            } else if self.frame_counter.is_multiple_of(2) {
                StudioSfx::DoomZombieDie
            } else {
                StudioSfx::DoomSkeletonDie
            });
        }
        let creeper_fusing = self.state.doom_engine.any_creeper_fusing();
        if creeper_fusing && !self.doom_creeper_was_fusing {
            self.audio.play(StudioSfx::DoomCreeperHiss);
        }
        self.doom_creeper_was_fusing = creeper_fusing;
        if events.creeper_exploded {
            self.audio.play(StudioSfx::DoomCreeperExplode);
        }
        if events.boss_awakened {
            self.audio.play(StudioSfx::DoomWardenRoar);
        }
        if events.pickup_collected.is_some() || events.red_door_unlocked {
            self.audio.play(StudioSfx::DoomPickup);
        }
        if events.player_hurt {
            self.audio.play(StudioSfx::DoomPlayerHurt);
        }
        if events.player_died {
            self.audio.play(StudioSfx::DoomPlayerDie);
        }
        if events.victory {
            self.audio.play(StudioSfx::DoomVictory);
        }
        self.doom_last_boss_hp = pre_boss_hp;
    }

    /// Drives the live **Minecraft Surfer** infinite 3-lane runner at 120 FPS:
    /// permanent Start Plaza, cinematic Warden intro cutscene, chunk-gated dynamic streaming,
    /// non-blocking Warden steering, and procedural stereo audio!
    fn step_surfer_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.surfer_active
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
            || !self.world_camera_initialized
        {
            return;
        }

        bridge.set_editor_paused(false);

        // Automated showcase verification (`--surfer-intro`, `--surfer-autoplay`, `--surfer-bust`)
        if self.config.surfer_capture_intro {
            if self.state.surfer_engine.phase == SurferPhase::TitleMenu
                && self.in_world_frames >= 25
            {
                self.state.surfer_engine.start_run();
            } else if self.state.surfer_engine.phase == SurferPhase::IntroCutscene {
                self.surfer_autoplay_elapsed = self.surfer_autoplay_elapsed.saturating_add(1);
            }
        } else if self.config.surfer_autoplay_frames > 0 {
            if self.state.surfer_engine.phase == SurferPhase::TitleMenu
                && self.in_world_frames >= 25
            {
                self.state.surfer_engine.start_run();
                self.state.surfer_engine.skip_intro_to_running();
            } else {
                self.surfer_autoplay_elapsed = self.surfer_autoplay_elapsed.saturating_add(1);
                if self.state.surfer_engine.phase == SurferPhase::Running {
                    if self.config.surfer_trigger_bust
                        && self.surfer_autoplay_elapsed
                            >= self.config.surfer_autoplay_frames.saturating_sub(14)
                    {
                        self.state.surfer_engine.phase = SurferPhase::BustedByWarden;
                        self.state.surfer_engine.warden_distance = 1.6;
                        self.state.surfer_engine.warden_pos = Vec3::new(
                            self.state.surfer_engine.player_x,
                            self.state.surfer_engine.track_surface_y(),
                            self.state.surfer_engine.player_z - 1.6,
                        );
                        self.state.surfer_engine.hit_flash = 0.75;
                        self.state.surfer_engine.best_score = self
                            .state
                            .surfer_engine
                            .best_score
                            .max(self.state.surfer_engine.score);
                    } else {
                        self.feed_smart_surfer_autopilot();
                    }
                } else if !self.config.surfer_trigger_bust
                    && self.state.surfer_engine.phase == SurferPhase::BustedByWarden
                {
                    self.state.surfer_engine.phase = SurferPhase::Running;
                    self.state.surfer_engine.warden_distance = 5.0;
                    self.state.surfer_engine.stumble_timer = 0.0;
                }
            }
        }

        match self.state.surfer_engine.phase {
            SurferPhase::TitleMenu => {
                // Keep dynamic track pre-streamed into loaded chunks while idle on Start Plaza
                let delta = self
                    .state
                    .surfer_engine
                    .stream_segments_if_loaded(|cx, cz| bridge.is_chunk_loaded(cx, cz));
                if !delta.place_blocks.is_empty() {
                    self.enqueue_block_edits(delta.place_blocks);
                }
                let p = self.state.surfer_engine.player_pos();
                let pyaw = self.state.surfer_engine.player_yaw();
                bridge.set_player_pose(p.as_dvec3(), pyaw, 0.0, Some(DVec3::ZERO));
                if let Some(wid) = self.surfer_warden_entity_id {
                    let _ = bridge.move_entity(
                        wid,
                        self.state.surfer_engine.warden_pos.as_dvec3(),
                        0.0,
                        0.0,
                    );
                }
            }
            SurferPhase::IntroCutscene | SurferPhase::Running => {
                let mut input = std::mem::take(&mut self.surfer_input);
                input.duck_held = self.surfer_duck_held;
                if self.surfer_duck_held
                    && !self.surfer_duck_was_held
                    && self.state.surfer_engine.phase == SurferPhase::Running
                {
                    self.audio.play(StudioSfx::DuckSlide);
                }
                self.surfer_duck_was_held = self.surfer_duck_held;

                let (delta, events) = self
                    .state
                    .surfer_engine
                    .step_with_chunks(dt, input, |cx, cz| bridge.is_chunk_loaded(cx, cz));

                if !delta.place_blocks.is_empty() {
                    self.enqueue_block_edits(delta.place_blocks);
                }
                if !delta.clear_blocks.is_empty() {
                    self.enqueue_block_edits(delta.clear_blocks);
                }

                let p = self.state.surfer_engine.player_pos();
                let pyaw = self.state.surfer_engine.player_yaw();
                let vel = if self.state.surfer_engine.phase == SurferPhase::Running
                    || self.state.surfer_engine.intro_timer >= 1.4
                {
                    DVec3::new(
                        0.0,
                        f64::from(self.state.surfer_engine.vel_y) / 20.0,
                        f64::from(self.state.surfer_engine.speed) / 20.0,
                    )
                } else {
                    DVec3::new(0.0, f64::from(self.state.surfer_engine.vel_y) / 20.0, 0.0)
                };
                bridge.set_player_pose(p.as_dvec3(), pyaw, 0.0, Some(vel));

                if let Some(wid) = self.surfer_warden_entity_id {
                    let _ = bridge.move_entity(
                        wid,
                        self.state.surfer_engine.warden_pos.as_dvec3(),
                        0.0,
                        0.0,
                    );
                }

                self.state.ui_config.hud.score_value =
                    self.state.surfer_engine.score.min(u64::from(u32::MAX)) as u32;
                self.state.ui_config.hud.coins_value = self.state.surfer_engine.coins_collected;
                self.state.ui_config.hud.speed_value = self.state.surfer_engine.speed;

                // Zero-latency procedural stereo SFX (NEVER blocks render thread!)
                if events.warden_roar {
                    self.audio.play(StudioSfx::WardenRoar);
                }
                if events.startled {
                    self.audio.play(StudioSfx::StartleSting);
                }
                if events.lane_changed {
                    self.audio.play(StudioSfx::LaneSwipe);
                }
                if events.jumped {
                    self.audio.play(StudioSfx::Jump);
                }
                if events.collected_coins > 0 {
                    self.audio.play(StudioSfx::CoinPickup);
                }
                if events.stumbled {
                    self.audio.play(StudioSfx::StumbleCrash);
                    self.audio.play(StudioSfx::WardenRoar);
                }
                if events.busted {
                    self.audio.play(StudioSfx::BustedAlarm);
                }
            }
            SurferPhase::BustedByWarden => {
                let p = self.state.surfer_engine.player_pos();
                bridge.set_player_pose(p.as_dvec3(), 180.0, 0.0, Some(DVec3::ZERO));
                if let Some(wid) = self.surfer_warden_entity_id {
                    let _ = bridge.move_entity(
                        wid,
                        self.state.surfer_engine.warden_pos.as_dvec3(),
                        0.0,
                        0.0,
                    );
                }
            }
        }
    }

    /// Simple lookahead autopilot used exclusively during automated `--surfer-autoplay` verification
    /// so the runner cleanly dodges trains, jumps over hurdles, and collects coins in real time.
    fn feed_smart_surfer_autopilot(&mut self) {
        let eng = &self.state.surfer_engine;
        let pz = eng.player_z;
        let lane = eng.player_lane;

        let danger_in_lane = |l: i8| -> Option<&SurferObstacleKind> {
            eng.obstacles
                .iter()
                .find(|o| o.lane == l && o.z_end > pz - 0.5 && o.z_start < pz + 11.0)
                .map(|o| &o.kind)
        };

        if let Some(kind) = danger_in_lane(lane) {
            match kind {
                SurferObstacleKind::LowHurdle if eng.grounded => {
                    self.surfer_input.jump_pressed = true;
                }
                SurferObstacleKind::OverheadArch => {
                    self.surfer_duck_held = true;
                }
                SurferObstacleKind::TrainCar { has_ramp: true, .. } => {}
                _ => {
                    // Pick safest lane across all 3 lanes (`[-1, 0, 1]`)
                    if lane < 1 && danger_in_lane(lane + 1).is_none() {
                        self.surfer_input.move_left_pressed = true;
                    } else if lane > -1 && danger_in_lane(lane - 1).is_none() {
                        self.surfer_input.move_right_pressed = true;
                    } else if lane == -1 && danger_in_lane(1).is_none() {
                        self.surfer_input.move_left_pressed = true;
                    } else if lane == 1 && danger_in_lane(-1).is_none() {
                        self.surfer_input.move_right_pressed = true;
                    }
                }
            }
        } else {
            self.surfer_duck_held = false;
            // Steer gently toward an upcoming coin if its lane is clear
            if self.frame_counter.is_multiple_of(18)
                && let Some(coin) = eng
                    .coins
                    .iter()
                    .find(|c| !c.collected && c.pos.z > pz + 4.0 && c.pos.z < pz + 16.0)
                && coin.lane != lane
                && danger_in_lane(coin.lane).is_none()
            {
                if coin.lane > lane {
                    self.surfer_input.move_left_pressed = true;
                } else {
                    self.surfer_input.move_right_pressed = true;
                }
            }
        }
    }

    /// Polls walk-in Trigger Zones and `[E]` Interactive Markers against the real Minecraft player.
    fn step_narrative_play_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        if self.state.surfer_active
            || self.state.doom_active
            || self.state.fishing_active
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
        {
            self.state.active_interaction_prompt = None;
            return;
        }

        // Auto-release mouse capture whenever a Dialogue, Menu, RPG Inventory, Shop, or Pause menu opens!
        let ui_needs_cursor = self.state.has_open_dialogue()
            || self.state.show_main_menu
            || self.state.rpg_inventory_open
            || self.state.rpg_active_shop.is_some()
            || self.state.standalone_pause_open;
        if ui_needs_cursor && self.play_cursor_captured {
            self.play_cursor_captured = false;
            bridge.set_cursor_captured(false);
        }

        let Some((pos, _, _)) = bridge.player_pose() else {
            return;
        };
        let p = Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32);

        // Smoothly orient static friendly Horizon NPCs (Villagers / Traders) toward the nearby player
        // with a deadband (> 2 deg) so stationary entities never micro-jitter.
        for (_, entity_id, npc_pos, last_yaw) in &mut self.narrative_npc_entities {
            let delta = p - *npc_pos;
            let dist_sq = delta.x * delta.x + delta.z * delta.z;
            if dist_sq > 0.25 && dist_sq < 64.0 {
                let desired_yaw = (-delta.x).atan2(delta.z).to_degrees();
                let mut diff = (desired_yaw - *last_yaw).rem_euclid(360.0);
                if diff > 180.0 {
                    diff -= 360.0;
                }
                if diff.abs() > 2.0 {
                    *last_yaw += diff * 0.18;
                    let _ = bridge.move_entity(*entity_id, npc_pos.as_dvec3(), *last_yaw, 0.0);
                }
            }
        }

        // Smoothly orient stationary friendly RPG NPCs (e.g. Elder Rowan, Village Apothecary, Vale Sentinel)
        // toward the nearby player so they face you welcomingly rather than standing sideways/away.
        if let Some(sess) = &self.state.rpg_session {
            for (agent_id, &entity_id) in &self.rpg_agent_entities {
                let Some(ag) = sess.agents.get(agent_id) else {
                    continue;
                };
                if !ag.alive || ag.fsm.is_some() {
                    continue;
                }
                let npc_pos = Vec3::from_array(ag.pos);
                let delta = p - npc_pos;
                let dist_sq = delta.x * delta.x + delta.z * delta.z;
                if dist_sq > 0.25 && dist_sq < 100.0 {
                    let desired_yaw = (-delta.x).atan2(delta.z).to_degrees();
                    let last_yaw = self
                        .rpg_static_npc_yaw
                        .entry(agent_id.clone())
                        .or_insert(desired_yaw);
                    let mut diff = (desired_yaw - *last_yaw).rem_euclid(360.0);
                    if diff > 180.0 {
                        diff -= 360.0;
                    }
                    if diff.abs() > 2.0 {
                        *last_yaw += diff * 0.18;
                        let _ = bridge.move_entity(entity_id, npc_pos.as_dvec3(), *last_yaw, 0.0);
                    }
                }
            }
        }

        // 1. Walk-in Zone Triggers & Auto-Command Triggers
        let fired = self.state.npc_world.poll_zone_triggers(p);
        for inter in fired {
            if !inter.event_name.is_empty() {
                self.state.dispatch_live_mc_event(LogicEvent::TriggerEnter {
                    zone: inter.event_name.clone(),
                    entity: "player".to_owned(),
                });
            }
            if inter.has_actions() {
                self.state
                    .execute_trigger_actions(&inter.actions, inter.position);
            }
            if inter.has_mc_command() {
                let _ = bridge.run_command_async(&inter.mc_command);
            }
            if inter.has_rhai_snippet() {
                let effects = self.state.scripts.eval_snippet(&inter.rhai_snippet);
                self.state.apply_script_effects(effects);
            }
        }

        // 2. Collect RPG / Narrative collectible relics on walk-over
        for item in &mut self.state.collectibles {
            if item.try_collect(p, 1.45) {
                self.state.ui_config.hud.coins_value =
                    self.state.ui_config.hud.coins_value.saturating_add(1);
                self.state.ui_config.hud.score_value = self
                    .state
                    .ui_config
                    .hud
                    .score_value
                    .saturating_add(item.points);
                let _ = bridge.run_command_async(
                    "playsound minecraft:entity.experience_orb.pickup master @p ~ ~ ~ 0.8 1.2",
                );
            }
        }

        // 3. Nearest Interaction Prompt (formatted cleanly with the active InteractKey badge `[F]`/`[E]`)
        if !self.state.has_open_dialogue()
            && !self.state.rpg_inventory_open
            && self.state.rpg_active_shop.is_none()
            && !self.state.standalone_pause_open
        {
            self.state.active_interaction_prompt = self
                .state
                .npc_world
                .nearest_prompt_interaction(p)
                .map(|(_, inter)| {
                    self.state
                        .engine_overrides
                        .format_interaction_prompt(&inter.label)
                });
        } else {
            self.state.active_interaction_prompt = None;
        }
    }

    /// Executes the nearest `[E]` interaction when the player presses `E` in Play Mode.
    fn trigger_nearest_interaction(&mut self, bridge: &mut StudioGameBridge<'_, '_>) -> bool {
        let Some((pos, _, _)) = bridge.player_pose() else {
            return false;
        };
        let p = Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32);
        let Some((idx, _)) = self.state.npc_world.nearest_prompt_interaction(p) else {
            return false;
        };
        let inter = self.state.npc_world.interactions[idx].clone();
        if inter.one_shot {
            self.state.npc_world.interactions[idx].triggered = true;
        }

        match &inter.kind {
            InteractionKind::NpcTalk { npc_name } => {
                self.state.interact_with_npc(npc_name);
                if self.state.has_open_dialogue() {
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                }
            }
            InteractionKind::PickupItem { item_id, count } => {
                let _ = bridge.run_command_async(&format!("give @p {item_id} {count}"));
            }
            InteractionKind::InspectPoint
            | InteractionKind::ZoneTrigger
            | InteractionKind::CommandTrigger { .. } => {
                if !inter.event_name.is_empty() {
                    self.state.dispatch_live_mc_event(LogicEvent::TriggerEnter {
                        zone: inter.event_name.clone(),
                        entity: "player".to_owned(),
                    });
                }
            }
        }
        if inter.has_actions() {
            self.state
                .execute_trigger_actions(&inter.actions, inter.position);
        }
        if inter.has_mc_command() {
            let _ = bridge.run_command_async(&inter.mc_command);
        }
        if inter.has_rhai_snippet() {
            let effects = self.state.scripts.eval_snippet(&inter.rhai_snippet);
            self.state.apply_script_effects(effects);
        }
        true
    }

    /// Drives **Riverfront Fishing (Stardew Horizon Edition)** at 120 FPS:
    /// wooden boat-row intro, 3rd-person over-the-shoulder cast/bobber, Stardew vertical fishing bar,
    /// Catch Celebration camera swing + 3D held fish, and cozy audio SFX!
    fn step_fishing_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.fishing_active
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
            || !self.world_camera_initialized
        {
            return;
        }
        bridge.set_editor_paused(false);

        let any_demo = self.config.fishing_capture_intro
            || self.config.fishing_capture_reel
            || self.config.fishing_capture_catch;
        if any_demo && self.in_world_frames >= 24 {
            if self.state.fishing_engine.phase == FishingPhase::TitleMenu {
                if self.config.fishing_capture_intro {
                    self.state.fishing_engine.start_fishing();
                    // Start near 0.25s so by settle frame 95 we capture right at mid-row (~0.95s)
                    // in the cinematic 3/4 front-side rowing angle with active oar strokes & splashes!
                    self.state.fishing_engine.intro_timer = 0.25;
                } else if self.config.fishing_capture_reel {
                    self.state.fishing_engine.skip_intro_to_ready();
                    let eng = &mut self.state.fishing_engine;
                    // Run authentic cast -> splash -> bite -> hook transitions so bobber lands at z ~ +10!
                    eng.cast_charging = true;
                    eng.cast_power = 0.78;
                    eng.step(
                        0.016,
                        FishingInput {
                            action_released: true,
                            ..Default::default()
                        },
                    );
                    for _ in 0..45 {
                        eng.step(0.02, FishingInput::default());
                    }
                    eng.wait_timer = eng.bite_delay_s + 0.1;
                    eng.step(0.02, FishingInput::default());
                    eng.step(
                        0.02,
                        FishingInput {
                            action_pressed: true,
                            action_held: true,
                            ..Default::default()
                        },
                    );
                    eng.phase = FishingPhase::ReelingMinigame;
                    eng.active_fish = FishSpecies::GoldenSalmon;
                    eng.bar_bottom = 0.36;
                    eng.fish_pos = 0.48;
                    eng.fish_target = 0.54;
                    eng.progress = 0.62;
                    eng.fish_in_bar = true;
                } else if self.config.fishing_capture_catch {
                    self.state.fishing_engine.skip_intro_to_ready();
                    let eng = &mut self.state.fishing_engine;
                    eng.phase = FishingPhase::CatchCelebration;
                    eng.celebration_timer = 1.15;
                    eng.active_fish = FishSpecies::DiamondLeviathan;
                    eng.total_catches = 3;
                    eng.total_gold = 1580;
                    eng.best_lengths_cm.insert(FishSpecies::RiverCod, 44);
                    eng.best_lengths_cm.insert(FishSpecies::GoldenSalmon, 78);
                    eng.best_lengths_cm.insert(FishSpecies::DiamondLeviathan, 148);
                    eng.last_catch = Some(studio_gameplay::CatchRecord {
                        species: FishSpecies::DiamondLeviathan,
                        length_cm: 148,
                        gold_earned: 1200,
                        new_record: true,
                    });
                }
            } else {
                self.fishing_demo_elapsed = self.fishing_demo_elapsed.saturating_add(1);
                if self.config.fishing_capture_reel
                    && self.state.fishing_engine.phase == FishingPhase::ReelingMinigame
                {
                    let eng = &self.state.fishing_engine;
                    let bar_mid = eng.bar_bottom + eng.bar_height * 0.5;
                    self.fishing_action_held = eng.fish_pos > bar_mid - 0.02;
                }
            }
        }

        let input = FishingInput {
            action_held: self.fishing_action_held,
            action_pressed: std::mem::take(&mut self.fishing_action_pressed),
            action_released: std::mem::take(&mut self.fishing_action_released),
            look_yaw_delta: std::mem::take(&mut self.fishing_yaw_nudge),
        };
        let events = self.state.fishing_engine.step(dt, input);

        // Sync real Horizon player standing inside the wooden boat (non-blocking 120 FPS!)
        let p = self.state.fishing_engine.player_pos();
        let yaw = self.state.fishing_engine.player_yaw();
        let pitch = match self.state.fishing_engine.phase {
            FishingPhase::CatchCelebration => -14.0,
            _ => 8.0,
        };
        bridge.set_player_pose(p.as_dvec3(), yaw, pitch, Some(DVec3::ZERO));

        if events.row_stroke {
            self.audio.play(StudioSfx::RowOar);
        }
        if events.cast_launched {
            self.audio.play(StudioSfx::FishCast);
        }
        if events.water_splash {
            self.audio.play(StudioSfx::WaterSplash);
        }
        if events.fish_bite {
            self.audio.play(StudioSfx::FishBite);
        }
        if events.reel_tick {
            self.audio.play(StudioSfx::ReelClick);
        }
        if events.fish_caught.is_some() {
            self.audio.play(StudioSfx::CatchFanfare);
        }
        if events.fish_escaped {
            self.audio.play(StudioSfx::FishEscaped);
        }
    }

    /// Spawns or updates all live real Minecraft 26.3 enemies for the 2D Side-Scroller.
    fn sync_sidescroller_horizon_enemies(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let mut to_despawn: Vec<u32> = Vec::new();
        for enemy in &self.state.sidescroller_engine.enemies {
            if !enemy.alive {
                if let Some(eid) = self.sidescroller_enemy_entities.remove(&enemy.id) {
                    to_despawn.push(eid);
                }
                continue;
            }
            let yaw = if enemy.facing_right { -90.0 } else { 90.0 };
            if let Some(&eid) = self.sidescroller_enemy_entities.get(&enemy.id) {
                let _ = bridge.move_entity(eid, enemy.pos.as_dvec3(), yaw, 0.0);
            } else if let Ok(eid) = bridge.summon_entity(
                enemy.kind.mc_entity_id(),
                enemy.pos.as_dvec3(),
                Some(enemy.kind.display_name()),
            ) {
                let _ = bridge.set_entity_no_ai(eid, true);
                let _ = bridge.move_entity(eid, enemy.pos.as_dvec3(), yaw, 0.0);
                self.sidescroller_enemy_entities.insert(enemy.id, eid);
            }
        }
        for eid in to_despawn {
            let _ = bridge.despawn_entity(eid);
        }
    }

    /// Steps the reusable **Emerald Kingdom 2D** orthographic Mario-style Side-Scroller engine
    /// against live real Minecraft 26.3 blocks (`bridge.is_block_solid`), syncing real mobs and
    /// live `?` Lucky Block / Brick mutations!
    fn step_sidescroller_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.sidescroller_active
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
            || self.state.standalone_pause_open
        {
            return;
        }
        bridge.set_editor_paused(false);

        if self.config.sidescroller_autoplay_frames > 0
            && self.state.sidescroller_engine.phase == SideScrollerPhase::TitleMenu
        {
            self.state.sidescroller_engine.start_run();
        }

        let mut input = self.sidescroller_input;
        self.sidescroller_input.jump_just_pressed = false;
        self.sidescroller_input.jump_just_released = false;

        // Deterministic CLI autoplay demo for GPU verification screenshots
        if self.config.sidescroller_autoplay_frames > 0
            && self.state.sidescroller_engine.phase == SideScrollerPhase::Playing
        {
            self.sidescroller_autoplay_elapsed =
                self.sidescroller_autoplay_elapsed.saturating_add(1);
            let f = self.sidescroller_autoplay_elapsed;
            input.move_right = f < self.config.sidescroller_autoplay_frames;
            input.sprint = false;
            let want_jump = (22..=34).contains(&f) || (56..=68).contains(&f);
            input.jump_just_pressed = f == 22 || f == 56;
            input.jump_just_released = f == 35 || f == 69;
            input.jump_held = want_jump;
        }

        let lookahead = self.state.engine_overrides.sidescroller_lookahead;
        let events = self
            .state
            .sidescroller_engine
            .tick(dt, input, lookahead, |cell| bridge.is_block_solid(cell));

        if !events.block_edits.is_empty() {
            let _ = bridge.bulk_edit_blocks_fast(&events.block_edits);
        }

        // Steer real Minecraft 26.3 Steve player model cleanly along the 2D X/Y plane
        let pos = self.state.sidescroller_engine.player_pos;
        let vel = self.state.sidescroller_engine.player_vel;
        let yaw = self.state.sidescroller_engine.visual_yaw_deg;
        // PlayerMotion::velocity is in blocks/tick (1/20 s) so Horizon animates real running legs!
        bridge.set_player_pose(pos.as_dvec3(), yaw, 0.0, Some((vel * 0.05).as_dvec3()));

        self.sync_sidescroller_horizon_enemies(bridge);

        // Crisp procedural arcade sound effects
        if events.jumped {
            self.audio.play(StudioSfx::Jump);
        }
        if events.bounced {
            self.audio.play_with_gain(StudioSfx::Jump, 1.15);
        }
        if events.coin_collected {
            self.audio.play(StudioSfx::CoinPickup);
        }
        if events.powerup_collected {
            self.audio.play(StudioSfx::TriggerChime);
        }
        if events.lucky_block_hit {
            self.audio.play(StudioSfx::DoomPickup);
        }
        if events.brick_broken {
            self.audio.play(StudioSfx::BlockBreak);
        }
        if events.enemy_stomped {
            self.audio.play(StudioSfx::DoomEnemyHit);
        }
        if events.player_hurt {
            self.audio.play(StudioSfx::StumbleCrash);
        }
        if events.flagpole_grabbed || events.course_cleared {
            self.audio.play(StudioSfx::CatchFanfare);
        }
        if events.game_over {
            self.audio.play(StudioSfx::BustedAlarm);
        }
    }

    /// Steps the configurable rigid-body block & articulated 6-limb Ragdoll Physics World
    /// against real Horizon Minecraft 26.3 solid blocks.
    fn step_physics_runtime(&mut self, bridge: &StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.physics_world.config.enabled || !bridge.is_in_world() {
            return;
        }
        let events = self
            .state
            .physics_world
            .step(dt, |cell| bridge.is_block_solid(cell));
        if events.impacts > 0 && events.max_impact_speed > 2.2 {
            let gain = (events.max_impact_speed / 12.0).clamp(0.25, 0.95);
            self.audio.play_with_gain(StudioSfx::PhysicsThud, gain);
        }
        if self.config.demo_physics {
            self.physics_demo_elapsed = self.physics_demo_elapsed.saturating_add(1);
        }
    }

    /// Deterministic CLI demo staging for `--rpg-autoplay <step>` GPU verification screenshots.
    fn run_rpg_autoplay_demo(&mut self, bridge: &mut StudioGameBridge<'_, '_>, step: &str) {
        match step.trim().to_ascii_lowercase().as_str() {
            "quest_started" => {
                if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
                    self.state.enter_play_mode();
                }
                let spawn = Vec3::new(0.5, 64.0, -4.5);
                bridge.set_player_pose(spawn.as_dvec3(), 0.0, 5.0, Some(DVec3::ZERO));
                self.state.dispatch_live_mc_event(LogicEvent::NpcInteract {
                    npc: "Elder Rowan".to_string(),
                });
                // Stop cutscene so the Play HUD stat bars + quest tracker stay front-and-center
                self.state.cutscene.stop();
                self.state.last_cutscene_frame = None;
                runtime_bridge::push_toast(&mut self.state, "Quest Updated: Enter the Restless Crypt!");
            }
            "combat" => {
                if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
                    self.state.enter_play_mode();
                }
                // Place player inside Crypt Courtyard (safely past return portal at z=25)
                // facing 3 charging FSM zombies with live floating 3D HP bars!
                let crypt_p = Vec3::new(0.5, 64.0, 28.2);
                bridge.set_player_pose(crypt_p.as_dvec3(), 0.0, 6.0, Some(DVec3::ZERO));
                bridge.set_time_of_day(18000);
                self.state.portal_cooldown_s = 3.0;
                self.state.telemetry.player_pos = crypt_p;
                let mut repositioned: Vec<(String, Vec3)> = Vec::new();
                if let Some(sess) = &mut self.state.rpg_session {
                    let mut z_idx = 0usize;
                    for agent in sess.agents.values_mut() {
                        if agent.prefab == "zombie_grunt" {
                            let x = -2.4 + z_idx as f32 * 2.4;
                            let z = 33.8 + (z_idx % 2) as f32 * 1.4;
                            agent.pos = [x, 64.0, z];
                            if let Some(fsm) = &mut agent.fsm {
                                fsm.pos = [x, 64.0, z];
                            }
                            agent.stats.values.insert(
                                "hp".to_string(),
                                match z_idx {
                                    0 => 18.0,
                                    1 => 11.0,
                                    _ => 15.0,
                                },
                            );
                            repositioned.push((agent.id.clone(), Vec3::new(x, 64.0, z)));
                            z_idx += 1;
                        }
                    }
                    let proj = self.state.rpg_project.clone();
                    let _ = sess.tick(&proj, crypt_p.to_array(), 0.12);
                }
                for (agent_id, pos) in repositioned {
                    if let Some(&entity_id) = self.rpg_agent_entities.get(&agent_id) {
                        let to_p = crypt_p - pos;
                        let yaw = (-to_p.x).atan2(to_p.z).to_degrees();
                        let _ = bridge.move_entity(entity_id, pos.as_dvec3(), yaw, 0.0);
                    }
                }
                runtime_bridge::push_toast(&mut self.state, "Crypt Ambush! Defeat 3 Zombies");
            }
            "loot" => {
                if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
                    self.state.enter_play_mode();
                }
                runtime_bridge::apply_rpg_command(
                    &mut self.state,
                    RpgCommand::GiveItem {
                        item: "health_potion".to_string(),
                        count: 3,
                    },
                );
                runtime_bridge::apply_rpg_command(
                    &mut self.state,
                    RpgCommand::GiveItem {
                        item: "ancient_relic".to_string(),
                        count: 1,
                    },
                );
                runtime_bridge::apply_rpg_command(
                    &mut self.state,
                    RpgCommand::GiveItem {
                        item: "iron_sword".to_string(),
                        count: 1,
                    },
                );
                self.state.rpg_inventory_open = true;
            }
            "cutscene_1.2s" => {
                if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
                    self.state.enter_play_mode();
                }
                let pose = runtime_bridge::current_gameplay_camera_pose(&self.state);
                let doc = self.state.sequencer.clone();
                self.state.cutscene.start(&doc, "crypt_reveal", pose);
                // Advance cleanly to 1.2s mid-cutscene with active letterbox + Elder subtitle!
                for _ in 0..24 {
                    self.state.tick_runtime(0.05);
                }
            }
            "crypt" => {
                if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
                    self.state.enter_play_mode();
                }
                runtime_bridge::execute_load_scene(&mut self.state, "crypt", "crypt_gate");
                self.state.screen_fade_black = 0.0;
                self.state.screen_fade_target = 0.0;
                self.state.cinematics.postfx.fade_black = 0.0;
                bridge.set_time_of_day(18000);
                bridge.set_player_pose(DVec3::new(0.5, 64.0, 27.5), 0.0, 4.0, Some(DVec3::ZERO));
            }
            "shop" => {
                if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
                    self.state.enter_play_mode();
                }
                runtime_bridge::apply_rpg_command(
                    &mut self.state,
                    RpgCommand::ModifyStat {
                        target: "player".to_string(),
                        stat: "gold".to_string(),
                        delta: 145.0,
                    },
                );
                if let Some(first_shop) = self.state.rpg_project.shops.first() {
                    self.state.rpg_active_shop = Some(first_shop.id.clone());
                }
            }
            "play_then_stop" => {
                self.state.enter_play_mode();
                self.state.apply_logic_effects(vec![
                    LogicEffect::MoveNpc {
                        npc: "Elder Rowan".to_string(),
                        target: [6.0, 64.0, 6.0],
                        speed: 5.0,
                    },
                    LogicEffect::PlaceBlock {
                        pos: [1, 64, 1],
                        state: "minecraft:gold_block".to_string(),
                    },
                ]);
                self.state.tick_runtime(0.1);
                self.process_commands(bridge);
                self.state.exit_play_mode();
                self.process_commands(bridge);
                self.state.set_workspace(Workspace::Game);
                self.state.focus_tab(StudioTab::LiveVariables);
            }
            "undo_demo" => {
                self.state.set_workspace(Workspace::Build);
                // Record 3 clean document edits, then undo 1 so both Undo & Redo stacks populate!
                self.state.begin_doc_edit("Move Elder Rowan");
                if let Some(rig) = self.state.sequence.actors.first_mut() {
                    rig.root_position.set_key(0.0, Vec3::new(-3.0, 64.0, 3.0), studio_timeline::Interpolation::Linear);
                }
                self.state.commit_doc_edit();

                self.state.begin_doc_edit("Adjust Portal Light");
                if let Some(l) = self.state.cinematics.lighting.lights.first_mut() {
                    l.intensity = 3.6;
                }
                self.state.commit_doc_edit();

                self.state.begin_doc_edit("Update Quest Gold Reward");
                if let Some(q) = self.state.rpg_project.quests.first_mut() {
                    q.title = "The Restless Crypt (Heroic)".to_string();
                }
                self.state.commit_doc_edit();

                self.state.universal_undo();
                self.state.undo_history_popup_open = true;
            }
            _ => {}
        }
    }

    /// Steps smooth real-time GPU PostFX transitions (e.g. Color → B&W Noir) and
    /// accelerated Day/Night sky transitions without interrupting gameplay!
    fn step_realtime_transitions(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if let Some(tr) = &mut self.postfx_transition {
            let (stack, finished) = tr.step(dt);
            self.state.cinematics.postfx = stack;
            self.state.cinematics.postfx.enabled = true;
            if finished {
                self.postfx_transition = None;
            }
        }
        if let Some(tr) = &mut self.time_transition {
            let (ticks, finished) = tr.step(dt);
            bridge.set_time_of_day(ticks);
            self.state.time_of_day = ((ticks.rem_euclid(24_000)) as f32) / 24_000.0;
            if finished {
                self.time_transition = None;
            }
        }
    }

    fn process_commands(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let commands = self.state.take_commands();
        for cmd in commands {
            match cmd {
                StudioCommand::LaunchShowcase(kind) => {
                    self.launch_showcase_world(kind, bridge);
                }
                StudioCommand::LaunchStandaloneWindow(kind) => {
                    self.spawn_standalone_game_window(kind, bridge);
                }
                StudioCommand::SetPlayGamemodeOverride(gm) => {
                    if let Some(token) = gm.mc_gamemode_token() {
                        bridge.set_gamemode(token);
                        self.state.status_message =
                            format!("Play Gamemode switched to {}", gm.label());
                    }
                }
                StudioCommand::QuitApplication => {
                    bridge.request_exit();
                }
                StudioCommand::StartSurferRun => {
                    if self.state.surfer_active {
                        self.state.surfer_engine.start_run();
                        bridge.set_editor_paused(false);
                        self.audio.play(StudioSfx::UiClick);
                        self.state.status_message =
                            "MINECRAFT SURFER — Officer Warden approaches! A/D Lanes • Space Jump • S Duck!"
                                .to_owned();
                    }
                }
                StudioCommand::RestartSurferRun => {
                    if self.state.surfer_active {
                        self.pending_block_edits.clear();
                        let delta = self.state.surfer_engine.restart_run();
                        if !delta.clear_blocks.is_empty() {
                            self.enqueue_block_edits(delta.clear_blocks);
                        }
                        // Immediately teleport back to permanent Start Plaza and assert its floor is solid!
                        let p = self.state.surfer_engine.player_pos();
                        let pyaw = self.state.surfer_engine.player_yaw();
                        bridge.set_player_pose(p.as_dvec3(), pyaw, 0.0, Some(DVec3::ZERO));
                        let plaza = self.state.surfer_engine.ensure_start_plaza_blocks();
                        if !plaza.is_empty() {
                            let _ = bridge.bulk_edit_blocks_fast(&plaza);
                        }
                        // Stream dynamic segments ahead ONLY for chunks already resident
                        let ahead = self
                            .state
                            .surfer_engine
                            .stream_segments_if_loaded(|cx, cz| bridge.is_chunk_loaded(cx, cz));
                        if !ahead.place_blocks.is_empty() {
                            self.enqueue_block_edits(ahead.place_blocks);
                        }
                        self.spawn_surfer_warden(bridge);
                        bridge.set_editor_paused(false);
                        self.audio.play(StudioSfx::UiClick);
                        self.state.status_message =
                            "MINECRAFT SURFER — Back at Start Plaza! Watch out for Officer Warden!"
                                .to_owned();
                    }
                }
                StudioCommand::StartDoomRun | StudioCommand::RestartDoomRun => {
                    if self.state.doom_active {
                        self.state.doom_engine.start_game();
                        self.sync_doom_horizon_enemies(bridge);
                        let p = self.state.doom_engine.player_pos;
                        bridge.set_player_pose(
                            p.as_dvec3(),
                            self.state.doom_engine.player_yaw_deg,
                            self.state.doom_engine.player_pitch_deg,
                            Some(DVec3::ZERO),
                        );
                        bridge.set_editor_paused(false);
                        self.doom_keys = DoomHeldKeys::default();
                        self.audio.play(StudioSfx::DoomShotgun);
                        if self.config.doom_autoplay_frames == 0 && !self.config.doom_capture_boss {
                            self.play_cursor_captured = true;
                            bridge.set_cursor_captured(true);
                        }
                        self.state.status_message =
                            "DOOMCRAFT E1M1: SCULK HANGAR — WASD Move/Strafe • Mouse/Arrows Aim • LMB/Space Fire • 1-4 Weapons (Esc releases mouse)"
                                .to_owned();
                    }
                }
                StudioCommand::StartFishingRun => {
                    if self.state.fishing_active {
                        self.state.fishing_engine.start_fishing();
                        bridge.set_editor_paused(false);
                        self.audio.play(StudioSfx::RowOar);
                        self.state.status_message =
                            "Riverfront Fishing — Rowing out from the dock... Hold SPACE or LMB to cast & reel!"
                                .to_owned();
                    }
                }
                StudioCommand::RestartFishingRun => {
                    if self.state.fishing_active {
                        self.state.fishing_engine.start_fishing();
                        bridge.set_editor_paused(false);
                        self.audio.play(StudioSfx::RowOar);
                        self.state.status_message =
                            "Riverfront Fishing — Relaunched boat from dock!".to_owned();
                    }
                }
                StudioCommand::StartSideScrollerRun => {
                    if self.state.sidescroller_active {
                        self.state.sidescroller_engine.start_run();
                        bridge.set_editor_paused(false);
                        self.sidescroller_input = SideScrollerInput::default();
                        self.sync_sidescroller_horizon_enemies(bridge);
                        self.audio.play(StudioSfx::TriggerChime);
                        self.state.status_message =
                            "World 1-1: Emerald Kingdom — A/D Move • Space Jump • [C] Retro CRT • [O] Ortho/2.5D"
                                .to_owned();
                    }
                }
                StudioCommand::RestartSideScrollerRun => {
                    if self.state.sidescroller_active {
                        let origin = self.state.sidescroller_engine.origin;
                        let level_blocks = build_sidescroller_world_blocks(origin);
                        let _ = bridge.bulk_edit_blocks_fast(&level_blocks);
                        self.despawn_all_non_player_entities(bridge);
                        self.state.sidescroller_engine.start_run();
                        self.sidescroller_input = SideScrollerInput::default();
                        let p = self.state.sidescroller_engine.player_pos;
                        bridge.set_player_pose(p.as_dvec3(), -90.0, 0.0, Some(DVec3::ZERO));
                        self.sync_sidescroller_horizon_enemies(bridge);
                        bridge.set_editor_paused(false);
                        self.audio.play(StudioSfx::TriggerChime);
                        self.state.status_message =
                            "Restarted World 1-1: Emerald Kingdom (restored all ? blocks & enemies)!"
                                .to_owned();
                    }
                }
                StudioCommand::StartPostFxTransition { preset, duration_s } => {
                    let from = self.state.cinematics.postfx.clone();
                    let mut to = PostFxStack::from_preset(preset);
                    to.enabled = true;
                    to.custom_wgsl_enabled = from.custom_wgsl_enabled;
                    to.custom_wgsl_snippet = from.custom_wgsl_snippet.clone();
                    to.custom_strength = from.custom_strength;
                    self.state.engine_overrides.cinematics_fx = true;
                    self.state.cinematics.postfx.enabled = true;
                    self.postfx_transition = Some(PostFxTransition::new(from, to, duration_s));
                }
                StudioCommand::StartTimeTransition {
                    target_ticks,
                    duration_s,
                } => {
                    let start_ticks = bridge.time_of_day();
                    self.time_transition = Some(TimeOfDayTransition::forward_cycle(
                        start_ticks,
                        target_ticks,
                        duration_s,
                    ));
                }
                StudioCommand::ApplyCustomWgslShader(snippet) => {
                    self.pending_custom_wgsl = Some(Some(snippet));
                }
                StudioCommand::ResetCustomWgslShader => {
                    self.pending_custom_wgsl = Some(None);
                }
                StudioCommand::StartCutscene {
                    name,
                    lock_camera,
                    duration_s,
                } => {
                    self.state.active_cutscene_name = Some(name.clone());
                    self.state.active_cutscene_lock_camera = lock_camera;
                    self.state.active_cutscene_remaining_s = duration_s.max(0.2);
                    self.state.sequence.playing = true;
                    self.state.status_message = format!(
                        "Cutscene '{name}' running ({}, {duration_s:.1}s)",
                        if lock_camera {
                            "Locked Director Camera"
                        } else {
                            "Free Player Camera"
                        }
                    );
                }
                StudioCommand::ExportVideo {
                    output_dir,
                    width,
                    height,
                    fps,
                    start_s,
                    end_s,
                    encode_mp4,
                    aspect_label,
                } => {
                    let cfg = VideoExportConfig {
                        width,
                        height,
                        fps: fps.clamp(12, 120),
                        start_time_s: start_s.max(0.0),
                        end_time_s: end_s.max(start_s + 0.05),
                        encode_mp4,
                        aspect_label: aspect_label.clone(),
                        output_dir,
                        camera_source: crate::ffmpeg_export::ExportCameraSource::DirectorCamera,
                    };
                    let was_playing = self.state.sequence.playing;
                    let was_director = self.state.primary_viewport().camera_binding
                        == ViewportCameraBinding::DirectorTimeline;
                    match ExportJob::start_with_config(&cfg, was_playing, was_director) {
                        Ok(job) => {
                            self.state.sequence.playing = false;
                            self.state.sequence.current_time = cfg.start_time_s;
                            self.state.primary_viewport_mut().camera_binding =
                                ViewportCameraBinding::DirectorTimeline;
                            self.export_status = job.rendering_status();
                            self.state.export_progress = Some(job.progress());
                            self.state.status_message = format!(
                                "Exporting {}×{} ({aspect_label}) @ {} FPS ({} frames)...",
                                cfg.width, cfg.height, cfg.fps, job.total_frames
                            );
                            self.export_job = Some(job);
                        }
                        Err(err) => {
                            self.state.status_message = format!("Video export failed: {err}");
                        }
                    }
                }
                StudioCommand::SpawnPhysicsBlock { pos } => {
                    self.state.physics_world.config.enabled = true;
                    self.state.physics_world.spawn_block(
                        pos,
                        "minecraft:oak_planks",
                        [0.72, 0.54, 0.30],
                        Vec3::new(0.8, 1.5, -0.5),
                    );
                    self.audio.play(StudioSfx::PhysicsThud);
                }
                StudioCommand::DropRagdoll { pos } => {
                    self.state.physics_world.config.enabled = true;
                    self.state
                        .physics_world
                        .spawn_ragdoll(pos, "steve", Vec3::new(0.6, 1.2, 0.2));
                    self.audio.play(StudioSfx::PhysicsThud);
                }
                StudioCommand::PhysicsImpulse {
                    pos,
                    radius,
                    strength,
                } => {
                    self.state.physics_world.config.enabled = true;
                    self.state
                        .physics_world
                        .apply_radial_impulse(pos, radius, strength);
                    self.audio.play(StudioSfx::PhysicsThud);
                }
                StudioCommand::SetAudioConfig { muted, volume } => {
                    self.state.audio_muted = muted;
                    self.state.audio_volume = volume.clamp(0.0, 1.0);
                    self.audio.set_muted(self.state.audio_muted);
                    self.audio.set_volume(self.state.audio_volume);
                    if !muted {
                        self.audio.play(StudioSfx::UiClick);
                    }
                }
                StudioCommand::TeleportPlayer(pos) => {
                    bridge.set_player_pose(pos.as_dvec3(), 0.0, 0.0, None);
                    self.state.status_message = format!(
                        "Teleported player to ({:.1}, {:.1}, {:.1})",
                        pos.x, pos.y, pos.z
                    );
                }
                StudioCommand::DespawnEntity(id) => match bridge.despawn_entity(id) {
                    Ok(()) => {
                        if self.surfer_warden_entity_id == Some(id) {
                            self.surfer_warden_entity_id = None;
                        }
                        self.rpg_agent_entities.retain(|_, &mut eid| eid != id);
                        self.pie_spawned_entity_ids.retain(|&eid| eid != id);
                        self.state.status_message = format!("Despawned entity #{id}");
                    }
                    Err(err) => {
                        self.state.status_message = format!("Despawn failed: {err}");
                    }
                },
                StudioCommand::RpgSpawnAgent {
                    agent_id,
                    kind,
                    display_name,
                    pos,
                    no_ai,
                } => {
                    if let Some(old_id) = self.rpg_agent_entities.remove(&agent_id) {
                        let _ = bridge.despawn_entity(old_id);
                        self.pie_spawned_entity_ids.retain(|&eid| eid != old_id);
                    }
                    let name_opt = display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    match bridge.summon_entity(&kind, pos.as_dvec3(), name_opt) {
                        Ok(entity_id) => {
                            let _ = bridge.set_entity_no_ai(entity_id, no_ai);
                            let look_target = bridge
                                .player_pose()
                                .map(|(p, _, _)| Vec3::new(p.x as f32, p.y as f32, p.z as f32))
                                .unwrap_or(self.state.world_spawn);
                            let delta = look_target - pos;
                            let initial_yaw = if delta.x * delta.x + delta.z * delta.z > 0.04 {
                                (-delta.x).atan2(delta.z).to_degrees()
                            } else {
                                180.0
                            };
                            let _ =
                                bridge.move_entity(entity_id, pos.as_dvec3(), initial_yaw, 0.0);
                            self.rpg_agent_entities.insert(agent_id.clone(), entity_id);
                            self.rpg_static_npc_yaw.insert(agent_id, initial_yaw);
                            self.pie_spawned_entity_ids.push(entity_id);
                        }
                        Err(err) => {
                            eprintln!("[studio-engine] RPG agent summon warning ({kind}): {err}");
                        }
                    }
                }
                StudioCommand::RpgMoveAgent { agent_id, pos, yaw } => {
                    if let Some(&entity_id) = self.rpg_agent_entities.get(&agent_id) {
                        let _ = bridge.move_entity(entity_id, pos.as_dvec3(), yaw, 0.0);
                    }
                }
                StudioCommand::RpgDespawnAgent { agent_id } => {
                    self.rpg_static_npc_yaw.remove(&agent_id);
                    if let Some(entity_id) = self.rpg_agent_entities.remove(&agent_id) {
                        self.pie_spawned_entity_ids.retain(|&eid| eid != entity_id);
                        let _ = bridge.despawn_entity(entity_id);
                    }
                }
                StudioCommand::DespawnPieEntities => {
                    self.despawn_tracked_pie_entities(bridge);
                }
                StudioCommand::CreateWorldProject(project) => {
                    self.state.surfer_active = false;
                    self.state.doom_active = false;
                    self.state.fishing_active = false;
                    self.state.sidescroller_active = false;
                    let req = world_project_to_request(&project);
                    match bridge.create_and_open_world_project(req) {
                        Ok(dir) => {
                            self.state.world_projects.add_or_update(project);
                            self.refresh_world_projects(bridge);
                            self.state.status_message =
                                format!("Created Horizon world project: {}", dir.display());
                        }
                        Err(err) => {
                            self.state.status_message =
                                format!("Failed to create world project: {err}");
                        }
                    }
                }
                StudioCommand::OpenWorldProject(folder) => {
                    self.state.surfer_active = folder == "minecraft_surfer";
                    self.state.doom_active = folder == "doomcraft_fps";
                    self.state.fishing_active = folder == "riverfront_fishing";
                    self.state.sidescroller_active = folder == "sidescroller_2d";
                    match bridge.open_world_project(&folder) {
                        Ok(dir) => {
                            self.refresh_world_projects(bridge);
                            self.state.status_message =
                                format!("Opened world project: {}", dir.display());
                        }
                        Err(err) => {
                            self.state.status_message =
                                format!("Failed to open world `{folder}`: {err}");
                        }
                    }
                }
                StudioCommand::ImportMcaWorld(source_path) => {
                    self.state.surfer_active = false;
                    let raw_name = source_path
                        .file_stem()
                        .or_else(|| source_path.file_name())
                        .and_then(|s| s.to_str())
                        .unwrap_or("imported_world");
                    let folder_name = sanitize_folder_name(raw_name);
                    let req = StudioWorldProjectRequest {
                        folder_name: folder_name.clone(),
                        display_name: format!("Imported: {raw_name}"),
                        template: StudioWorldTemplate::ImportMca { source_path },
                        creative: true,
                        allow_commands: true,
                        freeze_time_and_weather: true,
                    };
                    match bridge.create_and_open_world_project(req) {
                        Ok(dir) => {
                            self.refresh_world_projects(bridge);
                            self.state.status_message =
                                format!("Imported world into {}", dir.display());
                        }
                        Err(err) => {
                            self.state.status_message = format!("Import failed: {err}");
                        }
                    }
                }
                StudioCommand::RefreshWorldProjects => {
                    self.refresh_world_projects(bridge);
                    self.state.status_message = format!(
                        "Refreshed {} Horizon world project(s)",
                        self.state.world_projects.projects.len()
                    );
                }
                StudioCommand::CloseWorld => {
                    self.state.surfer_active = false;
                    self.state.doom_active = false;
                    self.state.fishing_active = false;
                    self.state.sidescroller_active = false;
                    self.state.active_showcase = None;
                    self.surfer_warden_entity_id = None;
                    self.rpg_agent_entities.clear();
                    self.narrative_npc_entities.clear();
                    self.sidescroller_enemy_entities.clear();
                    self.pie_spawned_entity_ids.clear();
                    self.pending_block_edits.clear();
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                    bridge.close_world();
                    self.synced_world_dir = None;
                    self.world_camera_initialized = false;
                    self.state.status_message = "Closed active Horizon world".to_owned();
                }
                StudioCommand::SetRuntimeMode(mode) => {
                    self.state.runtime_mode = mode;
                    match mode {
                        StudioRuntimeMode::PlayInHorizon => {
                            bridge.set_editor_paused(false);
                            self.apply_effective_play_gamemode(bridge);
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            let gm_label = self.state.effective_play_gamemode().label();
                            self.state.status_message = if self.state.surfer_active {
                                "MINECRAFT SURFER — Click PLAY or use A/D/Space/S (Shift+F5 Editor)"
                                    .to_owned()
                            } else {
                                format!(
                                    "Play Mode active ({gm_label}) — click Viewport to play (Esc unlocks mouse, Shift+F5 Editor)"
                                )
                            };
                        }
                        StudioRuntimeMode::Editor => {
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            bridge.set_gamemode("creative");
                            bridge.set_editor_paused(self.state.editor_world_paused);
                        }
                    }
                }
                StudioCommand::SetEditorPaused(paused) => {
                    self.state.editor_world_paused = paused;
                    let effective =
                        self.state.runtime_mode == StudioRuntimeMode::Editor && paused;
                    bridge.set_editor_paused(effective);
                }
                StudioCommand::RunMcCommand(cmd_str) => {
                    // During Play Mode, dispatch commands asynchronously so no gameplay script/node
                    // can ever stall the 120 FPS render thread on a 50ms integrated-server tick.
                    if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
                        if let Err(err) = bridge.run_command_async(&cmd_str) {
                            self.state.status_message = format!("Command error: {err}");
                        }
                    } else {
                        match bridge.run_command(&cmd_str) {
                            Ok(out) => {
                                let summary = if out.trim().is_empty() {
                                    format!("Executed: {cmd_str}")
                                } else {
                                    out.lines().next().unwrap_or(&cmd_str).to_owned()
                                };
                                self.state.status_message = summary;
                            }
                            Err(err) => {
                                self.state.status_message = format!("Command error: {err}");
                            }
                        }
                    }
                }
                StudioCommand::BulkVoxelApply { edits, label } => {
                    if edits.is_empty() {
                        continue;
                    }
                    let in_play = self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon;
                    match bridge.bulk_edit_blocks(&edits) {
                        Ok(deltas) => {
                            let count = deltas.len();
                            if in_play {
                                // Record pre-mutation block states into PIE WorldChangeJournal so Stop reverts them!
                                if let Some(snap) = &mut self.state.play_session {
                                    for (pos, old_state, _new_state) in &deltas {
                                        snap.journal.record_block(*pos, old_state);
                                    }
                                }
                            } else {
                                let tx = VoxelTransaction {
                                    label: label.clone(),
                                    deltas: deltas
                                        .into_iter()
                                        .map(|(pos, old_state, new_state)| VoxelDelta {
                                            pos,
                                            old_state,
                                            new_state,
                                        })
                                        .collect(),
                                };
                                self.state.voxel.history.push(tx);
                                self.state.edit_history.record_voxel(&label);
                            }
                            self.state.voxel.last_edit_summary =
                                format!("{label} ({count} block(s))");
                            self.state.status_message =
                                format!("Applied {label} ({count} block(s) in live Horizon world)");
                            let is_break = label.to_ascii_lowercase().contains("break")
                                || label.to_ascii_lowercase().contains("erase")
                                || label.to_ascii_lowercase().contains("delete");
                            self.audio.play(if is_break {
                                StudioSfx::BlockBreak
                            } else {
                                StudioSfx::BlockPlace
                            });
                        }
                        Err(err) => {
                            self.state.status_message = format!("Voxel edit error: {err}");
                        }
                    }
                }
                StudioCommand::RevertPieBlocks { edits } => {
                    if !edits.is_empty() {
                        match bridge.bulk_edit_blocks(&edits) {
                            Ok(deltas) => {
                                self.state.push_event_log(format!(
                                    "[pie] Reverted {} world block(s) cleanly",
                                    deltas.len()
                                ));
                            }
                            Err(err) => {
                                self.state.push_event_log(format!("[pie] Block revert error: {err}"));
                            }
                        }
                    }
                }
                StudioCommand::VoxelEyedrop(cell) => {
                    let block_state = bridge.get_block_state(cell);
                    if block_state != "minecraft:air" {
                        self.state.set_active_block(block_state.clone());
                        self.state.status_message = format!("Eyedropped block: {block_state}");
                    }
                }
                StudioCommand::VoxelUndo => {
                    if let Some(tx) = self.state.voxel.history.pop_undo() {
                        let edits = tx.undo_edits();
                        match bridge.bulk_edit_blocks(&edits) {
                            Ok(deltas) => {
                                self.state.status_message =
                                    format!("Undo: {} ({} blocks)", tx.label, deltas.len());
                            }
                            Err(err) => {
                                self.state.status_message = format!("Undo failed: {err}");
                            }
                        }
                    }
                }
                StudioCommand::VoxelRedo => {
                    if let Some(tx) = self.state.voxel.history.pop_redo() {
                        let edits = tx.redo_edits();
                        match bridge.bulk_edit_blocks(&edits) {
                            Ok(deltas) => {
                                self.state.status_message =
                                    format!("Redo: {} ({} blocks)", tx.label, deltas.len());
                            }
                            Err(err) => {
                                self.state.status_message = format!("Redo failed: {err}");
                            }
                        }
                    }
                }
                StudioCommand::SummonEntity {
                    kind,
                    pos,
                    custom_name,
                } => {
                    let name_opt = (!custom_name.trim().is_empty()).then_some(custom_name.as_str());
                    match bridge.summon_entity(&kind, pos.as_dvec3(), name_opt) {
                        Ok(id) => {
                            if self.state.runtime_mode == StudioRuntimeMode::Editor {
                                let _ = bridge.set_entity_no_ai(id, true);
                            } else {
                                if let Some(snap) = &mut self.state.play_session {
                                    snap.journal.record_summon(PLAY_SUMMON_TAG);
                                }
                                self.pie_spawned_entity_ids.push(id);
                            }
                            self.state.selection = Selection::LiveEntity(id);
                            self.state.telemetry.selected_entity_id = Some(id);
                            self.audio.play(StudioSfx::UiClick);
                            self.state.status_message = format!("Summoned {kind} (id #{id})");
                        }
                        Err(err) => {
                            self.state.status_message = format!("Summon failed: {err}");
                        }
                    }
                }
                StudioCommand::SummonEntityEx {
                    kind,
                    custom_name,
                    pos,
                    no_ai,
                    attach_dialogue,
                } => {
                    let name_opt = custom_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    match bridge.summon_entity(&kind, pos.as_dvec3(), name_opt) {
                        Ok(id) => {
                            let _ = bridge.set_entity_no_ai(id, no_ai);
                            if attach_dialogue {
                                let npc_label = name_opt
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| format!("NPC_{id}"));
                                let next_id = format!(
                                    "npc_talk_{id}_{}",
                                    self.state.npc_world.interactions.len() + 1
                                );
                                self.state.npc_world.interactions.push(WorldInteraction {
                                    id: next_id,
                                    label: format!("Talk to {npc_label} [E]"),
                                    position: pos,
                                    radius: 3.2,
                                    kind: InteractionKind::NpcTalk {
                                        npc_name: npc_label.clone(),
                                    },
                                    event_name: format!("talk_{npc_label}"),
                                    one_shot: false,
                                    triggered: false,
                                    mc_command: String::new(),
                                    rhai_snippet: String::new(),
                                    color_rgb: [90, 215, 255],
                                    ..WorldInteraction::default()
                                });
                            }
                            self.state.selection = Selection::LiveEntity(id);
                            self.state.telemetry.selected_entity_id = Some(id);
                            self.audio.play(StudioSfx::TriggerChime);
                            self.state.status_message = format!(
                                "Placed {kind} (id #{id}, NoAI={no_ai}{})",
                                if attach_dialogue { ", + [F] Talk" } else { "" }
                            );
                        }
                        Err(err) => {
                            self.state.status_message = format!("Entity library spawn failed: {err}");
                        }
                    }
                }
                StudioCommand::MoveEntity {
                    id,
                    pos,
                    yaw,
                    pitch,
                } => {
                    if let Err(err) = bridge.move_entity(id, pos.as_dvec3(), yaw, pitch) {
                        self.state.status_message = format!("Move entity #{id} failed: {err}");
                    }
                }
                StudioCommand::ApplyGameRules(commands) => {
                    let mut applied = 0usize;
                    let mut last_err = None;
                    for line in commands {
                        match bridge.run_command(&line) {
                            Ok(_) => applied += 1,
                            Err(e) => last_err = Some(e),
                        }
                    }
                    self.state.status_message = match last_err {
                        Some(err) => format!("Applied {applied} rule(s); warning: {err}"),
                        None => format!("Applied {applied} Minecraft 26.3 rule(s) to live world"),
                    };
                }
                StudioCommand::SetTimeOfDay(ticks) => {
                    if bridge.time_of_day().rem_euclid(24_000) != ticks.rem_euclid(24_000) {
                        bridge.set_time_of_day(ticks);
                    }
                }
                StudioCommand::LoadShaderPack(path) => {
                    let label = path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Vanilla (None)".to_owned());
                    match bridge.load_shader_pack(path.as_deref()) {
                        Ok(()) => {
                            self.active_shader_pack_path = path;
                            self.state.active_shader_label = label.clone();
                            self.state.status_message = format!("Shader pack loaded: {label}");
                        }
                        Err(err) => {
                            self.state.status_message = format!("Shader pack error: {err}");
                        }
                    }
                }
                StudioCommand::LoadCustomSkin { actor, path } => {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("custom_skin")
                        .to_owned();
                    match self.skin_atlas.insert_png_file(&stem, &path) {
                        Ok(_) => {
                            if !self.state.available_skins.contains(&stem) {
                                self.state.available_skins.push(stem.clone());
                            }
                            if let Some(a) = self.state.sequence.actors.get_mut(actor) {
                                a.skin_name = stem.clone();
                            }
                            self.state.status_message = format!("Loaded custom skin `{stem}`");
                        }
                        Err(err) => {
                            self.state.status_message = format!("Skin load error: {err}");
                        }
                    }
                }
                StudioCommand::UploadBbModelTexture(model_idx) => {
                    if let Some(placed) = self.state.custom_models.get_mut(model_idx)
                        && let Some(tex) = placed.model.embedded_texture.as_ref()
                    {
                        let slot_name = format!("bbmodel_{model_idx}");
                        if self
                            .skin_atlas
                            .insert_rgba(&slot_name, tex.width, tex.height, &tex.rgba)
                            .is_ok()
                        {
                            placed.texture_slot = Some(slot_name);
                        }
                    }
                }
                StudioCommand::ToggleMcprRecording => {
                    if bridge.is_mcpr_recording() {
                        match bridge.stop_mcpr_recording() {
                            Ok(Some(path)) => {
                                self.state.status_message =
                                    format!("Saved .mcpr recording: {}", path.display());
                            }
                            Ok(None) => {
                                self.state.status_message = "Stopped .mcpr recording".to_owned();
                            }
                            Err(err) => {
                                self.state.status_message = format!("Stop .mcpr failed: {err}");
                            }
                        }
                    } else {
                        match bridge.start_mcpr_recording() {
                            Ok(()) => {
                                self.state.status_message =
                                    "Recording real Minecraft packets to .mcpr...".to_owned();
                            }
                            Err(err) => {
                                self.state.status_message = format!("Start .mcpr failed: {err}");
                            }
                        }
                    }
                }
                StudioCommand::SaveProject(path) => {
                    self.state.sync_extensions_to_sequence();
                    match self.state.sequence.save_json(&path) {
                        Ok(()) => {
                            self.state.status_message =
                                format!("Saved project JSON: {}", path.display());
                        }
                        Err(err) => {
                            self.state.status_message = format!("Save failed: {err}");
                        }
                    }
                }
                StudioCommand::SaveWorldStudioProject => {
                    self.state.sync_extensions_to_sequence();
                    if let Some(world_dir) = bridge.active_world_dir() {
                        match save_world_studio_project(
                            &world_dir,
                            &self.state.sequence,
                            &self.state.scripts.source,
                        ) {
                            Ok(saved) => {
                                self.refresh_world_projects(bridge);
                                self.state.status_message =
                                    format!("Saved World Project sidecar: {}", saved.display());
                            }
                            Err(err) => {
                                self.state.status_message =
                                    format!("World sidecar save failed: {err}");
                            }
                        }
                    } else {
                        self.state.status_message =
                            "Open a Horizon world first to save its studio/ sidecar".to_owned();
                    }
                }
                StudioCommand::LoadProject(path) | StudioCommand::LoadExperience(path) => {
                    match Sequence::load_json(&path) {
                        Ok(seq) => {
                            self.state.sequence = seq;
                            self.state.sync_extensions_from_sequence();
                            self.state.status_message =
                                format!("Loaded Studio project: {}", path.display());
                        }
                        Err(err) => {
                            self.state.status_message = format!("Load failed: {err}");
                        }
                    }
                }
                StudioCommand::ExportSequence {
                    output_dir,
                    fps,
                    encode_mp4,
                } => {
                    let fps = fps.clamp(12, 120);
                    let total_frames = ((self.state.sequence.duration * f64::from(fps)).ceil()
                        as u32)
                        .max(1);
                    let was_playing = self.state.sequence.playing;
                    let was_director = self.state.primary_viewport().camera_binding
                        == ViewportCameraBinding::DirectorTimeline;
                    match ExportJob::start(
                        output_dir,
                        fps,
                        total_frames,
                        encode_mp4,
                        was_playing,
                        was_director,
                    ) {
                        Ok(job) => {
                            self.state.sequence.playing = false;
                            self.state.sequence.current_time = 0.0;
                            self.state.primary_viewport_mut().camera_binding =
                                ViewportCameraBinding::DirectorTimeline;
                            self.export_status = job.rendering_status();
                            self.state.export_progress = Some(job.progress());
                            self.state.status_message = self.export_status.summary();
                            self.export_job = Some(job);
                        }
                        Err(err) => {
                            self.state.status_message = format!("Export start failed: {err}");
                        }
                    }
                }
                StudioCommand::ExportHmod {
                    output_dir,
                    name,
                    test_in_horizon: _,
                } => {
                    self.state.sync_extensions_to_sequence();
                    let project = StudioModProject::starter_from_experience(
                        &name,
                        &self.state.sequence,
                        &self.state.scripts.source,
                    );
                    let mod_dir = output_dir.join(&project.id);
                    match export_dev_mod_dir(&mod_dir, &project) {
                        Ok(report) => {
                            let hmod_file = output_dir.join(format!("{}.hmod", report.mod_id));
                            let archive_note = match export_hmod_archive(&hmod_file, &mod_dir) {
                                Ok(p) => format!(" + {}", p.display()),
                                Err(e) => format!(" (archive warning: {e})"),
                            };
                            self.state.last_exported_hmod_dir = Some(mod_dir.clone());
                            self.state.status_message = format!(
                                "Exported Horizon API 0.2 mod `{}` ({} files){}",
                                report.mod_id,
                                report.written_files.len(),
                                archive_note
                            );
                        }
                        Err(err) => {
                            self.state.status_message = format!(".hmod export failed: {err}");
                        }
                    }
                }
                StudioCommand::ExportStandalone { output_dir, name } => {
                    self.state.sync_extensions_to_sequence();
                    let shader_hint = self
                        .config
                        .shader_pack
                        .as_deref()
                        .map(|p| p.to_string_lossy().into_owned());
                    let res = if let Some(world_dir) = bridge.active_world_dir() {
                        export_world_standalone_bundle(
                            &output_dir,
                            &world_dir,
                            &name,
                            &self.state.sequence,
                            &self.state.scripts.source,
                            shader_hint.as_deref(),
                        )
                    } else {
                        export_standalone_bundle(
                            &output_dir,
                            &name,
                            &self.state.sequence,
                            &self.state.scripts.source,
                            shader_hint.as_deref(),
                        )
                    };
                    match res {
                        Ok(report) => {
                            self.state.status_message = format!(
                                "Exported Standalone Bundle: {}",
                                report.launcher_bat.display()
                            );
                        }
                        Err(err) => {
                            self.state.status_message =
                                format!("Standalone export failed: {err}");
                        }
                    }
                }
                StudioCommand::PlaySound { sound, volume } => {
                    let gain = volume.clamp(0.05, 1.5);
                    let lower = sound.to_ascii_lowercase();
                    let sfx = if lower.contains("typewriter") {
                        StudioSfx::TypewriterTick
                    } else if lower.contains("fish_cast") {
                        StudioSfx::FishCast
                    } else if lower.contains("water_splash") {
                        StudioSfx::WaterSplash
                    } else if lower.contains("fish_bite") {
                        StudioSfx::FishBite
                    } else if lower.contains("reel_click") {
                        StudioSfx::ReelClick
                    } else if lower.contains("catch_fanfare") {
                        StudioSfx::CatchFanfare
                    } else if lower.contains("fish_escaped") {
                        StudioSfx::FishEscaped
                    } else if lower.contains("row_oar") {
                        StudioSfx::RowOar
                    } else if lower.contains("physics") || lower.contains("thud") {
                        StudioSfx::PhysicsThud
                    } else if lower.contains("warden") {
                        StudioSfx::WardenRoar
                    } else if lower.contains("coin") || lower.contains("orb") || lower.contains("pickup") {
                        StudioSfx::CoinPickup
                    } else if lower.contains("dialogue") || lower.contains("confirm") {
                        StudioSfx::DialogueConfirm
                    } else if lower.contains("trigger") || lower.contains("chime") {
                        StudioSfx::TriggerChime
                    } else {
                        StudioSfx::UiClick
                    };
                    self.audio.play_with_gain(sfx, gain);
                    if !lower.contains("typewriter") {
                        let _ = bridge.run_command_async(&format!(
                            "playsound {sound} master @a ~ ~ ~ {gain:.2} 1.0"
                        ));
                    }
                }
                StudioCommand::CaptureSchematic { name, min, max } => {
                    let lo = min.min(max);
                    let raw_hi = min.max(max);
                    let hi = lo + (raw_hi - lo).clamp(IVec3::ZERO, IVec3::splat(63));
                    let clean_name = if name.trim().is_empty() {
                        "Captured Schematic".to_owned()
                    } else {
                        name.trim().to_owned()
                    };
                    let schem = Schematic::from_world_blocks(clean_name.clone(), lo, hi, |c| {
                        bridge.get_block_state(c)
                    });
                    let [sx, sy, sz] = schem.size;
                    let count = schem.block_count();
                    self.state.schematics.add_or_replace(schem);
                    self.audio.play(StudioSfx::TriggerChime);
                    self.state.status_message = format!(
                        "Captured schematic '{clean_name}' ({sx}×{sy}×{sz}, {count} non-air blocks)"
                    );
                }
                StudioCommand::ExtrudeFromFace {
                    cell,
                    normal,
                    depth,
                    coplanar,
                    block_id,
                    mirror_x,
                    mirror_z,
                    mirror_origin,
                } => {
                    let d = depth.clamp(1, 24);
                    let base_cells = if coplanar {
                        compute_coplanar_region(cell, normal, 256, |c| bridge.get_block_state(c))
                    } else {
                        vec![cell]
                    };
                    let is_carve = block_id == "minecraft:air";
                    let target_cells = if is_carve {
                        let mut out = base_cells.clone();
                        if d > 1 {
                            out.extend(compute_extrude_cells(&base_cells, -normal, d - 1));
                        }
                        out
                    } else {
                        compute_extrude_cells(&base_cells, normal, d)
                    };
                    let raw_edits: Vec<(IVec3, String)> = target_cells
                        .into_iter()
                        .map(|p| (p, block_id.clone()))
                        .collect();
                    let edits = expand_with_mirror(raw_edits, mirror_x, mirror_z, mirror_origin);
                    let label = if is_carve {
                        format!("Carve Extrude d={d}")
                    } else {
                        format!("Extrude d={d} ({block_id})")
                    };
                    if let Err(err) = self.apply_fast_voxel_edits(bridge, edits, &label) {
                        self.state.status_message = format!("Extrude error: {err}");
                    }
                }
                StudioCommand::FloodReplaceSurface {
                    cell,
                    normal,
                    block_id,
                } => {
                    let cells =
                        compute_coplanar_region(cell, normal, 256, |c| bridge.get_block_state(c));
                    let raw_edits: Vec<(IVec3, String)> =
                        cells.into_iter().map(|p| (p, block_id.clone())).collect();
                    let edits = expand_with_mirror(
                        raw_edits,
                        self.state.voxel.mirror_x,
                        self.state.voxel.mirror_z,
                        self.state.voxel.mirror_origin,
                    );
                    let label = format!("Flood Paint {block_id}");
                    if let Err(err) = self.apply_fast_voxel_edits(bridge, edits, &label) {
                        self.state.status_message = format!("Flood Paint error: {err}");
                    }
                }
                StudioCommand::SpawnSchematicStagingArea { origin } => {
                    let mut edits = Vec::with_capacity(256);
                    for dx in 0..16i32 {
                        for dz in 0..16i32 {
                            let is_border = dx == 0 || dx == 15 || dz == 0 || dz == 15;
                            let state = if is_border {
                                "minecraft:smooth_stone"
                            } else if (dx + dz) % 2 == 0 {
                                "minecraft:quartz_block"
                            } else {
                                "minecraft:smooth_quartz"
                            };
                            edits.push((
                                IVec3::new(origin.x + dx, origin.y, origin.z + dz),
                                state.to_owned(),
                            ));
                        }
                    }
                    match self.apply_fast_voxel_edits(bridge, edits, "Spawn Schematic Staging Area")
                    {
                        Ok(_) => {
                            self.state.voxel.schematic_pos1 = Some(origin + IVec3::new(0, 1, 0));
                            self.state.voxel.schematic_pos2 = Some(origin + IVec3::new(15, 16, 15));
                            self.state.voxel.mirror_origin = origin + IVec3::new(8, 1, 8);
                            self.state.status_message = format!(
                                "Spawned 16×16 Schematic Staging Area at ({}, {}, {}) — capture bounds set to 16×16×16",
                                origin.x, origin.y, origin.z
                            );
                        }
                        Err(err) => {
                            self.state.status_message = format!("Staging Area error: {err}");
                        }
                    }
                }
            }
        }
    }

    /// Snapshots pre-mutation block states via `bridge.get_block_state`, applies `edits` cleanly
    /// via `bridge.bulk_edit_blocks_fast`, records undo / PIE revert deltas, and plays block SFX.
    fn apply_fast_voxel_edits(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        edits: Vec<(IVec3, String)>,
        label: &str,
    ) -> Result<usize, String> {
        if edits.is_empty() {
            return Ok(0);
        }
        let in_play = self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon;
        let mut seen = std::collections::HashSet::with_capacity(edits.len());
        let mut deltas = Vec::with_capacity(edits.len());
        for (pos, new_state) in &edits {
            if !seen.insert(*pos) {
                continue;
            }
            let old_state = bridge.get_block_state(*pos);
            if old_state != *new_state {
                deltas.push(VoxelDelta {
                    pos: *pos,
                    old_state,
                    new_state: new_state.clone(),
                });
            }
        }
        let count = bridge.bulk_edit_blocks_fast(&edits)?;
        if !deltas.is_empty() {
            if in_play {
                if let Some(snap) = &mut self.state.play_session {
                    for d in &deltas {
                        snap.journal.record_block(d.pos, &d.old_state);
                    }
                }
            } else {
                self.state.voxel.history.push(VoxelTransaction {
                    label: label.to_owned(),
                    deltas,
                });
                self.state.edit_history.record_voxel(label);
            }
        }
        self.state.voxel.last_edit_summary = format!("{label} ({count} block(s))");
        self.state.status_message =
            format!("Applied {label} ({count} block(s) in live Horizon world)");
        let lower = label.to_ascii_lowercase();
        let is_break = lower.contains("break")
            || lower.contains("erase")
            || lower.contains("delete")
            || lower.contains("carve");
        self.audio.play(if is_break {
            StudioSfx::BlockBreak
        } else {
            StudioSfx::BlockPlace
        });
        Ok(count)
    }

    fn update_voxel_hover(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        if self.state.runtime_mode != StudioRuntimeMode::Editor || !bridge.is_in_world() {
            self.state.voxel.hovered = None;
            self.state.last_raycast_world_pos = None;
            return;
        }
        // Always raycast in Editor Mode so right-click "Insert Here" snaps accurately to real blocks!
        if let Some((_, origin, dir)) = self.state.viewport_hover_ray {
            if let Some(hit) = bridge.raycast_world(origin.as_dvec3(), dir.as_dvec3(), 128.0) {
                let adjacent = hit.cell + hit.normal;
                self.state.last_raycast_world_pos = Some(Vec3::new(
                    adjacent.x as f32 + 0.5,
                    adjacent.y as f32,
                    adjacent.z as f32 + 0.5,
                ));
                self.state.voxel.hovered = if self.state.voxel.enabled {
                    Some(VoxelHit {
                        block: hit.cell,
                        normal: hit.normal,
                        adjacent,
                    })
                } else {
                    None
                };
            } else {
                self.state.voxel.hovered = None;
                self.state.last_raycast_world_pos = None;
            }
        } else {
            self.state.voxel.hovered = None;
        }
    }

    fn build_frame_inject(&self, bridge: &StudioGameBridge<'_, '_>) -> StudioFrameInject {
        let mut inject = StudioFrameInject::default();
        if !bridge.is_in_world() {
            return inject;
        }

        let primary = self.state.primary_viewport();
        let is_play = self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon;

        // 1. Primary camera override & vanilla HUD overrides
        let main_cam_pos: DVec3;
        let main_cam_right: Vec3;
        let main_cam_up: Vec3;

        if is_play && self.state.surfer_active {
            // Minecraft Surfer dedicated chase / start-menu / intro / busted camera
            let (cam_pos, cam_target, fov_deg) = self.state.surfer_engine.camera_override();
            let fwd = (cam_target - cam_pos).normalize_or(Vec3::Z);
            let (oy, op) = forward_to_horizon_yaw_pitch(fwd);
            main_cam_pos = cam_pos.as_dvec3();
            let (r, u) = horizon_camera_right_up(oy, op);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: oy,
                pitch: op,
                roll: 0.0,
                fov_degrees: fov_deg.clamp(45.0, 95.0),
                hide_hud: true,
                hide_hand: true,
                show_player_body: true,
            });
        } else if is_play && self.state.doom_active {
            // DOOMCRAFT: Deep Dark dedicated Classic DOOM First-Person Camera
            let (eye_pos, yaw_deg, pitch_deg, fov_deg) = self.state.doom_engine.camera_override();
            main_cam_pos = eye_pos.as_dvec3();
            let (r, u) = horizon_camera_right_up(yaw_deg, pitch_deg);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: yaw_deg,
                pitch: pitch_deg,
                roll: 0.0,
                fov_degrees: fov_deg.clamp(60.0, 100.0),
                hide_hud: true,
                hide_hand: true,
                show_player_body: false,
            });
        } else if is_play && self.state.sidescroller_active {
            // Emerald Kingdom 2D Orthographic Mario-Style Side-Scroller Camera
            // Positioned out along +Z looking straight North (-Z, yaw = 180°, pitch = 0°)
            // so +X is screen-right and +Y is screen-up!
            let cam_dist = self.state.engine_overrides.sidescroller_camera_distance;
            let cam_pos = self.state.sidescroller_engine.camera_position(cam_dist);
            main_cam_pos = cam_pos.as_dvec3();
            let (r, u) = horizon_camera_right_up(180.0, 0.0);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: 180.0,
                pitch: 0.0,
                roll: 0.0,
                fov_degrees: 30.0,
                hide_hud: true,
                hide_hand: true,
                show_player_body: true,
            });
        } else if is_play && self.state.fishing_active {
            let (cam_pos, cam_target, fov_deg) = self.state.fishing_engine.camera_override();
            let fwd = (cam_target - cam_pos).normalize_or(Vec3::Z);
            let (oy, op) = forward_to_horizon_yaw_pitch(fwd);
            main_cam_pos = cam_pos.as_dvec3();
            let (r, u) = horizon_camera_right_up(oy, op);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: oy,
                pitch: op,
                roll: 0.0,
                fov_degrees: fov_deg.clamp(45.0, 88.0),
                hide_hud: true,
                hide_hand: true,
                // Hide stiff standing vanilla player; our seated articulated Minecraft Angler owns the boat!
                show_player_body: false,
            });
        } else if is_play
            && self.state.cutscene.is_active()
            && let Some(pose) = self
                .state
                .last_cutscene_frame
                .as_ref()
                .and_then(|f| f.camera)
        {
            let fwd = (pose.target - pose.position).normalize_or(Vec3::Z);
            let (oy, op) = forward_to_horizon_yaw_pitch(fwd);
            main_cam_pos = pose.position.as_dvec3();
            let (r, u) = horizon_camera_right_up(oy, op);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: oy,
                pitch: op,
                roll: pose.roll_degrees,
                fov_degrees: pose.fov_degrees.clamp(30.0, 100.0),
                hide_hud: true,
                hide_hand: true,
                show_player_body: true,
            });
        } else if is_play
            && self.state.active_cutscene_remaining_s > 0.0
            && self.state.active_cutscene_lock_camera
        {
            let pose = self
                .state
                .sequence
                .camera
                .sample(self.state.sequence.current_time);
            let fwd = (pose.target - pose.position).normalize_or(Vec3::NEG_Z);
            let (cy, cp) = forward_to_horizon_yaw_pitch(fwd);
            main_cam_pos = pose.position.as_dvec3();
            let (r, u) = horizon_camera_right_up(cy, cp);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: cy,
                pitch: cp,
                roll: pose.roll_degrees,
                fov_degrees: pose.fov_degrees.clamp(15.0, 140.0),
                hide_hud: true,
                hide_hand: true,
                show_player_body: true,
            });
        } else if is_play {
            match self.state.engine_overrides.camera_mode {
                CameraOverrideMode::VanillaPlayer | CameraOverrideMode::FirstPersonDoom => {
                    inject.camera_override = None;
                    let (p, yaw, pitch) = bridge
                        .player_pose()
                        .unwrap_or((DVec3::new(0.0, 65.0, 0.0), 0.0, 0.0));
                    main_cam_pos = p + DVec3::new(0.0, 1.62, 0.0);
                    let (r, u) = horizon_camera_right_up(yaw, pitch);
                    main_cam_right = r;
                    main_cam_up = u;
                }
                CameraOverrideMode::ThirdPersonLocked => {
                    let (p, yaw, _pitch) = bridge
                        .player_pose()
                        .unwrap_or((DVec3::new(0.0, 65.0, 0.0), 0.0, 0.0));
                    let yaw_r = yaw.to_radians();
                    let back = Vec3::new(yaw_r.sin(), 0.0, -yaw_r.cos()).normalize_or(Vec3::NEG_Z);
                    let cam = p + DVec3::new(
                        f64::from(back.x) * 4.2,
                        2.6,
                        f64::from(back.z) * 4.2,
                    );
                    let look_target = p + DVec3::new(0.0, 1.4, 0.0);
                    let fwd = (look_target - cam).as_vec3().normalize_or(Vec3::Z);
                    let (oy, op) = forward_to_horizon_yaw_pitch(fwd);
                    main_cam_pos = cam;
                    let (r, u) = horizon_camera_right_up(oy, op);
                    main_cam_right = r;
                    main_cam_up = u;
                    inject.camera_override = Some(StudioCameraOverride {
                        position: main_cam_pos,
                        yaw: oy,
                        pitch: op,
                        roll: 0.0,
                        fov_degrees: 70.0,
                        hide_hud: false,
                        hide_hand: true,
                        show_player_body: true,
                    });
                }
                CameraOverrideMode::TopDownRpg
                | CameraOverrideMode::SideScroller2D
                | CameraOverrideMode::LaneRunner3D
                | CameraOverrideMode::OverTheShoulderFishing => {
                    let (p, yaw, pitch) = bridge
                        .player_pose()
                        .unwrap_or((DVec3::new(0.0, 65.0, 0.0), 0.0, 0.0));
                    let p_vec = Vec3::new(p.x as f32, p.y as f32, p.z as f32);
                    let controller_mode = match self.state.engine_overrides.camera_mode {
                        CameraOverrideMode::TopDownRpg => PlayerControllerMode::TopDownRpg,
                        CameraOverrideMode::SideScroller2D => PlayerControllerMode::SideScroller2D,
                        CameraOverrideMode::OverTheShoulderFishing => {
                            PlayerControllerMode::OverTheShoulderFishing
                        }
                        _ => PlayerControllerMode::LaneRunner3D,
                    };
                    if let Some(ov) = compute_mode_camera_override(
                        controller_mode,
                        p_vec,
                        yaw,
                        &LaneRunnerConfig::default(),
                    ) {
                        let fwd = (ov.target - ov.position).normalize_or(Vec3::NEG_Z);
                        let (oy, op) = forward_to_horizon_yaw_pitch(fwd);
                        main_cam_pos = ov.position.as_dvec3();
                        let (r, u) = horizon_camera_right_up(oy, op);
                        main_cam_right = r;
                        main_cam_up = u;
                        inject.camera_override = Some(StudioCameraOverride {
                            position: main_cam_pos,
                            yaw: oy,
                            pitch: op,
                            roll: 0.0,
                            fov_degrees: ov.fov_deg,
                            hide_hud: false,
                            hide_hand: ov.hide_first_person_hand,
                            show_player_body: ov.hide_first_person_hand,
                        });
                    } else {
                        main_cam_pos = p + DVec3::new(0.0, 1.62, 0.0);
                        let (r, u) = horizon_camera_right_up(yaw, pitch);
                        main_cam_right = r;
                        main_cam_up = u;
                    }
                }
                CameraOverrideMode::DirectorCinematic => {
                    let pose = self
                        .state
                        .sequence
                        .camera
                        .sample(self.state.sequence.current_time);
                    let fwd = (pose.target - pose.position).normalize_or(Vec3::NEG_Z);
                    let (cy, cp) = forward_to_horizon_yaw_pitch(fwd);
                    main_cam_pos = pose.position.as_dvec3();
                    let (r, u) = horizon_camera_right_up(cy, cp);
                    main_cam_right = r;
                    main_cam_up = u;
                    inject.camera_override = Some(StudioCameraOverride {
                        position: main_cam_pos,
                        yaw: cy,
                        pitch: cp,
                        roll: pose.roll_degrees,
                        fov_degrees: pose.fov_degrees.clamp(15.0, 140.0),
                        hide_hud: true,
                        hide_hand: true,
                        show_player_body: true,
                    });
                }
            }

            match self.state.engine_overrides.hud_mode {
                HudOverrideMode::Vanilla1To1 => {
                    inject.suppress_vanilla_hud = false;
                }
                HudOverrideMode::SelectiveLayers => {
                    inject.suppress_vanilla_hud = false;
                    inject.hidden_hud_layers =
                        self.state.engine_overrides.hidden_vanilla_layers.clone();
                }
                HudOverrideMode::CustomOnly | HudOverrideMode::HiddenForCutscene => {
                    inject.suppress_vanilla_hud = true;
                }
            }
            if !inject.suppress_vanilla_hud
                && self.state.has_open_dialogue()
                && !inject
                    .hidden_hud_layers
                    .iter()
                    .any(|l| l == "minecraft:chat")
            {
                inject.hidden_hud_layers.push("minecraft:chat".to_owned());
            }
        } else {
            // Editor Mode
            let resolved = resolve_slot_camera(primary, &self.state, bridge);
            main_cam_pos = resolved.position;
            let (r, u) = horizon_camera_right_up(resolved.yaw, resolved.pitch);
            main_cam_right = r;
            main_cam_up = u;
            let is_live_player =
                primary.camera_binding == ViewportCameraBinding::LiveMinecraftPlayer;
            inject.suppress_vanilla_hud = !is_live_player;
            inject.camera_override = if is_live_player {
                None
            } else {
                Some(StudioCameraOverride {
                    position: resolved.position,
                    yaw: resolved.yaw,
                    pitch: resolved.pitch,
                    roll: resolved.roll,
                    fov_degrees: resolved.fov_degrees,
                    hide_hud: true,
                    hide_hand: true,
                    show_player_body: true,
                })
            };
        }

        let cam_pos_f32 = main_cam_pos.as_vec3();
        let white_uv = bridge.atlas_white_uv();

        // 2. Cinema 4D dynamic colored lights + glowing bulbs + volumetric spotlight cones + particles
        let cinematics_active = !is_play || self.state.engine_overrides.cinematics_fx;
        let mut raw_light_sources: Vec<([f64; 3], u32, f32, f32)> = Vec::new();
        if cinematics_active {
            for (idx, light) in self.state.cinematics.lighting.lights.iter().enumerate() {
                if !light.enabled {
                    continue;
                }
                let rgb = light.effective_rgb();
                let packed = (((rgb[0] * 255.0).round() as u32) << 16)
                    | (((rgb[1] * 255.0).round() as u32) << 8)
                    | ((rgb[2] * 255.0).round() as u32);
                raw_light_sources.push((
                    [
                        f64::from(light.position.x),
                        f64::from(light.position.y),
                        f64::from(light.position.z),
                    ],
                    packed,
                    light.range.max(2.0),
                    light.intensity.clamp(0.2, 4.0),
                ));

                // Draw floating light-bulb handle orbs ONLY in Editor Mode (never floating spheres
                // casting odd entity shadows inside live Play Mode!).
                if !is_play {
                    let is_sel = self.state.selection == Selection::SceneLight(idx)
                        || self.state.cinematics.lighting.selected_light == Some(idx);
                    push_dynamic_light_bulb(
                        &mut inject.extra_entity_verts,
                        &mut inject.additive_verts,
                        light,
                        is_sel,
                        white_uv,
                        cam_pos_f32,
                        main_cam_right,
                        main_cam_up,
                    );
                }

                if light.volumetric_cone
                    && let LightKind::Spot {
                        direction,
                        outer_angle_deg,
                        ..
                    } = light.kind
                {
                    push_volumetric_spot_cone(
                        &mut inject.additive_verts,
                        light.position,
                        direction,
                        light.range,
                        outer_angle_deg,
                        rgb,
                        (light.intensity * 0.26).clamp(0.10, 0.55),
                        white_uv,
                        cam_pos_f32,
                    );
                }
            }

            for emitter in &self.state.cinematics.lighting.emitters {
                if !emitter.enabled {
                    continue;
                }
                push_particle_emitter_quads(
                    &mut inject.additive_verts,
                    emitter,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
        }

        // 3. Minecraft Surfer floating golden coins + dynamic chase/coin lights
        if self.state.surfer_active {
            let pz = self.state.surfer_engine.player_z;
            // Warm glow around runner + eerie cyan Warden aura
            raw_light_sources.push((
                [
                    f64::from(self.state.surfer_engine.player_x),
                    f64::from(self.state.surfer_engine.player_y + 2.0),
                    f64::from(pz + 3.0),
                ],
                0x00FF_CC55,
                14.0,
                1.5,
            ));
            let wp = self.state.surfer_engine.warden_pos;
            raw_light_sources.push((
                [
                    f64::from(wp.x),
                    f64::from(wp.y + 1.8),
                    f64::from(wp.z),
                ],
                0x0022_EEFF,
                12.0,
                1.6,
            ));

            for coin in &self.state.surfer_engine.coins {
                if coin.collected || coin.pos.z < pz - 10.0 || coin.pos.z > pz + 78.0 {
                    continue;
                }
                push_spinning_golden_coin(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    coin.pos,
                    self.elapsed_time,
                    coin.spin_phase,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
        } else if self.state.doom_active {
            // DOOMCRAFT: Deep Dark dynamic weapon muzzle flash, glowing 3D projectiles, & 3D pickups!
            let doom = &self.state.doom_engine;
            if doom.muzzle_flash_timer > 0.01 {
                let (flash_hex, range, intensity) = match doom.active_weapon {
                    DoomWeaponKind::CombatShotgun => (0x00FF_AA33, 18.0, 2.6),
                    DoomWeaponKind::SculkPlasma => (0x0022_EEFF, 16.0, 2.2),
                    DoomWeaponKind::BfgWardenBuster => (0x0033_FF66, 24.0, 3.2),
                    DoomWeaponKind::ChainsawAxe => (0x00FF_DD88, 10.0, 1.4),
                };
                raw_light_sources.push((
                    [main_cam_pos.x, main_cam_pos.y, main_cam_pos.z],
                    flash_hex,
                    range,
                    intensity,
                ));
            }
            // Subtle tactical flashlight aura around DOOM Marine so industrial corridors read crisply
            raw_light_sources.push((
                [main_cam_pos.x, main_cam_pos.y + 0.2, main_cam_pos.z],
                0x00EE_D8B8,
                14.0,
                1.15,
            ));

            // Eerie cyan sculk aura around the Cyber-Warden Boss
            if let Some(boss) = doom
                .enemies
                .iter()
                .find(|e| e.kind == DoomEnemyKind::WardenBoss && e.alive)
            {
                raw_light_sources.push((
                    [
                        f64::from(boss.pos.x),
                        f64::from(boss.pos.y + 1.9),
                        f64::from(boss.pos.z),
                    ],
                    0x0018_EEFF,
                    20.0,
                    3.0,
                ));
            }

            // Flying 3D projectiles + live colored dynamic lights
            for proj in &doom.projectiles {
                push_doom_projectile(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    proj.pos,
                    proj.kind,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
                let (col, r, inten) = match proj.kind {
                    DoomProjectileKind::PlayerPlasma => (0x0022_EEFF, 10.0, 1.8),
                    DoomProjectileKind::PlayerBfgOrb => (0x0033_FF66, 18.0, 2.8),
                    DoomProjectileKind::SkeletonBolt => (0x00FF_CC66, 6.0, 0.9),
                    DoomProjectileKind::WardenSonicWave => (0x0011_EEFF, 14.0, 2.2),
                };
                raw_light_sources.push((
                    [
                        f64::from(proj.pos.x),
                        f64::from(proj.pos.y),
                        f64::from(proj.pos.z),
                    ],
                    col,
                    r,
                    inten,
                ));
            }

            // Spinning 3D Medkits, Armor Vests, Ammo, Weapons & Red Keycard
            for pickup in &doom.pickups {
                if pickup.collected {
                    continue;
                }
                push_doom_pickup(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    pickup.pos,
                    pickup.kind,
                    self.elapsed_time,
                    pickup.bob_phase,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
        } else if self.state.sidescroller_active {
            let sc = &self.state.sidescroller_engine;
            // Spinning gleaming Emerald Coins & Golden Apple Power-Ups
            for pk in &sc.pickups {
                if pk.collected {
                    continue;
                }
                let bob = (self.elapsed_time * 3.8 + pk.phase).sin() * 0.14;
                let p = pk.pos + Vec3::new(0.0, bob, 0.0);
                if pk.is_powerup {
                    push_spinning_golden_coin(
                        &mut inject.extra_entity_verts,
                        &mut inject.additive_verts,
                        p,
                        self.elapsed_time * 1.4,
                        pk.phase,
                        white_uv,
                        cam_pos_f32,
                        main_cam_right,
                        main_cam_up,
                    );
                } else {
                    // Spinning faceted Emerald crystal pickup
                    let spin = glam::Mat4::from_translation(p)
                        * glam::Mat4::from_rotation_y(self.elapsed_time * 3.0 + pk.phase);
                    push_entity_box_uv(
                        &mut inject.extra_entity_verts,
                        spin,
                        Vec3::new(0.28, 0.38, 0.14),
                        cam_pos_f32,
                        [white_uv; 6],
                        0xFF3E_E676,
                        0x00F0_00F0,
                    );
                    push_entity_box_uv(
                        &mut inject.extra_entity_verts,
                        glam::Mat4::from_translation(p + Vec3::new(0.0, 0.04, 0.0))
                            * glam::Mat4::from_rotation_y(self.elapsed_time * 3.0 + pk.phase),
                        Vec3::new(0.16, 0.22, 0.18),
                        cam_pos_f32,
                        [white_uv; 6],
                        0xFFA8_FFBE,
                        0x00F0_00F0,
                    );
                }
            }
            // Brick & sparkle burst particles
            for pt in &sc.particles {
                let col = pack_rgba8(
                    f32::from(pt.color_rgb[0]) / 255.0,
                    f32::from(pt.color_rgb[1]) / 255.0,
                    f32::from(pt.color_rgb[2]) / 255.0,
                    1.0,
                );
                push_entity_box_uv(
                    &mut inject.extra_entity_verts,
                    glam::Mat4::from_translation(pt.pos),
                    Vec3::splat(pt.size),
                    cam_pos_f32,
                    [white_uv; 6],
                    col,
                    0x00F0_00F0,
                );
            }
            // Animated sliding Emerald Victory Flag pennant on the flagpole
            let flag_pos = Vec3::new(
                sc.flagpole_x - 0.62,
                sc.flag_banner_y,
                sc.origin.z as f32 + 0.5,
            );
            push_entity_box_uv(
                &mut inject.extra_entity_verts,
                glam::Mat4::from_translation(flag_pos),
                Vec3::new(1.1, 0.72, 0.14),
                cam_pos_f32,
                [white_uv; 6],
                0xFF42_E47A,
                0x00F0_00F0,
            );
            push_entity_box_uv(
                &mut inject.extra_entity_verts,
                glam::Mat4::from_translation(flag_pos),
                Vec3::new(0.45, 0.35, 0.18),
                cam_pos_f32,
                [white_uv; 6],
                0xFFF8_D648,
                0x00F0_00F0,
            );
        } else if self.state.fishing_active {
            let fish = &self.state.fishing_engine;
            let boat_pos = fish.boat_pos();
            let is_rowing = fish.phase == FishingPhase::BoatIntro && fish.intro_timer < 2.25;
            let boat_anchors = push_wooden_fishing_boat(
                &mut inject.extra_entity_verts,
                &mut inject.additive_verts,
                boat_pos,
                fish.player_yaw(),
                fish.row_angle(),
                is_rowing,
                self.elapsed_time,
                white_uv,
                cam_pos_f32,
                main_cam_right,
                main_cam_up,
            );
            let angler = push_seated_fishing_angler(
                &mut inject.extra_entity_verts,
                &boat_anchors,
                fish,
                self.fishing_action_held,
                self.elapsed_time,
                white_uv,
                cam_pos_f32,
            );
            raw_light_sources.push((
                [
                    f64::from(boat_pos.x),
                    f64::from(boat_pos.y + 1.8),
                    f64::from(boat_pos.z + 0.5),
                ],
                0x00FF_D688,
                12.0,
                1.25,
            ));

            if !matches!(
                fish.phase,
                FishingPhase::TitleMenu | FishingPhase::BoatIntro | FishingPhase::CatchCelebration
            ) {
                let bobber = fish.bobber_pos();
                let in_water = matches!(
                    fish.phase,
                    FishingPhase::WaitingForBite | FishingPhase::ReelingMinigame
                );
                let biting = (fish.phase == FishingPhase::WaitingForBite && fish.bite_active)
                    || fish.phase == FishingPhase::ReelingMinigame;
                push_fishing_rod_and_line(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    &angler,
                    fish.rod_bend(),
                    bobber,
                    in_water,
                    biting,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }

            if let Some((fish_pos, species, wobble)) = fish.held_fish_pose() {
                push_voxel_fish(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    species,
                    fish_pos,
                    fish.player_yaw() + wobble.to_degrees(),
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
                raw_light_sources.push((
                    [
                        f64::from(fish_pos.x),
                        f64::from(fish_pos.y + 0.2),
                        f64::from(fish_pos.z),
                    ],
                    0x00FF_EE66,
                    10.0,
                    1.8,
                ));
            }
        } else {
            // RPG / Narrative floating collectible relics
            for item in &self.state.collectibles {
                if item.collected {
                    continue;
                }
                push_spinning_golden_coin(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    item.pos + Vec3::new(0.0, 0.85, 0.0),
                    self.elapsed_time,
                    item.id as f32 * 1.1,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
        }

        if !raw_light_sources.is_empty() {
            inject.colored_lights =
                dynamic_light::select_colored(raw_light_sources.into_iter(), main_cam_pos);
        }

        // 4. Solid 3D Timeline Animated Actors (`sequence.actors`) inside real Horizon world!
        // During Play Mode, skip any placeholder actor already represented by a real native
        // Minecraft 26.3 Horizon entity (Villager, Wandering Trader, Iron Golem, Zombie, etc.)!
        if !self.state.surfer_active
            && !self.state.doom_active
            && !self.state.fishing_active
            && !self.state.sidescroller_active
        {
            for (actor_idx, actor) in self.state.sequence.actors.iter().enumerate() {
                if is_play {
                    let norm_actor = actor.name.replace('_', " ");
                    let backed_by_narrative_npc = self
                        .narrative_npc_entities
                        .iter()
                        .any(|(nm, _, _, _)| nm.eq_ignore_ascii_case(&actor.name));
                    let backed_by_rpg_entity = self.state.rpg_session.as_ref().is_some_and(|sess| {
                        sess.agents.values().any(|ag| {
                            ag.alive
                                && self.rpg_agent_entities.contains_key(&ag.id)
                                && self.state.rpg_project.prefab(&ag.prefab).is_some_and(|p| {
                                    p.display_name.eq_ignore_ascii_case(&actor.name)
                                        || p.display_name.eq_ignore_ascii_case(&norm_actor)
                                        || p.id.eq_ignore_ascii_case(&actor.name)
                                })
                        })
                    });
                    if backed_by_narrative_npc || backed_by_rpg_entity {
                        continue;
                    }
                }
                let eval_t = if let Some(frame) = &self.state.last_cutscene_frame {
                    frame.actor_time
                } else {
                    self.state.sequence.current_time
                };
                let (mut parts, _bones) = actor.evaluate_full(eval_t);
                // Non-destructive PIE override: shift rendered actor mesh without mutating authored keys!
                if is_play && let Some(rt_pos) = self.state.runtime_actor_positions.get(&actor_idx) {
                    let base_pos = actor.root_position.sample(eval_t, Vec3::ZERO);
                    let delta = *rt_pos - base_pos;
                    if delta.length_squared() > 1e-6 {
                        let shift = glam::Mat4::from_translation(delta);
                        for part in &mut parts {
                            part.world_matrix = shift * part.world_matrix;
                        }
                    }
                }
                let sel_bone = if !is_play {
                    match self.state.selection {
                        Selection::ActorBone { actor: a, bone } if a == actor_idx => Some(bone),
                        _ => None,
                    }
                } else {
                    None
                };
                let fx = self.state.cinematics.actor_fx.get(&actor.name);
                push_stylized_timeline_actor(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &parts,
                    white_uv,
                    sel_bone,
                    cam_pos_f32,
                    fx,
                    self.elapsed_time,
                );
            }
        }

        // 5. Posed Blockbench `.bbmodel` / Built-in 3D Props
        let empty_overrides = BTreeMap::new();
        for placed in &self.state.custom_models {
            let cubes = placed
                .model
                .evaluate(placed.position, placed.rotation_deg, &empty_overrides);
            for cube in cubes {
                let col = pack_rgba8(cube.color[0], cube.color[1], cube.color[2], 1.0);
                push_entity_box_uv(
                    &mut inject.extra_entity_verts,
                    cube.world_matrix,
                    cube.size,
                    cam_pos_f32,
                    [white_uv; 6],
                    col,
                    crate::overlay_geometry::FULL_BRIGHT_LIGHT,
                );
            }
        }

        // 5b. Configurable Rigid-Body Physics Blocks & Articulated 6-Limb Ragdolls!
        for block in &self.state.physics_world.blocks {
            push_physics_block(&mut inject.extra_entity_verts, block, white_uv, cam_pos_f32);
        }
        for ragdoll in &self.state.physics_world.ragdolls {
            push_ragdoll_body(
                &mut inject.extra_entity_verts,
                ragdoll,
                white_uv,
                cam_pos_f32,
            );
        }

        // 5c. V8 Scene Portals (glowing translucent curtain in BOTH Editor & Play) + Live RPG FSM Agents & HP Bars!
        for scene in &self.state.scene_registry.scenes {
            for portal in &scene.portals {
                push_portal_gizmo(
                    &mut inject.debug_lines,
                    &mut inject.additive_verts,
                    portal,
                    !is_play && primary.show_gizmos,
                    white_uv,
                    cam_pos_f32,
                    self.elapsed_time,
                );
            }
        }
        if is_play && let Some(sess) = &self.state.rpg_session {
            for agent in sess.agents.values() {
                if !agent.alive {
                    continue;
                }
                let prefab = self.state.rpg_project.prefab(&agent.prefab);
                let hostile = prefab.is_some_and(|p| p.fsm.is_some());
                let cur_hp = agent.stats.get("hp");
                let max_hp = prefab
                    .and_then(|p| p.stats.get("hp").copied())
                    .unwrap_or(20.0)
                    .max(1.0);
                let hp_frac = (cur_hp / max_hp) as f32;
                let agent_pos = Vec3::from_array(agent.pos);
                // If this agent is already rendered as a live Horizon 26.3 entity (e.g. minecraft:zombie),
                // render ONLY the crisp floating 3D HP bar above it — never a duplicate overlapping voxel body!
                if self.rpg_agent_entities.contains_key(&agent.id) {
                    if hostile || hp_frac < 0.999 {
                        push_agent_health_bar(
                            &mut inject.extra_entity_verts,
                            agent_pos + Vec3::new(0.0, 2.58, 0.0),
                            hp_frac,
                            hostile,
                            white_uv,
                            cam_pos_f32,
                            main_cam_right,
                            main_cam_up,
                        );
                    }
                } else {
                    let to_player = self.state.telemetry.player_pos - agent_pos;
                    let yaw = (-to_player.x).atan2(to_player.z);
                    let moving = agent.fsm.as_ref().is_some_and(|f| {
                        !matches!(
                            f.state,
                            studio_gameplay::FsmState::Idle | studio_gameplay::FsmState::Dead
                        )
                    });
                    push_rpg_agent_and_health_bar(
                        &mut inject.extra_entity_verts,
                        agent_pos,
                        yaw,
                        hp_frac,
                        hostile,
                        moving,
                        self.elapsed_time,
                        white_uv,
                        cam_pos_f32,
                        main_cam_right,
                        main_cam_up,
                    );
                }
            }
        }

        // 6. 3D Editor Gizmos & Wireframe Overlays (world grid, lights, triggers, camera path, skeletons)
        if !is_play && primary.show_gizmos {
            // V8 Scene Spawn Points, RPG Spawners & Sequencer Named Cameras
            for scene in &self.state.scene_registry.scenes {
                for sp in &scene.spawns {
                    push_spawn_point_gizmo(
                        &mut inject.debug_lines,
                        &mut inject.extra_entity_verts,
                        Vec3::from_array(sp.pos),
                        sp.yaw,
                        white_uv,
                        cam_pos_f32,
                    );
                }
            }
            for spawner in &self.state.rpg_project.spawners {
                push_spawner_gizmo(
                    &mut inject.debug_lines,
                    &mut inject.extra_entity_verts,
                    spawner,
                    white_uv,
                    cam_pos_f32,
                );
            }
            push_named_camera_gizmos(
                &mut inject.debug_lines,
                &self.state.sequencer,
                self.state.sequence.current_time,
                cam_pos_f32,
            );
            if self.state.overlays.show_grid {
                let origin = Vec3::new(
                    self.state.world_spawn.x.floor(),
                    self.state.world_spawn.y.floor() + 0.02,
                    self.state.world_spawn.z.floor(),
                );
                push_world_grid(&mut inject.debug_lines, cam_pos_f32, origin, 8);
            }
            if self.state.overlays.show_camera_path {
                push_camera_path(&mut inject.debug_lines, &self.state.sequence, cam_pos_f32);
                let dir_pose = self
                    .state
                    .sequence
                    .camera
                    .sample(self.state.sequence.current_time);
                push_camera_frustum(&mut inject.debug_lines, dir_pose, cam_pos_f32);
            }
            let selected_light_idx = match self.state.selection {
                Selection::SceneLight(idx) => Some(idx),
                _ => self.state.cinematics.lighting.selected_light,
            };
            push_scene_light_gizmos(
                &mut inject.debug_lines,
                &self.state.cinematics.lighting.lights,
                selected_light_idx,
                cam_pos_f32,
            );

            // Render 3D Trigger Zones (box or cylinder) & `[E]` Interaction Beacons + NpcTalk connectors
            if self.state.overlays.show_trigger_zone {
                let t_now = self.state.sequence.current_time;
                for (idx, inter) in self.state.npc_world.interactions.iter().enumerate() {
                    let is_sel = self.state.selection == Selection::Interaction(idx);
                    if let Some(box_size) = inter.box_size {
                        push_trigger_box_gizmo(
                            &mut inject.debug_lines,
                            inter.position,
                            box_size,
                            inter.color_rgb,
                            is_sel,
                            cam_pos_f32,
                        );
                    } else {
                        push_trigger_zone_gizmo(
                            &mut inject.debug_lines,
                            inter.position,
                            inter.radius,
                            inter.color_rgb,
                            is_sel,
                            cam_pos_f32,
                        );
                    }
                    if let InteractionKind::NpcTalk { npc_name } = &inter.kind {
                        let target_pos = self
                            .state
                            .find_actor_index(npc_name)
                            .and_then(|a_idx| self.state.sequence.actors.get(a_idx))
                            .map(|actor| {
                                actor.root_position.sample(t_now, Vec3::ZERO) + Vec3::Y * 1.1
                            })
                            .or_else(|| {
                                let needle = npc_name.to_ascii_lowercase();
                                self.state
                                    .telemetry
                                    .entities
                                    .iter()
                                    .find(|e| {
                                        e.custom_name.as_deref().is_some_and(|cn| {
                                            cn.to_ascii_lowercase().contains(&needle)
                                        }) || e.kind.to_ascii_lowercase().contains(&needle)
                                    })
                                    .map(|e| e.pos + Vec3::Y * 1.1)
                            });
                        if let Some(npc_target) = target_pos {
                            let start = if inter.box_size.is_some() {
                                inter.position
                            } else {
                                inter.position + Vec3::Y * 1.1
                            };
                            let alpha = if is_sel { 0xEEu32 } else { 0x99u32 };
                            let rgb = inter.color_rgb;
                            let line_argb = (alpha << 24)
                                | (u32::from(rgb[0]) << 16)
                                | (u32::from(rgb[1]) << 8)
                                | u32::from(rgb[2]);
                            push_dashed_line(
                                &mut inject.debug_lines,
                                start,
                                npc_target,
                                cam_pos_f32,
                                line_argb,
                                if is_sel { 2.0 } else { 1.3 },
                                0.32,
                            );
                        }
                    }
                }
            }

            // Skeleton bones + optional onion skinning
            if self.state.overlays.show_skeleton && !self.state.surfer_active {
                for (actor_idx, actor) in self.state.sequence.actors.iter().enumerate() {
                    let (_parts, bones) = actor.evaluate_full(self.state.sequence.current_time);
                    let sel_bone = match self.state.selection {
                        Selection::ActorBone { actor: a, bone } if a == actor_idx => Some(bone),
                        _ => None,
                    };
                    push_skeleton_gizmos(&mut inject.debug_lines, &bones, sel_bone, cam_pos_f32);

                    if self.state.overlays.onion_skin_enabled {
                        let step_s = f64::from(self.state.overlays.onion_skin_step_frames.max(1))
                            / self.state.sequence.fps.max(1.0);
                        for k in 1..=self.state.overlays.onion_skin_prev {
                            let t = (self.state.sequence.current_time - f64::from(k) * step_s)
                                .max(0.0);
                            let (parts, _) = actor.evaluate_full(t);
                            push_onion_skin_ghost(
                                &mut inject.debug_lines,
                                &parts,
                                cam_pos_f32,
                                0x99FF_5555,
                            );
                        }
                        for k in 1..=self.state.overlays.onion_skin_next {
                            let t = (self.state.sequence.current_time + f64::from(k) * step_s)
                                .min(self.state.sequence.duration);
                            let (parts, _) = actor.evaluate_full(t);
                            push_onion_skin_ghost(
                                &mut inject.debug_lines,
                                &parts,
                                cam_pos_f32,
                                0x9944_DD77,
                            );
                        }
                    }
                }
            }

            // Live Voxel Block Editor & Schematic 3D wireframe previews
            if self.state.voxel.enabled {
                // Always display active Schematic Capture Region (Pos 1..Pos 2) when defined or selecting
                if let Some(p1) = self.state.voxel.schematic_pos1
                    && (self.state.voxel.tool == VoxelEditTool::SchematicSelect
                        || self.state.voxel.schematic_pos2.is_some())
                {
                    let is_active = self.state.voxel.tool == VoxelEditTool::SchematicSelect;
                    let p2 = self
                        .state
                        .voxel
                        .schematic_pos2
                        .or_else(|| {
                            if is_active {
                                self.state.voxel.hovered.map(|h| h.block)
                            } else {
                                None
                            }
                        })
                        .unwrap_or(p1);
                    let min = p1.min(p2).as_vec3();
                    let max = (p1.max(p2) + IVec3::ONE).as_vec3();
                    let box_col = if is_active { 0xFFFF_9C3B } else { 0xCC47_72B3 };
                    push_wire_box(
                        &mut inject.debug_lines_on_top,
                        (min + max) * 0.5,
                        max - min,
                        cam_pos_f32,
                        box_col,
                        if is_active { 2.5 } else { 1.8 },
                    );
                    push_wire_box(
                        &mut inject.debug_lines_on_top,
                        p1.as_vec3() + Vec3::splat(0.5),
                        Vec3::splat(1.04),
                        cam_pos_f32,
                        0xFF47_72B3,
                        2.0,
                    );
                    if let Some(done_p2) = self.state.voxel.schematic_pos2 {
                        push_wire_box(
                            &mut inject.debug_lines_on_top,
                            done_p2.as_vec3() + Vec3::splat(0.5),
                            Vec3::splat(1.04),
                            cam_pos_f32,
                            0xFFFF_9C3B,
                            2.0,
                        );
                    }
                }

                // Sculpting previews ONLY when actively sculpting (Select mode stays completely clean!)
                if self.state.voxel.is_sculpting() {
                    // Subtle Mirror Symmetry guides when Mirror X or Mirror Z is active
                    if self.state.voxel.mirror_x || self.state.voxel.mirror_z {
                        let mo = self.state.voxel.mirror_origin.as_vec3() + Vec3::splat(0.5);
                        if self.state.voxel.mirror_x {
                            push_dashed_line(
                                &mut inject.debug_lines,
                                Vec3::new(mo.x, mo.y, mo.z - 12.0),
                                Vec3::new(mo.x, mo.y, mo.z + 12.0),
                                cam_pos_f32,
                                0xBB47_90E0,
                                1.6,
                                0.45,
                            );
                        }
                        if self.state.voxel.mirror_z {
                            push_dashed_line(
                                &mut inject.debug_lines,
                                Vec3::new(mo.x - 12.0, mo.y, mo.z),
                                Vec3::new(mo.x + 12.0, mo.y, mo.z),
                                cam_pos_f32,
                                0xBBE0_7A47,
                                1.6,
                                0.45,
                            );
                        }
                    }

                    match self.state.voxel.tool {
                        VoxelEditTool::Select => {}
                        VoxelEditTool::Extrude => {
                            if let Some(hit) = self.state.voxel.hovered {
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    hit.block.as_vec3() + Vec3::splat(0.5),
                                    Vec3::splat(1.01),
                                    cam_pos_f32,
                                    0xCCFF_E040,
                                    1.6,
                                );
                                let depth = self.state.voxel.extrude_depth.clamp(1, 24);
                                let base = if self.state.voxel.extrude_mode
                                    == ExtrudeMode::CoplanarRegion
                                {
                                    compute_coplanar_region(hit.block, hit.normal, 128, |c| {
                                        bridge.get_block_state(c)
                                    })
                                } else {
                                    vec![hit.block]
                                };
                                let cells = compute_extrude_cells(&base, hit.normal, depth);
                                if let Some(&first) = cells.first() {
                                    let (mut lo, mut hi) = (first, first);
                                    for &c in &cells[1..] {
                                        lo = lo.min(c);
                                        hi = hi.max(c);
                                    }
                                    let min = lo.as_vec3();
                                    let max = (hi + IVec3::ONE).as_vec3();
                                    push_wire_box(
                                        &mut inject.debug_lines_on_top,
                                        (min + max) * 0.5,
                                        max - min,
                                        cam_pos_f32,
                                        0xFF4A_C8FF,
                                        2.5,
                                    );
                                }
                                if base.len() > 1 {
                                    let (mut blo, mut bhi) = (base[0], base[0]);
                                    for &c in &base[1..] {
                                        blo = blo.min(c);
                                        bhi = bhi.max(c);
                                    }
                                    let bmin = blo.as_vec3();
                                    let bmax = (bhi + IVec3::ONE).as_vec3();
                                    push_wire_box(
                                        &mut inject.debug_lines_on_top,
                                        (bmin + bmax) * 0.5,
                                        bmax - bmin,
                                        cam_pos_f32,
                                        0xAA47_72B3,
                                        1.6,
                                    );
                                }
                            }
                        }
                        VoxelEditTool::WallLine => {
                            let h = self.state.voxel.wall_height.clamp(1, 24);
                            if let Some(anchor) = self.state.voxel.wall_anchor {
                                let end = self
                                    .state
                                    .voxel
                                    .hovered
                                    .map(|hit| hit.adjacent)
                                    .unwrap_or(anchor);
                                let base_cols = compute_wall_line_cells(anchor, end, 1);
                                if base_cols.len() <= 64 {
                                    for col in &base_cols {
                                        let min = col.as_vec3();
                                        let ext = Vec3::new(1.0, h as f32, 1.0);
                                        push_wire_box(
                                            &mut inject.debug_lines_on_top,
                                            min + ext * 0.5,
                                            ext,
                                            cam_pos_f32,
                                            0xFF40_E0FF,
                                            1.8,
                                        );
                                    }
                                }
                                let lo = anchor.min(end);
                                let hi = anchor.max(end) + IVec3::new(0, h - 1, 0);
                                let min = lo.as_vec3();
                                let max = (hi + IVec3::ONE).as_vec3();
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    (min + max) * 0.5,
                                    max - min,
                                    cam_pos_f32,
                                    0xCC47_72B3,
                                    2.3,
                                );
                            } else if let Some(hit) = self.state.voxel.hovered {
                                let min = hit.adjacent.as_vec3();
                                let ext = Vec3::new(1.0, h as f32, 1.0);
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    min + ext * 0.5,
                                    ext,
                                    cam_pos_f32,
                                    0xFF40_E0FF,
                                    2.2,
                                );
                            }
                        }
                        VoxelEditTool::SchematicSelect => {
                            if let Some(hit) = self.state.voxel.hovered {
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    hit.block.as_vec3() + Vec3::splat(0.5),
                                    Vec3::splat(1.02),
                                    cam_pos_f32,
                                    0xFFFF_9C3B,
                                    2.2,
                                );
                            }
                        }
                        VoxelEditTool::SchematicPaste => {
                            if let Some(hit) = self.state.voxel.hovered
                                && let Some(schem) = self.state.schematics.selected_schematic()
                            {
                                let turns = self.state.voxel.schematic_rotation % 4;
                                let (sx, sz) = if turns % 2 == 1 {
                                    (schem.size[2], schem.size[0])
                                } else {
                                    (schem.size[0], schem.size[2])
                                };
                                let sy = schem.size[1];
                                let min = hit.adjacent.as_vec3();
                                let ext = Vec3::new(
                                    sx.max(1) as f32,
                                    sy.max(1) as f32,
                                    sz.max(1) as f32,
                                );
                                let center = min + ext * 0.5;
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    center,
                                    ext,
                                    cam_pos_f32,
                                    0xFF56_B6F5,
                                    2.5,
                                );
                                // Anchor block highlight + front-facing direction indicator (turns with R!)
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    min + Vec3::splat(0.5),
                                    Vec3::splat(1.02),
                                    cam_pos_f32,
                                    0xFFFF_E040,
                                    1.8,
                                );
                                let fwd = match turns {
                                    1 => Vec3::NEG_X,
                                    2 => Vec3::NEG_Z,
                                    3 => Vec3::X,
                                    _ => Vec3::Z,
                                };
                                let arrow_base = Vec3::new(center.x, min.y + 0.15, center.z);
                                let arrow_tip = arrow_base + fwd * (ext.x.min(ext.z) * 0.45).max(0.8);
                                push_line(
                                    &mut inject.debug_lines_on_top,
                                    arrow_base,
                                    arrow_tip,
                                    cam_pos_f32,
                                    0xFFFF_C845,
                                    2.4,
                                );
                            }
                        }
                        VoxelEditTool::PlaceTrigger => {
                            if let Some(hit) = self.state.voxel.hovered {
                                let center = hit.adjacent.as_vec3() + Vec3::new(0.5, 1.5, 0.5);
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    center,
                                    Vec3::splat(3.0),
                                    cam_pos_f32,
                                    0xFFA8_70FF,
                                    2.2,
                                );
                            }
                        }
                        VoxelEditTool::Place
                        | VoxelEditTool::Break
                        | VoxelEditTool::Paint
                        | VoxelEditTool::Eyedropper
                        | VoxelEditTool::BrushSphere
                        | VoxelEditTool::BoxFill => {
                            if let Some(hit) = self.state.voxel.hovered {
                                let block_center = hit.block.as_vec3() + Vec3::splat(0.5);
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    block_center,
                                    Vec3::splat(1.01),
                                    cam_pos_f32,
                                    0xFFFF_E040,
                                    2.4,
                                );
                                let adj_center = hit.adjacent.as_vec3() + Vec3::splat(0.5);
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    adj_center,
                                    Vec3::splat(1.01),
                                    cam_pos_f32,
                                    0xFF5B_C236,
                                    2.0,
                                );
                            }
                            if let Some(anchor) = self.state.voxel.box_anchor {
                                let end = self
                                    .state
                                    .voxel
                                    .hovered
                                    .map(|h| h.adjacent)
                                    .unwrap_or(anchor);
                                let min = anchor.min(end).as_vec3();
                                let max = (anchor.max(end) + IVec3::ONE).as_vec3();
                                push_wire_box(
                                    &mut inject.debug_lines_on_top,
                                    (min + max) * 0.5,
                                    max - min,
                                    cam_pos_f32,
                                    0xFF40_E0FF,
                                    2.5,
                                );
                            }
                        }
                    }
                }
            }

            if let Selection::LiveEntity(sel_id) = self.state.selection
                && let Some(ent) = self
                    .state
                    .telemetry
                    .entities
                    .iter()
                    .find(|e| e.id == sel_id)
            {
                push_wire_box(
                    &mut inject.debug_lines_on_top,
                    ent.pos + Vec3::new(0.0, 0.9, 0.0),
                    Vec3::new(0.85, 1.85, 0.85),
                    cam_pos_f32,
                    0xFF5B_C236,
                    2.6,
                );
            }
        }

        // 7. Multi-Viewport GPU `WorldViews` (zero chunk VRAM duplication!)
        //    Also powers true reversed-Z Orthographic 2D projection when `SideScroller2D` ortho is active!
        let use_sidescroller_ortho = self.primary_uses_sidescroller_ortho();
        let open_ids = self.state.open_viewport_ids();
        for vp in &self.state.viewports {
            if !open_ids.contains(&vp.id) {
                continue;
            }
            let is_primary = vp.id == PRIMARY_VIEWPORT_ID;
            let primary_sc_ortho = is_primary && use_sidescroller_ortho;
            if is_primary && !vp.camera_binding.is_ortho() && !primary_sc_ortho {
                continue;
            }
            let view_id = if is_primary {
                ORTHO_PRIMARY_VIEW_ID
            } else {
                vp.id
            };
            let (w, h) = if is_primary && self.state.standalone_mode {
                self.gpu
                    .as_ref()
                    .map(|g| {
                        (
                            g.surface_config.width.clamp(128, 1920),
                            g.surface_config.height.clamp(128, 1080),
                        )
                    })
                    .unwrap_or((1600, 920))
            } else {
                (
                    vp.desired_size[0].clamp(128, 1920),
                    vp.desired_size[1].clamp(128, 1080),
                )
            };
            let wv = if primary_sc_ortho {
                let ortho_h = self
                    .state
                    .engine_overrides
                    .sidescroller_ortho_half_height
                    .clamp(4.0, 18.0);
                WorldView::new(view_id, main_cam_pos, 180.0, 0.0, 35.0, [w, h])
                    .with_ortho_half_height(ortho_h)
                    .with_debug_lines(false)
            } else {
                let resolved = resolve_slot_camera(vp, &self.state, bridge);
                let mut v = WorldView::new(
                    view_id,
                    resolved.position,
                    resolved.yaw,
                    resolved.pitch,
                    resolved.fov_degrees,
                    [w, h],
                )
                .with_roll(resolved.roll)
                .with_debug_lines(vp.show_gizmos && !is_play);
                if let Some(ortho_h) = resolved.ortho_half_height {
                    v = v.with_ortho_half_height(ortho_h);
                }
                v
            };
            inject.extra_views.push(wv);
        }

        // Rebase all injected Studio vertices, debug lines, and dynamic lights from `main_cam_pos`
        // to Horizon's exact sub-tick interpolated render camera inside `game.rs::render()`.
        // Eliminates 100% of NPC / HP-bar / light / shadow jitter while walking, jumping, or in F5!
        inject.geometry_origin = Some(main_cam_pos);
        inject
    }
}

impl StudioHost for McRustStudioHost {
    fn on_ready(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let Some(window) = bridge.window().cloned() else {
            return;
        };
        if self.config.standalone_mode {
            let title = self
                .config
                .showcase
                .map(|k| format!("{} — MC Rust Studio", k.short_label()))
                .unwrap_or_else(|| "MC Rust Studio — Experience".to_owned());
            window.set_title(&title);
        } else {
            window.set_title("MC Rust Studio — Horizon Minecraft 26.3");
        }
        let _ = window.request_inner_size(winit::dpi::LogicalSize::new(1600.0, 920.0));

        // 1. Initialize egui + swapchain surface + PostFxPool sharing Horizon's wgpu Device/Queue
        let (surface, surface_config, egui_ctx, egui_state, egui_renderer) = {
            let Some(renderer) = bridge.renderer() else {
                return;
            };
            let (surface, surface_config) = renderer
                .create_studio_surface(window.clone())
                .expect("create Studio swapchain surface on Horizon's wgpu device");

            let egui_ctx = egui::Context::default();
            apply_theme(&egui_ctx);

            let egui_state = egui_winit::State::new(
                egui_ctx.clone(),
                egui::ViewportId::ROOT,
                &*window,
                Some(window.scale_factor() as f32),
                None,
                None,
            );

            let egui_renderer = egui_wgpu::Renderer::new(
                &renderer.device,
                surface_config.format,
                egui_wgpu::RendererOptions::default(),
            );
            (surface, surface_config, egui_ctx, egui_state, egui_renderer)
        };

        // 2. Populate live 1:1 Minecraft 26.3 Block Catalog & baked isometric icons
        let catalog = build_block_catalog(bridge.block_registry());
        let (assets, render_assets, tables) = bridge.assets_and_tables();
        let baked_icons = bake_block_icons(&catalog, assets, render_assets, tables, 32);
        let icon_handle = egui_ctx.load_texture(
            "studio_block_icons",
            baked_icons.to_color_image(),
            egui::TextureOptions::NEAREST,
        );
        self.state.block_icons = baked_icons.icon_map(icon_handle.id());
        self.state.block_catalog = catalog;
        if let Some(first) = self.state.hotbar[0].clone() {
            self.state
                .catalog_state
                .sync_from_state(&self.state.block_catalog, first);
        }

        self.skin_atlas.load_vanilla_skins(bridge.resources_dir());

        self.gpu = Some(GpuUiRuntime {
            surface,
            surface_config,
            egui_ctx,
            egui_state,
            egui_renderer,
            postfx_pool: PostFxPool::new(),
            viewport_textures: BTreeMap::new(),
            _block_icon_handle: Some(icon_handle),
        });

        // 3. Apply CLI workspace, layout, shader pack, and cinematics presets
        if let Some(ws) = self.config.workspace {
            self.state.forced_workspace = Some(ws);
            self.state.set_workspace(ws);
        }
        if let Some(layout) = self.config.layout {
            self.state.apply_viewport_layout(layout);
        }
        if let Some(pack) = self.config.shader_pack.clone() {
            let label = pack
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Custom Shader".to_owned());
            match bridge.load_shader_pack(Some(&pack)) {
                Ok(()) => {
                    self.state.active_shader_label = label;
                }
                Err(err) => {
                    eprintln!("[studio-engine] Shader pack load error: {err}");
                }
            }
        }
        if let Some(preset) = self.config.postfx_preset {
            self.state.cinematics.postfx = PostFxStack::from_preset(preset);
            self.state.cinematics.postfx.enabled = true;
            self.state.engine_overrides.cinematics_fx = true;
        }
        if self.config.demo_cinematics {
            self.apply_demo_cinematics_preset();
        }

        // Keep OS cursor unlocked & visible on startup
        self.play_cursor_captured = false;
        bridge.set_cursor_captured(false);

        // 4. Open or create initial real Horizon Minecraft 26.3 World Project (or Showcase!)
        self.open_or_create_initial_world(bridge);

        if self.config.start_in_play_mode
            && self.config.showcase.is_none()
            && self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
        {
            self.state.enter_play_mode();
            bridge.set_editor_paused(false);
        }
    }

    fn on_window_event(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        event: &WindowEvent,
    ) -> bool {
        let Some(window) = bridge.window().cloned() else {
            return true;
        };

        if matches!(event, WindowEvent::CloseRequested) {
            bridge.request_exit();
            return true;
        }

        match event {
            WindowEvent::Focused(false) => {
                self.surfer_duck_held = false;
                if self.play_cursor_captured {
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos_px = [position.x, position.y];
            }
            WindowEvent::Resized(new_size) => {
                if new_size.width > 0
                    && new_size.height > 0
                    && let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer())
                {
                    let max = renderer.device.limits().max_texture_dimension_2d;
                    gpu.surface_config.width = new_size.width.clamp(1, max);
                    gpu.surface_config.height = new_size.height.clamp(1, max);
                    gpu.surface.configure(&renderer.device, &gpu.surface_config);
                }
                return true;
            }
            _ => {}
        }

        // 3. Global Studio Mode Hotkeys + Minecraft Surfer + Narrative Dialogue Shortcuts
        if let WindowEvent::KeyboardInput {
            event:
                KeyEvent {
                    physical_key: PhysicalKey::Code(code),
                    state: key_state,
                    repeat,
                    ..
                },
            ..
        } = event
        {
            let pressed = *key_state == ElementState::Pressed;

            // Minecraft Surfer Arcade Controls (cursor stays free, instant arcade response!)
            if self.state.surfer_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            {
                match self.state.surfer_engine.phase {
                    SurferPhase::TitleMenu => {
                        if pressed && !repeat && matches!(code, KeyCode::Space | KeyCode::Enter) {
                            self.state
                                .pending_commands
                                .push(StudioCommand::StartSurferRun);
                            return true;
                        }
                    }
                    SurferPhase::IntroCutscene => {
                        if pressed && !repeat && *code == KeyCode::KeyR {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartSurferRun);
                            return true;
                        }
                    }
                    SurferPhase::Running => match code {
                        KeyCode::KeyA | KeyCode::ArrowLeft if pressed && !repeat => {
                            self.surfer_input.move_left_pressed = true;
                            return true;
                        }
                        KeyCode::KeyD | KeyCode::ArrowRight if pressed && !repeat => {
                            self.surfer_input.move_right_pressed = true;
                            return true;
                        }
                        KeyCode::Space | KeyCode::KeyW | KeyCode::ArrowUp if pressed && !repeat => {
                            self.surfer_input.jump_pressed = true;
                            return true;
                        }
                        KeyCode::KeyS | KeyCode::ShiftLeft | KeyCode::ArrowDown => {
                            self.surfer_duck_held = pressed;
                            return true;
                        }
                        KeyCode::KeyR if pressed && !repeat => {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartSurferRun);
                            return true;
                        }
                        _ => {}
                    },
                    SurferPhase::BustedByWarden => {
                        if pressed
                            && !repeat
                            && matches!(code, KeyCode::Space | KeyCode::Enter | KeyCode::KeyR)
                        {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartSurferRun);
                            return true;
                        }
                    }
                }
            }

            // DOOMCRAFT: Deep Dark Classic DOOM First-Person Controls!
            if self.state.doom_active && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            {
                match self.state.doom_engine.phase {
                    DoomPhase::TitleMenu => {
                        if pressed && !repeat && matches!(code, KeyCode::Space | KeyCode::Enter) {
                            self.state.pending_commands.push(StudioCommand::StartDoomRun);
                            return true;
                        }
                    }
                    DoomPhase::Playing => match code {
                        KeyCode::KeyW | KeyCode::ArrowUp => {
                            self.doom_keys.w = pressed;
                            return true;
                        }
                        KeyCode::KeyS | KeyCode::ArrowDown => {
                            self.doom_keys.s = pressed;
                            return true;
                        }
                        KeyCode::KeyA => {
                            self.doom_keys.a = pressed;
                            return true;
                        }
                        KeyCode::KeyD => {
                            self.doom_keys.d = pressed;
                            return true;
                        }
                        KeyCode::ArrowLeft => {
                            self.doom_keys.turn_left = pressed;
                            return true;
                        }
                        KeyCode::ArrowRight => {
                            self.doom_keys.turn_right = pressed;
                            return true;
                        }
                        KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                            self.doom_keys.sprint = pressed;
                            return true;
                        }
                        KeyCode::Space | KeyCode::ControlLeft | KeyCode::ControlRight => {
                            self.doom_keys.fire_key = pressed;
                            return true;
                        }
                        KeyCode::Digit1 if pressed && !repeat => {
                            self.doom_select_weapon = Some(1);
                            return true;
                        }
                        KeyCode::Digit2 if pressed && !repeat => {
                            self.doom_select_weapon = Some(2);
                            return true;
                        }
                        KeyCode::Digit3 if pressed && !repeat => {
                            self.doom_select_weapon = Some(3);
                            return true;
                        }
                        KeyCode::Digit4 if pressed && !repeat => {
                            self.doom_select_weapon = Some(4);
                            return true;
                        }
                        KeyCode::KeyQ if pressed && !repeat => {
                            self.doom_wheel_delta = -1;
                            return true;
                        }
                        KeyCode::KeyE if pressed && !repeat => {
                            self.doom_wheel_delta = 1;
                            return true;
                        }
                        KeyCode::KeyR if pressed && !repeat => {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartDoomRun);
                            return true;
                        }
                        _ => {}
                    },
                    DoomPhase::Victory | DoomPhase::Dead => {
                        if pressed
                            && !repeat
                            && matches!(code, KeyCode::Space | KeyCode::Enter | KeyCode::KeyR)
                        {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartDoomRun);
                            return true;
                        }
                    }
                }
            }

            // Emerald Kingdom 2D Orthographic Side-Scroller Mario Controls!
            if self.state.sidescroller_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                && !self.state.standalone_pause_open
            {
                match self.state.sidescroller_engine.phase {
                    SideScrollerPhase::TitleMenu => {
                        if pressed && !repeat && matches!(code, KeyCode::Space | KeyCode::Enter) {
                            self.state
                                .pending_commands
                                .push(StudioCommand::StartSideScrollerRun);
                            return true;
                        }
                    }
                    SideScrollerPhase::CourseClear | SideScrollerPhase::GameOver => {
                        if pressed
                            && !repeat
                            && matches!(code, KeyCode::Space | KeyCode::Enter | KeyCode::KeyR)
                        {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartSideScrollerRun);
                            return true;
                        }
                    }
                    _ => match code {
                        KeyCode::KeyA | KeyCode::ArrowLeft => {
                            self.sidescroller_input.move_left = pressed;
                            return true;
                        }
                        KeyCode::KeyD | KeyCode::ArrowRight => {
                            self.sidescroller_input.move_right = pressed;
                            return true;
                        }
                        KeyCode::Space | KeyCode::KeyW | KeyCode::ArrowUp => {
                            if pressed && !self.sidescroller_input.jump_held {
                                self.sidescroller_input.jump_just_pressed = true;
                            } else if !pressed && self.sidescroller_input.jump_held {
                                self.sidescroller_input.jump_just_released = true;
                            }
                            self.sidescroller_input.jump_held = pressed;
                            return true;
                        }
                        KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                            self.sidescroller_input.sprint = pressed;
                            return true;
                        }
                        KeyCode::KeyC if pressed && !repeat => {
                            self.state.engine_overrides.cinematics_fx = true;
                            let crt_on = self.state.cinematics.postfx.enabled
                                && (self.state.cinematics.postfx.fisheye_curvature > 0.05
                                    || self.state.cinematics.postfx.crt_scanlines > 0.05);
                            self.state.cinematics.postfx = if crt_on {
                                PostFxStack::from_preset(PostFxPreset::Clean)
                            } else {
                                PostFxStack::from_preset(PostFxPreset::RetroCrt)
                            };
                            return true;
                        }
                        KeyCode::KeyO if pressed && !repeat => {
                            self.state.engine_overrides.sidescroller_orthographic =
                                !self.state.engine_overrides.sidescroller_orthographic;
                            return true;
                        }
                        KeyCode::KeyR if pressed && !repeat => {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartSideScrollerRun);
                            return true;
                        }
                        _ => {}
                    },
                }
            }

            // Riverfront Fishing (Stardew Style) Keyboard Controls!
            if self.state.fishing_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            {
                match self.state.fishing_engine.phase {
                    FishingPhase::TitleMenu => {
                        if pressed && !repeat && matches!(code, KeyCode::Space | KeyCode::Enter) {
                            self.state
                                .pending_commands
                                .push(StudioCommand::StartFishingRun);
                            return true;
                        }
                    }
                    _ => match code {
                        KeyCode::Space | KeyCode::Enter => {
                            if pressed && !self.fishing_action_held {
                                self.fishing_action_pressed = true;
                            } else if !pressed && self.fishing_action_held {
                                self.fishing_action_released = true;
                            }
                            self.fishing_action_held = pressed;
                            return true;
                        }
                        KeyCode::KeyA | KeyCode::ArrowLeft if pressed => {
                            self.fishing_yaw_nudge -= 2.5;
                            return true;
                        }
                        KeyCode::KeyD | KeyCode::ArrowRight if pressed => {
                            self.fishing_yaw_nudge += 2.5;
                            return true;
                        }
                        KeyCode::KeyR if pressed && !repeat => {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartFishingRun);
                            return true;
                        }
                        _ => {}
                    },
                }
            }

            // ── Custom Play Gamemode & Input Locks (Surfer / Fishing / DOOM / Adventure / RPG) ──
            if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
                let effective_gm = self.state.effective_play_gamemode();
                let creator_creative_override = effective_gm == PlayGamemode::Creative;
                let block_vanilla_inv = !creator_creative_override
                    && (self.state.engine_overrides.vanilla_inventory_blocked()
                        || self.state.surfer_active
                        || self.state.fishing_active
                        || self.state.sidescroller_active
                        || self.state.doom_active);
                let block_hotbar_keys = !creator_creative_override
                    && (effective_gm == PlayGamemode::CustomLocked
                        || self.state.surfer_active
                        || self.state.fishing_active
                        || self.state.sidescroller_active);

                // In Surfer / Fishing / CustomLocked modes, block vanilla inventory (E), item drop (Q),
                // offhand swap (F), and unused hotbar slot keys (1..9) on BOTH press and release!
                if block_hotbar_keys
                    && matches!(
                        code,
                        KeyCode::KeyE
                            | KeyCode::KeyQ
                            | KeyCode::KeyF
                            | KeyCode::Digit1
                            | KeyCode::Digit2
                            | KeyCode::Digit3
                            | KeyCode::Digit4
                            | KeyCode::Digit5
                            | KeyCode::Digit6
                            | KeyCode::Digit7
                            | KeyCode::Digit8
                            | KeyCode::Digit9
                    )
                {
                    return true;
                }

                // Dedicated Interaction Key (`[F]` by default, or `[E]` when configured / vanilla inventory disabled)
                let interact_key = self.state.active_interact_key();
                let is_primary_interact = matches!(
                    (interact_key, code),
                    (InteractKey::KeyF, KeyCode::KeyF) | (InteractKey::KeyE, KeyCode::KeyE)
                );
                let is_fallback_e_interact = block_vanilla_inv
                    && *code == KeyCode::KeyE
                    && !self.state.surfer_active
                    && !self.state.doom_active
                    && !self.state.fishing_active
                    && self.state.active_interaction_prompt.is_some();

                if (is_primary_interact || is_fallback_e_interact)
                    && !self.state.surfer_active
                    && !self.state.doom_active
                    && !self.state.fishing_active
                {
                    if pressed
                        && !repeat
                        && !self.state.has_open_dialogue()
                        && !self.state.standalone_pause_open
                        && self.state.active_interaction_prompt.is_some()
                        && self.trigger_nearest_interaction(bridge)
                    {
                        self.audio.play(StudioSfx::DialogueBlip);
                        return true;
                    }
                    // Consume both press & release when prompt is active or vanilla inventory/offhand shouldn't clash!
                    if self.state.active_interaction_prompt.is_some()
                        || (*code == KeyCode::KeyE && block_vanilla_inv)
                        || (*code == KeyCode::KeyF && interact_key == InteractKey::KeyF)
                    {
                        return true;
                    }
                }

                // Always block vanilla Minecraft `[E]` inventory screen when disabled by the experience
                // (prevents Creative/Survival inventory from ever opening by mistake in RPG/Narrative/Arcade!)
                if block_vanilla_inv && *code == KeyCode::KeyE {
                    return true;
                }

                // RPG Custom Pixel-Art Inventory toggle on `[Tab]` or `[I]`
                if self.state.rpg_session.is_some()
                    && !self.state.surfer_active
                    && !self.state.doom_active
                    && !self.state.fishing_active
                    && !self.state.standalone_pause_open
                    && matches!(code, KeyCode::Tab | KeyCode::KeyI)
                {
                    if pressed && !repeat {
                        self.state.rpg_inventory_open = !self.state.rpg_inventory_open;
                        if self.state.rpg_inventory_open {
                            self.state.rpg_active_shop = None;
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                        }
                    }
                    return true;
                }
            }

            if pressed && !repeat {
                match code {
                    KeyCode::F5 if !self.state.standalone_mode => {
                        if self.state.runtime_mode == StudioRuntimeMode::Editor {
                            self.state.enter_play_mode();
                            bridge.set_editor_paused(false);
                            self.apply_effective_play_gamemode(bridge);
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            let gm_label = self.state.effective_play_gamemode().label();
                            self.state.status_message = if self.state.surfer_active {
                                "MINECRAFT SURFER — Click PLAY or press Space!".to_owned()
                            } else {
                                format!(
                                    "Play Mode active ({gm_label}) — click Viewport to play (Esc unlocks mouse, Shift+F5 Editor)"
                                )
                            };
                            return true;
                        } else if self.modifiers.shift_key() {
                            self.state.exit_play_mode();
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            bridge.set_gamemode("creative");
                            bridge.set_editor_paused(self.state.editor_world_paused);
                            return true;
                        }
                    }
                    KeyCode::Escape
                        if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon =>
                    {
                        // Close in-game RPG Inventory / Shop overlay first on Esc!
                        if self.state.rpg_inventory_open || self.state.rpg_active_shop.is_some() {
                            self.state.rpg_inventory_open = false;
                            self.state.rpg_active_shop = None;
                            return true;
                        }
                        if self.state.standalone_mode {
                            if self.play_cursor_captured {
                                self.play_cursor_captured = false;
                                bridge.set_cursor_captured(false);
                                self.state.standalone_pause_open = true;
                            } else {
                                self.state.standalone_pause_open = !self.state.standalone_pause_open;
                            }
                            return true;
                        }
                        if self.play_cursor_captured {
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            return true;
                        }
                        self.state.exit_play_mode();
                        bridge.set_gamemode("creative");
                        bridge.set_editor_paused(self.state.editor_world_paused);
                        return true;
                    }
                    // Keyboard shortcuts 1/2/3/4 for branching Narrative / Twine Dialogue choices
                    KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4
                        if self.state.has_open_dialogue() =>
                    {
                        let choice_idx = match code {
                            KeyCode::Digit1 => 0,
                            KeyCode::Digit2 => 1,
                            KeyCode::Digit3 => 2,
                            _ => 3,
                        };
                        if self.state.dialogue_tree_runtime.active_passage_id.is_some() {
                            let acts = self
                                .state
                                .dialogue_tree_runtime
                                .choose(&self.state.dialogue_tree, choice_idx);
                            self.state.execute_narrative_actions(acts);
                            let more = self.state.dialogue_tree_runtime.drain_actions();
                            self.state.execute_narrative_actions(more);
                        } else {
                            self.state.choose_logic_dialogue(choice_idx);
                        }
                        self.audio.play(StudioSfx::DialogueConfirm);
                        return true;
                    }
                    _ => {}
                }
            }
        }

        // 3b. DOOMCRAFT mouse fire, weapon wheel, and click-to-aim capture inside Viewport
        if self.state.doom_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.doom_engine.phase == DoomPhase::Playing
        {
            match event {
                WindowEvent::MouseInput {
                    state: btn_state,
                    button: MouseButton::Left,
                    ..
                } => {
                    let pressed = *btn_state == ElementState::Pressed;
                    if pressed && !self.play_cursor_captured {
                        let ppp = window.scale_factor();
                        let logical_pos = egui::pos2(
                            (self.cursor_pos_px[0] / ppp) as f32,
                            (self.cursor_pos_px[1] / ppp) as f32,
                        );
                        if self.state.primary_viewport().screen_rect.contains(logical_pos) {
                            self.play_cursor_captured = true;
                            bridge.set_cursor_captured(true);
                            self.doom_keys.fire_mouse = true;
                            return true;
                        }
                    } else if self.play_cursor_captured {
                        self.doom_keys.fire_mouse = pressed;
                        return true;
                    }
                }
                WindowEvent::MouseWheel { delta, .. } if self.play_cursor_captured => {
                    let y = match delta {
                        MouseScrollDelta::LineDelta(_, y) => *y,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32,
                    };
                    if y > 0.1 {
                        self.doom_wheel_delta = 1;
                    } else if y < -0.1 {
                        self.doom_wheel_delta = -1;
                    }
                    return true;
                }
                _ => {}
            }
        }

        // 3c. Riverfront Fishing Left Mouse Button (hold to charge cast / pump Stardew fishing bar!)
        if self.state.fishing_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.fishing_engine.phase != FishingPhase::TitleMenu
            && let WindowEvent::MouseInput {
                state: btn_state,
                button: MouseButton::Left,
                ..
            } = event
        {
            let pressed = *btn_state == ElementState::Pressed;
            let ppp = window.scale_factor();
            let logical_pos = egui::pos2(
                (self.cursor_pos_px[0] / ppp) as f32,
                (self.cursor_pos_px[1] / ppp) as f32,
            );
            if !pressed || self.state.primary_viewport().screen_rect.contains(logical_pos) {
                if pressed && !self.fishing_action_held {
                    self.fishing_action_pressed = true;
                } else if !pressed && self.fishing_action_held {
                    self.fishing_action_released = true;
                }
                self.fishing_action_held = pressed;
                return true;
            }
        }

        // 4. Play Mode input routing -> forward straight to REAL `horizon-client` Minecraft 26.3
        let studio_modal_open = self.state.show_main_menu
            || self.state.standalone_pause_open
            || self.state.command_palette_open
            || self.state.world_hub_open
            || self.state.shortcuts_modal_open
            || self.state.surfer_active
            || self.state.doom_active
            || self.state.fishing_active
            || self.state.sidescroller_active
            || self.state.has_open_dialogue()
            || self.state.rpg_inventory_open
            || self.state.rpg_active_shop.is_some()
            || self.state.cutscene.locks_input(&self.state.sequencer);

        if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon && !studio_modal_open {
            if let WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } = event
                && !self.play_cursor_captured
            {
                let ppp = window.scale_factor();
                let logical_pos = egui::pos2(
                    (self.cursor_pos_px[0] / ppp) as f32,
                    (self.cursor_pos_px[1] / ppp) as f32,
                );
                if self.state.primary_viewport().screen_rect.contains(logical_pos) {
                    self.play_cursor_captured = true;
                    bridge.set_cursor_captured(true);
                    return false;
                }
            }

            if self.play_cursor_captured {
                return false;
            }
        }

        // 5. Studio UI / Editor Mode: feed event to egui-winit and consume so Horizon stays clean
        if let Some(gpu) = &mut self.gpu {
            let _ = gpu.egui_state.on_window_event(&window, event);
        }
        true
    }

    fn on_device_event(
        &mut self,
        _bridge: &mut StudioGameBridge<'_, '_>,
        event: &DeviceEvent,
    ) -> bool {
        // Route raw mouse look directly to DOOMCRAFT when aiming in Play Mode!
        if self.state.doom_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.doom_engine.phase == DoomPhase::Playing
            && self.play_cursor_captured
            && let DeviceEvent::MouseMotion { delta: (dx, dy) } = event
        {
            self.doom_yaw_accum += (*dx as f32) * 0.14;
            self.doom_pitch_accum += (*dy as f32) * 0.10;
            return true;
        }

        let studio_modal_open = self.state.show_main_menu
            || self.state.standalone_pause_open
            || self.state.command_palette_open
            || self.state.world_hub_open
            || self.state.shortcuts_modal_open
            || self.state.surfer_active
            || self.state.doom_active
            || self.state.fishing_active
            || self.state.sidescroller_active
            || self.state.has_open_dialogue()
            || self.state.rpg_inventory_open
            || self.state.rpg_active_shop.is_some()
            || self.state.cutscene.locks_input(&self.state.sequencer);

        if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.play_cursor_captured
            && !studio_modal_open
        {
            return false;
        }
        matches!(event, DeviceEvent::MouseMotion { .. })
    }

    fn on_pre_frame(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        dt: f32,
    ) -> StudioFrameInject {
        self.frame_counter = self.frame_counter.saturating_add(1);
        let safe_dt = dt.clamp(0.0001, 0.1);
        self.elapsed_time += safe_dt;
        self.state.last_fps = self.state.last_fps * 0.9 + (1.0 / safe_dt) * 0.1;

        // 1. Sync newly opened world & complete pending showcase stamping
        self.sync_newly_opened_world(bridge);

        // 1b. Publish lock-free Play Mode Vanilla Restriction Policy (Villager trading, containers, etc.)
        StudioHooks::set_restriction_policy(
            self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon,
            &self.state.engine_overrides,
        );
        if bridge.is_in_world() {
            self.in_world_frames = self.in_world_frames.saturating_add(1);
            // Orthographic 2D `WorldView` draws Horizon's native PBR entity pipeline (`lists.entity_quads`).
            // When an Iris shader pack is active, Horizon moves all entities into the shader pack's
            // `gbuffers_entities` pass and leaves `entity_quads == 0`. Temporarily suspend the shader
            // pack while orthographic 2D is active, and seamlessly restore it when returning to 2.5D/3D!
            let want_ortho = self.primary_uses_sidescroller_ortho();
            if want_ortho && !self.ortho_shader_suspended {
                let _ = bridge.load_shader_pack(None);
                self.ortho_shader_suspended = true;
            } else if !want_ortho && self.ortho_shader_suspended {
                self.ortho_shader_suspended = false;
                if let Some(pack) = self.active_shader_pack_path.clone() {
                    let _ = bridge.load_shader_pack(Some(&pack));
                }
            }
        }

        // 2. Automated CLI demo triggers for GPU verification screenshots
        if !self.auto_demo_triggered
            && self.world_camera_initialized
            && self.in_world_frames >= 35
        {
            if self.config.open_context_menu_on_settle {
                self.auto_demo_triggered = true;
                let rect = self.state.primary_viewport().screen_rect;
                let screen_anchor = if rect.is_positive() {
                    egui::pos2(rect.right() - 258.0, rect.top() + 48.0)
                } else {
                    egui::pos2(860.0, 120.0)
                };
                self.state
                    .open_viewport_context_menu(Vec3::new(0.5, 64.0, 1.5), screen_anchor);
            } else if self.config.open_entity_library_on_settle {
                self.auto_demo_triggered = true;
                let rect = self.state.primary_viewport().screen_rect;
                let screen_anchor = if rect.is_positive() {
                    egui::pos2(rect.center().x - 240.0, rect.top() + 64.0)
                } else {
                    egui::pos2(460.0, 120.0)
                };
                self.state
                    .open_entity_library_picker(Vec3::new(0.5, 64.0, 1.5), screen_anchor);
            } else if self.config.open_dialogue_on_settle {
                self.auto_demo_triggered = true;
                self.state.interact_with_npc("NPC_Guardian_02");
                if let Some(view) = &self.state.active_logic_dialogue {
                    self.state.dialogue_last_text_key = format!("{}::{}", view.speaker, view.text);
                    self.state.dialogue_typewriter_chars = 240.0;
                }
            } else if self.config.open_dialogue_tree_on_settle {
                self.auto_demo_triggered = true;
                self.state.set_workspace(Workspace::Logic);
                self.state.focus_tab(StudioTab::DialogueTree);
                self.state
                    .dialogue_tree_runtime
                    .start(&self.state.dialogue_tree);
                self.state.dialogue_tree_runtime.revealed_chars = 240.0;
                self.state.dialogue_tree_runtime.line_complete = true;
                self.state.ui_config.text_style.font_size = 16.0;
            } else if self.config.open_video_export_on_settle || self.config.demo_bw_transition {
                self.auto_demo_triggered = true;
                self.state.set_workspace(Workspace::Animate);
                self.state.focus_tab(StudioTab::CinematicsFx);
                self.state.engine_overrides.cinematics_fx = true;
                self.state.cinematics.postfx = PostFxStack::from_preset(PostFxPreset::Noir);
                self.state.cinematics.postfx.enabled = true;
                self.state.cinematics.postfx.grayscale_mix = 1.0;
                self.state.cinematics.postfx.bloom_glow = 0.25;
                self.state.cinematics.lens.aspect_guide = AspectRatioGuide::Vertical9x16;
                if self.config.open_video_export_on_settle {
                    self.state.video_export_aspect = AspectRatioGuide::Vertical9x16;
                    let [w, h] = AspectRatioGuide::Vertical9x16.recommended_resolution();
                    self.state.video_export_width = w;
                    self.state.video_export_height = h;
                    self.state.video_export_fps = 60;
                    self.state.video_export_open = true;
                }
            } else if self.config.demo_physics {
                self.auto_demo_triggered = true;
                self.state.set_workspace(Workspace::Playtest);
                self.state.focus_tab(StudioTab::GameRules);
                self.state.physics_world.config.enabled = true;
                let base = self.state.world_spawn;
                self.state.physics_world.spawn_ragdoll(
                    base + Vec3::new(-1.1, 3.6, 1.4),
                    "steve",
                    Vec3::new(0.8, 1.0, -0.4),
                );
                self.state.physics_world.spawn_ragdoll(
                    base + Vec3::new(0.4, 4.4, 2.2),
                    "alex",
                    Vec3::new(-0.6, 0.8, -0.5),
                );
                self.state
                    .physics_world
                    .spawn_block_pile(base + Vec3::new(2.0, 2.2, 0.0), 10);
                self.state
                    .physics_world
                    .apply_radial_impulse(base + Vec3::new(0.5, 1.5, 1.0), 8.0, 3.2);
                for vp in &mut self.state.viewports {
                    vp.camera_binding = ViewportCameraBinding::EditorPerspective;
                    vp.editor_camera.target = base + Vec3::new(0.2, 1.8, 0.8);
                    vp.editor_camera.distance = 12.0;
                    vp.editor_camera.yaw = 0.42;
                    vp.editor_camera.pitch = 0.28;
                }
            } else if let Some(filter) = self.config.outliner_filter.clone() {
                self.auto_demo_triggered = true;
                self.state.set_workspace(Workspace::Animate);
                self.state.focus_tab(StudioTab::Outliner);
                self.state.outliner_filter_override = Some(filter);
                if self.state.sequence.actors.len() >= 2 {
                    self.state.selection_set.set_only(Selection::ActorBone {
                        actor: 0,
                        bone: studio_timeline::BoneId::Root,
                    });
                    self.state.selection_set.toggle(Selection::ActorBone {
                        actor: 1,
                        bone: studio_timeline::BoneId::Root,
                    });
                }
            } else if self.config.open_command_palette_on_settle {
                self.auto_demo_triggered = true;
                self.state.open_command_palette();
            } else if self.config.open_world_hub_on_settle {
                self.auto_demo_triggered = true;
                self.state.open_world_hub(0);
            } else if let Some(step) = self.config.rpg_autoplay.clone() {
                let trigger_frame = if step.eq_ignore_ascii_case("cutscene_1.2s") {
                    self.config.screenshot_settle_frames.saturating_sub(4).max(35)
                } else if step.eq_ignore_ascii_case("combat") {
                    self.config.screenshot_settle_frames.saturating_sub(8).max(35)
                } else {
                    35
                };
                if self.in_world_frames >= trigger_frame {
                    self.auto_demo_triggered = true;
                    self.run_rpg_autoplay_demo(bridge, &step);
                }
            }
        }

        // 2b. Interactive bare human launch: open the Escape-dismissible Welcome & Project Hub once
        //     after the initial 3D Minecraft world camera settles (never fires for automated CLI runs).
        if !self.welcome_hub_triggered
            && self.world_camera_initialized
            && self.in_world_frames >= 35
        {
            self.welcome_hub_triggered = true;
            if self.config.is_interactive_bare_launch() && self.state.show_welcome_on_startup {
                self.state.open_world_hub(0);
            }
        }

        // Sync watched keys from logic graph OnKeyPressed nodes into StudioHooks
        if self.frame_counter.is_multiple_of(30) {
            let watched: Vec<String> = self
                .state
                .logic_graph
                .nodes
                .iter()
                .filter_map(|n| match &n.kind {
                    NodeKind::OnKeyPressed { key } if !key.trim().is_empty() => Some(key.clone()),
                    _ => None,
                })
                .collect();
            StudioHooks::set_watched_keys(watched);
        }

        // 3. Drain real in-process Minecraft 26.3 hook events (break/place/interact/combat/death)
        for captured in drain_events(&self.events) {
            let mut ev = captured.event;
            // Map right-clicks on real Horizon Narrative NPCs (e.g. Eldergrove Guardian Villager)
            // directly to their authored `NpcInteract` dialogue trigger!
            if let Some(eid) = captured.entity_id
                && matches!(ev, LogicEvent::EntityInteracted { .. })
                && let Some((actor_name, _, _, _)) = self
                    .narrative_npc_entities
                    .iter()
                    .find(|(_, mapped, _, _)| *mapped == eid)
                    .cloned()
            {
                self.state.interact_with_npc(&actor_name);
                if self.state.has_open_dialogue() {
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                }
                continue;
            }
            // Map authoritative Horizon entity IDs back to live RPG agent IDs so combat & death sync 1:1!
            if let Some(eid) = captured.entity_id
                && let Some(agent_id) = self
                    .rpg_agent_entities
                    .iter()
                    .find_map(|(aid, &mapped)| (mapped == eid).then(|| aid.clone()))
            {
                match &mut ev {
                    LogicEvent::EntityDamaged { entity, .. } => {
                        *entity = agent_id;
                    }
                    LogicEvent::EntityDied { entity, .. } => {
                        self.rpg_agent_entities.remove(&agent_id);
                        self.pie_spawned_entity_ids.retain(|&id| id != eid);
                        *entity = agent_id;
                    }
                    LogicEvent::EntityInteracted { custom_name, .. } => {
                        if custom_name.is_empty()
                            && let Some(prefab_name) = self
                                .state
                                .rpg_session
                                .as_ref()
                                .and_then(|s| s.agents.get(&agent_id))
                                .and_then(|a| self.state.rpg_project.prefab(&a.prefab))
                                .map(|p| {
                                    if p.display_name.trim().is_empty() {
                                        p.id.clone()
                                    } else {
                                        p.display_name.clone()
                                    }
                                })
                        {
                            *custom_name = prefab_name;
                        }
                        if !custom_name.is_empty() {
                            self.state.interact_with_npc(&custom_name.clone());
                            if self.state.has_open_dialogue()
                                || self.state.rpg_active_shop.is_some()
                            {
                                self.play_cursor_captured = false;
                                bridge.set_cursor_captured(false);
                            }
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            self.state.dispatch_live_mc_event(ev);
        }

        // 4. Sync live Horizon telemetry & flush frame-budgeted streaming block queue
        self.sync_telemetry(bridge);
        self.flush_pending_block_edits(bridge, 260);

        // 5. Step Minecraft Surfer, DOOMCRAFT, Riverfront Fishing, Side-Scroller 2D, Physics, Transitions & Audio music
        self.step_surfer_runtime(bridge, safe_dt);
        self.step_doom_runtime(bridge, safe_dt);
        self.step_fishing_runtime(bridge, safe_dt);
        self.step_sidescroller_runtime(bridge, safe_dt);
        self.step_physics_runtime(bridge, safe_dt);
        self.step_realtime_transitions(bridge, safe_dt);
        self.step_narrative_play_runtime(bridge);
        self.sync_audio_music_mode();

        // 6. Deterministic timeline scrubbing when an offline ExportJob is active
        if let Some(job) = &mut self.export_job {
            self.state.sequence.current_time =
                job.current_time_seconds(self.state.sequence.duration);
            job.waiting_readback = true;
        } else {
            self.state.advance_playback(f64::from(safe_dt));
        }

        // 7. Advance Studio logic/scripts/narrative runtime
        self.state.tick_runtime(safe_dt);
        self.state.tick_narrative();

        // 8. Update raycast surface hit (powers both voxel sculpting & right-click Insert Here)
        self.update_voxel_hover(bridge);

        // 9. Execute all queued StudioCommands against live Horizon
        self.process_commands(bridge);

        // 10. Build StudioFrameInject
        self.build_frame_inject(bridge)
    }

    fn on_post_render(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let Some(window) = bridge.window().cloned() else {
            return;
        };

        let win_size = window.inner_size();
        if win_size.width == 0 || win_size.height == 0 {
            return;
        }

        let (swapchain_output, swapchain_view, surface_format, surface_size, device, queue) = {
            let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer()) else {
                return;
            };
            let max = renderer.device.limits().max_texture_dimension_2d;
            let target_w = win_size.width.clamp(1, max);
            let target_h = win_size.height.clamp(1, max);
            if gpu.surface_config.width != target_w || gpu.surface_config.height != target_h {
                gpu.surface_config.width = target_w;
                gpu.surface_config.height = target_h;
                gpu.surface.configure(&renderer.device, &gpu.surface_config);
            }
            let output = match gpu.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame)
                | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    gpu.surface.configure(&renderer.device, &gpu.surface_config);
                    return;
                }
                _ => return,
            };
            let view = output
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            (
                output,
                view,
                gpu.surface_config.format,
                [gpu.surface_config.width, gpu.surface_config.height],
                renderer.device.clone(),
                renderer.queue.clone(),
            )
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("studio_engine_post_render_encoder"),
        });

        // 1. Run GPU PostFX / passthrough for EVERY active docked ViewportSlot
        let mut base_postfx = PostFxGpuParams::from_cinematics(
            &self.state.cinematics,
            self.elapsed_time,
            [0.5, 0.5],
        );
        // Subtle impact flash / vignette when stumbling or caught in Minecraft Surfer
        if self.state.surfer_active && self.state.surfer_engine.hit_flash > 0.01 {
            base_postfx.vignette = (base_postfx.vignette + self.state.surfer_engine.hit_flash * 0.55).min(0.95);
            base_postfx.flash_white = (self.state.surfer_engine.hit_flash * 0.18).min(0.25);
        }
        let cinematics_on = self.state.runtime_mode == StudioRuntimeMode::Editor
            || self.state.engine_overrides.cinematics_fx;
        let open_ids = self.state.open_viewport_ids();
        let primary_sc_ortho = self.primary_uses_sidescroller_ortho();

        {
            let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer()) else {
                return;
            };

            gpu.postfx_pool.retain_viewports(|id| open_ids.contains(&id));
            gpu.viewport_textures.retain(|id, _| open_ids.contains(id));

            if let Some(shader_op) = self.pending_custom_wgsl.take() {
                match shader_op {
                    Some(snippet) => match gpu.postfx_pool.apply_custom_wgsl_snippet(&device, &snippet) {
                        Ok(()) => {
                            self.state.custom_shader_error = None;
                            self.state.status_message =
                                "Live Custom WGSL PostFX compiled & active!".to_owned();
                        }
                        Err(err) => {
                            self.state.custom_shader_error = Some(err.clone());
                            self.state.status_message = format!("Custom WGSL error: {err}");
                        }
                    },
                    None => {
                        let _ = gpu.postfx_pool.reset_custom_wgsl(&device);
                        self.state.custom_shader_error = None;
                        self.state.status_message = "Reset PostFX shader to default".to_owned();
                    }
                }
            }

            for vp in &self.state.viewports {
                if !open_ids.contains(&vp.id) {
                    continue;
                }
                let is_primary = vp.id == PRIMARY_VIEWPORT_ID;
                let source_info: Option<(wgpu::TextureFormat, [u32; 2], wgpu::TextureView)> =
                    if is_primary && !vp.camera_binding.is_ortho() && !primary_sc_ortho {
                        renderer.offscreen_frame().map(|tex| {
                            let sz = tex.size();
                            (
                                tex.format(),
                                [sz.width.max(1), sz.height.max(1)],
                                tex.create_view(&wgpu::TextureViewDescriptor::default()),
                            )
                        })
                    } else {
                        let wv_id = if is_primary {
                            ORTHO_PRIMARY_VIEW_ID
                        } else {
                            vp.id
                        };
                        renderer.world_view_color(wv_id).map(|(tex, _view, sz)| {
                            (
                                tex.format(),
                                [sz[0].max(1), sz[1].max(1)],
                                tex.create_view(&wgpu::TextureViewDescriptor::default()),
                            )
                        })
                    };

                if let Some((fmt, [w, h], src_view)) = source_info {
                    let mut params = base_postfx;
                    params.enabled = cinematics_on
                        && vp.show_postfx
                        && (self.state.cinematics.postfx.enabled
                            || (self.state.surfer_active
                                && self.state.surfer_engine.hit_flash > 0.01));
                    params.fade_black = params.fade_black.max(self.state.screen_fade_black);

                    let (pass, recreated) = gpu.postfx_pool.run_for_viewport(
                        vp.id,
                        &device,
                        &queue,
                        &mut encoder,
                        fmt,
                        w,
                        h,
                        &src_view,
                        &params,
                    );
                    if let Some(&existing_tid) = gpu.viewport_textures.get(&vp.id) {
                        if recreated {
                            gpu.egui_renderer.update_egui_texture_from_wgpu_texture(
                                &device,
                                pass.output_view(),
                                wgpu::FilterMode::Linear,
                                existing_tid,
                            );
                        }
                    } else {
                        let tid = gpu.egui_renderer.register_native_texture(
                            &device,
                            pass.output_view(),
                            wgpu::FilterMode::Linear,
                        );
                        gpu.viewport_textures.insert(vp.id, tid);
                    }
                }
            }
        }

        // 2. Run egui_dock Multi-Viewport Studio UI pass
        let (full_output, tris, screen_desc) = {
            let Some(gpu) = &mut self.gpu else {
                return;
            };
            let raw_input = gpu.egui_state.take_egui_input(&window);
            let textures_snapshot = gpu.viewport_textures.clone();
            let full_output = gpu.egui_ctx.run_ui(raw_input, |ui| {
                self.state.draw_ui(ui, &textures_snapshot);
            });
            gpu.egui_state
                .handle_platform_output(&window, full_output.platform_output.clone());

            let screen_desc = egui_wgpu::ScreenDescriptor {
                size_in_pixels: surface_size,
                pixels_per_point: window.scale_factor() as f32,
            };
            let tris = gpu
                .egui_ctx
                .tessellate(full_output.shapes.clone(), full_output.pixels_per_point);

            for (id, deltas) in &full_output.textures_delta.set {
                for delta in deltas {
                    gpu.egui_renderer.update_texture(&device, &queue, *id, delta);
                }
            }
            gpu.egui_renderer
                .update_buffers(&device, &queue, &mut encoder, &tris, &screen_desc);

            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("studio_engine_egui_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &swapchain_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.08,
                                g: 0.09,
                                b: 0.11,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let mut pass = pass.forget_lifetime();
                gpu.egui_renderer.render(&mut pass, &tris, &screen_desc);
            }

            (full_output, tris, screen_desc)
        };

        // 3. Keep Horizon's primary offscreen framebuffer & cursor offset locked to Viewport 0's rect
        let ppp = window.scale_factor();
        let primary_rect = self.state.primary_viewport().screen_rect;
        if primary_rect.is_positive() && primary_rect.width() >= 32.0 && primary_rect.height() >= 32.0
        {
            let px_x = (f64::from(primary_rect.min.x) * ppp).max(0.0);
            let px_y = (f64::from(primary_rect.min.y) * ppp).max(0.0);
            let px_w = ((f64::from(primary_rect.width()) * ppp).round() as u32).clamp(64, 4096);
            let px_h = ((f64::from(primary_rect.height()) * ppp).round() as u32).clamp(64, 4096);
            let new_rect = [px_x as u32, px_y as u32, px_w, px_h];
            if new_rect != self.last_viewport_rect_px {
                self.last_viewport_rect_px = new_rect;
                bridge.set_viewport_rect(px_x, px_y, px_w, px_h);
            }
        }

        // 4. Optional offline cutscene frame export
        let mut finish_export_frame: Option<(PathBuf, wgpu::Buffer, u32, u32, u32, wgpu::TextureFormat)> =
            None;
        if let Some(job) = &self.export_job
            && job.waiting_readback
            && let Some(gpu) = &self.gpu
            && let Some(pass) = gpu.postfx_pool.get(PRIMARY_VIEWPORT_ID)
        {
            let [w, h] = pass.size();
            let padded_bpr = (w * 4).div_ceil(256) * 256;
            let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("studio_export_frame_readback"),
                size: u64::from(padded_bpr) * u64::from(h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: pass.output_texture(),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &read_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            finish_export_frame = Some((
                job.current_frame_path(),
                read_buf,
                w,
                h,
                padded_bpr,
                pass.format(),
            ));
        }

        // 5. Optional full-window `--ui-screenshot` capture once world, autoplay & viewports settle
        let all_viewports_ready = self.gpu.as_ref().is_some_and(|gpu| {
            open_ids
                .iter()
                .all(|id| gpu.viewport_textures.contains_key(id))
        });
        let surfer_intro_ready = !self.config.surfer_capture_intro
            || (self.state.surfer_engine.phase == SurferPhase::IntroCutscene
                && self.state.surfer_engine.intro_timer >= 0.92);
        let surfer_auto_ready = self.config.surfer_autoplay_frames == 0
            || self.surfer_autoplay_elapsed >= self.config.surfer_autoplay_frames;
        let doom_auto_ready = (self.config.doom_autoplay_frames == 0 && !self.config.doom_capture_boss)
            || self.doom_autoplay_elapsed >= self.config.doom_autoplay_frames.max(if self.config.doom_capture_boss { 40 } else { 0 });
        let fishing_auto_ready = !(self.config.fishing_capture_intro
            || self.config.fishing_capture_reel
            || self.config.fishing_capture_catch)
            || self.fishing_demo_elapsed >= 12;
        let physics_auto_ready = !self.config.demo_physics || self.physics_demo_elapsed >= 22;
        let autoplay_ready = surfer_intro_ready
            && surfer_auto_ready
            && doom_auto_ready
            && fishing_auto_ready
            && physics_auto_ready;
        let take_screenshot_now = self.pending_ui_screenshot.is_some()
            && bridge.is_in_world()
            && self.world_camera_initialized
            && all_viewports_ready
            && autoplay_ready
            && self.in_world_frames >= self.config.screenshot_settle_frames;

        let mut ui_capture_job: Option<(PathBuf, wgpu::Buffer, u32, u32, u32, wgpu::TextureFormat)> =
            None;
        if take_screenshot_now
            && let Some(ui_path) = self.pending_ui_screenshot.take()
            && let Some(gpu) = &mut self.gpu
        {
            let [w, h] = surface_size;
            let cap_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("studio_ui_capture_tex"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: surface_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let cap_view = cap_tex.create_view(&wgpu::TextureViewDescriptor::default());
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("studio_ui_capture_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &cap_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.08,
                                g: 0.09,
                                b: 0.11,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let mut pass = pass.forget_lifetime();
                gpu.egui_renderer.render(&mut pass, &tris, &screen_desc);
            }
            let padded_bpr = (w * 4).div_ceil(256) * 256;
            let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("studio_ui_capture_buf"),
                size: u64::from(padded_bpr) * u64::from(h),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &cap_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &read_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            ui_capture_job = Some((ui_path, read_buf, w, h, padded_bpr, surface_format));
        }

        if let Some(gpu) = &mut self.gpu {
            for id in &full_output.textures_delta.free {
                gpu.egui_renderer.free_texture(id);
            }
        }

        // 6. Submit GPU command buffer & present swapchain
        queue.submit(Some(encoder.finish()));
        queue.present(swapchain_output);

        // 7. Complete synchronous GPU readbacks after submission
        if let Some((frame_path, read_buf, w, h, padded_bpr, fmt)) = finish_export_frame {
            if let Err(err) =
                save_readback_buffer_png(&device, &read_buf, w, h, padded_bpr, fmt, &frame_path)
            {
                self.state.status_message = format!("Frame save error: {err}");
            }
            if let Some(job) = &mut self.export_job {
                job.mark_frame_saved();
                self.export_status = job.rendering_status();
                self.state.export_progress = Some(job.progress());
                if job.is_complete() {
                    let completed = self.export_job.take().expect("active export job");
                    self.state.sequence.playing = completed.was_playing;
                    if !completed.was_director {
                        self.state.primary_viewport_mut().camera_binding =
                            ViewportCameraBinding::EditorPerspective;
                    }
                    self.state.export_progress = None;
                    if completed.encode_mp4 {
                        let audio = self
                            .state
                            .sequence
                            .audio_clips
                            .first()
                            .map(|c| PathBuf::from(&c.path))
                            .filter(|p| p.is_file());
                        match encode_mp4_for_job(&completed, audio.as_deref()) {
                            Ok(mp4) => {
                                self.export_status = ExportStatus::Completed {
                                    output_path: mp4,
                                    total_frames: completed.total_frames,
                                    fps: completed.fps,
                                    is_mp4: true,
                                };
                            }
                            Err(err) => {
                                self.export_status = ExportStatus::Failed {
                                    output_dir: completed.output_dir,
                                    message: err,
                                };
                            }
                        }
                    } else {
                        self.export_status = ExportStatus::Completed {
                            output_path: completed.output_dir,
                            total_frames: completed.total_frames,
                            fps: completed.fps,
                            is_mp4: false,
                        };
                    }
                    self.state.status_message = self.export_status.summary();
                }
            }
        }

        if let Some((ui_path, read_buf, w, h, padded_bpr, fmt)) = ui_capture_job {
            match save_readback_buffer_png(&device, &read_buf, w, h, padded_bpr, fmt, &ui_path) {
                Ok(()) => {
                    println!(
                        "[studio-engine] Saved GPU Studio UI screenshot: {} ({w}x{h})",
                        ui_path.display()
                    );
                    self.screenshot_taken = true;
                }
                Err(err) => {
                    eprintln!("[studio-engine] UI screenshot error: {err}");
                    self.screenshot_taken = true;
                }
            }
            bridge.request_exit();
            return;
        }

        // 8. Automated `--smoke` exit (single clean print)
        if self.config.smoke_mode
            && self.pending_ui_screenshot.is_none()
            && !self.screenshot_taken
            && bridge.is_in_world()
            && self.world_camera_initialized
            && all_viewports_ready
            && self.in_world_frames >= 30
        {
            self.screenshot_taken = true;
            println!(
                "[studio-engine] SMOKE PASS — real Horizon 26.3 world `{}` rendered {} viewports cleanly.",
                self.state.telemetry.world_name,
                open_ids.len()
            );
            bridge.request_exit();
        }
    }
}

// ============================================================================
// Pure Camera, World Template & GPU Readback Helpers
// ============================================================================

struct ResolvedSlotCamera {
    position: DVec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    fov_degrees: f32,
    ortho_half_height: Option<f32>,
}

fn forward_to_horizon_yaw_pitch(forward: Vec3) -> (f32, f32) {
    let f = forward.normalize_or(Vec3::NEG_Z);
    let yaw_deg = (-f.x).atan2(f.z).to_degrees();
    let pitch_deg = (-f.y).clamp(-1.0, 1.0).asin().to_degrees();
    (yaw_deg, pitch_deg)
}

fn horizon_camera_right_up(yaw_deg: f32, pitch_deg: f32) -> (Vec3, Vec3) {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let fwd = Vec3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    )
    .normalize_or(Vec3::NEG_Z);
    let up_hint = if fwd.y.abs() > 0.98 { Vec3::NEG_Z } else { Vec3::Y };
    let right = fwd.cross(up_hint).normalize_or(Vec3::X);
    let up = right.cross(fwd).normalize_or(Vec3::Y);
    (right, up)
}

fn resolve_slot_camera(
    slot: &ViewportSlot,
    state: &StudioState,
    bridge: &StudioGameBridge<'_, '_>,
) -> ResolvedSlotCamera {
    match slot.camera_binding {
        ViewportCameraBinding::EditorPerspective => {
            let eye = slot.editor_camera.eye_position();
            let fwd = (slot.editor_camera.target - eye).normalize_or(Vec3::NEG_Z);
            let (yaw, pitch) = forward_to_horizon_yaw_pitch(fwd);
            ResolvedSlotCamera {
                position: eye.as_dvec3(),
                yaw,
                pitch,
                roll: 0.0,
                fov_degrees: slot.editor_camera.fov_degrees.clamp(15.0, 140.0),
                ortho_half_height: None,
            }
        }
        ViewportCameraBinding::DirectorTimeline => {
            let pose = state.sequence.camera.sample(state.sequence.current_time);
            let fwd = (pose.target - pose.position).normalize_or(Vec3::NEG_Z);
            let (yaw, pitch) = forward_to_horizon_yaw_pitch(fwd);
            ResolvedSlotCamera {
                position: pose.position.as_dvec3(),
                yaw,
                pitch,
                roll: pose.roll_degrees,
                fov_degrees: pose.fov_degrees.clamp(15.0, 140.0),
                ortho_half_height: None,
            }
        }
        ViewportCameraBinding::LiveMinecraftPlayer => {
            if let Some((pos, yaw, pitch)) = bridge.player_pose() {
                ResolvedSlotCamera {
                    position: pos + DVec3::new(0.0, 1.62, 0.0),
                    yaw,
                    pitch,
                    roll: 0.0,
                    fov_degrees: 70.0,
                    ortho_half_height: None,
                }
            } else {
                let eye = slot.editor_camera.eye_position();
                let fwd = (slot.editor_camera.target - eye).normalize_or(Vec3::NEG_Z);
                let (yaw, pitch) = forward_to_horizon_yaw_pitch(fwd);
                ResolvedSlotCamera {
                    position: eye.as_dvec3(),
                    yaw,
                    pitch,
                    roll: 0.0,
                    fov_degrees: 70.0,
                    ortho_half_height: None,
                }
            }
        }
        ViewportCameraBinding::OrthoTop => ResolvedSlotCamera {
            position: slot.editor_camera.target.as_dvec3() + DVec3::new(0.0, 128.0, 0.0),
            yaw: 180.0,
            pitch: 90.0,
            roll: 0.0,
            fov_degrees: 60.0,
            ortho_half_height: Some(slot.ortho_half_height.max(1.0)),
        },
        ViewportCameraBinding::OrthoFront => ResolvedSlotCamera {
            position: slot.editor_camera.target.as_dvec3() + DVec3::new(0.0, 0.0, 128.0),
            yaw: 180.0,
            pitch: 0.0,
            roll: 0.0,
            fov_degrees: 60.0,
            ortho_half_height: Some(slot.ortho_half_height.max(1.0)),
        },
        ViewportCameraBinding::OrthoRight => ResolvedSlotCamera {
            position: slot.editor_camera.target.as_dvec3() + DVec3::new(128.0, 0.0, 0.0),
            yaw: 90.0,
            pitch: 0.0,
            roll: 0.0,
            fov_degrees: 60.0,
            ortho_half_height: Some(slot.ortho_half_height.max(1.0)),
        },
    }
}

/// Superflat world whose 128 strata from `min_y = -64` put the sunlit grass walking surface
/// at **exact `Y = 64`** (matching Minecraft Overworld sea level & all Studio showcase presets!).
fn surface_y64_superflat_template(seed: i64) -> StudioWorldTemplate {
    StudioWorldTemplate::Superflat {
        seed,
        layers: vec![
            ("minecraft:bedrock".to_owned(), 1),
            ("minecraft:stone".to_owned(), 122),
            ("minecraft:dirt".to_owned(), 4),
            ("minecraft:grass_block".to_owned(), 1),
        ],
        biome: "minecraft:plains".to_owned(),
        structures: false,
    }
}

fn world_project_from_info(info: StudioWorldProjectInfo) -> WorldProject {
    WorldProject {
        id: info.folder_name.clone(),
        folder_name: info.folder_name,
        display_name: info.display_name,
        template: WorldTemplate::default(),
        creative: true,
        freeze_time_and_weather: true,
        has_studio_dir: info.has_studio_dir,
    }
}

fn parse_superflat_preset(preset: &str) -> (Vec<(String, u32)>, String) {
    let (layers_part, biome_part) = match preset.split_once(';') {
        Some((l, b)) => (l.trim(), b.trim()),
        None => (preset.trim(), "minecraft:plains"),
    };
    let biome = if biome_part.is_empty() {
        "minecraft:plains".to_owned()
    } else if biome_part.contains(':') {
        biome_part.to_owned()
    } else {
        format!("minecraft:{biome_part}")
    };
    let mut layers = Vec::new();
    for token in layers_part.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let (count, raw_block) = match token.split_once('*') {
            Some((c, b)) => (c.trim().parse::<u32>().unwrap_or(1).max(1), b.trim()),
            None => (1, token),
        };
        let block = if raw_block.contains(':') {
            raw_block.to_owned()
        } else {
            format!("minecraft:{raw_block}")
        };
        layers.push((block, count));
    }
    if layers.is_empty() {
        layers = vec![
            ("minecraft:bedrock".to_owned(), 1),
            ("minecraft:stone".to_owned(), 122),
            ("minecraft:dirt".to_owned(), 4),
            ("minecraft:grass_block".to_owned(), 1),
        ];
    }
    (layers, biome)
}

fn world_project_to_request(project: &WorldProject) -> StudioWorldProjectRequest {
    let template = match &project.template {
        WorldTemplate::VanillaOverworld { seed, structures } => {
            StudioWorldTemplate::VanillaOverworld {
                seed: *seed,
                structures: *structures,
            }
        }
        WorldTemplate::Superflat {
            seed,
            preset,
            structures,
        } => {
            let (layers, biome) = parse_superflat_preset(preset);
            StudioWorldTemplate::Superflat {
                seed: *seed,
                layers,
                biome,
                structures: *structures,
            }
        }
        WorldTemplate::EmptyVoid {
            seed,
            starter_platform,
        } => StudioWorldTemplate::EmptyVoid {
            seed: *seed,
            starter_platform: *starter_platform,
        },
        WorldTemplate::FloatingIslands {
            seed,
            single_island_in_void,
        } => StudioWorldTemplate::FloatingIslands {
            seed: *seed,
            single_island_in_void: *single_island_in_void,
        },
        WorldTemplate::McaImport { path } => StudioWorldTemplate::ImportMca {
            source_path: path.clone(),
        },
    };
    StudioWorldProjectRequest {
        folder_name: project.folder_name.clone(),
        display_name: project.display_name.clone(),
        template,
        creative: project.creative,
        allow_commands: true,
        freeze_time_and_weather: project.freeze_time_and_weather,
    }
}

fn default_template_from_str(name: &str, seed: i64) -> StudioWorldTemplate {
    match name.trim().to_ascii_lowercase().as_str() {
        "flat" | "superflat" => surface_y64_superflat_template(seed),
        "void" | "empty" | "empty_void" => StudioWorldTemplate::EmptyVoid {
            seed,
            starter_platform: true,
        },
        "floating" | "islands" | "floating_islands" => StudioWorldTemplate::FloatingIslands {
            seed,
            single_island_in_void: false,
        },
        "skyisland" | "sky_island" | "single_island" => StudioWorldTemplate::FloatingIslands {
            seed,
            single_island_in_void: true,
        },
        _ => StudioWorldTemplate::VanillaOverworld {
            seed,
            structures: true,
        },
    }
}

fn save_readback_buffer_png(
    device: &wgpu::Device,
    read_buf: &wgpu::Buffer,
    width: u32,
    height: u32,
    padded_bpr: u32,
    format: wgpu::TextureFormat,
    path: &Path,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let slice = read_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    rx.recv()
        .map_err(|e| format!("GPU readback channel closed: {e}"))?
        .map_err(|e| format!("GPU buffer map failed: {e:?}"))?;

    let data = slice
        .get_mapped_range()
        .map_err(|e| format!("GPU buffer mapped range failed: {e:?}"))?;
    let is_bgra = matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    );
    let w = width as usize;
    let h = height as usize;
    let bpr = padded_bpr as usize;
    let mut rgba = vec![0u8; w * h * 4];

    for y in 0..h {
        let src_row = &data[y * bpr..y * bpr + w * 4];
        let dst_row = &mut rgba[y * w * 4..(y + 1) * w * 4];
        if is_bgra {
            for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = 255;
            }
        } else {
            for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                d[0] = s[0];
                d[1] = s[1];
                d[2] = s[2];
                d[3] = 255;
            }
        }
    }
    drop(data);
    read_buf.unmap();

    studio_rigging::skin::write_png_rgba(path, width, height, &rgba)
}
