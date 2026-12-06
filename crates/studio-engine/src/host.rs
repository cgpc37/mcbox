//! Unified Horizon-Native `StudioHost` implementation for MC Rust Studio V4/V5 (`studio-engine`).
//!
//! Runs the real `horizon-client` Minecraft 26.3 engine in-process inside an `egui_dock 0.23`
//! Multi-Viewport IDE sharing a single `winit 0.30.13` window and `wgpu 30.0.1` `Device`/`Queue`
//! with zero CPU frame copies, live 3D animated actors, dynamic colored lights, right-click
//! scene insertion, live narrative triggers/dialogues, and the infinite **Minecraft Surfer** runner.

use crate::audio_engine::{MusicMode, StudioAudioEngine, StudioSfx};
use crate::block_catalog_bridge::{bake_block_icons, build_block_catalog};
use crate::ffmpeg_export::{ExportJob, ExportStatus, encode_mp4_with_ffmpeg};
use crate::hooks::{StudioEventQueue, drain_events};
use crate::overlay_geometry::{
    pack_rgba8, push_camera_frustum, push_camera_path, push_doom_pickup, push_doom_projectile,
    push_dynamic_light_bulb, push_entity_box_uv, push_onion_skin_ghost,
    push_particle_emitter_quads, push_scene_light_gizmos, push_skeleton_gizmos,
    push_spinning_golden_coin, push_stylized_timeline_actor, push_trigger_zone_gizmo,
    push_volumetric_spot_cone, push_wire_box, push_world_grid,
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
use studio_cinematics::{LightKind, PostFxPreset, PostFxStack};
use studio_editor::gizmo::GizmoMode;
use studio_editor::showcase_experiences::{
    build_animation_sandbox_experience, build_doomcraft_fps_experience,
    build_narrative_adventure_experience, build_subway_surfer_experience,
};
use studio_editor::ui::{
    LiveEntityEntry, PRIMARY_VIEWPORT_ID, Selection, StudioCommand, StudioRuntimeMode,
    StudioShowcaseKind, StudioState, ViewportCameraBinding, ViewportId, ViewportLayoutPreset,
    ViewportSlot, Workspace, apply_theme,
};
use studio_editor::voxel_edit::{VoxelDelta, VoxelHit, VoxelTransaction};
use studio_gameplay::{
    CameraOverrideMode, DoomEnemyKind, DoomFpsEngine, DoomInput, DoomPhase, DoomProjectileKind,
    DoomWeaponKind, HudOverrideMode, InteractionKind, LaneRunnerConfig, PlayerControllerMode,
    SurferEngine, SurferInput, SurferObstacleKind, SurferPhase, WorldInteraction,
    compute_mode_camera_override,
};
use studio_hmod::{StudioModProject, export_dev_mod_dir, export_hmod_archive};
use studio_logic::LogicEvent;
use studio_rigging::skin::SkinAtlas;
use studio_timeline::Sequence;
use studio_world::{WorldProject, WorldTemplate, sanitize_folder_name};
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
    pub demo_cinematics: bool,
    pub open_context_menu_on_settle: bool,
    pub open_entity_library_on_settle: bool,
    pub open_dialogue_on_settle: bool,
    pub surfer_capture_intro: bool,
    pub surfer_autoplay_frames: u32,
    pub surfer_trigger_bust: bool,
    pub doom_autoplay_frames: u32,
    pub doom_capture_boss: bool,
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
            demo_cinematics: false,
            open_context_menu_on_settle: false,
            open_entity_library_on_settle: false,
            open_dialogue_on_settle: false,
            surfer_capture_intro: false,
            surfer_autoplay_frames: 0,
            surfer_trigger_bust: false,
            doom_autoplay_frames: 0,
            doom_capture_boss: false,
            smoke_mode: false,
            ui_screenshot: None,
            screenshot_settle_frames: 90,
        }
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

    // Real-time stereo procedural audio synthesizer (`cpal 0.16`)
    audio: StudioAudioEngine,
    current_music_mode: MusicMode,

    // Automated screenshot / smoke / offline FFmpeg export state
    pending_ui_screenshot: Option<PathBuf>,
    screenshot_taken: bool,
    auto_demo_triggered: bool,
    export_job: Option<ExportJob>,
    export_status: ExportStatus,
}

impl McRustStudioHost {
    pub fn new(config: StudioLaunchConfig, events: StudioEventQueue) -> Self {
        let pending_ui_screenshot = config.ui_screenshot.clone();
        let audio = StudioAudioEngine::new();
        let state = StudioState::default();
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
            audio,
            current_music_mode: MusicMode::Off,
            pending_ui_screenshot,
            screenshot_taken: false,
            auto_demo_triggered: false,
            export_job: None,
            export_status: ExportStatus::Idle,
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
        };

        self.state.sequence = sequence;
        self.state.sync_extensions_from_sequence();
        self.state.active_experience_name = display_name.to_owned();
        self.state.surfer_active = kind == StudioShowcaseKind::MinecraftSurfer;
        self.state.doom_active = kind == StudioShowcaseKind::DoomcraftFps;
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
                // Summon real Minecraft 26.3 Villager Guardian with NoAI right at the shrine!
                if let Ok(id) = bridge.summon_entity(
                    "minecraft:villager",
                    DVec3::new(1.6, 64.0, -0.6),
                    Some("Eldergrove Guardian"),
                ) {
                    let _ = bridge.set_entity_no_ai(id, true);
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
                if self.config.start_in_play_mode || self.config.open_dialogue_on_settle {
                    self.state.set_workspace(Workspace::Playtest);
                    self.state.enter_play_mode();
                    self.play_cursor_captured = false;
                    bridge.set_cursor_captured(false);
                }
                self.state.status_message =
                    "Narrative Adventure (Eldergrove Shrine) ready — press F5, walk under archway & press [E] at Guardian!"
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

                if self.config.workspace.is_none() {
                    self.state.set_workspace(Workspace::Playtest);
                }
                self.state.enter_play_mode();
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

                let _ = bridge.run_command("gamerule send_command_feedback false");
                let _ = bridge.run_command("gamerule spawn_mobs false");
                let _ = bridge.run_command("gamerule spawn_monsters false");
                let _ = bridge.run_command("kill @e[type=!minecraft:player]");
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

                if self.config.workspace.is_none() {
                    self.state.set_workspace(Workspace::Playtest);
                }
                self.state.enter_play_mode();
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "DOOMCRAFT: Deep Dark (E1M1 Sculk Hangar) ready — Click PLAY E1M1 (WASD + Mouse/Arrows + LMB/Space + 1-4 Weapons)!"
                        .to_owned();
            }
        }

        // Persist the Studio sidecar inside saves/<world>/studio/ immediately!
        if let Some(world_dir) = bridge.active_world_dir() {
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
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
        {
            self.state.active_interaction_prompt = None;
            return;
        }

        // Auto-release mouse capture whenever a Dialogue or Custom Menu opens so choices are clickable!
        if (self.state.has_open_dialogue() || self.state.show_main_menu)
            && self.play_cursor_captured
        {
            self.play_cursor_captured = false;
            bridge.set_cursor_captured(false);
        }

        let Some((pos, _, _)) = bridge.player_pose() else {
            return;
        };
        let p = Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32);

        // 1. Walk-in Zone Triggers & Auto-Command Triggers
        let fired = self.state.npc_world.poll_zone_triggers(p);
        for inter in fired {
            if !inter.event_name.is_empty() {
                self.state.dispatch_live_mc_event(LogicEvent::TriggerEnter {
                    zone: inter.event_name.clone(),
                    entity: "player".to_owned(),
                });
            }
            if inter.has_mc_command() {
                let _ = bridge.run_command(&inter.mc_command);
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
                let _ = bridge.run_command(
                    "playsound minecraft:entity.experience_orb.pickup master @p ~ ~ ~ 0.8 1.2",
                );
            }
        }

        // 3. Nearest `[E]` Interaction Prompt
        if !self.state.has_open_dialogue() {
            self.state.active_interaction_prompt = self
                .state
                .npc_world
                .nearest_prompt_interaction(p)
                .map(|(_, inter)| inter.label.clone());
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
                let _ = bridge.run_command(&format!("give @p {item_id} {count}"));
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
        if inter.has_mc_command() {
            let _ = bridge.run_command(&inter.mc_command);
        }
        if inter.has_rhai_snippet() {
            let effects = self.state.scripts.eval_snippet(&inter.rhai_snippet);
            self.state.apply_script_effects(effects);
        }
        true
    }

    fn process_commands(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let commands = self.state.take_commands();
        for cmd in commands {
            match cmd {
                StudioCommand::LaunchShowcase(kind) => {
                    self.launch_showcase_world(kind, bridge);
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
                        self.state.status_message = format!("Despawned entity #{id}");
                    }
                    Err(err) => {
                        self.state.status_message = format!("Despawn failed: {err}");
                    }
                },
                StudioCommand::CreateWorldProject(project) => {
                    self.state.surfer_active = false;
                    self.state.doom_active = false;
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
                    self.surfer_warden_entity_id = None;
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
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            self.state.status_message = if self.state.surfer_active {
                                "MINECRAFT SURFER — Click PLAY or use A/D/Space/S (Shift+F5 Editor)"
                                    .to_owned()
                            } else {
                                "Play in Horizon active — click inside Viewport to play (Esc unlocks mouse, Shift+F5 Editor)"
                                    .to_owned()
                            };
                        }
                        StudioRuntimeMode::Editor => {
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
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
                StudioCommand::RunMcCommand(cmd_str) => match bridge.run_command(&cmd_str) {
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
                },
                StudioCommand::BulkVoxelApply { edits, label } => {
                    if edits.is_empty() {
                        continue;
                    }
                    match bridge.bulk_edit_blocks(&edits) {
                        Ok(deltas) => {
                            let count = deltas.len();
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
                                });
                            }
                            self.state.selection = Selection::LiveEntity(id);
                            self.state.telemetry.selected_entity_id = Some(id);
                            self.audio.play(StudioSfx::TriggerChime);
                            self.state.status_message = format!(
                                "Placed {kind} (id #{id}, NoAI={no_ai}{})",
                                if attach_dialogue { ", + [E] Talk" } else { "" }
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
                    bridge.set_time_of_day(ticks);
                }
                StudioCommand::LoadShaderPack(path) => {
                    let label = path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Vanilla (None)".to_owned());
                    match bridge.load_shader_pack(path.as_deref()) {
                        Ok(()) => {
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
                    let sfx = if lower.contains("warden") {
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
                    let _ = bridge.run_command_async(&format!(
                        "playsound {sound} master @a ~ ~ ~ {gain:.2} 1.0"
                    ));
                }
            }
        }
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
                | CameraOverrideMode::LaneRunner3D => {
                    let (p, yaw, pitch) = bridge
                        .player_pose()
                        .unwrap_or((DVec3::new(0.0, 65.0, 0.0), 0.0, 0.0));
                    let p_vec = Vec3::new(p.x as f32, p.y as f32, p.z as f32);
                    let controller_mode = match self.state.engine_overrides.camera_mode {
                        CameraOverrideMode::TopDownRpg => PlayerControllerMode::TopDownRpg,
                        CameraOverrideMode::SideScroller2D => PlayerControllerMode::SideScroller2D,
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

                // Visible glowing bulb orb for every dynamic light (especially clear when moving!)
                let is_sel = self.state.selection == Selection::SceneLight(idx)
                    || self.state.cinematics.lighting.selected_light == Some(idx);
                push_dynamic_light_bulb(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    light,
                    is_sel && !is_play,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );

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
        if !self.state.surfer_active && !self.state.doom_active {
            for (actor_idx, actor) in self.state.sequence.actors.iter().enumerate() {
                let (parts, _bones) = actor.evaluate_full(self.state.sequence.current_time);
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

        // 6. 3D Editor Gizmos & Wireframe Overlays (world grid, lights, triggers, camera path, skeletons)
        if !is_play && primary.show_gizmos {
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

            // Render 3D Trigger Zones & `[E]` Interaction Beacons
            if self.state.overlays.show_trigger_zone {
                for (idx, inter) in self.state.npc_world.interactions.iter().enumerate() {
                    let is_sel = self.state.selection == Selection::Interaction(idx);
                    push_trigger_zone_gizmo(
                        &mut inject.debug_lines,
                        inter.position,
                        inter.radius,
                        inter.color_rgb,
                        is_sel,
                        cam_pos_f32,
                    );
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

            // Live Voxel Block Editor hover wireframe + Box Fill preview
            if self.state.voxel.enabled {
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
        let open_ids = self.state.open_viewport_ids();
        for vp in &self.state.viewports {
            if !open_ids.contains(&vp.id) {
                continue;
            }
            let is_primary = vp.id == PRIMARY_VIEWPORT_ID;
            if is_primary && !vp.camera_binding.is_ortho() {
                continue;
            }
            let view_id = if is_primary {
                ORTHO_PRIMARY_VIEW_ID
            } else {
                vp.id
            };
            let resolved = resolve_slot_camera(vp, &self.state, bridge);
            let w = vp.desired_size[0].clamp(128, 1920);
            let h = vp.desired_size[1].clamp(128, 1080);
            let mut wv = WorldView::new(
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
                wv = wv.with_ortho_half_height(ortho_h);
            }
            inject.extra_views.push(wv);
        }

        inject
    }
}

impl StudioHost for McRustStudioHost {
    fn on_ready(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let Some(window) = bridge.window().cloned() else {
            return;
        };
        window.set_title("MC Rust Studio — Horizon Minecraft 26.3");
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

            if pressed && !repeat {
                match code {
                    KeyCode::F5 => {
                        if self.state.runtime_mode == StudioRuntimeMode::Editor {
                            self.state.enter_play_mode();
                            bridge.set_editor_paused(false);
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            self.state.status_message = if self.state.surfer_active {
                                "MINECRAFT SURFER — Click PLAY or press Space!".to_owned()
                            } else {
                                "Play in Horizon active — click inside Viewport to play (Esc unlocks mouse, Shift+F5 Editor)"
                                    .to_owned()
                            };
                            return true;
                        } else if self.modifiers.shift_key() {
                            self.state.exit_play_mode();
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            bridge.set_editor_paused(self.state.editor_world_paused);
                            return true;
                        }
                    }
                    KeyCode::Escape
                        if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon =>
                    {
                        if self.play_cursor_captured {
                            self.play_cursor_captured = false;
                            bridge.set_cursor_captured(false);
                            return true;
                        }
                        self.state.exit_play_mode();
                        bridge.set_editor_paused(self.state.editor_world_paused);
                        return true;
                    }
                    // `[E]` Interaction prompt in Narrative / RPG Play Mode
                    KeyCode::KeyE
                        if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                            && !self.state.surfer_active
                            && !self.state.doom_active
                            && !self.state.has_open_dialogue()
                            && self.state.active_interaction_prompt.is_some() =>
                    {
                        if self.trigger_nearest_interaction(bridge) {
                            self.audio.play(StudioSfx::DialogueBlip);
                            return true;
                        }
                    }
                    // Keyboard shortcuts 1/2/3/4 for branching Narrative Dialogue choices
                    KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4
                        if self.state.has_open_dialogue() =>
                    {
                        let choice_idx = match code {
                            KeyCode::Digit1 => 0,
                            KeyCode::Digit2 => 1,
                            KeyCode::Digit3 => 2,
                            _ => 3,
                        };
                        self.state.choose_logic_dialogue(choice_idx);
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

        // 4. Play Mode input routing -> forward straight to REAL `horizon-client` Minecraft 26.3
        let studio_modal_open = self.state.show_main_menu
            || self.state.surfer_active
            || self.state.doom_active
            || self.state.has_open_dialogue();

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
            || self.state.surfer_active
            || self.state.doom_active
            || self.state.has_open_dialogue();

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
        if bridge.is_in_world() {
            self.in_world_frames = self.in_world_frames.saturating_add(1);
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
            }
        }

        // 3. Drain real in-process Minecraft 26.3 hook events (break/place/interact)
        for ev in drain_events(&self.events) {
            self.state.dispatch_live_mc_event(ev);
        }

        // 4. Sync live Horizon telemetry & flush frame-budgeted streaming block queue
        self.sync_telemetry(bridge);
        self.flush_pending_block_edits(bridge, 260);

        // 5. Step Minecraft Surfer, DOOMCRAFT: Deep Dark, or Narrative Play Mode triggers + Audio music
        self.step_surfer_runtime(bridge, safe_dt);
        self.step_doom_runtime(bridge, safe_dt);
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

        {
            let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer()) else {
                return;
            };

            gpu.postfx_pool.retain_viewports(|id| open_ids.contains(&id));
            gpu.viewport_textures.retain(|id, _| open_ids.contains(id));

            for vp in &self.state.viewports {
                if !open_ids.contains(&vp.id) {
                    continue;
                }
                let is_primary = vp.id == PRIMARY_VIEWPORT_ID;
                let source_info: Option<(wgpu::TextureFormat, [u32; 2], wgpu::TextureView)> =
                    if is_primary && !vp.camera_binding.is_ortho() {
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
        let autoplay_ready = surfer_intro_ready && surfer_auto_ready && doom_auto_ready;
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
                        match encode_mp4_with_ffmpeg(
                            &completed.output_dir,
                            completed.fps,
                            audio.as_deref(),
                        ) {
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
