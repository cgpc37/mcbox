//! Unified Horizon-Native `StudioHost` implementation for MC Rust Studio V4/V5 (`studio-engine`).
//!
//! Runs the real `horizon-client` Minecraft 26.3 engine in-process inside an `egui_dock 0.23`
//! Multi-Viewport IDE sharing a single `winit 0.30.13` window and `wgpu 30.0.1` `Device`/`Queue`
//! with zero CPU frame copies, live 3D animated actors, dynamic colored lights, right-click
//! scene insertion, live narrative triggers/dialogues, and the infinite **Minecraft Surfer** runner.

use crate::acp_bridge::{
    AcpAgentClient, AcpInboundEvent, ControlRpcRequest, DEFAULT_ACP_BRIDGE_PORT,
    STUDIO_ACP_DISCOVERY_REL, StudioControlServer, mcp_tool_name_to_rpc_method,
    plan_local_director_prompt,
};
use crate::animation_stage_pass::{
    AnimStageRenderParams, AnimationStagePass, StageLine, StageMeshBatch, StageObbWire,
    StageTextureSource, clamp_anim_stage_size,
};
use crate::audio_decoder::{AudioAssetCache, decode_audio_bytes};
use crate::audio_engine::{
    AUDIO_TAG_ONESHOT, AUDIO_TAG_PREVIEW, AUDIO_TAG_TIMELINE_BASE, DecodedClip, DecodedPlaySpec,
    MusicMode, StudioAudioEngine, StudioSfx, render_sfx_stereo,
};
use crate::block_catalog_bridge::{bake_block_icons, build_block_catalog};
use crate::entity_preview_pass::{EntityPreviewMesh, EntityPreviewPass};
use crate::ffmpeg_export::{
    DEFAULT_MIXDOWN_WAV, ExportJob, ExportStatus, MIXDOWN_SAMPLE_RATE, OfflineAudioClip,
    VideoExportConfig, encode_mp4_for_job, render_offline_mixdown_wav,
};
use crate::hooks::{StudioEventQueue, StudioHooks, drain_events};
use crate::mc_sound_prepare::McSoundImporter;
use crate::mod_native_assets::{NativeModAssetsCache, push_animated_tv_screen_quads};
use crate::overlay_geometry::{
    build_actor_armor_vertices, build_skinned_actor_vertices, head_mounted_item_world_matrix,
    held_item_local_matrix, is_non_helmet_head_item, pack_rgba8, push_agent_health_bar,
    push_auto_snap_reticle, push_bbmodel_shaded_cubes, push_bbmodel_viewspace_hand_cubes,
    push_camera_frustum, push_camera_path, push_cave_fall_set_and_vfx, push_dashed_line,
    push_doom_pickup, push_doom_projectile, push_dungeons_articulated_hero, push_dungeons_chest,
    push_dungeons_click_marker, push_dungeons_enchanted_aura, push_dungeons_ground_ring,
    push_dungeons_impact_spark, push_dungeons_lightning_bolt, push_dungeons_loot_drop,
    push_dungeons_projectile, push_dungeons_slash_arc, push_dynamic_light_bulb, push_entity_box_uv,
    push_fishing_rod_and_line, push_glitched_anomaly_bbmodel, push_horror_drop_zone_marker,
    push_line, push_named_camera_gizmos, push_onion_skin_ghost, push_particle_emitter_quads,
    push_physics_block, push_portal_gizmo, push_posed_cubes, push_ragdoll_body,
    push_rpg_agent_and_health_bar, push_scene_light_gizmos, push_schematic_paste_ghost,
    push_seated_fishing_angler, push_skeleton_gizmos, push_spawn_point_gizmo, push_spawner_gizmo,
    push_spinning_golden_coin, push_textured_timeline_actor, push_transformed_item_mesh,
    push_trigger_box_gizmo, push_trigger_zone_gizmo, push_volumetric_spot_cone, push_voxel_fish,
    push_wire_box, push_wooden_fishing_boat, push_world_grid,
};
use crate::postfx_pass::{PostFxGpuParams, PostFxPool};
use crate::schematic_preview_pass::{
    SchematicPreviewMesh, SchematicPreviewPass, build_schematic_preview_mesh,
};
use crate::schematic_stage_pass::{
    SchematicStagePass, SchematicStageRenderParams, StageLayerMode, StageOverlayBox,
    clamp_stage_size,
};
use crate::standalone_export::{export_standalone_bundle, export_world_standalone_bundle};
use crate::world_project::{
    animations_dir_for_world, load_world_studio_project, movesets_dir_for_world,
    save_world_studio_project, schematics_dir_for_world,
};
use glam::{DVec3, IVec3, Mat4, Quat, Vec2, Vec3};
use horizon_client::studio_host::{
    StudioCameraOverride, StudioEquipmentSlot, StudioFirstPersonArmPose, StudioFirstPersonMode,
    StudioFrameInject, StudioGameBridge, StudioHost, StudioMobPose, StudioSpotlight,
    StudioWorldProjectInfo, StudioWorldProjectRequest, StudioWorldTemplate,
};
use horizon_client_render::dynamic_light;
use horizon_client_render::render_views::WorldView;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use studio_cinematics::{
    AspectRatioGuide, LightKind, ParticleKind, PostFxPreset, PostFxStack, PostFxTransition,
    TimeOfDayTransition,
};
use studio_editor::acp_chat::{AcpAgentPreset, AcpConnectionStatus, AcpUiAction, ChatTaskItem};
use studio_editor::audio_waveform::{AudioDecodeState, McSoundCatalogEntry};
use studio_editor::gizmo::{GizmoMode, screen_to_world_ray};
use studio_editor::play_session::PLAY_SUMMON_TAG;
use studio_editor::runtime_bridge;
use studio_editor::showcase_experiences::{
    CAVE_FALL_BREAK_TIME_S, build_animation_sandbox_experience, build_cave_fall_animation_experience,
    build_cave_fall_world_blocks, build_doomcraft_fps_experience, build_emerald_vale_blocks,
    build_emerald_vale_rpg_experience, build_minecraft_dungeons_experience,
    build_narrative_adventure_experience, build_riverfront_fishing_experience,
    build_sidescroller_2d_experience, build_subway_surfer_experience,
};
use studio_editor::ui::mod_overlays::{
    ActiveModOverlay, CUSTOM_INGAME_FONT_FAMILY, InGameUiFontMode, ModApplianceRecipeView,
    ModOverlayItemView, ModSmartDeviceView, ModSubsystemPlanView, ModSubsystemRowView,
};
use studio_editor::ui::schematic_studio::{
    resolve_active_schematic_index, sync_studio_to_selected_schematic,
};
use studio_editor::ui::{
    AnimStageState, AnimateStageMode, AutoSnapTargetKind, BlueprintLayerMode, BuiltinPropKind,
    CatalogItemEntry, ImportedModSummary, LiveEntityEntry, PRIMARY_VIEWPORT_ID,
    PaintingVariantEntry, Selection, StudioCommand, StudioRuntimeMode, StudioShowcaseKind,
    StudioState, StudioTab, ViewportCameraBinding, ViewportId, ViewportLayoutPreset, ViewportSlot,
    WorkbenchCategory, Workspace, apply_theme, build_builtin_prop_model, normalize_item_id,
    rig_palette_for_skin, schematic_preview_key, schematic_thumb_key,
};
use studio_editor::voxel_edit::{
    ExtrudeMode, VoxelDelta, VoxelEditTool, VoxelHit, VoxelTransaction, compute_coplanar_region,
    compute_extrude_cells, compute_wall_line_cells, expand_with_mirror,
};
use studio_gameplay::{
    ArtifactKind, CameraOverrideMode, DUNGEONS_GLADE_CAMPFIRE_OFFSET, DoomEnemyKind,
    DoomFpsEngine, DoomInput, DoomPhase, DoomProjectileKind, DoomWeaponKind,
    DungeonsClickMarkerKind, DungeonsEngine, DungeonsInput, DungeonsLootKind, DungeonsPhase,
    DungeonsTelegraphKind, DungeonsUiAction, FishSpecies,
    FishingEngine, FishingInput, FishingPhase,
    GameDataSubTab, HorrorEngine, HorrorPhase, HorrorPropKind, HorrorStepEvents, HudOverrideMode,
    InteractKey,
    InteractionKind, ItemRarity, LaneRunnerConfig, ModeCameraOverride, MovingBoxLocation,
    PlayGamemode, PlayerControllerMode, RpgCommand, SideScrollerEngine, SideScrollerInput,
    SideScrollerPhase, SurferEngine, SurferInput, SurferObstacleKind, SurferPhase,
    WorldInteraction, build_dungeons_world_blocks, build_fishing_river_blocks,
    build_pine_hollow_world_blocks, build_sidescroller_world_blocks, compute_isometric_arpg_camera,
    compute_mode_camera_override,
};
use studio_hmod::java_import::{
    JavaModImportReport, import_java_mod_jar, load_import_report, load_imported_mods_registry,
    set_imported_mod_enabled,
};
use studio_hmod::mod_behaviors::{
    ModBehaviorPack, ModBlockAction, ModBlockBehaviorRule, apply_block_state_action,
    find_bounce_rule, find_interaction_rule, load_or_synthesize_mod_behaviors,
    remove_behavior_rule, save_mod_behaviors, upsert_behavior_rule,
};
use studio_hmod::subsystem_port::{
    ModItemStack, ModSubsystemKind, ModSubsystemsPlan, ModWorldEntityStore,
    analyze_mod_subsystems, classify_appliance_block_kind, load_or_analyze_all_mod_subsystems,
    pretty_resource_name, scaffold_wasm_mod_project,
};
use studio_hmod::{StudioModProject, export_dev_mod_dir, export_hmod_archive};
use studio_logic::{LogicEffect, LogicEvent, NodeKind};
use studio_rigging::skin::SkinAtlas;
use studio_timeline::{
    ActorAnimController, AnimWindowKind, AnimationClip, AnimationClipLibrary, AudioBus,
    AudioSource, AudioTrackClip, BoneId, BoneMask, CameraPose, ClipScope, ClipTargetKind,
    CombatInput, EvaluatedBone, Interpolation, MovesetLibrary, NlaStrip, RigTrack, Sequence,
    SequencerEventKind, euler_deg_to_quat,
};
use studio_world::{
    Schematic, SchematicLibrary, SchematicScope, VanillaStructureEntry, WorldProject,
    WorldTemplate, sanitize_folder_name, scan_vanilla_structures_dir,
};
use winit::event::{DeviceEvent, ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

/// Synthetic `WorldView` ID used if the primary viewport (`id = 0`) is switched to an
/// orthographic binding (`OrthoTop` / `OrthoFront` / `OrthoRight`).
const ORTHO_PRIMARY_VIEW_ID: u64 = 9_999;

/// Target destination for an asynchronous native OS audio file picker dialog.
#[derive(Clone, Debug)]
enum AudioFilePickTarget {
    Clip {
        clip_id: Option<u64>,
        track_id: Option<u64>,
        start_time: f64,
    },
    Override {
        cue_key: String,
    },
}

/// Spawns a non-blocking native OS file picker for `.wav`, `.ogg`, `.mp3`, and `.flac` files
/// without introducing any `unsafe` code or stalling the 120 FPS render thread.
fn spawn_native_audio_file_picker(
    target: AudioFilePickTarget,
) -> std::sync::mpsc::Receiver<(AudioFilePickTarget, Option<PathBuf>)> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("studio-audio-file-picker".into())
        .spawn(move || {
            let picked = pick_audio_file_blocking();
            let _ = tx.send((target, picked));
        });
    rx
}

#[cfg(target_os = "windows")]
fn pick_audio_file_blocking() -> Option<PathBuf> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Select Audio File — MC Rust Studio'
$dlg.Filter = 'Audio Files (*.wav;*.ogg;*.mp3;*.flac)|*.wav;*.ogg;*.mp3;*.flac|All Files (*.*)|*.*'
$dlg.Multiselect = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Out.Write($dlg.FileName)
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path_str = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if path_str.is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_audio_file_blocking() -> Option<PathBuf> {
    None
}

/// Spawns a non-blocking native OS file picker for local Fabric / NeoForge `.jar` mod archives.
fn spawn_native_jar_file_picker() -> std::sync::mpsc::Receiver<Option<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("studio-jar-file-picker".into())
        .spawn(move || {
            let picked = pick_jar_file_blocking();
            let _ = tx.send(picked);
        });
    rx
}

#[cfg(target_os = "windows")]
fn pick_jar_file_blocking() -> Option<PathBuf> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Import Java Mod (.jar) — MC Rust Studio'
$dlg.Filter = 'Minecraft Java Mod (*.jar)|*.jar|All Files (*.*)|*.*'
$dlg.Multiselect = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Out.Write($dlg.FileName)
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_jar_file_blocking() -> Option<PathBuf> {
    None
}

/// Spawns a non-blocking native OS file picker for custom `.ttf` / `.otf` in-game UI fonts.
fn spawn_native_font_file_picker() -> std::sync::mpsc::Receiver<Option<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("studio-font-file-picker".into())
        .spawn(move || {
            let picked = pick_font_file_blocking();
            let _ = tx.send(picked);
        });
    rx
}

#[cfg(target_os = "windows")]
fn pick_font_file_blocking() -> Option<PathBuf> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Select In-Game UI Font (.ttf / .otf) — MC Rust Studio'
$dlg.Filter = 'Font Files (*.ttf;*.otf)|*.ttf;*.otf|All Files (*.*)|*.*'
$dlg.Multiselect = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Out.Write($dlg.FileName)
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_font_file_blocking() -> Option<PathBuf> {
    None
}

/// Spawns a non-blocking native OS open-file picker for `.mcschematic.json`, `.schem`, `.nbt`,
/// and `.json` schematics without any `unsafe` code or render-thread stalls.
fn spawn_native_schematic_import_picker() -> std::sync::mpsc::Receiver<Option<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("studio-schematic-import-picker".into())
        .spawn(move || {
            let picked = pick_schematic_import_file_blocking();
            let _ = tx.send(picked);
        });
    rx
}

#[cfg(target_os = "windows")]
fn pick_schematic_import_file_blocking() -> Option<PathBuf> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Import Schematic — MC Rust Studio'
$dlg.Filter = 'Minecraft Schematics (*.mcschematic.json;*.schem;*.nbt;*.json)|*.mcschematic.json;*.schem;*.nbt;*.json|MC Schematic JSON (*.mcschematic.json;*.json)|*.mcschematic.json;*.json|Sponge Schematic (*.schem)|*.schem|MC Structure NBT (*.nbt)|*.nbt|All Files (*.*)|*.*'
$dlg.Multiselect = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Out.Write($dlg.FileName)
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_schematic_import_file_blocking() -> Option<PathBuf> {
    None
}

/// Spawns a non-blocking native OS save-file dialog to export a schematic as
/// `.mcschematic.json`, `.schem`, or `.nbt`, pre-populated with `<slug>.mcschematic.json`.
fn spawn_native_schematic_export_picker(
    schematic_index: usize,
    suggested_filename: String,
) -> std::sync::mpsc::Receiver<(usize, Option<PathBuf>)> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("studio-schematic-export-picker".into())
        .spawn(move || {
            let picked = pick_schematic_export_file_blocking(&suggested_filename);
            let _ = tx.send((schematic_index, picked));
        });
    rx
}

#[cfg(target_os = "windows")]
fn pick_schematic_export_file_blocking(suggested_filename: &str) -> Option<PathBuf> {
    let safe_name = suggested_filename.replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.SaveFileDialog
$dlg.Title = 'Export Schematic — MC Rust Studio'
$dlg.Filter = 'MC Schematic JSON (*.mcschematic.json)|*.mcschematic.json|Sponge Schematic (*.schem)|*.schem|MC Structure NBT (*.nbt)|*.nbt'
$dlg.FileName = '{safe_name}'
$dlg.AddExtension = $true
$dlg.OverwritePrompt = $true
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{
    [Console]::Out.Write($dlg.FileName)
}}
"#
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", &script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_schematic_export_file_blocking(_suggested_filename: &str) -> Option<PathBuf> {
    None
}

/// Spawns a non-blocking native OS open-file picker for `.mcanim.json`, `.bbmodel`, and `.json`
/// animation clips without any `unsafe` code or render-thread stalls.
fn spawn_native_anim_clip_import_picker() -> std::sync::mpsc::Receiver<Option<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("studio-anim-clip-import-picker".into())
        .spawn(move || {
            let picked = pick_anim_clip_import_file_blocking();
            let _ = tx.send(picked);
        });
    rx
}

#[cfg(target_os = "windows")]
fn pick_anim_clip_import_file_blocking() -> Option<PathBuf> {
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'Import Animation Clip / Blockbench Model — MC Rust Studio'
$dlg.Filter = 'Animation Clips & Blockbench (*.mcanim.json;*.bbmodel;*.json)|*.mcanim.json;*.bbmodel;*.json|MC Animation Clip (*.mcanim.json;*.json)|*.mcanim.json;*.json|Blockbench Model (*.bbmodel)|*.bbmodel|All Files (*.*)|*.*'
$dlg.Multiselect = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Out.Write($dlg.FileName)
}
"#;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_anim_clip_import_file_blocking() -> Option<PathBuf> {
    None
}

/// Computes a safe ASCII lowercase filename slug for a schematic export dialog default name.
fn schematic_filename_slug(schem: &Schematic) -> String {
    let source = if schem.id.trim().is_empty() {
        schem.name.as_str()
    } else {
        schem.id.as_str()
    };
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in source.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "schematic".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Purges prior `SchematicScope::Project` entries (preserving `BuiltIn` + `Global`, keeping
/// `scopes` aligned with `items` and `selected` in bounds) and loads per-project schematics
/// from `<world_dir>/studio/schematics/` when `world_dir` is `Some`.
fn reload_project_schematics(library: &mut SchematicLibrary, world_dir: Option<&Path>) {
    library
        .scopes
        .resize(library.items.len(), SchematicScope::Global);
    let prev_selected_id = library.selected_schematic().map(|s| s.id.clone());

    let mut kept_items = Vec::with_capacity(library.items.len());
    let mut kept_scopes = Vec::with_capacity(library.scopes.len());
    for (item, scope) in library.items.drain(..).zip(library.scopes.drain(..)) {
        if scope != SchematicScope::Project {
            kept_items.push(item);
            kept_scopes.push(scope);
        }
    }
    library.items = kept_items;
    library.scopes = kept_scopes;

    if library.items.is_empty() {
        library.selected = None;
    } else if let Some(prev_id) = prev_selected_id
        && let Some(new_idx) = library.items.iter().position(|s| s.id == prev_id)
    {
        library.selected = Some(new_idx);
    } else {
        library.selected = Some(library.selected.unwrap_or(0).min(library.items.len() - 1));
    }

    if let Some(dir) = world_dir {
        let project_dir = schematics_dir_for_world(dir);
        let _ = library.load_dir(&project_dir, SchematicScope::Project);
    }
}

/// Purges prior `ClipScope::Project` entries (preserving `BuiltIn` + `Global`, keeping
/// `scopes` aligned with `clips`) and loads per-project animation clips from
/// `<world_dir>/studio/animations/` when `world_dir` is `Some`.
fn reload_project_animation_clips(library: &mut AnimationClipLibrary, world_dir: Option<&Path>) {
    library.scopes.resize(library.clips.len(), ClipScope::Global);
    let mut kept_clips = Vec::with_capacity(library.clips.len());
    let mut kept_scopes = Vec::with_capacity(library.scopes.len());
    for (clip, scope) in library.clips.drain(..).zip(library.scopes.drain(..)) {
        if scope != ClipScope::Project {
            kept_clips.push(clip);
            kept_scopes.push(scope);
        }
    }
    library.clips = kept_clips;
    library.scopes = kept_scopes;

    if let Some(dir) = world_dir {
        let project_dir = animations_dir_for_world(dir);
        let _ = library.load_dir(&project_dir, ClipScope::Project);
    }
}

/// Rebuilds the [`MovesetLibrary`] cleanly from built-in starters, global persisted movesets,
/// and optional per-project movesets in `<world_dir>/studio/movesets/` so switching worlds never
/// leaks project-scoped movesets across saves.
fn reload_project_movesets(
    library: &mut MovesetLibrary,
    global_dir: &Path,
    world_dir: Option<&Path>,
) {
    let mut fresh = MovesetLibrary::with_starters();
    let _ = fresh.load_dir(global_dir);
    if let Some(dir) = world_dir {
        let project_dir = movesets_dir_for_world(dir);
        let _ = fresh.load_dir(&project_dir);
    }
    *library = fresh;
}

/// Maps a protocol equipment slot ordinal (`0..=7`) to Horizon's [`StudioEquipmentSlot`].
fn equipment_slot_from_ordinal(ordinal: u8) -> StudioEquipmentSlot {
    match ordinal {
        0 => StudioEquipmentSlot::MainHand,
        1 => StudioEquipmentSlot::OffHand,
        2 => StudioEquipmentSlot::Feet,
        3 => StudioEquipmentSlot::Legs,
        4 => StudioEquipmentSlot::Chest,
        5 => StudioEquipmentSlot::Head,
        6 => StudioEquipmentSlot::Body,
        7 => StudioEquipmentSlot::Saddle,
        _ => StudioEquipmentSlot::MainHand,
    }
}

/// Maps a CLI `--workbench-category` / `--workbench-tab` slug to its [`WorkbenchCategory`].
fn parse_workbench_category(raw: &str) -> Option<WorkbenchCategory> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "blocks" => Some(WorkbenchCategory::Blocks),
        "decor" | "special" | "special_blocks" => Some(WorkbenchCategory::Decor),
        "characters" | "mobs" | "entities" => Some(WorkbenchCategory::Characters),
        "equipment" | "armor" | "gear" => Some(WorkbenchCategory::Equipment),
        "items" | "weapons" | "tools" => Some(WorkbenchCategory::Items),
        "schematics" | "structures" => Some(WorkbenchCategory::Schematics),
        "props" => Some(WorkbenchCategory::Props),
        "lights" => Some(WorkbenchCategory::Lights),
        "particles" => Some(WorkbenchCategory::Particles),
        "cameras" => Some(WorkbenchCategory::Cameras),
        "audio" => Some(WorkbenchCategory::Audio),
        "triggers" => Some(WorkbenchCategory::Triggers),
        "physics" => Some(WorkbenchCategory::Physics),
        _ => None,
    }
}

/// Maps a CLI `--schematic-layer-mode` slug (`all`, `upto`, `single`) to [`BlueprintLayerMode`].
pub(crate) fn parse_schematic_layer_mode(raw: &str) -> Option<BlueprintLayerMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "all" => Some(BlueprintLayerMode::All),
        "upto" | "up_to" | "up-to" => Some(BlueprintLayerMode::UpTo),
        "single" => Some(BlueprintLayerMode::Single),
        _ => None,
    }
}

/// Maps a CLI `--animate-mode` slug (`scene`, `clip`, `moveset`) to [`AnimateStageMode`].
pub(crate) fn parse_animate_stage_mode(raw: &str) -> Option<AnimateStageMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "scene" => Some(AnimateStageMode::Scene),
        "clip" | "clip_studio" | "clip-studio" | "clipstudio" => {
            Some(AnimateStageMode::ClipStudio)
        }
        "moveset" | "combat" | "arena" => Some(AnimateStageMode::Moveset),
        _ => None,
    }
}

/// Parses a CLI voxel coordinate triple `"x,y,z"` into `[u32; 3]`.
pub(crate) fn parse_voxel_coord_u32(raw: &str) -> Result<[u32; 3], String> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err(format!("expected `x,y,z`, got `{raw}`"));
    }
    let parse_one = |s: &str| {
        s.parse::<u32>()
            .map_err(|_| format!("invalid unsigned voxel coordinate `{s}` in `{raw}`"))
    };
    Ok([parse_one(parts[0])?, parse_one(parts[1])?, parse_one(parts[2])?])
}

/// Parses a CLI 3D sub-area pair `"x0,y0,z0:x1,y1,z1"` into `([u32; 3], [u32; 3])`.
pub(crate) fn parse_voxel_subarea_u32(raw: &str) -> Result<([u32; 3], [u32; 3]), String> {
    let mut halves = raw.split(':');
    let Some(a_str) = halves.next() else {
        return Err(format!("expected `x0,y0,z0:x1,y1,z1`, got `{raw}`"));
    };
    let Some(b_str) = halves.next() else {
        return Err(format!("expected `x0,y0,z0:x1,y1,z1`, got `{raw}`"));
    };
    if halves.next().is_some() {
        return Err(format!("expected `x0,y0,z0:x1,y1,z1`, got `{raw}`"));
    }
    Ok((parse_voxel_coord_u32(a_str)?, parse_voxel_coord_u32(b_str)?))
}

/// Finds the first matching Vanilla MC 26.3 structure entry for a CLI `--load-vanilla-structure`
/// query (exact case-insensitive `rel_id` match first, else first case-insensitive substring
/// match on `rel_id` or `display_name`).
pub(crate) fn find_vanilla_structure_entry<'a>(
    entries: &'a [VanillaStructureEntry],
    query: &str,
) -> Option<&'a VanillaStructureEntry> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    entries
        .iter()
        .find(|e| e.rel_id.eq_ignore_ascii_case(&needle))
        .or_else(|| {
            entries.iter().find(|e| {
                e.rel_id.to_ascii_lowercase().contains(&needle)
                    || e.display_name.to_ascii_lowercase().contains(&needle)
            })
        })
}

/// Active player seat state when sitting on an imported mod chair, sofa, stool, toilet, or bath.
#[derive(Clone, Debug)]
struct ActiveModSeat {
    cell: IVec3,
    y_offset: f32,
    sound_off: Option<String>,
}

/// Computes equal-power stereo `(gain_l, gain_r)` from linear `gain` and pan in `-1.0..=1.0`.
fn stereo_gains(gain: f32, pan: f32) -> (f32, f32) {
    let g = gain.clamp(0.0, 2.5);
    let p = pan.clamp(-1.0, 1.0);
    let angle = (p + 1.0) * std::f32::consts::FRAC_PI_4;
    (g * angle.cos() * std::f32::consts::SQRT_2 * 0.70710677, g * angle.sin() * std::f32::consts::SQRT_2 * 0.70710677)
}

/// Studio-level CLI launch options parsed before handing Horizon flags to `entry::prepare_with_args`.
#[derive(Clone, Debug)]
pub struct StudioLaunchConfig {
    /// Absolute project root captured before Horizon changes CWD to `--game-dir`.
    pub project_root: PathBuf,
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
    pub workbench_category: Option<String>,
    pub schematic_index: Option<usize>,
    pub open_schematic_studio_on_settle: bool,
    pub schematic_layer_mode: Option<BlueprintLayerMode>,
    pub schematic_layer: Option<u32>,
    pub schematic_highlight: Option<String>,
    pub schematic_all_layers: bool,
    pub schematic_select_voxel: Option<[u32; 3]>,
    pub schematic_subarea: Option<([u32; 3], [u32; 3])>,
    pub load_vanilla_structure: Option<String>,
    pub animate_mode: Option<AnimateStageMode>,
    pub clip_id: Option<String>,
    pub clip_time_s: Option<f32>,
    pub clip_mob_kind: Option<String>,
    pub moveset_demo_combo: bool,
    pub demo_nla_scene: bool,
    pub phase2_verify_demo: bool,
    pub open_workbench_drawer_on_settle: bool,
    pub demo_bw_transition: bool,
    pub demo_physics: bool,
    pub outliner_filter: Option<String>,
    pub rpg_autoplay: Option<String>,
    pub sidescroller_autoplay_frames: u32,
    pub dungeons_autoplay_frames: u32,
    pub dungeons_open_inventory_on_settle: bool,
    pub dungeons_open_hero_select_on_settle: bool,
    pub dungeons_hero_skin: Option<String>,
    pub dungeons_chest_demo: bool,
    pub horror_stage: Option<String>,
    pub postfx_preset: Option<PostFxPreset>,
    pub smoke_mode: bool,
    pub ui_screenshot: Option<PathBuf>,
    pub screenshot_settle_frames: u32,
    pub acp_port: u16,
    pub seek_time_s: Option<f64>,
}

impl Default for StudioLaunchConfig {
    fn default() -> Self {
        Self {
            project_root: std::env::current_dir().unwrap_or_default(),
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
            workbench_category: None,
            schematic_index: None,
            open_schematic_studio_on_settle: false,
            schematic_layer_mode: None,
            schematic_layer: None,
            schematic_highlight: None,
            schematic_all_layers: false,
            schematic_select_voxel: None,
            schematic_subarea: None,
            load_vanilla_structure: None,
            animate_mode: None,
            clip_id: None,
            clip_time_s: None,
            clip_mob_kind: None,
            moveset_demo_combo: false,
            demo_nla_scene: false,
            phase2_verify_demo: false,
            open_workbench_drawer_on_settle: false,
            demo_bw_transition: false,
            demo_physics: false,
            outliner_filter: None,
            rpg_autoplay: None,
            sidescroller_autoplay_frames: 0,
            dungeons_autoplay_frames: 0,
            dungeons_open_inventory_on_settle: false,
            dungeons_open_hero_select_on_settle: false,
            dungeons_hero_skin: None,
            dungeons_chest_demo: false,
            horror_stage: None,
            postfx_preset: None,
            smoke_mode: false,
            ui_screenshot: None,
            screenshot_settle_frames: 90,
            acp_port: DEFAULT_ACP_BRIDGE_PORT,
            seek_time_s: None,
        }
    }
}

impl StudioLaunchConfig {
    /// Returns `true` when any Phase 3 Schematic Studio or Vanilla structure CLI flag was set.
    pub fn has_schematic_studio_cli(&self) -> bool {
        self.open_schematic_studio_on_settle
            || self.schematic_layer_mode.is_some()
            || self.schematic_layer.is_some()
            || self.schematic_highlight.is_some()
            || self.schematic_all_layers
            || self.schematic_select_voxel.is_some()
            || self.schematic_subarea.is_some()
            || self.load_vanilla_structure.is_some()
    }

    /// Returns `true` when any Phase 4 Animation Stage / Clip Studio / Moveset / NLA CLI flag was set.
    pub fn has_anim_stage_cli(&self) -> bool {
        self.animate_mode.is_some()
            || self.clip_id.is_some()
            || self.clip_time_s.is_some()
            || self.clip_mob_kind.is_some()
            || self.moveset_demo_combo
            || self.demo_nla_scene
    }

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
            && self.workbench_category.is_none()
            && self.schematic_index.is_none()
            && !self.has_schematic_studio_cli()
            && !self.has_anim_stage_cli()
            && !self.phase2_verify_demo
            && !self.open_workbench_drawer_on_settle
            && !self.demo_bw_transition
            && !self.demo_physics
            && self.outliner_filter.is_none()
            && self.rpg_autoplay.is_none()
            && self.sidescroller_autoplay_frames == 0
            && self.dungeons_autoplay_frames == 0
            && !self.dungeons_open_inventory_on_settle
            && !self.dungeons_open_hero_select_on_settle
            && !self.dungeons_chest_demo
            && self.horror_stage.is_none()
            && !self.surfer_capture_intro
            && self.surfer_autoplay_frames == 0
            && !self.surfer_trigger_bust
            && self.doom_autoplay_frames == 0
            && !self.doom_capture_boss
            && !self.fishing_capture_intro
            && !self.fishing_capture_reel
            && !self.fishing_capture_catch
            && self.seek_time_s.is_none()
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

#[derive(Clone, Copy, Debug, Default)]
struct DungeonsHeldKeys {
    w: bool,
    s: bool,
    a: bool,
    d: bool,
    shift: bool,
    lmb: bool,
    melee_key: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct DungeonsPendingInput {
    click_move_target: Option<Vec3>,
    melee_pressed: bool,
    ranged_pressed: bool,
    roll_pressed: bool,
    potion_pressed: bool,
    artifact_pressed: [bool; 3],
    interact_pressed: bool,
    toggle_inventory_pressed: bool,
    zoom_delta: f32,
}

struct GpuUiRuntime {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    postfx_pool: PostFxPool,
    entity_preview: Option<EntityPreviewPass>,
    schematic_preview: Option<SchematicPreviewPass>,
    schematic_sprite_gen: u64,
    schematic_stage: Option<SchematicStagePass>,
    schematic_stage_sprite_gen: u64,
    anim_stage: Option<AnimationStagePass>,
    anim_stage_atlas_gen: u64,
    anim_stage_skin_gen: u64,
    viewport_textures: BTreeMap<ViewportId, egui::TextureId>,
    /// Keep the baked block icon atlas alive inside egui's texture manager.
    _block_icon_handle: Option<egui::TextureHandle>,
    /// Keep captured AI Chat viewport thumbnail textures alive inside egui's texture manager.
    chat_snapshot_handles: Vec<egui::TextureHandle>,
}

/// Main MC Rust Studio V4/V5 host embedding real `horizon-client` Minecraft 26.3 in-process.
pub struct McRustStudioHost {
    config: StudioLaunchConfig,
    events: StudioEventQueue,
    state: StudioState,
    gpu: Option<GpuUiRuntime>,
    skin_atlas: SkinAtlas,
    skin_atlas_gen: u64,
    entity_preview_mesh_cache: BTreeMap<String, Option<EntityPreviewMesh>>,
    schematic_preview_mesh_cache: BTreeMap<String, SchematicPreviewMesh>,
    schematic_stage_revision: u64,
    schematic_stage_active_id: Option<String>,
    vanilla_structures_scanned: bool,
    item_preview_mesh_cache: BTreeMap<String, Option<EntityPreviewMesh>>,
    item_catalog_synced: bool,
    painting_variants_synced: bool,

    // Input & Play Mode state
    modifiers: ModifiersState,
    play_cursor_captured: bool,
    prev_play_modal_open: bool,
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

    // Live Minecraft Dungeons — Creeper Woods isometric ARPG runtime & Horizon entity tracking
    dungeons_keys: DungeonsHeldKeys,
    dungeons_pending_input: DungeonsPendingInput,
    dungeons_tracked_entities: BTreeSet<u32>,
    dungeons_autoplay_elapsed: u32,
    dungeons_last_elapsed_s: f32,
    dungeons_last_creeper_fusing: bool,
    dungeons_inventory_opened_auto: bool,
    dungeons_drag_marker_cooldown: f32,
    dungeons_hero_select_opened_auto: bool,
    dungeons_hero_scroll_cooldown: f32,

    // Pine Hollow (First-Person Horror Adventure) custom Blockbench `.bbmodel` assets
    horror_car_model: studio_rigging::CustomModel,
    horror_box_model: studio_rigging::CustomModel,
    horror_entity_model: studio_rigging::CustomModel,
    horror_flashlight_model: studio_rigging::CustomModel,
    horror_sofa_model: studio_rigging::CustomModel,
    horror_table_model: studio_rigging::CustomModel,
    horror_lamp_model: studio_rigging::CustomModel,
    horror_portrait_model: studio_rigging::CustomModel,
    horror_radio_model: studio_rigging::CustomModel,
    horror_fridge_model: studio_rigging::CustomModel,
    horror_mirror_model: studio_rigging::CustomModel,
    horror_flashlight_light_cells: Vec<IVec3>,
    horror_stage_applied: bool,
    pov_horror_was_in_play: bool,
    dungeons_chest_demo_staged: bool,

    physics_demo_elapsed: u32,

    // Real-time non-blocking PostFX & Day/Night transitions + pending live WGSL shader update
    postfx_transition: Option<PostFxTransition>,
    time_transition: Option<TimeOfDayTransition>,
    pending_custom_wgsl: Option<Option<String>>,

    // Real-time stereo procedural & decoded audio engine (`cpal 0.16` + `symphonia 0.5`)
    audio: StudioAudioEngine,
    audio_cache: AudioAssetCache,
    mc_sound_importer: McSoundImporter,
    active_timeline_audio_clips: BTreeSet<u64>,
    last_audio_timeline_time: f64,
    was_audio_timeline_playing: bool,
    pending_audio_preview: Option<(AudioSource, Option<String>, f32, f32)>,
    audio_file_picker_rx: Option<std::sync::mpsc::Receiver<(AudioFilePickTarget, Option<PathBuf>)>>,
    jar_file_picker_rx: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    font_file_picker_rx: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    global_schematics_dir: PathBuf,
    global_animations_dir: PathBuf,
    global_movesets_dir: PathBuf,
    schematic_import_picker_rx: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    schematic_export_picker_rx: Option<std::sync::mpsc::Receiver<(usize, Option<PathBuf>)>>,
    anim_clip_import_picker_rx: Option<std::sync::mpsc::Receiver<Option<PathBuf>>>,
    current_music_mode: MusicMode,

    // Tier-2A + Fase 3 universal data-driven mod block interactivity & BlockEntity runtime
    mod_behaviors: Vec<ModBehaviorPack>,
    mod_subsystem_plans: Vec<ModSubsystemsPlan>,
    mod_entity_store: ModWorldEntityStore,
    mod_entity_store_dirty: bool,
    mod_open_container_cell: Option<IVec3>,
    mod_appliance_fx_accum: f32,
    native_mod_assets: NativeModAssetsCache,
    tracked_tv_cells: BTreeSet<[i32; 3]>,
    tv_scan_done: bool,
    active_mod_seat: Option<ActiveModSeat>,
    mod_interact_cooldown_s: f32,
    mod_bounce_cooldown_s: f32,

    // Automated screenshot / smoke / offline FFmpeg export state
    pending_ui_screenshot: Option<PathBuf>,
    screenshot_taken: bool,
    pack_settled_frames: u32,
    auto_demo_triggered: bool,
    schematic_index_applied: bool,
    schematic_studio_cli_applied: bool,
    schematic_studio_settled_frames: u32,
    anim_stage_cli_applied: bool,
    anim_stage_settled_frames: u32,
    phase2_demo_applied: bool,
    welcome_hub_triggered: bool,
    export_job: Option<ExportJob>,
    export_status: ExportStatus,

    // V14 Live ACP Client & Localhost 15-Tool RPC/MCP Server + Cave Fall Short runtime
    control_server: Option<StudioControlServer>,
    acp_client: Option<AcpAgentClient>,
    cave_fall_floor_broken: bool,
    cave_fall_night_mode: bool,
    seek_time_applied: bool,
    pending_chat_snapshot_path: Option<(PathBuf, String)>,
}

impl McRustStudioHost {
    pub fn new(config: StudioLaunchConfig, events: StudioEventQueue) -> Self {
        let pending_ui_screenshot = config.ui_screenshot.clone();
        let active_shader_pack_path = config.shader_pack.clone();
        let audio = StudioAudioEngine::new();
        let mut state = StudioState::default();
        state.standalone_mode = config.standalone_mode;
        // Capture absolute global library directories BEFORE Horizon changes CWD to `--game-dir`
        // and auto-load every persisted global schematic, animation clip, and moveset at startup.
        let local_root = std::env::current_dir()
            .unwrap_or_else(|_| config.project_root.clone())
            .join(".local");
        let global_schematics_dir = local_root.join("schematics");
        let global_animations_dir = local_root.join("animations");
        let global_movesets_dir = local_root.join("movesets");
        state.schematics.default_dir = global_schematics_dir.clone();
        let _ = state
            .schematics
            .load_dir(&global_schematics_dir, SchematicScope::Global);
        let _ = state
            .clip_library
            .load_dir(&global_animations_dir, ClipScope::Global);
        let _ = state.moveset_library.load_dir(&global_movesets_dir);
        audio.set_volume(state.audio_volume);
        audio.set_muted(state.audio_muted);
        let control_server = match StudioControlServer::start(
            config.acp_port,
            Some(PathBuf::from(STUDIO_ACP_DISCOVERY_REL)),
        ) {
            Ok(server) => {
                let port = server.port();
                state.acp_chat.bridge_port = port;
                state.acp_chat.bridge_listening = true;
                state.acp_chat.last_activity_pill = format!("ACP Bridge :{port} | Ready");
                Some(server)
            }
            Err(err) => {
                eprintln!("[studio-engine] ACP Control Server warning: {err}");
                state.acp_chat.bridge_listening = false;
                state.acp_chat.last_activity_pill = "ACP Bridge offline".to_owned();
                None
            }
        };
        Self {
            config,
            events,
            state,
            gpu: None,
            skin_atlas: SkinAtlas::new(),
            skin_atlas_gen: 0,
            entity_preview_mesh_cache: BTreeMap::new(),
            schematic_preview_mesh_cache: BTreeMap::new(),
            schematic_stage_revision: u64::MAX,
            schematic_stage_active_id: None,
            vanilla_structures_scanned: false,
            item_preview_mesh_cache: BTreeMap::new(),
            item_catalog_synced: false,
            painting_variants_synced: false,
            modifiers: ModifiersState::empty(),
            play_cursor_captured: false,
            prev_play_modal_open: false,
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
            dungeons_keys: DungeonsHeldKeys::default(),
            dungeons_pending_input: DungeonsPendingInput::default(),
            dungeons_tracked_entities: BTreeSet::new(),
            horror_car_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/arrival_car.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_box_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/moving_box.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_entity_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/attic_anomaly.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_flashlight_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/tactical_flashlight.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_sofa_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/cabin_sofa.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_table_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/coffee_table.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_lamp_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/floor_lamp.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_portrait_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/wall_painting_portrait.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_radio_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/vintage_radio.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_fridge_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/kitchen_fridge.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_mirror_model: studio_rigging::CustomModel::parse_bbmodel_str(include_str!(
                "../../../assets/models/horror/attic_trunk_mirror.bbmodel"
            ))
            .unwrap_or_else(|_| build_builtin_prop_model(BuiltinPropKind::WoodenCrate)),
            horror_flashlight_light_cells: Vec::new(),
            horror_stage_applied: false,
            pov_horror_was_in_play: false,
            dungeons_autoplay_elapsed: 0,
            dungeons_last_elapsed_s: 0.0,
            dungeons_last_creeper_fusing: false,
            dungeons_inventory_opened_auto: false,
            dungeons_drag_marker_cooldown: 0.0,
            dungeons_hero_select_opened_auto: false,
            dungeons_hero_scroll_cooldown: 0.0,
            dungeons_chest_demo_staged: false,
            physics_demo_elapsed: 0,
            postfx_transition: None,
            time_transition: None,
            pending_custom_wgsl: None,
            audio,
            audio_cache: AudioAssetCache::new(),
            mc_sound_importer: McSoundImporter::default(),
            active_timeline_audio_clips: BTreeSet::new(),
            last_audio_timeline_time: 0.0,
            was_audio_timeline_playing: false,
            pending_audio_preview: None,
            audio_file_picker_rx: None,
            jar_file_picker_rx: None,
            font_file_picker_rx: None,
            global_schematics_dir,
            global_animations_dir,
            global_movesets_dir,
            schematic_import_picker_rx: None,
            schematic_export_picker_rx: None,
            anim_clip_import_picker_rx: None,
            current_music_mode: MusicMode::Off,
            mod_behaviors: Vec::new(),
            mod_subsystem_plans: Vec::new(),
            mod_entity_store: ModWorldEntityStore::default(),
            mod_entity_store_dirty: false,
            mod_open_container_cell: None,
            mod_appliance_fx_accum: 0.0,
            native_mod_assets: NativeModAssetsCache::new(),
            tracked_tv_cells: BTreeSet::new(),
            tv_scan_done: false,
            active_mod_seat: None,
            mod_interact_cooldown_s: 0.0,
            mod_bounce_cooldown_s: 0.0,
            pending_ui_screenshot,
            screenshot_taken: false,
            pack_settled_frames: 0,
            auto_demo_triggered: false,
            schematic_index_applied: false,
            schematic_studio_cli_applied: false,
            schematic_studio_settled_frames: 0,
            anim_stage_cli_applied: false,
            anim_stage_settled_frames: 0,
            phase2_demo_applied: false,
            welcome_hub_triggered: false,
            export_job: None,
            export_status: ExportStatus::Idle,
            control_server,
            acp_client: None,
            cave_fall_floor_broken: false,
            cave_fall_night_mode: false,
            seek_time_applied: false,
            pending_chat_snapshot_path: None,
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
        self.dungeons_tracked_entities.clear();
        for enemy in &mut self.state.dungeons_engine.enemies {
            enemy.horizon_entity_id = None;
        }
        for npc in &mut self.state.dungeons_engine.npcs {
            npc.horizon_entity_id = None;
        }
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
            || self.state.dungeons_active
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
        self.dungeons_tracked_entities.clear();
        self.pie_spawned_entity_ids.clear();
        self.state.active_showcase = Some(kind);
        self.state.play_gamemode_override = None;
        self.state.standalone_pause_open = false;
        self.surfer_autoplay_elapsed = 0;
        self.doom_autoplay_elapsed = 0;
        self.doom_keys = DoomHeldKeys::default();
        self.dungeons_keys = DungeonsHeldKeys::default();
        self.dungeons_pending_input = DungeonsPendingInput::default();
        self.dungeons_autoplay_elapsed = 0;
        self.dungeons_last_elapsed_s = 0.0;
        self.dungeons_last_creeper_fusing = false;
        self.dungeons_inventory_opened_auto = false;
        self.dungeons_drag_marker_cooldown = 0.0;
        self.dungeons_hero_select_opened_auto = false;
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
            StudioShowcaseKind::MinecraftDungeons => (
                "minecraft_dungeons",
                "Minecraft Dungeons — Creeper Woods",
                build_minecraft_dungeons_experience(),
                surface_y64_superflat_template(202611),
            ),
            StudioShowcaseKind::CaveFallShort => (
                "cave_fall_short",
                "The Sign in the Dark",
                build_cave_fall_animation_experience(),
                surface_y64_superflat_template(202614),
            ),
            StudioShowcaseKind::ForestHorror => (
                "pine_hollow_horror",
                "Pine Hollow (1st-Person Horror)",
                {
                    let mut seq = studio_timeline::Sequence::demo();
                    seq.name = "Pine Hollow".to_owned();
                    seq.actors.clear();
                    seq.extensions.clear();
                    seq
                },
                surface_y64_superflat_template(202619),
            ),
        };

        self.state.sequence = sequence;
        self.state.sync_extensions_from_sequence();
        self.state.active_experience_name = display_name.to_owned();
        self.state.surfer_active = kind == StudioShowcaseKind::MinecraftSurfer;
        self.state.doom_active = kind == StudioShowcaseKind::DoomcraftFps;
        self.state.fishing_active = kind == StudioShowcaseKind::RiverfrontFishing;
        self.state.sidescroller_active = kind == StudioShowcaseKind::SideScroller2D;
        self.state.dungeons_active = kind == StudioShowcaseKind::MinecraftDungeons;
        self.state.cave_fall_active = kind == StudioShowcaseKind::CaveFallShort;
        self.state.horror_active = kind == StudioShowcaseKind::ForestHorror;
        self.horror_stage_applied = false;
        self.cave_fall_floor_broken = false;
        self.cave_fall_night_mode = false;
        self.seek_time_applied = false;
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
            StudioShowcaseKind::MinecraftDungeons => {
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = false;
                self.state.sidescroller_active = false;
                self.state.dungeons_active = true;
                self.pending_block_edits.clear();
                self.dungeons_keys = DungeonsHeldKeys::default();
                self.dungeons_pending_input = DungeonsPendingInput::default();
                self.dungeons_autoplay_elapsed = 0;
                self.dungeons_last_elapsed_s = 0.0;
                self.dungeons_last_creeper_fusing = false;
                self.dungeons_inventory_opened_auto = false;
                self.dungeons_drag_marker_cooldown = 0.0;
                self.dungeons_hero_select_opened_auto = false;
                self.dungeons_hero_scroll_cooldown = 0.0;
                self.dungeons_chest_demo_staged = false;

                let origin = IVec3::new(0, 64, 0);
                let mut dg_cfg = self.state.dungeons_engine.config.clone();
                if let Some(ref skin) = self.config.dungeons_hero_skin {
                    dg_cfg.hero_skin = skin.to_ascii_lowercase();
                }
                self.state.dungeons_engine = DungeonsEngine::with_config(origin, dg_cfg);

                // Stamp complete 4-zone Creeper Woods -> Ember Citadel world fast!
                let world_blocks = build_dungeons_world_blocks(origin);
                if !world_blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&world_blocks);
                }

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                bridge.set_time_of_day(13400); // Atmospheric Creeper Woods moonlit dusk (mobs never burn in sunlight!)
                self.state.time_of_day = 13400.0 / 24_000.0;
                bridge.set_editor_paused(false);

                let spawn = self.state.dungeons_engine.hero_glade_pos();
                bridge.set_player_pose(
                    spawn.as_dvec3(),
                    28.0,
                    0.0,
                    Some(DVec3::ZERO),
                );
                self.sync_dungeons_horizon_entities(bridge);

                self.state.world_spawn = spawn;
                self.state.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
                self.state.engine_overrides.camera_mode = CameraOverrideMode::IsometricArpg;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.show_main_menu = false;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.5, 65.2, 10.5);
                    vp.editor_camera.distance = 20.0;
                    vp.editor_camera.yaw = 0.78;
                    vp.editor_camera.pitch = 0.68;
                }

                let explicit_editor_workspace = self.config.workspace.is_some()
                    && !self.config.start_in_play_mode
                    && !self.config.standalone_mode
                    && self.config.dungeons_autoplay_frames == 0
                    && !self.config.dungeons_open_inventory_on_settle
                    && !self.config.dungeons_open_hero_select_on_settle
                    && !self.config.dungeons_chest_demo;
                if !explicit_editor_workspace {
                    if self.config.workspace.is_none() && !self.state.standalone_mode {
                        self.state.set_workspace(Workspace::Playtest);
                    }
                    if self.config.start_in_play_mode
                        || self.config.standalone_mode
                        || self.config.dungeons_autoplay_frames > 0
                        || self.config.dungeons_open_inventory_on_settle
                        || self.config.dungeons_open_hero_select_on_settle
                        || self.config.dungeons_chest_demo
                        || self.config.showcase != Some(StudioShowcaseKind::MinecraftDungeons)
                    {
                        self.state.enter_play_mode();
                        self.apply_effective_play_gamemode(bridge);
                    }
                }
                if self.state.standalone_mode
                    && let Some(win) = bridge.window()
                {
                    win.set_title("Minecraft Dungeons — Creeper Woods | MC Rust Studio");
                }
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "Minecraft Dungeons — Creeper Woods ready! LMB Move/Melee • RMB Bow • Space Roll • 1/2/3 Artifacts • E Potion • F Interact • I Inventory"
                        .to_owned();
            }
            StudioShowcaseKind::CaveFallShort => {
                let orig = IVec3::new(0, 64, 0);
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = false;
                self.state.sidescroller_active = false;
                self.state.dungeons_active = false;
                self.state.cave_fall_active = true;
                self.state.cave_fall_origin = orig;
                self.state.cave_fall_break_time = CAVE_FALL_BREAK_TIME_S;
                self.cave_fall_floor_broken = false;
                self.cave_fall_night_mode = false;
                self.pending_block_edits.clear();

                let blocks = build_cave_fall_world_blocks(orig);
                if !blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&blocks);
                }

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                // Crisp daylight above ground so the sealed cavern below stays pitch dark except for the spotlight shaft
                bridge.set_time_of_day(4500);
                bridge.set_player_pose(DVec3::new(16.5, 64.0, 16.5), 135.0, 6.0, None);
                self.state.world_spawn = orig.as_vec3();
                self.state.voxel.enabled = false;
                self.state.selection = Selection::WorldStage;
                self.state.selection_set.set_only(Selection::WorldStage);
                self.state.overlays.show_trigger_zone = false;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.cinematics.postfx.enabled = true;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.5, 65.4, 1.5);
                    vp.editor_camera.distance = 12.5;
                    vp.editor_camera.yaw = 0.55;
                    vp.editor_camera.pitch = 0.24;
                }
                {
                    let primary = self.state.primary_viewport_mut();
                    primary.camera_binding = ViewportCameraBinding::DirectorTimeline;
                    primary.show_gizmos = false;
                }

                if let Some(seek_t) = self.config.seek_time_s {
                    self.state.sequence.current_time =
                        seek_t.clamp(0.0, self.state.sequence.duration);
                    self.state.sequence.playing = false;
                    self.seek_time_applied = true;
                } else {
                    self.state.sequence.current_time = 0.0;
                    self.state.sequence.playing = true;
                }

                if self.config.workspace.is_none() && !self.state.standalone_mode {
                    self.state.set_workspace(Workspace::Animate);
                }
                if self.state.standalone_mode {
                    self.state.enter_play_mode();
                    self.apply_effective_play_gamemode(bridge);
                    if let Some(win) = bridge.window() {
                        win.set_title("The Sign in the Dark | MC Rust Studio");
                    }
                }
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.status_message =
                    "The Sign in the Dark (Cave Fall Short) ready — Space to play/pause or scrub the timeline!"
                        .to_owned();
            }
            StudioShowcaseKind::ForestHorror => {
                let orig = IVec3::new(0, 64, 0);
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = false;
                self.state.sidescroller_active = false;
                self.state.dungeons_active = false;
                self.state.cave_fall_active = false;
                self.state.horror_active = true;
                self.horror_stage_applied = false;
                self.pending_block_edits.clear();
                self.state.horror_engine = HorrorEngine::new(orig);

                let blocks = build_pine_hollow_world_blocks(orig);
                if !blocks.is_empty() {
                    let _ = bridge.bulk_edit_blocks_fast(&blocks);
                }

                let _ = bridge.run_command_async("gamerule send_command_feedback false");
                let _ = bridge.run_command_async("gamerule spawn_mobs false");
                let _ = bridge.run_command_async("gamerule spawn_monsters false");
                self.despawn_all_non_player_entities(bridge);
                bridge.set_time_of_day(12_380); // Haunting indigo twilight for Title Screen establishing shot!
                bridge.set_editor_paused(false);

                let start_pos = Vec3::new(0.2, 65.0, 12.8);
                bridge.set_player_pose(start_pos.as_dvec3(), 180.0, -4.0, Some(DVec3::ZERO));
                self.state.world_spawn = start_pos;

                // Adventure-only horror rules: ZERO block breaking/placing, NO hunger/hotbar — health-only custom HUD!
                self.state.engine_overrides.play_gamemode = PlayGamemode::CustomLocked;
                self.state.engine_overrides.hud_mode = HudOverrideMode::CustomOnly;
                self.state.engine_overrides.camera_mode = CameraOverrideMode::VanillaPlayer;
                self.state.engine_overrides.allow_block_breaking = false;
                self.state.engine_overrides.allow_block_placing = false;
                self.state.engine_overrides.allow_vanilla_inventory = false;
                self.state.engine_overrides.allow_vanilla_containers = false;
                self.state.engine_overrides.allow_item_drop = false;
                self.state.engine_overrides.cinematics_fx = true;
                self.state.cinematics.postfx.enabled = true;
                self.state.show_main_menu = false;

                for vp in &mut self.state.viewports {
                    vp.editor_camera.target = Vec3::new(0.0, 70.0, -2.0);
                    vp.editor_camera.distance = 22.0;
                    vp.editor_camera.yaw = 0.25;
                    vp.editor_camera.pitch = 0.18;
                }

                if self.config.workspace.is_none() && !self.state.standalone_mode {
                    self.state.set_workspace(Workspace::Playtest);
                }
                self.state.enter_play_mode();
                self.apply_effective_play_gamemode(bridge);
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                if self.state.standalone_mode
                    && let Some(win) = bridge.window()
                {
                    win.set_title("PINE HOLLOW — Psychological Horror | MC Rust Studio");
                }
                self.state.status_message =
                    "PINE HOLLOW ready — Click BEGIN NIGHT (WASD + Mouse, F/RMB Interact & Carry Boxes, T Flashlight)!"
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
            if self.synced_world_dir.is_some() {
                reload_project_schematics(&mut self.state.schematics, None);
                reload_project_animation_clips(&mut self.state.clip_library, None);
                reload_project_movesets(
                    &mut self.state.moveset_library,
                    &self.global_movesets_dir,
                    None,
                );
            }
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
            reload_project_schematics(&mut self.state.schematics, current_dir.as_deref());
            reload_project_animation_clips(&mut self.state.clip_library, current_dir.as_deref());
            reload_project_movesets(
                &mut self.state.moveset_library,
                &self.global_movesets_dir,
                current_dir.as_deref(),
            );
            self.state.active_mod_overlay = None;
            self.mod_open_container_cell = None;
            self.mod_entity_store = current_dir
                .as_deref()
                .map(|dir| {
                    ModWorldEntityStore::load_from_file(
                        &dir.join("studio").join("mod_block_entities.json"),
                    )
                })
                .unwrap_or_default();
            self.mod_entity_store_dirty = false;
            self.tracked_tv_cells.clear();
            for coord in self.mod_entity_store.televisions.keys() {
                if let Some([x, y, z]) = ModWorldEntityStore::parse_coord_key(coord) {
                    self.tracked_tv_cells.insert([x, y, z]);
                }
            }
            self.tv_scan_done = false;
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
                self.state.dungeons_active = folder_name == Some("minecraft_dungeons");
                self.state.cave_fall_active = folder_name == Some("cave_fall_short");
                self.cave_fall_floor_broken = false;
                self.cave_fall_night_mode = false;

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

    /// Synchronizes procedural background music with the active Studio showcase, `SceneRules.music`, & phase.
    fn sync_audio_music_mode(&mut self) {
        let scene_music = self
            .state
            .scene_registry
            .scene(&self.state.current_scene)
            .and_then(|s| s.rules.music.as_deref())
            .map(str::to_ascii_lowercase);
        let desired = if self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
            MusicMode::Off
        } else if let Some(ref m) = scene_music {
            if m.contains("off") || m.contains("none") || m.contains("silent") {
                MusicMode::Off
            } else if m.contains("fish") || m.contains("river") || m.contains("cozy") {
                MusicMode::RiverFishing
            } else if m.contains("doom") || m.contains("metal") || m.contains("boss") {
                MusicMode::DoomMetal
            } else if m.contains("surfer") || m.contains("arcade") || m.contains("2d") {
                MusicMode::SurferArcade
            } else {
                MusicMode::NarrativeAmbient
            }
        } else if self.state.horror_active {
            match self.state.horror_engine.phase {
                HorrorPhase::Ending => MusicMode::Off,
                _ => MusicMode::HorrorAmbient,
            }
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
        } else if self.state.dungeons_active {
            match self.state.dungeons_engine.phase {
                DungeonsPhase::Playing => {
                    if self.state.dungeons_engine.boss_engaged
                        && !self.state.dungeons_engine.boss_defeated
                    {
                        MusicMode::DoomMetal
                    } else {
                        MusicMode::NarrativeAmbient
                    }
                }
                DungeonsPhase::InventoryOpen
                | DungeonsPhase::CampShop { .. }
                | DungeonsPhase::ControlsModal => MusicMode::NarrativeAmbient,
                DungeonsPhase::TitleMenu
                | DungeonsPhase::HeroSelect
                | DungeonsPhase::Victory
                | DungeonsPhase::Defeat => {
                    MusicMode::Off
                }
            }
        } else {
            MusicMode::NarrativeAmbient
        };

        if desired != self.current_music_mode {
            self.current_music_mode = desired;
            self.audio.set_music(desired);
        }
    }

    /// Populates `StudioState.mc_sound_catalog` from Horizon's live local `SoundRegistry`.
    fn refresh_mc_sound_catalog(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        self.state.mc_sounds_prepared = bridge.has_prepared_sounds();
        self.state.mc_sound_catalog = bridge
            .list_sound_events()
            .into_iter()
            .map(|e| McSoundCatalogEntry {
                id: e.id,
                category: e.category,
                subtitle: e.subtitle,
                variants: e.variants,
                stream: e.stream,
                attenuation_distance: e.attenuation_distance,
            })
            .collect();
    }

    fn imported_mods_root(&self) -> PathBuf {
        self.config.project_root.join(".local").join("imported-mods")
    }

    fn jar_store_dir(&self) -> PathBuf {
        self.config
            .project_root
            .join(".local")
            .join("horizon-home")
            .join("jars")
    }

    /// Synchronizes `state.imported_mods` from `.local/imported-mods/registry.json` and loads
    /// (or auto-synthesizes) each enabled mod's Tier-2A `.behaviors.json` pack.
    fn refresh_imported_mods_state(&mut self) {
        let imported_root = self.imported_mods_root();
        let reg = load_imported_mods_registry(&imported_root);
        let mut packs = Vec::new();
        for m in &reg.mods {
            if m.enabled {
                packs.push(load_or_synthesize_mod_behaviors(&imported_root, m));
            }
        }
        self.mod_behaviors = packs;
        self.mod_subsystem_plans = load_or_analyze_all_mod_subsystems(&imported_root);
        self.sync_mod_subsystems_to_ui();
        self.state.imported_mods = reg
            .mods
            .into_iter()
            .map(|m| ImportedModSummary {
                mod_id: m.mod_id,
                name: m.name,
                version: m.version,
                license: m.license,
                loader: m.loader.label().to_owned(),
                enabled: m.enabled,
                blocks_registered: m.blocks_registered,
                total_block_states: m.total_block_states,
                standalone_items: m.standalone_items,
                sounds: m.sounds,
                textures: m.textures,
                java_classes: m.java_classes,
                dev_mod_dir: m.dev_mod_dir,
            })
            .collect();
    }

    fn import_java_mod_inner(&mut self, jar_path: &Path) -> Result<JavaModImportReport, String> {
        let imported_root = self.imported_mods_root();
        let jar_store = self.jar_store_dir();
        let report = import_java_mod_jar(jar_path, &imported_root, &jar_store)?;
        self.refresh_imported_mods_state();
        let summary = report.summary_line();
        self.state.java_mod_import_status = Some(format!(
            "Staged '{}' ({} blocks, {} sounds) — restart Studio to mount in Horizon",
            report.name, report.blocks_registered, report.asset_census.sounds
        ));
        self.state.status_message = summary.clone();
        self.state.push_event_log(format!("[java-mod] {summary}"));
        Ok(report)
    }

    fn handle_import_java_mod(&mut self, jar_path: &Path) {
        if let Err(err) = self.import_java_mod_inner(jar_path) {
            self.state.java_mod_import_status = Some(format!("Import failed: {err}"));
            self.state.status_message = format!("Java mod import failed: {err}");
            self.state
                .push_event_log(format!("[java-mod] ERROR: {err}"));
        }
    }

    /// Resolves a creator custom audio path relative to either the active world project directory
    /// (supporting portable Standalone bundles with `studio/audio/<file>`) or the current workspace.
    fn resolve_custom_audio_path(raw: &str, bridge: &StudioGameBridge<'_, '_>) -> PathBuf {
        let p = PathBuf::from(raw.trim());
        if p.is_absolute() || p.is_file() {
            return p;
        }
        if let Some(world_dir) = bridge.active_world_dir() {
            let candidate = world_dir.join(&p);
            if candidate.is_file() {
                return candidate;
            }
        }
        p
    }

    /// Ensures `source` is cached (or queued asynchronously) in `self.audio_cache` and returns its
    /// decoded PCM if ready. When a `MinecraftEvent` is requested before the user imports local
    /// legal Minecraft sounds, transparently falls back to `fallback_sfx` if supplied.
    fn ensure_source_cached(
        &mut self,
        source: &AudioSource,
        fallback_sfx: Option<&str>,
        bridge: &StudioGameBridge<'_, '_>,
    ) -> Option<Arc<DecodedClip>> {
        let key = source.cache_key();
        match source {
            AudioSource::CustomFile { path } => {
                let trimmed = path.trim();
                if trimmed.is_empty() {
                    return None;
                }
                let resolved = Self::resolve_custom_audio_path(trimmed, bridge);
                self.audio_cache.ensure_file(&key, &resolved);
                self.audio_cache.get_ready(&key)
            }
            AudioSource::MinecraftEvent {
                event_id,
                variant_seed,
            } => {
                if let Some(clip) = self.audio_cache.get_ready(&key) {
                    return Some(clip);
                }
                if self.audio_cache.ui_state_for(&key).is_none() {
                    if let Some((bytes, rel)) =
                        bridge.resolve_mc_sound_ogg_bytes(event_id, *variant_seed)
                    {
                        self.audio_cache.ensure_memory_ogg(&key, bytes, rel);
                    } else {
                        let msg = if self.state.mc_sounds_prepared {
                            format!("Event `{event_id}` not found in local prepared sounds")
                        } else {
                            "Local MC sounds not imported yet".to_owned()
                        };
                        self.audio_cache.mark_failed_if_absent(&key, msg);
                    }
                }
                if let Some(clip) = self.audio_cache.get_ready(&key) {
                    return Some(clip);
                }
                if let Some(fb) = fallback_sfx {
                    let fb_key = format!("sfx:{}", fb.trim().to_ascii_lowercase());
                    let sr = self.audio.sample_rate();
                    return self.audio_cache.ensure_studio_sfx(&fb_key, fb, sr);
                }
                None
            }
            AudioSource::StudioSfx { key: sfx_key } => {
                let sr = self.audio.sample_rate();
                self.audio_cache.ensure_studio_sfx(&key, sfx_key, sr)
            }
        }
    }

    /// Plays any modular [`AudioSource`] immediately (or queues it to play as soon as async decode completes).
    fn play_audio_source_now(
        &mut self,
        source: &AudioSource,
        fallback_sfx: Option<&str>,
        volume: f32,
        pitch: f32,
        tag: u64,
        bridge: &StudioGameBridge<'_, '_>,
    ) {
        if let Some(clip) = self.ensure_source_cached(source, fallback_sfx, bridge) {
            let (gain_l, gain_r) = stereo_gains(volume, 0.0);
            let dur = clip.duration_s;
            self.audio.play_decoded(DecodedPlaySpec {
                clip,
                tag,
                start_offset_s: 0.0,
                trim_in_s: 0.0,
                trim_end_s: dur,
                fade_in_s: 0.0,
                fade_out_s: 0.0,
                gain_l,
                gain_r,
                pitch,
                looping: false,
            });
            if tag == AUDIO_TAG_PREVIEW {
                self.pending_audio_preview = None;
            }
        } else if tag == AUDIO_TAG_PREVIEW {
            self.pending_audio_preview = Some((
                source.clone(),
                fallback_sfx.map(str::to_owned),
                volume,
                pitch,
            ));
        }
    }

    /// Unified modular sound cue router replacing the legacy lossy substring matcher.
    ///
    /// Priority:
    /// 1. Project `sequence.audio_overrides` (`CustomFile` / `MinecraftEvent` / `StudioSfx`)
    /// 2. Direct creator custom audio file path (if `sound` points to a `.wav`/`.ogg`/`.mp3`/`.flac` on disk)
    /// 3. Direct local legal Minecraft sound event (when `sound` looks like `minecraft:*` / `a.b.c`
    ///    and Horizon's `SoundRegistry` has prepared sounds — zero server lag & zero double-play!)
    /// 4. Full 37-variant `StudioSfx::by_key` procedural fallback
    fn play_logical_sound_cue(
        &mut self,
        sound: &str,
        volume: f32,
        bridge: &mut StudioGameBridge<'_, '_>,
    ) {
        self.play_logical_sound_cue_pitched(sound, volume, 1.0, None, bridge);
    }

    fn play_logical_sound_cue_pitched(
        &mut self,
        sound: &str,
        volume: f32,
        pitch: f32,
        spatial_pos: Option<[f32; 3]>,
        bridge: &mut StudioGameBridge<'_, '_>,
    ) {
        let gain = volume.clamp(0.05, 2.0);
        let pitch = pitch.clamp(0.25, 2.5);
        let trimmed = sound.trim();
        let lower = trimmed.to_ascii_lowercase();

        // 1. Check project override map (exact key or normalized lowercase key)
        if let Some(ov) = self
            .state
            .sequence
            .audio_overrides
            .get(trimmed)
            .or_else(|| self.state.sequence.audio_overrides.get(&lower))
            .cloned()
        {
            self.play_audio_source_now(&ov, Some(trimmed), gain, pitch, AUDIO_TAG_ONESHOT, bridge);
            return;
        }

        // 2. Direct custom file path (.wav / .ogg / .mp3 / .flac)
        if lower.ends_with(".wav")
            || lower.ends_with(".ogg")
            || lower.ends_with(".mp3")
            || lower.ends_with(".flac")
        {
            let src = AudioSource::CustomFile {
                path: trimmed.to_owned(),
            };
            self.play_audio_source_now(&src, None, gain, pitch, AUDIO_TAG_ONESHOT, bridge);
            return;
        }

        // 3. Legal Minecraft sound event directly via Horizon's native Rust audio engine
        if (trimmed.contains(':') || trimmed.contains('.')) && self.state.mc_sounds_prepared {
            let normalized = AudioSource::normalize_mc_id(trimmed);
            if self.state.mc_sound_catalog.iter().any(|e| e.id == normalized) {
                let pos64 = spatial_pos.map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
                bridge.play_mc_sound(&normalized, pos64, gain, pitch);
                return;
            }
        }

        // 4. Full 37-variant StudioSfx lookup (with friendly aliases)
        let sfx = StudioSfx::by_key(trimmed).unwrap_or(StudioSfx::UiClick);
        if (pitch - 1.0).abs() > 0.01 {
            let src = AudioSource::StudioSfx {
                key: sfx.key().to_owned(),
            };
            self.play_audio_source_now(&src, None, gain, pitch, AUDIO_TAG_ONESHOT, bridge);
        } else {
            self.audio.play_with_gain(sfx, gain);
        }
    }

    /// Synchronously decodes an [`AudioSource`] (used only during offline MP4 mixdown export so
    /// every timeline clip & cue renders deterministically even if never played yet).
    fn decode_source_sync_for_export(
        &mut self,
        source: &AudioSource,
        fallback_sfx: Option<&str>,
        bridge: &StudioGameBridge<'_, '_>,
    ) -> Option<Arc<DecodedClip>> {
        let key = source.cache_key();
        if let Some(ready) = self.audio_cache.get_ready(&key) {
            return Some(ready);
        }
        match source {
            AudioSource::CustomFile { path } => {
                let resolved = Self::resolve_custom_audio_path(path, bridge);
                let bytes = std::fs::read(&resolved).ok()?;
                let ext = resolved
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                decode_audio_bytes(bytes, ext.as_deref(), resolved.display().to_string())
                    .ok()
                    .map(Arc::new)
            }
            AudioSource::MinecraftEvent {
                event_id,
                variant_seed,
            } => {
                if let Some((bytes, rel)) =
                    bridge.resolve_mc_sound_ogg_bytes(event_id, *variant_seed)
                    && let Ok(clip) = decode_audio_bytes(bytes, Some("ogg"), rel)
                {
                    return Some(Arc::new(clip));
                }
                if let Some(fb) = fallback_sfx
                    && let Some(sfx) = StudioSfx::by_key(fb)
                {
                    let samples = render_sfx_stereo(sfx, MIXDOWN_SAMPLE_RATE);
                    let duration_s = samples.len() as f64 / f64::from(MIXDOWN_SAMPLE_RATE);
                    return Some(Arc::new(DecodedClip {
                        samples,
                        sample_rate: MIXDOWN_SAMPLE_RATE,
                        channels: 2,
                        duration_s,
                        peaks: Vec::new(),
                    }));
                }
                None
            }
            AudioSource::StudioSfx { key: sfx_key } => {
                let sfx = StudioSfx::by_key(sfx_key)?;
                let samples = render_sfx_stereo(sfx, MIXDOWN_SAMPLE_RATE);
                let duration_s = samples.len() as f64 / f64::from(MIXDOWN_SAMPLE_RATE);
                Some(Arc::new(DecodedClip {
                    samples,
                    sample_rate: MIXDOWN_SAMPLE_RATE,
                    channels: 2,
                    duration_s,
                    peaks: Vec::new(),
                }))
            }
        }
    }

    /// Collects all audible timeline audio clips AND `SequencerEventKind::PlaySfx` cues inside
    /// `[start_s..end_s]` for deterministic 48 kHz offline MP4 mixdown.
    fn collect_offline_mixdown_clips(
        &mut self,
        start_s: f64,
        end_s: f64,
        bridge: &StudioGameBridge<'_, '_>,
    ) -> Vec<OfflineAudioClip> {
        self.state.sequence.ensure_audio_tracks_and_ids();
        let time_scale = self.state.sequence.time_scale.clamp(0.1, 4.0) as f32;
        let clips_snap = self.state.sequence.audio_clips.clone();
        let mut out = Vec::new();

        for clip in &clips_snap {
            if clip.muted || !self.state.sequence.is_audio_track_audible(clip.track_id) {
                continue;
            }
            let src = clip.effective_source();
            let Some(decoded) =
                self.decode_source_sync_for_export(&src, clip.fallback_sfx.as_deref(), bridge)
            else {
                continue;
            };
            let (track_vol, track_pan) = self
                .state
                .sequence
                .audio_track_by_id(clip.track_id)
                .map_or((1.0, 0.0), |t| (t.volume, t.pan));
            let pitch = (clip.pitch
                * if clip.follow_time_scale {
                    time_scale
                } else {
                    1.0
                })
            .clamp(0.1, 4.0);
            out.push(OfflineAudioClip {
                clip: decoded,
                start_time_s: clip.start_time,
                trim_in_s: clip.trim_in,
                trim_out_s: clip.trim_out,
                fade_in_s: clip.fade_in_s,
                fade_out_s: clip.fade_out_s,
                volume: (clip.volume * track_vol).clamp(0.0, 2.5),
                pitch,
                pan: (clip.pan + track_pan).clamp(-1.0, 1.0),
                looping: clip.looping,
                explicit_duration_s: clip.duration,
                spatial_pos: clip.spatial_pos,
                attach_actor: clip.attach_actor.clone(),
                attenuation_radius: clip.attenuation_radius,
            });
        }

        // Also include point SequencerEventKind::PlaySfx cues inside [start_s..end_s]
        let seq_events: Vec<(f64, String, f32)> = self
            .state
            .sequencer
            .events
            .iter()
            .filter(|ev| ev.time >= start_s && ev.time <= end_s)
            .filter_map(|ev| match &ev.kind {
                SequencerEventKind::PlaySfx { sound, volume } => {
                    Some((ev.time, sound.clone(), *volume))
                }
                _ => None,
            })
            .collect();
        for (ev_time, sound, volume) in seq_events {
            let trimmed = sound.trim();
            let lower = trimmed.to_ascii_lowercase();
            let resolved_source = self
                .state
                .sequence
                .audio_overrides
                .get(trimmed)
                .or_else(|| self.state.sequence.audio_overrides.get(&lower))
                .cloned()
                .unwrap_or_else(|| {
                    if lower.ends_with(".wav")
                        || lower.ends_with(".ogg")
                        || lower.ends_with(".mp3")
                        || lower.ends_with(".flac")
                    {
                        AudioSource::CustomFile {
                            path: trimmed.to_owned(),
                        }
                    } else if trimmed.contains(':') || trimmed.contains('.') {
                        AudioSource::MinecraftEvent {
                            event_id: AudioSource::normalize_mc_id(trimmed),
                            variant_seed: 1,
                        }
                    } else {
                        AudioSource::StudioSfx {
                            key: trimmed.to_owned(),
                        }
                    }
                });
            if let Some(decoded) =
                self.decode_source_sync_for_export(&resolved_source, Some(trimmed), bridge)
            {
                out.push(OfflineAudioClip {
                    clip: decoded,
                    start_time_s: ev_time,
                    trim_in_s: 0.0,
                    trim_out_s: 0.0,
                    fade_in_s: 0.0,
                    fade_out_s: 0.0,
                    volume: volume.clamp(0.0, 2.0),
                    pitch: 1.0,
                    pan: 0.0,
                    looping: false,
                    explicit_duration_s: None,
                    spatial_pos: None,
                    attach_actor: None,
                    attenuation_radius: 16.0,
                });
            }
        }

        out
    }

    /// Computes effective stereo `(gain_l, gain_r)` for a timeline clip, combining track/clip gain,
    /// pan, and optional 3D spatial distance rolloff + listener stereo panning.
    fn compute_timeline_clip_gains(&self, clip: &AudioTrackClip, track_volume: f32, track_pan: f32) -> (f32, f32) {
        let mut gain = (clip.volume * track_volume).clamp(0.0, 2.5);
        let mut pan = (clip.pan + track_pan).clamp(-1.0, 1.0);

        // Optional 3D positional audio attenuation & panning relative to the active viewport camera.
        let world_pos = if let Some(actor_name) = &clip.attach_actor {
            self.state
                .sequence
                .actors
                .iter()
                .find(|a| a.name == *actor_name)
                .map(|a| a.root_position.sample(self.state.sequence.current_time, Vec3::ZERO))
                .or_else(|| clip.spatial_pos.map(Vec3::from))
        } else {
            clip.spatial_pos.map(Vec3::from)
        };

        if let Some(src_pos) = world_pos {
            let cam_pose = if self.state.primary_viewport().camera_binding
                == ViewportCameraBinding::DirectorTimeline
            {
                self.state.sequence.camera.sample(self.state.sequence.current_time)
            } else {
                let cam = self.state.active_camera();
                CameraPose {
                    position: cam.eye_position(),
                    target: cam.target,
                    fov_degrees: cam.fov_degrees,
                    roll_degrees: 0.0,
                }
            };
            let forward = (cam_pose.target - cam_pose.position).normalize_or(Vec3::NEG_Z);
            let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
            let to_src = src_pos - cam_pose.position;
            let dist = to_src.length();
            let max_dist = clip.attenuation_radius.max(1.0);
            let atten = (1.0 - (dist / max_dist)).clamp(0.0, 1.0);
            gain *= atten * atten;
            if dist > 0.01 {
                let spatial_pan = (to_src / dist).dot(right).clamp(-1.0, 1.0);
                pan = (pan + spatial_pan).clamp(-1.0, 1.0);
            }
        }

        stereo_gains(gain, pan)
    }

    /// Non-blockingly polls background native OS Import/Export schematic file picker dialogs.
    fn poll_schematic_file_pickers(&mut self) {
        let import_evt = self
            .schematic_import_picker_rx
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv);
        match import_evt {
            Some(Ok(path_opt)) => {
                self.schematic_import_picker_rx = None;
                if let Some(path) = path_opt {
                    match Schematic::import_from_path(&path) {
                        Ok(schem) => {
                            let name = schem.name.clone();
                            let [sx, sy, sz] = schem.size;
                            let blocks = schem.block_count();
                            let idx = self
                                .state
                                .schematics
                                .add_or_replace_with_scope(schem, SchematicScope::Global);
                            let save_note = if let Some(saved) = self.state.schematics.items.get(idx)
                            {
                                match SchematicLibrary::save_schematic_to_dir(
                                    saved,
                                    &self.global_schematics_dir,
                                ) {
                                    Ok(dest) => format!(" · saved copy to {}", dest.display()),
                                    Err(err) => format!(" · save warning: {err}"),
                                }
                            } else {
                                String::new()
                            };
                            self.audio.play(StudioSfx::TriggerChime);
                            self.state.status_message = format!(
                                "Imported schematic '{name}' ({sx}×{sy}×{sz}, {blocks} blocks){save_note}"
                            );
                        }
                        Err(err) => {
                            self.state.status_message = format!(
                                "Failed to import schematic {}: {err}",
                                path.display()
                            );
                        }
                    }
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.schematic_import_picker_rx = None;
            }
            _ => {}
        }

        let export_evt = self
            .schematic_export_picker_rx
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv);
        match export_evt {
            Some(Ok((schematic_index, path_opt))) => {
                self.schematic_export_picker_rx = None;
                if let Some(path) = path_opt {
                    if let Some(schem) = self.state.schematics.items.get(schematic_index) {
                        match schem.export_to_path(&path) {
                            Ok(()) => {
                                self.audio.play(StudioSfx::TriggerChime);
                                self.state.status_message = format!(
                                    "Exported schematic '{}' to {}",
                                    schem.name,
                                    path.display()
                                );
                            }
                            Err(err) => {
                                self.state.status_message = format!(
                                    "Failed to export schematic '{}': {err}",
                                    schem.name
                                );
                            }
                        }
                    } else {
                        self.state.status_message =
                            "Export cancelled: schematic is no longer in library".to_owned();
                    }
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.schematic_export_picker_rx = None;
            }
            _ => {}
        }
    }

    /// Non-blockingly polls the background native OS Import Animation Clip / Blockbench `.bbmodel` picker.
    fn poll_anim_clip_import_picker(&mut self) {
        let import_evt = self
            .anim_clip_import_picker_rx
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv);
        match import_evt {
            Some(Ok(path_opt)) => {
                self.anim_clip_import_picker_rx = None;
                if let Some(path) = path_opt {
                    match AnimationClip::import_from_path(&path) {
                        Ok(clips) if !clips.is_empty() => {
                            let count = clips.len();
                            let first_id = clips[0].id.clone();
                            let first_name = clips[0].name.clone();
                            let mut saved_count = 0usize;
                            let mut last_warn: Option<String> = None;
                            for clip in clips {
                                match AnimationClipLibrary::save_clip_to_dir(
                                    &clip,
                                    &self.global_animations_dir,
                                ) {
                                    Ok(_) => saved_count += 1,
                                    Err(err) => last_warn = Some(err),
                                }
                                self.state
                                    .clip_library
                                    .add_or_replace_with_scope(clip, ClipScope::Global);
                            }
                            self.state.anim_stage.selected_clip_id = first_id;
                            self.state.anim_stage.clip_time_s = 0.0;
                            self.state.anim_stage.playing = false;
                            self.state.anim_stage.selected_window_id = None;
                            self.state.anim_stage.selected_notify_id = None;
                            self.state.anim_stage.needs_render = true;
                            let warn_suffix = last_warn
                                .map(|w| format!(" · save warning: {w}"))
                                .unwrap_or_default();
                            let summary = if count == 1 {
                                format!(
                                    "Imported animation clip '{first_name}' ({saved_count} saved to Global){warn_suffix}"
                                )
                            } else {
                                format!(
                                    "Imported {count} animation clips starting with '{first_name}' ({saved_count} saved to Global){warn_suffix}"
                                )
                            };
                            self.audio.play(StudioSfx::TriggerChime);
                            self.state.anim_stage.bbmodel_import_status = Some(summary.clone());
                            self.state.status_message = summary;
                        }
                        Ok(_) => {
                            let msg = format!(
                                "No animation clips found in {}",
                                path.display()
                            );
                            self.state.anim_stage.bbmodel_import_status = Some(msg.clone());
                            self.state.status_message = msg;
                        }
                        Err(err) => {
                            let msg = format!(
                                "Failed to import animation clip {}: {err}",
                                path.display()
                            );
                            self.state.anim_stage.bbmodel_import_status = Some(msg.clone());
                            self.state.status_message = msg;
                        }
                    }
                }
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.anim_clip_import_picker_rx = None;
            }
            _ => {}
        }
    }

    /// Runs every frame to:
    /// 1. Poll background legal Minecraft sound import & hot-reload Horizon's `SoundRegistry`.
    /// 2. Poll native OS file picker results for clip/override audio selection.
    /// 3. Decode timeline clips + overrides off-thread and push waveform envelopes to `StudioState`.
    /// 4. Drive sample-accurate multi-track timeline audio playback (sync, seek, loop, slow-mo, Mute/Solo, 3D).
    fn sync_audio_timeline_and_assets(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        // 1. Poll legal local Minecraft sound importer
        if let Some(ok) = self.mc_sound_importer.poll() {
            self.state.mc_sound_prepare_busy = false;
            self.state.mc_sound_prepare_status = self.mc_sound_importer.status.clone();
            if ok {
                bridge.reload_audio();
                self.audio_cache.invalidate_minecraft_entries();
                self.state
                    .audio_decode_states
                    .retain(|k, _| !k.starts_with("mc:"));
                self.refresh_mc_sound_catalog(bridge);
                if let Some(msg) = &self.state.mc_sound_prepare_status {
                    self.state.status_message = msg.clone();
                }
            }
        } else if self.mc_sound_importer.busy {
            self.state.mc_sound_prepare_busy = true;
            self.state.mc_sound_prepare_status = self.mc_sound_importer.status.clone();
        }

        // 2. Poll native OS file picker
        let picked_result = self
            .audio_file_picker_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some((target, picked_opt)) = picked_result {
            self.audio_file_picker_rx = None;
            if let Some(path) = picked_opt {
                let path_str = path.display().to_string();
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Audio Clip")
                    .to_owned();
                let source = AudioSource::CustomFile {
                    path: path_str.clone(),
                };
                match target {
                    AudioFilePickTarget::Clip {
                        clip_id: Some(cid), ..
                    } => {
                        self.state.begin_doc_edit("Replace Audio Clip File");
                        if let Some(clip) = self.state.sequence.audio_clip_by_id_mut(cid) {
                            clip.set_source(source);
                            clip.duration = None;
                            clip.trim_in = 0.0;
                            clip.trim_out = 0.0;
                            clip.name = name.clone();
                        }
                        self.state.commit_doc_edit();
                        self.state.status_message = format!("Replaced audio clip with '{name}'");
                    }
                    AudioFilePickTarget::Clip {
                        clip_id: None,
                        track_id,
                        start_time,
                    } => {
                        self.state.sequence.ensure_audio_tracks_and_ids();
                        let tid = track_id.unwrap_or_else(|| {
                            self.state
                                .sequence
                                .audio_tracks
                                .first()
                                .map_or(1, |t| t.id)
                        });
                        self.state.begin_doc_edit("Import Audio Clip");
                        let clip = AudioTrackClip::new_custom(0, tid, name.clone(), path_str, start_time);
                        let new_id = self.state.sequence.add_audio_clip(clip);
                        self.state.set_single_selection(Selection::AudioClip(new_id));
                        self.state.commit_doc_edit();
                        self.state.status_message =
                            format!("Imported '{name}' on track #{tid} @ {start_time:.2}s");
                    }
                    AudioFilePickTarget::Override { cue_key } => {
                        self.state.begin_doc_edit("Override SFX with Custom File");
                        self.state
                            .sequence
                            .audio_overrides
                            .insert(cue_key.clone(), source);
                        self.state.commit_doc_edit();
                        self.state.status_message = format!("Overrode `{cue_key}` with '{name}'");
                    }
                }
            }
        }

        // 2b. Poll native Java Mod (.jar) & custom in-game font OS file pickers
        let picked_jar = self
            .jar_file_picker_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(jar_opt) = picked_jar {
            self.jar_file_picker_rx = None;
            if let Some(jar_path) = jar_opt {
                self.handle_import_java_mod(&jar_path);
            }
        }
        let picked_font = self
            .font_file_picker_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some(font_opt) = picked_font {
            self.font_file_picker_rx = None;
            if let Some(font_path) = font_opt {
                self.apply_custom_in_game_font_file(&font_path);
            }
        }
        self.poll_schematic_file_pickers();
        self.poll_anim_clip_import_picker();

        // 3. Drain background audio decodes & ensure every clip/override is decoded with waveform peaks
        let _ = self.audio_cache.poll_completed();
        self.state.sequence.ensure_audio_tracks_and_ids();

        let clips_snapshot: Vec<AudioTrackClip> = self.state.sequence.audio_clips.clone();
        for clip in &clips_snapshot {
            let src = clip.effective_source();
            let key = src.cache_key();
            let _ = self.ensure_source_cached(&src, clip.fallback_sfx.as_deref(), bridge);
            // Push waveform state to UI: prefer primary source waveform; if MC sounds aren't
            // imported yet and a fallback synth is ready, display the fallback waveform too!
            if let Some(ui_st) = self.audio_cache.ui_state_for(&key) {
                let effective_ui_state = match ui_st {
                    AudioDecodeState::Failed(ref _reason) => {
                        if let Some(fb) = &clip.fallback_sfx {
                            let fb_key = format!("sfx:{}", fb.trim().to_ascii_lowercase());
                            self.audio_cache
                                .ui_state_for(&fb_key)
                                .unwrap_or(ui_st)
                        } else {
                            ui_st
                        }
                    }
                    other => other,
                };
                self.state.audio_decode_states.insert(key, effective_ui_state);
            }
        }
        let overrides_snapshot: Vec<AudioSource> =
            self.state.sequence.audio_overrides.values().cloned().collect();
        for src in &overrides_snapshot {
            let key = src.cache_key();
            let _ = self.ensure_source_cached(src, None, bridge);
            if let Some(ui_st) = self.audio_cache.ui_state_for(&key) {
                self.state.audio_decode_states.insert(key, ui_st);
            }
        }

        // Complete deferred Browser/Inspector preview once async decode finishes
        if let Some((src, fb, vol, pitch)) = self.pending_audio_preview.clone() {
            if self.ensure_source_cached(&src, fb.as_deref(), bridge).is_some() {
                self.play_audio_source_now(&src, fb.as_deref(), vol, pitch, AUDIO_TAG_PREVIEW, bridge);
            } else if matches!(
                self.audio_cache.ui_state_for(&src.cache_key()),
                Some(AudioDecodeState::Failed(_))
            ) {
                self.pending_audio_preview = None;
            }
        }

        // 4. Sample-accurate Timeline Multi-Track Transport Sync
        let playing = self.state.sequence.playing && self.export_job.is_none();
        let cur_t = self.state.sequence.current_time;
        if !playing {
            if self.was_audio_timeline_playing || !self.active_timeline_audio_clips.is_empty() {
                self.audio.stop_all_timeline();
                self.active_timeline_audio_clips.clear();
                self.was_audio_timeline_playing = false;
            }
            self.last_audio_timeline_time = cur_t;
            return;
        }

        // Detect seek or loop wrap -> stop active clips so they restart at the exact new offset
        let jumped = !self.was_audio_timeline_playing
            || cur_t + 0.001 < self.last_audio_timeline_time
            || (cur_t - self.last_audio_timeline_time).abs() > 0.30;
        if jumped {
            self.audio.stop_all_timeline();
            self.active_timeline_audio_clips.clear();
        }
        self.was_audio_timeline_playing = true;
        self.last_audio_timeline_time = cur_t;

        let mut should_be_active = BTreeSet::new();
        let time_scale = self.state.sequence.time_scale.clamp(0.1, 4.0) as f32;

        for clip in &clips_snapshot {
            let audible = self.state.sequence.is_audio_track_audible(clip.track_id) && !clip.muted;
            if !audible {
                continue;
            }
            let src = clip.effective_source();
            let Some(decoded) =
                self.ensure_source_cached(&src, clip.fallback_sfx.as_deref(), bridge)
            else {
                continue;
            };
            let eff_dur = clip.effective_duration(Some(decoded.duration_s));
            let clip_end = clip.start_time + eff_dur;
            if cur_t < clip.start_time || cur_t >= clip_end {
                continue;
            }
            should_be_active.insert(clip.id);
            let (track_vol, track_pan) = self
                .state
                .sequence
                .audio_track_by_id(clip.track_id)
                .map_or((1.0, 0.0), |t| (t.volume, t.pan));
            let (gain_l, gain_r) = self.compute_timeline_clip_gains(clip, track_vol, track_pan);
            let eff_pitch = (clip.pitch
                * if clip.follow_time_scale {
                    time_scale
                } else {
                    1.0
                })
            .clamp(0.1, 4.0);
            let tag = AUDIO_TAG_TIMELINE_BASE + clip.id;

            if !self.active_timeline_audio_clips.contains(&clip.id) {
                let offset_s = ((cur_t - clip.start_time) * f64::from(clip.pitch.clamp(0.25, 4.0))).max(0.0);
                let trim_end_s = (decoded.duration_s - clip.trim_out.max(0.0))
                    .clamp(clip.trim_in.max(0.0) + 0.02, decoded.duration_s);
                self.audio.play_decoded(DecodedPlaySpec {
                    clip: decoded,
                    tag,
                    start_offset_s: offset_s,
                    trim_in_s: clip.trim_in.max(0.0),
                    trim_end_s,
                    fade_in_s: clip.fade_in_s,
                    fade_out_s: clip.fade_out_s,
                    gain_l,
                    gain_r,
                    pitch: eff_pitch,
                    looping: clip.looping,
                });
                self.active_timeline_audio_clips.insert(clip.id);
            } else {
                self.audio.update_decoded_tag(tag, gain_l, gain_r, eff_pitch);
            }
        }

        // Stop clips whose playhead exited, were muted, or were deleted
        let to_stop: Vec<u64> = self
            .active_timeline_audio_clips
            .difference(&should_be_active)
            .copied()
            .collect();
        for cid in to_stop {
            self.audio.stop_tag(AUDIO_TAG_TIMELINE_BASE + cid);
            self.active_timeline_audio_clips.remove(&cid);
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
            || self.state.dungeons_active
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

    /// Computes a normalized world look direction from Minecraft yaw/pitch degrees.
    fn mc_look_direction(yaw_deg: f32, pitch_deg: f32) -> DVec3 {
        let yaw = f64::from(yaw_deg).to_radians();
        let pitch = f64::from(pitch_deg).to_radians();
        let cos_p = pitch.cos();
        DVec3::new(-yaw.sin() * cos_p, -pitch.sin(), yaw.cos() * cos_p).normalize_or(DVec3::Z)
    }

    /// Synchronizes Fase 3 subsystem porting plans into `self.state.mod_subsystem_plans`.
    fn sync_mod_subsystems_to_ui(&mut self) {
        self.state.mod_subsystem_plans = self
            .mod_subsystem_plans
            .iter()
            .map(|p| ModSubsystemPlanView {
                mod_id: p.mod_id.clone(),
                name: p.name.clone(),
                version: p.version.clone(),
                loader: p.loader.clone(),
                total_blocks: p.total_blocks,
                total_java_classes: p.total_java_classes,
                total_custom_recipes: p.total_custom_recipes,
                cooking_recipes_count: p.cooking_recipes.len(),
                wasm_project_dir: p.wasm_project_dir.clone(),
                subsystems: p
                    .subsystems
                    .iter()
                    .map(|s| ModSubsystemRowView {
                        kind_id: s.kind.id().to_owned(),
                        title: s.title.clone(),
                        status_label: s.status.label().to_owned(),
                        blocks: s.block_count,
                        block_entities: s.block_entity_classes.len(),
                        screens: s.screen_menu_classes.len(),
                        recipes: s.recipe_count,
                        capabilities: s.runtime_capabilities.clone(),
                    })
                    .collect(),
            })
            .collect();
    }

    fn apply_custom_in_game_font_file(&mut self, path: &Path) {
        let Ok(bytes) = std::fs::read(path) else {
            self.state.status_message = format!("Failed to read font file: {}", path.display());
            return;
        };
        let Some(gpu) = &self.gpu else {
            return;
        };
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            CUSTOM_INGAME_FONT_FAMILY.to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts.families.insert(
            egui::FontFamily::Name(CUSTOM_INGAME_FONT_FAMILY.into()),
            vec![
                CUSTOM_INGAME_FONT_FAMILY.to_owned(),
                "Ubuntu-Light".to_owned(),
            ],
        );
        gpu.egui_ctx.set_fonts(fonts);
        let label = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Custom Font".to_owned());
        self.state.custom_in_game_font_name = Some(label.clone());
        self.state.in_game_font_mode = InGameUiFontMode::CustomTtf;
        self.state.status_message = format!("Loaded custom in-game UI font: {label}");
    }

    fn show_mod_toast(&mut self, msg: impl Into<String>, secs: f32) {
        let text = msg.into();
        self.state.status_message = text.clone();
        self.state.mod_overlay_toast = Some((text, secs.clamp(1.2, 6.0)));
    }

    fn save_mod_entity_store_if_dirty(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        if !self.mod_entity_store_dirty {
            return;
        }
        if let Some(world_dir) = bridge.active_world_dir() {
            let path = world_dir.join("studio").join("mod_block_entities.json");
            let _ = self.mod_entity_store.save_to_file(&path);
        }
        self.mod_entity_store_dirty = false;
    }

    fn set_block_bool_property(state_str: &str, prop: &str, value: bool) -> Option<String> {
        let want = if value { "true" } else { "false" };
        let (base, bracket) = state_str.split_once('[')?;
        let inner = bracket.strip_suffix(']')?;
        let mut found = false;
        let parts: Vec<String> = inner
            .split(',')
            .filter(|p| !p.is_empty())
            .map(|pair| {
                if let Some((k, _)) = pair.split_once('=')
                    && k.trim() == prop
                {
                    found = true;
                    format!("{prop}={want}")
                } else {
                    pair.to_owned()
                }
            })
            .collect();
        if !found {
            return None;
        }
        Some(format!("{base}[{}]", parts.join(",")))
    }

    fn block_bool_property(state_str: &str, prop: &str) -> Option<bool> {
        let (_, bracket) = state_str.split_once('[')?;
        let inner = bracket.strip_suffix(']')?;
        for pair in inner.split(',') {
            if let Some((k, v)) = pair.split_once('=')
                && k.trim() == prop
            {
                return match v.trim() {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                };
            }
        }
        None
    }

    fn block_string_property<'a>(state_str: &'a str, prop: &str) -> Option<&'a str> {
        let (_, bracket) = state_str.split_once('[')?;
        let inner = bracket.strip_suffix(']')?;
        for pair in inner.split(',') {
            if let Some((k, v)) = pair.split_once('=')
                && k.trim() == prop
            {
                return Some(v.trim());
            }
        }
        None
    }

    fn scan_nearby_televisions(&mut self, bridge: &StudioGameBridge<'_, '_>, origin: IVec3, radius: i32) {
        let r = radius.clamp(6, 20);
        for dx in -r..=r {
            for dz in -r..=r {
                for dy in -4..=8 {
                    let c = origin + IVec3::new(dx, dy, dz);
                    let st = bridge.get_block_state(c);
                    if !st.starts_with("minecraft:") && st.to_ascii_lowercase().contains("television") {
                        self.tracked_tv_cells.insert([c.x, c.y, c.z]);
                    }
                }
            }
        }
    }

    /// Classifies ONLY blocks that genuinely have a native GUI in Minecraft or the imported mod's
    /// `textures/gui/container/*.png` (never inventing fake popup UIs for direct in-world blocks
    /// like toasters, frying pans, grills, or cutting boards!).
    fn classify_mod_overlay_kind(block_state: &str) -> Option<&'static str> {
        if block_state.starts_with("minecraft:") || block_state.is_empty() {
            return None;
        }
        let bare = block_state.split('[').next().unwrap_or(block_state);
        let path = bare
            .split_once(':')
            .map_or(bare, |(_, p)| p)
            .to_ascii_lowercase();
        if path.contains("electricity_generator") || path.contains("generator") {
            Some("generator")
        } else if path.contains("computer") {
            Some("computer")
        } else if path.contains("stove")
            || path.contains("oven")
            || path.contains("microwave")
            || path.contains("freezer")
        {
            Some("appliance")
        } else if path.contains("fridge")
            || path.contains("drawer")
            || path.contains("cabinet")
            || path.contains("crate")
            || path.contains("cooler")
            || path.contains("mail_box")
            || path.contains("post_box")
        {
            Some("container")
        } else {
            None
        }
    }

    fn is_play_modal_open(&self) -> bool {
        self.state.show_main_menu
            || self.state.standalone_pause_open
            || self.state.command_palette_open
            || self.state.world_hub_open
            || self.state.shortcuts_modal_open
            || self.state.surfer_active
            || self.state.doom_active
            || self.state.fishing_active
            || self.state.sidescroller_active
            || self.state.dungeons_active
            || (self.state.horror_active
                && self.state.horror_engine.phase.uses_cinematic_camera())
            || self.state.has_open_dialogue()
            || self.state.rpg_inventory_open
            || self.state.rpg_active_shop.is_some()
            || self.state.active_mod_overlay.is_some()
            || self.state.mod_subsystems_open
            || self.state.cutscene.locks_input(&self.state.sequencer)
    }

    fn apply_horror_events(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        ev: HorrorStepEvents,
    ) {
        if ev.play_box_pickup {
            self.audio.play(StudioSfx::BoxPickup);
        }
        if ev.play_box_place {
            self.audio.play(StudioSfx::BoxPlace);
        }
        if ev.play_door_creak {
            self.audio.play(StudioSfx::HorrorCreak);
        }
        if ev.play_attic_thud {
            self.audio.play(StudioSfx::HorrorThud);
        }
        if ev.play_heartbeat {
            self.audio.play(StudioSfx::HorrorHeartbeat);
        }
        if ev.play_glitch_burst {
            self.audio.play(StudioSfx::HorrorGlitch);
        }
        if ev.play_jumpscare {
            self.audio.play(StudioSfx::HorrorJumpscare);
        }
        if ev.play_flashlight_click {
            self.audio.play(StudioSfx::FlashlightClick);
        }
        if ev.play_ui_click {
            self.audio.play(StudioSfx::UiClick);
        }
        for (snd, pos, vol, pitch) in ev.mc_sounds {
            bridge.play_mc_sound(&snd, pos, vol, pitch);
        }
        if !ev.block_edits.is_empty() {
            let _ = bridge.bulk_edit_blocks_fast(&ev.block_edits);
        }
        if let Some(ticks) = ev.set_time_of_day {
            bridge.set_time_of_day(ticks);
        }
        if let Some((pos, yaw, pitch)) = ev.teleport_player {
            bridge.set_player_pose(pos.as_dvec3(), yaw, pitch, Some(DVec3::ZERO));
        }
        if ev.request_release_cursor {
            self.play_cursor_captured = false;
            bridge.set_cursor_captured(false);
            bridge.clear_held_inputs();
        } else if ev.request_capture_cursor && !self.state.standalone_pause_open {
            self.play_cursor_captured = true;
            bridge.set_cursor_captured(true);
        }
    }

    fn clear_horror_flashlight_world_lights(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        if self.horror_flashlight_light_cells.is_empty() {
            return;
        }
        let edits: Vec<(IVec3, String)> = self
            .horror_flashlight_light_cells
            .drain(..)
            .filter(|cell| bridge.get_block_state(*cell).starts_with("minecraft:light"))
            .map(|cell| (cell, "minecraft:air".to_owned()))
            .collect();
        if !edits.is_empty() {
            let _ = bridge.bulk_edit_blocks_fast(&edits);
        }
    }

    /// Places up to 3 invisible, zero-collision `minecraft:light[level=15]` blocks along the
    /// live raycasted flashlight sightline (strictly inside verified air cells, restored cleanly
    /// whenever the player moves, turns off `[T]`, or exits Pine Hollow) so the flashlight
    /// illuminates dark stairs, walls, trees & the attic brilliantly in BOTH Iris shader packs
    /// (Complementary/BSL with real shadows!) AND the vanilla Horizon renderer!
    fn sync_horror_flashlight_world_lights(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let active = self.state.horror_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.horror_engine.flashlight_on
            && self.state.horror_engine.phase.is_playable_first_person();
        if !active {
            self.clear_horror_flashlight_world_lights(bridge);
            return;
        }
        let Some((eye, yaw, pitch)) = bridge.player_render_camera().or_else(|| {
            bridge
                .player_pose()
                .map(|(p, y, pt)| (p + DVec3::new(0.0, 1.62, 0.0), y, pt))
        }) else {
            return;
        };
        let dir = Self::mc_look_direction(yaw, pitch);
        let hit = bridge.raycast_world(eye, dir, 22.0);
        let max_d = hit.as_ref().map_or(14.0, |h| h.distance);

        let mut candidates: Vec<(IVec3, u8)> = Vec::with_capacity(3);
        // 1. Immediate near fill in front of player (lights stairs, doorways & feet!)
        let near_d = (max_d - 0.6).clamp(0.8, 2.2);
        let near_p = eye + dir * near_d;
        candidates.push((
            IVec3::new(
                near_p.x.floor() as i32,
                near_p.y.floor() as i32,
                near_p.z.floor() as i32,
            ),
            14,
        ));
        // 2. Mid-beam cone fill
        if max_d > 4.2 {
            let mid_p = eye + dir * (max_d * 0.52).min(7.5);
            candidates.push((
                IVec3::new(
                    mid_p.x.floor() as i32,
                    mid_p.y.floor() as i32,
                    mid_p.z.floor() as i32,
                ),
                15,
            ));
        }
        // 3. Exact aimed surface bounce (right in front of the hit wall/floor/portrait/attic!)
        let tip_cell = if let Some(h) = &hit {
            h.cell + h.normal
        } else {
            let far_p = eye + dir * 10.5;
            IVec3::new(
                far_p.x.floor() as i32,
                far_p.y.floor() as i32,
                far_p.z.floor() as i32,
            )
        };
        candidates.push((tip_cell, 15));

        let mut desired: Vec<(IVec3, u8)> = Vec::with_capacity(3);
        for (cell, lvl) in candidates {
            if desired.iter().any(|(c, _)| *c == cell) {
                continue;
            }
            let cur = bridge.get_block_state(cell);
            if cur == "minecraft:air"
                || cur == "minecraft:cave_air"
                || cur == "minecraft:void_air"
                || cur.starts_with("minecraft:light")
            {
                desired.push((cell, lvl));
            }
        }
        let desired_cells: Vec<IVec3> = desired.iter().map(|(c, _)| *c).collect();
        if desired_cells == self.horror_flashlight_light_cells {
            return;
        }
        let mut edits: Vec<(IVec3, String)> = Vec::new();
        for old in &self.horror_flashlight_light_cells {
            if !desired_cells.contains(old)
                && bridge.get_block_state(*old).starts_with("minecraft:light")
            {
                edits.push((*old, "minecraft:air".to_owned()));
            }
        }
        for (cell, lvl) in desired {
            edits.push((cell, format!("minecraft:light[level={lvl}]")));
        }
        if !edits.is_empty() {
            let _ = bridge.bulk_edit_blocks_fast(&edits);
        }
        self.horror_flashlight_light_cells = desired_cells;
    }

    fn step_horror_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.horror_active || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon {
            self.clear_horror_flashlight_world_lights(bridge);
            return;
        }
        if !self.horror_stage_applied
            && self.in_world_frames >= 12
            && let Some(stage) = self.config.horror_stage.clone()
        {
            self.horror_stage_applied = true;
            let ev = self.state.horror_engine.jump_to_stage(&stage);
            self.apply_horror_events(bridge, ev);
        }
        if let Some((cam_eye, _, _)) = bridge.player_render_camera() {
            self.state
                .horror_engine
                .step_smooth_locomotion(dt, cam_eye.as_vec3());
        }
        let (pos, yaw, pitch) = bridge
            .player_pose()
            .map(|(p, y, pt)| (p.as_vec3(), y, pt))
            .unwrap_or((Vec3::new(0.2, 65.0, 12.8), 180.0, 0.0));
        let ev = self.state.horror_engine.step(dt, pos, yaw, pitch);
        self.apply_horror_events(bridge, ev);
        self.sync_horror_flashlight_world_lights(bridge);

        // Drive live WGSL PostFX continuously from Pine Hollow's horror state!
        let fx = self.state.horror_engine.postfx_frame();
        let pf = &mut self.state.cinematics.postfx;
        pf.enabled = true;
        pf.exposure = fx.exposure;
        pf.contrast = fx.contrast;
        pf.saturation = fx.saturation;
        pf.temperature = fx.temperature;
        pf.vignette = fx.vignette;
        pf.chromatic_aberration = fx.chromatic_aberration;
        pf.film_grain = fx.film_grain;
        pf.glitch_intensity = fx.glitch_intensity;
        pf.vhs_intensity = fx.vhs_intensity;
        pf.static_noise = fx.static_noise;
        pf.radial_blur = fx.radial_blur;
        pf.invert_mix = fx.invert_mix;
        pf.letterbox_aspect = fx.letterbox_aspect;
        pf.fade_black = fx.fade_black;
        pf.flash_white = fx.flash_white;
    }

    fn sync_horizon_game_audio(&self, bridge: &mut StudioGameBridge<'_, '_>) {
        let master = if self.state.audio_muted {
            0.0
        } else {
            self.state.audio_volume.clamp(0.0, 1.0)
        };
        bridge.set_game_audio_volumes(
            master,
            self.state.game_audio_music,
            self.state.game_audio_blocks,
            self.state.game_audio_ambient,
            self.state.game_audio_entities,
        );
    }

    fn is_smart_device_block(block_state: &str) -> bool {
        if block_state.starts_with("minecraft:") || block_state.is_empty() {
            return false;
        }
        let bare = block_state.split('[').next().unwrap_or(block_state);
        let path = bare
            .split_once(':')
            .map_or(bare, |(_, p)| p)
            .to_ascii_lowercase();
        if path.contains("electricity_generator") || path.contains("generator") {
            return false;
        }
        // Match real electrical devices (avoid bare `contains("light")` which matches white-colored
        // `light_bathtub`, `light_toilet`, `light_sink`, `light_kitchen_cabinetry`, etc.!).
        path.contains("lamp")
            || path.contains("ceiling_light")
            || path.contains("light_bulb")
            || path.contains("lightswitch")
            || path.contains("ceiling_fan")
            || path.contains("television")
            || path.contains("computer")
            || path.contains("stove")
            || path.contains("microwave")
            || path.contains("toaster")
            || path.contains("fridge")
            || path.contains("freezer")
            || path.contains("range_hood")
            || path.contains("doorbell")
    }

    fn is_lighting_device_block(block_state: &str) -> bool {
        if block_state.starts_with("minecraft:") || block_state.is_empty() {
            return false;
        }
        let bare = block_state.split('[').next().unwrap_or(block_state);
        let path = bare
            .split_once(':')
            .map_or(bare, |(_, p)| p)
            .to_ascii_lowercase();
        (path.contains("lamp")
            || path.contains("ceiling_light")
            || path.contains("ceiling_fan")
            || path.contains("light_bulb"))
            && !path.contains("lightswitch")
    }

    fn discover_nearby_smart_devices(
        &self,
        bridge: &StudioGameBridge<'_, '_>,
        origin: IVec3,
        radius: i32,
    ) -> Vec<ModSmartDeviceView> {
        let r = radius.clamp(4, 16);
        let mut found = Vec::new();
        for dx in -r..=r {
            for dz in -r..=r {
                for dy in -3..=5 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let c = origin + IVec3::new(dx, dy, dz);
                    let st = bridge.get_block_state(c);
                    if !Self::is_smart_device_block(&st) {
                        continue;
                    }
                    let bare = st.split('[').next().unwrap_or(&st);
                    let is_on = Self::block_bool_property(&st, "powered")
                        .or_else(|| Self::block_bool_property(&st, "lit"))
                        .or_else(|| Self::block_bool_property(&st, "enabled"))
                        .or_else(|| Self::block_bool_property(&st, "open"))
                        .unwrap_or(false);
                    let dist = ((dx * dx + dy * dy + dz * dz) as f32).sqrt();
                    found.push(ModSmartDeviceView {
                        cell: [c.x, c.y, c.z],
                        block_id: bare.to_owned(),
                        label: pretty_resource_name(bare),
                        is_on,
                        distance_m: dist,
                    });
                }
            }
        }
        found.sort_by(|a, b| {
            a.distance_m
                .partial_cmp(&b.distance_m)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        found.truncate(24);
        found
    }

    fn is_cell_powered_by_generator(&self, cell: IVec3) -> bool {
        for (coord, g) in &self.mod_entity_store.generators {
            if !g.active || g.fuel_percent <= 0.0 {
                continue;
            }
            if let Some([gx, gy, gz]) = ModWorldEntityStore::parse_coord_key(coord) {
                let d = (cell - IVec3::new(gx, gy, gz)).abs();
                if d.x <= g.radius_blocks && d.y <= g.radius_blocks && d.z <= g.radius_blocks {
                    return true;
                }
            }
        }
        false
    }

    fn build_appliance_recipes_view(&self, appliance_kind: &str) -> Vec<ModApplianceRecipeView> {
        let mut exact = Vec::new();
        let mut fallback = Vec::new();
        for plan in &self.mod_subsystem_plans {
            for r in &plan.cooking_recipes {
                let first_ing = r
                    .ingredients
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "minecraft:potato".to_owned());
                let view = ModApplianceRecipeView {
                    id: r.id.clone(),
                    appliance_kind: r.appliance_kind.clone(),
                    ingredient_id: first_ing,
                    ingredients_label: r
                        .ingredients
                        .iter()
                        .map(|i| pretty_resource_name(i))
                        .collect::<Vec<_>>()
                        .join(" + "),
                    result_id: r.result.clone(),
                    result_name: pretty_resource_name(&r.result),
                    duration_s: r.interactive_duration_secs(),
                };
                if r.appliance_kind == appliance_kind {
                    exact.push(view);
                } else {
                    fallback.push(view);
                }
            }
        }
        if !exact.is_empty() {
            exact
        } else {
            fallback.truncate(16);
            fallback
        }
    }

    fn build_overlay_view_for_cell(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        cell: IVec3,
        kind: &str,
        block_state: &str,
    ) -> ActiveModOverlay {
        let bare = block_state.split('[').next().unwrap_or(block_state);
        match kind {
            "generator" => {
                let initial_on = Self::block_bool_property(block_state, "powered")
                    .or_else(|| Self::block_bool_property(block_state, "enabled"))
                    .unwrap_or(true);
                let g = self
                    .mod_entity_store
                    .get_or_create_generator(cell.x, cell.y, cell.z, bare, initial_on)
                    .clone();
                self.mod_entity_store_dirty = true;
                let powered_devices =
                    self.discover_nearby_smart_devices(bridge, cell, g.radius_blocks);
                ActiveModOverlay::Generator {
                    cell: [cell.x, cell.y, cell.z],
                    block_id: g.block_id,
                    title: pretty_resource_name(bare),
                    active: g.active,
                    fuel_percent: g.fuel_percent,
                    radius_blocks: g.radius_blocks,
                    powered_devices,
                }
            }
            "appliance" => {
                let app = self
                    .mod_entity_store
                    .get_or_create_appliance(cell.x, cell.y, cell.z, bare)
                    .clone();
                self.mod_entity_store_dirty = true;
                let powered = self.is_cell_powered_by_generator(cell)
                    || Self::block_bool_property(block_state, "powered").unwrap_or(false);
                let recipes = self.build_appliance_recipes_view(&app.appliance_kind);
                let progress_01 = if app.duration_s > 0.01 && app.active_recipe_id.is_some() {
                    (app.elapsed_s / app.duration_s).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let remaining_s = if app.active_recipe_id.is_some() {
                    (app.duration_s - app.elapsed_s).max(0.0)
                } else {
                    0.0
                };
                ActiveModOverlay::Appliance {
                    cell: [cell.x, cell.y, cell.z],
                    block_id: app.block_id,
                    title: pretty_resource_name(bare),
                    appliance_kind: app.appliance_kind,
                    powered,
                    active_ingredient_id: app.active_ingredient_id,
                    active_recipe_label: app.active_recipe_label,
                    progress_01,
                    remaining_s,
                    ready_output: app.ready_output.map(|o| ModOverlayItemView {
                        item_id: o.item_id,
                        display_name: o.display_name,
                        count: o.count,
                    }),
                    recipes,
                }
            }
            "computer" => {
                let devices = self.discover_nearby_smart_devices(bridge, cell, 16);
                let mail_count: usize = self
                    .mod_entity_store
                    .containers
                    .values()
                    .filter(|c| c.block_id.contains("mail_box") || c.block_id.contains("post_box"))
                    .map(|c| c.slots.iter().filter(|s| s.is_some()).count())
                    .sum();
                ActiveModOverlay::Computer {
                    cell: [cell.x, cell.y, cell.z],
                    block_id: bare.to_owned(),
                    title: pretty_resource_name(bare),
                    devices,
                    mail_count,
                }
            }
            _ => {
                let c = self
                    .mod_entity_store
                    .get_or_create_container(cell.x, cell.y, cell.z, bare)
                    .clone();
                self.mod_entity_store_dirty = true;
                ActiveModOverlay::Container {
                    cell: [cell.x, cell.y, cell.z],
                    block_id: c.block_id,
                    title: c.title,
                    slot_count: c.slot_count,
                    slots: c
                        .slots
                        .into_iter()
                        .map(|opt| {
                            opt.map(|s| ModOverlayItemView {
                                item_id: s.item_id,
                                display_name: s.display_name,
                                count: s.count,
                            })
                        })
                        .collect(),
                }
            }
        }
    }

    fn open_mod_overlay_for_cell(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
    ) -> Option<serde_json::Value> {
        let before = bridge.get_block_state(cell);
        let kind = Self::classify_mod_overlay_kind(&before)?;
        let center = [
            f64::from(cell.x) + 0.5,
            f64::from(cell.y) + 0.5,
            f64::from(cell.z) + 0.5,
        ];

        // Open container / stove / microwave / freezer door or turn on computer monitor when opening native GUI!
        let mut after = before.clone();
        if (kind == "container" || kind == "appliance")
            && let Some(opened) = Self::set_block_bool_property(&before, "open", true)
        {
            let _ = bridge.bulk_edit_blocks_fast(&[(cell, opened.clone())]);
            after = opened;
            self.mod_open_container_cell = Some(cell);
        } else if kind == "computer"
            && let Some(on_state) = Self::set_block_bool_property(&before, "powered", true)
        {
            let _ = bridge.bulk_edit_blocks_fast(&[(cell, on_state.clone())]);
            after = on_state;
        } else if kind == "generator" {
            let bare = before.split('[').next().unwrap_or(&before);
            let initial_on = Self::block_bool_property(&before, "powered")
                .or_else(|| Self::block_bool_property(&before, "enabled"))
                .unwrap_or(true);
            let desired_on = {
                let g = self
                    .mod_entity_store
                    .get_or_create_generator(cell.x, cell.y, cell.z, bare, initial_on);
                g.active && g.fuel_percent > 0.5
            };
            if let Some(synced) = Self::set_block_bool_property(&before, "powered", desired_on)
                .or_else(|| Self::set_block_bool_property(&before, "enabled", desired_on))
                && synced != before
            {
                let _ = bridge.bulk_edit_blocks_fast(&[(cell, synced.clone())]);
                after = synced;
            }
        }

        if let Some(rule) = find_interaction_rule(&self.mod_behaviors, &before, false)
            && let Some(snd) = &rule.sound_on
        {
            bridge.play_mc_sound(snd, Some(center), 0.9, 1.0);
        } else if kind == "computer" {
            bridge.play_mc_sound("refurbished_furniture:ui.paddle_ball.retro_click", Some(center), 0.75, 1.0);
        }

        let overlay = self.build_overlay_view_for_cell(bridge, cell, kind, &after);
        self.state.active_mod_overlay = Some(overlay);
        self.play_cursor_captured = false;
        bridge.set_cursor_captured(false);
        bridge.clear_held_inputs();
        self.save_mod_entity_store_if_dirty(bridge);

        Some(serde_json::json!({
            "ok": true,
            "overlay_kind": kind,
            "cell": [cell.x, cell.y, cell.z],
            "before": before,
            "after": after,
        }))
    }

    fn close_active_mod_overlay(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        self.state.active_mod_overlay = None;
        if let Some(cell) = self.mod_open_container_cell.take() {
            let cur = bridge.get_block_state(cell);
            if let Some(closed) = Self::set_block_bool_property(&cur, "open", false) {
                let _ = bridge.bulk_edit_blocks_fast(&[(cell, closed)]);
            }
            if let Some(rule) = find_interaction_rule(&self.mod_behaviors, &cur, false)
                && let Some(snd) = rule.sound_off.as_ref().or(rule.sound_on.as_ref())
            {
                bridge.play_mc_sound(
                    snd,
                    Some([
                        f64::from(cell.x) + 0.5,
                        f64::from(cell.y) + 0.5,
                        f64::from(cell.z) + 0.5,
                    ]),
                    0.85,
                    1.0,
                );
            }
        }
        self.save_mod_entity_store_if_dirty(bridge);
    }

    fn refresh_active_mod_overlay_view(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        let Some(cur) = self.state.active_mod_overlay.as_ref() else {
            return;
        };
        let c = cur.cell();
        let kind = match cur {
            ActiveModOverlay::Container { .. } => "container",
            ActiveModOverlay::Appliance { .. } => "appliance",
            ActiveModOverlay::Generator { .. } => "generator",
            ActiveModOverlay::Computer { .. } => "computer",
        };
        let cell = IVec3::new(c[0], c[1], c[2]);
        let st = bridge.get_block_state(cell);
        if st == "minecraft:air" || st.is_empty() {
            self.state.active_mod_overlay = None;
            return;
        }
        self.state.active_mod_overlay =
            Some(self.build_overlay_view_for_cell(bridge, cell, kind, &st));
    }

    fn start_mod_appliance_cooking(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
        recipe_id: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        let before = bridge.get_block_state(cell);
        let bare = before.split('[').next().unwrap_or(&before);
        let path = bare.split_once(':').map_or(bare, |(_, p)| p);
        let kind = classify_appliance_block_kind(path);
        let candidates = self.build_appliance_recipes_view(kind);
        let chosen = if let Some(req_id) = recipe_id {
            candidates
                .iter()
                .find(|r| r.id == req_id || r.result_id == req_id)
                .or_else(|| candidates.first())
        } else {
            candidates.first()
        }
        .cloned()
        .ok_or_else(|| format!("No cooking recipes available for `{bare}` ({kind})"))?;

        let app = self
            .mod_entity_store
            .get_or_create_appliance(cell.x, cell.y, cell.z, bare);
        app.active_recipe_id = Some(chosen.id.clone());
        app.active_ingredient_id = Some(chosen.ingredient_id.clone());
        app.active_recipe_label = Some(format!(
            "{} -> {}",
            chosen.ingredients_label, chosen.result_name
        ));
        app.active_result_id = Some(chosen.result_id.clone());
        app.elapsed_s = 0.0;
        app.duration_s = chosen.duration_s;
        app.ready_output = None;
        self.mod_entity_store_dirty = true;
        if let Some(gpu) = &self.gpu {
            self.native_mod_assets
                .ensure_item_icon(&gpu.egui_ctx, &chosen.ingredient_id);
            self.native_mod_assets
                .ensure_item_icon(&gpu.egui_ctx, &chosen.result_id);
            self.state.native_mod_textures = self.native_mod_assets.texture_ids.clone();
        self.state.mc_default_bitmap_font = self.native_mod_assets.mc_default_font.clone();
        self.state.mod_bitmap_fonts = self.native_mod_assets.mod_fonts.clone();
        }

        // Turn on lit / powered visual state on the 3D appliance block!
        let mut after = before.clone();
        if let Some(lit_on) = Self::set_block_bool_property(&after, "lit", true) {
            after = lit_on;
        }
        if let Some(pow_on) = Self::set_block_bool_property(&after, "powered", true) {
            after = pow_on;
        }
        if after != before {
            let _ = bridge.bulk_edit_blocks_fast(&[(cell, after.clone())]);
        }

        let center = [
            f64::from(cell.x) + 0.5,
            f64::from(cell.y) + 0.5,
            f64::from(cell.z) + 0.5,
        ];
        let cook_snd = match kind {
            "microwave" => "refurbished_furniture:block.microwave.fan",
            "toaster" => "refurbished_furniture:block.toaster.down",
            _ => "refurbished_furniture:block.frying_pan.sizzling",
        };
        bridge.play_mc_sound(cook_snd, Some(center), 0.85, 1.0);
        let _ = bridge.run_command_async(&format!(
            "particle minecraft:flame {:.2} {:.2} {:.2} 0.18 0.12 0.18 0.02 6",
            center[0],
            f64::from(cell.y) + 0.95,
            center[2]
        ));

        self.show_mod_toast(
            format!("Cooking {} ({:.1}s)...", chosen.result_name, chosen.duration_s),
            2.6,
        );
        self.refresh_active_mod_overlay_view(bridge);
        self.save_mod_entity_store_if_dirty(bridge);

        Ok(serde_json::json!({
            "ok": true,
            "cell": [cell.x, cell.y, cell.z],
            "recipe_id": chosen.id,
            "result": chosen.result_id,
            "duration_s": chosen.duration_s,
            "block_after": after,
        }))
    }

    fn collect_mod_appliance_output(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
    ) -> Result<serde_json::Value, String> {
        let key = ModWorldEntityStore::coord_key(cell.x, cell.y, cell.z);
        let Some(app) = self.mod_entity_store.appliances.get_mut(&key) else {
            return Err("No active appliance state at this coordinate".to_owned());
        };
        let Some(item) = app.ready_output.take() else {
            return Err("Appliance has no finished output ready yet".to_owned());
        };
        self.mod_entity_store_dirty = true;
        let _ = bridge.run_command_async(&format!("give @p {} {}", item.item_id, item.count));
        self.show_mod_toast(
            format!("Collected {} × {}", item.display_name, item.count),
            2.4,
        );
        self.refresh_active_mod_overlay_view(bridge);
        self.save_mod_entity_store_if_dirty(bridge);
        Ok(serde_json::json!({
            "ok": true,
            "collected": item,
        }))
    }

    fn set_mod_generator_active(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
        active: bool,
    ) -> serde_json::Value {
        let before = bridge.get_block_state(cell);
        let bare = before.split('[').next().unwrap_or(&before);
        let (effective_active, fuel_percent, radius) = {
            let g = self
                .mod_entity_store
                .get_or_create_generator(cell.x, cell.y, cell.z, bare, active);
            let can_run = active && g.fuel_percent > 0.5;
            g.active = can_run;
            (can_run, g.fuel_percent, g.radius_blocks)
        };
        let out_of_fuel = active && !effective_active;
        self.mod_entity_store_dirty = true;

        let mut edits = Vec::new();
        let mut after_gen = before.clone();
        if let Some(updated) = Self::set_block_bool_property(&before, "powered", effective_active)
            .or_else(|| Self::set_block_bool_property(&before, "enabled", effective_active))
        {
            after_gen = updated.clone();
            edits.push((cell, updated));
        }

        // Cascade power state to real electrical devices (lamps, TVs, computers, fans, stoves) in radius!
        let devices = self.discover_nearby_smart_devices(bridge, cell, radius);
        let mut cascaded = 0usize;
        for dev in &devices {
            let dc = IVec3::new(dev.cell[0], dev.cell[1], dev.cell[2]);
            let dst = bridge.get_block_state(dc);
            if let Some(updated) = Self::set_block_bool_property(&dst, "powered", effective_active)
                .or_else(|| Self::set_block_bool_property(&dst, "lit", effective_active))
            {
                edits.push((dc, updated));
                cascaded += 1;
            }
        }
        if !edits.is_empty() {
            let _ = bridge.bulk_edit_blocks_fast(&edits);
        }
        let sound_pos = [
            f64::from(cell.x) + 0.5,
            f64::from(cell.y) + 0.5,
            f64::from(cell.z) + 0.5,
        ];
        // Strictly verified original sound events from the mod's sounds.json!
        bridge.play_mc_sound(
            "refurbished_furniture:block.lightswitch.flick",
            Some(sound_pos),
            0.85,
            1.0,
        );
        if effective_active {
            bridge.play_mc_sound(
                "refurbished_furniture:block.electricity_generator.engine",
                Some(sound_pos),
                0.75,
                1.0,
            );
        }
        self.show_mod_toast(
            if out_of_fuel {
                "Generator out of fuel — click Coal below to refuel!".to_owned()
            } else {
                format!(
                    "Generator {} — updated {cascaded} electrical node(s)",
                    if effective_active { "ONLINE" } else { "OFFLINE" }
                )
            },
            2.6,
        );
        self.refresh_active_mod_overlay_view(bridge);
        self.save_mod_entity_store_if_dirty(bridge);
        serde_json::json!({
            "ok": true,
            "cell": [cell.x, cell.y, cell.z],
            "active": effective_active,
            "out_of_fuel": out_of_fuel,
            "fuel_percent": fuel_percent,
            "block_after": after_gen,
            "cascaded_devices": cascaded,
            "discovered_devices": devices.len(),
        })
    }

    fn toggle_mod_television_power(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
    ) -> serde_json::Value {
        let before = bridge.get_block_state(cell);
        let bare = before.split('[').next().unwrap_or(&before);
        let was_on = Self::block_bool_property(&before, "powered").unwrap_or(false);
        let next_on = !was_on;
        let after = Self::set_block_bool_property(&before, "powered", next_on)
            .unwrap_or_else(|| before.clone());
        if after != before {
            let _ = bridge.bulk_edit_blocks_fast(&[(cell, after.clone())]);
        }
        self.tracked_tv_cells.insert([cell.x, cell.y, cell.z]);

        let key = ModWorldEntityStore::coord_key(cell.x, cell.y, cell.z);
        let ch_idx = self
            .mod_entity_store
            .televisions
            .entry(key)
            .or_insert_with(|| studio_hmod::subsystem_port::ModTvData {
                block_id: bare.to_owned(),
                channel_index: 0,
            })
            .channel_index;
        self.mod_entity_store_dirty = true;

        let sound_pos = [
            f64::from(cell.x) + 0.5,
            f64::from(cell.y) + 0.5,
            f64::from(cell.z) + 0.5,
        ];
        let mut channel_name = String::new();
        let mut played_sound: Option<String> = None;
        if next_on {
            if !self.native_mod_assets.tv_channels.is_empty() {
                let ch = &self.native_mod_assets.tv_channels
                    [ch_idx % self.native_mod_assets.tv_channels.len()];
                channel_name = ch.title.clone();
                if let Some(snd) = &ch.sound_event {
                    bridge.play_mc_sound(snd, Some(sound_pos), 0.9, 1.0);
                    played_sound = Some(snd.clone());
                }
            }
            self.show_mod_toast(
                if channel_name.is_empty() {
                    "TV ON".to_owned()
                } else {
                    format!("TV ON — {channel_name} (Shift+RMB: Next Channel)")
                },
                2.8,
            );
        } else {
            bridge.play_mc_sound(
                "refurbished_furniture:block.lightswitch.flick",
                Some(sound_pos),
                0.7,
                1.0,
            );
            self.show_mod_toast("TV OFF", 2.0);
        }
        self.save_mod_entity_store_if_dirty(bridge);
        serde_json::json!({
            "ok": true,
            "cell": [cell.x, cell.y, cell.z],
            "action_kind": "television_power_toggle",
            "before": before,
            "after": after,
            "powered": next_on,
            "channel_name": channel_name,
            "sound": played_sound,
        })
    }

    fn cycle_mod_television_channel(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
    ) -> serde_json::Value {
        let before = bridge.get_block_state(cell);
        let bare = before.split('[').next().unwrap_or(&before);
        // Ensure television screen is powered ON when switching channels
        if let Some(on_st) = Self::set_block_bool_property(&before, "powered", true) {
            let _ = bridge.bulk_edit_blocks_fast(&[(cell, on_st)]);
        }
        self.tracked_tv_cells.insert([cell.x, cell.y, cell.z]);

        let count = self.native_mod_assets.tv_channels.len().max(1);
        let key = ModWorldEntityStore::coord_key(cell.x, cell.y, cell.z);
        let tv = self
            .mod_entity_store
            .televisions
            .entry(key)
            .or_insert_with(|| studio_hmod::subsystem_port::ModTvData {
                block_id: bare.to_owned(),
                channel_index: 0,
            });
        tv.channel_index = (tv.channel_index + 1) % count;
        let ch_idx = tv.channel_index;
        self.mod_entity_store_dirty = true;

        let (ch_id, ch_label, sound_opt) = if let Some(ch) = self.native_mod_assets.tv_channels.get(ch_idx) {
            (ch.id.clone(), ch.title.clone(), ch.sound_event.clone())
        } else {
            (
                format!("channel_{}", ch_idx + 1),
                format!("Channel {}", ch_idx + 1),
                None,
            )
        };
        if let Some(snd) = &sound_opt {
            bridge.play_mc_sound(
                snd,
                Some([
                    f64::from(cell.x) + 0.5,
                    f64::from(cell.y) + 0.5,
                    f64::from(cell.z) + 0.5,
                ]),
                0.9,
                1.0,
            );
        }
        self.show_mod_toast(format!("TV Channel #{}: {ch_label}", ch_idx + 1), 2.8);
        self.save_mod_entity_store_if_dirty(bridge);
        serde_json::json!({
            "ok": true,
            "cell": [cell.x, cell.y, cell.z],
            "channel_index": ch_idx + 1,
            "channel_id": ch_id,
            "channel_name": ch_label,
            "sound": sound_opt,
        })
    }

    /// Ticks active Fase 3 cooking appliances, electricity generators, native GUI animations, and TV discovery.
    fn step_mod_subsystems_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        self.state.mod_gui_anim_time_s += dt;
        if bridge.is_in_world() && !self.tv_scan_done && self.in_world_frames >= 5 {
            self.tv_scan_done = true;
            let anchor = bridge
                .player_pose()
                .map(|(p, _, _)| IVec3::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32))
                .unwrap_or_else(|| {
                    let ws = self.state.world_spawn;
                    IVec3::new(ws.x.floor() as i32, ws.y.floor() as i32, ws.z.floor() as i32)
                });
            self.scan_nearby_televisions(bridge, anchor, 18);
            self.scan_nearby_televisions(bridge, IVec3::new(0, 64, 1), 12);
        }
        if let Some((_, rem)) = &mut self.state.mod_overlay_toast {
            *rem -= dt;
            if *rem <= 0.0 {
                self.state.mod_overlay_toast = None;
            }
        }

        // 1. Tick active generators (gentle fuel drain)
        let mut drained_gens = Vec::new();
        for (coord, g) in &mut self.mod_entity_store.generators {
            if g.active && g.fuel_percent > 0.0 {
                g.fuel_percent = (g.fuel_percent - dt * 0.18).max(0.0);
                if g.fuel_percent <= 0.0 {
                    g.active = false;
                    if let Some([x, y, z]) = ModWorldEntityStore::parse_coord_key(coord) {
                        drained_gens.push(IVec3::new(x, y, z));
                    }
                    self.mod_entity_store_dirty = true;
                }
            }
        }
        for gc in drained_gens {
            let _ = self.set_mod_generator_active(bridge, gc, false);
        }

        // 2. Tick active cooking appliances (progress, particles, completion sound + ready item)
        self.mod_appliance_fx_accum += dt;
        let emit_fx = self.mod_appliance_fx_accum >= 0.85;
        if emit_fx {
            self.mod_appliance_fx_accum = 0.0;
        }
        let mut completed: Vec<(IVec3, String, String)> = Vec::new();
        let mut fx_cells: Vec<IVec3> = Vec::new();

        for (coord, app) in &mut self.mod_entity_store.appliances {
            if app.active_recipe_id.is_some() && app.duration_s > 0.01 {
                app.elapsed_s += dt;
                if let Some([x, y, z]) = ModWorldEntityStore::parse_coord_key(coord) {
                    let cell = IVec3::new(x, y, z);
                    if app.elapsed_s >= app.duration_s {
                        let result_id = app
                            .active_result_id
                            .take()
                            .unwrap_or_else(|| "minecraft:baked_potato".to_owned());
                        let stack = ModItemStack::new(result_id.clone(), 1);
                        let label = stack.display_name.clone();
                        app.ready_output = Some(stack);
                        app.active_recipe_id = None;
                        app.active_ingredient_id = None;
                        app.active_recipe_label = None;
                        app.elapsed_s = 0.0;
                        app.duration_s = 0.0;
                        self.mod_entity_store_dirty = true;
                        completed.push((cell, app.appliance_kind.clone(), label));
                    } else if emit_fx {
                        fx_cells.push(cell);
                    }
                }
            }
        }

        for cell in fx_cells {
            let _ = bridge.run_command_async(&format!(
                "particle minecraft:smoke {:.2} {:.2} {:.2} 0.14 0.14 0.14 0.01 3",
                f64::from(cell.x) + 0.5,
                f64::from(cell.y) + 1.05,
                f64::from(cell.z) + 0.5
            ));
        }

        for (cell, kind, label) in completed {
            let cur = bridge.get_block_state(cell);
            let mut next = cur.clone();
            if let Some(off) = Self::set_block_bool_property(&next, "lit", false) {
                next = off;
            }
            if next != cur {
                let _ = bridge.bulk_edit_blocks_fast(&[(cell, next)]);
            }
            let done_snd = match kind.as_str() {
                "toaster" => "refurbished_furniture:block.toaster.pop",
                "microwave" => "refurbished_furniture:block.microwave.open",
                "freezer" => "refurbished_furniture:block.freezer.open",
                "frying_pan" => "refurbished_furniture:block.frying_pan.sizzling",
                _ => "refurbished_furniture:block.stove.open",
            };
            bridge.play_mc_sound(
                done_snd,
                Some([
                    f64::from(cell.x) + 0.5,
                    f64::from(cell.y) + 0.5,
                    f64::from(cell.z) + 0.5,
                ]),
                0.95,
                1.0,
            );
            // In-world appliances (Toaster / Frying Pan) pop their finished item straight to the player!
            if matches!(kind.as_str(), "toaster" | "frying_pan") {
                let _ = self.collect_mod_appliance_output(bridge, cell);
            } else {
                self.show_mod_toast(format!("Ready to collect: {label}!"), 3.2);
            }
        }

        if self.state.active_mod_overlay.is_some() {
            self.refresh_active_mod_overlay_view(bridge);
        }
        self.save_mod_entity_store_if_dirty(bridge);
    }

    /// Steps universal Tier-2A imported mod behaviors in Play Mode: active seat pose locking,
    /// hover HUD interaction prompts, and passive bounce pads (trampolines).
    fn step_mod_behaviors_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        self.step_mod_subsystems_runtime(bridge, dt);
        self.mod_interact_cooldown_s = (self.mod_interact_cooldown_s - dt).max(0.0);
        self.mod_bounce_cooldown_s = (self.mod_bounce_cooldown_s - dt).max(0.0);

        let in_play = self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && bridge.is_in_world()
            && !self.state.surfer_active
            && !self.state.doom_active
            && !self.state.fishing_active
            && !self.state.dungeons_active;
        if !in_play {
            self.active_mod_seat = None;
            return;
        }

        // 1. Active seating controller (chairs, sofas, stools, benches, toilets, baths)
        if let Some(seat) = self.active_mod_seat.clone() {
            let block_now = bridge.get_block_state(seat.cell);
            if block_now == "minecraft:air" || block_now.is_empty() {
                self.active_mod_seat = None;
            } else if let Some((_, yaw, pitch)) = bridge.player_pose() {
                let target = DVec3::new(
                    f64::from(seat.cell.x) + 0.5,
                    f64::from(seat.cell.y) + f64::from(seat.y_offset),
                    f64::from(seat.cell.z) + 0.5,
                );
                bridge.set_player_pose(target, yaw, pitch, Some(DVec3::ZERO));
                self.state.active_interaction_prompt =
                    Some("[Shift / Space / F] Stand Up".to_owned());
                return;
            }
        }

        if self.mod_behaviors.is_empty() {
            return;
        }
        let Some((pos, yaw, pitch)) = bridge.player_pose() else {
            return;
        };

        // 2. Passive BouncePad check under player feet (trampolines / launch pads)
        if self.mod_bounce_cooldown_s <= 0.0 {
            let feet_cells = [
                IVec3::new(
                    pos.x.floor() as i32,
                    (pos.y - 0.15).floor() as i32,
                    pos.z.floor() as i32,
                ),
                IVec3::new(
                    pos.x.floor() as i32,
                    pos.y.floor() as i32,
                    pos.z.floor() as i32,
                ),
            ];
            for cell in feet_cells {
                let state_str = bridge.get_block_state(cell);
                if state_str.starts_with("minecraft:") {
                    continue;
                }
                if let Some(rule) = find_bounce_rule(&self.mod_behaviors, &state_str).cloned()
                    && let ModBlockAction::BouncePad { bounce_velocity } = rule.action
                {
                    let launch_pos = pos + DVec3::new(0.0, 0.28, 0.0);
                    bridge.set_player_pose(
                        launch_pos,
                        yaw,
                        pitch,
                        Some(DVec3::new(0.0, f64::from(bounce_velocity.clamp(0.25, 2.5)), 0.0)),
                    );
                    let sound_pos = [
                        f64::from(cell.x) + 0.5,
                        f64::from(cell.y) + 0.5,
                        f64::from(cell.z) + 0.5,
                    ];
                    if let Some(snd) = &rule.sound_on {
                        bridge.play_mc_sound(snd, Some(sound_pos), 0.95, 1.0);
                    }
                    if let Some(particle) = &rule.particle {
                        let _ = bridge.run_command_async(&format!(
                            "particle {particle} {:.2} {:.2} {:.2} 0.25 0.15 0.25 0.05 8",
                            sound_pos[0],
                            f64::from(cell.y) + 0.8,
                            sound_pos[2]
                        ));
                    }
                    self.mod_bounce_cooldown_s = 0.45;
                    break;
                }
            }
        }

        // 3. Hover HUD interaction prompt when aiming at an interactive mod block
        if self.state.active_interaction_prompt.is_none()
            && !self.state.has_open_dialogue()
            && !self.state.show_main_menu
            && !self.state.rpg_inventory_open
            && self.state.rpg_active_shop.is_none()
            && self.state.active_mod_overlay.is_none()
            && !self.state.standalone_pause_open
        {
            let eye = pos + DVec3::new(0.0, 1.62, 0.0);
            let dir = Self::mc_look_direction(yaw, pitch);
            if let Some(hit) = bridge.raycast_world(eye, dir, 4.5)
                && !hit.block_state.starts_with("minecraft:")
            {
                let lower = hit.block_state.to_ascii_lowercase();
                if lower.contains("television") {
                    let is_on = Self::block_bool_property(&hit.block_state, "powered").unwrap_or(false);
                    self.state.active_interaction_prompt = Some(if is_on {
                        "[RMB / F] Turn TV Off  |  [Shift+RMB] Next Channel".to_owned()
                    } else {
                        "[RMB / F] Turn TV On".to_owned()
                    });
                } else if let Some(overlay_kind) = Self::classify_mod_overlay_kind(&hit.block_state) {
                    let bare = hit.block_state.split('[').next().unwrap_or(&hit.block_state);
                    let pretty = pretty_resource_name(bare);
                    self.state.active_interaction_prompt = Some(match overlay_kind {
                        "generator" => "[RMB / F] Open Electricity Generator".to_owned(),
                        "computer" => "[RMB / F] Use Computer".to_owned(),
                        _ => format!("[RMB / F] Open {pretty}"),
                    });
                } else if let Some(rule) =
                    find_interaction_rule(&self.mod_behaviors, &hit.block_state, self.modifiers.shift_key())
                {
                    let prompt = rule
                        .prompt
                        .clone()
                        .unwrap_or_else(|| format!("[RMB / F] {}", rule.label));
                    self.state.active_interaction_prompt = Some(prompt);
                }
            }
        }
    }

    /// Dismounts the player cleanly from an active mod furniture seat.
    fn dismount_active_mod_seat(&mut self, bridge: &mut StudioGameBridge<'_, '_>) -> bool {
        let Some(seat) = self.active_mod_seat.take() else {
            return false;
        };
        if let Some((_, yaw, pitch)) = bridge.player_pose() {
            let stand_pos = DVec3::new(
                f64::from(seat.cell.x) + 0.5,
                f64::from(seat.cell.y) + 1.05,
                f64::from(seat.cell.z) + 0.5,
            );
            bridge.set_player_pose(stand_pos, yaw, pitch, Some(DVec3::new(0.0, 0.14, 0.0)));
        }
        if let Some(snd) = &seat.sound_off {
            bridge.play_mc_sound(
                snd,
                Some([
                    f64::from(seat.cell.x) + 0.5,
                    f64::from(seat.cell.y) + 0.5,
                    f64::from(seat.cell.z) + 0.5,
                ]),
                0.85,
                1.0,
            );
        }
        self.state.active_interaction_prompt = None;
        true
    }

    /// Triggers any matching Tier-2A / Fase 3 mod behavior rule at `cell` (works in Play Mode via RMB / [F]
    /// as well as headless/Editor automation via `studio.interact_block` MCP RPC).
    fn trigger_mod_block_interaction(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        cell: IVec3,
        sneaking: bool,
        allow_seat: bool,
        open_overlay: bool,
    ) -> Option<serde_json::Value> {
        if self.mod_behaviors.is_empty() {
            return None;
        }
        let before = bridge.get_block_state(cell);
        if before == "minecraft:air" || before.is_empty() {
            return None;
        }
        let bare_lower = before
            .split('[')
            .next()
            .unwrap_or(&before)
            .to_ascii_lowercase();

        // Fase 3 Play Mode interactive overlays for Containers, Appliances, Generators, and Computers!
        // (Shift+Click bypasses the modal so players can still quick-toggle doors/power directly.)
        if open_overlay
            && !sneaking
            && Self::classify_mod_overlay_kind(&before).is_some()
            && let Some(res) = self.open_mod_overlay_for_cell(bridge, cell)
        {
            return Some(res);
        }

        // Fase 3 Lightswitch room-wide cascade (toggles the switch + all lamps/ceiling lights/fans within 12 blocks!)
        if bare_lower.contains("lightswitch") {
            let next_on = !Self::block_bool_property(&before, "powered")
                .or_else(|| Self::block_bool_property(&before, "enabled"))
                .unwrap_or(false);
            let mut edits = Vec::new();
            let after = Self::set_block_bool_property(&before, "powered", next_on)
                .or_else(|| Self::set_block_bool_property(&before, "enabled", next_on))
                .unwrap_or_else(|| before.clone());
            if after != before {
                edits.push((cell, after.clone()));
            }
            let mut toggled_lights = 0usize;
            for dx in -12..=12 {
                for dz in -12..=12 {
                    for dy in -4..=6 {
                        if dx == 0 && dy == 0 && dz == 0 {
                            continue;
                        }
                        let c = cell + IVec3::new(dx, dy, dz);
                        let st = bridge.get_block_state(c);
                        if Self::is_lighting_device_block(&st)
                            && let Some(up) = Self::set_block_bool_property(&st, "powered", next_on)
                                .or_else(|| Self::set_block_bool_property(&st, "lit", next_on))
                        {
                            edits.push((c, up));
                            toggled_lights += 1;
                        }
                    }
                }
            }
            if !edits.is_empty() {
                let _ = bridge.bulk_edit_blocks_fast(&edits);
            }
            bridge.play_mc_sound(
                "refurbished_furniture:block.lightswitch.flick",
                Some([
                    f64::from(cell.x) + 0.5,
                    f64::from(cell.y) + 0.5,
                    f64::from(cell.z) + 0.5,
                ]),
                0.9,
                1.0,
            );
            self.show_mod_toast(
                format!(
                    "Lightswitch {} — toggled {toggled_lights} room light(s)",
                    if next_on { "ON" } else { "OFF" }
                ),
                2.5,
            );
            return Some(serde_json::json!({
                "ok": true,
                "cell": [cell.x, cell.y, cell.z],
                "action_kind": "lightswitch_room_toggle",
                "before": before,
                "after": after,
                "turned_on": next_on,
                "toggled_lights": toggled_lights,
            }));
        }

        // 1:1 Native Television: Normal click toggles ON/OFF (lighting up the real animated 3D CRT screen
        // + playing original JAR channel audio); Shift+Click cycles through all real JAR TV channels!
        if bare_lower.contains("television") {
            if sneaking {
                return Some(self.cycle_mod_television_channel(bridge, cell));
            } else {
                return Some(self.toggle_mod_television_power(bridge, cell));
            }
        }

        // 1:1 Native Direct In-World Kitchen Blocks (NO fake popup windows — these work directly in 3D!):
        if open_overlay
            && (bare_lower.contains("toaster")
                || bare_lower.contains("frying_pan")
                || bare_lower.contains("grill"))
            && let Ok(res) = self.start_mod_appliance_cooking(bridge, cell, None)
        {
            return Some(res);
        }
        if open_overlay && bare_lower.contains("cutting_board") {
            bridge.play_mc_sound(
                "refurbished_furniture:item.knife.chop",
                Some([
                    f64::from(cell.x) + 0.5,
                    f64::from(cell.y) + 0.5,
                    f64::from(cell.z) + 0.5,
                ]),
                0.85,
                1.0,
            );
            return Some(serde_json::json!({
                "ok": true,
                "cell": [cell.x, cell.y, cell.z],
                "action_kind": "cutting_board_chop",
                "sound": "refurbished_furniture:item.knife.chop",
            }));
        }

        let rule = find_interaction_rule(&self.mod_behaviors, &before, sneaking)?.clone();
        let center = [
            f64::from(cell.x) + 0.5,
            f64::from(cell.y) + 0.5,
            f64::from(cell.z) + 0.5,
        ];

        let mut after = before.clone();
        let mut turned_on = true;
        let mut chosen_sound: Option<String> = rule.sound_on.clone();
        let action_kind = match &rule.action {
            ModBlockAction::ToggleProperty { .. } => {
                let trans = apply_block_state_action(&before, &rule.action)?;
                let _ = bridge.bulk_edit_blocks_fast(&[(cell, trans.after.clone())]);
                after = trans.after;
                turned_on = trans.turned_on;
                chosen_sound = if turned_on {
                    rule.sound_on.clone()
                } else {
                    rule.sound_off.clone().or_else(|| rule.sound_on.clone())
                };
                "toggle_property"
            }
            ModBlockAction::CycleProperty { .. } => {
                let trans = apply_block_state_action(&before, &rule.action)?;
                let _ = bridge.bulk_edit_blocks_fast(&[(cell, trans.after.clone())]);
                after = trans.after;
                turned_on = true;
                "cycle_property"
            }
            ModBlockAction::Seat { seat_y_offset } => {
                if allow_seat {
                    if self.active_mod_seat.as_ref().is_some_and(|s| s.cell == cell) {
                        self.dismount_active_mod_seat(bridge);
                        turned_on = false;
                        chosen_sound = rule.sound_off.clone();
                    } else {
                        if let Some((_, yaw, pitch)) = bridge.player_pose() {
                            bridge.set_player_pose(
                                DVec3::new(center[0], f64::from(cell.y) + f64::from(*seat_y_offset), center[2]),
                                yaw,
                                pitch,
                                Some(DVec3::ZERO),
                            );
                        }
                        self.active_mod_seat = Some(ActiveModSeat {
                            cell,
                            y_offset: *seat_y_offset,
                            sound_off: rule.sound_off.clone().or_else(|| rule.sound_on.clone()),
                        });
                    }
                }
                "seat"
            }
            ModBlockAction::PlaySoundEffect => "play_sound_effect",
            ModBlockAction::TriggerLogicEvent { event_name } => {
                let mut payload = BTreeMap::new();
                payload.insert("x".to_owned(), studio_logic::Value::Number(f64::from(cell.x)));
                payload.insert("y".to_owned(), studio_logic::Value::Number(f64::from(cell.y)));
                payload.insert("z".to_owned(), studio_logic::Value::Number(f64::from(cell.z)));
                payload.insert("block".to_owned(), studio_logic::Value::Text(before.clone()));
                self.state.dispatch_live_mc_event(LogicEvent::Custom {
                    name: event_name.clone(),
                    payload,
                });
                "trigger_logic_event"
            }
            ModBlockAction::BouncePad { .. } => return None,
        };

        if let Some(snd) = &chosen_sound {
            bridge.play_mc_sound(snd, Some(center), 0.9, 1.0);
        }
        if let Some(particle) = &rule.particle {
            let _ = bridge.run_command_async(&format!(
                "particle {particle} {:.2} {:.2} {:.2} 0.2 0.2 0.2 0.04 6",
                center[0],
                f64::from(cell.y) + 0.95,
                center[2]
            ));
        }

        self.state.status_message = format!("{} ({})", rule.label, after);
        Some(serde_json::json!({
            "ok": true,
            "cell": [cell.x, cell.y, cell.z],
            "rule_id": rule.id,
            "label": rule.label,
            "action_kind": action_kind,
            "before": before,
            "after": after,
            "turned_on": turned_on,
            "sound": chosen_sound,
            "particle": rule.particle,
            "seated": self.active_mod_seat.as_ref().is_some_and(|s| s.cell == cell),
        }))
    }

    /// Executes the nearest `[E]` interaction when the player presses `E` in Play Mode.
    fn trigger_nearest_interaction(&mut self, bridge: &mut StudioGameBridge<'_, '_>) -> bool {
        let Some((pos, yaw, pitch)) = bridge.player_pose() else {
            return false;
        };
        let p = Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32);
        let Some((idx, _)) = self.state.npc_world.nearest_prompt_interaction(p) else {
            // Fall back to interactive imported mod block under crosshair!
            let eye = pos + DVec3::new(0.0, 1.62, 0.0);
            let dir = Self::mc_look_direction(yaw, pitch);
            if let Some(hit) = bridge.raycast_world(eye, dir, 4.5)
                && self
                    .trigger_mod_block_interaction(
                        bridge,
                        hit.cell,
                        self.modifiers.shift_key(),
                        true,
                        true,
                    )
                    .is_some()
            {
                self.mod_interact_cooldown_s = 0.14;
                return true;
            }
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

    /// Resolves CPU-extracted vertex geometry and optional RGBA override texture for any
    /// Entity Library or Dungeons Hero preview ID (`minecraft:*`, `actor:*`, `prop:*`, `bbmodel:*`).
    fn resolve_entity_preview_mesh(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        id: &str,
    ) -> (Option<EntityPreviewMesh>, Option<(Vec<u8>, u32, u32)>) {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return (None, None);
        }

        // 1. Animated Actors (`actor:steve`, `actor:alex`, `actor:kai`, ...)
        //    Builds real 6-part Minecraft player geometry via `overlay_geometry` using a neutral
        //    standing `RigTrack` at origin and passes `self.skin_atlas` (real MC 26.3 PNG skins).
        if let Some(raw_skin) = trimmed.strip_prefix("actor:") {
            let skin = raw_skin.trim().to_ascii_lowercase();
            let cache_key = format!("actor:{skin}");
            let mesh = self
                .entity_preview_mesh_cache
                .entry(cache_key)
                .or_insert_with(|| {
                    let (_, palette) = rig_palette_for_skin(&skin);
                    let rig = RigTrack {
                        name: skin.clone(),
                        skin_name: skin.clone(),
                        palette,
                        bendable_limbs: false,
                        ..Default::default()
                    };
                    let (parts, _) = rig.evaluate_full(0.0);
                    let mut verts = Vec::with_capacity(parts.len() * 24);
                    let mut glowing = Vec::new();
                    build_skinned_actor_vertices(
                        &mut verts,
                        &mut glowing,
                        &parts,
                        &skin,
                        &self.skin_atlas,
                        None,
                        Vec3::ZERO,
                        None,
                        0.0,
                    );
                    if verts.is_empty() {
                        return None;
                    }
                    let (bounds_min, bounds_max) = compute_preview_mesh_bounds(&verts);
                    Some(EntityPreviewMesh {
                        verts,
                        bounds_min,
                        bounds_max,
                    })
                })
                .clone();
            let override_rgba = mesh.as_ref().map(|_| {
                (
                    self.skin_atlas.pixels.clone(),
                    self.skin_atlas.width,
                    self.skin_atlas.height,
                )
            });
            return (mesh, override_rgba);
        }

        // 2. Built-in 3D Studio Props (`prop:golden_relic`, `prop:wooden_crate`, ...)
        if let Some(prop_slug) = trimmed.strip_prefix("prop:") {
            if let Some(prop_kind) = builtin_prop_from_slug(prop_slug) {
                let cache_key = format!("prop:{}", prop_slug.trim().to_ascii_lowercase());
                let mesh = self
                    .entity_preview_mesh_cache
                    .entry(cache_key)
                    .or_insert_with(|| {
                        let model = build_builtin_prop_model(prop_kind);
                        let empty_overrides = BTreeMap::new();
                        let cubes = model.evaluate(Vec3::ZERO, Vec3::ZERO, &empty_overrides);
                        let mut verts = Vec::with_capacity(cubes.len() * 24);
                        push_posed_cubes(&mut verts, &cubes, None, &self.skin_atlas, Vec3::ZERO);
                        if verts.is_empty() {
                            return None;
                        }
                        let (bounds_min, bounds_max) = compute_preview_mesh_bounds(&verts);
                        Some(EntityPreviewMesh {
                            verts,
                            bounds_min,
                            bounds_max,
                        })
                    })
                    .clone();
                // 1x1 solid white pixel so untextured prop vertex colors render cleanly
                let override_rgba = mesh.as_ref().map(|_| (vec![255, 255, 255, 255], 1, 1));
                return (mesh, override_rgba);
            }
            return (None, None);
        }

        // 3. Dynamically Loaded Custom Blockbench `.bbmodel` Assets (`bbmodel:<slug>`)
        if let Some(bb_slug) = trimmed.strip_prefix("bbmodel:") {
            let needle = bb_slug.trim().to_ascii_lowercase();
            let found_idx = self.state.custom_models.iter().position(|placed| {
                let slug: String = placed
                    .model
                    .name
                    .trim()
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                slug == needle
            });
            if let Some(idx) = found_idx {
                let placed = &self.state.custom_models[idx];
                let empty_overrides = BTreeMap::new();
                let cubes = placed
                    .model
                    .evaluate(Vec3::ZERO, Vec3::ZERO, &empty_overrides);
                if cubes.is_empty() {
                    return (None, None);
                }
                let mut verts = Vec::with_capacity(cubes.len() * 24);
                let override_rgba = if let Some(tex) = placed.model.embedded_texture.as_ref() {
                    let all_uv = cubes.iter().all(|c| c.face_uvs.is_some());
                    if all_uv {
                        let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
                        for cube in &cubes {
                            if let Some(uvs) = cube.face_uvs {
                                push_entity_box_uv(
                                    &mut verts,
                                    cube.world_matrix,
                                    cube.size,
                                    Vec3::ZERO,
                                    uvs,
                                    white_rgba,
                                    crate::overlay_geometry::FULL_BRIGHT_LIGHT,
                                );
                            }
                        }
                        Some((tex.rgba.clone(), tex.width, tex.height))
                    } else {
                        let slot_name = placed
                            .texture_slot
                            .clone()
                            .unwrap_or_else(|| format!("__bb_preview_{needle}"));
                        let _ = self
                            .skin_atlas
                            .insert_rgba(&slot_name, tex.width, tex.height, &tex.rgba);
                        push_posed_cubes(
                            &mut verts,
                            &cubes,
                            Some(&slot_name),
                            &self.skin_atlas,
                            Vec3::ZERO,
                        );
                        Some((
                            self.skin_atlas.pixels.clone(),
                            self.skin_atlas.width,
                            self.skin_atlas.height,
                        ))
                    }
                } else {
                    push_posed_cubes(&mut verts, &cubes, None, &self.skin_atlas, Vec3::ZERO);
                    Some((vec![255, 255, 255, 255], 1, 1))
                };
                if verts.is_empty() {
                    return (None, None);
                }
                let (bounds_min, bounds_max) = compute_preview_mesh_bounds(&verts);
                return (
                    Some(EntityPreviewMesh {
                        verts,
                        bounds_min,
                        bounds_max,
                    }),
                    override_rgba,
                );
            }
            return (None, None);
        }

        // 4. Real Minecraft 26.3 Horizon Mobs (`minecraft:*`) — uses Horizon's GPU entity atlas
        if let Some(cached) = self.entity_preview_mesh_cache.get(trimmed) {
            return (cached.clone(), None);
        }
        let mesh = bridge
            .entity_preview_mesh(trimmed)
            .map(|(verts, bounds_min, bounds_max)| EntityPreviewMesh {
                verts,
                bounds_min,
                bounds_max,
            });
        if bridge.renderer().is_some() {
            self.entity_preview_mesh_cache
                .insert(trimmed.to_owned(), mesh.clone());
        }
        (mesh, None)
    }

    /// Populates `state.item_catalog` and `state.painting_variants` from Horizon's live MC 26.3
    /// registries once available (and refreshes them cleanly on resource-pack reload).
    fn refresh_phase2_catalogs(&mut self, bridge: &StudioGameBridge<'_, '_>, force: bool) {
        if force || !self.item_catalog_synced {
            let live_items = bridge.list_items();
            if !live_items.is_empty() {
                let mut entries: Vec<CatalogItemEntry> = live_items
                    .into_iter()
                    .map(|info| CatalogItemEntry {
                        id: info.id,
                        display_name: info.display_name,
                    })
                    .collect();
                entries.sort_by(|a, b| a.display_name.cmp(&b.display_name).then(a.id.cmp(&b.id)));
                self.state.item_catalog = entries;
                self.item_catalog_synced = true;
            }
        }
        if force || !self.painting_variants_synced {
            let live_paintings = bridge.list_painting_variants();
            if !live_paintings.is_empty() {
                self.state.painting_variants = live_paintings
                    .into_iter()
                    .map(|v| PaintingVariantEntry {
                        id: v.id,
                        width: v.width,
                        height: v.height,
                    })
                    .collect();
                self.painting_variants_synced = true;
            }
        }
    }

    /// Resolves and caches a Horizon 3D `item_preview_mesh` (`EntityPreviewMesh`) for any MC 26.3
    /// item ID, sampling Horizon's live shared entity/GUI atlas.
    fn resolve_item_preview_mesh(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        item_id: &str,
    ) -> Option<EntityPreviewMesh> {
        let normalized = normalize_item_id(item_id);
        if normalized.is_empty() {
            return None;
        }
        if let Some(cached) = self.item_preview_mesh_cache.get(&normalized) {
            return cached.clone();
        }
        let mesh = bridge
            .item_preview_mesh(&normalized)
            .map(|(verts, bounds_min, bounds_max)| EntityPreviewMesh {
                verts,
                bounds_min,
                bounds_max,
            });
        if bridge.renderer().is_some() {
            self.item_preview_mesh_cache
                .insert(normalized, mesh.clone());
        }
        mesh
    }

    /// Refreshes `state.telemetry.entities` immediately from Horizon's live world so newly
    /// summoned Paintings, Item Frames, and Armor Stands appear in Outliner & picking right away.
    fn refresh_live_entities(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        if !bridge.is_in_world() {
            return;
        }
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

    /// Stages a deterministic Phase 2 GPU visual-verification showcase in Animation Sandbox:
    /// - Full Diamond Armor + Netherite Sword + Shield on `Steve_Hero`
    /// - 3D `Golden Apple` `SceneItemProp` grabbed by `Alex_Director`'s hand via real zero-jump parenting
    /// - Live MC 26.3 Armor Stand in Gold Armor + Diamond Sword on stage
    /// - Live MC 26.3 Sunset Painting, Glow Item Frame (Diamond Sword), Wall Torch & Hanging Lantern
    ///   snapped onto the visible front face (`+Z`) of the polished deepslate backdrop wall (`z = -6`)!
    fn stage_phase2_verify_demo(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        if self.config.seek_time_s.is_none() {
            self.state.sequence.current_time = 1.6;
            self.state.sequence.playing = false;
        }
        let eval_t = self.state.sequence.current_time as f32;

        // 1. Equip Steve_Hero with full Diamond Armor + Netherite Sword (MainHand) + Shield (OffHand)
        let steve_idx = self
            .state
            .sequence
            .actors
            .iter()
            .position(|a| a.name.eq_ignore_ascii_case("Steve_Hero"))
            .or_else(|| (!self.state.sequence.actors.is_empty()).then_some(0));
        if let Some(idx) = steve_idx {
            let eq = &mut self.state.sequence.actors[idx].equipment;
            eq.head = Some("minecraft:diamond_helmet".to_owned());
            eq.chest = Some("minecraft:diamond_chestplate".to_owned());
            eq.legs = Some("minecraft:diamond_leggings".to_owned());
            eq.feet = Some("minecraft:diamond_boots".to_owned());
            eq.main_hand = Some("minecraft:netherite_sword".to_owned());
            eq.off_hand = Some("minecraft:shield".to_owned());
        }

        // 2. Spawn 3D Golden Apple SceneItemProp & parent it to Alex_Director's hand via grab_with_nearest_hand
        let alex_hand_pos = self
            .state
            .sequence
            .evaluate_hand_socket_world_matrix("Alex_Director", BoneId::RightArm, eval_t)
            .map(|m| m.transform_point3(Vec3::new(0.0, 0.04, 0.14)))
            .unwrap_or_else(|| Vec3::new(1.8, 65.0, 0.5));
        let prop_idx = self.state.insert_item_prop_at(
            "minecraft:golden_apple",
            alex_hand_pos,
            true,
            false,
            false,
        );
        if let Some(prop) = self.state.item_props.get_mut(prop_idx) {
            prop.scale = 0.90;
        }
        let _ = self
            .state
            .grab_selection_with_nearest_hand(Selection::ItemProp(prop_idx));
        self.state.selection = Selection::ItemProp(prop_idx);
        self.state.selection_set.set_only(Selection::ItemProp(prop_idx));

        // 3. Summon live MC 26.3 Armor Stand with arms + Gold Armor + Diamond Sword on stage
        let mut stand_nbt = horizon_core::nbt::Compound::new();
        stand_nbt.insert("ShowArms".into(), horizon_core::nbt::Tag::Byte(1));
        stand_nbt.insert(
            "Rotation".into(),
            horizon_core::nbt::Tag::List(vec![
                horizon_core::nbt::Tag::Float(0.0_f32.to_bits()),
                horizon_core::nbt::Tag::Float(0.0_f32.to_bits()),
            ]),
        );
        if let Ok(stand_id) =
            bridge.summon_entity_nbt("minecraft:armor_stand", DVec3::new(0.0, 64.0, -3.1), stand_nbt)
        {
            let _ = bridge.set_entity_equipment(
                stand_id,
                StudioEquipmentSlot::Head,
                Some("minecraft:golden_helmet"),
            );
            let _ = bridge.set_entity_equipment(
                stand_id,
                StudioEquipmentSlot::Chest,
                Some("minecraft:golden_chestplate"),
            );
            let _ = bridge.set_entity_equipment(
                stand_id,
                StudioEquipmentSlot::Legs,
                Some("minecraft:golden_leggings"),
            );
            let _ = bridge.set_entity_equipment(
                stand_id,
                StudioEquipmentSlot::Feet,
                Some("minecraft:golden_boots"),
            );
            let _ = bridge.set_entity_equipment(
                stand_id,
                StudioEquipmentSlot::MainHand,
                Some("minecraft:diamond_sword"),
            );
        }

        // 4. Snap live Sunset Painting (2×1) & Glow Item Frame (Diamond Sword) onto front (+Z) of z=-6 backdrop wall
        let wall_facing = IVec3::new(0, 0, 1);
        let _ = bridge.summon_painting(IVec3::new(-2, 65, -6), wall_facing, "minecraft:sunset");
        let _ = bridge.summon_item_frame(
            IVec3::new(2, 65, -6),
            wall_facing,
            true,
            Some("minecraft:diamond_sword"),
        );

        // 5. Place ceiling-bracket hanging lantern & wall torch on the visible backdrop wall
        let decor_edits = vec![
            (
                IVec3::new(3, 67, -5),
                "minecraft:polished_deepslate_slab[type=top]".to_owned(),
            ),
            (
                IVec3::new(3, 66, -5),
                "minecraft:lantern[hanging=true]".to_owned(),
            ),
            (
                IVec3::new(0, 66, -5),
                "minecraft:wall_torch[facing=south]".to_owned(),
            ),
        ];
        let _ = bridge.bulk_edit_blocks_fast(&decor_edits);

        self.refresh_live_entities(bridge);
        self.state.sync_extensions_to_sequence();

        // 6. Frame camera cleanly onto Steve, Alex + Apple, Armor Stand, Painting, Frame & Lantern
        for vp in &mut self.state.viewports {
            vp.camera_binding = ViewportCameraBinding::EditorPerspective;
            vp.editor_camera.target = Vec3::new(0.1, 65.5, -1.6);
            vp.editor_camera.distance = 10.6;
            vp.editor_camera.yaw = 0.24;
            vp.editor_camera.pitch = 0.24;
        }
        self.state.status_message =
            "Phase 2 Verify Demo staged: Diamond Steve, Hand-Parented Apple, Gold Armor Stand, Painting, Glow Frame & Hanging Lantern"
                .to_owned();
    }

    /// Updates Horizon's GPU [`SchematicPreviewPass`] (`320×240` interactive turntable + lazy
    /// `80×80` library thumbnails capped at 4/frame) and cleanly handles resource/shader pack
    /// reloads whenever `renderer.sprite_views_generation()` changes.
    fn update_schematic_preview_pass(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let mut reloaded_pack = false;
        {
            let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer()) else {
                return;
            };
            let sprite_views = renderer.block_sprite_views();
            if sprite_views.is_empty() {
                return;
            }
            let sprite_gen = renderer.sprite_views_generation();
            let split = renderer.sprite_split();
            let sampler = renderer.block_sprite_sampler();

            if gpu.schematic_preview.is_none() {
                let pass = SchematicPreviewPass::new(
                    device,
                    &mut gpu.egui_renderer,
                    sprite_views,
                    sampler,
                    split,
                    sprite_gen,
                );
                self.state.schematic_preview.primary_texture_id = Some(pass.primary_texture_id());
                self.state.schematic_preview.needs_render = true;
                gpu.schematic_sprite_gen = sprite_gen;
                gpu.schematic_preview = Some(pass);
            } else if gpu.schematic_sprite_gen != sprite_gen {
                if let Some(pass) = &mut gpu.schematic_preview {
                    pass.sync_sprite_views(device, sprite_views, sampler, split, sprite_gen);
                    pass.clear_thumbnails(&mut gpu.egui_renderer);
                    self.state.schematic_preview.primary_texture_id =
                        Some(pass.primary_texture_id());
                }
                if let (Some(ep), Some(atlas_tex)) =
                    (&mut gpu.entity_preview, renderer.entity_atlas_texture())
                {
                    ep.sync_atlas(device, atlas_tex);
                    ep.clear_item_thumbnails(&mut gpu.egui_renderer);
                }
                if let (Some(anim_stage), Some(atlas_tex)) =
                    (&mut gpu.anim_stage, renderer.entity_atlas_texture())
                {
                    let atlas_view =
                        atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    anim_stage.sync_entity_atlas(device, &atlas_view);
                    gpu.anim_stage_atlas_gen = sprite_gen;
                    self.state.anim_stage.needs_render = true;
                }
                gpu.schematic_sprite_gen = sprite_gen;
                reloaded_pack = true;
            }
        }

        if reloaded_pack {
            self.schematic_preview_mesh_cache.clear();
            self.state.schematic_preview.thumbnails.clear();
            self.state.schematic_preview.pending_thumbnails.clear();
            self.state.schematic_preview.needs_render = true;

            self.item_preview_mesh_cache.clear();
            self.state.item_preview.thumbnails.clear();
            self.state.item_preview.pending_thumbnails.clear();
            self.state.item_preview.needs_render = true;
            self.refresh_phase2_catalogs(bridge, true);
        }

        // Sync active primary schematic preview key even before the Schematics panel renders
        let rot = self.state.voxel.schematic_rotation % 4;
        let flip_x = self.state.voxel.schematic_flip_x;
        let flip_z = self.state.voxel.schematic_flip_z;
        if let Some(selected_schem) = self.state.schematics.selected_schematic() {
            let key = schematic_preview_key(selected_schem, rot, flip_x, flip_z);
            self.state.schematic_preview.sync_active_key(key.clone());

            if self.state.schematic_preview.needs_render {
                let registry = bridge.block_registry();
                let (_, render_assets, tables) = bridge.assets_and_tables();
                let mesh = self
                    .schematic_preview_mesh_cache
                    .entry(key)
                    .or_insert_with(|| {
                        build_schematic_preview_mesh(
                            selected_schem,
                            rot,
                            flip_x,
                            flip_z,
                            registry,
                            render_assets,
                            tables,
                        )
                    });
                if let Some(gpu) = &mut self.gpu
                    && let Some(pass) = &mut gpu.schematic_preview
                {
                    pass.render_primary(
                        device,
                        queue,
                        mesh,
                        self.state.schematic_preview.orbit_yaw,
                        self.state.schematic_preview.orbit_pitch,
                        self.state.schematic_preview.zoom,
                    );
                    self.state.schematic_preview.primary_texture_id =
                        Some(pass.primary_texture_id());
                    self.state.schematic_preview.needs_render = false;
                }
            }
        }

        // Lazily render up to 4 queued 80×80 library thumbnails per frame
        let mut thumb_budget = 0usize;
        while thumb_budget < 4 && !self.state.schematic_preview.pending_thumbnails.is_empty() {
            let thumb_key = self.state.schematic_preview.pending_thumbnails.remove(0);
            if self.state.schematic_preview.thumbnails.contains_key(&thumb_key) {
                continue;
            }
            let Some(schem_idx) = self
                .state
                .schematics
                .items
                .iter()
                .position(|s| schematic_thumb_key(s) == thumb_key)
            else {
                continue;
            };
            let registry = bridge.block_registry();
            let (_, render_assets, tables) = bridge.assets_and_tables();
            let schem = &self.state.schematics.items[schem_idx];
            let mesh = self
                .schematic_preview_mesh_cache
                .entry(thumb_key.clone())
                .or_insert_with(|| {
                    build_schematic_preview_mesh(
                        schem,
                        0,
                        false,
                        false,
                        registry,
                        render_assets,
                        tables,
                    )
                });
            if let Some(gpu) = &mut self.gpu
                && let Some(pass) = &mut gpu.schematic_preview
            {
                let tid = pass.render_thumbnail(
                    device,
                    queue,
                    &mut gpu.egui_renderer,
                    &thumb_key,
                    mesh,
                );
                self.state
                    .schematic_preview
                    .thumbnails
                    .insert(thumb_key, tid);
            }
            thumb_budget += 1;
        }
    }

    /// Lazily scans `<resources_dir>/data/minecraft/structure/**/*.nbt` once (filenames only,
    /// zero `.nbt` bytes read at scan time) so the Vanilla MC 26.3 structure browser is populated.
    fn ensure_vanilla_structures_scanned(&mut self, bridge: &StudioGameBridge<'_, '_>) {
        if self.vanilla_structures_scanned {
            return;
        }
        self.state.schematic_studio.vanilla_structures =
            scan_vanilla_structures_dir(bridge.resources_dir());
        self.vanilla_structures_scanned = true;
    }

    /// Imports a Vanilla Minecraft 26.3 `.nbt` structure from `path`, selects it in
    /// `state.schematics`, syncs `SchematicStudio`, and optionally opens & focuses
    /// `StudioTab::SchematicStudio`.
    fn load_vanilla_structure_from_path(&mut self, path: &Path, open_in_studio: bool) -> bool {
        match Schematic::import_from_path(path) {
            Ok(schem) => {
                let name = schem.name.clone();
                let id = schem.id.clone();
                let [sx, sy, sz] = schem.size;
                let blocks = schem.block_count();
                let idx = self
                    .state
                    .schematics
                    .add_or_replace_with_scope(schem, SchematicScope::VanillaStructure);
                self.state.schematics.selected = Some(idx);

                let prefix = format!("{id}|");
                self.schematic_preview_mesh_cache
                    .retain(|k, _| !k.starts_with(&prefix));
                self.state
                    .schematic_preview
                    .thumbnails
                    .retain(|k, _| !k.starts_with(&prefix));
                self.state
                    .schematic_preview
                    .pending_thumbnails
                    .retain(|k| !k.starts_with(&prefix));
                self.state.schematic_preview.needs_render = true;

                let was_same_active =
                    self.state.schematic_studio.active_schematic_id.as_deref() == Some(id.as_str());
                sync_studio_to_selected_schematic(&mut self.state);
                if was_same_active {
                    self.state.schematic_studio.mark_full_rebuild();
                } else {
                    self.state.schematic_studio.needs_render = true;
                }
                if open_in_studio {
                    self.state.pending_open_schematic_studio = true;
                }
                self.audio.play(StudioSfx::TriggerChime);
                self.state.status_message = format!(
                    "Loaded Vanilla structure '{name}' ({sx}×{sy}×{sz}, {blocks} blocks)"
                );
                true
            }
            Err(err) => {
                eprintln!(
                    "[studio-engine] Failed to load vanilla structure {}: {err}",
                    path.display()
                );
                self.state.status_message = format!(
                    "Failed to load vanilla structure {}: {err}",
                    path.display()
                );
                false
            }
        }
    }

    /// Updates Horizon's dedicated resizable GPU [`SchematicStagePass`] for
    /// `StudioTab::SchematicStudio` with incremental `16×16×16` sub-chunk meshing,
    /// pack-reload synchronization, and Workbench thumbnail cache invalidation.
    fn update_schematic_stage_pass(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        {
            let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer()) else {
                return;
            };
            let sprite_views = renderer.block_sprite_views();
            if sprite_views.is_empty() {
                return;
            }
            let sprite_gen = renderer.sprite_views_generation();
            let split = renderer.sprite_split();
            let sampler = renderer.block_sprite_sampler();

            if gpu.schematic_stage.is_none() {
                let stage = SchematicStagePass::new(
                    device,
                    &mut gpu.egui_renderer,
                    sprite_views,
                    sampler,
                    split,
                    sprite_gen,
                );
                self.state.schematic_studio.texture_id = Some(stage.texture_id());
                self.state.schematic_studio.needs_render = true;
                gpu.schematic_stage_sprite_gen = sprite_gen;
                self.schematic_stage_revision = u64::MAX;
                gpu.schematic_stage = Some(stage);
            } else if gpu.schematic_stage_sprite_gen != sprite_gen {
                if let Some(stage) = &mut gpu.schematic_stage {
                    stage.sync_sprite_views(device, sprite_views, sampler, split, sprite_gen);
                    self.state.schematic_studio.texture_id = Some(stage.texture_id());
                }
                gpu.schematic_stage_sprite_gen = sprite_gen;
                self.schematic_stage_revision = u64::MAX;
                self.state.schematic_studio.dirty_subchunks.clear();
                self.state.schematic_studio.needs_render = true;
            }
        }

        let is_visible = self.state.schematic_studio.is_visible_this_frame;
        let opening_now = self.state.pending_open_schematic_studio;
        if !is_visible && !opening_now && !self.state.schematic_studio.needs_render {
            return;
        }

        let [req_w, req_h] = self.state.schematic_studio.viewport_px;
        let clamped_size = clamp_stage_size(req_w, req_h);
        if let Some(gpu) = &mut self.gpu
            && let Some(stage) = &mut gpu.schematic_stage
        {
            if stage.size() != clamped_size {
                stage.ensure_size(
                    device,
                    &mut gpu.egui_renderer,
                    clamped_size[0],
                    clamped_size[1],
                );
                self.state.schematic_studio.needs_render = true;
            }
            self.state.schematic_studio.texture_id = Some(stage.texture_id());
        }

        let active_idx = resolve_active_schematic_index(&mut self.state);
        if let Some(idx) = active_idx {
            let active_id = self.state.schematics.items[idx].id.clone();
            let active_changed =
                self.schematic_stage_active_id.as_deref() != Some(active_id.as_str());
            let rev_changed = self.state.schematic_studio.revision != self.schematic_stage_revision;

            if active_changed || rev_changed {
                let was_edit_of_current =
                    !active_changed && self.schematic_stage_revision != u64::MAX;
                let force_full = active_changed
                    || self.schematic_stage_revision == u64::MAX
                    || self.state.schematic_studio.dirty_subchunks.is_empty();
                let dirty_chunks = if force_full {
                    self.state.schematic_studio.dirty_subchunks.clear();
                    None
                } else {
                    Some(std::mem::take(
                        &mut self.state.schematic_studio.dirty_subchunks,
                    ))
                };

                let registry = bridge.block_registry();
                let (_, render_assets, tables) = bridge.assets_and_tables();
                let schem = &self.state.schematics.items[idx];
                if let Some(gpu) = &mut self.gpu
                    && let Some(stage) = &mut gpu.schematic_stage
                {
                    if let Some(dirty) = dirty_chunks {
                        stage.rebuild_dirty_subchunks(
                            device,
                            schem,
                            &dirty,
                            registry,
                            render_assets,
                            tables,
                        );
                    } else {
                        stage.rebuild_all(device, schem, registry, render_assets, tables);
                    }
                    let (blocks, tris) = stage.stats();
                    self.state.schematic_studio.stats_blocks = blocks;
                    self.state.schematic_studio.stats_triangles = tris;
                }

                self.schematic_stage_revision = self.state.schematic_studio.revision;
                self.schematic_stage_active_id = Some(active_id.clone());
                self.state.schematic_studio.needs_render = true;

                if was_edit_of_current {
                    let prefix = format!("{active_id}|");
                    self.schematic_preview_mesh_cache
                        .retain(|k, _| !k.starts_with(&prefix));
                    self.state
                        .schematic_preview
                        .thumbnails
                        .retain(|k, _| !k.starts_with(&prefix));
                    self.state
                        .schematic_preview
                        .pending_thumbnails
                        .retain(|k| !k.starts_with(&prefix));
                    self.state.schematic_preview.needs_render = true;
                }
            }
        } else if let Some(gpu) = &mut self.gpu
            && let Some(stage) = &mut gpu.schematic_stage
            && (self.schematic_stage_active_id.is_some() || stage.subchunk_count() > 0)
        {
            stage.clear_geometry();
            self.schematic_stage_active_id = None;
            self.schematic_stage_revision = self.state.schematic_studio.revision;
            self.state.schematic_studio.stats_blocks = 0;
            self.state.schematic_studio.stats_triangles = 0;
            self.state.schematic_studio.needs_render = true;
        }

        let highlight_hash = self.state.schematic_studio.highlight_material_hash();
        let should_render = (is_visible || opening_now)
            && (self.state.schematic_studio.needs_render || highlight_hash != 0);
        if should_render {
            let layer_mode = match self.state.schematic_studio.layer_mode {
                BlueprintLayerMode::All => StageLayerMode::All,
                BlueprintLayerMode::UpTo => StageLayerMode::UpTo,
                BlueprintLayerMode::Single => StageLayerMode::Single,
            };
            let active_schem = active_idx.and_then(|i| self.state.schematics.items.get(i));
            let overlay_boxes: Vec<StageOverlayBox> = self
                .state
                .schematic_studio
                .overlay_boxes(active_schem)
                .into_iter()
                .map(|b| StageOverlayBox {
                    min: b.min,
                    max: b.max,
                    color: b.color,
                    on_top: b.on_top,
                })
                .collect();
            let params = SchematicStageRenderParams {
                target: self.state.schematic_studio.target,
                yaw: self.state.schematic_studio.yaw,
                pitch: self.state.schematic_studio.pitch,
                distance: self.state.schematic_studio.distance,
                fov_deg: self.state.schematic_studio.fov_deg,
                layer_mode,
                active_layer_y: self
                    .state
                    .schematic_studio
                    .active_layer
                    .min(i32::MAX as u32) as i32,
                ghost_below: self.state.schematic_studio.ghost_below,
                highlight_material_hash: highlight_hash,
                pulse_time_s: self.elapsed_time,
                subarea_bounds: self.state.schematic_studio.normalized_subarea(),
                overlay_boxes,
            };

            if let Some(gpu) = &mut self.gpu
                && let Some(stage) = &mut gpu.schematic_stage
            {
                stage.render(device, queue, &params);
                self.state.schematic_studio.texture_id = Some(stage.texture_id());
                if is_visible {
                    self.state.schematic_studio.needs_render = false;
                }
            }
        }

        if self.schematic_studio_cli_applied
            && is_visible
            && !self.state.schematic_studio.needs_render
            && self.gpu.as_ref().is_some_and(|gpu| {
                gpu.schematic_stage
                    .as_ref()
                    .is_some_and(|stage| stage.size() == clamped_size)
            })
        {
            self.schematic_studio_settled_frames =
                self.schematic_studio_settled_frames.saturating_add(1);
        }
    }

    /// Updates Horizon's dedicated resizable GPU [`AnimationStagePass`] for
    /// `AnimateStageMode::ClipStudio` and `AnimateStageMode::Moveset`, rendering skinned
    /// Minecraft humanoids, live posed Minecraft 26.3 mobs (`bridge.entity_posed_mesh`),
    /// custom `.bbmodel` rigs, 3D held weapons/armor, the fighting Test Dummy, skeleton sticks,
    /// active Hitbox/Hurtbox OBBs, and the pulsing cyan Cancel Window ground ring.
    fn update_animation_stage_pass(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        {
            let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer()) else {
                return;
            };
            let Some(atlas_tex) = renderer.entity_atlas_texture() else {
                return;
            };
            let atlas_gen = renderer.sprite_views_generation();

            if gpu.anim_stage.is_none() {
                let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
                let stage = AnimationStagePass::new(
                    device,
                    queue,
                    &mut gpu.egui_renderer,
                    &atlas_view,
                    (
                        &self.skin_atlas.pixels,
                        self.skin_atlas.width,
                        self.skin_atlas.height,
                    ),
                );
                self.state.anim_stage.texture_id = Some(stage.texture_id());
                self.state.anim_stage.needs_render = true;
                gpu.anim_stage_atlas_gen = atlas_gen;
                gpu.anim_stage_skin_gen = self.skin_atlas_gen;
                gpu.anim_stage = Some(stage);
            } else if let Some(stage) = &mut gpu.anim_stage {
                if gpu.anim_stage_atlas_gen != atlas_gen {
                    let atlas_view =
                        atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());
                    stage.sync_entity_atlas(device, &atlas_view);
                    gpu.anim_stage_atlas_gen = atlas_gen;
                    self.state.anim_stage.needs_render = true;
                }
                if gpu.anim_stage_skin_gen != self.skin_atlas_gen {
                    stage.sync_skin_atlas(
                        device,
                        queue,
                        &self.skin_atlas.pixels,
                        self.skin_atlas.width,
                        self.skin_atlas.height,
                    );
                    gpu.anim_stage_skin_gen = self.skin_atlas_gen;
                    self.state.anim_stage.needs_render = true;
                }
                self.state.anim_stage.texture_id = Some(stage.texture_id());
            }
        }

        let is_visible = self.state.anim_stage.is_visible_this_frame;
        let stage_mode = self.state.anim_stage.mode;
        if stage_mode == AnimateStageMode::Scene && !is_visible {
            return;
        }
        if !is_visible && !self.state.anim_stage.needs_render {
            return;
        }

        let [vp_w, vp_h] = self.state.anim_stage.viewport_px;
        let clamped_size = clamp_anim_stage_size(vp_w, vp_h);
        if let Some(gpu) = &mut self.gpu
            && let Some(stage) = &mut gpu.anim_stage
        {
            if stage.size() != clamped_size {
                stage.ensure_size(
                    device,
                    &mut gpu.egui_renderer,
                    clamped_size[0],
                    clamped_size[1],
                );
                self.state.anim_stage.needs_render = true;
            }
            self.state.anim_stage.texture_id = Some(stage.texture_id());
        }

        let cancel_ring_radius = if self.state.anim_stage.show_cancel_ring
            && self.state.anim_stage.in_cancel_window
        {
            1.05
        } else {
            0.0
        };
        let keep_animating = match stage_mode {
            AnimateStageMode::ClipStudio => {
                self.state.anim_stage.playing || cancel_ring_radius > 0.0
            }
            AnimateStageMode::Moveset => {
                self.state.anim_stage.arena_running
                    || cancel_ring_radius > 0.0
                    || self.state.anim_stage.camera_shake_s > 0.0
            }
            AnimateStageMode::Scene => false,
        };
        let should_render =
            self.state.anim_stage.needs_render || (is_visible && keep_animating);

        if should_render {
            enum OwnedStageTex {
                EntityAtlas,
                SkinAtlas,
                CustomRgba {
                    key: String,
                    width: u32,
                    height: u32,
                    rgba: Vec<u8>,
                },
            }
            struct OwnedStageBatch {
                verts: Vec<horizon_client_render::mesher::Vertex>,
                texture: OwnedStageTex,
                model_matrix: Mat4,
                tint: [f32; 4],
                emissive_flash: f32,
            }

            let mut owned_batches: Vec<OwnedStageBatch> = Vec::with_capacity(6);
            let mut obb_wires: Vec<StageObbWire> = Vec::with_capacity(8);
            let mut lines: Vec<StageLine> = Vec::with_capacity(128);

            let (fighter_bones, fighter_parts) = self
                .state
                .anim_stage
                .evaluate_stage_fighter_rig(&self.state.clip_library);
            let fighter_skin = self
                .state
                .anim_stage
                .preview_actor_skin
                .trim()
                .to_ascii_lowercase();
            let sel_bone_id =
                AnimationClip::bone_from_name(&self.state.anim_stage.selected_bone);
            let mut rendered_humanoid_rig = false;

            match stage_mode {
                AnimateStageMode::ClipStudio | AnimateStageMode::Scene => {
                    let active_clip = self
                        .state
                        .anim_stage
                        .active_clip(&self.state.clip_library)
                        .cloned();
                    let target = active_clip
                        .as_ref()
                        .map(|c| c.target.clone())
                        .unwrap_or(ClipTargetKind::Humanoid7);
                    let clip_t = self.state.anim_stage.clip_time_s;

                    let mut emit_humanoid_fighter = false;
                    match target {
                        ClipTargetKind::Humanoid7 => {
                            emit_humanoid_fighter = true;
                        }
                        ClipTargetKind::McMob { kind } => {
                            let mob_kind = if kind.trim().is_empty() {
                                self.state.anim_stage.preview_mob_kind.clone()
                            } else {
                                kind
                            };
                            let pose = build_clip_mob_pose(active_clip.as_ref(), clip_t);
                            if let Some((verts, bmin, _bmax)) =
                                bridge.entity_posed_mesh(&mob_kind, pose)
                            {
                                let y_shift = if bmin[1].is_finite() { -bmin[1] } else { 0.0 };
                                owned_batches.push(OwnedStageBatch {
                                    verts,
                                    texture: OwnedStageTex::EntityAtlas,
                                    model_matrix: Mat4::from_translation(Vec3::new(
                                        0.0, y_shift, 0.0,
                                    )),
                                    tint: [1.0; 4],
                                    emissive_flash: 0.0,
                                });
                            } else {
                                emit_humanoid_fighter = true;
                            }
                        }
                        ClipTargetKind::BbModel { model_name } => {
                            let placed_idx = self
                                .state
                                .custom_models
                                .iter()
                                .position(|m| {
                                    !model_name.trim().is_empty()
                                        && m.model.name.eq_ignore_ascii_case(model_name.trim())
                                })
                                .or_else(|| {
                                    self.state
                                        .anim_stage
                                        .preview_bbmodel_idx
                                        .filter(|&i| i < self.state.custom_models.len())
                                })
                                .or_else(|| (!self.state.custom_models.is_empty()).then_some(0));

                            if let Some(idx) = placed_idx {
                                let placed = self.state.custom_models[idx].clone();
                                let mut bone_overrides = BTreeMap::new();
                                let mut root_off = Vec3::ZERO;
                                if let Some(clip) = &active_clip {
                                    root_off = clip.sample_root_offset(clip_t);
                                    for (bname, tr) in &clip.tracks {
                                        let rot = tr.sample_rot(clip_t);
                                        if rot.length_squared() > 1e-6 {
                                            bone_overrides.insert(bname.clone(), rot);
                                        }
                                    }
                                }
                                let cubes =
                                    placed.model.evaluate(root_off, Vec3::ZERO, &bone_overrides);
                                if !cubes.is_empty() {
                                    let mut verts = Vec::with_capacity(cubes.len() * 24);
                                    let tex = if let Some(emb) = &placed.model.embedded_texture
                                        && cubes.iter().all(|c| c.face_uvs.is_some())
                                    {
                                        let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
                                        for cube in &cubes {
                                            if let Some(uvs) = cube.face_uvs {
                                                push_entity_box_uv(
                                                    &mut verts,
                                                    cube.world_matrix,
                                                    cube.size,
                                                    Vec3::ZERO,
                                                    uvs,
                                                    white_rgba,
                                                    crate::overlay_geometry::FULL_BRIGHT_LIGHT,
                                                );
                                            }
                                        }
                                        OwnedStageTex::CustomRgba {
                                            key: format!("bbmodel:{}", placed.model.name),
                                            width: emb.width,
                                            height: emb.height,
                                            rgba: emb.rgba.clone(),
                                        }
                                    } else {
                                        let mut additive = Vec::new();
                                        push_bbmodel_shaded_cubes(
                                            &mut verts,
                                            &mut additive,
                                            &cubes,
                                            [0.0, 0.0, 1.0, 1.0],
                                            Vec3::ZERO,
                                            None,
                                            1.0,
                                        );
                                        OwnedStageTex::CustomRgba {
                                            key: "__studio_stage_white_1x1".to_owned(),
                                            width: 1,
                                            height: 1,
                                            rgba: vec![255, 255, 255, 255],
                                        }
                                    };
                                    if !verts.is_empty() {
                                        let (bmin, _) = compute_preview_mesh_bounds(&verts);
                                        let y_shift = if bmin[1].is_finite() && bmin[1] < -0.005 {
                                            -bmin[1]
                                        } else {
                                            0.0
                                        };
                                        owned_batches.push(OwnedStageBatch {
                                            verts,
                                            texture: tex,
                                            model_matrix: Mat4::from_translation(Vec3::new(
                                                0.0, y_shift, 0.0,
                                            )),
                                            tint: [1.0; 4],
                                            emissive_flash: 0.0,
                                        });
                                    } else {
                                        emit_humanoid_fighter = true;
                                    }
                                } else {
                                    emit_humanoid_fighter = true;
                                }
                            } else {
                                emit_humanoid_fighter = true;
                            }
                        }
                        ClipTargetKind::GenericProp => {
                            let placed_idx = self
                                .state
                                .anim_stage
                                .preview_bbmodel_idx
                                .filter(|&i| i < self.state.custom_models.len())
                                .or_else(|| (!self.state.custom_models.is_empty()).then_some(0));
                            if let Some(idx) = placed_idx {
                                let placed = self.state.custom_models[idx].clone();
                                let mut bone_overrides = BTreeMap::new();
                                let mut root_off = Vec3::ZERO;
                                if let Some(clip) = &active_clip {
                                    root_off = clip.sample_root_offset(clip_t);
                                    for (bname, tr) in &clip.tracks {
                                        let rot = tr.sample_rot(clip_t);
                                        if rot.length_squared() > 1e-6 {
                                            bone_overrides.insert(bname.clone(), rot);
                                        }
                                    }
                                }
                                let cubes =
                                    placed.model.evaluate(root_off, Vec3::ZERO, &bone_overrides);
                                let mut verts = Vec::with_capacity(cubes.len() * 24);
                                let mut additive = Vec::new();
                                push_bbmodel_shaded_cubes(
                                    &mut verts,
                                    &mut additive,
                                    &cubes,
                                    [0.0, 0.0, 1.0, 1.0],
                                    Vec3::ZERO,
                                    None,
                                    1.0,
                                );
                                if !verts.is_empty() {
                                    let (bmin, _) = compute_preview_mesh_bounds(&verts);
                                    let y_shift = if bmin[1].is_finite() && bmin[1] < -0.005 {
                                        -bmin[1]
                                    } else {
                                        0.0
                                    };
                                    owned_batches.push(OwnedStageBatch {
                                        verts,
                                        texture: OwnedStageTex::CustomRgba {
                                            key: "__studio_stage_white_1x1".to_owned(),
                                            width: 1,
                                            height: 1,
                                            rgba: vec![255, 255, 255, 255],
                                        },
                                        model_matrix: Mat4::from_translation(Vec3::new(
                                            0.0, y_shift, 0.0,
                                        )),
                                        tint: [1.0; 4],
                                        emissive_flash: 0.0,
                                    });
                                } else {
                                    emit_humanoid_fighter = true;
                                }
                            } else {
                                emit_humanoid_fighter = true;
                            }
                        }
                    }

                    if emit_humanoid_fighter {
                        rendered_humanoid_rig = true;
                        let mut verts = Vec::with_capacity(fighter_parts.len() * 24);
                        let mut glow = Vec::new();
                        build_skinned_actor_vertices(
                            &mut verts,
                            &mut glow,
                            &fighter_parts,
                            &fighter_skin,
                            &self.skin_atlas,
                            sel_bone_id,
                            Vec3::ZERO,
                            None,
                            clip_t,
                        );
                        // Attach any equipped 3D armor / held items from the first matching scene actor
                        let matching_equip = self
                            .state
                            .sequence
                            .actors
                            .first()
                            .filter(|a| {
                                !a.equipment.is_empty()
                                    && a.skin_name.eq_ignore_ascii_case(&fighter_skin)
                            })
                            .map(|a| a.equipment.clone());
                        if let Some(equip) = matching_equip {
                            build_actor_armor_vertices(
                                &mut verts,
                                &fighter_bones,
                                &equip,
                                self.skin_atlas.white_uv_rect(),
                                Vec3::ZERO,
                            );
                            if let Some(head_id) = equip.head.as_deref()
                                && is_non_helmet_head_item(head_id)
                                && let Some(head_bone) =
                                    fighter_bones.iter().find(|b| b.id == BoneId::Head)
                            {
                                let norm = normalize_item_id(head_id);
                                if let Some(mesh) = self.resolve_item_preview_mesh(bridge, &norm) {
                                    let head_mat = head_mounted_item_world_matrix(
                                        head_bone,
                                        mesh.bounds_min,
                                        mesh.bounds_max,
                                    );
                                    let mut item_verts = Vec::with_capacity(mesh.verts.len());
                                    push_transformed_item_mesh(
                                        &mut item_verts,
                                        &mesh.verts,
                                        head_mat,
                                        Vec3::ZERO,
                                    );
                                    if !item_verts.is_empty() {
                                        owned_batches.push(OwnedStageBatch {
                                            verts: item_verts,
                                            texture: OwnedStageTex::EntityAtlas,
                                            model_matrix: Mat4::IDENTITY,
                                            tint: [1.0; 4],
                                            emissive_flash: 0.0,
                                        });
                                    }
                                }
                            }
                            for (slot_item, bone_id, is_offhand) in [
                                (equip.main_hand.as_deref(), BoneId::RightArm, false),
                                (equip.off_hand.as_deref(), BoneId::LeftArm, true),
                            ] {
                                if let Some(item_id) = slot_item
                                    && let Some(arm_bone) =
                                        fighter_bones.iter().find(|b| b.id == bone_id)
                                {
                                    let norm = normalize_item_id(item_id);
                                    if let Some(mesh) =
                                        self.resolve_item_preview_mesh(bridge, &norm)
                                    {
                                        let local_mat = held_item_local_matrix(
                                            &norm,
                                            mesh.bounds_min,
                                            mesh.bounds_max,
                                            is_offhand,
                                        );
                                        let world_mat =
                                            arm_bone.hand_socket_world_matrix() * local_mat;
                                        let mut item_verts = Vec::with_capacity(mesh.verts.len());
                                        push_transformed_item_mesh(
                                            &mut item_verts,
                                            &mesh.verts,
                                            world_mat,
                                            Vec3::ZERO,
                                        );
                                        if !item_verts.is_empty() {
                                            owned_batches.push(OwnedStageBatch {
                                                verts: item_verts,
                                                texture: OwnedStageTex::EntityAtlas,
                                                model_matrix: Mat4::IDENTITY,
                                                tint: [1.0; 4],
                                                emissive_flash: 0.0,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        if !verts.is_empty() {
                            owned_batches.push(OwnedStageBatch {
                                verts,
                                texture: OwnedStageTex::SkinAtlas,
                                model_matrix: Mat4::IDENTITY,
                                tint: [1.0; 4],
                                emissive_flash: 0.0,
                            });
                        }
                    }
                }
                AnimateStageMode::Moveset => {
                    rendered_humanoid_rig = true;
                    // 1. Fighter humanoid mesh (already translated to `fighter_pos` by `evaluate_stage_fighter_rig`)
                    let mut fighter_verts = Vec::with_capacity(fighter_parts.len() * 24);
                    let mut fighter_glow = Vec::new();
                    build_skinned_actor_vertices(
                        &mut fighter_verts,
                        &mut fighter_glow,
                        &fighter_parts,
                        &fighter_skin,
                        &self.skin_atlas,
                        None,
                        Vec3::ZERO,
                        None,
                        self.state.anim_stage.pulse_time_s,
                    );
                    if !fighter_verts.is_empty() {
                        owned_batches.push(OwnedStageBatch {
                            verts: fighter_verts,
                            texture: OwnedStageTex::SkinAtlas,
                            model_matrix: Mat4::IDENTITY,
                            tint: [1.0; 4],
                            emissive_flash: 0.0,
                        });
                    }

                    // 2. Equip a 3D `minecraft:diamond_sword` in the Fighter's `RightArm` hand socket
                    if let Some(right_arm) = fighter_bones.iter().find(|b| b.id == BoneId::RightArm)
                        && let Some(sword_mesh) =
                            self.resolve_item_preview_mesh(bridge, "minecraft:diamond_sword")
                    {
                        let local_mat = held_item_local_matrix(
                            "minecraft:diamond_sword",
                            sword_mesh.bounds_min,
                            sword_mesh.bounds_max,
                            false,
                        );
                        let world_mat = right_arm.hand_socket_world_matrix() * local_mat;
                        let mut sword_verts = Vec::with_capacity(sword_mesh.verts.len());
                        push_transformed_item_mesh(
                            &mut sword_verts,
                            &sword_mesh.verts,
                            world_mat,
                            Vec3::ZERO,
                        );
                        if !sword_verts.is_empty() {
                            owned_batches.push(OwnedStageBatch {
                                verts: sword_verts,
                                texture: OwnedStageTex::EntityAtlas,
                                model_matrix: Mat4::IDENTITY,
                                tint: [1.0; 4],
                                emissive_flash: 0.0,
                            });
                        }
                    }

                    // 3. Contrasting skinned Test Dummy at `dummy.position` rotated 180 deg around Y
                    let dummy_skin = if fighter_skin == "alex" {
                        "steve"
                    } else {
                        "alex"
                    };
                    let (_, dummy_palette) = rig_palette_for_skin(dummy_skin);
                    let dummy_rig = RigTrack {
                        name: "TestDummy".to_owned(),
                        skin_name: dummy_skin.to_owned(),
                        palette: dummy_palette,
                        bendable_limbs: true,
                        ..Default::default()
                    };
                    let dummy_rots = build_dummy_hitstun_pose(
                        self.state.anim_stage.dummy.hitstun_s,
                        self.state.anim_stage.pulse_time_s,
                    );
                    let (_dummy_bones, dummy_parts) =
                        dummy_rig.evaluate_from_clip_pose(&dummy_rots, Vec3::ZERO);
                    let mut dummy_verts = Vec::with_capacity(dummy_parts.len() * 24);
                    let mut dummy_glow = Vec::new();
                    build_skinned_actor_vertices(
                        &mut dummy_verts,
                        &mut dummy_glow,
                        &dummy_parts,
                        dummy_skin,
                        &self.skin_atlas,
                        None,
                        Vec3::ZERO,
                        None,
                        self.state.anim_stage.pulse_time_s,
                    );
                    if !dummy_verts.is_empty() {
                        let flash = (self.state.anim_stage.dummy.hurt_flash_s / 0.18).clamp(0.0, 1.0);
                        let dummy_mat = Mat4::from_translation(self.state.anim_stage.dummy.position)
                            * Mat4::from_rotation_y(std::f32::consts::PI);
                        owned_batches.push(OwnedStageBatch {
                            verts: dummy_verts,
                            texture: OwnedStageTex::SkinAtlas,
                            model_matrix: dummy_mat,
                            tint: [1.0, 1.0 - 0.65 * flash, 1.0 - 0.65 * flash, 1.0],
                            emissive_flash: flash * 0.75,
                        });
                    }
                }
            }

            // 3D Skeleton sticks & joint diamonds in Clip Studio
            if stage_mode == AnimateStageMode::ClipStudio
                && self.state.anim_stage.show_skeleton
                && rendered_humanoid_rig
            {
                let stick_col = [0.68, 0.80, 0.96, 0.88];
                let sel_col = [1.0, 0.82, 0.22, 0.98];
                let joint_col = [0.28, 0.88, 0.98, 0.92];
                for bone in &fighter_bones {
                    if let Some(parent) = bone.parent_pivot {
                        lines.push(StageLine {
                            a: parent,
                            b: bone.world_pivot,
                            color: stick_col,
                            on_top: true,
                        });
                    }
                    if let Some(mid) = bone.mid_joint {
                        lines.push(StageLine {
                            a: bone.world_pivot,
                            b: mid,
                            color: stick_col,
                            on_top: true,
                        });
                        if let Some(end) = bone.end_effector {
                            lines.push(StageLine {
                                a: mid,
                                b: end,
                                color: stick_col,
                                on_top: true,
                            });
                        }
                    } else if let Some(end) = bone.end_effector {
                        lines.push(StageLine {
                            a: bone.world_pivot,
                            b: end,
                            color: stick_col,
                            on_top: true,
                        });
                    }
                    let is_selected = sel_bone_id == Some(bone.id);
                    append_stage_joint_diamond(
                        bone.world_pivot,
                        if is_selected { 0.075 } else { 0.048 },
                        if is_selected { sel_col } else { joint_col },
                        true,
                        &mut lines,
                    );
                }
            }

            // Active Hitbox OBB cages (vivid crimson, always on top)
            if self.state.anim_stage.show_hitboxes {
                let fighter_origin = if stage_mode == AnimateStageMode::Moveset {
                    self.state.anim_stage.fighter_pos
                } else {
                    Vec3::ZERO
                };
                for win in &self.state.anim_stage.active_hitboxes {
                    if let AnimWindowKind::Hitbox {
                        bone,
                        offset,
                        half_extents,
                        ..
                    } = &win.kind
                    {
                        let bone_mat = resolve_anim_stage_bone_matrix(
                            &fighter_bones,
                            bone,
                            fighter_origin,
                        );
                        let (_scale, rot, _trans) = if bone_mat.determinant().abs() > 1e-6 {
                            bone_mat.to_scale_rotation_translation()
                        } else {
                            (Vec3::ONE, Quat::IDENTITY, fighter_origin)
                        };
                        let center = bone_mat.transform_point3(Vec3::from_array(*offset));
                        obb_wires.push(StageObbWire {
                            center,
                            half_extents: Vec3::from_array(*half_extents),
                            rotation: rot,
                            color: [1.0, 0.20, 0.28, 0.95],
                            on_top: true,
                        });
                    }
                }
            }

            // Hurtbox OBB cages for Fighter and Moveset Test Dummy
            if self.state.anim_stage.show_hurtboxes {
                let root_pos = fighter_bones
                    .iter()
                    .find(|b| b.id == BoneId::Root)
                    .map(|b| b.world_pivot)
                    .unwrap_or(if stage_mode == AnimateStageMode::Moveset {
                        self.state.anim_stage.fighter_pos
                    } else {
                        Vec3::ZERO
                    });
                let (fighter_hb_col, fighter_hb_ontop) = if self.state.anim_stage.invulnerable {
                    ([1.0, 0.84, 0.20, 0.95], true)
                } else if self.state.anim_stage.guarding || self.state.anim_stage.parrying {
                    ([0.24, 0.88, 1.0, 0.92], true)
                } else {
                    ([0.24, 0.88, 0.54, 0.78], false)
                };
                obb_wires.push(StageObbWire {
                    center: Vec3::new(root_pos.x, root_pos.y + 0.92, root_pos.z),
                    half_extents: Vec3::new(0.34, 0.92, 0.34),
                    rotation: Quat::IDENTITY,
                    color: fighter_hb_col,
                    on_top: fighter_hb_ontop,
                });

                if stage_mode == AnimateStageMode::Moveset {
                    let (d_min, d_max) = self.state.anim_stage.dummy.hurtbox_aabb();
                    let dummy_flashing = self.state.anim_stage.dummy.hurt_flash_s > 0.0;
                    obb_wires.push(StageObbWire {
                        center: (d_min + d_max) * 0.5,
                        half_extents: (d_max - d_min) * 0.5,
                        rotation: Quat::IDENTITY,
                        color: if dummy_flashing {
                            [1.0, 0.28, 0.32, 0.95]
                        } else {
                            [0.36, 0.88, 0.56, 0.85]
                        },
                        on_top: dummy_flashing,
                    });
                }
            }

            let batches: Vec<StageMeshBatch<'_>> = owned_batches
                .iter()
                .map(|b| StageMeshBatch {
                    verts: &b.verts,
                    texture: match &b.texture {
                        OwnedStageTex::EntityAtlas => StageTextureSource::EntityAtlas,
                        OwnedStageTex::SkinAtlas => StageTextureSource::SkinAtlas,
                        OwnedStageTex::CustomRgba {
                            key,
                            width,
                            height,
                            rgba,
                        } => StageTextureSource::CustomRgba {
                            key: key.as_str(),
                            width: *width,
                            height: *height,
                            rgba: rgba.as_slice(),
                        },
                    },
                    model_matrix: b.model_matrix,
                    tint: b.tint,
                    emissive_flash: b.emissive_flash,
                })
                .collect();

            let shake_offset = if self.state.anim_stage.camera_shake_s > 0.0 {
                let amp = (self.state.anim_stage.camera_shake_intensity * 0.08).clamp(0.0, 0.14);
                let phase = self.state.anim_stage.pulse_time_s * 54.0;
                Vec3::new(phase.sin() * amp, (phase * 1.37).cos() * amp * 0.65, 0.0)
            } else {
                Vec3::ZERO
            };

            let params = AnimStageRenderParams {
                target: self.state.anim_stage.target + shake_offset,
                yaw: self.state.anim_stage.yaw,
                pitch: self.state.anim_stage.pitch,
                distance: self.state.anim_stage.distance,
                fov_deg: self.state.anim_stage.fov_deg,
                meshes: &batches,
                obb_wires: &obb_wires,
                lines: &lines,
                cancel_ring_radius,
                pulse_time_s: self.state.anim_stage.pulse_time_s,
            };

            if let Some(gpu) = &mut self.gpu
                && let Some(stage) = &mut gpu.anim_stage
            {
                stage.render(device, queue, &params);
                self.state.anim_stage.texture_id = Some(stage.texture_id());
                if is_visible {
                    self.state.anim_stage.needs_render = false;
                }
            }
        }

        if self.anim_stage_cli_applied
            && is_visible
            && self.gpu.as_ref().is_some_and(|gpu| {
                gpu.anim_stage
                    .as_ref()
                    .is_some_and(|stage| stage.size() == clamped_size)
            })
        {
            self.anim_stage_settled_frames = self.anim_stage_settled_frames.saturating_add(1);
        }
    }

    /// Updates Horizon's GPU 3D item preview (`256×256` dedicated target inside
    /// [`EntityPreviewPass`]) and lazily renders up to 4 requested `64×64` item thumbnails/frame.
    fn update_item_preview_pass(
        &mut self,
        bridge: &StudioGameBridge<'_, '_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        if self
            .gpu
            .as_ref()
            .is_none_or(|gpu| gpu.entity_preview.is_none())
        {
            return;
        }

        if self.state.item_preview.needs_render
            && let Some(item_id) = self.state.item_preview.active_item_id.clone()
        {
            let mesh_opt = self.resolve_item_preview_mesh(bridge, &item_id);
            if let (Some(mesh), Some(gpu)) = (mesh_opt, &mut self.gpu)
                && let Some(pass) = &mut gpu.entity_preview
            {
                let tid = pass.render_item_primary(
                    device,
                    queue,
                    &mesh,
                    self.state.item_preview.orbit_yaw,
                    self.state.item_preview.orbit_pitch,
                );
                self.state.item_preview.primary_texture_id = tid;
            } else {
                self.state.item_preview.primary_texture_id = None;
            }
            self.state.item_preview.needs_render = false;
        }

        let mut thumb_budget = 0usize;
        while thumb_budget < 4 && !self.state.item_preview.pending_thumbnails.is_empty() {
            let item_id = self.state.item_preview.pending_thumbnails.remove(0);
            if self.state.item_preview.thumbnails.contains_key(&item_id) {
                continue;
            }
            let mesh_opt = self.resolve_item_preview_mesh(bridge, &item_id);
            if let (Some(mesh), Some(gpu)) = (mesh_opt, &mut self.gpu)
                && let Some(pass) = &mut gpu.entity_preview
                && let Some(tid) = pass.render_item_thumbnail(
                    device,
                    queue,
                    &mut gpu.egui_renderer,
                    &item_id,
                    &mesh,
                )
            {
                self.state.item_preview.thumbnails.insert(item_id, tid);
            }
            thumb_budget += 1;
        }
    }

    /// Computes the live 3/4 Isometric ARPG camera pose (with smooth campfire transition,
    /// velocity-proportional lookahead & combat screen-shake) shared identically between
    /// `build_frame_inject`, `viewport.rs`, and cursor ground-plane raycasting.
    fn compute_dungeons_camera(&self) -> ModeCameraOverride {
        let eng = &self.state.dungeons_engine;
        let ov = &self.state.engine_overrides;
        eng.camera_pose(
            ov.iso_yaw_deg,
            ov.iso_pitch_deg,
            ov.iso_distance,
            ov.iso_fov_deg,
            self.elapsed_time,
        )
    }

    /// Raycasts the current OS cursor position against the horizontal ground plane
    /// `y = hero_pos.y` using the exact live isometric ARPG camera projection.
    fn raycast_dungeons_ground(&self, window: &winit::window::Window) -> Option<Vec3> {
        let ppp = window.scale_factor().max(0.5) as f32;
        let rect = self.state.primary_viewport().screen_rect;
        let rect = if rect.is_positive() && rect.width() >= 32.0 && rect.height() >= 32.0 {
            rect
        } else {
            let sz = window.inner_size();
            egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(sz.width as f32 / ppp, sz.height as f32 / ppp),
            )
        };
        let screen_pos = egui::pos2(
            (self.cursor_pos_px[0] as f32) / ppp,
            (self.cursor_pos_px[1] as f32) / ppp,
        );
        if !rect.contains(screen_pos) {
            return None;
        }
        let cam = self.compute_dungeons_camera();
        let aspect = (rect.width() / rect.height().max(1.0)).max(0.01);
        let view = Mat4::look_at_rh(cam.position, cam.target, Vec3::Y);
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect, 0.05, 512.0);
        let (ray_o, ray_d) = screen_to_world_ray(proj * view, rect, screen_pos);
        if ray_d.y.abs() < 1e-4 {
            return None;
        }
        let plane_y = self.state.dungeons_engine.player_pos.y;
        let t = (plane_y - ray_o.y) / ray_d.y;
        if t > 0.0 && t < 160.0 {
            Some(ray_o + ray_d * t)
        } else {
            None
        }
    }

    /// Spawns, steers (120 FPS non-blocking), and cleanly despawns all real Horizon 26.3
    /// Minecraft Dungeons enemies, Boss Redstone Golem, and Camp NPCs (`NoAI`).
    fn sync_dungeons_horizon_entities(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        let mut live_ids: BTreeSet<u32> = BTreeSet::new();
        let hero_pos = self.state.dungeons_engine.player_pos;

        for enemy in &mut self.state.dungeons_engine.enemies {
            if !enemy.alive {
                if let Some(eid) = enemy.horizon_entity_id.take() {
                    let _ = bridge.despawn_entity(eid);
                    self.dungeons_tracked_entities.remove(&eid);
                }
                continue;
            }
            if let Some(eid) = enemy.horizon_entity_id {
                let _ = bridge.move_entity(eid, enemy.pos.as_dvec3(), enemy.yaw_deg, 0.0);
                live_ids.insert(eid);
            } else if let Ok(eid) = bridge.summon_entity(
                enemy.kind.mc_entity_kind(),
                enemy.pos.as_dvec3(),
                None,
            ) {
                let _ = bridge.set_entity_no_ai(eid, true);
                let _ = bridge.move_entity(eid, enemy.pos.as_dvec3(), enemy.yaw_deg, 0.0);
                enemy.horizon_entity_id = Some(eid);
                self.dungeons_tracked_entities.insert(eid);
                live_ids.insert(eid);
            }
        }

        for npc in &mut self.state.dungeons_engine.npcs {
            let to_hero = hero_pos - npc.pos;
            let dist_sq = to_hero.x * to_hero.x + to_hero.z * to_hero.z;
            let yaw = if dist_sq > 0.25 && dist_sq < 81.0 {
                (-to_hero.x).atan2(to_hero.z).to_degrees()
            } else {
                npc.yaw_deg
            };
            if let Some(eid) = npc.horizon_entity_id {
                let _ = bridge.move_entity(eid, npc.pos.as_dvec3(), yaw, 0.0);
                live_ids.insert(eid);
            } else if let Ok(eid) = bridge.summon_entity(
                npc.kind.mc_entity_kind(),
                npc.pos.as_dvec3(),
                None,
            ) {
                let _ = bridge.set_entity_no_ai(eid, true);
                let _ = bridge.move_entity(eid, npc.pos.as_dvec3(), yaw, 0.0);
                npc.horizon_entity_id = Some(eid);
                self.dungeons_tracked_entities.insert(eid);
                live_ids.insert(eid);
            }
        }

        // Despawn any stale entity left over after a UI-triggered `reset_run()`
        let stale: Vec<u32> = self
            .dungeons_tracked_entities
            .iter()
            .copied()
            .filter(|id| !live_ids.contains(id))
            .collect();
        for eid in stale {
            let _ = bridge.despawn_entity(eid);
            self.dungeons_tracked_entities.remove(&eid);
        }
    }

    /// Drives the live 120 FPS **Minecraft Dungeons — Creeper Woods** isometric ARPG engine:
    /// camera-aligned WASD + click-to-move/attack raycast, live gate block mutations, real Horizon
    /// enemy/NPC steering, deterministic CLI autoplay, and punchy procedural combat SFX!
    fn step_dungeons_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        if !self.state.dungeons_active
            || self.state.runtime_mode != StudioRuntimeMode::PlayInHorizon
            || !bridge.is_in_world()
            || !self.world_camera_initialized
            || self.state.standalone_pause_open
        {
            return;
        }
        bridge.set_editor_paused(false);
        self.dungeons_drag_marker_cooldown = (self.dungeons_drag_marker_cooldown - dt).max(0.0);
        self.dungeons_hero_scroll_cooldown = (self.dungeons_hero_scroll_cooldown - dt).max(0.0);

        // Detect UI-triggered `reset_run()` and restore Ambush/Boss gate blocks cleanly
        if self.state.dungeons_engine.elapsed_s + 0.1 < self.dungeons_last_elapsed_s {
            let mut gate_edits: Vec<(IVec3, String)> = Vec::new();
            for gate in &self.state.dungeons_engine.gates {
                let blk = if gate.open {
                    "minecraft:air".to_string()
                } else {
                    gate.seal_block.clone()
                };
                for &cell in &gate.blocks {
                    gate_edits.push((cell, blk.clone()));
                }
            }
            if !gate_edits.is_empty() {
                let _ = bridge.bulk_edit_blocks_fast(&gate_edits);
            }
        }
        self.dungeons_last_elapsed_s = self.state.dungeons_engine.elapsed_s;

        // Deterministic CLI Hero Select staging (`--dungeons-hero-select`)
        if self.config.dungeons_open_hero_select_on_settle && self.in_world_frames >= 18 {
            if !self.dungeons_hero_select_opened_auto {
                self.dungeons_hero_select_opened_auto = true;
                self.state.dungeons_engine.phase = DungeonsPhase::HeroSelect;
            }
            if self.state.dungeons_engine.phase == DungeonsPhase::HeroSelect {
                self.dungeons_autoplay_elapsed = self.dungeons_autoplay_elapsed.saturating_add(1);
            }
        }

        // Deterministic CLI Chest Opening Fountain Demo (`--dungeons-chest-demo`)
        let mut chest_demo_input: Option<DungeonsInput> = None;
        if self.config.dungeons_chest_demo && self.in_world_frames >= 18 {
            if !self.dungeons_chest_demo_staged {
                self.dungeons_chest_demo_staged = true;
                self.state.dungeons_engine.start_run();
                if let Some(chest_pos) = self.state.dungeons_engine.chests.first().map(|c| c.pos) {
                    let hero_spot = chest_pos + Vec3::new(1.5, 0.0, -1.6);
                    let to_chest = Vec3::new(chest_pos.x - hero_spot.x, 0.0, chest_pos.z - hero_spot.z);
                    self.state.dungeons_engine.player_pos = hero_spot;
                    self.state.dungeons_engine.player_visual_y = hero_spot.y;
                    self.state.dungeons_engine.player_yaw_deg = (-to_chest.x).atan2(to_chest.z).to_degrees();
                    self.state.dungeons_engine.cam_focus = chest_pos + Vec3::new(0.0, 1.0, 0.0);
                    self.state.dungeons_engine.cam_gameplay_blend = 1.0;
                    self.state.dungeons_engine.camera_zoom = 0.78;
                    self.state.dungeons_engine.cam_distance_smooth = 11.5;
                }
                self.sync_dungeons_horizon_entities(bridge);
            }
            self.dungeons_autoplay_elapsed = self.dungeons_autoplay_elapsed.saturating_add(1);
            let mut inp = DungeonsInput::default();
            if self.dungeons_autoplay_elapsed == 5 {
                inp.interact_pressed = true;
            }
            chest_demo_input = Some(inp);
        }

        // Deterministic CLI autoplay (`--dungeons-autoplay N` / `--dungeons-inventory`)
        let mut auto_input: Option<DungeonsInput> = chest_demo_input;
        let want_auto = !self.config.dungeons_open_hero_select_on_settle
            && !self.config.dungeons_chest_demo
            && (self.config.dungeons_autoplay_frames > 0
                || self.config.dungeons_open_inventory_on_settle);
        if want_auto && self.in_world_frames >= 18 {
            if self.state.dungeons_engine.phase == DungeonsPhase::TitleMenu {
                self.state.dungeons_engine.start_run();
                if self.config.dungeons_autoplay_frames > 0
                    && !self.config.dungeons_open_inventory_on_settle
                    && !self.config.dungeons_open_hero_select_on_settle
                {
                    // Stage autoplay right at the Creeper Woods bridge exit so short captures
                    // demonstrate real live isometric Diablo melee/bow/artifact combat!
                    let origin = self.state.dungeons_engine.origin;
                    let staged_pos = Vec3::new(
                        origin.x as f32 + 0.5,
                        origin.y as f32,
                        origin.z as f32 + 20.5,
                    );
                    self.state.dungeons_engine.player_pos = staged_pos;
                    self.state.dungeons_engine.player_visual_y = staged_pos.y;
                    self.state.dungeons_engine.cam_focus = staged_pos + Vec3::new(0.0, 1.0, 0.0);
                    self.state.dungeons_engine.cam_gameplay_blend = 1.0;
                    self.state.dungeons_engine.player_yaw_deg = 0.0;
                    self.state.dungeons_engine.souls = self.state.dungeons_engine.souls.max(25);
                }
                self.sync_dungeons_horizon_entities(bridge);
            }
            if self.config.dungeons_autoplay_frames == 0
                && self.config.dungeons_open_inventory_on_settle
            {
                if !self.dungeons_inventory_opened_auto {
                    self.dungeons_inventory_opened_auto = true;
                    self.state.dungeons_engine.phase = DungeonsPhase::InventoryOpen;
                }
                self.dungeons_autoplay_elapsed = self.dungeons_autoplay_elapsed.saturating_add(1);
            } else if self.state.dungeons_engine.phase == DungeonsPhase::Playing {
                self.dungeons_autoplay_elapsed = self.dungeons_autoplay_elapsed.saturating_add(1);
                let f = self.dungeons_autoplay_elapsed;
                let target_f = self.config.dungeons_autoplay_frames;
                let combat_capture = self.config.dungeons_autoplay_frames > 0
                    && !self.config.dungeons_open_inventory_on_settle
                    && !self.config.dungeons_open_hero_select_on_settle;
                if combat_capture && f == target_f.saturating_sub(14) {
                    let marker_pos =
                        self.state.dungeons_engine.player_pos + Vec3::new(1.6, 0.0, 2.2);
                    self.state.dungeons_engine.spawn_click_marker(
                        marker_pos,
                        DungeonsClickMarkerKind::WalkGround,
                        false,
                    );
                }
                let mut inp = DungeonsInput::default();
                let eng = &self.state.dungeons_engine;
                let origin = eng.origin;
                let rel_z = eng.player_pos.z - origin.z as f32;

                if rel_z < 18.0 {
                    // Guide cleanly over Hero's Camp oak bridge (x = -3..=3, z = 15..=17)
                    let bridge_exit =
                        Vec3::new(origin.x as f32 + 0.5, origin.y as f32, origin.z as f32 + 21.0);
                    inp.click_move_target = Some(bridge_exit);
                    inp.aim_world_pos = Some(bridge_exit);
                    if rel_z > 13.0 && eng.death_cap_timer <= 0.0 && eng.artifact_cooldowns[0] <= 0.0
                    {
                        inp.artifact_pressed[0] = true; // Pop Death Cap Mushroom frenzy!
                    }
                } else if let Some(enemy) = eng
                    .enemies
                    .iter()
                    .filter(|e| e.alive)
                    .min_by(|a, b| {
                        a.pos
                            .distance_squared(eng.player_pos)
                            .total_cmp(&b.pos.distance_squared(eng.player_pos))
                    })
                {
                    let epos = enemy.pos;
                    let dist = Vec2::new(epos.x - eng.player_pos.x, epos.z - eng.player_pos.z).length();
                    inp.aim_world_pos = Some(epos);
                    if eng.death_cap_timer <= 0.0 && eng.artifact_cooldowns[0] <= 0.0 {
                        inp.artifact_pressed[0] = true;
                    }
                    if dist > 2.35 {
                        inp.click_move_target = Some(epos);
                    }
                    if dist > 4.0 && dist < 11.5 && eng.ranged_cooldown <= 0.0 && eng.arrows > 0 {
                        inp.ranged_pressed = true;
                    }
                    if dist <= 3.1 {
                        inp.melee_pressed = true;
                        inp.melee_held = true;
                    }
                    // Call down dramatic Lightning Rod strike as combat peaks!
                    if dist <= 8.5
                        && eng.souls >= 15
                        && eng.artifact_cooldowns[1] <= 0.0
                        && f >= target_f.saturating_sub(18)
                    {
                        inp.artifact_pressed[1] = true;
                    }
                }

                // Ensure melee swing fires near the end of combat autoplay so deterministic GPU
                // screenshots capture both the 3D sword cleave and the Click-to-Move chevrons!
                if combat_capture && f >= target_f.saturating_sub(10) {
                    inp.melee_pressed = true;
                    inp.melee_held = true;
                }

                if self.config.dungeons_open_inventory_on_settle && f >= target_f {
                    self.dungeons_inventory_opened_auto = true;
                    self.state.dungeons_engine.phase = DungeonsPhase::InventoryOpen;
                }
                auto_input = Some(inp);
            } else if self.config.dungeons_open_inventory_on_settle
                && self.state.dungeons_engine.phase == DungeonsPhase::InventoryOpen
            {
                self.dungeons_autoplay_elapsed = self.dungeons_autoplay_elapsed.saturating_add(1);
            }
        }

        // Prime Dungeons 3D Hero GPU Preview seamlessly when Inventory is open
        if self.state.dungeons_engine.phase == DungeonsPhase::InventoryOpen
            && self.state.dungeons_hero_preview_request.is_none()
            && self.state.dungeons_hero_preview_texture.is_none()
        {
            let hero_id = format!("actor:{}", self.state.dungeons_engine.config.hero_skin);
            self.state.dungeons_hero_preview_request =
                Some((hero_id, self.state.dungeons_engine.hero_preview_yaw, 0.14));
        }

        // Clear held mouse click when modal/menu opens so closing modals never triggers stray walks
        if self.state.dungeons_engine.phase != DungeonsPhase::Playing {
            self.dungeons_keys.lmb = false;
        }

        let input = if let Some(inp) = auto_input {
            self.dungeons_pending_input = DungeonsPendingInput::default();
            inp
        } else {
            let pending = std::mem::take(&mut self.dungeons_pending_input);
            let aim_world_pos = bridge
                .window()
                .and_then(|w| self.raycast_dungeons_ground(w))
                .or(self.state.dungeons_engine.aim_world_pos);

            // Camera-aligned isometric WASD movement (dynamically matches `iso_yaw_deg`!)
            let raw_fwd: f32 =
                (if self.dungeons_keys.w { 1.0 } else { 0.0 })
                    - (if self.dungeons_keys.s { 1.0 } else { 0.0 });
            let raw_right: f32 =
                (if self.dungeons_keys.d { 1.0 } else { 0.0 })
                    - (if self.dungeons_keys.a { 1.0 } else { 0.0 });
            let move_wasd = if raw_fwd.abs() > 0.01 || raw_right.abs() > 0.01 {
                let cam_yaw_r = self.state.engine_overrides.iso_yaw_deg.to_radians();
                let cam_fwd = Vec3::new(-cam_yaw_r.sin(), 0.0, cam_yaw_r.cos()).normalize_or(Vec3::Z);
                let cam_right = cam_fwd.cross(Vec3::Y).normalize_or(Vec3::X);
                let world_dir = cam_fwd * raw_fwd + cam_right * raw_right;
                Vec2::new(world_dir.x, world_dir.z)
            } else {
                Vec2::ZERO
            };

            let mut click_move_target = pending.click_move_target;
            let mut melee_held = self.dungeons_keys.melee_key;

            if self.dungeons_keys.lmb && self.state.dungeons_engine.phase == DungeonsPhase::Playing {
                let cursor_on_enemy = aim_world_pos.is_some_and(|aim| {
                    self.state.dungeons_engine.enemies.iter().any(|e| {
                        e.alive && Vec2::new(e.pos.x - aim.x, e.pos.z - aim.z).length() <= 2.2
                    })
                });
                if self.dungeons_keys.shift || cursor_on_enemy {
                    melee_held = true;
                } else if click_move_target.is_none()
                    && let Some(aim) = aim_world_pos
                {
                    click_move_target = Some(aim);
                    if self.dungeons_drag_marker_cooldown <= 0.0 {
                        self.state.dungeons_engine.spawn_click_marker(
                            aim,
                            DungeonsClickMarkerKind::WalkGround,
                            true,
                        );
                        self.dungeons_drag_marker_cooldown = 0.22;
                    }
                }
            }

            DungeonsInput {
                move_wasd,
                click_move_target,
                aim_world_pos,
                melee_pressed: pending.melee_pressed,
                melee_held,
                ranged_pressed: pending.ranged_pressed,
                roll_pressed: pending.roll_pressed,
                potion_pressed: pending.potion_pressed,
                artifact_pressed: pending.artifact_pressed,
                interact_pressed: pending.interact_pressed,
                toggle_inventory_pressed: pending.toggle_inventory_pressed,
                zoom_delta: pending.zoom_delta,
            }
        };

        let events = self
            .state
            .dungeons_engine
            .tick(dt, input, |cell| bridge.is_block_solid(cell));

        // Always step smooth camera damping & visual elevation EVERY frame (even on TitleMenu,
        // HeroSelect, InventoryOpen & CampShop) so campfire breathing and PLAY MISSION glide cleanly!
        self.state.dungeons_engine.step_camera_and_visuals(
            dt,
            self.state.engine_overrides.iso_distance,
            self.state.engine_overrides.iso_lookahead,
        );

        // Apply live Ambush Gate / Boss Arena Gate block mutations in real Horizon Minecraft blocks!
        if !events.block_edits.is_empty() {
            let _ = bridge.bulk_edit_blocks_fast(&events.block_edits);
        }

        // Keep Horizon local player position synced with either the Dark Forest Glade
        // (TitleMenu/HeroSelect) or the live Hero position so chunks stay loaded cleanly.
        {
            let eng = &self.state.dungeons_engine;
            if matches!(eng.phase, DungeonsPhase::TitleMenu | DungeonsPhase::HeroSelect) {
                bridge.set_player_pose(
                    eng.hero_glade_pos().as_dvec3(),
                    28.0,
                    0.0,
                    Some(DVec3::ZERO),
                );
            } else {
                let visual_pos = Vec3::new(eng.player_pos.x, eng.player_visual_y, eng.player_pos.z);
                bridge.set_player_pose(
                    visual_pos.as_dvec3(),
                    eng.player_yaw_deg,
                    0.0,
                    Some((eng.player_vel * 0.05).as_dvec3()),
                );
            }
        }

        // Sync all alive Horizon enemy mobs, Redstone Golem Boss & Camp NPCs
        self.sync_dungeons_horizon_entities(bridge);

        // Trigger punchy procedural stereo combat, artifact, boss & loot SFX!
        if events.melee_swing > 0 {
            if events.melee_swing == 3 {
                self.audio.play_with_gain(StudioSfx::LaneSwipe, 1.25);
                self.audio.play_with_gain(StudioSfx::FishCast, 0.72);
            } else {
                self.audio.play_with_gain(StudioSfx::LaneSwipe, 0.95);
            }
        }
        if events.enemy_hit {
            self.audio.play_with_gain(StudioSfx::DoomEnemyHit, 0.92);
        }
        if events.crit_hit {
            self.audio.play_with_gain(StudioSfx::StartleSting, 0.85);
        }
        if events.enemy_killed {
            self.audio.play_with_gain(
                if self.frame_counter.is_multiple_of(2) {
                    StudioSfx::DoomZombieDie
                } else {
                    StudioSfx::DoomSkeletonDie
                },
                0.88,
            );
        }
        if events.bow_fired {
            self.audio.play_with_gain(StudioSfx::FishCast, 0.95);
        }
        if events.roll_dashed {
            self.audio.play_with_gain(StudioSfx::DuckSlide, 1.0);
        }
        if events.potion_used {
            self.audio.play_with_gain(StudioSfx::WaterSplash, 0.92);
            self.audio.play_with_gain(StudioSfx::TriggerChime, 0.85);
        }
        if let Some(art) = events.artifact_used {
            match art {
                ArtifactKind::LightningRod => {
                    self.audio.play_with_gain(StudioSfx::DoomBfg, 1.15);
                }
                ArtifactKind::DeathCapMushroom => {
                    self.audio.play_with_gain(StudioSfx::DoomPlasma, 1.0);
                }
                ArtifactKind::ShockPowder => {
                    self.audio.play_with_gain(StudioSfx::DoomShotgun, 0.92);
                }
                ArtifactKind::Harvester => {
                    self.audio.play_with_gain(StudioSfx::DoomBfg, 1.05);
                }
                ArtifactKind::BootsOfSwiftness | ArtifactKind::IronHideAmulet => {
                    self.audio.play_with_gain(StudioSfx::TriggerChime, 1.05);
                }
            }
        }
        let creeper_fusing = self
            .state
            .dungeons_engine
            .enemies
            .iter()
            .any(|e| e.alive && e.fuse_timer > 0.0);
        if creeper_fusing && !self.dungeons_last_creeper_fusing {
            self.audio.play(StudioSfx::DoomCreeperHiss);
        }
        self.dungeons_last_creeper_fusing = creeper_fusing;
        if events.creeper_exploded {
            self.audio.play(StudioSfx::DoomCreeperExplode);
        }
        if events.boss_slam {
            self.audio.play_with_gain(StudioSfx::DoomWardenRoar, 1.05);
            self.audio.play_with_gain(StudioSfx::PhysicsThud, 1.25);
        }
        if events.boss_defeated {
            self.audio.play(StudioSfx::DoomVictory);
        }
        if events.chest_opened {
            self.audio.play(StudioSfx::CatchFanfare);
        }
        if events.loot_picked {
            self.audio.play(StudioSfx::CoinPickup);
        }
        if events.level_up {
            self.audio.play(StudioSfx::CatchFanfare);
        }
        if events.gate_opened {
            self.audio.play_with_gain(StudioSfx::BlockBreak, 1.1);
            self.audio.play(StudioSfx::TriggerChime);
        }
        if events.player_hurt {
            self.audio.play(StudioSfx::DoomPlayerHurt);
        }
        if events.player_died {
            self.audio.play(StudioSfx::DoomPlayerDie);
        }
        if events.npc_interacted.is_some() {
            self.audio.play(StudioSfx::DialogueBlip);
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

    /// Synchronizes the bidirectional 3x3 trap floor break/restore for **The Sign in the Dark**
    /// (`cave_fall`) as the timeline crosses or scrubs back past `cave_fall_break_time`.
    fn step_cave_fall_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        if !self.state.cave_fall_active || !bridge.is_in_world() {
            return;
        }
        let should_break = self.state.sequence.current_time >= self.state.cave_fall_break_time;
        if should_break != self.cave_fall_floor_broken {
            let orig = self.state.cave_fall_origin;
            let mut edits: Vec<(IVec3, String)> = Vec::with_capacity(10);
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let block = if should_break {
                        "minecraft:air".to_owned()
                    } else if dx == 0 && dz == 0 {
                        "minecraft:cracked_stone_bricks".to_owned()
                    } else {
                        "minecraft:stone".to_owned()
                    };
                    edits.push((orig + IVec3::new(dx, -1, dz), block));
                }
            }
            if should_break {
                edits.push((orig + IVec3::new(0, -2, 0), "minecraft:air".to_owned()));
            }
            let _ = bridge.bulk_edit_blocks_fast(&edits);
            // Floor shatter & drop whoosh audio are now authored as real editable clips on the
            // Timeline Audio tracks in `build_cave_fall_animation_experience()` (no hardcoded SFX!).
            self.cave_fall_floor_broken = should_break;
        }
        // Switch world sky lighting to pitch-black midnight when inside Shot 4's deep cavern
        // (`t >= 6.8s`) so ONLY the overhead spotlight shaft illuminates Steve, and restore crisp
        // woodland daylight (`4500`) whenever scrubbing back to Shots 1-3 (`t < 6.8s`).
        let should_be_dark_cave = self.state.sequence.current_time >= 6.8;
        if should_be_dark_cave != self.cave_fall_night_mode {
            bridge.set_time_of_day(if should_be_dark_cave { 18000 } else { 4500 });
            self.cave_fall_night_mode = should_be_dark_cave;
        }
    }

    /// Queues a live PNG viewport snapshot for the AI Chat thumbnail strip and external ACP/MCP callers.
    fn queue_chat_viewport_snapshot(&mut self, label: &str) -> PathBuf {
        let clean_label = if label.trim().is_empty() {
            "Viewport Snapshot".to_owned()
        } else {
            label.trim().to_owned()
        };
        let path = PathBuf::from(format!(
            ".local/acp_snapshots/snap_{}.png",
            self.frame_counter
        ));
        let path_str = path.to_string_lossy().into_owned();
        self.pending_chat_snapshot_path = Some((path.clone(), clean_label.clone()));
        self.state
            .acp_chat
            .record_screenshot(path_str, clean_label.clone());
        self.state.acp_chat.last_activity_pill = format!("Capturing: {clean_label}");
        path
    }

    /// Drains external ACP agent events, AI Chat UI actions, and incoming localhost RPC/MCP requests.
    fn poll_acp_and_control_bridge(&mut self, bridge: &mut StudioGameBridge<'_, '_>) {
        // A) Drain inbound events from the connected external ACP agent subprocess
        let mut inbound_events = Vec::new();
        if let Some(client) = &self.acp_client {
            while let Some(ev) = client.try_recv() {
                inbound_events.push(ev);
            }
        }
        for ev in inbound_events {
            match ev {
                AcpInboundEvent::Connected {
                    agent_name,
                    session_id,
                } => {
                    self.state.acp_chat.last_activity_pill =
                        format!("ACP Connected: {agent_name}");
                    self.state.acp_chat.status = AcpConnectionStatus::Connected {
                        agent_name,
                        session_id,
                    };
                }
                AcpInboundEvent::MessageChunk(chunk) => {
                    self.state.acp_chat.append_stream_chunk(&chunk);
                }
                AcpInboundEvent::ThoughtChunk(_) => {
                    self.state.acp_chat.busy = true;
                }
                AcpInboundEvent::ToolActivity {
                    name,
                    summary,
                    success,
                } => {
                    self.state.acp_chat.record_tool_call(name, summary, success);
                }
                AcpInboundEvent::PlanUpdate { title, tasks } => {
                    let items = tasks
                        .into_iter()
                        .map(|(title, done, in_progress)| ChatTaskItem {
                            title,
                            done,
                            in_progress,
                        })
                        .collect();
                    self.state.acp_chat.set_plan(title, items);
                }
                AcpInboundEvent::PromptCompleted => {
                    self.state.acp_chat.finish_stream();
                    self.state.acp_chat.busy = false;
                }
                AcpInboundEvent::Error(msg) => {
                    self.state.acp_chat.status = AcpConnectionStatus::Error(msg.clone());
                    self.state.acp_chat.push_system_note(msg);
                    self.state.acp_chat.busy = false;
                }
                AcpInboundEvent::Exited(reason) => {
                    self.state.acp_chat.status = AcpConnectionStatus::Disconnected;
                    self.state.acp_chat.push_system_note(reason);
                    self.state.acp_chat.busy = false;
                    self.acp_client = None;
                }
            }
        }

        // B) Drain declarative UI actions emitted by the AI Chat panel
        let ui_actions = self.state.acp_chat.take_actions();
        for action in ui_actions {
            match action {
                AcpUiAction::ConnectAgent {
                    preset,
                    command,
                    args,
                } => {
                    let port = self.state.acp_chat.bridge_port;
                    if preset == AcpAgentPreset::LocalDirector {
                        self.acp_client = None;
                        self.state.acp_chat.status = AcpConnectionStatus::LocalReady;
                        self.state.acp_chat.busy = false;
                        self.state.acp_chat.last_activity_pill =
                            format!("Local Director + ACP :{port}");
                    } else {
                        self.acp_client = None;
                        let arg_vec: Vec<String> =
                            args.split_whitespace().map(str::to_owned).collect();
                        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                        match AcpAgentClient::spawn(&command, &arg_vec, &cwd, port) {
                            Ok(client) => {
                                self.acp_client = Some(client);
                                self.state.acp_chat.status = AcpConnectionStatus::Starting;
                                self.state.acp_chat.last_activity_pill =
                                    format!("Starting ACP: {command}");
                            }
                            Err(err) => {
                                self.state.acp_chat.status =
                                    AcpConnectionStatus::Error(err.clone());
                                self.state.acp_chat.push_system_note(format!(
                                    "Failed to start ACP agent `{command}`: {err}"
                                ));
                            }
                        }
                    }
                }
                AcpUiAction::DisconnectAgent => {
                    self.acp_client = None;
                    let port = self.state.acp_chat.bridge_port;
                    self.state.acp_chat.status = AcpConnectionStatus::LocalReady;
                    self.state.acp_chat.busy = false;
                    self.state.acp_chat.last_activity_pill =
                        format!("Local Director + ACP :{port}");
                    self.state.acp_chat.push_system_note(
                        "Disconnected external ACP agent; Local Studio Director active.",
                    );
                }
                AcpUiAction::SendPrompt(prompt) => {
                    let trimmed = prompt.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    self.state.acp_chat.push_user_message(trimmed);
                    let use_external = self
                        .acp_client
                        .as_ref()
                        .is_some_and(AcpAgentClient::is_connected);
                    if use_external {
                        self.state.acp_chat.busy = true;
                        if let Some(client) = &mut self.acp_client
                            && let Err(err) = client.send_prompt(trimmed)
                        {
                            self.state.acp_chat.busy = false;
                            self.state.acp_chat.status = AcpConnectionStatus::Error(err.clone());
                            self.state
                                .acp_chat
                                .push_system_note(format!("ACP prompt failed: {err}"));
                        }
                    } else {
                        // Built-in Local Studio Director
                        let plan = plan_local_director_prompt(trimmed);
                        let mut plan_tasks: Vec<ChatTaskItem> = plan
                            .actions
                            .iter()
                            .enumerate()
                            .map(|(i, act)| ChatTaskItem {
                                title: act.label.clone(),
                                done: false,
                                in_progress: i == 0,
                            })
                            .collect();
                        self.state
                            .acp_chat
                            .set_plan(plan.plan_title.clone(), plan_tasks.clone());

                        for (idx, act) in plan.actions.iter().enumerate() {
                            let res = self.execute_control_rpc(
                                bridge,
                                &act.method,
                                act.params.clone(),
                            );
                            let (ok, summary) = match res {
                                Ok(val) => {
                                    let s = val
                                        .get("summary")
                                        .and_then(serde_json::Value::as_str)
                                        .map(str::to_owned)
                                        .unwrap_or_else(|| act.label.clone());
                                    (true, s)
                                }
                                Err(err) => (false, err),
                            };
                            self.state
                                .acp_chat
                                .record_tool_call(act.method.clone(), summary, ok);
                            if let Some(item) = plan_tasks.get_mut(idx) {
                                item.done = ok;
                                item.in_progress = false;
                            }
                            if let Some(next_item) = plan_tasks.get_mut(idx + 1) {
                                next_item.in_progress = true;
                            }
                        }
                        self.state.acp_chat.set_plan(plan.plan_title, plan_tasks);
                        self.state
                            .acp_chat
                            .push_assistant_message(plan.assistant_reply, Vec::new());
                    }
                }
                AcpUiAction::CancelPrompt => {
                    if let Some(client) = &mut self.acp_client {
                        client.cancel();
                    }
                    self.state.acp_chat.busy = false;
                    self.state.acp_chat.finish_stream();
                }
                AcpUiAction::CaptureViewportSnapshot => {
                    let _ = self.queue_chat_viewport_snapshot("Viewport Snapshot");
                }
                AcpUiAction::ClearConversation => {
                    self.state.acp_chat.clear_conversation();
                }
                AcpUiAction::LoadShowcaseSlug(slug) => {
                    if let Some(kind) = showcase_kind_from_slug(&slug) {
                        self.launch_showcase_world(kind, bridge);
                        self.state.acp_chat.last_activity_pill =
                            format!("Loaded showcase: {slug}");
                    } else {
                        self.state
                            .acp_chat
                            .push_system_note(format!("Unknown showcase slug `{slug}`"));
                    }
                }
            }
        }

        // C) Drain incoming localhost HTTP/TCP JSON-RPC requests from StudioControlServer
        let mut pending_rpc: Vec<ControlRpcRequest> = Vec::new();
        if let Some(server) = &self.control_server {
            while pending_rpc.len() < 64 {
                if let Some(req) = server.try_recv() {
                    pending_rpc.push(req);
                } else {
                    break;
                }
            }
        }
        for req in pending_rpc {
            let result = self.execute_control_rpc(bridge, &req.method, req.params);
            let _ = req.reply_tx.send(result);
        }
    }

    /// Executes one of the 15 canonical MC Rust Studio JSON-RPC / MCP tools synchronously on the
    /// Studio main thread against live `StudioState` and `StudioGameBridge`.
    fn execute_control_rpc(
        &mut self,
        bridge: &mut StudioGameBridge<'_, '_>,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let canonical = mcp_tool_name_to_rpc_method(method.trim());
        match canonical.as_str() {
            "studio.get_state" => {
                let include_world_edits = params
                    .get("include_world_edits")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let t = self.state.sequence.current_time;
                let actors: Vec<serde_json::Value> = self
                    .state
                    .sequence
                    .actors
                    .iter()
                    .enumerate()
                    .map(|(i, a)| {
                        let p = a.root_position.sample(t, Vec3::ZERO);
                        serde_json::json!({
                            "index": i,
                            "name": a.name,
                            "skin": a.skin_name,
                            "position": [p.x, p.y, p.z],
                        })
                    })
                    .collect();
                let lights: Vec<serde_json::Value> = self
                    .state
                    .cinematics
                    .lighting
                    .lights
                    .iter()
                    .map(|l| {
                        let kind = match l.kind {
                            LightKind::Point => "point",
                            LightKind::Spot { .. } => "spot",
                            LightKind::Area { .. } => "area",
                            LightKind::SunOverride { .. } => "sun_override",
                        };
                        serde_json::json!({
                            "id": l.id,
                            "name": l.name,
                            "enabled": l.enabled,
                            "kind": kind,
                            "position": [l.position.x, l.position.y, l.position.z],
                            "color_rgb": l.effective_rgb(),
                            "range": l.range,
                            "intensity": l.intensity,
                            "volumetric_cone": l.volumetric_cone,
                        })
                    })
                    .collect();
                let emitters: Vec<serde_json::Value> = self
                    .state
                    .cinematics
                    .lighting
                    .emitters
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "id": e.id,
                            "name": e.name,
                            "enabled": e.enabled,
                            "kind": e.kind.label().to_ascii_lowercase(),
                            "position": [e.position.x, e.position.y, e.position.z],
                            "rate": e.rate,
                            "color_rgb": e.color_rgb,
                        })
                    })
                    .collect();
                let interactions: Vec<serde_json::Value> = self
                    .state
                    .npc_world
                    .interactions
                    .iter()
                    .map(|it| {
                        serde_json::json!({
                            "id": it.id,
                            "label": it.label,
                            "position": [it.position.x, it.position.y, it.position.z],
                            "radius": it.radius,
                        })
                    })
                    .collect();
                let entity_count = if bridge.is_in_world() {
                    bridge.list_entities().len()
                } else {
                    self.state.telemetry.entities.len()
                };
                let mut payload = serde_json::json!({
                    "experience_name": self.state.active_experience_name,
                    "workspace": self.state.workspace.label(),
                    "in_play": self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon,
                    "in_world": bridge.is_in_world(),
                    "world_name": self.state.telemetry.world_name,
                    "time_of_day": self.state.time_of_day,
                    "world_time_ticks": self.state.telemetry.world_time_ticks,
                    "postfx_preset": format!("{:?}", self.state.cinematics.postfx.preset),
                    "cave_fall_active": self.state.cave_fall_active,
                    "sequence": {
                        "name": self.state.sequence.name,
                        "duration": self.state.sequence.duration,
                        "current_time": self.state.sequence.current_time,
                        "playing": self.state.sequence.playing,
                        "looping": self.state.sequence.looping,
                        "time_scale": self.state.sequence.time_scale,
                        "fps": self.state.sequence.fps,
                    },
                    "actors": actors,
                    "lights": lights,
                    "emitters": emitters,
                    "interactions": interactions,
                    "audio": {
                        "volume": self.state.audio_volume,
                        "muted": self.state.audio_muted,
                        "popup_open": self.state.audio_popup_open,
                        "game_volumes": {
                            "master": bridge.game_audio_volumes().0,
                            "music": bridge.game_audio_volumes().1,
                            "blocks": bridge.game_audio_volumes().2,
                            "ambient": bridge.game_audio_volumes().3,
                            "entities": bridge.game_audio_volumes().4,
                        },
                        "mc_sounds_prepared": self.state.mc_sounds_prepared,
                        "mc_sound_count": self.state.mc_sound_catalog.len(),
                        "tracks": self.state.sequence.audio_tracks.iter().map(|tr| {
                            serde_json::json!({
                                "id": tr.id,
                                "name": tr.name,
                                "bus": tr.bus.label(),
                                "volume": tr.volume,
                                "muted": tr.muted,
                                "solo": tr.solo,
                            })
                        }).collect::<Vec<_>>(),
                        "clips": self.state.sequence.audio_clips.iter().map(|c| {
                            let src = c.effective_source();
                            serde_json::json!({
                                "id": c.id,
                                "track_id": c.track_id,
                                "name": c.name,
                                "source_kind": src.source_badge(),
                                "source": src,
                                "start_time": c.start_time,
                                "volume": c.volume,
                                "pitch": c.pitch,
                                "muted": c.muted,
                                "looping": c.looping,
                            })
                        }).collect::<Vec<_>>(),
                        "overrides": &self.state.sequence.audio_overrides,
                    },
                    "entity_count": entity_count,
                    "world_edit_count": self.state.sequence.world_edits.len(),
                    "summary": format!(
                        "{} | {} | t={:.2}s/{:.2}s | {} actor(s), {} light(s)",
                        self.state.active_experience_name,
                        self.state.workspace.label(),
                        self.state.sequence.current_time,
                        self.state.sequence.duration,
                        self.state.sequence.actors.len(),
                        self.state.cinematics.lighting.lights.len(),
                    ),
                });
                if include_world_edits
                    && let Some(map) = payload.as_object_mut()
                {
                    let edits: Vec<serde_json::Value> = self
                        .state
                        .sequence
                        .world_edits
                        .iter()
                        .map(|e| {
                            serde_json::json!({
                                "x": e.x,
                                "y": e.y,
                                "z": e.z,
                                "block": e.block_id,
                            })
                        })
                        .collect();
                    map.insert("world_edits".to_owned(), serde_json::Value::Array(edits));
                }
                Ok(payload)
            }
            "studio.set_blocks" => {
                if !bridge.is_in_world() {
                    return Err("Cannot edit blocks: no active Horizon world is loaded".to_owned());
                }
                let raw_edits = params
                    .get("edits")
                    .and_then(serde_json::Value::as_array)
                    .ok_or_else(|| "studio.set_blocks requires an `edits` array".to_owned())?;
                if raw_edits.len() > 16_000 {
                    return Err(format!(
                        "studio.set_blocks received {} edits, exceeding safety limit of 16000",
                        raw_edits.len()
                    ));
                }
                let mut edits: Vec<(IVec3, String)> = Vec::with_capacity(raw_edits.len());
                for (idx, item) in raw_edits.iter().enumerate() {
                    let x = item
                        .get("x")
                        .and_then(serde_json::Value::as_i64)
                        .and_then(|v| i32::try_from(v).ok())
                        .ok_or_else(|| format!("edits[{idx}] missing integer `x`"))?;
                    let y = item
                        .get("y")
                        .and_then(serde_json::Value::as_i64)
                        .and_then(|v| i32::try_from(v).ok())
                        .ok_or_else(|| format!("edits[{idx}] missing integer `y`"))?;
                    let z = item
                        .get("z")
                        .and_then(serde_json::Value::as_i64)
                        .and_then(|v| i32::try_from(v).ok())
                        .ok_or_else(|| format!("edits[{idx}] missing integer `z`"))?;
                    let raw_block = item
                        .get("block")
                        .or_else(|| item.get("block_id"))
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| format!("edits[{idx}] missing string `block`"))?;
                    let block_id = normalize_mc_id(raw_block);
                    edits.push((IVec3::new(x, y, z), block_id));
                }
                let count = edits.len();
                if !edits.is_empty() {
                    bridge
                        .bulk_edit_blocks_fast(&edits)
                        .map_err(|e| format!("Horizon bulk_edit_blocks_fast failed: {e}"))?;
                    for (pos, block_id) in edits {
                        if block_id.to_ascii_lowercase().contains("television") {
                            self.tracked_tv_cells.insert([pos.x, pos.y, pos.z]);
                        }
                        self.state
                            .sequence
                            .upsert_world_edit(pos.x, pos.y, pos.z, block_id);
                    }
                }
                self.state.acp_chat.last_activity_pill = format!("Edited {count} block(s)");
                Ok(serde_json::json!({
                    "ok": true,
                    "edited": count,
                    "summary": format!("Placed/updated {count} block(s)"),
                }))
            }
            "studio.fill_box" => {
                if !bridge.is_in_world() {
                    return Err("Cannot fill box: no active Horizon world is loaded".to_owned());
                }
                let min_v = json_ivec3(&params, "min")?;
                let max_v = json_ivec3(&params, "max")?;
                let raw_block = params
                    .get("block")
                    .or_else(|| params.get("block_id"))
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.fill_box requires string `block`".to_owned())?;
                let block_id = normalize_mc_id(raw_block);
                let hollow = params
                    .get("hollow")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);

                let lo = min_v.min(max_v);
                let hi = min_v.max(max_v);
                let dx = i64::from(hi.x) - i64::from(lo.x) + 1;
                let dy = i64::from(hi.y) - i64::from(lo.y) + 1;
                let dz = i64::from(hi.z) - i64::from(lo.z) + 1;
                if dx > 256 || dy > 256 || dz > 256 {
                    return Err(
                        "studio.fill_box dimensions exceed safety limit of 256 blocks per axis"
                            .to_owned(),
                    );
                }
                let total_volume = dx.saturating_mul(dy).saturating_mul(dz);
                let fill_count = if hollow && dx >= 3 && dy >= 3 && dz >= 3 {
                    total_volume - (dx - 2).saturating_mul(dy - 2).saturating_mul(dz - 2)
                } else {
                    total_volume
                };
                if fill_count > 16_000 {
                    return Err(format!(
                        "studio.fill_box would modify {fill_count} blocks (safety limit: 16000)"
                    ));
                }

                let mut edits: Vec<(IVec3, String)> = Vec::with_capacity(fill_count as usize);
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            if hollow
                                && x > lo.x
                                && x < hi.x
                                && y > lo.y
                                && y < hi.y
                                && z > lo.z
                                && z < hi.z
                            {
                                continue;
                            }
                            edits.push((IVec3::new(x, y, z), block_id.clone()));
                        }
                    }
                }
                let count = edits.len();
                if !edits.is_empty() {
                    bridge
                        .bulk_edit_blocks_fast(&edits)
                        .map_err(|e| format!("Horizon bulk_edit_blocks_fast failed: {e}"))?;
                    for (pos, blk) in edits {
                        self.state
                            .sequence
                            .upsert_world_edit(pos.x, pos.y, pos.z, blk);
                    }
                }
                self.state.acp_chat.last_activity_pill =
                    format!("Filled {count} block(s): {block_id}");
                Ok(serde_json::json!({
                    "ok": true,
                    "edited": count,
                    "block": block_id,
                    "hollow": hollow,
                    "summary": format!("Filled {count} block(s) with {block_id}"),
                }))
            }
            "studio.spawn_actor" => {
                let name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "studio.spawn_actor requires non-empty string `name`".to_owned())?
                    .to_owned();
                let skin = params
                    .get("skin")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "steve".to_owned());
                let position = json_vec3(&params, "position")?;
                let yaw_deg = json_opt_f32(&params, "yaw_deg")
                    .or_else(|| json_opt_f32(&params, "yaw"))
                    .unwrap_or(0.0);

                let (_skin_label, palette) = rig_palette_for_skin(&skin);
                let mut rig = RigTrack {
                    name: name.clone(),
                    skin_name: skin.clone(),
                    palette,
                    bendable_limbs: true,
                    ..Default::default()
                };
                rig.root_position
                    .set_key(0.0, position, Interpolation::SmoothStep);
                rig.set_bone_rotation(
                    BoneId::Root,
                    0.0,
                    Vec3::new(0.0, yaw_deg, 0.0),
                    Interpolation::SmoothStep,
                );
                self.state.sequence.actors.push(rig);
                let index = self.state.sequence.actors.len() - 1;
                self.state.acp_chat.last_activity_pill = format!("Spawned actor {name} ({skin})");
                Ok(serde_json::json!({
                    "ok": true,
                    "index": index,
                    "name": name,
                    "skin": skin,
                    "position": [position.x, position.y, position.z],
                    "yaw_deg": yaw_deg,
                    "summary": format!("Spawned actor {name} ({skin})"),
                }))
            }
            "studio.keyframe_actor" => {
                if self.state.sequence.actors.is_empty() {
                    return Err("Cannot keyframe actor: sequence has no actors".to_owned());
                }
                let actor_query = params
                    .get("actor")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("");
                let actor_idx = self
                    .state
                    .find_actor_index(actor_query)
                    .or_else(|| {
                        actor_query
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .filter(|&i| i < self.state.sequence.actors.len())
                    })
                    .unwrap_or(0);
                let time_s = json_req_f64(&params, "time_s")?.max(0.0);
                let interp = if params
                    .get("cut")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    Interpolation::Constant
                } else {
                    Interpolation::SmoothStep
                };

                let pos_opt = if params.get("position").is_some() {
                    Some(json_vec3(&params, "position")?)
                } else {
                    None
                };
                let yaw_opt = json_opt_f32(&params, "yaw_deg")
                    .or_else(|| json_opt_f32(&params, "yaw"));
                let bone_opt = match params.get("bone").and_then(serde_json::Value::as_str) {
                    Some(b) => Some(parse_bone_id(b)?),
                    None => None,
                };
                let rot_opt = if params.get("rot_deg").is_some() {
                    Some(json_vec3(&params, "rot_deg")?)
                } else {
                    None
                };
                let bend_opt = json_opt_f32(&params, "bend_deg");

                let actor = &mut self.state.sequence.actors[actor_idx];
                let actor_name = actor.name.clone();
                if let Some(pos) = pos_opt {
                    actor.root_position.set_key(time_s, pos, interp);
                }
                if let Some(yaw) = yaw_opt {
                    let mut root_rot = actor.bone_rotation_at(BoneId::Root, time_s);
                    root_rot.y = yaw;
                    actor.set_bone_rotation(BoneId::Root, time_s, root_rot, interp);
                }
                if let Some(bone) = bone_opt {
                    if let Some(rot) = rot_opt {
                        actor.set_bone_rotation(bone, time_s, rot, interp);
                    }
                    if let Some(bend) = bend_opt {
                        actor.set_limb_bend(bone, time_s, bend, interp);
                    }
                }
                if time_s > self.state.sequence.duration {
                    self.state.sequence.duration = time_s;
                }
                self.state.acp_chat.last_activity_pill =
                    format!("Keyframed {actor_name} @ {time_s:.2}s");
                Ok(serde_json::json!({
                    "ok": true,
                    "actor": actor_name,
                    "actor_index": actor_idx,
                    "time_s": time_s,
                    "summary": format!("Keyframed {actor_name} at {time_s:.2}s"),
                }))
            }
            "studio.keyframe_camera" => {
                let time_s = json_req_f64(&params, "time_s")?.max(0.0);
                let position = json_vec3(&params, "position")?;
                let target = json_vec3(&params, "target")?;
                let sampled = self.state.sequence.camera.sample(time_s);
                let fov_degrees = json_opt_f32(&params, "fov_deg")
                    .or_else(|| json_opt_f32(&params, "fov"))
                    .unwrap_or(sampled.fov_degrees)
                    .clamp(15.0, 120.0);
                let roll_degrees = json_opt_f32(&params, "roll_deg")
                    .or_else(|| json_opt_f32(&params, "roll"))
                    .unwrap_or(sampled.roll_degrees);
                let cut = params
                    .get("cut")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let interp = if cut {
                    Interpolation::Constant
                } else {
                    Interpolation::SmoothStep
                };
                self.state.sequence.camera.set_key(
                    time_s,
                    CameraPose {
                        position,
                        target,
                        fov_degrees,
                        roll_degrees,
                    },
                    interp,
                );
                if time_s > self.state.sequence.duration {
                    self.state.sequence.duration = time_s;
                }
                let bound = params
                    .get("bind_camera")
                    .or_else(|| params.get("bind"))
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                if bound {
                    self.state.primary_viewport_mut().camera_binding =
                        ViewportCameraBinding::DirectorTimeline;
                }
                self.state.acp_chat.last_activity_pill =
                    format!("Camera keyframed @ {time_s:.2}s");
                Ok(serde_json::json!({
                    "ok": true,
                    "time_s": time_s,
                    "position": [position.x, position.y, position.z],
                    "target": [target.x, target.y, target.z],
                    "fov_deg": fov_degrees,
                    "roll_deg": roll_degrees,
                    "cut": cut,
                    "bound": bound,
                    "summary": format!("Keyframed Director camera at {time_s:.2}s"),
                }))
            }
            "studio.add_light" => {
                let name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Studio Light")
                    .to_owned();
                let kind_str = params
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("point")
                    .trim()
                    .to_ascii_lowercase();
                let position = json_vec3(&params, "position")?;
                let color_rgb = if params.get("color_rgb").is_some() {
                    let c = json_vec3(&params, "color_rgb")?;
                    [
                        c.x.clamp(0.0, 1.0),
                        c.y.clamp(0.0, 1.0),
                        c.z.clamp(0.0, 1.0),
                    ]
                } else {
                    [1.0, 0.92, 0.78]
                };
                let range = json_opt_f32(&params, "range")
                    .unwrap_or(16.0)
                    .clamp(1.0, 128.0);
                let intensity = json_opt_f32(&params, "intensity")
                    .unwrap_or(1.5)
                    .clamp(0.05, 8.0);
                let outer_angle_deg = json_opt_f32(&params, "outer_angle_deg")
                    .unwrap_or(34.0)
                    .clamp(4.0, 89.0);
                let volumetric_cone = params
                    .get("volumetric_cone")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(kind_str == "spot");
                let light_kind = match kind_str.as_str() {
                    "spot" => {
                        let dir = if params.get("direction").is_some() {
                            json_vec3(&params, "direction")?
                        } else {
                            Vec3::NEG_Y
                        };
                        LightKind::Spot {
                            direction: dir.normalize_or(Vec3::NEG_Y),
                            inner_angle_deg: (outer_angle_deg * 0.55).clamp(2.0, outer_angle_deg),
                            outer_angle_deg,
                        }
                    }
                    "point" => LightKind::Point,
                    other => {
                        return Err(format!(
                            "Unknown light kind `{other}` (expected 'point' or 'spot')"
                        ));
                    }
                };
                let idx = self.state.cinematics.lighting.add_light(light_kind, position);
                let light_id = {
                    let light = &mut self.state.cinematics.lighting.lights[idx];
                    light.name = name.clone();
                    light.color_rgb = color_rgb;
                    light.use_kelvin = false;
                    light.range = range;
                    light.intensity = intensity;
                    light.volumetric_cone = volumetric_cone;
                    light.id
                };
                self.state.engine_overrides.cinematics_fx = true;
                self.state.acp_chat.last_activity_pill = format!("Added light: {name}");
                Ok(serde_json::json!({
                    "ok": true,
                    "id": light_id,
                    "index": idx,
                    "name": name,
                    "kind": kind_str,
                    "summary": format!("Added {kind_str} light `{name}`"),
                }))
            }
            "studio.add_particle_emitter" => {
                let name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Particle Emitter")
                    .to_owned();
                let kind_str = params
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("dust")
                    .trim()
                    .to_ascii_lowercase();
                let kind = match kind_str.as_str() {
                    "fire" => ParticleKind::Fire,
                    "smoke" => ParticleKind::Smoke,
                    "magic" => ParticleKind::Magic,
                    "dust" => ParticleKind::Dust,
                    "sparks" | "embers" => ParticleKind::Embers,
                    "rain" | "snow" => ParticleKind::Snow,
                    other => {
                        return Err(format!(
                            "Unknown particle kind `{other}` (expected smoke|sparks|dust|magic|fire|rain)"
                        ));
                    }
                };
                let position = json_vec3(&params, "position")?;
                let rate = json_opt_f32(&params, "rate")
                    .unwrap_or(20.0)
                    .clamp(1.0, 120.0);
                let custom_color = if params.get("color_rgb").is_some() {
                    let c = json_vec3(&params, "color_rgb")?;
                    Some([
                        c.x.clamp(0.0, 1.0),
                        c.y.clamp(0.0, 1.0),
                        c.z.clamp(0.0, 1.0),
                    ])
                } else if kind_str == "rain" {
                    Some([0.55, 0.78, 1.0])
                } else {
                    None
                };

                let idx = self.state.cinematics.lighting.add_emitter(kind, position);
                let emitter_id = {
                    let emitter = &mut self.state.cinematics.lighting.emitters[idx];
                    emitter.name = name.clone();
                    emitter.rate = rate;
                    if let Some(rgb) = custom_color {
                        emitter.color_rgb = rgb;
                    }
                    emitter.id
                };
                self.state.engine_overrides.cinematics_fx = true;
                self.state.acp_chat.last_activity_pill = format!("Added emitter: {name}");
                Ok(serde_json::json!({
                    "ok": true,
                    "id": emitter_id,
                    "index": idx,
                    "name": name,
                    "kind": kind_str,
                    "summary": format!("Added {kind_str} emitter `{name}`"),
                }))
            }
            "studio.spawn_entity" => {
                if !bridge.is_in_world() {
                    return Err(
                        "Cannot spawn entity: no active Horizon world is loaded".to_owned()
                    );
                }
                let raw_kind = params
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "studio.spawn_entity requires string `kind`".to_owned())?;
                let entity_kind = normalize_mc_id(raw_kind);
                let position = json_vec3(&params, "position")?;
                let custom_name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let entity_id = bridge
                    .summon_entity(&entity_kind, position.as_dvec3(), custom_name.as_deref())
                    .map_err(|e| format!("Horizon summon_entity failed: {e}"))?;
                self.state.acp_chat.last_activity_pill = format!("Summoned {entity_kind}");
                Ok(serde_json::json!({
                    "ok": true,
                    "entity_id": entity_id,
                    "kind": entity_kind,
                    "position": [position.x, position.y, position.z],
                    "name": custom_name,
                    "summary": format!("Summoned {entity_kind} (id={entity_id})"),
                }))
            }
            "studio.set_environment" => {
                let mut changes: Vec<String> = Vec::new();
                if let Some(tod) = params.get("time_of_day").and_then(serde_json::Value::as_f64) {
                    let ticks = if (0.0..=1.0).contains(&tod) {
                        (tod * 24_000.0).round() as i64
                    } else {
                        tod.round() as i64
                    };
                    if bridge.is_in_world() {
                        bridge.set_time_of_day(ticks);
                    }
                    self.state.time_of_day = ((ticks.rem_euclid(24_000)) as f32) / 24_000.0;
                    changes.push(format!("time={ticks}"));
                }
                if let Some(preset_name) = params
                    .get("postfx_preset")
                    .and_then(serde_json::Value::as_str)
                {
                    let preset = PostFxPreset::from_name(preset_name).ok_or_else(|| {
                        format!("Unknown postfx_preset `{preset_name}`")
                    })?;
                    self.state.cinematics.postfx = PostFxStack::from_preset(preset);
                    self.state.cinematics.postfx.enabled = preset != PostFxPreset::Clean;
                    self.state.engine_overrides.cinematics_fx = true;
                    changes.push(format!("postfx={preset_name}"));
                }
                if let Some(fish) = params
                    .get("fisheye_curvature")
                    .and_then(serde_json::Value::as_f64)
                {
                    self.state.cinematics.postfx.fisheye_curvature = (fish as f32).clamp(0.0, 1.0);
                    changes.push(format!("fisheye={fish:.2}"));
                }
                if let Some(grain) = params
                    .get("grain_intensity")
                    .or_else(|| params.get("film_grain"))
                    .and_then(serde_json::Value::as_f64)
                {
                    self.state.cinematics.postfx.film_grain = (grain as f32).clamp(0.0, 1.0);
                    changes.push(format!("grain={grain:.2}"));
                }
                if let Some(vig) = params
                    .get("vignette_intensity")
                    .or_else(|| params.get("vignette"))
                    .and_then(serde_json::Value::as_f64)
                {
                    self.state.cinematics.postfx.vignette = (vig as f32).clamp(0.0, 1.0);
                    changes.push(format!("vignette={vig:.2}"));
                }
                if let Some(dur) = params
                    .get("duration_s")
                    .or_else(|| params.get("duration"))
                    .and_then(serde_json::Value::as_f64)
                {
                    self.state.sequence.duration = dur.clamp(0.5, 3600.0);
                    changes.push(format!("duration={:.2}s", self.state.sequence.duration));
                }
                if let Some(ts) = params.get("time_scale").and_then(serde_json::Value::as_f64) {
                    self.state.sequence.time_scale = ts.clamp(0.05, 8.0);
                    changes.push(format!("time_scale={:.2}x", self.state.sequence.time_scale));
                }
                if let Some(lb) = params.get("letterbox").and_then(serde_json::Value::as_bool) {
                    if lb {
                        self.state.cinematics.lens.aspect_guide = AspectRatioGuide::Anamorphic239;
                        self.state.cinematics.postfx.letterbox_aspect = 2.39;
                        self.state.cinematics.postfx.enabled = true;
                        self.state.engine_overrides.cinematics_fx = true;
                    } else {
                        self.state.cinematics.lens.aspect_guide = AspectRatioGuide::Free;
                        self.state.cinematics.postfx.letterbox_aspect = 0.0;
                    }
                    changes.push(format!("letterbox={lb}"));
                }
                let summary = if changes.is_empty() {
                    "Environment unchanged".to_owned()
                } else {
                    format!("Environment: {}", changes.join(", "))
                };
                self.state.acp_chat.last_activity_pill = summary.clone();
                Ok(serde_json::json!({
                    "ok": true,
                    "time_of_day": self.state.time_of_day,
                    "duration_s": self.state.sequence.duration,
                    "time_scale": self.state.sequence.time_scale,
                    "summary": summary,
                }))
            }
            "studio.add_timeline_event" => {
                let time_s = json_req_f64(&params, "time_s")?.max(0.0);
                let kind_str = params
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.add_timeline_event requires string `kind`".to_owned())?
                    .trim()
                    .to_ascii_lowercase();
                let payload = params
                    .get("payload")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| {
                        "studio.add_timeline_event requires string `payload`".to_owned()
                    })?
                    .to_owned();
                let label = params
                    .get("label")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned();

                let ev_kind = match kind_str.as_str() {
                    "play_sfx" => SequencerEventKind::PlaySfx {
                        sound: payload.clone(),
                        volume: 1.0,
                    },
                    "subtitle" => SequencerEventKind::Subtitle {
                        speaker: String::new(),
                        text: payload.clone(),
                        seconds: 3.0,
                    },
                    "set_time" => {
                        let val = payload
                            .trim()
                            .parse::<f64>()
                            .map(serde_json::Value::from)
                            .unwrap_or_else(|_| serde_json::Value::String(payload.clone()));
                        SequencerEventKind::SetVar {
                            name: "time_of_day".to_owned(),
                            value: val,
                        }
                    }
                    "command" => SequencerEventKind::FireLogicEvent {
                        name: payload.clone(),
                    },
                    other => {
                        return Err(format!(
                            "Unknown timeline event kind `{other}` (expected play_sfx|set_time|subtitle|command)"
                        ));
                    }
                };
                let id = self.state.sequencer.add_event(time_s, ev_kind, label);
                self.state.sequencer.write_to(&mut self.state.sequence);
                self.state.acp_chat.last_activity_pill =
                    format!("Added timeline {kind_str} @ {time_s:.2}s");
                Ok(serde_json::json!({
                    "ok": true,
                    "id": id,
                    "time_s": time_s,
                    "kind": kind_str,
                    "payload": payload,
                    "summary": format!("Added {kind_str} cue at {time_s:.2}s"),
                }))
            }
            "studio.playback" => {
                let action = params
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.playback requires string `action`".to_owned())?
                    .trim()
                    .to_ascii_lowercase();
                let time_opt = params.get("time_s").and_then(serde_json::Value::as_f64);
                if let Some(looping) = params.get("looping").and_then(serde_json::Value::as_bool) {
                    self.state.sequence.looping = looping;
                }
                match action.as_str() {
                    "play" => {
                        if let Some(t) = time_opt {
                            self.state.sequence.current_time =
                                t.clamp(0.0, self.state.sequence.duration);
                        }
                        self.state.sequence.playing = true;
                    }
                    "pause" => {
                        if let Some(t) = time_opt {
                            self.state.sequence.current_time =
                                t.clamp(0.0, self.state.sequence.duration);
                        }
                        self.state.sequence.playing = false;
                    }
                    "seek" => {
                        let t = time_opt.ok_or_else(|| {
                            "studio.playback action `seek` requires numeric `time_s`".to_owned()
                        })?;
                        self.state.sequence.current_time =
                            t.clamp(0.0, self.state.sequence.duration);
                    }
                    "stop" => {
                        self.state.sequence.playing = false;
                        self.state.sequence.current_time = 0.0;
                    }
                    "enter_play" => {
                        self.state.enter_play_mode();
                        bridge.set_editor_paused(false);
                        self.apply_effective_play_gamemode(bridge);
                    }
                    "exit_play" => {
                        self.state.exit_play_mode();
                        self.play_cursor_captured = false;
                        bridge.set_cursor_captured(false);
                        bridge.set_gamemode("creative");
                    }
                    other => {
                        return Err(format!(
                            "Unknown playback action `{other}` (expected play|pause|seek|stop|enter_play|exit_play)"
                        ));
                    }
                }
                self.state.acp_chat.last_activity_pill = format!(
                    "Playback: {action} ({:.2}s)",
                    self.state.sequence.current_time
                );
                Ok(serde_json::json!({
                    "ok": true,
                    "action": action,
                    "current_time": self.state.sequence.current_time,
                    "playing": self.state.sequence.playing,
                    "looping": self.state.sequence.looping,
                    "in_play": self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon,
                    "summary": format!("Playback `{action}` at {:.2}s", self.state.sequence.current_time),
                }))
            }
            "studio.load_showcase" => {
                let slug = params
                    .get("slug")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.load_showcase requires string `slug`".to_owned())?;
                let kind = showcase_kind_from_slug(slug).ok_or_else(|| {
                    format!(
                        "Unknown showcase slug `{slug}` (expected sandbox|narrative|sidescroller|surfer|doom|fishing|rpg|dungeons|cave_fall)"
                    )
                })?;
                self.launch_showcase_world(kind, bridge);
                self.state.acp_chat.last_activity_pill =
                    format!("Loaded showcase: {}", kind.short_label());
                Ok(serde_json::json!({
                    "ok": true,
                    "slug": kind.cli_slug(),
                    "showcase": kind.short_label(),
                    "summary": format!("Loaded showcase `{}`", kind.short_label()),
                }))
            }
            "studio.capture_viewport" => {
                let label = params
                    .get("label")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Viewport Snapshot");
                let include_ui = params
                    .get("include_ui")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let path = if include_ui {
                    let abs = self
                        .config
                        .project_root
                        .join(".local")
                        .join("acp_snapshots")
                        .join(format!("ui_snap_{}.png", self.frame_counter));
                    self.pending_ui_screenshot = Some(abs.clone());
                    abs
                } else {
                    self.queue_chat_viewport_snapshot(label)
                };
                let path_str = path.to_string_lossy().into_owned();
                Ok(serde_json::json!({
                    "ok": true,
                    "path": path_str,
                    "label": label,
                    "include_ui": include_ui,
                    "queued": true,
                    "summary": format!("Queued viewport capture `{path_str}`"),
                }))
            }
            "studio.post_chat_update" => {
                if let Some(msg) = params
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    self.state.acp_chat.push_assistant_message(msg, Vec::new());
                }
                if let Some(pill) = params
                    .get("activity_pill")
                    .and_then(serde_json::Value::as_str)
                {
                    self.state.acp_chat.last_activity_pill = pill.to_owned();
                }
                let plan_title_opt = params
                    .get("plan_title")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                if let Some(raw_tasks) = params
                    .get("tasks")
                    .and_then(serde_json::Value::as_array)
                {
                    let mut items = Vec::with_capacity(raw_tasks.len());
                    for entry in raw_tasks {
                        let title = entry
                            .get("title")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned();
                        if title.is_empty() {
                            continue;
                        }
                        let done = entry
                            .get("done")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let in_progress = entry
                            .get("in_progress")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        items.push(ChatTaskItem {
                            title,
                            done,
                            in_progress,
                        });
                    }
                    let title = plan_title_opt
                        .unwrap_or_else(|| self.state.acp_chat.task_plan_title.clone());
                    self.state.acp_chat.set_plan(title, items);
                } else if let Some(title) = plan_title_opt {
                    self.state.acp_chat.task_plan_title = title;
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "message_count": self.state.acp_chat.messages.len(),
                    "task_count": self.state.acp_chat.tasks.len(),
                    "summary": "Updated Studio AI Chat pane",
                }))
            }
            "studio.list_sounds" => {
                let query = params
                    .get("query")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let category = params
                    .get("category")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                let limit = params
                    .get("limit")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(40)
                    .clamp(1, 200) as usize;
                let mc_matches: Vec<serde_json::Value> = self
                    .state
                    .mc_sound_catalog
                    .iter()
                    .filter(|e| {
                        (category.is_empty() || category == "all" || e.category == category)
                            && (query.is_empty()
                                || e.id.to_ascii_lowercase().contains(&query)
                                || e.subtitle
                                    .as_deref()
                                    .is_some_and(|s| s.to_ascii_lowercase().contains(&query)))
                    })
                    .take(limit)
                    .map(|e| {
                        serde_json::json!({
                            "id": e.id,
                            "category": e.category,
                            "variants": e.variants.len(),
                            "stream": e.stream,
                        })
                    })
                    .collect();
                let synth_keys: Vec<&str> = StudioSfx::ALL
                    .iter()
                    .map(|s| s.key())
                    .filter(|k| query.is_empty() || k.contains(&query))
                    .collect();
                Ok(serde_json::json!({
                    "ok": true,
                    "mc_sounds_prepared": self.state.mc_sounds_prepared,
                    "mc_total_count": self.state.mc_sound_catalog.len(),
                    "mc_sounds": mc_matches,
                    "studio_sfx_keys": synth_keys,
                    "project_overrides": &self.state.sequence.audio_overrides,
                    "summary": format!(
                        "Found {} matching legal MC sounds ({} total) and {} synth keys",
                        mc_matches.len(),
                        self.state.mc_sound_catalog.len(),
                        synth_keys.len()
                    ),
                }))
            }
            "studio.add_audio_clip" => {
                let source_kind = params
                    .get("source_kind")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.add_audio_clip requires `source_kind`".to_owned())?
                    .trim()
                    .to_ascii_lowercase();
                let source_val = params
                    .get("source")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.add_audio_clip requires `source`".to_owned())?
                    .trim()
                    .to_owned();
                if source_val.is_empty() {
                    return Err("studio.add_audio_clip `source` cannot be empty".to_owned());
                }
                let source = match source_kind.as_str() {
                    "custom_file" => AudioSource::CustomFile {
                        path: source_val.clone(),
                    },
                    "minecraft_event" => AudioSource::MinecraftEvent {
                        event_id: AudioSource::normalize_mc_id(&source_val),
                        variant_seed: params
                            .get("variant_seed")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(1),
                    },
                    "studio_sfx" => AudioSource::StudioSfx {
                        key: source_val.clone(),
                    },
                    other => {
                        return Err(format!(
                            "Unknown source_kind `{other}` (expected custom_file|minecraft_event|studio_sfx)"
                        ));
                    }
                };
                self.state.sequence.ensure_audio_tracks_and_ids();
                let track_hint = params
                    .get("track")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("sfx")
                    .trim()
                    .to_ascii_lowercase();
                let target_bus = match track_hint.as_str() {
                    "dialogue" | "vo" | "voice" => Some(AudioBus::Dialogue),
                    "music" | "mus" => Some(AudioBus::Music),
                    "ambience" | "ambient" | "amb" => Some(AudioBus::Ambience),
                    "sfx" => Some(AudioBus::Sfx),
                    _ => None,
                };
                let track_id = self
                    .state
                    .sequence
                    .audio_tracks
                    .iter()
                    .find(|t| {
                        t.name.eq_ignore_ascii_case(&track_hint)
                            || target_bus.is_some_and(|b| t.bus == b)
                    })
                    .or_else(|| self.state.sequence.audio_tracks.first())
                    .map_or(1, |t| t.id);

                let name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| source.display_label());
                let start_time = params
                    .get("start_time")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(self.state.sequence.current_time)
                    .max(0.0);

                let mut clip = AudioTrackClip {
                    id: 0,
                    track_id,
                    name: name.clone(),
                    start_time,
                    volume: params
                        .get("volume")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(1.0)
                        .clamp(0.0, 2.0) as f32,
                    pitch: params
                        .get("pitch")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(1.0)
                        .clamp(0.25, 2.5) as f32,
                    fade_in_s: params
                        .get("fade_in_s")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.0)
                        .max(0.0) as f32,
                    fade_out_s: params
                        .get("fade_out_s")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(0.0)
                        .max(0.0) as f32,
                    looping: params
                        .get("looping")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    spatial_pos: params
                        .get("spatial_pos")
                        .and_then(serde_json::Value::as_array)
                        .filter(|a| a.len() == 3)
                        .and_then(|a| {
                            Some([
                                a[0].as_f64()? as f32,
                                a[1].as_f64()? as f32,
                                a[2].as_f64()? as f32,
                            ])
                        }),
                    attach_actor: params
                        .get("attach_actor")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    fallback_sfx: params
                        .get("fallback_sfx")
                        .and_then(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    ..AudioTrackClip::default()
                };
                clip.set_source(source);
                self.state.begin_doc_edit("ACP Add Audio Clip");
                let clip_id = self.state.sequence.add_audio_clip(clip);
                self.state.set_single_selection(Selection::AudioClip(clip_id));
                self.state.commit_doc_edit();
                self.state.acp_chat.last_activity_pill =
                    format!("Added audio '{name}' @ {start_time:.2}s");
                Ok(serde_json::json!({
                    "ok": true,
                    "clip_id": clip_id,
                    "track_id": track_id,
                    "name": name,
                    "start_time": start_time,
                    "summary": format!("Added audio clip #{clip_id} '{name}' @ {start_time:.2}s"),
                }))
            }
            "studio.remove_audio_clip" => {
                let clip_id = params.get("clip_id").and_then(serde_json::Value::as_u64);
                let name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if clip_id.is_none() && name.is_none() {
                    return Err("studio.remove_audio_clip requires `clip_id` or `name`".to_owned());
                }
                let before = self.state.sequence.audio_clips.len();
                self.state.begin_doc_edit("ACP Remove Audio Clip");
                self.state.sequence.audio_clips.retain(|c| {
                    if let Some(id) = clip_id {
                        c.id != id
                    } else if let Some(n) = name {
                        !c.name.eq_ignore_ascii_case(n)
                    } else {
                        true
                    }
                });
                self.state.commit_doc_edit();
                let removed = before.saturating_sub(self.state.sequence.audio_clips.len());
                Ok(serde_json::json!({
                    "ok": true,
                    "removed": removed,
                    "remaining": self.state.sequence.audio_clips.len(),
                    "summary": format!("Removed {removed} audio clip(s)"),
                }))
            }
            "studio.override_sfx" => {
                let cue_key = params
                    .get("cue_key")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.override_sfx requires `cue_key`".to_owned())?
                    .trim()
                    .to_owned();
                let source_kind = params
                    .get("source_kind")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.override_sfx requires `source_kind`".to_owned())?
                    .trim()
                    .to_ascii_lowercase();
                if cue_key.is_empty() {
                    return Err("studio.override_sfx `cue_key` cannot be empty".to_owned());
                }
                self.state.begin_doc_edit("ACP Override SFX");
                if source_kind == "reset" {
                    self.state.sequence.audio_overrides.remove(&cue_key);
                    self.state.commit_doc_edit();
                    return Ok(serde_json::json!({
                        "ok": true,
                        "cue_key": cue_key,
                        "reset": true,
                        "summary": format!("Reset SFX override `{cue_key}` to default"),
                    }));
                }
                let source_val = params
                    .get("source")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.override_sfx requires `source`".to_owned())?
                    .trim()
                    .to_owned();
                let source = match source_kind.as_str() {
                    "custom_file" => AudioSource::CustomFile { path: source_val },
                    "minecraft_event" => AudioSource::MinecraftEvent {
                        event_id: AudioSource::normalize_mc_id(&source_val),
                        variant_seed: 1,
                    },
                    "studio_sfx" => AudioSource::StudioSfx { key: source_val },
                    other => {
                        return Err(format!(
                            "Unknown source_kind `{other}` (expected custom_file|minecraft_event|studio_sfx|reset)"
                        ));
                    }
                };
                let label = source.display_label();
                self.state
                    .sequence
                    .audio_overrides
                    .insert(cue_key.clone(), source);
                self.state.commit_doc_edit();
                Ok(serde_json::json!({
                    "ok": true,
                    "cue_key": cue_key,
                    "binding": label,
                    "summary": format!("Overrode `{cue_key}` -> {label}"),
                }))
            }
            "studio.list_imported_mods" => {
                let include_reports = params
                    .get("include_reports")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true);
                let imported_root = self.imported_mods_root();
                let reg = load_imported_mods_registry(&imported_root);
                let live_modded_blocks: Vec<String> = self
                    .state
                    .block_catalog
                    .entries
                    .iter()
                    .filter(|e| e.category == studio_world::catalog::BlockCategory::Modded)
                    .map(|e| e.id.clone())
                    .collect();
                let mods_json: Vec<serde_json::Value> = reg
                    .mods
                    .iter()
                    .map(|m| {
                        let report = if include_reports {
                            load_import_report(&imported_root, &m.mod_id)
                        } else {
                            None
                        };
                        serde_json::json!({
                            "mod_id": m.mod_id,
                            "original_id": m.original_id,
                            "name": m.name,
                            "version": m.version,
                            "license": m.license,
                            "loader": m.loader.label(),
                            "enabled": m.enabled,
                            "blocks_registered": m.blocks_registered,
                            "total_block_states": m.total_block_states,
                            "standalone_items": m.standalone_items,
                            "sounds": m.sounds,
                            "textures": m.textures,
                            "java_classes": m.java_classes,
                            "dev_mod_dir": m.dev_mod_dir.display().to_string(),
                            "report": report,
                        })
                    })
                    .collect();
                Ok(serde_json::json!({
                    "ok": true,
                    "imported_mod_count": mods_json.len(),
                    "live_modded_block_count": live_modded_blocks.len(),
                    "live_modded_blocks_sample": live_modded_blocks.into_iter().take(40).collect::<Vec<_>>(),
                    "mods": mods_json,
                }))
            }
            "studio.import_java_mod" => {
                let jar_str = params
                    .get("jar_path")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.import_java_mod requires `jar_path`".to_owned())?
                    .trim();
                if jar_str.is_empty() {
                    return Err("studio.import_java_mod `jar_path` cannot be empty".to_owned());
                }
                let report = self.import_java_mod_inner(Path::new(jar_str))?;
                let summary = report.summary_line();
                Ok(serde_json::json!({
                    "ok": true,
                    "restart_required_to_mount_blocks": true,
                    "summary": summary,
                    "report": report,
                }))
            }
            "studio.list_mod_behaviors" => {
                let mod_filter = params
                    .get("mod_id")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());
                let packs: Vec<&ModBehaviorPack> = self
                    .mod_behaviors
                    .iter()
                    .filter(|p| {
                        mod_filter
                            .as_deref()
                            .is_none_or(|f| p.mod_id.eq_ignore_ascii_case(f))
                    })
                    .collect();
                let total_rules: usize = packs.iter().map(|p| p.rules.len()).sum();
                Ok(serde_json::json!({
                    "ok": true,
                    "pack_count": packs.len(),
                    "total_rules": total_rules,
                    "packs": packs,
                }))
            }
            "studio.attach_mod_behavior" => {
                let mod_id = params
                    .get("mod_id")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.attach_mod_behavior requires `mod_id`".to_owned())?
                    .trim()
                    .to_owned();
                let rule_id = params
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.attach_mod_behavior requires `id`".to_owned())?
                    .trim()
                    .to_owned();
                if mod_id.is_empty() || rule_id.is_empty() {
                    return Err("`mod_id` and `id` cannot be empty".to_owned());
                }
                let remove = params
                    .get("remove")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let imported_root = self.imported_mods_root();
                let pack_idx = if let Some(idx) = self
                    .mod_behaviors
                    .iter()
                    .position(|p| p.mod_id.eq_ignore_ascii_case(&mod_id))
                {
                    idx
                } else {
                    self.mod_behaviors.push(ModBehaviorPack {
                        mod_id: mod_id.clone(),
                        rules: Vec::new(),
                    });
                    self.mod_behaviors.len() - 1
                };
                if remove {
                    let removed = remove_behavior_rule(&mut self.mod_behaviors[pack_idx], &rule_id);
                    let saved = save_mod_behaviors(&imported_root, &self.mod_behaviors[pack_idx])?;
                    return Ok(serde_json::json!({
                        "ok": true,
                        "mod_id": mod_id,
                        "id": rule_id,
                        "removed": removed,
                        "file": saved.display().to_string(),
                    }));
                }

                let block_pattern = params
                    .get("block_pattern")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.attach_mod_behavior requires `block_pattern`".to_owned())?
                    .trim()
                    .to_owned();
                let action_kind = params
                    .get("action_kind")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| "studio.attach_mod_behavior requires `action_kind`".to_owned())?
                    .trim()
                    .to_ascii_lowercase();
                let action = match action_kind.as_str() {
                    "toggle_property" => {
                        let property = params
                            .get("property")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| "toggle_property requires `property`".to_owned())?
                            .trim()
                            .to_owned();
                        ModBlockAction::ToggleProperty { property }
                    }
                    "cycle_property" => {
                        let property = params
                            .get("property")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| "cycle_property requires `property`".to_owned())?
                            .trim()
                            .to_owned();
                        let values: Vec<String> = params
                            .get("values")
                            .and_then(serde_json::Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_str().map(str::to_owned))
                                    .collect()
                            })
                            .unwrap_or_default();
                        if values.len() < 2 {
                            return Err("cycle_property requires at least 2 `values`".to_owned());
                        }
                        ModBlockAction::CycleProperty { property, values }
                    }
                    "seat" => ModBlockAction::Seat {
                        seat_y_offset: params
                            .get("seat_y_offset")
                            .and_then(serde_json::Value::as_f64)
                            .unwrap_or(0.46) as f32,
                    },
                    "bounce_pad" => ModBlockAction::BouncePad {
                        bounce_velocity: params
                            .get("bounce_velocity")
                            .and_then(serde_json::Value::as_f64)
                            .unwrap_or(0.88) as f32,
                    },
                    "play_sound_effect" => ModBlockAction::PlaySoundEffect,
                    "trigger_logic_event" => {
                        let event_name = params
                            .get("event_name")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| "trigger_logic_event requires `event_name`".to_owned())?
                            .trim()
                            .to_owned();
                        ModBlockAction::TriggerLogicEvent { event_name }
                    }
                    other => {
                        return Err(format!("Unknown action_kind `{other}`"));
                    }
                };
                let label = params
                    .get("label")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| rule_id.clone());
                let rule = ModBlockBehaviorRule {
                    id: rule_id.clone(),
                    label,
                    block_pattern,
                    require_sneak: params
                        .get("require_sneak")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    action,
                    sound_on: params
                        .get("sound_on")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty()),
                    sound_off: params
                        .get("sound_off")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty()),
                    particle: params
                        .get("particle")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty()),
                    prompt: params
                        .get("prompt")
                        .and_then(serde_json::Value::as_str)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty()),
                };
                upsert_behavior_rule(&mut self.mod_behaviors[pack_idx], rule.clone());
                let saved = save_mod_behaviors(&imported_root, &self.mod_behaviors[pack_idx])?;
                Ok(serde_json::json!({
                    "ok": true,
                    "mod_id": mod_id,
                    "rule": rule,
                    "file": saved.display().to_string(),
                }))
            }
            "studio.interact_block" => {
                let x = params
                    .get("x")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| "studio.interact_block requires integer `x`".to_owned())?
                    as i32;
                let y = params
                    .get("y")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| "studio.interact_block requires integer `y`".to_owned())?
                    as i32;
                let z = params
                    .get("z")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| "studio.interact_block requires integer `z`".to_owned())?
                    as i32;
                let sneak = params
                    .get("sneak")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let cell = IVec3::new(x, y, z);
                let before = bridge.get_block_state(cell);
                if let Some(res) = self.trigger_mod_block_interaction(bridge, cell, sneak, true, false) {
                    Ok(res)
                } else {
                    Ok(serde_json::json!({
                        "ok": false,
                        "cell": [x, y, z],
                        "block": before,
                        "summary": format!("No matching mod behavior rule for `{before}` (sneak={sneak})"),
                    }))
                }
            }
            "studio.analyze_mod_subsystems" => {
                let imported_root = self.imported_mods_root();
                let open_modal = params
                    .get("open_modal")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let requested = params
                    .get("mod_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());

                let plans = if let Some(mod_id) = requested {
                    let plan = analyze_mod_subsystems(&imported_root, mod_id)?;
                    self.mod_subsystem_plans.retain(|p| p.mod_id != plan.mod_id);
                    self.mod_subsystem_plans.push(plan.clone());
                    vec![plan]
                } else {
                    let reg = load_imported_mods_registry(&imported_root);
                    let mut analyzed = Vec::new();
                    for m in &reg.mods {
                        if let Ok(plan) = analyze_mod_subsystems(&imported_root, &m.mod_id) {
                            analyzed.push(plan);
                        }
                    }
                    self.mod_subsystem_plans = analyzed.clone();
                    analyzed
                };
                self.sync_mod_subsystems_to_ui();
                if open_modal {
                    self.state.mod_subsystems_open = true;
                }
                Ok(serde_json::json!({
                    "ok": true,
                    "count": plans.len(),
                    "plans": plans,
                }))
            }
            "studio.scaffold_wasm_mod" => {
                let imported_root = self.imported_mods_root();
                let mod_id = params
                    .get("mod_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| self.state.imported_mods.first().map(|m| m.mod_id.clone()))
                    .ok_or_else(|| {
                        "studio.scaffold_wasm_mod requires `mod_id` (or at least one imported mod)"
                            .to_owned()
                    })?;
                let subsystems: Vec<ModSubsystemKind> = params
                    .get("subsystems")
                    .and_then(serde_json::Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(serde_json::Value::as_str)
                            .filter_map(ModSubsystemKind::from_str_loose)
                            .collect()
                    })
                    .unwrap_or_default();
                let horizon_api_path = self
                    .config
                    .project_root
                    .join("vendor")
                    .join("horizon")
                    .join("crates")
                    .join("horizon-mod-api");
                let report = scaffold_wasm_mod_project(
                    &imported_root,
                    &mod_id,
                    &subsystems,
                    &horizon_api_path,
                )?;
                self.mod_subsystem_plans = load_or_analyze_all_mod_subsystems(&imported_root);
                self.sync_mod_subsystems_to_ui();
                self.show_mod_toast(
                    format!(
                        "Scaffolded Horizon WASM crate: {}",
                        report.project_dir.display()
                    ),
                    3.2,
                );
                Ok(serde_json::json!({
                    "ok": true,
                    "report": report,
                }))
            }
            "studio.open_mod_appliance" => {
                let x = params
                    .get("x")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| "studio.open_mod_appliance requires integer `x`".to_owned())?
                    as i32;
                let y = params
                    .get("y")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| "studio.open_mod_appliance requires integer `y`".to_owned())?
                    as i32;
                let z = params
                    .get("z")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(|| "studio.open_mod_appliance requires integer `z`".to_owned())?
                    as i32;
                let cell = IVec3::new(x, y, z);
                let action = params
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("open");

                match action {
                    "close" => {
                        self.close_active_mod_overlay(bridge);
                        Ok(serde_json::json!({ "ok": true, "closed": true }))
                    }
                    "cook" => {
                        let recipe_id = params.get("recipe_id").and_then(serde_json::Value::as_str);
                        self.start_mod_appliance_cooking(bridge, cell, recipe_id)
                    }
                    "collect" => self.collect_mod_appliance_output(bridge, cell),
                    "generator_on" => Ok(self.set_mod_generator_active(bridge, cell, true)),
                    "generator_off" => Ok(self.set_mod_generator_active(bridge, cell, false)),
                    "refuel" => {
                        let before = bridge.get_block_state(cell);
                        let bare = before.split('[').next().unwrap_or(&before);
                        let g = self
                            .mod_entity_store
                            .get_or_create_generator(cell.x, cell.y, cell.z, bare, true);
                        g.fuel_percent = 100.0;
                        self.mod_entity_store_dirty = true;
                        self.refresh_active_mod_overlay_view(bridge);
                        self.save_mod_entity_store_if_dirty(bridge);
                        Ok(serde_json::json!({ "ok": true, "fuel_percent": 100.0 }))
                    }
                    "toggle_device" => {
                        let res = self
                            .trigger_mod_block_interaction(bridge, cell, false, false, false)
                            .unwrap_or_else(|| serde_json::json!({ "ok": false }));
                        self.refresh_active_mod_overlay_view(bridge);
                        Ok(res)
                    }
                    "next_channel" => Ok(self.cycle_mod_television_channel(bridge, cell)),
                    "take_slot" => {
                        let slot = params
                            .get("slot")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0) as usize;
                        let before = bridge.get_block_state(cell);
                        let bare = before.split('[').next().unwrap_or(&before);
                        let taken = {
                            let c = self
                                .mod_entity_store
                                .get_or_create_container(cell.x, cell.y, cell.z, bare);
                            c.slots.get_mut(slot).and_then(Option::take)
                        };
                        if let Some(item) = taken {
                            self.mod_entity_store_dirty = true;
                            let _ = bridge.run_command_async(&format!(
                                "give @p {} {}",
                                item.item_id, item.count
                            ));
                            self.refresh_active_mod_overlay_view(bridge);
                            self.save_mod_entity_store_if_dirty(bridge);
                            Ok(serde_json::json!({ "ok": true, "taken": item }))
                        } else {
                            Ok(serde_json::json!({ "ok": false, "summary": "Slot empty" }))
                        }
                    }
                    "stock_item" => {
                        let item_id = params
                            .get("item_id")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("minecraft:potato");
                        let count = params
                            .get("count")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(4) as u8;
                        let before = bridge.get_block_state(cell);
                        let bare = before.split('[').next().unwrap_or(&before);
                        let stacked = {
                            let c = self
                                .mod_entity_store
                                .get_or_create_container(cell.x, cell.y, cell.z, bare);
                            if let Some(slot) = c.slots.iter_mut().find(|s| s.is_none()) {
                                *slot = Some(ModItemStack::new(item_id, count));
                                true
                            } else {
                                false
                            }
                        };
                        self.mod_entity_store_dirty = true;
                        self.refresh_active_mod_overlay_view(bridge);
                        self.save_mod_entity_store_if_dirty(bridge);
                        Ok(serde_json::json!({ "ok": stacked, "item_id": item_id, "count": count }))
                    }
                    _ => self
                        .open_mod_overlay_for_cell(bridge, cell)
                        .ok_or_else(|| {
                            format!(
                                "Block at ({x},{y},{z}) (`{}`) does not have a Fase 3 overlay",
                                bridge.get_block_state(cell)
                            )
                        }),
                }
            }
            "studio.set_audio" => {
                if let Some(m) = params.get("muted").and_then(serde_json::Value::as_bool) {
                    self.state.audio_muted = m;
                    self.audio.set_muted(m);
                }
                if let Some(v) = params.get("master").and_then(serde_json::Value::as_f64) {
                    let clamped = (v as f32).clamp(0.0, 1.0);
                    self.state.audio_volume = clamped;
                    self.audio.set_volume(clamped);
                }
                if let Some(v) = params.get("music").and_then(serde_json::Value::as_f64) {
                    self.state.game_audio_music = (v as f32).clamp(0.0, 1.0);
                }
                if let Some(v) = params.get("blocks").and_then(serde_json::Value::as_f64) {
                    self.state.game_audio_blocks = (v as f32).clamp(0.0, 1.0);
                }
                if let Some(v) = params.get("ambient").and_then(serde_json::Value::as_f64) {
                    self.state.game_audio_ambient = (v as f32).clamp(0.0, 1.0);
                }
                if let Some(v) = params.get("entities").and_then(serde_json::Value::as_f64) {
                    self.state.game_audio_entities = (v as f32).clamp(0.0, 1.0);
                }
                if let Some(open) = params.get("popup_open").and_then(serde_json::Value::as_bool) {
                    self.state.audio_popup_open = open;
                }
                self.sync_horizon_game_audio(bridge);
                let (gm, gmu, gbl, gam, gent) = bridge.game_audio_volumes();
                Ok(serde_json::json!({
                    "ok": true,
                    "muted": self.state.audio_muted,
                    "popup_open": self.state.audio_popup_open,
                    "game_volumes": {
                        "master": gm,
                        "music": gmu,
                        "blocks": gbl,
                        "ambient": gam,
                        "entities": gent,
                    }
                }))
            }
            "studio.horror_stage" => {
                let stage = params
                    .get("stage")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("title");
                let ev = self.state.horror_engine.jump_to_stage(stage);
                self.apply_horror_events(bridge, ev);
                Ok(serde_json::json!({
                    "ok": true,
                    "stage": stage,
                    "phase": format!("{:?}", self.state.horror_engine.phase),
                    "health": self.state.horror_engine.health,
                    "boxes_placed": self.state.horror_engine.boxes_placed_count(),
                    "carried_box": self.state.horror_engine.carried_box_idx,
                    "entity_visible": self.state.horror_engine.entity_visible,
                }))
            }
            "studio.list_schematics" => {
                let scope_filter = params
                    .get("scope")
                    .and_then(serde_json::Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase());
                let schematics: Vec<serde_json::Value> = self
                    .state
                    .schematics
                    .items
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, s)| {
                        let scope_str = match self.state.schematics.scope_of(idx) {
                            SchematicScope::BuiltIn => "built_in",
                            SchematicScope::Global => "global",
                            SchematicScope::Project => "project",
                            SchematicScope::VanillaStructure => "vanilla_structure",
                        };
                        if let Some(ref f) = scope_filter
                            && !f.is_empty()
                            && f != "all"
                            && f != scope_str
                        {
                            return None;
                        }
                        Some(serde_json::json!({
                            "id": s.id,
                            "name": s.name,
                            "scope": scope_str,
                            "size": s.size,
                            "block_count": s.block_count(),
                            "palette_count": s.palette.len(),
                        }))
                    })
                    .collect();
                Ok(serde_json::json!({
                    "schematics": schematics,
                    "selected": self.state.schematics.selected,
                }))
            }
            "studio.capture_schematic" => {
                if !bridge.is_in_world() {
                    return Err(
                        "Cannot capture schematic: no active Horizon world is loaded".to_owned(),
                    );
                }
                let name = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        "studio.capture_schematic requires non-empty string `name`".to_owned()
                    })?
                    .to_owned();
                let min_v = json_ivec3(&params, "min")?;
                let max_v = json_ivec3(&params, "max")?;
                let lo = min_v.min(max_v);
                let hi = min_v.max(max_v);
                let dx = i64::from(hi.x) - i64::from(lo.x) + 1;
                let dy = i64::from(hi.y) - i64::from(lo.y) + 1;
                let dz = i64::from(hi.z) - i64::from(lo.z) + 1;
                if dx > 64 || dy > 64 || dz > 64 {
                    return Err(format!(
                        "studio.capture_schematic dimensions ({dx}x{dy}x{dz}) exceed limit of 64 blocks per axis"
                    ));
                }
                let to_project = params
                    .get("to_project")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                    || params
                        .get("scope")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case("project"));

                let schem =
                    Schematic::from_world_blocks(name, lo, hi, |c| bridge.get_block_state(c));
                let id = schem.id.clone();
                let final_name = schem.name.clone();
                let size = schem.size;
                let block_count = schem.block_count();

                let (target_dir, scope, scope_str) = if to_project {
                    if let Some(world_dir) = bridge.active_world_dir() {
                        (
                            schematics_dir_for_world(&world_dir),
                            SchematicScope::Project,
                            "project",
                        )
                    } else {
                        (
                            self.global_schematics_dir.clone(),
                            SchematicScope::Global,
                            "global",
                        )
                    }
                } else {
                    (
                        self.global_schematics_dir.clone(),
                        SchematicScope::Global,
                        "global",
                    )
                };

                let idx = self
                    .state
                    .schematics
                    .add_or_replace_with_scope(schem, scope);
                let saved_path = SchematicLibrary::save_schematic_to_dir(
                    &self.state.schematics.items[idx],
                    &target_dir,
                )?;
                self.audio.play(StudioSfx::TriggerChime);
                self.state.status_message = format!(
                    "Captured schematic '{final_name}' ({}×{}×{}, {block_count} blocks) -> {}",
                    size[0],
                    size[1],
                    size[2],
                    saved_path.display()
                );
                self.state.acp_chat.last_activity_pill =
                    format!("Captured schematic '{final_name}' ({block_count} blk)");
                Ok(serde_json::json!({
                    "ok": true,
                    "id": id,
                    "name": final_name,
                    "scope": scope_str,
                    "size": size,
                    "block_count": block_count,
                    "path": saved_path.display().to_string(),
                }))
            }
            "studio.paste_schematic" => {
                if !bridge.is_in_world() {
                    return Err(
                        "Cannot paste schematic: no active Horizon world is loaded".to_owned(),
                    );
                }
                let name = params
                    .get("name")
                    .or_else(|| params.get("schematic"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        "studio.paste_schematic requires non-empty string `name`".to_owned()
                    })?;
                let origin = json_ivec3(&params, "origin")?;
                let raw_rot = params
                    .get("rotation")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(0);
                let rotation: u8 = if raw_rot != 0 && raw_rot % 90 == 0 {
                    (raw_rot / 90).rem_euclid(4) as u8
                } else {
                    raw_rot.rem_euclid(4) as u8
                };
                let flip_x = params
                    .get("flip_x")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let flip_z = params
                    .get("flip_z")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let skip_air = params
                    .get("skip_air")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true);

                let schem = self
                    .state
                    .schematics
                    .find_by_name(name)
                    .cloned()
                    .ok_or_else(|| format!("Schematic `{name}` not found in library"))?;
                let transformed = schem.transformed(rotation, flip_x, flip_z);
                let edits = transformed.to_world_edits(origin, skip_air);
                let label = format!("Paste Schematic '{}'", schem.name);
                let blocks_applied = self.apply_fast_voxel_edits(bridge, edits, &label)?;
                self.state.acp_chat.last_activity_pill =
                    format!("Pasted '{}' ({blocks_applied} blocks)", schem.name);
                Ok(serde_json::json!({
                    "ok": true,
                    "id": schem.id,
                    "name": schem.name,
                    "blocks_applied": blocks_applied,
                }))
            }
            "studio.create_world" => {
                let raw_folder = params
                    .get("folder_name")
                    .or_else(|| params.get("name"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        "studio.create_world requires non-empty string `folder_name`".to_owned()
                    })?;
                let folder_name = sanitize_folder_name(raw_folder);
                let display_name = params
                    .get("display_name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(raw_folder)
                    .to_owned();
                let seed = params
                    .get("seed")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(1404);
                let freeze_time_and_weather = params
                    .get("freeze_time_and_weather")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true);
                let template = match params
                    .get("template")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("superflat")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "void" => StudioWorldTemplate::EmptyVoid {
                        seed,
                        starter_platform: true,
                    },
                    "overworld" | "vanilla" => StudioWorldTemplate::VanillaOverworld {
                        seed,
                        structures: true,
                    },
                    _ => surface_y64_superflat_template(seed),
                };

                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                self.state.exit_play_mode();
                self.state.active_showcase = None;
                self.state.surfer_active = false;
                self.state.doom_active = false;
                self.state.fishing_active = false;
                self.state.sidescroller_active = false;
                self.state.dungeons_active = false;
                self.state.cave_fall_active = false;
                self.state.horror_active = false;
                self.pending_showcase = None;

                let req = StudioWorldProjectRequest {
                    folder_name: folder_name.clone(),
                    display_name: display_name.clone(),
                    template,
                    creative: true,
                    allow_commands: true,
                    freeze_time_and_weather,
                };
                let dir = bridge.create_and_open_world_project(req)?;
                let mut seq = Sequence::demo();
                seq.name = display_name.clone();
                seq.duration = 16.0;
                seq.current_time = 0.0;
                seq.playing = false;
                seq.camera = studio_timeline::CameraTrack::default();
                seq.actors.clear();
                seq.world_edits.clear();
                seq.audio_clips.clear();
                seq.extra_sequences.clear();
                seq.extensions.clear();
                self.state.sequence = seq;
                self.state.sync_extensions_from_sequence();
                self.state.cinematics.lighting.lights.clear();
                self.state.cinematics.lighting.emitters.clear();
                self.state.custom_models.clear();
                self.state.pending_placed_models_reload.clear();
                self.state.active_experience_name = display_name.clone();
                self.state.show_welcome_on_startup = false;
                self.state.world_hub_open = false;
                self.state.world_spawn = Vec3::new(0.5, 64.0, 14.5);
                self.synced_world_dir = Some(dir.clone());
                self.world_camera_initialized = true;
                self.in_world_frames = 0;
                self.state.voxel.history.clear();
                self.state.voxel.box_anchor = None;
                self.refresh_world_projects(bridge);
                self.state.acp_chat.last_activity_pill =
                    format!("Created world '{display_name}'");
                self.state.status_message =
                    format!("Created Horizon world '{display_name}' ({})", dir.display());
                Ok(serde_json::json!({
                    "ok": true,
                    "folder_name": folder_name,
                    "display_name": display_name,
                    "dir": dir.display().to_string(),
                }))
            }
            "studio.import_bbmodel" => {
                let raw_path = params
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        "studio.import_bbmodel requires non-empty string `path`".to_owned()
                    })?;
                let candidate = PathBuf::from(raw_path);
                let resolved = if candidate.is_absolute() {
                    candidate
                } else {
                    self.config.project_root.join(&candidate)
                };
                let mut model = studio_rigging::CustomModel::load_bbmodel(&resolved)?;
                if let Some(name_override) = params
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    model.name = name_override.to_owned();
                }
                let position = json_vec3(&params, "position")?;
                let rotation_deg = if params.get("rotation_deg").is_some() {
                    json_vec3(&params, "rotation_deg")?
                } else {
                    Vec3::ZERO
                };
                let scale = params
                    .get("scale")
                    .and_then(serde_json::Value::as_f64)
                    .map(|v| (v as f32).clamp(0.05, 25.0))
                    .unwrap_or(1.0);
                let model_name = model.name.clone();
                let cube_count = model.cubes.len();
                let bone_names = model.bone_names();
                let has_tex = model.embedded_texture.is_some();
                let idx = self.state.custom_models.len();
                self.state.custom_models.push(studio_editor::ui::PlacedModel {
                    model,
                    position,
                    rotation_deg,
                    scale,
                    source_path: Some(raw_path.to_owned()),
                    texture_slot: None,
                    parent_track: studio_timeline::ParentConstraintTrack::default(),
                    transform_track: studio_timeline::ObjectTransformTrack::default(),
                    bone_tracks: BTreeMap::new(),
                });
                if has_tex {
                    self.state
                        .pending_commands
                        .push(StudioCommand::UploadBbModelTexture(idx));
                }
                self.state.selection = Selection::CustomModel(idx);
                self.state.acp_chat.last_activity_pill =
                    format!("Placed .bbmodel '{model_name}'");
                Ok(serde_json::json!({
                    "ok": true,
                    "index": idx,
                    "name": model_name,
                    "position": position.to_array(),
                    "rotation_deg": rotation_deg.to_array(),
                    "scale": scale,
                    "cube_count": cube_count,
                    "bones": bone_names,
                    "has_embedded_texture": has_tex,
                }))
            }
            "studio.keyframe_bbmodel" => {
                if self.state.custom_models.is_empty() {
                    return Err("No placed .bbmodel objects in scene".to_owned());
                }
                let idx = if let Some(i) =
                    params.get("index").and_then(serde_json::Value::as_u64)
                {
                    let i = i as usize;
                    if i >= self.state.custom_models.len() {
                        return Err(format!(
                            "Model index {i} out of range (len={})",
                            self.state.custom_models.len()
                        ));
                    }
                    i
                } else if let Some(name) = params.get("name").and_then(serde_json::Value::as_str) {
                    let q = name.trim();
                    self.state
                        .custom_models
                        .iter()
                        .position(|p| p.model.name.eq_ignore_ascii_case(q))
                        .ok_or_else(|| format!("Placed .bbmodel `{q}` not found"))?
                } else {
                    0
                };
                let time_s = json_req_f64(&params, "time_s")?.max(0.0);
                let interp = match params
                    .get("interpolation")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("smooth")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "constant" | "step" => Interpolation::Constant,
                    "linear" => Interpolation::Linear,
                    "catmull_rom" | "catmull" => Interpolation::CatmullRom,
                    "bezier" => Interpolation::Bezier,
                    _ => Interpolation::SmoothStep,
                };

                let pos_opt = if params.get("position").is_some() {
                    Some(json_vec3(&params, "position")?)
                } else {
                    None
                };
                let rot_opt = if params.get("rotation_deg").is_some() {
                    Some(json_vec3(&params, "rotation_deg")?)
                } else {
                    None
                };

                let placed = &mut self.state.custom_models[idx];
                if let Some(pos) = pos_opt {
                    placed.transform_track.position.set_key(time_s, pos, interp);
                }
                if let Some(rot) = rot_opt {
                    placed
                        .transform_track
                        .rotation_deg
                        .set_key(time_s, rot, interp);
                }
                let mut keyed_bones: Vec<String> = Vec::new();
                if let Some(bones_obj) = params.get("bones").and_then(serde_json::Value::as_object) {
                    for (bone_name, bone_val) in bones_obj {
                        let track = placed
                            .bone_tracks
                            .entry(bone_name.clone())
                            .or_default();
                        if bone_val.get("pos").is_some() {
                            let v = json_vec3(bone_val, "pos")?;
                            track.position.set_key(time_s, v, interp);
                        }
                        if bone_val.get("rot_deg").is_some() {
                            let v = json_vec3(bone_val, "rot_deg")?;
                            track.rotation_deg.set_key(time_s, v, interp);
                        }
                        if bone_val.get("scale").is_some() {
                            let v = json_vec3(bone_val, "scale")?;
                            track.scale.set_key(time_s, v, interp);
                        }
                        keyed_bones.push(bone_name.clone());
                    }
                }
                if time_s > self.state.sequence.duration {
                    self.state.sequence.duration = time_s;
                }
                let model_name = placed.model.name.clone();
                self.state.acp_chat.last_activity_pill =
                    format!("Keyed '{model_name}' @ {time_s:.2}s");
                Ok(serde_json::json!({
                    "ok": true,
                    "index": idx,
                    "name": model_name,
                    "time_s": time_s,
                    "bones_keyed": keyed_bones,
                }))
            }
            "studio.add_trigger" => {
                let id = params
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "studio.add_trigger requires string `id`".to_owned())?
                    .to_owned();
                let label = params
                    .get("label")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(&id)
                    .to_owned();
                let position = json_vec3(&params, "position")?;
                let radius = params
                    .get("radius")
                    .and_then(serde_json::Value::as_f64)
                    .map(|v| (v as f32).clamp(0.5, 64.0))
                    .unwrap_or(3.0);
                let box_size = if params.get("box_size").is_some() {
                    Some(json_vec3(&params, "box_size")?)
                } else {
                    None
                };
                let kind = match params
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("zone")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "inspect" | "inspect_point" => InteractionKind::InspectPoint,
                    "npc_talk" | "talk" => InteractionKind::NpcTalk {
                        npc_name: params
                            .get("npc_name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or(&label)
                            .to_owned(),
                    },
                    "command" => InteractionKind::CommandTrigger {
                        auto_trigger: params
                            .get("auto_trigger")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(true),
                    },
                    _ => InteractionKind::ZoneTrigger,
                };
                let mut actions: Vec<studio_gameplay::TriggerAction> = Vec::new();
                if let Some(arr) = params.get("actions").and_then(serde_json::Value::as_array) {
                    for a in arr {
                        let ty = a
                            .get("type")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase();
                        match ty.as_str() {
                            "start_dialogue" | "show_dialogue" | "dialogue" => {
                                let title = a
                                    .get("passage_title")
                                    .or_else(|| a.get("title"))
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                actions.push(studio_gameplay::TriggerAction::StartDialogueTree {
                                    passage_title: title,
                                });
                            }
                            "play_cutscene" | "cutscene" => {
                                actions.push(studio_gameplay::TriggerAction::PlayCutscene {
                                    sequence_name: a
                                        .get("sequence_name")
                                        .or_else(|| a.get("name"))
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("Cutscene")
                                        .to_owned(),
                                    lock_camera: a
                                        .get("lock_camera")
                                        .and_then(serde_json::Value::as_bool)
                                        .unwrap_or(true),
                                    duration_s: a
                                        .get("duration_s")
                                        .and_then(serde_json::Value::as_f64)
                                        .unwrap_or(8.0)
                                        as f32,
                                });
                            }
                            "play_sound" | "sound" | "sfx" => {
                                actions.push(studio_gameplay::TriggerAction::PlaySound {
                                    sound: a
                                        .get("sound")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("minecraft:ambient.cave")
                                        .to_owned(),
                                    volume: a
                                        .get("volume")
                                        .and_then(serde_json::Value::as_f64)
                                        .unwrap_or(1.0)
                                        as f32,
                                    pitch: a
                                        .get("pitch")
                                        .and_then(serde_json::Value::as_f64)
                                        .unwrap_or(1.0)
                                        as f32,
                                    spatial_pos: None,
                                });
                            }
                            "show_overlay" | "overlay" | "subtitle" => {
                                actions.push(studio_gameplay::TriggerAction::ShowOverlayText {
                                    text: a
                                        .get("text")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                    duration_s: a
                                        .get("duration_s")
                                        .and_then(serde_json::Value::as_f64)
                                        .unwrap_or(4.0)
                                        as f32,
                                });
                            }
                            "transition_postfx" | "postfx" => {
                                actions.push(studio_gameplay::TriggerAction::TransitionPostFx {
                                    preset: a
                                        .get("preset")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("vhs")
                                        .to_owned(),
                                    duration_s: a
                                        .get("duration_s")
                                        .and_then(serde_json::Value::as_f64)
                                        .unwrap_or(1.2)
                                        as f32,
                                });
                            }
                            "transition_time" | "set_time" => {
                                actions.push(studio_gameplay::TriggerAction::TransitionTimeOfDay {
                                    target_ticks: a
                                        .get("target_ticks")
                                        .and_then(serde_json::Value::as_i64)
                                        .unwrap_or(18_000),
                                    duration_s: a
                                        .get("duration_s")
                                        .and_then(serde_json::Value::as_f64)
                                        .unwrap_or(1.0)
                                        as f32,
                                });
                            }
                            "run_command" | "mc_command" => {
                                actions.push(studio_gameplay::TriggerAction::RunMcCommand {
                                    command: a
                                        .get("command")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                });
                            }
                            "run_rhai" | "rhai" => {
                                actions.push(studio_gameplay::TriggerAction::RunRhai {
                                    snippet: a
                                        .get("snippet")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or("")
                                        .to_owned(),
                                });
                            }
                            _ => {}
                        }
                    }
                }
                let inter = WorldInteraction {
                    id: id.clone(),
                    label: label.clone(),
                    kind,
                    position,
                    radius,
                    box_size,
                    event_name: params
                        .get("event_name")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(&id)
                        .to_owned(),
                    one_shot: params
                        .get("one_shot")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(true),
                    triggered: false,
                    mc_command: params
                        .get("mc_command")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    rhai_snippet: params
                        .get("rhai_snippet")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    color_rgb: [232, 74, 74],
                    invisible_in_play: true,
                    repeatable: params
                        .get("repeatable")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false),
                    inside_last_frame: false,
                    actions,
                };
                if let Some(existing) = self
                    .state
                    .npc_world
                    .interactions
                    .iter_mut()
                    .find(|i| i.id == id)
                {
                    *existing = inter;
                } else {
                    self.state.npc_world.interactions.push(inter);
                }
                self.state.sync_extensions_to_sequence();
                self.state.acp_chat.last_activity_pill = format!("Added trigger '{label}'");
                Ok(serde_json::json!({
                    "ok": true,
                    "id": id,
                    "label": label,
                    "trigger_count": self.state.npc_world.interactions.len(),
                }))
            }
            "studio.add_dialogue" => {
                let title = params
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "studio.add_dialogue requires non-empty string `title`".to_owned())?
                    .to_owned();
                let speaker = params
                    .get("speaker")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Narrador")
                    .to_owned();
                let text = params
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let portrait_skin = params
                    .get("portrait_skin")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("steve")
                    .to_owned();
                let is_entry = params
                    .get("is_entry")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);

                let parse_narrative_actions =
                    |arr_opt: Option<&Vec<serde_json::Value>>| -> Vec<studio_logic::NarrativeAction> {
                        let mut out = Vec::new();
                        let Some(arr) = arr_opt else {
                            return out;
                        };
                        for a in arr {
                            let ty = a
                                .get("type")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("")
                                .trim()
                                .to_ascii_lowercase();
                            match ty.as_str() {
                                "set_objective" | "objective" => {
                                    out.push(studio_logic::NarrativeAction::SetObjective {
                                        text: a
                                            .get("text")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("")
                                            .to_owned(),
                                    });
                                }
                                "play_cutscene" | "cutscene" => {
                                    out.push(studio_logic::NarrativeAction::PlayCutscene {
                                        name: a
                                            .get("name")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("Cutscene")
                                            .to_owned(),
                                        lock_camera: a
                                            .get("lock_camera")
                                            .and_then(serde_json::Value::as_bool)
                                            .unwrap_or(true),
                                        duration_s: a
                                            .get("duration_s")
                                            .and_then(serde_json::Value::as_f64)
                                            .unwrap_or(8.0)
                                            as f32,
                                    });
                                }
                                "play_sound" | "sound" | "sfx" => {
                                    out.push(studio_logic::NarrativeAction::PlaySound {
                                        sound: a
                                            .get("sound")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("minecraft:ambient.cave")
                                            .to_owned(),
                                    });
                                }
                                "transition_postfx" | "postfx" => {
                                    out.push(studio_logic::NarrativeAction::TransitionPostFx {
                                        preset: a
                                            .get("preset")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("vhs")
                                            .to_owned(),
                                        duration_s: a
                                            .get("duration_s")
                                            .and_then(serde_json::Value::as_f64)
                                            .unwrap_or(1.0)
                                            as f32,
                                    });
                                }
                                "show_overlay" | "overlay" => {
                                    out.push(studio_logic::NarrativeAction::ShowOverlayText {
                                        text: a
                                            .get("text")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("")
                                            .to_owned(),
                                        duration_s: a
                                            .get("duration_s")
                                            .and_then(serde_json::Value::as_f64)
                                            .unwrap_or(3.5)
                                            as f32,
                                    });
                                }
                                "set_variable" | "var" => {
                                    out.push(studio_logic::NarrativeAction::SetVariable {
                                        key: a
                                            .get("key")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("")
                                            .to_owned(),
                                        value: a
                                            .get("value")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or("")
                                            .to_owned(),
                                    });
                                }
                                _ => {}
                            }
                        }
                        out
                    };

                let on_enter_actions = parse_narrative_actions(
                    params
                        .get("on_enter_actions")
                        .and_then(serde_json::Value::as_array),
                );
                let tree = &mut self.state.dialogue_tree;
                if tree.name == "Untitled Dialogue" || tree.name.trim().is_empty() {
                    tree.name = self.state.sequence.name.clone();
                }
                let mut alloc_next = || {
                    let max_id = tree
                        .passages
                        .iter()
                        .flat_map(|p| std::iter::once(p.id).chain(p.choices.iter().map(|c| c.id)))
                        .max()
                        .unwrap_or(0);
                    let id = tree.next_id.max(max_id + 1);
                    tree.next_id = id + 1;
                    id
                };
                let existing_id = tree
                    .passages
                    .iter()
                    .find(|p| p.title.eq_ignore_ascii_case(&title))
                    .map(|p| p.id);
                let passage_id = existing_id.unwrap_or_else(&mut alloc_next);
                let auto_next_passage_id = params
                    .get("auto_next_title")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|t| {
                        tree.passages
                            .iter()
                            .find(|p| p.title.eq_ignore_ascii_case(t.trim()))
                            .map(|p| p.id)
                    });
                let mut choices = Vec::new();
                if let Some(arr) = params.get("choices").and_then(serde_json::Value::as_array) {
                    for c in arr {
                        let target_passage_id = c
                            .get("target_title")
                            .and_then(serde_json::Value::as_str)
                            .and_then(|t| {
                                tree.passages
                                    .iter()
                                    .find(|p| p.title.eq_ignore_ascii_case(t.trim()))
                                    .map(|p| p.id)
                            });
                        let choice_id = alloc_next();
                        choices.push(studio_logic::DialogueTreeChoice {
                            id: choice_id,
                            label: c
                                .get("label")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("Continuar")
                                .to_owned(),
                            target_passage_id,
                            condition_var: String::new(),
                            condition_equals: String::new(),
                            actions: parse_narrative_actions(
                                c.get("actions").and_then(serde_json::Value::as_array),
                            ),
                        });
                    }
                }
                let col = (tree.passages.len() % 3) as f32;
                let row = (tree.passages.len() / 3) as f32;
                let passage = studio_logic::DialoguePassage {
                    id: passage_id,
                    title: title.clone(),
                    speaker,
                    portrait_skin,
                    text,
                    pos: [80.0 + col * 320.0, 80.0 + row * 220.0],
                    choices,
                    on_enter_actions,
                    auto_next_passage_id,
                    text_preset_override: None,
                };
                if let Some(slot) = tree.passages.iter_mut().find(|p| p.id == passage_id) {
                    *slot = passage;
                } else {
                    tree.passages.push(passage);
                }
                if is_entry || tree.entry_passage_id == 0 {
                    tree.entry_passage_id = passage_id;
                }
                let count = tree.passages.len();
                self.state.sync_extensions_to_sequence();
                self.state.acp_chat.last_activity_pill = format!("Added dialogue '{title}'");
                Ok(serde_json::json!({
                    "ok": true,
                    "id": passage_id,
                    "title": title,
                    "passage_count": count,
                }))
            }
            "studio.configure_gameplay" => {
                if let Some(obj) = params.get("objective").and_then(serde_json::Value::as_str) {
                    self.state.ui_config.hud.objective_text = obj.to_owned();
                    self.state.ui_config.hud.show_objective = !obj.trim().is_empty();
                    if self.state.engine_overrides.hud_mode == HudOverrideMode::Vanilla1To1 {
                        self.state.engine_overrides.hud_mode = HudOverrideMode::SelectiveLayers;
                    }
                }
                if let Some(show_obj) = params
                    .get("show_objective")
                    .and_then(serde_json::Value::as_bool)
                {
                    self.state.ui_config.hud.show_objective = show_obj;
                }
                if params.get("player_spawn").is_some() {
                    let spawn = json_vec3(&params, "player_spawn")?;
                    self.state.world_spawn = spawn;
                    let yaw = params
                        .get("player_yaw_deg")
                        .and_then(serde_json::Value::as_f64)
                        .unwrap_or(180.0) as f32;
                    if bridge.is_in_world() {
                        bridge.set_player_pose(spawn.as_dvec3(), yaw, 0.0, Some(DVec3::ZERO));
                    }
                }
                if let Some(v) = params
                    .get("flashlight_enabled")
                    .and_then(serde_json::Value::as_bool)
                {
                    self.state.custom_gameplay.flashlight_enabled = v;
                }
                if let Some(v) = params
                    .get("flashlight_on")
                    .and_then(serde_json::Value::as_bool)
                {
                    self.state.custom_gameplay.flashlight_on = v;
                }
                if let Some(v) = params
                    .get("found_footage_hud")
                    .and_then(serde_json::Value::as_bool)
                {
                    self.state.custom_gameplay.found_footage_hud = v;
                }
                if let Some(label) = params
                    .get("found_footage_label")
                    .and_then(serde_json::Value::as_str)
                {
                    self.state.custom_gameplay.found_footage_label = label.to_owned();
                }
                if let Some(hide) = params
                    .get("hide_vanilla_hud")
                    .and_then(serde_json::Value::as_bool)
                {
                    self.state.engine_overrides.hud_mode = if hide {
                        HudOverrideMode::CustomOnly
                    } else {
                        HudOverrideMode::SelectiveLayers
                    };
                }
                if params
                    .get("dismiss_welcome")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    self.state.show_welcome_on_startup = false;
                    self.state.world_hub_open = false;
                }
                if let Some(show_gizmos) = params
                    .get("show_gizmos")
                    .and_then(serde_json::Value::as_bool)
                {
                    self.state.primary_viewport_mut().show_gizmos = show_gizmos;
                }
                if params
                    .get("clear_selection")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
                {
                    self.state.selection = Selection::WorldStage;
                    self.state.selection_set.clear();
                }
                if let Some(ws) = params.get("workspace").and_then(serde_json::Value::as_str) {
                    let target_ws = match ws.trim().to_ascii_lowercase().as_str() {
                        "build" => Some(Workspace::Build),
                        "animate" | "cinematics" => Some(Workspace::Animate),
                        "logic" => Some(Workspace::Logic),
                        "ui" => Some(Workspace::Ui),
                        "game" | "gameplay" => Some(Workspace::Game),
                        "play" | "playtest" => Some(Workspace::Playtest),
                        "ai" | "ai_chat" | "chat" => Some(Workspace::AiChat),
                        _ => None,
                    };
                    if let Some(w) = target_ws {
                        self.state.set_workspace(w);
                    }
                }
                if let Some(vm) = params
                    .get("viewport_mode")
                    .and_then(serde_json::Value::as_str)
                {
                    self.state.primary_viewport_mut().camera_binding =
                        match vm.trim().to_ascii_lowercase().as_str() {
                            "director" | "director_cam" | "director_timeline" => {
                                ViewportCameraBinding::DirectorTimeline
                            }
                            "player" | "live_player" => ViewportCameraBinding::LiveMinecraftPlayer,
                            _ => ViewportCameraBinding::EditorPerspective,
                        };
                }
                if let Some(cam_obj) = params
                    .get("viewport_camera")
                    .and_then(serde_json::Value::as_object)
                {
                    let cam_val = serde_json::Value::Object(cam_obj.clone());
                    let pos = json_vec3(&cam_val, "position")?;
                    let target = json_vec3(&cam_val, "target")?;
                    let offset = pos - target;
                    let dist = offset.length().max(0.25);
                    let yaw = offset.x.atan2(offset.z);
                    let pitch = (offset.y / dist).clamp(-0.999, 0.999).asin();
                    let cam = self.state.active_camera_mut();
                    cam.target = target;
                    cam.distance = dist;
                    cam.yaw = yaw;
                    cam.pitch = pitch;
                    if let Some(fov) = cam_obj.get("fov_deg").and_then(serde_json::Value::as_f64) {
                        cam.fov_degrees = (fov as f32).clamp(18.0, 115.0);
                    }
                    self.world_camera_initialized = true;
                }
                if let Some(pov_val) = params.get("pov_horror")
                    && let Ok(cfg) =
                        serde_json::from_value::<studio_editor::ui::PovHorrorConfig>(pov_val.clone())
                {
                    self.state.pov_horror = cfg;
                    self.state.pov_horror_runtime.reset();
                }
                if let Some(stage) = params
                    .get("pov_stage")
                    .and_then(serde_json::Value::as_str)
                {
                    self.jump_pov_horror_stage(stage, bridge);
                }
                self.state.sync_extensions_to_sequence();
                Ok(serde_json::json!({
                    "ok": true,
                    "objective": self.state.ui_config.hud.objective_text,
                    "flashlight_enabled": self.state.custom_gameplay.flashlight_enabled,
                    "flashlight_on": self.state.custom_gameplay.flashlight_on,
                    "found_footage_hud": self.state.custom_gameplay.found_footage_hud,
                    "pov_horror_enabled": self.state.pov_horror.enabled,
                    "pov_phase": format!("{:?}", self.state.pov_horror_runtime.phase),
                    "world_spawn": self.state.world_spawn.to_array(),
                }))
            }
            "studio.save_project" => {
                self.state.sync_extensions_to_sequence();
                let mut saved_paths: Vec<String> = Vec::new();
                if let Some(world_dir) = bridge.active_world_dir() {
                    let saved = save_world_studio_project(
                        &world_dir,
                        &self.state.sequence,
                        &self.state.scripts.source,
                    )?;
                    saved_paths.push(saved.display().to_string());
                    self.refresh_world_projects(bridge);
                }
                if let Some(extra) = params
                    .get("path")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let p = PathBuf::from(extra);
                    let abs = if p.is_absolute() {
                        p
                    } else {
                        self.config.project_root.join(p)
                    };
                    self.state.sequence.save_json(&abs)?;
                    saved_paths.push(abs.display().to_string());
                }
                self.state.acp_chat.last_activity_pill = "Saved Studio project".to_owned();
                Ok(serde_json::json!({
                    "ok": true,
                    "saved": saved_paths,
                    "placed_models": self.state.custom_models.len(),
                    "triggers": self.state.npc_world.interactions.len(),
                    "dialogues": self.state.dialogue_tree.passages.len(),
                }))
            }
            other => Err(format!("Unknown Studio RPC method `{other}`")),
        }
    }

    /// Advances a configured 1st-person POV found-footage horror sequence (`state.pov_horror`)
    /// during live Play Mode: free forest-highway & tunnel approach -> locked in-POV reveal
    /// (with flashlight in hand) -> immediate release for escape sprint -> outside relief ->
    /// sudden VHS static storm & silent teleport back deep inside the tunnel -> confused beat ->
    /// 180° POV whip-turn point-blank jumpscare -> end-of-tape screen.
    fn step_pov_horror_runtime(&mut self, bridge: &mut StudioGameBridge<'_, '_>, dt: f32) {
        use studio_editor::ui::PovHorrorPhase;

        let is_play = self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon;
        if !self.state.pov_horror.enabled {
            self.pov_horror_was_in_play = is_play;
            return;
        }
        if !is_play {
            if self.pov_horror_was_in_play {
                self.state.pov_horror_runtime.reset();
            }
            self.pov_horror_was_in_play = false;
            return;
        }

        let just_entered = !self.pov_horror_was_in_play;
        self.pov_horror_was_in_play = true;

        if just_entered || self.state.pov_horror_runtime.restart_requested {
            self.state.pov_horror_runtime.reset();
            let cfg = self.state.pov_horror.clone();
            let spawn = Vec3::from_array(cfg.start_spawn_pos);
            self.state.world_spawn = spawn;
            self.state.sequence.playing = false;
            self.state.sequence.current_time = 5.0;
            self.state.custom_gameplay.flashlight_on = true;
            self.state.ui_config.hud.objective_text.clear();
            self.state.ui_config.hud.show_objective = false;
            if bridge.is_in_world() {
                bridge.set_player_pose(
                    spawn.as_dvec3(),
                    cfg.start_yaw_deg,
                    0.0,
                    Some(DVec3::ZERO),
                );
                bridge.clear_held_inputs();
            }
            if !cfg.intro_line.trim().is_empty() {
                self.state
                    .pov_horror_runtime
                    .show_caption(cfg.intro_line, 4.6);
                self.state.pov_horror_runtime.intro_shown = true;
            }
            return;
        }

        let cfg = self.state.pov_horror.clone();
        let rt = &mut self.state.pov_horror_runtime;
        rt.phase_time_s += dt.clamp(0.0, 0.1);
        if rt.caption_remaining_s > 0.0 {
            rt.caption_remaining_s = (rt.caption_remaining_s - dt).max(0.0);
        }

        let (player_pos, player_yaw, _player_pitch) = bridge
            .player_pose()
            .map(|(p, y, pt)| (p.as_vec3(), y, pt))
            .unwrap_or((Vec3::from_array(cfg.start_spawn_pos), cfg.start_yaw_deg, 0.0));
        let entity_rest = Vec3::from_array(cfg.entity_rest_pos);

        match rt.phase {
            PovHorrorPhase::Approach => {
                rt.locked_pov_cam = None;
                rt.static_intensity = 0.0;
                rt.entity_pos_override = None;
                rt.entity_rot_override = None;
                self.state.sequence.playing = false;
                self.state.sequence.current_time = 5.0;

                if !rt.mid_shown && player_pos.z <= cfg.tunnel_mid_z {
                    rt.mid_shown = true;
                    rt.show_caption(cfg.tunnel_mid_line.clone(), 4.2);
                    bridge.play_mc_sound("minecraft:ambient.cave", None, 0.65, 0.85);
                }
                if !rt.spot_shown && player_pos.z <= cfg.spot_z {
                    rt.spot_shown = true;
                    rt.show_caption(cfg.spot_line.clone(), 3.6);
                    bridge.play_mc_sound("minecraft:ambient.cave", None, 0.80, 0.72);
                }
                if player_pos.z <= cfg.reveal_trigger_z {
                    rt.phase = PovHorrorPhase::RevealLocked;
                    rt.phase_time_s = 0.0;
                    rt.anchor_feet = player_pos;
                    rt.anchor_yaw_deg = player_yaw;
                    rt.reveal_roar_played = false;
                    rt.reveal_scream_played = false;
                    bridge.clear_held_inputs();
                    bridge.play_mc_sound("minecraft:ambient.cave", None, 0.95, 0.65);
                }
            }
            PovHorrorPhase::RevealLocked => {
                bridge.clear_held_inputs();
                let dur = cfg.reveal_duration_s.max(3.5);
                let t = rt.phase_time_s;
                let progress = (t / dur).clamp(0.0, 1.0);
                // Scrub the woman's articulated bone TRS reveal (`5.0s` hunched -> `10.6s` twisted + stretched!)
                self.state.sequence.playing = false;
                self.state.sequence.current_time = 5.0 + f64::from(progress) * 5.6;

                let eye_base = rt.anchor_feet + Vec3::new(0.0, 1.62, 0.0);
                let aim_target = entity_rest + Vec3::new(0.0, 2.18, 0.0);
                let fwd = (aim_target - eye_base).normalize_or(Vec3::NEG_Z);
                let (target_yaw, target_pitch) = forward_to_horizon_yaw_pitch(fwd);

                // Smoothly lock player's own POV onto the figure (NEVER cutting outside their head!)
                let blend = (t / 0.65).clamp(0.0, 1.0);
                let smooth = blend * blend * (3.0 - 2.0 * blend);
                let mut dyaw = (target_yaw - rt.anchor_yaw_deg).rem_euclid(360.0);
                if dyaw > 180.0 {
                    dyaw -= 360.0;
                }
                let base_yaw = rt.anchor_yaw_deg + dyaw * smooth;
                let base_pitch = target_pitch * smooth;

                // Subtle frightened camcorder breathing, hand tremor & optical zoom during the twist
                let terror = ((t - 1.7) / 1.4).clamp(0.0, 1.0);
                let shake_x = (t * 27.0).sin() * 0.55 * terror;
                let shake_y = (t * 33.0).cos() * 0.42 * terror;
                let roll = (t * 2.1).sin() * 1.4 - 4.2 * terror;
                let zoom_in = ((t - 1.2) / 1.6).clamp(0.0, 1.0);
                let zoom_smooth = zoom_in * zoom_in * (3.0 - 2.0 * zoom_in);
                let fov = 72.0 - 30.0 * zoom_smooth + (t * 19.0).sin() * 0.8 * terror;

                rt.locked_pov_cam = Some((
                    eye_base + Vec3::new(0.0, (t * 2.2).sin() * 0.014, 0.0),
                    base_yaw + shake_x,
                    base_pitch + shake_y,
                    roll,
                    fov,
                ));
                rt.static_intensity = if t > 1.85 && t < 2.20 {
                    0.22
                } else if t > 3.55 && t < 3.85 {
                    0.18
                } else {
                    0.0
                };
                bridge.set_player_pose(
                    rt.anchor_feet.as_dvec3(),
                    base_yaw,
                    base_pitch,
                    Some(DVec3::ZERO),
                );

                if !rt.reveal_roar_played && t >= 1.85 {
                    rt.reveal_roar_played = true;
                    bridge.play_mc_sound("minecraft:entity.warden.roar", None, 0.95, 0.72);
                    rt.show_caption(cfg.reveal_line.clone(), 2.8);
                }
                if !rt.reveal_scream_played && t >= 3.45 {
                    rt.reveal_scream_played = true;
                    bridge.play_mc_sound("minecraft:entity.enderman.scream", None, 0.95, 0.68);
                }

                if t >= dur {
                    // Release POV & movement IMMEDIATELY so player can run out of the tunnel!
                    rt.phase = PovHorrorPhase::EscapeRun;
                    rt.phase_time_s = 0.0;
                    rt.locked_pov_cam = None;
                    rt.static_intensity = 0.0;
                    self.state.sequence.current_time = 10.6;
                    self.state.ui_config.hud.objective_text = cfg.escape_objective.clone();
                    self.state.ui_config.hud.show_objective =
                        !cfg.escape_objective.trim().is_empty();
                    bridge.set_player_pose(
                        rt.anchor_feet.as_dvec3(),
                        target_yaw,
                        0.0,
                        Some(DVec3::ZERO),
                    );
                }
            }
            PovHorrorPhase::EscapeRun => {
                rt.locked_pov_cam = None;
                rt.static_intensity = 0.0;
                self.state.sequence.playing = false;
                self.state.sequence.current_time = 10.6;

                // Keep the entity stalking ominously down the tunnel behind the fleeing player
                let cur_ent = rt.entity_pos_override.unwrap_or(entity_rest);
                let target_z = (player_pos.z - 17.5).clamp(entity_rest.z, 0.5);
                let next_z = if cur_ent.z < target_z {
                    (cur_ent.z + dt * 5.2).min(target_z)
                } else {
                    cur_ent.z
                };
                rt.entity_pos_override = Some(Vec3::new(0.0, entity_rest.y, next_z));
                rt.entity_rot_override = Some(Vec3::ZERO);

                if player_pos.z >= cfg.escape_exit_z {
                    rt.phase = PovHorrorPhase::EscapedRelief;
                    rt.phase_time_s = 0.0;
                    rt.entity_pos_override = None;
                    rt.entity_rot_override = None;
                    self.state.ui_config.hud.show_objective = false;
                    self.state.ui_config.hud.objective_text.clear();
                    rt.show_caption(cfg.escaped_line.clone(), 2.5);
                }
            }
            PovHorrorPhase::EscapedRelief => {
                rt.locked_pov_cam = None;
                rt.static_intensity = 0.0;
                if rt.phase_time_s >= 2.35 {
                    rt.phase = PovHorrorPhase::StaticGlitch;
                    rt.phase_time_s = 0.0;
                    rt.teleport_done = false;
                    bridge.clear_held_inputs();
                    bridge.play_mc_sound("minecraft:entity.enderman.scream", None, 0.85, 0.45);
                }
            }
            PovHorrorPhase::StaticGlitch => {
                bridge.clear_held_inputs();
                let t = rt.phase_time_s;
                rt.static_intensity = if t < 0.30 {
                    (t / 0.30).clamp(0.0, 1.0)
                } else if t < 0.85 {
                    1.0
                } else {
                    (1.0 - (t - 0.85) / 0.35).clamp(0.0, 1.0)
                };

                if !rt.teleport_done && t >= 0.52 {
                    rt.teleport_done = true;
                    let tp = Vec3::from_array(cfg.loop_teleport_pos);
                    rt.anchor_feet = tp;
                    rt.anchor_yaw_deg = 0.0; // Facing South (+Z) down the dark tunnel
                    bridge.set_player_pose(tp.as_dvec3(), 0.0, 0.0, Some(DVec3::ZERO));
                    rt.locked_pov_cam = Some((tp + Vec3::new(0.0, 1.62, 0.0), 0.0, 0.0, 0.0, 72.0));
                    // Silently place La Figura RIGHT BEHIND the player's back in terror pose!
                    self.state.sequence.current_time = 10.6;
                    rt.entity_pos_override = Some(Vec3::new(tp.x, tp.y, tp.z - 2.30));
                    rt.entity_rot_override = Some(Vec3::ZERO);
                    bridge.play_mc_sound("minecraft:ambient.cave", None, 1.0, 0.55);
                }

                if t >= 1.20 {
                    rt.phase = PovHorrorPhase::LoopConfusion;
                    rt.phase_time_s = 0.0;
                    rt.static_intensity = 0.0;
                    rt.confusion_shown = false;
                    rt.behind_shown = false;
                }
            }
            PovHorrorPhase::LoopConfusion => {
                bridge.clear_held_inputs();
                let t = rt.phase_time_s;
                let tp = Vec3::from_array(cfg.loop_teleport_pos);
                let eye = tp + Vec3::new(0.0, 1.62 + (t * 2.5).sin() * 0.015, 0.0);
                // Confused natural glance left then right down the dark tunnel ahead
                let glance_yaw = if t < 1.3 {
                    -(t / 1.3 * std::f32::consts::PI).sin() * 16.0
                } else if t < 2.5 {
                    ((t - 1.3) / 1.2 * std::f32::consts::PI).sin() * 14.0
                } else {
                    0.0
                };
                rt.locked_pov_cam = Some((eye, glance_yaw, 1.5, glance_yaw * 0.06, 72.0));
                rt.static_intensity = 0.0;
                self.state.sequence.current_time = 10.6;
                rt.entity_pos_override = Some(Vec3::new(tp.x, tp.y, tp.z - 2.30));
                rt.entity_rot_override = Some(Vec3::ZERO);

                if !rt.confusion_shown && t >= 0.15 {
                    rt.confusion_shown = true;
                    rt.show_caption(cfg.loop_confusion_line.clone(), 2.0);
                }
                if !rt.behind_shown && t >= 2.25 {
                    rt.behind_shown = true;
                    bridge.play_mc_sound("minecraft:ambient.cave", None, 1.0, 0.62);
                    rt.show_caption(cfg.behind_whisper_line.clone(), 0.9);
                }
                if t >= 3.15 {
                    rt.phase = PovHorrorPhase::TurnAndJumpscare;
                    rt.phase_time_s = 0.0;
                    rt.jumpscare_sfx_played = false;
                }
            }
            PovHorrorPhase::TurnAndJumpscare => {
                bridge.clear_held_inputs();
                let t = rt.phase_time_s;
                let tp = Vec3::from_array(cfg.loop_teleport_pos);
                let eye = tp + Vec3::new(0.0, 1.62, 0.0);
                self.state.sequence.current_time = 10.6;

                // 0.0..0.46s: Snappy 180° POV whip-turn straight into La Figura standing inches behind you!
                let turn_u = (t / 0.46).clamp(0.0, 1.0);
                let turn_s = turn_u * turn_u * (3.0 - 2.0 * turn_u);
                let base_yaw = 180.0 * turn_s;
                let base_pitch = -13.0 * turn_s;

                // 0.46..1.95s: Point-blank jumpscare lunge directly at the lens!
                let lunge_u = ((t - 0.46) / 0.95).clamp(0.0, 1.0);
                let ent_z = (tp.z - 2.30) + lunge_u * 0.95;
                let ent_y = tp.y - 0.15 * lunge_u;
                rt.entity_pos_override = Some(Vec3::new(tp.x, ent_y, ent_z));
                rt.entity_rot_override = Some(Vec3::ZERO);

                let shake_amp = if t > 0.44 { 4.8 } else { 0.8 };
                let shake_yaw = (t * 62.0).sin() * shake_amp;
                let shake_pitch = (t * 74.0).cos() * (shake_amp * 0.72);
                let roll = (t * 48.0).sin() * (shake_amp * 1.35);
                let fov = 72.0 - 20.0 * turn_s - 6.0 * lunge_u;

                rt.locked_pov_cam = Some((eye, base_yaw + shake_yaw, base_pitch + shake_pitch, roll, fov));
                rt.static_intensity = if t >= 1.90 {
                    ((t - 1.90) / 0.25).clamp(0.0, 1.0)
                } else if t > 0.50 && ((t * 28.0).sin() > 0.55) {
                    0.32
                } else {
                    0.0
                };

                if !rt.jumpscare_sfx_played && t >= 0.42 {
                    rt.jumpscare_sfx_played = true;
                    rt.caption_remaining_s = 0.0;
                    bridge.play_mc_sound("minecraft:entity.warden.roar", None, 1.0, 0.80);
                    bridge.play_mc_sound("minecraft:entity.enderman.scream", None, 1.0, 0.72);
                }
                if t >= 2.25 {
                    rt.phase = PovHorrorPhase::Ended;
                    rt.phase_time_s = 0.0;
                    rt.static_intensity = 0.0;
                    rt.caption_remaining_s = 0.0;
                    self.state.ui_config.hud.show_objective = false;
                }
            }
            PovHorrorPhase::Ended => {
                bridge.clear_held_inputs();
                rt.static_intensity = 0.0;
                rt.caption_remaining_s = 0.0;
            }
        }
    }

    /// Jumps a configured `PovHorrorConfig` directly to a named verification beat via ACP
    /// (`start|tunnel_mid|spot_woman|reveal_climax|escaped_relief|static_glitch|loop_confusion|jumpscare|ended`).
    fn jump_pov_horror_stage(&mut self, stage: &str, bridge: &mut StudioGameBridge<'_, '_>) {
        use studio_editor::ui::PovHorrorPhase;

        if !self.state.pov_horror.enabled {
            return;
        }
        let cfg = self.state.pov_horror.clone();
        let entity_rest = Vec3::from_array(cfg.entity_rest_pos);
        let tp = Vec3::from_array(cfg.loop_teleport_pos);
        let rt = &mut self.state.pov_horror_runtime;
        rt.reset();
        self.state.custom_gameplay.flashlight_on = true;
        self.state.sequence.playing = false;

        match stage.trim().to_ascii_lowercase().as_str() {
            "start" => {
                let sp = Vec3::from_array(cfg.start_spawn_pos);
                rt.phase = PovHorrorPhase::Approach;
                self.state.sequence.current_time = 5.0;
                self.state.ui_config.hud.show_objective = false;
                rt.show_caption(cfg.intro_line.clone(), 4.5);
                rt.intro_shown = true;
                if bridge.is_in_world() {
                    bridge.set_player_pose(sp.as_dvec3(), cfg.start_yaw_deg, 0.0, Some(DVec3::ZERO));
                }
            }
            "tunnel_mid" => {
                let p = Vec3::new(0.5, 64.0, cfg.tunnel_mid_z);
                rt.phase = PovHorrorPhase::Approach;
                rt.intro_shown = true;
                rt.mid_shown = true;
                self.state.sequence.current_time = 5.0;
                self.state.ui_config.hud.show_objective = false;
                rt.show_caption(cfg.tunnel_mid_line.clone(), 4.5);
                if bridge.is_in_world() {
                    bridge.set_player_pose(p.as_dvec3(), 180.0, 0.0, Some(DVec3::ZERO));
                }
            }
            "spot_woman" => {
                let p = Vec3::new(0.5, 64.0, cfg.reveal_trigger_z + 4.5);
                rt.phase = PovHorrorPhase::Approach;
                rt.intro_shown = true;
                rt.mid_shown = true;
                rt.spot_shown = true;
                self.state.sequence.current_time = 5.0;
                self.state.ui_config.hud.show_objective = false;
                rt.show_caption(cfg.spot_line.clone(), 4.5);
                if bridge.is_in_world() {
                    bridge.set_player_pose(p.as_dvec3(), 180.0, 0.0, Some(DVec3::ZERO));
                }
            }
            "reveal_climax" => {
                let anchor = Vec3::new(0.25, 64.0, cfg.reveal_trigger_z - 1.5);
                rt.phase = PovHorrorPhase::RevealLocked;
                rt.phase_time_s = (cfg.reveal_duration_s - 0.6).max(3.6);
                rt.anchor_feet = anchor;
                rt.anchor_yaw_deg = 180.0;
                rt.reveal_roar_played = true;
                rt.reveal_scream_played = true;
                self.state.sequence.current_time = 10.4;
                rt.show_caption(cfg.reveal_line.clone(), 4.0);
                let eye = anchor + Vec3::new(0.0, 1.62, 0.0);
                let aim = entity_rest + Vec3::new(0.0, 2.15, 0.0);
                let (yaw, pitch) = forward_to_horizon_yaw_pitch((aim - eye).normalize_or(Vec3::NEG_Z));
                rt.locked_pov_cam = Some((eye, yaw, pitch, -4.0, 42.0));
                if bridge.is_in_world() {
                    bridge.set_player_pose(anchor.as_dvec3(), yaw, pitch, Some(DVec3::ZERO));
                }
            }
            "escaped_relief" => {
                let p = Vec3::new(0.5, 64.0, cfg.escape_exit_z + 4.0);
                rt.phase = PovHorrorPhase::EscapedRelief;
                rt.phase_time_s = 0.2;
                self.state.ui_config.hud.show_objective = false;
                rt.show_caption(cfg.escaped_line.clone(), 4.0);
                if bridge.is_in_world() {
                    bridge.set_player_pose(p.as_dvec3(), 0.0, 0.0, Some(DVec3::ZERO));
                }
            }
            "static_glitch" => {
                rt.phase = PovHorrorPhase::StaticGlitch;
                rt.phase_time_s = 0.62;
                rt.teleport_done = true;
                rt.static_intensity = 0.96;
                rt.anchor_feet = tp;
                rt.locked_pov_cam = Some((tp + Vec3::new(0.0, 1.62, 0.0), 0.0, 0.0, 0.0, 72.0));
                if bridge.is_in_world() {
                    bridge.set_player_pose(tp.as_dvec3(), 0.0, 0.0, Some(DVec3::ZERO));
                }
            }
            "loop_confusion" => {
                rt.phase = PovHorrorPhase::LoopConfusion;
                rt.phase_time_s = 0.8;
                rt.confusion_shown = true;
                rt.anchor_feet = tp;
                rt.locked_pov_cam = Some((tp + Vec3::new(0.0, 1.62, 0.0), -10.0, 1.5, -0.8, 72.0));
                rt.entity_pos_override = Some(Vec3::new(tp.x, tp.y, tp.z - 2.30));
                rt.entity_rot_override = Some(Vec3::ZERO);
                self.state.sequence.current_time = 10.6;
                rt.show_caption(cfg.loop_confusion_line.clone(), 4.0);
                if bridge.is_in_world() {
                    bridge.set_player_pose(tp.as_dvec3(), -10.0, 1.5, Some(DVec3::ZERO));
                }
            }
            "jumpscare" => {
                rt.phase = PovHorrorPhase::TurnAndJumpscare;
                rt.phase_time_s = 0.92;
                rt.jumpscare_sfx_played = true;
                rt.anchor_feet = tp;
                rt.locked_pov_cam = Some((tp + Vec3::new(0.0, 1.62, 0.0), 180.0, -13.0, -5.0, 48.0));
                rt.entity_pos_override = Some(Vec3::new(tp.x, tp.y - 0.08, tp.z - 1.65));
                rt.entity_rot_override = Some(Vec3::ZERO);
                rt.static_intensity = 0.14;
                self.state.sequence.current_time = 10.6;
                if bridge.is_in_world() {
                    bridge.set_player_pose(tp.as_dvec3(), 180.0, -13.0, Some(DVec3::ZERO));
                }
            }
            "ended" => {
                rt.phase = PovHorrorPhase::Ended;
                rt.phase_time_s = 1.0;
                rt.static_intensity = 0.0;
                self.state.ui_config.hud.show_objective = false;
            }
            _ => {}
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
                StudioCommand::StartHorrorRun | StudioCommand::RestartHorrorRun => {
                    if self.state.horror_active {
                        let ev = self.state.horror_engine.start_new_run();
                        self.apply_horror_events(bridge, ev);
                    }
                }
                StudioCommand::HorrorSkipIntro => {
                    if self.state.horror_active {
                        let ev = self.state.horror_engine.skip_arrival_cinematic();
                        self.apply_horror_events(bridge, ev);
                    }
                }
                StudioCommand::HorrorToggleFlashlight => {
                    if self.state.horror_active {
                        let ev = self.state.horror_engine.toggle_flashlight();
                        self.apply_horror_events(bridge, ev);
                    }
                }
                StudioCommand::HorrorInteract => {
                    if self.state.horror_active
                        && let Some((p, yaw, pitch)) = bridge.player_pose()
                    {
                        let ev = self.state.horror_engine.interact(p.as_vec3(), yaw, pitch);
                        self.apply_horror_events(bridge, ev);
                    }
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
                    self.sync_horizon_game_audio(bridge);
                    if !muted {
                        self.audio.play(StudioSfx::UiClick);
                    }
                }
                StudioCommand::SetGameAudioConfig {
                    master,
                    music,
                    blocks,
                    ambient,
                    entities,
                } => {
                    self.state.game_audio_music = music.clamp(0.0, 1.0);
                    self.state.game_audio_blocks = blocks.clamp(0.0, 1.0);
                    self.state.game_audio_ambient = ambient.clamp(0.0, 1.0);
                    self.state.game_audio_entities = entities.clamp(0.0, 1.0);
                    bridge.set_game_audio_volumes(
                        master.clamp(0.0, 1.0),
                        self.state.game_audio_music,
                        self.state.game_audio_blocks,
                        self.state.game_audio_ambient,
                        self.state.game_audio_entities,
                    );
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
                    self.state.dungeons_active = false;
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
                    self.state.dungeons_active = folder == "minecraft_dungeons";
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
                    self.state.dungeons_active = false;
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
                    self.state.dungeons_active = false;
                    self.state.cave_fall_active = false;
                    self.cave_fall_floor_broken = false;
                    self.cave_fall_night_mode = false;
                    self.state.active_showcase = None;
                    self.surfer_warden_entity_id = None;
                    self.rpg_agent_entities.clear();
                    self.narrative_npc_entities.clear();
                    self.sidescroller_enemy_entities.clear();
                    self.dungeons_tracked_entities.clear();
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
                            for (pos, _old, new_state) in &deltas {
                                if new_state.to_ascii_lowercase().contains("television") {
                                    self.tracked_tv_cells.insert([pos.x, pos.y, pos.z]);
                                }
                            }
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
                StudioCommand::MoveBlock {
                    from,
                    to,
                    fallback_block_id,
                } => {
                    if from != to && bridge.is_in_world() {
                        let actual = bridge.get_block_state(from);
                        let moved_block = if actual != "minecraft:air" && !actual.is_empty() {
                            actual
                        } else if !fallback_block_id.is_empty()
                            && fallback_block_id != "minecraft:air"
                        {
                            fallback_block_id
                        } else {
                            "minecraft:stone".to_owned()
                        };
                        let edits = vec![
                            (from, "minecraft:air".to_owned()),
                            (to, moved_block.clone()),
                        ];
                        let label = format!(
                            "Move Block ({}, {}, {}) -> ({}, {}, {})",
                            from.x, from.y, from.z, to.x, to.y, to.z
                        );
                        let _ = self.apply_fast_voxel_edits(bridge, edits, &label);
                        self.state.selected_block_id = Some(moved_block);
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
                            self.skin_atlas_gen = self.skin_atlas_gen.wrapping_add(1);
                            self.state.anim_stage.needs_render = true;
                            self.entity_preview_mesh_cache
                                .retain(|k, _| !k.starts_with("actor:"));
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
                    self.play_logical_sound_cue(&sound, volume, bridge);
                }
                StudioCommand::PlaySoundPitched {
                    sound,
                    volume,
                    pitch,
                    spatial_pos,
                } => {
                    self.play_logical_sound_cue_pitched(&sound, volume, pitch, spatial_pos, bridge);
                }
                StudioCommand::PreviewAudioSource {
                    source,
                    volume,
                    pitch,
                } => {
                    self.play_audio_source_now(
                        &source,
                        None,
                        volume.clamp(0.05, 2.0),
                        pitch.clamp(0.25, 4.0),
                        AUDIO_TAG_PREVIEW,
                        bridge,
                    );
                }
                StudioCommand::StopAudioPreview => {
                    self.pending_audio_preview = None;
                    self.audio.stop_preview();
                }
                StudioCommand::BrowseAudioFileForClip {
                    clip_id,
                    track_id,
                    start_time,
                } => {
                    self.audio_file_picker_rx = Some(spawn_native_audio_file_picker(
                        AudioFilePickTarget::Clip {
                            clip_id,
                            track_id,
                            start_time,
                        },
                    ));
                    self.state.status_message =
                        "Select an audio file (.wav, .ogg, .mp3, .flac)...".to_owned();
                }
                StudioCommand::BrowseAudioFileForOverride { cue_key } => {
                    self.audio_file_picker_rx = Some(spawn_native_audio_file_picker(
                        AudioFilePickTarget::Override { cue_key },
                    ));
                    self.state.status_message =
                        "Select a custom audio file (.wav, .ogg, .mp3, .flac) for SFX override..."
                            .to_owned();
                }
                StudioCommand::ImportLocalMcSounds {
                    custom_minecraft_dir,
                } => {
                    let custom = custom_minecraft_dir.map(PathBuf::from);
                    self.mc_sound_importer
                        .start(bridge.resources_dir().to_path_buf(), custom);
                    self.state.mc_sound_prepare_busy = self.mc_sound_importer.busy;
                    self.state.mc_sound_prepare_status = self.mc_sound_importer.status.clone();
                }
                StudioCommand::RefreshMcSoundCatalog => {
                    bridge.reload_audio();
                    self.audio_cache.invalidate_minecraft_entries();
                    self.state.audio_decode_states.retain(|k, _| !k.starts_with("mc:"));
                    self.refresh_mc_sound_catalog(bridge);
                    self.state.status_message = if self.state.mc_sounds_prepared {
                        format!(
                            "Loaded {} legal local Minecraft sound events",
                            self.state.mc_sound_catalog.len()
                        )
                    } else {
                        "No local Minecraft sounds prepared yet — click Import Local Minecraft Sounds"
                            .to_owned()
                    };
                }
                StudioCommand::BrowseJavaModJar => {
                    self.jar_file_picker_rx = Some(spawn_native_jar_file_picker());
                    self.state.status_message =
                        "Select a local Fabric or NeoForge mod .jar...".to_owned();
                }
                StudioCommand::ImportJavaMod(jar_path) => {
                    self.handle_import_java_mod(&jar_path);
                }
                StudioCommand::SetImportedModEnabled { mod_id, enabled } => {
                    let imported_root = self.imported_mods_root();
                    match set_imported_mod_enabled(&imported_root, &mod_id, enabled) {
                        Ok(true) => {
                            self.refresh_imported_mods_state();
                            self.state.status_message = format!(
                                "{} imported mod '{}' (restart Studio to apply)",
                                if enabled { "Enabled" } else { "Disabled" },
                                mod_id
                            );
                        }
                        Ok(false) => {
                            self.state.status_message =
                                format!("Imported mod '{mod_id}' not found");
                        }
                        Err(err) => {
                            self.state.status_message = format!("Failed toggling mod: {err}");
                        }
                    }
                }
                StudioCommand::CloseModOverlay => {
                    self.close_active_mod_overlay(bridge);
                }
                StudioCommand::ModContainerTakeSlot { cell, slot } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    let before = bridge.get_block_state(c);
                    let bare = before.split('[').next().unwrap_or(&before);
                    let taken = {
                        let cont = self
                            .mod_entity_store
                            .get_or_create_container(c.x, c.y, c.z, bare);
                        cont.slots.get_mut(slot).and_then(Option::take)
                    };
                    if let Some(item) = taken {
                        self.mod_entity_store_dirty = true;
                        let _ = bridge.run_command_async(&format!(
                            "give @p {} {}",
                            item.item_id, item.count
                        ));
                        self.show_mod_toast(
                            format!("Took {} × {}", item.display_name, item.count),
                            2.0,
                        );
                        self.refresh_active_mod_overlay_view(bridge);
                        self.save_mod_entity_store_if_dirty(bridge);
                    }
                }
                StudioCommand::ModContainerAddSample {
                    cell,
                    item_id,
                    count,
                } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    let before = bridge.get_block_state(c);
                    let bare = before.split('[').next().unwrap_or(&before);
                    let added = {
                        let cont = self
                            .mod_entity_store
                            .get_or_create_container(c.x, c.y, c.z, bare);
                        if let Some(slot) = cont.slots.iter_mut().find(|s| s.is_none()) {
                            *slot = Some(ModItemStack::new(item_id.clone(), count));
                            true
                        } else {
                            false
                        }
                    };
                    if added {
                        self.mod_entity_store_dirty = true;
                        self.refresh_active_mod_overlay_view(bridge);
                        self.save_mod_entity_store_if_dirty(bridge);
                    }
                }
                StudioCommand::ModApplianceStartCook { cell, recipe_id } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    if let Err(err) =
                        self.start_mod_appliance_cooking(bridge, c, Some(recipe_id.as_str()))
                    {
                        self.state.status_message = err;
                    }
                }
                StudioCommand::ModApplianceCollectOutput { cell } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    if let Err(err) = self.collect_mod_appliance_output(bridge, c) {
                        self.state.status_message = err;
                    }
                }
                StudioCommand::ModGeneratorSetActive { cell, active } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    let _ = self.set_mod_generator_active(bridge, c, active);
                }
                StudioCommand::ModGeneratorRefuel { cell } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    let before = bridge.get_block_state(c);
                    let bare = before.split('[').next().unwrap_or(&before);
                    let was_empty = {
                        let g = self
                            .mod_entity_store
                            .get_or_create_generator(c.x, c.y, c.z, bare, true);
                        let empty = g.fuel_percent <= 0.5;
                        g.fuel_percent = 100.0;
                        empty
                    };
                    self.mod_entity_store_dirty = true;
                    bridge.play_mc_sound(
                        "minecraft:item.firecharge.use",
                        Some([
                            f64::from(c.x) + 0.5,
                            f64::from(c.y) + 0.5,
                            f64::from(c.z) + 0.5,
                        ]),
                        0.75,
                        1.05,
                    );
                    if was_empty {
                        let _ = self.set_mod_generator_active(bridge, c, true);
                    } else {
                        self.show_mod_toast("Generator refueled to 100%!", 2.2);
                        self.refresh_active_mod_overlay_view(bridge);
                        self.save_mod_entity_store_if_dirty(bridge);
                    }
                }
                StudioCommand::ModSmartHomeToggleDevice { cell } => {
                    let c = IVec3::new(cell[0], cell[1], cell[2]);
                    bridge.play_mc_sound(
                        "refurbished_furniture:ui.paddle_ball.retro_click",
                        None,
                        0.75,
                        1.0,
                    );
                    let _ = self.trigger_mod_block_interaction(bridge, c, false, false, false);
                    self.refresh_active_mod_overlay_view(bridge);
                }
                StudioCommand::RefreshModSubsystems { mod_id } => {
                    let imported_root = self.imported_mods_root();
                    if let Some(id) = mod_id {
                        if let Ok(plan) = analyze_mod_subsystems(&imported_root, &id) {
                            self.mod_subsystem_plans.retain(|p| p.mod_id != plan.mod_id);
                            self.mod_subsystem_plans.push(plan);
                        }
                    } else {
                        let reg = load_imported_mods_registry(&imported_root);
                        let mut analyzed = Vec::new();
                        for m in &reg.mods {
                            if let Ok(plan) = analyze_mod_subsystems(&imported_root, &m.mod_id) {
                                analyzed.push(plan);
                            }
                        }
                        self.mod_subsystem_plans = analyzed;
                    }
                    self.sync_mod_subsystems_to_ui();
                }
                StudioCommand::ScaffoldModWasm { mod_id, subsystems } => {
                    let imported_root = self.imported_mods_root();
                    let parsed_subs: Vec<ModSubsystemKind> = subsystems
                        .iter()
                        .filter_map(|s| ModSubsystemKind::from_str_loose(s))
                        .collect();
                    let horizon_api_path = self
                        .config
                        .project_root
                        .join("vendor")
                        .join("horizon")
                        .join("crates")
                        .join("horizon-mod-api");
                    match scaffold_wasm_mod_project(
                        &imported_root,
                        &mod_id,
                        &parsed_subs,
                        &horizon_api_path,
                    ) {
                        Ok(rep) => {
                            self.mod_subsystem_plans =
                                load_or_analyze_all_mod_subsystems(&imported_root);
                            self.sync_mod_subsystems_to_ui();
                            self.show_mod_toast(
                                format!(
                                    "Horizon WASM crate scaffolded: {}",
                                    rep.project_dir.display()
                                ),
                                3.5,
                            );
                        }
                        Err(err) => {
                            self.state.status_message = format!("WASM scaffold failed: {err}");
                        }
                    }
                }
                StudioCommand::BrowseInGameFontFile => {
                    self.font_file_picker_rx = Some(spawn_native_font_file_picker());
                    self.state.status_message =
                        "Select a custom .ttf or .otf font for in-game UIs...".to_owned();
                }
                StudioCommand::LoadInGameFontFile(path) => {
                    self.apply_custom_in_game_font_file(&path);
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
                    let idx = self
                        .state
                        .schematics
                        .add_or_replace_with_scope(schem, SchematicScope::Global);
                    let save_note = if let Some(saved) = self.state.schematics.items.get(idx) {
                        match SchematicLibrary::save_schematic_to_dir(
                            saved,
                            &self.global_schematics_dir,
                        ) {
                            Ok(path) => format!(" · saved to {}", path.display()),
                            Err(err) => format!(" · save warning: {err}"),
                        }
                    } else {
                        String::new()
                    };
                    self.audio.play(StudioSfx::TriggerChime);
                    self.state.status_message = format!(
                        "Captured schematic '{clean_name}' ({sx}×{sy}×{sz}, {count} non-air blocks){save_note}"
                    );
                }
                StudioCommand::SaveSchematicToDisk {
                    schematic_index,
                    to_project,
                } => {
                    if let Some(schem) = self.state.schematics.items.get(schematic_index).cloned() {
                        let (target_dir, target_scope, scope_label) = if to_project {
                            if let Some(world_dir) = bridge.active_world_dir() {
                                (
                                    schematics_dir_for_world(&world_dir),
                                    SchematicScope::Project,
                                    "Project",
                                )
                            } else {
                                (
                                    self.global_schematics_dir.clone(),
                                    SchematicScope::Global,
                                    "Global (no world open)",
                                )
                            }
                        } else {
                            (
                                self.global_schematics_dir.clone(),
                                SchematicScope::Global,
                                "Global",
                            )
                        };
                        self.state.schematics.set_scope(schematic_index, target_scope);
                        match SchematicLibrary::save_schematic_to_dir(&schem, &target_dir) {
                            Ok(path) => {
                                self.audio.play(StudioSfx::TriggerChime);
                                self.state.status_message = format!(
                                    "Saved '{}' ({scope_label}) to {}",
                                    schem.name,
                                    path.display()
                                );
                            }
                            Err(err) => {
                                self.state.status_message =
                                    format!("Failed to save schematic '{}': {err}", schem.name);
                            }
                        }
                    } else {
                        self.state.status_message = "No schematic selected to save".to_owned();
                    }
                }
                StudioCommand::DeleteSchematicFromDisk {
                    schematic_id,
                    scope,
                } => match scope {
                    SchematicScope::Global => {
                        SchematicLibrary::delete_schematic_file(
                            &schematic_id,
                            &self.global_schematics_dir,
                        );
                    }
                    SchematicScope::Project => {
                        if let Some(world_dir) = bridge.active_world_dir() {
                            SchematicLibrary::delete_schematic_file(
                                &schematic_id,
                                &schematics_dir_for_world(&world_dir),
                            );
                        }
                    }
                    SchematicScope::BuiltIn | SchematicScope::VanillaStructure => {}
                },
                StudioCommand::BrowseImportSchematicFile => {
                    self.schematic_import_picker_rx =
                        Some(spawn_native_schematic_import_picker());
                    self.state.status_message =
                        "Select a schematic file (.mcschematic.json, .schem, .nbt, .json)..."
                            .to_owned();
                }
                StudioCommand::BrowseExportSchematicFile { schematic_index } => {
                    if let Some(schem) = self.state.schematics.items.get(schematic_index) {
                        let slug = schematic_filename_slug(schem);
                        let suggested = format!("{slug}.mcschematic.json");
                        self.schematic_export_picker_rx =
                            Some(spawn_native_schematic_export_picker(
                                schematic_index,
                                suggested,
                            ));
                        self.state.status_message =
                            format!("Choose export destination for '{}'...", schem.name);
                    } else {
                        self.state.status_message = "No schematic selected to export".to_owned();
                    }
                }
                StudioCommand::LoadVanillaStructure {
                    path,
                    open_in_studio,
                } => {
                    self.load_vanilla_structure_from_path(&path, open_in_studio);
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
                StudioCommand::EquipLiveEntity {
                    entity_id,
                    slot_ordinal,
                    item_id,
                } => {
                    let slot = equipment_slot_from_ordinal(slot_ordinal);
                    match bridge.set_entity_equipment(entity_id, slot, item_id.as_deref()) {
                        Ok(()) => {
                            self.audio.play(StudioSfx::UiClick);
                            self.state.status_message = match item_id.as_deref() {
                                Some(id) if !id.is_empty() => format!(
                                    "Equipped {id} into {slot:?} on entity #{entity_id}"
                                ),
                                _ => format!("Cleared {slot:?} on entity #{entity_id}"),
                            };
                        }
                        Err(err) => {
                            self.state.status_message =
                                format!("Equip entity #{entity_id} failed: {err}");
                        }
                    }
                }
                StudioCommand::SetItemFrameItem {
                    entity_id,
                    item_id,
                    rotation,
                } => match bridge.set_item_frame_item(entity_id, item_id.as_deref(), rotation) {
                    Ok(()) => {
                        self.audio.play(StudioSfx::UiClick);
                        self.state.status_message = match item_id.as_deref() {
                            Some(id) if !id.is_empty() => {
                                format!("Placed {id} in Item Frame #{entity_id} (rot={rotation})")
                            }
                            _ => format!("Cleared Item Frame #{entity_id}"),
                        };
                    }
                    Err(err) => {
                        self.state.status_message =
                            format!("Item Frame #{entity_id} update failed: {err}");
                    }
                },
                StudioCommand::SummonPainting {
                    support_cell,
                    facing,
                    variant,
                } => match bridge.summon_painting(support_cell, facing, &variant) {
                    Ok(id) => {
                        self.refresh_live_entities(bridge);
                        self.state.selection = Selection::LiveEntity(id);
                        self.state.telemetry.selected_entity_id = Some(id);
                        self.audio.play(StudioSfx::BlockPlace);
                        self.state.status_message =
                            format!("Hung Painting `{variant}` (#{id}) on wall");
                    }
                    Err(err) => {
                        self.state.status_message = format!("Summon painting failed: {err}");
                    }
                },
                StudioCommand::SummonItemFrame {
                    support_cell,
                    facing,
                    glowing,
                    item_id,
                } => match bridge.summon_item_frame(
                    support_cell,
                    facing,
                    glowing,
                    item_id.as_deref(),
                ) {
                    Ok(id) => {
                        self.refresh_live_entities(bridge);
                        self.state.selection = Selection::LiveEntity(id);
                        self.state.telemetry.selected_entity_id = Some(id);
                        self.audio.play(StudioSfx::BlockPlace);
                        let label = if glowing {
                            "Glow Item Frame"
                        } else {
                            "Item Frame"
                        };
                        self.state.status_message = format!("Placed {label} (#{id})");
                    }
                    Err(err) => {
                        self.state.status_message = format!("Summon item frame failed: {err}");
                    }
                },
                StudioCommand::SummonArmorStand { pos, yaw } => {
                    let mut nbt = horizon_core::nbt::Compound::new();
                    nbt.insert("ShowArms".into(), horizon_core::nbt::Tag::Byte(1));
                    nbt.insert(
                        "Rotation".into(),
                        horizon_core::nbt::Tag::List(vec![
                            horizon_core::nbt::Tag::Float(yaw.to_bits()),
                            horizon_core::nbt::Tag::Float(0.0_f32.to_bits()),
                        ]),
                    );
                    match bridge.summon_entity_nbt("minecraft:armor_stand", pos.as_dvec3(), nbt) {
                        Ok(id) => {
                            self.refresh_live_entities(bridge);
                            self.state.selection = Selection::LiveEntity(id);
                            self.state.telemetry.selected_entity_id = Some(id);
                            self.audio.play(StudioSfx::BlockPlace);
                            self.state.status_message = format!(
                                "Placed Armor Stand (#{id}) at ({:.1}, {:.1}, {:.1})",
                                pos.x, pos.y, pos.z
                            );
                        }
                        Err(err) => {
                            self.state.status_message = format!("Summon armor stand failed: {err}");
                        }
                    }
                }
                StudioCommand::SaveAnimationClipToGlobal { clip_id } => {
                    if let Some(clip) = self.state.clip_library.find(&clip_id).cloned() {
                        self.state
                            .clip_library
                            .add_or_replace_with_scope(clip.clone(), ClipScope::Global);
                        match AnimationClipLibrary::save_clip_to_dir(
                            &clip,
                            &self.global_animations_dir,
                        ) {
                            Ok(path) => {
                                self.audio.play(StudioSfx::TriggerChime);
                                self.state.status_message = format!(
                                    "Saved clip '{}' (Global) to {}",
                                    clip.name,
                                    path.display()
                                );
                            }
                            Err(err) => {
                                self.state.status_message =
                                    format!("Failed to save clip '{}': {err}", clip.name);
                            }
                        }
                    } else {
                        self.state.status_message =
                            format!("Animation clip '{clip_id}' not found");
                    }
                }
                StudioCommand::SaveAnimationClipToProject { clip_id } => {
                    if let Some(clip) = self.state.clip_library.find(&clip_id).cloned() {
                        let (target_dir, target_scope, scope_label) =
                            if let Some(world_dir) = bridge.active_world_dir() {
                                (
                                    animations_dir_for_world(&world_dir),
                                    ClipScope::Project,
                                    "Project",
                                )
                            } else {
                                (
                                    self.global_animations_dir.clone(),
                                    ClipScope::Global,
                                    "Global (no world open)",
                                )
                            };
                        self.state
                            .clip_library
                            .add_or_replace_with_scope(clip.clone(), target_scope);
                        match AnimationClipLibrary::save_clip_to_dir(&clip, &target_dir) {
                            Ok(path) => {
                                self.audio.play(StudioSfx::TriggerChime);
                                self.state.status_message = format!(
                                    "Saved clip '{}' ({scope_label}) to {}",
                                    clip.name,
                                    path.display()
                                );
                            }
                            Err(err) => {
                                self.state.status_message =
                                    format!("Failed to save clip '{}': {err}", clip.name);
                            }
                        }
                    } else {
                        self.state.status_message =
                            format!("Animation clip '{clip_id}' not found");
                    }
                }
                StudioCommand::ImportAnimationClipDialog => {
                    self.anim_clip_import_picker_rx =
                        Some(spawn_native_anim_clip_import_picker());
                    self.state.status_message =
                        "Select an animation clip or Blockbench model (.mcanim.json, .bbmodel, .json)..."
                            .to_owned();
                }
                StudioCommand::SaveMovesetToGlobal { moveset_id } => {
                    if let Some(ms) = self.state.moveset_library.find(&moveset_id).cloned() {
                        match ms.save_to_dir(&self.global_movesets_dir) {
                            Ok(path) => {
                                self.audio.play(StudioSfx::TriggerChime);
                                self.state.status_message = format!(
                                    "Saved moveset '{}' (Global) to {}",
                                    ms.name,
                                    path.display()
                                );
                            }
                            Err(err) => {
                                self.state.status_message =
                                    format!("Failed to save moveset '{}': {err}", ms.name);
                            }
                        }
                    } else {
                        self.state.status_message =
                            format!("Moveset '{moveset_id}' not found");
                    }
                }
                StudioCommand::SaveMovesetToProject { moveset_id } => {
                    if let Some(ms) = self.state.moveset_library.find(&moveset_id).cloned() {
                        let (target_dir, scope_label) =
                            if let Some(world_dir) = bridge.active_world_dir() {
                                (movesets_dir_for_world(&world_dir), "Project")
                            } else {
                                (self.global_movesets_dir.clone(), "Global (no world open)")
                            };
                        match ms.save_to_dir(&target_dir) {
                            Ok(path) => {
                                self.audio.play(StudioSfx::TriggerChime);
                                self.state.status_message = format!(
                                    "Saved moveset '{}' ({scope_label}) to {}",
                                    ms.name,
                                    path.display()
                                );
                            }
                            Err(err) => {
                                self.state.status_message =
                                    format!("Failed to save moveset '{}': {err}", ms.name);
                            }
                        }
                    } else {
                        self.state.status_message =
                            format!("Moveset '{moveset_id}' not found");
                    }
                }
                StudioCommand::ApplyCombatHit {
                    entity_id,
                    damage,
                    knockback,
                    hurt_ticks,
                } => {
                    if let Err(err) =
                        bridge.apply_combat_hit(entity_id, damage, knockback, hurt_ticks)
                    {
                        self.state.status_message = format!("Combat hit error: {err}");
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
            self.state.hovered_world_block = None;
            self.state.last_raycast_world_pos = None;
            return;
        }
        // Keep the Inspector's cached BlockState synchronized for any selected WorldBlock.
        if let Selection::WorldBlock(sel_pos) = self.state.selection {
            let live_state = bridge.get_block_state(sel_pos);
            if live_state != "minecraft:air" || self.state.selected_block_id.is_none() {
                self.state.selected_block_id = Some(live_state);
            }
        }
        // Always raycast in Editor Mode so Select-mode block picking AND right-click "Insert Here"
        // snap accurately to real Minecraft blocks in every workspace!
        if let Some((_, origin, dir)) = self.state.viewport_hover_ray {
            if let Some(hit) = bridge.raycast_world(origin.as_dvec3(), dir.as_dvec3(), 128.0) {
                let adjacent = hit.cell + hit.normal;
                let vhit = VoxelHit {
                    block: hit.cell,
                    normal: hit.normal,
                    adjacent,
                };
                self.state.last_raycast_world_pos = Some(Vec3::new(
                    adjacent.x as f32 + 0.5,
                    adjacent.y as f32,
                    adjacent.z as f32 + 0.5,
                ));
                self.state.hovered_world_block = Some(vhit);
                self.state.voxel.hovered = if self.state.voxel.enabled {
                    Some(vhit)
                } else {
                    None
                };
            } else {
                self.state.voxel.hovered = None;
                self.state.hovered_world_block = None;
                self.state.last_raycast_world_pos = None;
            }
        } else {
            self.state.voxel.hovered = None;
            self.state.hovered_world_block = None;
        }
    }

    fn build_frame_inject(&mut self, bridge: &StudioGameBridge<'_, '_>) -> StudioFrameInject {
        // Pre-warm Horizon 3D item preview meshes for any active actor held/head items and
        // SceneItemProps so geometry emission below stays purely read-only with zero stalls.
        if bridge.renderer().is_some() {
            let mut needed_items: Vec<String> = Vec::new();
            for actor in &self.state.sequence.actors {
                if let Some(id) = actor.equipment.main_hand.as_deref() {
                    needed_items.push(id.to_owned());
                }
                if let Some(id) = actor.equipment.off_hand.as_deref() {
                    needed_items.push(id.to_owned());
                }
                if let Some(id) = actor.equipment.head.as_deref()
                    && is_non_helmet_head_item(id)
                {
                    needed_items.push(id.to_owned());
                }
            }
            for prop in &self.state.item_props {
                needed_items.push(prop.item_id.clone());
            }
            for item_id in needed_items {
                let norm = normalize_item_id(&item_id);
                if !norm.is_empty() && !self.item_preview_mesh_cache.contains_key(&norm) {
                    let _ = self.resolve_item_preview_mesh(bridge, &norm);
                }
            }
        }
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
                show_player_body: !self.state.dungeons_active,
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
                show_player_body: !self.state.dungeons_active,
            });
        } else if is_play
            && (self.state.dungeons_active
                || self.state.engine_overrides.camera_mode == CameraOverrideMode::IsometricArpg)
        {
            // Minecraft Dungeons / Isometric ARPG 3/4 camera with lookahead & combat screen-shake
            let cam = if self.state.dungeons_active {
                self.compute_dungeons_camera()
            } else {
                let (p, yaw, _) = bridge
                    .player_pose()
                    .unwrap_or((DVec3::new(0.0, 65.0, 0.0), 0.0, 0.0));
                let p_vec = Vec3::new(p.x as f32, p.y as f32, p.z as f32);
                let yr = yaw.to_radians();
                let ov = &self.state.engine_overrides;
                compute_isometric_arpg_camera(
                    p_vec + Vec3::new(0.0, 0.95, 0.0),
                    ov.iso_yaw_deg,
                    ov.iso_pitch_deg,
                    ov.iso_distance.clamp(9.0, 24.0),
                    ov.iso_fov_deg,
                    Vec3::new(-yr.sin(), 0.0, yr.cos()),
                    ov.iso_lookahead,
                )
            };
            let fwd = (cam.target - cam.position).normalize_or(Vec3::NEG_Z);
            let (oy, op) = forward_to_horizon_yaw_pitch(fwd);
            main_cam_pos = cam.position.as_dvec3();
            let (r, u) = horizon_camera_right_up(oy, op);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: oy,
                pitch: op,
                roll: 0.0,
                fov_degrees: cam.fov_deg.clamp(22.0, 68.0),
                hide_hud: true,
                hide_hand: true,
                show_player_body: !self.state.dungeons_active,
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
                show_player_body: !self.state.dungeons_active,
            });
        } else if is_play
            && self.state.horror_active
            && let Some(hcam) = self.state.horror_engine.cinematic_camera_pose()
        {
            main_cam_pos = hcam.position.as_dvec3();
            let (r, u) = horizon_camera_right_up(hcam.yaw_deg, hcam.pitch_deg);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw: hcam.yaw_deg,
                pitch: hcam.pitch_deg,
                roll: hcam.roll_deg,
                fov_degrees: hcam.fov_deg.clamp(30.0, 110.0),
                hide_hud: true,
                hide_hand: true,
                show_player_body: false,
            });
        } else if is_play
            && self.state.pov_horror.enabled
            && let Some((eye_pos, yaw, pitch, roll, fov_deg)) =
                self.state.pov_horror_runtime.locked_pov_cam
        {
            main_cam_pos = eye_pos.as_dvec3();
            let (r, u) = horizon_camera_right_up(yaw, pitch);
            main_cam_right = r;
            main_cam_up = u;
            inject.suppress_vanilla_hud = true;
            inject.camera_override = Some(StudioCameraOverride {
                position: main_cam_pos,
                yaw,
                pitch,
                roll,
                fov_degrees: fov_deg.clamp(30.0, 105.0),
                hide_hud: true,
                hide_hand: false,
                show_player_body: false,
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
                show_player_body: !self.state.dungeons_active,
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
                | CameraOverrideMode::OverTheShoulderFishing
                | CameraOverrideMode::IsometricArpg => {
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
                        CameraOverrideMode::IsometricArpg => PlayerControllerMode::IsometricArpg,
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
        let eval_timeline_t = if let Some(frame) = &self.state.last_cutscene_frame {
            frame.actor_time
        } else {
            self.state.sequence.current_time
        };
        let eval_time_s = eval_timeline_t as f32;

        // 2. Cinema 4D dynamic colored lights + glowing bulbs + volumetric spotlight cones + particles
        //    (evaluating any active Parenting & Attachment constraints so hand-grabbed lights &
        //    particles move seamlessly with their parent actor bone during scrubbing & playback!)
        let cinematics_active = !is_play || self.state.engine_overrides.cinematics_fx;
        let mut raw_light_sources: Vec<([f64; 3], u32, f32, f32)> = Vec::new();
        let mut evaluated_lights_for_gizmos: Vec<studio_cinematics::SceneLight> = Vec::new();
        if cinematics_active {
            for (idx, light) in self.state.cinematics.lighting.lights.iter().enumerate() {
                let (eval_pos, eval_rot_deg) = self
                    .state
                    .evaluate_light_world_pose(idx, eval_time_s)
                    .unwrap_or((light.position, Vec3::ZERO));
                let mut eval_light = light.clone();
                eval_light.position = eval_pos;
                if eval_rot_deg.length_squared() > 1e-4
                    && let LightKind::Spot { direction, .. } = &mut eval_light.kind
                {
                    let q = euler_deg_to_quat(eval_rot_deg);
                    *direction = (q * *direction).normalize_or(*direction);
                }
                if !is_play && primary.show_gizmos {
                    evaluated_lights_for_gizmos.push(eval_light.clone());
                }
                if !eval_light.enabled {
                    continue;
                }
                // In The Sign in the Dark (`cave_fall`), `push_cave_fall_set_and_vfx` owns the
                // break-synchronized volumetric spotlight cone and focused dynamic light pool so
                // the sealed cave stays pitch dark instead of washing out the cavern walls.
                let managed_cave_spotlight =
                    self.state.cave_fall_active && eval_light.name == "Cave Hole Spotlight";
                let rgb = eval_light.effective_rgb();
                let packed = (((rgb[0] * 255.0).round() as u32) << 16)
                    | (((rgb[1] * 255.0).round() as u32) << 8)
                    | ((rgb[2] * 255.0).round() as u32);
                if !managed_cave_spotlight {
                    raw_light_sources.push((
                        [
                            f64::from(eval_light.position.x),
                            f64::from(eval_light.position.y),
                            f64::from(eval_light.position.z),
                        ],
                        packed,
                        eval_light.range.max(2.0),
                        eval_light.intensity.clamp(0.2, 4.0),
                    ));
                }

                // Draw floating light-bulb handle orbs ONLY in Editor Mode with Gizmos enabled
                if !is_play && primary.show_gizmos {
                    let is_sel = self.state.selection == Selection::SceneLight(idx)
                        || self.state.cinematics.lighting.selected_light == Some(idx);
                    push_dynamic_light_bulb(
                        &mut inject.extra_entity_verts,
                        &mut inject.additive_verts,
                        &eval_light,
                        is_sel,
                        white_uv,
                        cam_pos_f32,
                        main_cam_right,
                        main_cam_up,
                    );
                }

                if !managed_cave_spotlight
                    && eval_light.volumetric_cone
                    && let LightKind::Spot {
                        direction,
                        outer_angle_deg,
                        ..
                    } = eval_light.kind
                {
                    push_volumetric_spot_cone(
                        &mut inject.additive_verts,
                        eval_light.position,
                        direction,
                        eval_light.range,
                        outer_angle_deg,
                        rgb,
                        (eval_light.intensity * 0.26).clamp(0.10, 0.55),
                        white_uv,
                        cam_pos_f32,
                    );
                }
            }

            for (idx, emitter) in self.state.cinematics.lighting.emitters.iter().enumerate() {
                if !emitter.enabled {
                    continue;
                }
                let (eval_pos, _) = self
                    .state
                    .evaluate_particle_world_pose(idx, eval_time_s)
                    .unwrap_or((emitter.position, Vec3::ZERO));
                let mut eval_emitter = emitter.clone();
                eval_emitter.position = eval_pos;
                push_particle_emitter_quads(
                    &mut inject.additive_verts,
                    &eval_emitter,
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
        } else if self.state.dungeons_active {
            // Minecraft Dungeons — Creeper Woods 3D Diablo/ARPG Combat VFX, Telegraphs, Loot Beams & Lights!
            let dg = &self.state.dungeons_engine;
            let orig = dg.origin.as_vec3();
            let flicker = 0.88 + 0.12 * (self.elapsed_time * 9.3).sin();

            // 1. Atmospheric landmark dynamic colored lights (Campfire, Tent Lantern, Forge, Ruins Monoliths, Boss Braziers)
            raw_light_sources.push((
                [
                    f64::from(orig.x),
                    f64::from(orig.y + 1.4),
                    f64::from(orig.z + 7.0),
                ],
                0x00FF_8A24,
                16.5,
                2.25 * flicker,
            ));
            let tent_flicker = 0.94 + 0.06 * (self.elapsed_time * 6.1).sin();
            raw_light_sources.push((
                [
                    f64::from(orig.x - 3.0),
                    f64::from(orig.y + 1.6),
                    f64::from(orig.z + 3.5),
                ],
                0x00FF_B648,
                12.5,
                1.55 * tent_flicker,
            ));
            raw_light_sources.push((
                [
                    f64::from(orig.x - 10.0),
                    f64::from(orig.y + 1.5),
                    f64::from(orig.z + 8.0),
                ],
                0x00FF_4816,
                12.0,
                1.65 * flicker,
            ));
            raw_light_sources.push((
                [
                    f64::from(orig.x + 7.5),
                    f64::from(orig.y + 2.4),
                    f64::from(orig.z + 7.5),
                ],
                0x00FF_D466,
                10.0,
                1.25,
            ));
            // Subtle tactical adventurer glow around Hero
            raw_light_sources.push((
                [
                    f64::from(dg.player_pos.x),
                    f64::from(dg.player_pos.y + 1.8),
                    f64::from(dg.player_pos.z),
                ],
                if dg.death_cap_timer > 0.0 {
                    0x00EE_48B8
                } else {
                    0x00FF_E0AA
                },
                12.0,
                if dg.death_cap_timer > 0.0 { 1.75 } else { 1.05 },
            ));
            // Enchanted Ruins monolith violet lights
            for (mx, mz) in [(-8.5f32, 49.5f32), (8.5, 49.5), (-9.5, 63.5), (8.5, 66.5)] {
                raw_light_sources.push((
                    [
                        f64::from(orig.x + mx),
                        f64::from(orig.y + 3.2),
                        f64::from(orig.z + mz),
                    ],
                    0x00B8_4CFF,
                    14.0,
                    1.55,
                ));
            }
            // Ember Citadel Boss Arena 4 fiery lava braziers
            for (bx, bz) in [(-11.0f32, 80.0f32), (11.0, 80.0), (-11.0, 96.0), (11.0, 96.0)] {
                raw_light_sources.push((
                    [
                        f64::from(orig.x + bx),
                        f64::from(orig.y + 2.6),
                        f64::from(orig.z + bz),
                    ],
                    0x00FF_4214,
                    17.0,
                    2.15 * flicker,
                ));
            }

            // Zone 0: Dark Forest Hero Glade crackling campfire & cozy tent lantern lights
            let glade_fire = orig + DUNGEONS_GLADE_CAMPFIRE_OFFSET;
            raw_light_sources.push((
                [
                    f64::from(glade_fire.x),
                    f64::from(glade_fire.y + 1.35),
                    f64::from(glade_fire.z),
                ],
                0x00FF_7C1E,
                16.0,
                2.55 * flicker,
            ));
            raw_light_sources.push((
                [
                    f64::from(orig.x - 37.0),
                    f64::from(orig.y + 1.55),
                    f64::from(orig.z + 1.5),
                ],
                0x00FF_B248,
                11.0,
                1.55 * tent_flicker,
            ));
            // Soft moonlight key rim over the Dark Forest Hero Glade hero spot
            let glade_hero = dg.hero_glade_pos();
            raw_light_sources.push((
                [
                    f64::from(glade_hero.x + 0.8),
                    f64::from(glade_hero.y + 2.3),
                    f64::from(glade_hero.z + 1.8),
                ],
                0x00C8_DCFF,
                10.0,
                1.15,
            ));

            // 2. Full Textured Articulated MC 26.3 Hero Rig + Rigid Bone-Parented Weapons!
            //    Uses Horizon's real `entity/player/wide/<skin>` atlas sprite so switching heroes
            //    immediately updates the live 3D in-world model and weapons stay locked to the hand!
            let in_campfire_glade =
                matches!(dg.phase, DungeonsPhase::TitleMenu | DungeonsPhase::HeroSelect);
            let skin_slug = dg.config.hero_skin.to_ascii_lowercase();
            let skin_uv_rect = bridge
                .atlas_sprite_uv(&format!("entity/player/wide/{skin_slug}"))
                .or_else(|| bridge.atlas_sprite_uv(&format!("entity/player/slim/{skin_slug}")))
                .or_else(|| bridge.atlas_sprite_uv("entity/player/wide/steve"));
            let hero_world_pos = if in_campfire_glade {
                glade_hero
            } else {
                Vec3::new(dg.player_pos.x, dg.player_visual_y, dg.player_pos.z)
            };
            let hero_yaw_deg = if in_campfire_glade {
                28.0
            } else {
                dg.player_yaw_deg
            };
            push_dungeons_articulated_hero(
                &mut inject.extra_entity_verts,
                &mut inject.additive_verts,
                &mut inject.debug_lines,
                dg,
                hero_world_pos,
                hero_yaw_deg,
                in_campfire_glade,
                skin_uv_rect,
                self.elapsed_time,
                white_uv,
                cam_pos_f32,
                main_cam_right,
                main_cam_up,
            );

            // 2b. Animated Click-to-Move Ground Markers & Soft Persistent Destination Ring
            for marker in &dg.click_markers {
                push_dungeons_click_marker(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    marker,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
            if let Some(target) = dg.click_move_target {
                let pulse_r = 0.56 + 0.09 * (self.elapsed_time * 7.5).sin();
                push_dungeons_ground_ring(
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    target,
                    pulse_r,
                    0.0,
                    [0.24, 0.94, 0.48],
                    0.45,
                    false,
                    white_uv,
                    cam_pos_f32,
                );
            }

            // 3. Hero active buff auras (Death Cap Mushroom frenzy, Iron Hide Amulet, Swiftness)
            if dg.death_cap_timer > 0.0 {
                push_dungeons_enchanted_aura(
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    dg.player_pos,
                    0.96,
                    1.9,
                    [0.92, 0.28, 0.68],
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
            if dg.iron_hide_timer > 0.0 {
                push_dungeons_enchanted_aura(
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    dg.player_pos,
                    1.08,
                    1.85,
                    [0.64, 0.84, 1.0],
                    self.elapsed_time * 0.85,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }
            if dg.swift_boots_timer > 0.0 || dg.swiftfooted_timer > 0.0 {
                push_dungeons_ground_ring(
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    dg.player_pos,
                    0.92,
                    0.0,
                    [0.28, 0.96, 0.58],
                    0.62,
                    false,
                    white_uv,
                    cam_pos_f32,
                );
            }

            // 4. Curved 3D Melee Combo 1/2/3 & Swirling Slash Arcs
            for arc in &dg.slash_arcs {
                push_dungeons_slash_arc(
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    arc,
                    white_uv,
                    cam_pos_f32,
                );
            }

            // 4b. 3D Combat Hit Impact Sparks
            for spark in &dg.impact_sparks {
                push_dungeons_impact_spark(
                    &mut inject.additive_verts,
                    &mut inject.debug_lines,
                    spark,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }

            // 5. Expanding Red Telegraphs (Creeper, Boss Slam/Ember), Lightning Bolts & Artifact Waves
            for tg in &dg.telegraphs {
                let prog = tg.progress();
                match tg.kind {
                    DungeonsTelegraphKind::CreeperFuse => {
                        let pulse = 0.72 + 0.28 * (self.elapsed_time * 18.0).sin().abs();
                        push_dungeons_ground_ring(
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.radius,
                            prog,
                            [1.0, 0.16, 0.14],
                            0.85 * pulse,
                            true,
                            white_uv,
                            cam_pos_f32,
                        );
                        raw_light_sources.push((
                            [
                                f64::from(tg.center.x),
                                f64::from(tg.center.y + 1.0),
                                f64::from(tg.center.z),
                            ],
                            0x00FF_2418,
                            11.0,
                            1.8 * pulse,
                        ));
                    }
                    DungeonsTelegraphKind::BossSeismicSlam => {
                        push_dungeons_ground_ring(
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.radius,
                            prog,
                            [1.0, 0.14, 0.10],
                            0.90,
                            true,
                            white_uv,
                            cam_pos_f32,
                        );
                        raw_light_sources.push((
                            [
                                f64::from(tg.center.x),
                                f64::from(tg.center.y + 1.2),
                                f64::from(tg.center.z),
                            ],
                            0x00FF_1C10,
                            16.0,
                            2.4,
                        ));
                    }
                    DungeonsTelegraphKind::BossEmberRing => {
                        push_dungeons_ground_ring(
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.radius,
                            prog,
                            [1.0, 0.44, 0.08],
                            0.88,
                            true,
                            white_uv,
                            cam_pos_f32,
                        );
                        raw_light_sources.push((
                            [
                                f64::from(tg.center.x),
                                f64::from(tg.center.y + 1.2),
                                f64::from(tg.center.z),
                            ],
                            0x00FF_6610,
                            15.0,
                            2.2,
                        ));
                    }
                    DungeonsTelegraphKind::LightningBolt => {
                        push_dungeons_lightning_bolt(
                            &mut inject.extra_entity_verts,
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.id,
                            prog,
                            self.elapsed_time,
                            white_uv,
                            cam_pos_f32,
                            main_cam_right,
                            main_cam_up,
                        );
                        push_dungeons_ground_ring(
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.radius * (0.45 + 0.55 * prog),
                            1.0 - prog,
                            [0.32, 0.92, 1.0],
                            (1.0 - prog) * 0.9,
                            true,
                            white_uv,
                            cam_pos_f32,
                        );
                        raw_light_sources.push((
                            [
                                f64::from(tg.center.x),
                                f64::from(tg.center.y + 2.5),
                                f64::from(tg.center.z),
                            ],
                            0x0044_EEFF,
                            22.0,
                            3.4 * (1.0 - prog * 0.6),
                        ));
                    }
                    DungeonsTelegraphKind::ShockwaveRing => {
                        push_dungeons_ground_ring(
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.radius * (0.25 + 0.75 * prog),
                            prog,
                            [1.0, 0.90, 0.24],
                            (1.0 - prog * 0.75) * 0.88,
                            false,
                            white_uv,
                            cam_pos_f32,
                        );
                        raw_light_sources.push((
                            [
                                f64::from(tg.center.x),
                                f64::from(tg.center.y + 1.2),
                                f64::from(tg.center.z),
                            ],
                            0x00FF_E238,
                            14.0,
                            2.0 * (1.0 - prog * 0.6),
                        ));
                    }
                    DungeonsTelegraphKind::HarvesterBlast => {
                        push_dungeons_ground_ring(
                            &mut inject.additive_verts,
                            &mut inject.debug_lines,
                            tg.center,
                            tg.radius * (0.30 + 0.70 * prog),
                            prog,
                            [0.76, 0.34, 1.0],
                            (1.0 - prog * 0.7) * 0.92,
                            true,
                            white_uv,
                            cam_pos_f32,
                        );
                        raw_light_sources.push((
                            [
                                f64::from(tg.center.x),
                                f64::from(tg.center.y + 1.5),
                                f64::from(tg.center.z),
                            ],
                            0x00C2_58FF,
                            18.0,
                            2.8 * (1.0 - prog * 0.6),
                        ));
                    }
                }
            }

            // 6. Enchanted Mob Auras, Boss Core Glow, Stun Rings & Floating 3D Enemy HP Bars
            for enemy in &dg.enemies {
                if !enemy.alive {
                    continue;
                }
                if enemy.enchanted {
                    push_dungeons_enchanted_aura(
                        &mut inject.additive_verts,
                        &mut inject.debug_lines,
                        enemy.pos,
                        enemy.kind.radius() + 0.35,
                        enemy.kind.height(),
                        [0.72, 0.30, 1.0],
                        self.elapsed_time,
                        white_uv,
                        cam_pos_f32,
                        main_cam_right,
                        main_cam_up,
                    );
                    raw_light_sources.push((
                        [
                            f64::from(enemy.pos.x),
                            f64::from(enemy.pos.y + 1.4),
                            f64::from(enemy.pos.z),
                        ],
                        0x00B8_44FF,
                        11.0,
                        1.85,
                    ));
                }
                if enemy.kind.is_boss() {
                    let boss_rgb = if enemy.boss_phase >= 2 {
                        [1.0, 0.24, 0.12]
                    } else {
                        [0.95, 0.36, 0.18]
                    };
                    push_dungeons_enchanted_aura(
                        &mut inject.additive_verts,
                        &mut inject.debug_lines,
                        enemy.pos,
                        enemy.kind.radius() + 0.48,
                        enemy.kind.height(),
                        boss_rgb,
                        self.elapsed_time * 1.25,
                        white_uv,
                        cam_pos_f32,
                        main_cam_right,
                        main_cam_up,
                    );
                    raw_light_sources.push((
                        [
                            f64::from(enemy.pos.x),
                            f64::from(enemy.pos.y + 2.0),
                            f64::from(enemy.pos.z),
                        ],
                        0x00FF_2A1C,
                        18.0,
                        2.65,
                    ));
                }
                if enemy.stun_timer > 0.0 {
                    push_dungeons_ground_ring(
                        &mut inject.additive_verts,
                        &mut inject.debug_lines,
                        enemy.pos + Vec3::Y * (enemy.kind.height() + 0.12),
                        0.55,
                        0.0,
                        [1.0, 0.90, 0.24],
                        0.85,
                        false,
                        white_uv,
                        cam_pos_f32,
                    );
                }
                if enemy.hit_flash_timer > 0.0 {
                    let flash = (enemy.hit_flash_timer / 0.22).clamp(0.0, 1.0);
                    let flash_rgb = [1.0, 0.28 + 0.72 * flash, 0.22 + 0.78 * flash];
                    push_dungeons_ground_ring(
                        &mut inject.additive_verts,
                        &mut inject.debug_lines,
                        enemy.pos + Vec3::Y * (enemy.kind.height() * 0.48),
                        enemy.kind.radius() + 0.26 + (1.0 - flash) * 0.32,
                        flash,
                        flash_rgb,
                        0.88 * flash,
                        true,
                        white_uv,
                        cam_pos_f32,
                    );
                    push_dungeons_ground_ring(
                        &mut inject.additive_verts,
                        &mut inject.debug_lines,
                        enemy.pos,
                        enemy.kind.radius() + 0.40 + (1.0 - flash) * 0.35,
                        0.0,
                        [1.0, 0.22, 0.16],
                        0.76 * flash,
                        false,
                        white_uv,
                        cam_pos_f32,
                    );
                }
            }

            // 7. Flying Arrows & Enemy Bolts
            for proj in &dg.projectiles {
                push_dungeons_projectile(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    proj,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
            }

            // 8. Spinning Loot Drops + Towering Diablo Vertical Rarity Beams!
            for drop in &dg.loot_drops {
                if drop.collected {
                    continue;
                }
                push_dungeons_loot_drop(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    drop,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
                if matches!(drop.kind, DungeonsLootKind::GearItem(_))
                    || drop.rarity == ItemRarity::Unique
                {
                    let (hex, range, inten) = match drop.rarity {
                        ItemRarity::Unique => (0x00FF_9424, 14.0, 2.3),
                        ItemRarity::Rare => (0x0032_D264, 10.0, 1.5),
                        ItemRarity::Common => (0x00CC_D4E0, 7.0, 0.8),
                    };
                    raw_light_sources.push((
                        [
                            f64::from(drop.pos.x),
                            f64::from(drop.pos.y + 1.4),
                            f64::from(drop.pos.z),
                        ],
                        hex,
                        range,
                        inten,
                    ));
                }
            }

            // 9. Stylized Treasure Chests Glow & Beacon Trim
            for chest in &dg.chests {
                push_dungeons_chest(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    chest,
                    dg.boss_defeated,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                    main_cam_right,
                    main_cam_up,
                );
                if !chest.opened {
                    let rgb = chest.kind.beam_rgb();
                    let hex = (((rgb[0] * 255.0) as u32) << 16)
                        | (((rgb[1] * 255.0) as u32) << 8)
                        | ((rgb[2] * 255.0) as u32);
                    raw_light_sources.push((
                        [
                            f64::from(chest.pos.x),
                            f64::from(chest.pos.y + 1.2),
                            f64::from(chest.pos.z),
                        ],
                        hex,
                        10.0,
                        1.45,
                    ));
                }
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

        if self.state.cave_fall_active {
            let orig = self.state.cave_fall_origin;
            let timeline_t = self.state.sequence.current_time as f32;
            let break_t = self.state.cave_fall_break_time as f32;
            push_cave_fall_set_and_vfx(
                &mut inject.extra_entity_verts,
                &mut inject.additive_verts,
                &mut inject.debug_lines,
                orig.as_vec3(),
                timeline_t,
                break_t,
                white_uv,
                cam_pos_f32,
                main_cam_right,
                main_cam_up,
            );
            if self.state.sequence.current_time >= self.state.cave_fall_break_time {
                let sx = f64::from(orig.x) + 0.5;
                let sz = f64::from(orig.z) + 0.5;
                let warm_gold = 0x00FF_EEBC;
                // Focused golden skylight rim at the broken ceiling opening + warm spotlight pool
                // illuminating Steve and kissing the nearest cave dripstone & rock edges out of
                // the deep pitch-black cavern shadow!
                raw_light_sources.push(([sx, f64::from(orig.y) - 1.2, sz], warm_gold, 8.5, 1.45));
                if let Some(steve) = self.state.sequence.actors.first() {
                    let sp = steve
                        .root_position
                        .sample(self.state.sequence.current_time, orig.as_vec3());
                    raw_light_sources.push((
                        [f64::from(sp.x), f64::from(sp.y) + 1.8, f64::from(sp.z)],
                        warm_gold,
                        13.5,
                        1.25,
                    ));
                }
            }
        }

        // 3c. Live 1:1 Native 3D Animated Television Screens (`textures/tv_channels/*.png` + `.mcmeta`)
        //     + subtle colored CRT screen glow cast into Horizon's dynamic light grid!
        if !self.tracked_tv_cells.is_empty() && !self.native_mod_assets.tv_channels.is_empty() {
            for &[tx, ty, tz] in &self.tracked_tv_cells {
                let tv_cell = IVec3::new(tx, ty, tz);
                let st = bridge.get_block_state(tv_cell);
                if st.starts_with("minecraft:") || !st.to_ascii_lowercase().contains("television") {
                    continue;
                }
                if Self::block_bool_property(&st, "powered") != Some(true) {
                    continue;
                }
                let facing = Self::block_string_property(&st, "facing").unwrap_or("north");
                let key = ModWorldEntityStore::coord_key(tv_cell.x, tv_cell.y, tv_cell.z);
                let ch_idx = self
                    .mod_entity_store
                    .televisions
                    .get(&key)
                    .map(|t| t.channel_index)
                    .unwrap_or(0);
                let strip = &self.native_mod_assets.tv_channels
                    [ch_idx % self.native_mod_assets.tv_channels.len()];
                let (glow_pos, avg_rgb) = push_animated_tv_screen_quads(
                    &mut inject.extra_entity_verts,
                    tv_cell,
                    facing,
                    strip,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                );
                let r = (avg_rgb[0] * 255.0).round() as u32;
                let g = (avg_rgb[1] * 255.0).round() as u32;
                let b = (avg_rgb[2] * 255.0).round() as u32;
                let rgb_hex = (r << 16) | (g << 8) | b;
                raw_light_sources.push((
                    [
                        f64::from(glow_pos.x),
                        f64::from(glow_pos.y),
                        f64::from(glow_pos.z),
                    ],
                    rgb_hex,
                    5.0,
                    0.55,
                ));
            }
        }

        if self.state.horror_active {
            let h = &self.state.horror_engine;
            if h.car_headlights_on {
                let rad = h.car_yaw_deg.to_radians();
                let fwd = Vec3::new(-rad.sin(), 0.0, -rad.cos()).normalize_or(Vec3::NEG_Z);
                let hl_spot = h.car_position + fwd * 4.5 + Vec3::new(0.0, 0.9, 0.0);
                raw_light_sources.push((
                    [
                        f64::from(hl_spot.x),
                        f64::from(hl_spot.y),
                        f64::from(hl_spot.z),
                    ],
                    0x00FF_EBB8,
                    13.0,
                    1.05,
                ));
            }
            // Flickering eerie attic gable window light (visible from distant Title Menu & Attic!)
            let attic_lamp_pos = h.base_pos() + Vec3::new(0.0, 12.6, 2.2);
            raw_light_sources.push((
                [
                    f64::from(attic_lamp_pos.x),
                    f64::from(attic_lamp_pos.y),
                    f64::from(attic_lamp_pos.z),
                ],
                0x00FF_BA64,
                12.0,
                1.05 * h.attic_light_flicker,
            ));
            // Warm porch & gate archway glow during Title Menu / Arrival so the distant house pops cinematically!
            if matches!(
                h.phase,
                HorrorPhase::TitleMenu | HorrorPhase::ArrivalCinematic | HorrorPhase::Ending
            ) {
                let porch_pos = h.base_pos() + Vec3::new(0.0, 3.6, 5.2);
                raw_light_sources.push((
                    [
                        f64::from(porch_pos.x),
                        f64::from(porch_pos.y),
                        f64::from(porch_pos.z),
                    ],
                    0x00FF_A854,
                    14.0,
                    0.95,
                ));
                let gate_pos = h.base_pos() + Vec3::new(0.0, 4.2, 15.0);
                raw_light_sources.push((
                    [
                        f64::from(gate_pos.x),
                        f64::from(gate_pos.y),
                        f64::from(gate_pos.z),
                    ],
                    0x00FF_B25E,
                    11.0,
                    0.78,
                ));
            }
            // Subtle cold moonlight fill inside the attic rafters during Act 3 so rafters & entity read clearly
            if h.phase == HorrorPhase::Act3MidnightAttic {
                let attic_mid = h.base_pos() + Vec3::new(0.0, 12.2, -2.5);
                raw_light_sources.push((
                    [
                        f64::from(attic_mid.x),
                        f64::from(attic_mid.y),
                        f64::from(attic_mid.z),
                    ],
                    0x007E_B4FF,
                    11.5,
                    0.52,
                ));
            }
            // Contemporary interior prop accent lights (Floor Lamp, Coffee Table candle, Vintage Radio dial)
            for prop in h.interior_prop_placements() {
                if let Some((rgb_hex, radius, intensity)) = prop.emit_light {
                    let y_lift = match prop.kind {
                        HorrorPropKind::FloorLamp => 1.85,
                        HorrorPropKind::CoffeeTable => 0.62,
                        HorrorPropKind::VintageRadio => 0.28,
                        _ => 0.8,
                    };
                    let lp = prop.position + Vec3::new(0.0, y_lift, 0.0);
                    raw_light_sources.push((
                        [f64::from(lp.x), f64::from(lp.y), f64::from(lp.z)],
                        rgb_hex,
                        radius,
                        intensity,
                    ));
                }
            }
            // Live real-time GPU directional Flashlight Spotlight Cone (`[T]`)!
            // Attached directly to Horizon's exact sub-tick rendered camera (`follow_camera = true`)
            // so the beam tracks at 60/120+ FPS with zero lag and illuminates dark rooms, stairs,
            // forest paths & entities crisply out to 26 blocks!
            if is_play && h.flashlight_on && h.phase.is_playable_first_person() {
                let fl_flicker = if h.entity_glitch_level > 0.35
                    && (self.elapsed_time * 34.0).sin() > 0.78
                {
                    0.35
                } else {
                    1.0
                };
                inject.spotlight = Some(StudioSpotlight {
                    position: main_cam_pos,
                    direction: Vec3::NEG_Z,
                    follow_camera: true,
                    camera_offset: [0.22, -0.14, 0.12],
                    range: 30.0,
                    inner_cos: 18.0_f32.to_radians().cos(),
                    outer_cos: 42.0_f32.to_radians().cos(),
                    color: [1.0, 0.97, 0.90],
                    intensity: 2.15 * fl_flicker,
                });
            }
            // Eerie cold cyan/crimson paranormal backlight (+ point-blank jumpscare face flash!)
            if h.entity_visible {
                let is_scare = h.phase == HorrorPhase::JumpscareCinematic;
                let ent_base = h.jumpscare_entity_world_pos();
                let ent_pos = ent_base + Vec3::new(0.0, 1.9, 0.0);
                let col_hex = if is_scare && (self.elapsed_time * 24.0).sin() > 0.0 {
                    0x00FA_2E47
                } else {
                    0x0052_E0FF
                };
                raw_light_sources.push((
                    [
                        f64::from(ent_pos.x),
                        f64::from(ent_pos.y),
                        f64::from(ent_pos.z),
                    ],
                    col_hex,
                    if is_scare { 9.0 } else { 7.5 },
                    if is_scare {
                        1.45
                    } else {
                        0.78 + h.entity_glitch_level * 0.45
                    },
                ));
                if is_scare {
                    // Subtle cold front rim light so the dark sockets & unhinged jaw stand out sharply!
                    let face_flash = (h.jumpscare_player_eye + ent_pos) * 0.5;
                    raw_light_sources.push((
                        [
                            f64::from(face_flash.x),
                            f64::from(face_flash.y),
                            f64::from(face_flash.z),
                        ],
                        0x00A8_D8FF,
                        5.5,
                        0.55,
                    ));
                }
            }
        }

        // General project-level GPU Directional Flashlight Spotlight (`custom_gameplay.flashlight_enabled`)!
        // Works seamlessly in both Play Mode (`[T]` toggle, sub-tick camera attach) AND Director Cam /
        // Found-Footage playback (world-space origin + forward vector straight out of the Director Cam!).
        let main_cam_fwd = main_cam_up.cross(main_cam_right).normalize_or(Vec3::NEG_Z);
        let active_custom_flashlight = !self.state.horror_active
            && self.state.custom_gameplay.flashlight_enabled
            && self.state.custom_gameplay.flashlight_on
            && (is_play
                || self.state.sequence.playing
                || self.state.primary_viewport().camera_binding
                    == ViewportCameraBinding::DirectorTimeline);
        if active_custom_flashlight {
            let fl_flicker = if (self.elapsed_time * 29.0).sin() > 0.965 {
                0.68
            } else {
                1.0
            };
            let follow_live_player =
                is_play && self.state.pov_horror_runtime.locked_pov_cam.is_none();
            inject.spotlight = Some(StudioSpotlight {
                position: main_cam_pos + (main_cam_right * 0.16 - main_cam_up * 0.12).as_dvec3(),
                direction: main_cam_fwd,
                follow_camera: follow_live_player,
                camera_offset: [0.20, -0.14, 0.12],
                range: 42.0,
                inner_cos: 18.0_f32.to_radians().cos(),
                outer_cos: 42.0_f32.to_radians().cos(),
                color: [0.97, 0.98, 1.0],
                intensity: 2.65 * fl_flicker,
            });
            // Subtle atmospheric flashlight bounce fill ahead of the beam so damp tunnel walls & props
            // read with authentic camcorder bounce illumination while distant darkness stays pitch black!
            let bounce_pos = main_cam_pos + (main_cam_fwd * 5.2).as_dvec3();
            raw_light_sources.push((
                [bounce_pos.x, bounce_pos.y, bounce_pos.z],
                0x00E8_F0F8,
                14.0,
                0.78 * fl_flicker,
            ));
        }

        // Point-blank strobe face-flash during POV Jumpscare climax!
        if is_play
            && self.state.pov_horror.enabled
            && self.state.pov_horror_runtime.phase == studio_editor::ui::PovHorrorPhase::TurnAndJumpscare
        {
            let flash_pos = main_cam_pos + (main_cam_fwd * 1.1).as_dvec3();
            let col_hex = if (self.elapsed_time * 28.0).sin() > 0.0 {
                0x00D8_ECFF
            } else {
                0x00FF_2A38
            };
            raw_light_sources.push(([flash_pos.x, flash_pos.y, flash_pos.z], col_hex, 8.0, 1.65));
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
            && !self.state.dungeons_active
            && !self.state.horror_active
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
                let eval_t = eval_timeline_t;
                let used_controller = is_play
                    && self
                        .state
                        .actor_controllers
                        .get(&actor.name)
                        .is_some_and(|ctrl| !ctrl.current_clip_id.is_empty());
                let (mut parts, mut bones) = if used_controller {
                    let ctrl = &self.state.actor_controllers[&actor.name];
                    let (b, p) = ctrl.evaluate_rig_pose(actor, &self.state.clip_library);
                    (p, b)
                } else {
                    actor.evaluate_full_with_clips(eval_t as f32, &self.state.clip_library)
                };
                // Non-destructive PIE override: shift rendered actor mesh & bones without mutating authored keys!
                if is_play && let Some(rt_pos) = self.state.runtime_actor_positions.get(&actor_idx) {
                    let base_pos = if used_controller {
                        actor.root_position.sample(0.0, Vec3::ZERO)
                    } else {
                        actor.root_position.sample(eval_t, Vec3::ZERO)
                    };
                    let delta = *rt_pos - base_pos;
                    if delta.length_squared() > 1e-6 {
                        let shift = glam::Mat4::from_translation(delta);
                        for part in &mut parts {
                            part.world_matrix = shift * part.world_matrix;
                        }
                        for bone in &mut bones {
                            bone.world_matrix = shift * bone.world_matrix;
                            bone.world_pivot += delta;
                            if let Some(lower) = &mut bone.lower_world_matrix {
                                *lower = shift * *lower;
                            }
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
                let skin_slug = actor.skin_name.trim().to_ascii_lowercase();
                let skin_uv_rect = bridge
                    .atlas_sprite_uv(&format!("entity/player/wide/{skin_slug}"))
                    .or_else(|| bridge.atlas_sprite_uv(&format!("entity/player/slim/{skin_slug}")))
                    .or_else(|| bridge.atlas_sprite_uv("entity/player/wide/steve"));
                let fx = self.state.cinematics.actor_fx.get(&actor.name);
                push_textured_timeline_actor(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &parts,
                    skin_uv_rect,
                    white_uv,
                    sel_bone,
                    cam_pos_f32,
                    fx,
                    self.elapsed_time,
                );

                // 4b. Rigged Actor 3D Armor, Non-Helmet Head Items & Held Main/Off-Hand Items
                if !actor.equipment.is_empty() {
                    build_actor_armor_vertices(
                        &mut inject.extra_entity_verts,
                        &bones,
                        &actor.equipment,
                        white_uv,
                        cam_pos_f32,
                    );

                    // Non-helmet head item (carved_pumpkin, skeleton_skull, creeper_head, etc.)
                    if let Some(head_id) = actor.equipment.head.as_deref()
                        && is_non_helmet_head_item(head_id)
                        && let Some(head_bone) = bones.iter().find(|b| b.id == BoneId::Head)
                    {
                        let norm = normalize_item_id(head_id);
                        if let Some(Some(mesh)) = self.item_preview_mesh_cache.get(&norm) {
                            let head_mat = head_mounted_item_world_matrix(
                                head_bone,
                                mesh.bounds_min,
                                mesh.bounds_max,
                            );
                            push_transformed_item_mesh(
                                &mut inject.extra_entity_verts,
                                &mesh.verts,
                                head_mat,
                                cam_pos_f32,
                            );
                        }
                    }

                    // Held Main Hand (RightArm) & Off Hand (LeftArm) real 3D MC 26.3 item meshes
                    for (slot_item, bone_id, is_offhand) in [
                        (actor.equipment.main_hand.as_deref(), BoneId::RightArm, false),
                        (actor.equipment.off_hand.as_deref(), BoneId::LeftArm, true),
                    ] {
                        if let Some(item_id) = slot_item
                            && let Some(arm_bone) = bones.iter().find(|b| b.id == bone_id)
                        {
                            let norm = normalize_item_id(item_id);
                            if let Some(Some(mesh)) = self.item_preview_mesh_cache.get(&norm) {
                                let local_mat = held_item_local_matrix(
                                    &norm,
                                    mesh.bounds_min,
                                    mesh.bounds_max,
                                    is_offhand,
                                );
                                let world_mat = arm_bone.hand_socket_world_matrix() * local_mat;
                                push_transformed_item_mesh(
                                    &mut inject.extra_entity_verts,
                                    &mesh.verts,
                                    world_mat,
                                    cam_pos_f32,
                                );
                            }
                        }
                    }
                }
            }
        }

        // 5. Posed Blockbench `.bbmodel` / Built-in 3D Props
        let empty_overrides = BTreeMap::new();
        if self.state.horror_active {
            let h = &self.state.horror_engine;
            let outdoor_shade = match h.phase {
                HorrorPhase::TitleMenu => 0.46,
                HorrorPhase::ArrivalCinematic | HorrorPhase::Act1MoveBoxes => 0.92,
                HorrorPhase::Act2ExploreDusk => 0.90 - h.dusk_progress_01 * 0.45,
                HorrorPhase::SleepCinematic
                | HorrorPhase::Act3MidnightAttic
                | HorrorPhase::JumpscareCinematic
                | HorrorPhase::Ending => 0.34,
            };
            // 5-h1. Parked Arrival Sedan (`.bbmodel`)
            let car_cubes = self.horror_car_model.evaluate(
                h.car_position,
                Vec3::new(0.0, h.car_yaw_deg, 0.0),
                &empty_overrides,
            );
            push_bbmodel_shaded_cubes(
                &mut inject.extra_entity_verts,
                &mut inject.additive_verts,
                &car_cubes,
                white_uv,
                cam_pos_f32,
                None,
                outdoor_shade,
            );

            // 5-h1b. Contemporary Forest Cabin Furniture & Decor (`.bbmodel` assets)
            let indoor_shade = match h.phase {
                HorrorPhase::Act3MidnightAttic | HorrorPhase::JumpscareCinematic => 0.56,
                HorrorPhase::Act2ExploreDusk => 0.88 - h.dusk_progress_01 * 0.22,
                _ => 0.90,
            };
            for prop in h.interior_prop_placements() {
                let model = match prop.kind {
                    HorrorPropKind::CabinSofa => &self.horror_sofa_model,
                    HorrorPropKind::CoffeeTable => &self.horror_table_model,
                    HorrorPropKind::FloorLamp => &self.horror_lamp_model,
                    HorrorPropKind::WallPortrait => &self.horror_portrait_model,
                    HorrorPropKind::VintageRadio => &self.horror_radio_model,
                    HorrorPropKind::KitchenFridge => &self.horror_fridge_model,
                    HorrorPropKind::AtticMirror => &self.horror_mirror_model,
                };
                let mut cubes = model.evaluate(
                    prop.position,
                    Vec3::new(0.0, prop.yaw_deg, 0.0),
                    &empty_overrides,
                );
                if (prop.scale - 1.0).abs() > 1e-4 {
                    for c in &mut cubes {
                        let rel = c.world_matrix.w_axis.truncate() - prop.position;
                        c.world_matrix.w_axis = (prop.position + rel * prop.scale).extend(1.0);
                        c.size *= prop.scale;
                    }
                }
                // Pack Horizon entity light bytes `(sky_0..240) | ((block_0..240) << 8)` cleanly so
                // props stay warmly readable indoors and react dramatically to the GPU flashlight spotlight!
                let prop_light = if matches!(
                    h.phase,
                    HorrorPhase::Act3MidnightAttic | HorrorPhase::JumpscareCinematic
                ) {
                    Some(0x0000_5040)
                } else {
                    Some(0x0000_B0D0)
                };
                push_bbmodel_shaded_cubes(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &cubes,
                    white_uv,
                    cam_pos_f32,
                    prop_light,
                    indoor_shade,
                );
            }

            // 5-h2. Cardboard Moving Boxes (`.bbmodel`) — Outside Car & Stacked Inside (1st-person carry runs in native `hand` pass!)
            for b in &h.boxes {
                match b.location {
                    MovingBoxLocation::OutsideCar => {
                        let cubes = self.horror_box_model.evaluate(
                            b.position,
                            Vec3::new(0.0, b.yaw_deg, 0.0),
                            &empty_overrides,
                        );
                        push_bbmodel_shaded_cubes(
                            &mut inject.extra_entity_verts,
                            &mut inject.additive_verts,
                            &cubes,
                            white_uv,
                            cam_pos_f32,
                            None,
                            outdoor_shade,
                        );
                    }
                    MovingBoxLocation::PlacedInside(_) => {
                        let cubes = self.horror_box_model.evaluate(
                            b.position,
                            Vec3::new(0.0, b.yaw_deg, 0.0),
                            &empty_overrides,
                        );
                        push_bbmodel_shaded_cubes(
                            &mut inject.extra_entity_verts,
                            &mut inject.additive_verts,
                            &cubes,
                            white_uv,
                            cam_pos_f32,
                            None,
                            0.88,
                        );
                    }
                    MovingBoxLocation::CarriedFirstPerson => {
                        // Rendered cleanly in Horizon's sub-tick native first-person `hand` pass below!
                    }
                }
            }
            if is_play && h.carried_box_idx.is_some() {
                push_horror_drop_zone_marker(
                    &mut inject.additive_verts,
                    h.drop_zone_center,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                );
            }

            // 5-h3. Native Minecraft First-Person Hand Adaptation (`StudioFirstPersonMode::AdaptMinecraftHands`)!
            // Uses the player's ACTUAL Minecraft skin left/right arms in Horizon's exact sub-tick `hand` pass
            // (zero duplicate arms, zero 20 Hz walk-lag, zero wall-clipping!) for:
            //   - Two-handed animated cardboard box lifting & carrying (`moving_box.bbmodel`)
            //   - Right-handed heavy-duty tactical flashlight (`tactical_flashlight.bbmodel`)
            if is_play && h.phase.is_playable_first_person() {
                if h.carried_box_idx.is_some() {
                    let ease = 1.0 - (1.0 - h.carry_anim_01.clamp(0.0, 1.0)).powi(3);
                    let lift_y = -(1.0 - ease) * 0.44;
                    let lift_z = -(1.0 - ease) * 0.14;
                    let breathe_y = (self.elapsed_time * 1.9).sin() * 0.005;
                    let walk_bob_y =
                        (h.walk_bob_phase * 2.0).sin() * 0.014 * h.walk_speed_smooth;
                    let walk_sway_x = h.walk_bob_phase.sin() * 0.013 * h.walk_speed_smooth;

                    let box_scale = 0.66;
                    let box_pos = Vec3::new(
                        walk_sway_x,
                        -0.47 + lift_y + walk_bob_y + breathe_y,
                        -0.86 + lift_z,
                    );
                    let box_rot = Vec3::new(
                        -5.0 + (1.0 - ease) * 20.0,
                        walk_sway_x * 24.0,
                        -walk_sway_x * 32.0,
                    );
                    let mut box_cubes =
                        self.horror_box_model
                            .evaluate(box_pos, box_rot, &empty_overrides);
                    for c in &mut box_cubes {
                        let rel = c.world_matrix.w_axis.truncate() - box_pos;
                        c.world_matrix.w_axis = (box_pos + rel * box_scale).extend(1.0);
                        c.size *= box_scale;
                    }
                    let mut hand_verts = Vec::new();
                    let mut hand_emissive = Vec::new();
                    push_bbmodel_viewspace_hand_cubes(
                        &mut hand_verts,
                        &mut hand_emissive,
                        &box_cubes,
                        white_uv,
                        false,
                    );

                    let arm_pitch = -78.0 + (1.0 - ease) * 18.0;
                    let arm_y = -0.45 + lift_y + walk_bob_y + breathe_y;
                    let arm_z = -0.58 + lift_z;
                    inject.first_person_mode = StudioFirstPersonMode::AdaptMinecraftHands {
                        left_arm: Some(StudioFirstPersonArmPose {
                            visible: true,
                            translation: [-0.345 + walk_sway_x, arm_y, arm_z],
                            rotation_deg: [arm_pitch, -12.5 + walk_sway_x * 18.0, 6.0],
                            scale: [0.86, 1.0, 0.86],
                            z_rot_rad: -0.04,
                        }),
                        right_arm: Some(StudioFirstPersonArmPose {
                            visible: true,
                            translation: [0.345 + walk_sway_x, arm_y, arm_z],
                            rotation_deg: [arm_pitch, 12.5 + walk_sway_x * 18.0, -6.0],
                            scale: [0.86, 1.0, 0.86],
                            z_rot_rad: 0.04,
                        }),
                        extra_hand_verts: hand_verts,
                        extra_hand_additive_verts: hand_emissive,
                        bob_scale: 0.72,
                    };
                } else if h.flashlight_on || h.flashlight_equip_01 > 0.02 {
                    let eq = 1.0 - (1.0 - h.flashlight_equip_01.clamp(0.0, 1.0)).powi(3);
                    let raise_y = -(1.0 - eq) * 0.36;
                    let raise_pitch = -(1.0 - eq) * 24.0;
                    let breathe_y = (self.elapsed_time * 1.7).sin() * 0.004;
                    let fl_bob_y =
                        (h.walk_bob_phase * 2.0).sin() * 0.010 * h.walk_speed_smooth + breathe_y;
                    let fl_sway_x = h.walk_bob_phase.sin() * 0.011 * h.walk_speed_smooth;

                    let fl_scale = 0.96;
                    // Position the tactical flashlight cleanly perched inside/atop the right Minecraft fist
                    // with zero barrel-vs-hand clipping so the red switch, fins & bezel read crisply!
                    let fl_pos = Vec3::new(0.285 + fl_sway_x, -0.215 + raise_y + fl_bob_y, -0.74);
                    let fl_rot = Vec3::new(-5.0 + raise_pitch, 13.0, -4.0);
                    let mut fl_cubes =
                        self.horror_flashlight_model
                            .evaluate(fl_pos, fl_rot, &empty_overrides);
                    for c in &mut fl_cubes {
                        let rel = c.world_matrix.w_axis.truncate() - fl_pos;
                        c.world_matrix.w_axis = (fl_pos + rel * fl_scale).extend(1.0);
                        c.size *= fl_scale;
                    }
                    let mut hand_verts = Vec::new();
                    let mut hand_emissive = Vec::new();
                    push_bbmodel_viewspace_hand_cubes(
                        &mut hand_verts,
                        &mut hand_emissive,
                        &fl_cubes,
                        white_uv,
                        h.flashlight_on,
                    );

                    inject.first_person_mode = StudioFirstPersonMode::AdaptMinecraftHands {
                        left_arm: None,
                        right_arm: Some(StudioFirstPersonArmPose {
                            visible: true,
                            translation: [0.43 + fl_sway_x, -0.52 + raise_y + fl_bob_y, -0.45],
                            rotation_deg: [-70.0 + raise_pitch, 17.0, -6.0],
                            scale: [0.86, 1.0, 0.86],
                            z_rot_rad: 0.06,
                        }),
                        extra_hand_verts: hand_verts,
                        extra_hand_additive_verts: hand_emissive,
                        bob_scale: 0.90,
                    };
                } else {
                    inject.first_person_mode = StudioFirstPersonMode::Vanilla;
                }
            }

            // 5-h4. Eerie Distant Attic Silhouette watching from the attic gable window on the Title Screen!
            if h.phase == HorrorPhase::TitleMenu {
                let watcher_pos = h.base_pos() + Vec3::new(0.0, 10.7, 1.35);
                push_glitched_anomaly_bbmodel(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &self.horror_entity_model,
                    watcher_pos,
                    0.0,
                    0.22,
                    false,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                );
            }

            // 5-h5. Glitched Out-of-Reality Paranormal Entity (`.bbmodel`) in the Attic & Jumpscare!
            if h.entity_visible {
                let is_scare = h.phase == HorrorPhase::JumpscareCinematic;
                let ent_pos = h.jumpscare_entity_world_pos();
                let ent_yaw = if is_scare {
                    let d = h.jumpscare_player_eye - ent_pos;
                    d.x.atan2(d.z).to_degrees()
                } else {
                    h.entity_yaw_deg
                };
                push_glitched_anomaly_bbmodel(
                    &mut inject.extra_entity_verts,
                    &mut inject.additive_verts,
                    &self.horror_entity_model,
                    ent_pos,
                    ent_yaw,
                    h.entity_glitch_level,
                    is_scare,
                    self.elapsed_time,
                    white_uv,
                    cam_pos_f32,
                );
            }
        }
        // General project-level 1st-person held tactical flashlight viewmodel in Play Mode (`[T]` toggle)
        if !self.state.horror_active
            && is_play
            && self.state.custom_gameplay.flashlight_enabled
            && self.state.custom_gameplay.flashlight_on
            && !self.state.surfer_active
            && !self.state.doom_active
            && !self.state.fishing_active
            && !self.state.sidescroller_active
            && !self.state.dungeons_active
        {
            let breathe_y = (self.elapsed_time * 1.8).sin() * 0.005;
            let scared_tremor = if self.state.pov_horror.enabled
                && matches!(
                    self.state.pov_horror_runtime.phase,
                    studio_editor::ui::PovHorrorPhase::RevealLocked
                        | studio_editor::ui::PovHorrorPhase::TurnAndJumpscare
                ) {
                0.011
            } else {
                0.0
            };
            let trem_x = (self.elapsed_time * 43.0).sin() * scared_tremor;
            let trem_y = (self.elapsed_time * 51.0).cos() * scared_tremor;
            let fl_scale = 0.94;
            let fl_pos = Vec3::new(0.285 + trem_x, -0.22 + breathe_y + trem_y, -0.74);
            let fl_rot = Vec3::new(-5.0, 13.0, -4.0);
            let mut fl_cubes =
                self.horror_flashlight_model
                    .evaluate(fl_pos, fl_rot, &empty_overrides);
            for c in &mut fl_cubes {
                let rel = c.world_matrix.w_axis.truncate() - fl_pos;
                c.world_matrix.w_axis = (fl_pos + rel * fl_scale).extend(1.0);
                c.size *= fl_scale;
            }
            let mut hand_verts = Vec::new();
            let mut hand_emissive = Vec::new();
            push_bbmodel_viewspace_hand_cubes(
                &mut hand_verts,
                &mut hand_emissive,
                &fl_cubes,
                white_uv,
                true,
            );
            inject.first_person_mode = StudioFirstPersonMode::AdaptMinecraftHands {
                left_arm: None,
                right_arm: Some(StudioFirstPersonArmPose {
                    visible: true,
                    translation: [0.43, -0.52 + breathe_y, -0.45],
                    rotation_deg: [-70.0, 17.0, -6.0],
                    scale: [0.86, 1.0, 0.86],
                    z_rot_rad: 0.06,
                }),
                extra_hand_verts: hand_verts,
                extra_hand_additive_verts: hand_emissive,
                bob_scale: 0.92,
            };
        }

        let dark_bbmodel_scene = self.state.custom_gameplay.flashlight_enabled
            || (self.state.time_of_day >= 0.56 && self.state.time_of_day <= 0.94);
        let fl_inner_cos = 18.0_f32.to_radians().cos();
        let fl_outer_cos = 44.0_f32.to_radians().cos();
        for (idx, placed) in self.state.custom_models.iter().enumerate() {
            let (mut world_pos, mut world_rot_deg) = self
                .state
                .evaluate_custom_model_world_pose(idx, eval_time_s)
                .unwrap_or((placed.position, placed.rotation_deg));
            if is_play
                && self.state.pov_horror.enabled
                && !self.state.pov_horror.entity_model_name.is_empty()
                && placed
                    .model
                    .name
                    .eq_ignore_ascii_case(&self.state.pov_horror.entity_model_name)
            {
                if let Some(p_ov) = self.state.pov_horror_runtime.entity_pos_override {
                    world_pos = p_ov;
                }
                if let Some(r_ov) = self.state.pov_horror_runtime.entity_rot_override {
                    world_rot_deg = r_ov;
                }
            }
            let mut bone_trs: BTreeMap<String, studio_rigging::BoneTrsOverride> = BTreeMap::new();
            for (bname, btrack) in &placed.bone_tracks {
                bone_trs.insert(
                    bname.clone(),
                    studio_rigging::BoneTrsOverride {
                        position: btrack.sample_pos(eval_time_s),
                        rotation_deg: btrack.sample_rot(eval_time_s),
                        scale: btrack.sample_scale(eval_time_s),
                    },
                );
            }
            let scale = if placed.scale > 1e-4 {
                placed.scale
            } else {
                1.0
            };
            let cubes = placed
                .model
                .evaluate_trs(world_pos, world_rot_deg, scale, &bone_trs);
            let (bbmodel_light, bbmodel_shade) = if dark_bbmodel_scene {
                // Evaluate live directional flashlight cone illumination on each placed .bbmodel so
                // props & characters emerge dramatically out of pitch-black shadow when lit by the beam!
                let mut lit = 0.0_f32;
                if active_custom_flashlight {
                    let target_pt = world_pos + Vec3::new(0.0, 1.15 * scale, 0.0);
                    let to_model = target_pt - cam_pos_f32;
                    let dist = to_model.length().max(0.01);
                    if dist < 38.0 {
                        let cos_a = (to_model / dist).dot(main_cam_fwd);
                        let cone = ((cos_a - fl_outer_cos) / (fl_inner_cos - fl_outer_cos))
                            .clamp(0.0, 1.0);
                        let atten = (1.0 - (dist / 38.0).powf(1.35)).clamp(0.0, 1.0);
                        lit = (cone * atten * 1.35).clamp(0.0, 1.0);
                    }
                }
                let blk_byte = (42.0 + lit * 198.0).round().clamp(32.0, 240.0) as u32;
                let sky_byte = (36.0 + lit * 192.0).round().clamp(28.0, 240.0) as u32;
                let packed_light = (blk_byte << 8) | sky_byte;
                let shade = 0.42 + lit * 0.68;
                (Some(packed_light), shade)
            } else {
                (Some(0x0000_D0D0), 0.95)
            };
            push_bbmodel_shaded_cubes(
                &mut inject.extra_entity_verts,
                &mut inject.additive_verts,
                &cubes,
                white_uv,
                cam_pos_f32,
                bbmodel_light,
                bbmodel_shade,
            );
        }

        // 5a. Standalone 3D Minecraft Item Props (`state.item_props`) with evaluated Parenting &
        //     Attachment, optional bounce/spin animation, 2D/3D thickness, and gold selection frame!
        for (idx, prop) in self.state.item_props.iter().enumerate() {
            let (eval_pos, eval_rot_deg) = self
                .state
                .evaluate_item_prop_world_pose(idx, eval_time_s)
                .unwrap_or((prop.position, prop.rotation_deg));
            let bob_y = if prop.bounce {
                (self.elapsed_time * 3.0 + prop.id as f32 * 0.9).sin() * 0.12
            } else {
                0.0
            };
            let spin_rad = if prop.spin {
                (self.elapsed_time * 1.35 + prop.id as f32 * 0.7).rem_euclid(std::f32::consts::TAU)
            } else {
                0.0
            };
            let world_pos = eval_pos + Vec3::new(0.0, bob_y, 0.0);
            let rot_q = euler_deg_to_quat(eval_rot_deg) * Quat::from_rotation_y(spin_rad);
            let base_scale = prop.scale.clamp(0.05, 20.0);
            let scale_vec = if prop.is_3d {
                Vec3::splat(base_scale)
            } else {
                Vec3::new(base_scale, base_scale, (base_scale * 0.08).max(0.01))
            };
            let world_mat = Mat4::from_scale_rotation_translation(scale_vec, rot_q, world_pos);

            let norm = normalize_item_id(&prop.item_id);
            if let Some(Some(mesh)) = self.item_preview_mesh_cache.get(&norm) {
                push_transformed_item_mesh(
                    &mut inject.extra_entity_verts,
                    &mesh.verts,
                    world_mat,
                    cam_pos_f32,
                );
            } else {
                // Graceful fallback tinted cube when item mesh is unavailable
                push_entity_box_uv(
                    &mut inject.extra_entity_verts,
                    world_mat,
                    Vec3::splat(0.42),
                    cam_pos_f32,
                    [white_uv; 6],
                    pack_rgba8(0.96, 0.78, 0.24, 1.0),
                    crate::overlay_geometry::FULL_BRIGHT_LIGHT,
                );
            }

            if !is_play && self.state.selection == Selection::ItemProp(idx) {
                let box_ext = Vec3::splat((0.68 * base_scale).clamp(0.32, 4.0));
                push_wire_box(
                    &mut inject.debug_lines_on_top,
                    world_pos,
                    box_ext,
                    cam_pos_f32,
                    0xFFFF_D24A,
                    2.2,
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
                &evaluated_lights_for_gizmos,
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

            // Skeleton bones + optional onion skinning (respects NLA Strips + Override Layer)
            if self.state.overlays.show_skeleton && !self.state.surfer_active {
                for (actor_idx, actor) in self.state.sequence.actors.iter().enumerate() {
                    let (_parts, bones) = actor.evaluate_full_with_clips(
                        self.state.sequence.current_time as f32,
                        &self.state.clip_library,
                    );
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
                            let (parts, _) =
                                actor.evaluate_full_with_clips(t as f32, &self.state.clip_library);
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
                            let (parts, _) =
                                actor.evaluate_full_with_clips(t as f32, &self.state.clip_library);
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
                                // Real translucent 3D structure silhouette ghost (surface voxels, capped at 600)
                                let transformed_schem = schem.transformed(
                                    turns,
                                    self.state.voxel.schematic_flip_x,
                                    self.state.voxel.schematic_flip_z,
                                );
                                push_schematic_paste_ghost(
                                    &mut inject.additive_verts,
                                    &transformed_schem,
                                    hit.adjacent,
                                    white_uv,
                                    cam_pos_f32,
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

        // 6b. Active 3D Selection & Voxel Sculpt highlights — ALWAYS visible in Editor Mode even
        //     when decorative world gizmos (`show_gizmos`) are hidden AND under Iris/Complementary
        //     shader packs (using thin 3D entity edge frames in addition to debug lines).
        if !is_play {
            if let Selection::WorldBlock(sel_pos) = self.state.selection {
                let center = sel_pos.as_vec3() + Vec3::splat(0.5);
                push_wire_box(
                    &mut inject.debug_lines_on_top,
                    center,
                    Vec3::splat(1.03),
                    cam_pos_f32,
                    0xFF56_92E8,
                    3.0,
                );
                push_solid_block_outline_frame(
                    &mut inject.extra_entity_verts,
                    center,
                    Vec3::splat(1.035),
                    0.032,
                    pack_rgba8(0.36, 0.62, 0.96, 1.0),
                    white_uv,
                    cam_pos_f32,
                );
            } else if let Selection::LiveEntity(sel_id) = self.state.selection
                && let Some(ent) = self
                    .state
                    .telemetry
                    .entities
                    .iter()
                    .find(|e| e.id == sel_id)
            {
                let center = ent.pos + Vec3::new(0.0, 0.92, 0.0);
                let size = Vec3::new(0.88, 1.88, 0.88);
                push_wire_box(
                    &mut inject.debug_lines_on_top,
                    center,
                    size,
                    cam_pos_f32,
                    0xFF5B_C236,
                    2.6,
                );
                push_solid_block_outline_frame(
                    &mut inject.extra_entity_verts,
                    center,
                    size,
                    0.028,
                    pack_rgba8(0.38, 0.82, 0.34, 1.0),
                    white_uv,
                    cam_pos_f32,
                );
            }

            if self.state.voxel.is_sculpting()
                && let Some(hit) = self.state.voxel.hovered
            {
                let (cell, col_rgba, col_argb) = match self.state.voxel.tool {
                    VoxelEditTool::Place => (
                        hit.adjacent,
                        pack_rgba8(0.36, 0.84, 0.44, 1.0),
                        0xFF5C_D670,
                    ),
                    VoxelEditTool::Break => (
                        hit.block,
                        pack_rgba8(0.94, 0.34, 0.34, 1.0),
                        0xFFF0_5656,
                    ),
                    _ => (
                        hit.block,
                        pack_rgba8(0.38, 0.66, 0.98, 1.0),
                        0xFF60_A8FA,
                    ),
                };
                let center = cell.as_vec3() + Vec3::splat(0.5);
                push_wire_box(
                    &mut inject.debug_lines_on_top,
                    center,
                    Vec3::splat(1.02),
                    cam_pos_f32,
                    col_argb,
                    2.4,
                );
                push_solid_block_outline_frame(
                    &mut inject.extra_entity_verts,
                    center,
                    Vec3::splat(1.025),
                    0.024,
                    col_rgba,
                    white_uv,
                    cam_pos_f32,
                );
            }

            // 6c. 3D Smart Auto-Snap Highlight Reticle + Surface Normal Arrow
            if let Some(preview) = &self.state.auto_snap.preview {
                let (reticle_pos, half_ext, normal_opt) = match &preview.target {
                    AutoSnapTargetKind::PlacePainting {
                        support_cell,
                        facing,
                        ..
                    } => {
                        let f = facing.as_vec3();
                        let center = (*support_cell + *facing).as_vec3() + Vec3::splat(0.5) - f * 0.42;
                        let half = Vec3::new(
                            if facing.x != 0 { 0.08 } else { 0.52 },
                            0.52,
                            if facing.z != 0 { 0.08 } else { 0.52 },
                        );
                        (center, half, Some(f))
                    }
                    AutoSnapTargetKind::PlaceItemFrame {
                        support_cell,
                        facing,
                        ..
                    } => {
                        let f = facing.as_vec3();
                        let center = (*support_cell + *facing).as_vec3() + Vec3::splat(0.5) - f * 0.42;
                        let half = Vec3::new(
                            if facing.x != 0 { 0.08 } else { 0.42 },
                            if facing.y != 0 { 0.08 } else { 0.42 },
                            if facing.z != 0 { 0.08 } else { 0.42 },
                        );
                        (center, half, Some(f))
                    }
                    AutoSnapTargetKind::PlaceWallDecor { cell, .. } => (
                        cell.as_vec3() + Vec3::splat(0.5),
                        Vec3::splat(0.51),
                        self.state.hovered_world_block.map(|h| h.normal.as_vec3()),
                    ),
                    AutoSnapTargetKind::ActorEquipment { .. }
                    | AutoSnapTargetKind::LiveEntityEquipment { .. } => {
                        (preview.world_pos, Vec3::splat(0.45), None)
                    }
                    AutoSnapTargetKind::LiveItemFrame { .. } => {
                        (preview.world_pos, Vec3::splat(0.46), None)
                    }
                    AutoSnapTargetKind::SpawnItemProp { world_pos, .. } => (
                        *world_pos + Vec3::new(0.0, 0.28, 0.0),
                        Vec3::splat(0.30),
                        Some(Vec3::Y),
                    ),
                    AutoSnapTargetKind::PlaceArmorStand { world_pos, yaw } => {
                        let rad = yaw.to_radians();
                        let fwd = Vec3::new(-rad.sin(), 0.0, rad.cos());
                        (
                            *world_pos + Vec3::new(0.0, 0.95, 0.0),
                            Vec3::new(0.36, 0.95, 0.36),
                            Some(fwd),
                        )
                    }
                    AutoSnapTargetKind::InvalidSurface { .. } => {
                        (preview.world_pos, Vec3::splat(0.52), None)
                    }
                };
                push_auto_snap_reticle(
                    &mut inject.debug_lines_on_top,
                    reticle_pos,
                    half_ext,
                    normal_opt,
                    preview.is_valid,
                    cam_pos_f32,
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
        self.skin_atlas_gen = self.skin_atlas_gen.wrapping_add(1);
        self.ensure_vanilla_structures_scanned(bridge);
        self.refresh_mc_sound_catalog(bridge);
        self.refresh_phase2_catalogs(bridge, true);
        self.refresh_imported_mods_state();
        self.native_mod_assets.load_all(
            &egui_ctx,
            &self.config.project_root,
            &self.imported_mods_root(),
            bridge.resources_dir(),
        );
        self.state.native_mod_textures = self.native_mod_assets.texture_ids.clone();
        self.state.mc_default_bitmap_font = self.native_mod_assets.mc_default_font.clone();
        self.state.mod_bitmap_fonts = self.native_mod_assets.mod_fonts.clone();

        self.gpu = Some(GpuUiRuntime {
            surface,
            surface_config,
            egui_ctx,
            egui_state,
            egui_renderer,
            postfx_pool: PostFxPool::new(),
            entity_preview: None,
            schematic_preview: None,
            schematic_sprite_gen: 0,
            schematic_stage: None,
            schematic_stage_sprite_gen: 0,
            anim_stage: None,
            anim_stage_atlas_gen: 0,
            anim_stage_skin_gen: 0,
            viewport_textures: BTreeMap::new(),
            _block_icon_handle: Some(icon_handle),
            chat_snapshot_handles: Vec::new(),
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
            let raw = pack.to_string_lossy();
            if raw.eq_ignore_ascii_case("none") || raw.eq_ignore_ascii_case("off") {
                let _ = bridge.load_shader_pack(None);
                self.active_shader_pack_path = None;
                self.state.active_shader_label = "None (Vanilla PBR)".to_owned();
            } else {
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
        }
        if let Some(preset) = self.config.postfx_preset {
            self.state.cinematics.postfx = PostFxStack::from_preset(preset);
            self.state.cinematics.postfx.enabled = true;
            self.state.engine_overrides.cinematics_fx = true;
        }
        if self.config.demo_cinematics {
            self.apply_demo_cinematics_preset();
        }

        // Keep OS cursor unlocked & visible on startup, and sync Horizon's live audio mixer!
        self.play_cursor_captured = false;
        bridge.set_cursor_captured(false);
        self.sync_horizon_game_audio(bridge);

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
                self.dungeons_keys = DungeonsHeldKeys::default();
                bridge.clear_held_inputs();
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

            // Pine Hollow First-Person Horror Adventure Controls
            if self.state.horror_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                && !self.state.standalone_pause_open
            {
                match self.state.horror_engine.phase {
                    HorrorPhase::TitleMenu => {
                        if pressed && !repeat && matches!(code, KeyCode::Space | KeyCode::Enter) {
                            self.state
                                .pending_commands
                                .push(StudioCommand::StartHorrorRun);
                            return true;
                        }
                    }
                    HorrorPhase::ArrivalCinematic => {
                        if pressed && !repeat && matches!(code, KeyCode::Space | KeyCode::Enter) {
                            self.state
                                .pending_commands
                                .push(StudioCommand::HorrorSkipIntro);
                            return true;
                        }
                    }
                    HorrorPhase::Ending => {
                        if pressed
                            && !repeat
                            && matches!(code, KeyCode::Space | KeyCode::Enter | KeyCode::KeyR)
                        {
                            self.state
                                .pending_commands
                                .push(StudioCommand::RestartHorrorRun);
                            return true;
                        }
                    }
                    HorrorPhase::Act1MoveBoxes
                    | HorrorPhase::Act2ExploreDusk
                    | HorrorPhase::Act3MidnightAttic => match code {
                        KeyCode::KeyF | KeyCode::KeyE => {
                            if pressed && !repeat {
                                self.state
                                    .pending_commands
                                    .push(StudioCommand::HorrorInteract);
                            }
                            return true;
                        }
                        KeyCode::KeyT => {
                            if pressed && !repeat {
                                self.state
                                    .pending_commands
                                    .push(StudioCommand::HorrorToggleFlashlight);
                            }
                            return true;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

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

            // Minecraft Dungeons — Creeper Woods Authentic Diablo / ARPG Controls (Free OS Cursor!)
            if self.state.dungeons_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                && !self.state.standalone_pause_open
            {
                match self.state.dungeons_engine.phase {
                    DungeonsPhase::TitleMenu => {
                        if pressed && !repeat {
                            match code {
                                KeyCode::Space | KeyCode::Enter => {
                                    self.state.dungeons_engine.start_run();
                                    self.audio.play(StudioSfx::TriggerChime);
                                    return true;
                                }
                                KeyCode::KeyH => {
                                    let _ = self
                                        .state
                                        .dungeons_engine
                                        .apply_ui_action(DungeonsUiAction::OpenHeroSelect);
                                    self.state.dungeons_hero_preview_texture = None;
                                    self.audio.play(StudioSfx::UiClick);
                                    return true;
                                }
                                _ => {}
                            }
                        }
                    }
                    DungeonsPhase::HeroSelect => {
                        if pressed && !repeat {
                            match code {
                                KeyCode::ArrowLeft | KeyCode::KeyA => {
                                    let _ = self
                                        .state
                                        .dungeons_engine
                                        .apply_ui_action(DungeonsUiAction::CycleHero(-1));
                                    self.state.dungeons_hero_preview_texture = None;
                                    self.audio.play(StudioSfx::UiClick);
                                    return true;
                                }
                                KeyCode::ArrowRight | KeyCode::KeyD => {
                                    let _ = self
                                        .state
                                        .dungeons_engine
                                        .apply_ui_action(DungeonsUiAction::CycleHero(1));
                                    self.state.dungeons_hero_preview_texture = None;
                                    self.audio.play(StudioSfx::UiClick);
                                    return true;
                                }
                                KeyCode::Enter | KeyCode::Space | KeyCode::Escape => {
                                    self.state.dungeons_engine.phase =
                                        if self.state.dungeons_engine.elapsed_s > 0.01 {
                                            DungeonsPhase::Playing
                                        } else {
                                            DungeonsPhase::TitleMenu
                                        };
                                    self.audio.play(StudioSfx::TriggerChime);
                                    return true;
                                }
                                _ => {}
                            }
                        }
                    }
                    DungeonsPhase::InventoryOpen
                    | DungeonsPhase::CampShop { .. }
                    | DungeonsPhase::ControlsModal => {
                        if pressed && !repeat && matches!(code, KeyCode::KeyI | KeyCode::Tab) {
                            self.state.dungeons_engine.phase = DungeonsPhase::Playing;
                            self.audio.play(StudioSfx::UiClick);
                            return true;
                        }
                    }
                    DungeonsPhase::Victory | DungeonsPhase::Defeat => {
                        if pressed && !repeat && matches!(code, KeyCode::Enter | KeyCode::KeyR) {
                            self.state.dungeons_engine.reset_run();
                            self.audio.play(StudioSfx::TriggerChime);
                            return true;
                        }
                    }
                    DungeonsPhase::Playing => match code {
                        KeyCode::KeyW | KeyCode::ArrowUp => {
                            self.dungeons_keys.w = pressed;
                            return true;
                        }
                        KeyCode::KeyS | KeyCode::ArrowDown => {
                            self.dungeons_keys.s = pressed;
                            return true;
                        }
                        KeyCode::KeyA | KeyCode::ArrowLeft => {
                            self.dungeons_keys.a = pressed;
                            return true;
                        }
                        KeyCode::KeyD | KeyCode::ArrowRight => {
                            self.dungeons_keys.d = pressed;
                            return true;
                        }
                        KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                            self.dungeons_keys.shift = pressed;
                            return true;
                        }
                        KeyCode::Space => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.roll_pressed = true;
                            }
                            return true;
                        }
                        KeyCode::KeyE => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.potion_pressed = true;
                            }
                            return true;
                        }
                        KeyCode::Digit1 => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.artifact_pressed[0] = true;
                            }
                            return true;
                        }
                        KeyCode::Digit2 => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.artifact_pressed[1] = true;
                            }
                            return true;
                        }
                        KeyCode::Digit3 => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.artifact_pressed[2] = true;
                            }
                            return true;
                        }
                        KeyCode::KeyF => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.interact_pressed = true;
                            }
                            return true;
                        }
                        KeyCode::KeyI | KeyCode::Tab => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.toggle_inventory_pressed = true;
                            }
                            return true;
                        }
                        KeyCode::KeyJ => {
                            self.dungeons_keys.melee_key = pressed;
                            if pressed && !repeat {
                                self.dungeons_pending_input.melee_pressed = true;
                            }
                            return true;
                        }
                        KeyCode::KeyK => {
                            if pressed && !repeat {
                                self.dungeons_pending_input.ranged_pressed = true;
                            }
                            return true;
                        }
                        KeyCode::KeyM => {
                            if pressed && !repeat {
                                let _ = self
                                    .state
                                    .dungeons_engine
                                    .apply_ui_action(DungeonsUiAction::CycleMinimapCorner);
                                self.audio.play(StudioSfx::UiClick);
                            }
                            return true;
                        }
                        _ => {}
                    },
                }
            }

            // General project-level Play Mode tactical flashlight toggle (`[T]`) & POV Horror `[R]` restart
            if !self.state.horror_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                && self.state.pov_horror.enabled
            {
                if *code == KeyCode::KeyR
                    && self.state.pov_horror_runtime.phase == studio_editor::ui::PovHorrorPhase::Ended
                {
                    if pressed && !repeat {
                        self.state.pov_horror_runtime.restart_requested = true;
                        self.audio.play(StudioSfx::UiClick);
                    }
                    return true;
                }
                if self.state.pov_horror_runtime.is_input_locked()
                    && matches!(
                        code,
                        KeyCode::KeyW
                            | KeyCode::KeyA
                            | KeyCode::KeyS
                            | KeyCode::KeyD
                            | KeyCode::Space
                            | KeyCode::ShiftLeft
                            | KeyCode::ControlLeft
                    )
                {
                    return true;
                }
            }
            if !self.state.horror_active
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                && self.state.custom_gameplay.flashlight_enabled
                && *code == KeyCode::KeyT
            {
                if pressed && !repeat {
                    self.state.custom_gameplay.flashlight_on =
                        !self.state.custom_gameplay.flashlight_on;
                    self.audio.play(StudioSfx::UiClick);
                }
                return true;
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
                        || self.state.doom_active
                        || self.state.dungeons_active);
                let block_hotbar_keys = !creator_creative_override
                    && (effective_gm == PlayGamemode::CustomLocked
                        || self.state.surfer_active
                        || self.state.fishing_active
                        || self.state.sidescroller_active
                        || self.state.dungeons_active);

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

                // Stand up cleanly from an active mod furniture seat on Shift / Space / F
                if self.active_mod_seat.is_some()
                    && pressed
                    && !repeat
                    && matches!(
                        code,
                        KeyCode::ShiftLeft | KeyCode::ShiftRight | KeyCode::Space | KeyCode::KeyF
                    )
                {
                    self.dismount_active_mod_seat(bridge);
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
                            bridge.clear_held_inputs();
                        }
                    }
                    return true;
                }

                // Direct low-latency fighting/moveset combat keys in Play Mode (zero 120ms hook debounce!)
                // Active whenever no egui text input has focus and >= 1 actor has an active moveset binding.
                let egui_wants_kb = self
                    .gpu
                    .as_ref()
                    .is_some_and(|g| g.egui_ctx.egui_wants_keyboard_input());
                let has_moveset_actor = !self.state.actor_moveset_bindings.is_empty()
                    || self
                        .state
                        .actor_controllers
                        .values()
                        .any(|c| c.moveset_id.is_some());
                if has_moveset_actor
                    && !egui_wants_kb
                    && !self.state.standalone_pause_open
                    && !self.is_play_modal_open()
                    && !self.state.dungeons_active
                    && !self.state.surfer_active
                    && !self.state.doom_active
                    && !self.state.fishing_active
                    && !self.state.sidescroller_active
                    && !self.state.horror_active
                    && let Some(combat_input) = match code {
                        KeyCode::KeyJ => Some(CombatInput::LightAttack),
                        KeyCode::KeyK => Some(CombatInput::HeavyAttack),
                        KeyCode::KeyL => Some(CombatInput::Special),
                        KeyCode::KeyG => Some(CombatInput::Guard),
                        KeyCode::KeyU => Some(CombatInput::Dodge),
                        _ => None,
                    }
                {
                    let mut bound_actors: BTreeMap<String, String> =
                        self.state.actor_moveset_bindings.clone();
                    for (actor_name, ctrl) in &self.state.actor_controllers {
                        if let Some(ms_id) = &ctrl.moveset_id {
                            bound_actors
                                .entry(actor_name.clone())
                                .or_insert_with(|| ms_id.clone());
                        }
                    }
                    for (actor_name, ms_id) in bound_actors {
                        if let Some(ms) = self.state.moveset_library.find(&ms_id) {
                            let ctrl = self
                                .state
                                .actor_controllers
                                .entry(actor_name)
                                .or_insert_with(|| ActorAnimController::with_moveset(ms));
                            if ctrl.moveset_id.as_deref() != Some(ms.id.as_str()) {
                                ctrl.set_moveset(ms);
                            }
                            if pressed && !repeat {
                                let _ =
                                    ctrl.send_input(combat_input, ms, &self.state.clip_library);
                            } else if !pressed && combat_input == CombatInput::Guard {
                                ctrl.release_guard(ms);
                            }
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
                        // Close Minecraft Dungeons modal (Inventory / Camp Shop / Controls) first on Esc!
                        if self.state.dungeons_active
                            && matches!(
                                self.state.dungeons_engine.phase,
                                DungeonsPhase::InventoryOpen
                                    | DungeonsPhase::CampShop { .. }
                                    | DungeonsPhase::ControlsModal
                            )
                        {
                            self.state.dungeons_engine.phase = DungeonsPhase::Playing;
                            self.audio.play(StudioSfx::UiClick);
                            return true;
                        }
                        // Close in-game RPG Inventory / Shop or Mod BlockEntity overlay first on Esc!
                        if self.state.active_mod_overlay.is_some() {
                            self.close_active_mod_overlay(bridge);
                            return true;
                        }
                        if self.state.rpg_inventory_open || self.state.rpg_active_shop.is_some() {
                            self.state.rpg_inventory_open = false;
                            self.state.rpg_active_shop = None;
                            return true;
                        }
                        if self.state.standalone_mode {
                            if self.play_cursor_captured {
                                self.play_cursor_captured = false;
                                bridge.set_cursor_captured(false);
                                bridge.clear_held_inputs();
                                self.state.standalone_pause_open = true;
                            } else {
                                self.state.standalone_pause_open = !self.state.standalone_pause_open;
                                if self.state.standalone_pause_open {
                                    bridge.clear_held_inputs();
                                }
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

        // 3b-h. Pine Hollow Right-Click Interaction (carry boxes, open doors, read clues, sleep — never place blocks!)
        if self.state.horror_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.horror_engine.phase.is_playable_first_person()
            && self.play_cursor_captured
            && !self.state.standalone_pause_open
            && let WindowEvent::MouseInput {
                state: btn_state,
                button: MouseButton::Right,
                ..
            } = event
        {
            if *btn_state == ElementState::Pressed {
                self.state
                    .pending_commands
                    .push(StudioCommand::HorrorInteract);
            }
            return true;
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

        // 3c-2. Minecraft Dungeons 3D Hero Selector MouseWheel Scrolling in Dark Forest Glade!
        if self.state.dungeons_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.dungeons_engine.phase == DungeonsPhase::HeroSelect
            && !self.state.standalone_pause_open
            && let WindowEvent::MouseWheel { delta, .. } = event
        {
            let y = match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 36.0,
            };
            if y.abs() > 0.05 && self.dungeons_hero_scroll_cooldown <= 0.0 {
                let dir = if y > 0.0 { -1 } else { 1 };
                let _ = self
                    .state
                    .dungeons_engine
                    .apply_ui_action(DungeonsUiAction::CycleHero(dir));
                self.state.dungeons_hero_preview_texture = None;
                self.dungeons_hero_scroll_cooldown = 0.14;
                self.audio.play(StudioSfx::UiClick);
            }
            return true;
        }

        // 3d. Minecraft Dungeons Isometric ARPG Mouse Input (Click-to-Move, Melee, NPC/Chest Interact, RMB Bow & Wheel Zoom)
        if self.state.dungeons_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.dungeons_engine.phase == DungeonsPhase::Playing
            && !self.state.standalone_pause_open
        {
            let ppp = window.scale_factor().max(0.5);
            let logical_pos = egui::pos2(
                (self.cursor_pos_px[0] / ppp) as f32,
                (self.cursor_pos_px[1] / ppp) as f32,
            );
            let in_viewport = self.state.primary_viewport().screen_rect.contains(logical_pos);
            let over_foreground_hud = self.gpu.as_ref().is_some_and(|g| {
                g.egui_ctx
                    .layer_id_at(logical_pos)
                    .is_some_and(|lid| lid.order >= egui::Order::Foreground)
            });

            match event {
                WindowEvent::MouseInput {
                    state: btn_state,
                    button: MouseButton::Left,
                    ..
                } => {
                    let pressed = *btn_state == ElementState::Pressed;
                    if !pressed {
                        self.dungeons_keys.lmb = false;
                    } else if in_viewport && !over_foreground_hud {
                        self.dungeons_keys.lmb = true;
                        if let Some(hit) = self.raycast_dungeons_ground(&window) {
                            self.state.dungeons_engine.aim_world_pos = Some(hit);
                            let hero_pos = self.state.dungeons_engine.player_pos;

                            if self.dungeons_keys.shift {
                                // Diablo-style Shift + LMB: attack in place toward cursor!
                                self.dungeons_pending_input.melee_pressed = true;
                            } else if let Some(enemy_pos) = self
                                .state
                                .dungeons_engine
                                .enemies
                                .iter()
                                .filter(|e| e.alive)
                                .min_by(|a, b| {
                                    let da = Vec2::new(a.pos.x - hit.x, a.pos.z - hit.z).length_squared();
                                    let db = Vec2::new(b.pos.x - hit.x, b.pos.z - hit.z).length_squared();
                                    da.total_cmp(&db)
                                })
                                .filter(|e| Vec2::new(e.pos.x - hit.x, e.pos.z - hit.z).length() <= 2.2)
                                .map(|e| e.pos)
                            {
                                self.state.dungeons_engine.aim_world_pos = Some(enemy_pos);
                                self.state.dungeons_engine.spawn_click_marker(
                                    enemy_pos,
                                    DungeonsClickMarkerKind::AttackTarget,
                                    false,
                                );
                                self.dungeons_pending_input.melee_pressed = true;
                                let hero_dist = Vec2::new(
                                    enemy_pos.x - hero_pos.x,
                                    enemy_pos.z - hero_pos.z,
                                )
                                .length();
                                if hero_dist > 3.4 {
                                    self.dungeons_pending_input.click_move_target = Some(enemy_pos);
                                }
                            } else if let Some((npc_kind, npc_pos)) = self
                                .state
                                .dungeons_engine
                                .npcs
                                .iter()
                                .min_by(|a, b| {
                                    let da = Vec2::new(a.pos.x - hit.x, a.pos.z - hit.z).length_squared();
                                    let db = Vec2::new(b.pos.x - hit.x, b.pos.z - hit.z).length_squared();
                                    da.total_cmp(&db)
                                })
                                .filter(|n| Vec2::new(n.pos.x - hit.x, n.pos.z - hit.z).length() <= 3.8)
                                .map(|n| (n.kind, n.pos))
                            {
                                self.state.dungeons_engine.spawn_click_marker(
                                    npc_pos,
                                    DungeonsClickMarkerKind::InteractTarget,
                                    false,
                                );
                                let hero_dist = Vec2::new(
                                    npc_pos.x - hero_pos.x,
                                    npc_pos.z - hero_pos.z,
                                )
                                .length();
                                if hero_dist <= 3.8 {
                                    self.state.dungeons_engine.phase = DungeonsPhase::CampShop {
                                        vendor: npc_kind.vendor_kind(),
                                    };
                                    self.dungeons_keys.lmb = false;
                                    self.audio.play(StudioSfx::DialogueBlip);
                                } else {
                                    self.dungeons_pending_input.click_move_target = Some(npc_pos);
                                }
                            } else if let Some(chest_pos) = self
                                .state
                                .dungeons_engine
                                .chests
                                .iter()
                                .filter(|c| !c.opened)
                                .min_by(|a, b| {
                                    let da = Vec2::new(a.pos.x - hit.x, a.pos.z - hit.z).length_squared();
                                    let db = Vec2::new(b.pos.x - hit.x, b.pos.z - hit.z).length_squared();
                                    da.total_cmp(&db)
                                })
                                .filter(|c| Vec2::new(c.pos.x - hit.x, c.pos.z - hit.z).length() <= 3.0)
                                .map(|c| c.pos)
                            {
                                self.state.dungeons_engine.spawn_click_marker(
                                    chest_pos,
                                    DungeonsClickMarkerKind::InteractTarget,
                                    false,
                                );
                                let hero_dist = Vec2::new(
                                    chest_pos.x - hero_pos.x,
                                    chest_pos.z - hero_pos.z,
                                )
                                .length();
                                if hero_dist <= 3.1 {
                                    self.dungeons_pending_input.interact_pressed = true;
                                } else {
                                    self.dungeons_pending_input.click_move_target = Some(chest_pos);
                                }
                            } else {
                                self.dungeons_pending_input.click_move_target = Some(hit);
                                self.state.dungeons_engine.spawn_click_marker(
                                    hit,
                                    DungeonsClickMarkerKind::WalkGround,
                                    false,
                                );
                                self.dungeons_drag_marker_cooldown = 0.24;
                            }
                        }
                        return true;
                    }
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } if in_viewport && !over_foreground_hud => {
                    if let Some(hit) = self.raycast_dungeons_ground(&window) {
                        self.state.dungeons_engine.aim_world_pos = Some(hit);
                    }
                    self.dungeons_pending_input.ranged_pressed = true;
                    return true;
                }
                WindowEvent::MouseWheel { delta, .. } if in_viewport && !over_foreground_hud => {
                    let y = match delta {
                        MouseScrollDelta::LineDelta(_, y) => *y,
                        MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 36.0,
                    };
                    if y.abs() > 0.01 {
                        self.state.engine_overrides.iso_distance =
                            (self.state.engine_overrides.iso_distance - y * 1.1).clamp(9.0, 24.0);
                        self.state.dungeons_engine.camera_zoom = 1.0;
                    }
                    return true;
                }
                _ => {}
            }
        }

        // 4. Play Mode input routing -> forward straight to REAL `horizon-client` Minecraft 26.3
        let studio_modal_open = self.is_play_modal_open();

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

        let studio_modal_open = self.is_play_modal_open();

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

        // 0. Whenever ANY Studio modal opens during Play Mode (even from UI/scripts/RPC), release
        //    Horizon's held movement keys & mouse capture immediately so the player never runs
        //    endlessly in the background behind the modal!
        if self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
            let modal_now = self.is_play_modal_open();
            if modal_now && !self.prev_play_modal_open {
                self.play_cursor_captured = false;
                bridge.set_cursor_captured(false);
                bridge.clear_held_inputs();
            }
            self.prev_play_modal_open = modal_now;
        } else {
            self.prev_play_modal_open = false;
        }

        // 1. Sync newly opened world & complete pending showcase stamping
        self.sync_newly_opened_world(bridge);

        // 1a. Poll external ACP agent, AI Chat actions, and localhost 15-tool RPC/MCP Control Server
        self.poll_acp_and_control_bridge(bridge);

        // 1b. Publish lock-free Play Mode Vanilla Restriction Policy (Villager trading, containers, etc.)
        StudioHooks::set_restriction_policy(
            self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon,
            &self.state.engine_overrides,
        );
        if bridge.is_in_world() {
            if bridge.is_loading_overlay_active() || bridge.is_shader_pack_loading() {
                self.pack_settled_frames = 0;
            } else {
                self.pack_settled_frames = self.pack_settled_frames.saturating_add(1);
                self.in_world_frames = self.in_world_frames.saturating_add(1);
            }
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

        // 1c. Apply optional `--schematic-index <N>` & `--phase2-verify-demo` independently of
        //     `--workbench-category` / `--workbench-tab` so flags compose cleanly!
        if !self.schematic_index_applied
            && self.world_camera_initialized
            && self.in_world_frames >= 10
        {
            self.schematic_index_applied = true;
            if let Some(idx) = self.config.schematic_index
                && !self.state.schematics.items.is_empty()
            {
                let clamped = idx.min(self.state.schematics.items.len() - 1);
                self.state.schematics.selected = Some(clamped);
                self.state.schematic_preview.needs_render = true;
            }
        }

        // 1d. Ensure lazy Vanilla MC 26.3 structure index is scanned and apply Phase 3
        //     Schematic Studio CLI verification flags after `--schematic-index` settles.
        self.ensure_vanilla_structures_scanned(bridge);
        if !self.schematic_studio_cli_applied
            && self.schematic_index_applied
            && self.world_camera_initialized
            && self.in_world_frames >= 15
        {
            self.schematic_studio_cli_applied = true;
            if let Some(query) = self.config.load_vanilla_structure.clone() {
                if let Some(entry_path) = find_vanilla_structure_entry(
                    &self.state.schematic_studio.vanilla_structures,
                    &query,
                )
                .map(|e| e.path.clone())
                {
                    self.load_vanilla_structure_from_path(
                        &entry_path,
                        self.config.open_schematic_studio_on_settle,
                    );
                } else {
                    eprintln!(
                        "[studio-engine] No vanilla structure matched `--load-vanilla-structure {query}` ({} scanned)",
                        self.state.schematic_studio.vanilla_structures.len()
                    );
                    self.state.status_message =
                        format!("No vanilla structure matched '{query}'");
                    if self.config.open_schematic_studio_on_settle {
                        sync_studio_to_selected_schematic(&mut self.state);
                    }
                }
            } else if self.config.has_schematic_studio_cli() {
                sync_studio_to_selected_schematic(&mut self.state);
            }

            if self.config.has_schematic_studio_cli() {
                if let Some(mode) = self.config.schematic_layer_mode {
                    self.state.schematic_studio.layer_mode = mode;
                }
                if let Some(layer) = self.config.schematic_layer {
                    let max_y = self
                        .state
                        .schematics
                        .selected_schematic()
                        .map(|s| s.size[1].saturating_sub(1))
                        .unwrap_or(0);
                    self.state.schematic_studio.active_layer = layer.min(max_y);
                }
                if let Some(block) = self.config.schematic_highlight.clone() {
                    self.state.schematic_studio.highlighted_material = Some(block);
                }
                if self.config.schematic_all_layers {
                    self.state.schematic_studio.all_layers_modal_open = true;
                }
                if let Some(voxel) = self.config.schematic_select_voxel {
                    self.state.schematic_studio.selected_voxel = Some(voxel);
                }
                if let Some((a, b)) = self.config.schematic_subarea {
                    self.state.schematic_studio.subarea_a = Some(a);
                    self.state.schematic_studio.subarea_b = Some(b);
                }
                self.state.schematic_studio.needs_render = true;
                if self.config.open_schematic_studio_on_settle {
                    self.state.pending_open_schematic_studio = true;
                }
            }
        }
        if self.config.phase2_verify_demo
            && !self.phase2_demo_applied
            && self.world_camera_initialized
            && self.pending_showcase.is_none()
            && self.in_world_frames >= 25
        {
            self.phase2_demo_applied = true;
            self.stage_phase2_verify_demo(bridge);
        }

        // 1e. Apply Phase 4 Animation Stage / Clip Studio / Moveset / NLA CLI verification flags
        if !self.anim_stage_cli_applied
            && self.world_camera_initialized
            && self.in_world_frames >= 15
        {
            self.anim_stage_cli_applied = true;
            if self.config.has_anim_stage_cli() {
                let target_mode = if let Some(mode) = self.config.animate_mode {
                    mode
                } else if self.config.moveset_demo_combo {
                    AnimateStageMode::Moveset
                } else if self.config.demo_nla_scene {
                    AnimateStageMode::Scene
                } else {
                    AnimateStageMode::ClipStudio
                };

                self.state.forced_workspace = Some(Workspace::Animate);
                self.state.set_workspace(Workspace::Animate);
                self.state.anim_stage.mode = target_mode;
                self.state.anim_stage.frame_for_mode();

                if let Some(cid) = self.config.clip_id.as_deref() {
                    let resolved = self
                        .state
                        .clip_library
                        .find(cid)
                        .map(|c| c.id.clone())
                        .unwrap_or_else(|| cid.to_owned());
                    self.state.anim_stage.selected_clip_id = resolved;
                    self.state.anim_stage.selected_window_id = None;
                    self.state.anim_stage.selected_notify_id = None;
                    self.state.anim_stage.needs_render = true;
                }

                if let Some(raw_kind) = self.config.clip_mob_kind.as_deref() {
                    let trimmed = raw_kind.trim().to_ascii_lowercase();
                    let norm_kind = if trimmed.contains(':') {
                        trimmed
                    } else {
                        format!("minecraft:{trimmed}")
                    };
                    self.state.anim_stage.preview_mob_kind = norm_kind.clone();
                    let active_id = self
                        .state
                        .anim_stage
                        .active_clip(&self.state.clip_library)
                        .map(|c| c.id.clone());
                    if let Some(id) = active_id
                        && let Some(clip) = self.state.clip_library.find_mut(&id)
                    {
                        clip.target = ClipTargetKind::McMob {
                            kind: norm_kind.clone(),
                        };
                    }
                    // Auto-frame taller MC 26.3 mobs (e.g. Warden / Iron Golem) cleanly head-to-toe
                    if let Some((_, bmin, bmax)) =
                        bridge.entity_posed_mesh(&norm_kind, StudioMobPose::default())
                    {
                        let height = (bmax[1] - bmin[1]).abs();
                        if height.is_finite() && height > 2.2 {
                            self.state.anim_stage.target = Vec3::new(0.0, height * 0.50, 0.0);
                            self.state.anim_stage.distance = (height * 1.95).clamp(3.8, 9.0);
                        }
                    }
                    self.state.anim_stage.needs_render = true;
                }

                if let Some(t) = self.config.clip_time_s {
                    let dur = self
                        .state
                        .anim_stage
                        .active_clip(&self.state.clip_library)
                        .map_or(1.0, |c| c.duration_s.max(0.01));
                    self.state.anim_stage.clip_time_s = t.clamp(0.0, dur);
                    self.state.anim_stage.playing = false;
                    self.state.anim_stage.tick_stage(
                        0.0,
                        &self.state.moveset_library,
                        &self.state.clip_library,
                    );
                    self.state.anim_stage.needs_render = true;
                }

                if self.config.moveset_demo_combo {
                    run_moveset_demo_combo(
                        &mut self.state.anim_stage,
                        &self.state.moveset_library,
                        &self.state.clip_library,
                    );
                }

                if self.config.demo_nla_scene {
                    stage_demo_nla_scene(&mut self.state, self.config.seek_time_s.is_some());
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
            } else if self.config.workbench_category.is_some()
                || self.config.open_workbench_drawer_on_settle
            {
                self.auto_demo_triggered = true;
                if let Some(cat_str) = self.config.workbench_category.as_deref()
                    && let Some(cat) = parse_workbench_category(cat_str)
                {
                    self.state.workbench.category = cat;
                }
                if self.config.open_workbench_drawer_on_settle {
                    self.state.workbench.drawer_open = true;
                }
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
            if let LogicEvent::Custom { name, payload } = &ev
                && name == "block.used"
                && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
                && self.mod_interact_cooldown_s <= 0.0
                && let (
                    Some(studio_logic::Value::Number(bx)),
                    Some(studio_logic::Value::Number(by)),
                    Some(studio_logic::Value::Number(bz)),
                ) = (payload.get("x"), payload.get("y"), payload.get("z"))
            {
                let cell = IVec3::new(*bx as i32, *by as i32, *bz as i32);
                if self
                    .trigger_mod_block_interaction(
                        bridge,
                        cell,
                        self.modifiers.shift_key(),
                        true,
                        true,
                    )
                    .is_some()
                {
                    self.mod_interact_cooldown_s = 0.14;
                }
            }
            self.state.dispatch_live_mc_event(ev);
        }

        // 4. Sync live Horizon telemetry, Phase 2 catalogs & flush frame-budgeted streaming block queue
        if (!self.item_catalog_synced || !self.painting_variants_synced)
            && self.frame_counter.is_multiple_of(15)
        {
            self.refresh_phase2_catalogs(bridge, false);
        }
        self.sync_telemetry(bridge);
        self.flush_pending_block_edits(bridge, 260);

        // 5. Step Minecraft Surfer, DOOMCRAFT, Riverfront Fishing, Side-Scroller 2D, Minecraft Dungeons, Physics, Transitions & Audio music
        self.step_surfer_runtime(bridge, safe_dt);
        self.step_doom_runtime(bridge, safe_dt);
        self.step_fishing_runtime(bridge, safe_dt);
        self.step_sidescroller_runtime(bridge, safe_dt);
        self.step_dungeons_runtime(bridge, safe_dt);
        self.step_horror_runtime(bridge, safe_dt);
        self.step_physics_runtime(bridge, safe_dt);
        self.step_realtime_transitions(bridge, safe_dt);
        self.step_narrative_play_runtime(bridge);
        self.step_mod_behaviors_runtime(bridge, safe_dt);
        self.sync_audio_music_mode();

        // 6. Deterministic timeline scrubbing when an offline ExportJob or `--seek-time` is active
        if let Some(seek_t) = self.config.seek_time_s
            && !self.seek_time_applied
            && self.in_world_frames >= 20
        {
            self.seek_time_applied = true;
            self.state.sequence.current_time = seek_t.clamp(0.0, self.state.sequence.duration);
            self.state.sequence.playing = false;
            self.state.primary_viewport_mut().camera_binding =
                ViewportCameraBinding::DirectorTimeline;
        }
        if let Some(job) = &mut self.export_job {
            self.state.sequence.current_time =
                job.current_time_seconds(self.state.sequence.duration);
            job.waiting_readback = true;
        } else {
            self.state.advance_playback(f64::from(safe_dt));
        }

        // 6b. Synchronize bidirectional trap floor break/restore for Cave Fall Short
        self.step_cave_fall_runtime(bridge);
        // 6b2. Advance 1st-person POV Found-Footage Horror sequence when active in Play Mode
        self.step_pov_horror_runtime(bridge, safe_dt);
        // 6c. Synchronize async audio decoding, legal local MC sound importer & multi-track timeline playback
        self.sync_audio_timeline_and_assets(bridge);

        // 7. Advance Studio logic/scripts/narrative runtime
        self.state.tick_runtime(safe_dt);
        self.state.tick_narrative();

        // 8. Update raycast surface hit (powers both voxel sculpting & right-click Insert Here)
        self.update_voxel_hover(bridge);

        // 9. Execute all queued StudioCommands against live Horizon
        self.process_commands(bridge);

        // 9b. Reload any persisted `.bbmodel` placements restored from project sidecar
        if !self.state.pending_placed_models_reload.is_empty() {
            let pending = std::mem::take(&mut self.state.pending_placed_models_reload);
            for rec in pending {
                let candidate = PathBuf::from(&rec.source_path);
                let resolved = if candidate.is_absolute() {
                    candidate
                } else {
                    self.config.project_root.join(&candidate)
                };
                if let Ok(mut model) = studio_rigging::CustomModel::load_bbmodel(&resolved) {
                    if !rec.name.trim().is_empty() {
                        model.name = rec.name;
                    }
                    let has_tex = model.embedded_texture.is_some();
                    let idx = self.state.custom_models.len();
                    self.state.custom_models.push(studio_editor::ui::PlacedModel {
                        model,
                        position: Vec3::from_array(rec.position),
                        rotation_deg: Vec3::from_array(rec.rotation_deg),
                        scale: if rec.scale > 1e-4 { rec.scale } else { 1.0 },
                        source_path: Some(rec.source_path),
                        texture_slot: None,
                        parent_track: studio_timeline::ParentConstraintTrack::default(),
                        transform_track: rec.transform_track,
                        bone_tracks: rec.bone_tracks,
                    });
                    if has_tex {
                        self.state
                            .pending_commands
                            .push(StudioCommand::UploadBbModelTexture(idx));
                    }
                }
            }
        }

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
        // Subtle impact flash / vignette when stumbling in Surfer or taking damage in Dungeons
        if self.state.surfer_active && self.state.surfer_engine.hit_flash > 0.01 {
            base_postfx.vignette = (base_postfx.vignette + self.state.surfer_engine.hit_flash * 0.55).min(0.95);
            base_postfx.flash_white = (self.state.surfer_engine.hit_flash * 0.18).min(0.25);
        }
        if self.state.horror_active
            && self.state.runtime_mode == StudioRuntimeMode::PlayInHorizon
            && self.state.horror_engine.flashlight_on
            && self.state.horror_engine.phase.is_playable_first_person()
        {
            let fl_flicker = if self.state.horror_engine.entity_glitch_level > 0.35
                && (self.elapsed_time * 34.0).sin() > 0.78
            {
                0.35
            } else {
                1.0
            };
            base_postfx.flashlight_beam = 0.85 * fl_flicker;
        } else if self.state.dungeons_active && self.state.dungeons_engine.hurt_flash > 0.01 {
            base_postfx.vignette =
                (base_postfx.vignette + self.state.dungeons_engine.hurt_flash * 0.48).min(0.92);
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
                        && !bridge.is_loading_overlay_active()
                        && vp.show_postfx
                        && (self.state.cinematics.postfx.enabled
                            || (self.state.surfer_active
                                && self.state.surfer_engine.hit_flash > 0.01)
                            || (self.state.dungeons_active
                                && self.state.dungeons_engine.hurt_flash > 0.01));
                    params.fade_black = if bridge.is_loading_overlay_active() {
                        0.0
                    } else {
                        params.fade_black.max(self.state.screen_fade_black)
                    };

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

        // 1b. Real GPU Minecraft 26.3 Entity Previews & Lazy Cached Library Thumbnails
        if let (Some(gpu), Some(renderer)) = (&mut self.gpu, bridge.renderer())
            && gpu.entity_preview.is_none()
            && let Some(atlas_tex) = renderer.entity_atlas_texture()
        {
            gpu.entity_preview = Some(EntityPreviewPass::new(
                &renderer.device,
                &renderer.queue,
                atlas_tex,
                &mut gpu.egui_renderer,
            ));
        }

        let preview_ready = self
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.entity_preview.is_some());

        if preview_ready {
            // Primary Interactive Entity Preview (`Entity Library`)
            if let Some((id, yaw, pitch)) = self.state.entity_preview_request.take() {
                let (mesh_opt, override_rgba) = self.resolve_entity_preview_mesh(bridge, &id);
                if let (Some(mesh), Some(gpu)) = (mesh_opt, &mut self.gpu)
                    && let Some(pass) = &mut gpu.entity_preview
                {
                    let ov = override_rgba
                        .as_ref()
                        .map(|(px, w, h)| (px.as_slice(), *w, *h));
                    let tid = pass.render_preview(&device, &queue, &mesh, yaw, pitch, ov);
                    self.state.entity_preview_texture = tid;
                    self.state.entity_preview_is_real_gpu = tid.is_some();
                } else {
                    self.state.entity_preview_is_real_gpu = false;
                }
            }

            // Secondary Hero Preview (`Minecraft Dungeons` Gear Inventory)
            if let Some((id, yaw, pitch)) = self.state.dungeons_hero_preview_request.take() {
                let (mesh_opt, override_rgba) = self.resolve_entity_preview_mesh(bridge, &id);
                if let (Some(mesh), Some(gpu)) = (mesh_opt, &mut self.gpu)
                    && let Some(pass) = &mut gpu.entity_preview
                {
                    let ov = override_rgba
                        .as_ref()
                        .map(|(px, w, h)| (px.as_slice(), *w, *h));
                    let tid =
                        pass.render_secondary_preview(&device, &queue, &mesh, yaw, pitch, ov);
                    self.state.dungeons_hero_preview_texture = tid;
                }
            }

            // Lazy Cached Card Thumbnails (drain up to 6 queued entity IDs per frame, <0.3 ms/frame)
            let mut thumb_budget = 0usize;
            while thumb_budget < 6 && !self.state.entity_thumbnail_requests.is_empty() {
                let id = self.state.entity_thumbnail_requests.remove(0);
                if self.state.entity_thumbnail_textures.contains_key(&id) {
                    continue;
                }
                let (mesh_opt, override_rgba) = self.resolve_entity_preview_mesh(bridge, &id);
                if let (Some(mesh), Some(gpu)) = (mesh_opt, &mut self.gpu)
                    && let Some(pass) = &mut gpu.entity_preview
                {
                    let ov = override_rgba
                        .as_ref()
                        .map(|(px, w, h)| (px.as_slice(), *w, *h));
                    if let Some(tid) = pass.render_thumbnail(
                        &device,
                        &queue,
                        &mut gpu.egui_renderer,
                        &id,
                        &mesh,
                        ov,
                    ) {
                        self.state.entity_thumbnail_textures.insert(id, tid);
                    }
                }
                thumb_budget += 1;
            }
        }

        // 1c. Real GPU Minecraft 26.3 Structure Previews, Schematic Studio Stage, Animation Stage & 3D Item Previews
        self.update_schematic_preview_pass(bridge, &device, &queue);
        self.update_schematic_stage_pass(bridge, &device, &queue);
        self.update_animation_stage_pass(bridge, &device, &queue);
        self.update_item_preview_pass(bridge, &device, &queue);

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

        // 4b. Optional AI Chat / ACP live viewport PNG snapshot readback
        let mut finish_chat_snapshot: Option<(
            PathBuf,
            String,
            wgpu::Buffer,
            u32,
            u32,
            u32,
            wgpu::TextureFormat,
        )> = None;
        if self.pending_chat_snapshot_path.is_some()
            && let Some(gpu) = &self.gpu
            && let Some(pass) = gpu.postfx_pool.get(PRIMARY_VIEWPORT_ID)
            && let Some((snap_path, snap_label)) = self.pending_chat_snapshot_path.take()
        {
            let [w, h] = pass.size();
            let padded_bpr = (w * 4).div_ceil(256) * 256;
            let read_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("studio_acp_chat_snapshot_readback"),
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
            finish_chat_snapshot = Some((
                snap_path,
                snap_label,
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
        let dungeons_auto_ready = (self.config.dungeons_autoplay_frames == 0
            && !self.config.dungeons_open_inventory_on_settle
            && !self.config.dungeons_open_hero_select_on_settle
            && !self.config.dungeons_chest_demo)
            || (self.config.dungeons_chest_demo && self.dungeons_autoplay_elapsed >= 28)
            || (!self.config.dungeons_chest_demo
                && self.dungeons_autoplay_elapsed >= self.config.dungeons_autoplay_frames
                && (!self.config.dungeons_open_inventory_on_settle
                    || (self.state.dungeons_engine.phase == DungeonsPhase::InventoryOpen
                        && self.dungeons_autoplay_elapsed
                            >= self.config.dungeons_autoplay_frames + 8))
                && (!self.config.dungeons_open_hero_select_on_settle
                    || (self.state.dungeons_engine.phase == DungeonsPhase::HeroSelect
                        && self.dungeons_autoplay_elapsed
                            >= self.config.dungeons_autoplay_frames + 8)));
        let seek_ready = self.config.seek_time_s.is_none() || self.seek_time_applied;
        let schematic_studio_ready = (!self.config.has_schematic_studio_cli()
            || self.schematic_studio_cli_applied)
            && (!self.config.open_schematic_studio_on_settle
                || self.state.standalone_mode
                || self.schematic_studio_settled_frames >= 3);
        let wants_anim_stage_view = matches!(
            self.config.animate_mode,
            Some(AnimateStageMode::ClipStudio | AnimateStageMode::Moveset)
        ) || self.config.moveset_demo_combo
            || (self.config.animate_mode.is_none()
                && !self.config.demo_nla_scene
                && (self.config.clip_id.is_some()
                    || self.config.clip_time_s.is_some()
                    || self.config.clip_mob_kind.is_some()));
        let anim_stage_ready = (!self.config.has_anim_stage_cli() || self.anim_stage_cli_applied)
            && (!wants_anim_stage_view
                || self.state.standalone_mode
                || self.anim_stage_settled_frames >= 3);
        let autoplay_ready = surfer_intro_ready
            && surfer_auto_ready
            && doom_auto_ready
            && fishing_auto_ready
            && physics_auto_ready
            && dungeons_auto_ready
            && seek_ready
            && schematic_studio_ready
            && anim_stage_ready;
        let take_screenshot_now = self.pending_ui_screenshot.is_some()
            && bridge.is_in_world()
            && !bridge.is_loading_overlay_active()
            && !bridge.is_shader_pack_loading()
            && self.pack_settled_frames >= 24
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
                        let mixdown_clips = self.collect_offline_mixdown_clips(
                            completed.start_time_s,
                            completed.end_time_s,
                            bridge,
                        );
                        let mixdown_path = completed.output_dir.join(DEFAULT_MIXDOWN_WAV);
                        let audio = match render_offline_mixdown_wav(
                            &mixdown_path,
                            completed.start_time_s,
                            completed.end_time_s,
                            self.state.audio_volume,
                            self.state.audio_muted,
                            &self.state.sequence,
                            &mixdown_clips,
                        ) {
                            Ok(opt) => opt,
                            Err(err) => {
                                eprintln!("[studio-engine] Offline audio mixdown warning: {err}");
                                None
                            }
                        };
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

        if let Some((snap_path, snap_label, read_buf, w, h, padded_bpr, fmt)) =
            finish_chat_snapshot
        {
            match readback_rgba_from_buffer(&device, &read_buf, w, h, padded_bpr, fmt) {
                Ok(rgba) => {
                    if let Some(parent) = snap_path.parent()
                        && !parent.as_os_str().is_empty()
                    {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match studio_rigging::skin::write_png_rgba(&snap_path, w, h, &rgba) {
                        Ok(()) => {
                            let path_str = snap_path.to_string_lossy().into_owned();
                            if let Some(gpu) = &mut self.gpu {
                                let thumb_img = build_rgba_thumbnail(&rgba, w, h, 160);
                                let handle = gpu.egui_ctx.load_texture(
                                    format!("acp_chat_snap_{}", self.frame_counter),
                                    thumb_img,
                                    egui::TextureOptions::LINEAR,
                                );
                                let tex_id = handle.id();
                                if gpu.chat_snapshot_handles.len() >= 24 {
                                    let _ = gpu.chat_snapshot_handles.remove(0);
                                }
                                gpu.chat_snapshot_handles.push(handle);
                                for msg in self.state.acp_chat.messages.iter_mut().rev() {
                                    if let Some(slot) = msg
                                        .screenshots
                                        .iter_mut()
                                        .rev()
                                        .find(|s| s.path == path_str)
                                    {
                                        slot.texture_id = Some(tex_id);
                                        break;
                                    }
                                }
                            }
                            self.state.acp_chat.last_activity_pill =
                                format!("Snapshot saved: {snap_label}");
                            self.state.status_message =
                                format!("Saved viewport snapshot: {}", snap_path.display());
                        }
                        Err(err) => {
                            self.state.acp_chat.last_activity_pill =
                                "Snapshot save failed".to_owned();
                            self.state.status_message = format!("Viewport snapshot error: {err}");
                        }
                    }
                }
                Err(err) => {
                    self.state.acp_chat.last_activity_pill = "Snapshot readback failed".to_owned();
                    self.state.status_message = format!("Viewport snapshot readback error: {err}");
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
            if self.config.ui_screenshot.is_some() {
                bridge.request_exit();
                return;
            }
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

fn readback_rgba_from_buffer(
    device: &wgpu::Device,
    read_buf: &wgpu::Buffer,
    width: u32,
    height: u32,
    padded_bpr: u32,
    format: wgpu::TextureFormat,
) -> Result<Vec<u8>, String> {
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
    Ok(rgba)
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
    let rgba = readback_rgba_from_buffer(device, read_buf, width, height, padded_bpr, format)?;
    studio_rigging::skin::write_png_rgba(path, width, height, &rgba)
}

fn build_rgba_thumbnail(rgba: &[u8], width: u32, height: u32, max_w: u32) -> egui::ColorImage {
    let src_w = width.max(1) as usize;
    let src_h = height.max(1) as usize;
    let dst_w = width.clamp(1, max_w.max(1)) as usize;
    let dst_h = ((src_h * dst_w) / src_w).max(1);
    let mut out = vec![0u8; dst_w * dst_h * 4];
    for dy in 0..dst_h {
        let sy = (dy * src_h / dst_h).min(src_h - 1);
        for dx in 0..dst_w {
            let sx = (dx * src_w / dst_w).min(src_w - 1);
            let si = (sy * src_w + sx) * 4;
            let di = (dy * dst_w + dx) * 4;
            out[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([dst_w, dst_h], &out)
}

fn showcase_kind_from_slug(slug: &str) -> Option<StudioShowcaseKind> {
    match slug.trim().to_ascii_lowercase().as_str() {
        "sandbox" | "animation" | "animation_sandbox" | "flat" => {
            Some(StudioShowcaseKind::AnimationSandbox)
        }
        "narrative" | "story" | "narrative_adventure" => {
            Some(StudioShowcaseKind::NarrativeAdventure)
        }
        "sidescroller" | "mario" | "platformer" | "2d" | "emerald_kingdom" | "sidescroller_2d" => {
            Some(StudioShowcaseKind::SideScroller2D)
        }
        "surfer" | "subway" | "minecraft_surfer" | "runner" => {
            Some(StudioShowcaseKind::MinecraftSurfer)
        }
        "doom" | "doomcraft" | "fps" | "doomcraft_fps" | "e1m1" => {
            Some(StudioShowcaseKind::DoomcraftFps)
        }
        "fishing" | "river" | "stardew" | "riverfront" | "riverfront_fishing" => {
            Some(StudioShowcaseKind::RiverfrontFishing)
        }
        "rpg" | "emerald" | "emerald_vale" | "emerald_vale_rpg" => {
            Some(StudioShowcaseKind::EmeraldValeRpg)
        }
        "dungeons" | "minecraft_dungeons" | "arpg" | "diablo" | "creeper_woods" => {
            Some(StudioShowcaseKind::MinecraftDungeons)
        }
        "cave_fall" | "sign_in_the_dark" | "cave" | "short" | "cave_fall_short" => {
            Some(StudioShowcaseKind::CaveFallShort)
        }
        "pine_hollow" | "horror" | "forest_horror" | "attic" | "pine_hollow_horror" => {
            Some(StudioShowcaseKind::ForestHorror)
        }
        _ => None,
    }
}

fn normalize_mc_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains(':') {
        trimmed.to_owned()
    } else {
        format!("minecraft:{trimmed}")
    }
}

fn parse_bone_id(raw: &str) -> Result<BoneId, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "root" => Ok(BoneId::Root),
        "torso" | "body" => Ok(BoneId::Body),
        "head" => Ok(BoneId::Head),
        "left_arm" | "leftarm" => Ok(BoneId::LeftArm),
        "right_arm" | "rightarm" => Ok(BoneId::RightArm),
        "left_leg" | "leftleg" => Ok(BoneId::LeftLeg),
        "right_leg" | "rightleg" => Ok(BoneId::RightLeg),
        other => Err(format!(
            "Unknown bone `{other}` (expected root|torso|head|left_arm|right_arm|left_leg|right_leg)"
        )),
    }
}

fn json_vec3(params: &serde_json::Value, key: &str) -> Result<Vec3, String> {
    let arr = params
        .get(key)
        .and_then(serde_json::Value::as_array)
        .filter(|a| a.len() == 3)
        .ok_or_else(|| format!("Missing or invalid 3-element array `{key}`"))?;
    let x = arr[0]
        .as_f64()
        .ok_or_else(|| format!("`{key}[0]` must be a number"))? as f32;
    let y = arr[1]
        .as_f64()
        .ok_or_else(|| format!("`{key}[1]` must be a number"))? as f32;
    let z = arr[2]
        .as_f64()
        .ok_or_else(|| format!("`{key}[2]` must be a number"))? as f32;
    Ok(Vec3::new(x, y, z))
}

fn json_ivec3(params: &serde_json::Value, key: &str) -> Result<IVec3, String> {
    let arr = params
        .get(key)
        .and_then(serde_json::Value::as_array)
        .filter(|a| a.len() == 3)
        .ok_or_else(|| format!("Missing or invalid 3-element integer array `{key}`"))?;
    let x = arr[0]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("`{key}[0]` must be an integer"))?;
    let y = arr[1]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("`{key}[1]` must be an integer"))?;
    let z = arr[2]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .ok_or_else(|| format!("`{key}[2]` must be an integer"))?;
    Ok(IVec3::new(x, y, z))
}

fn json_opt_f32(params: &serde_json::Value, key: &str) -> Option<f32> {
    params
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .map(|v| v as f32)
}

fn json_req_f64(params: &serde_json::Value, key: &str) -> Result<f64, String> {
    params
        .get(key)
        .and_then(serde_json::Value::as_f64)
        .ok_or_else(|| format!("Missing numeric `{key}`"))
}

/// Computes tight `[min, max]` AABB bounds from a CPU-extracted entity/actor/model vertex buffer.
fn compute_preview_mesh_bounds(
    verts: &[horizon_client_render::mesher::Vertex],
) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in verts {
        for axis in 0..3 {
            min[axis] = min[axis].min(v.pos[axis]);
            max[axis] = max[axis].max(v.pos[axis]);
        }
    }
    if !min[0].is_finite() {
        ([-0.5, 0.0, -0.5], [0.5, 1.5, 0.5])
    } else {
        (min, max)
    }
}

/// Maps a canonical `prop:<slug>` Entity Library suffix to its [`BuiltinPropKind`].
fn builtin_prop_from_slug(slug: &str) -> Option<BuiltinPropKind> {
    match slug.trim().to_ascii_lowercase().as_str() {
        "golden_relic" => Some(BuiltinPropKind::GoldenRelic),
        "wooden_crate" => Some(BuiltinPropKind::WoodenCrate),
        "pedestal" => Some(BuiltinPropKind::Pedestal),
        "scifi_crate" => Some(BuiltinPropKind::SciFiCrate),
        "ammo_box" => Some(BuiltinPropKind::AmmoBox),
        "medkit" => Some(BuiltinPropKind::Medkit),
        "hazard_barrier" => Some(BuiltinPropKind::HazardBarrier),
        "subway_sign" => Some(BuiltinPropKind::SubwaySign),
        _ => None,
    }
}

/// Samples a Minecraft 26.3 [`StudioMobPose`] from an [`AnimationClip`] at `time_s` for live
/// posed mob rendering inside `Clip Studio` (`bridge.entity_posed_mesh`).
fn build_clip_mob_pose(clip: Option<&AnimationClip>, time_s: f32) -> StudioMobPose {
    let t = if time_s.is_finite() {
        time_s.max(0.0)
    } else {
        0.0
    };
    let Some(clip) = clip else {
        return StudioMobPose {
            age_ticks: t * 20.0,
            ..Default::default()
        };
    };

    let head = clip.sample_humanoid_bone_rot(BoneId::Head, t);
    let body = clip.sample_humanoid_bone_rot(BoneId::Body, t);
    let left_leg = clip.sample_humanoid_bone_rot(BoneId::LeftLeg, t);
    let right_leg = clip.sample_humanoid_bone_rot(BoneId::RightLeg, t);
    let right_arm = clip.sample_humanoid_bone_rot(BoneId::RightArm, t);
    let root_off = clip.sample_root_offset(t);

    let leg_swing = left_leg.x.abs().max(right_leg.x.abs());
    let limb_speed = (leg_swing / 45.0).clamp(0.0, 1.0);
    let limb_position = t * 6.0;

    let has_hitbox = clip
        .windows
        .iter()
        .any(|w| matches!(w.kind, AnimWindowKind::Hitbox { .. }));
    let attack_progress = if has_hitbox && clip.duration_s > 1e-4 {
        (t / clip.duration_s).clamp(0.0, 1.0)
    } else if right_arm.x < -25.0 {
        ((-right_arm.x - 25.0) / 105.0).clamp(0.0, 1.0)
    } else {
        0.0
    };

    StudioMobPose {
        body_yaw: body.y,
        head_yaw: head.y,
        head_pitch: head.x,
        limb_position,
        limb_speed,
        attack_progress,
        age_ticks: t * 20.0,
        crouching: root_off.y < -0.15,
    }
}

/// Builds a contrasting Test Dummy pose with dynamic hitstun recoil lean-back when struck,
/// or a subtle alive fighting-guard breathing sway while neutral.
fn build_dummy_hitstun_pose(hitstun_s: f32, pulse_time_s: f32) -> BTreeMap<BoneId, Vec3> {
    let mut rots = BTreeMap::new();
    let stun = (hitstun_s / 0.45).clamp(0.0, 1.0);
    if stun > 1e-3 {
        rots.insert(BoneId::Body, Vec3::new(-26.0 * stun, 12.0 * stun, 0.0));
        rots.insert(
            BoneId::Head,
            Vec3::new(-22.0 * stun, -10.0 * stun, 8.0 * stun),
        );
        rots.insert(BoneId::RightArm, Vec3::new(-48.0 * stun, 0.0, 28.0 * stun));
        rots.insert(BoneId::LeftArm, Vec3::new(-42.0 * stun, 0.0, -28.0 * stun));
        rots.insert(BoneId::RightLeg, Vec3::new(14.0 * stun, 0.0, 0.0));
        rots.insert(BoneId::LeftLeg, Vec3::new(-10.0 * stun, 0.0, 0.0));
    } else {
        let breath = (pulse_time_s * 2.2).sin();
        rots.insert(BoneId::Body, Vec3::new(3.0 + breath * 1.5, -8.0, 0.0));
        rots.insert(BoneId::Head, Vec3::new(-2.0, 8.0, 0.0));
        rots.insert(
            BoneId::RightArm,
            Vec3::new(-38.0 + breath * 2.5, -8.0, 8.0),
        );
        rots.insert(
            BoneId::LeftArm,
            Vec3::new(-44.0 - breath * 2.5, 10.0, -8.0),
        );
        rots.insert(BoneId::RightLeg, Vec3::new(8.0, 0.0, 0.0));
        rots.insert(BoneId::LeftLeg, Vec3::new(-8.0, 0.0, 0.0));
    }
    rots
}

/// Appends the 12 wireframe edges of a 3D octahedron joint diamond centered at `pos` into `out`.
fn append_stage_joint_diamond(
    pos: Vec3,
    radius: f32,
    color: [f32; 4],
    on_top: bool,
    out: &mut Vec<StageLine>,
) {
    if !pos.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let top = pos + Vec3::new(0.0, radius, 0.0);
    let bot = pos - Vec3::new(0.0, radius, 0.0);
    let px = pos + Vec3::new(radius, 0.0, 0.0);
    let nx = pos - Vec3::new(radius, 0.0, 0.0);
    let pz = pos + Vec3::new(0.0, 0.0, radius);
    let nz = pos - Vec3::new(0.0, 0.0, radius);

    for (a, b) in [
        (px, pz),
        (pz, nx),
        (nx, nz),
        (nz, px),
        (top, px),
        (top, pz),
        (top, nx),
        (top, nz),
        (bot, px),
        (bot, pz),
        (bot, nx),
        (bot, nz),
    ] {
        out.push(StageLine {
            a,
            b,
            color,
            on_top,
        });
    }
}

/// Resolves the world-space matrix of `bone_name` on the evaluated stage Fighter rig, matching
/// `studio-editor`'s OBB hitbox evaluator 1:1.
fn resolve_anim_stage_bone_matrix(
    bones: &[EvaluatedBone],
    bone_name: &str,
    fighter_origin: Vec3,
) -> Mat4 {
    if let Some(bid) = AnimationClip::bone_from_name(bone_name)
        && let Some(found) = bones.iter().find(|b| b.id == bid)
    {
        return found.world_matrix;
    }
    bones
        .iter()
        .find(|b| b.id == BoneId::RightArm)
        .or_else(|| bones.iter().find(|b| b.id == BoneId::Body))
        .map(|b| b.world_matrix)
        .unwrap_or_else(|| Mat4::from_translation(fighter_origin + Vec3::new(0.0, 1.1, 0.0)))
}

/// Deterministically drives the Moveset Fighting Dummy arena through a 2-hit cancel-chained combo
/// (`Light Jab` -> Cancel Window -> `Cross Slash` active impact frame) so visual verification
/// captures red Hitbox OBB + flashing Test Dummy + cyan Cancel Ring + live `2 HIT COMBO` HUD.
fn run_moveset_demo_combo(
    stage: &mut AnimStageState,
    moveset_lib: &MovesetLibrary,
    clip_lib: &AnimationClipLibrary,
) {
    stage.mode = AnimateStageMode::Moveset;
    stage.reset_arena(moveset_lib);
    stage.arena_running = true;

    let step = 1.0 / 60.0;
    let _ = stage.trigger_arena_input(CombatInput::LightAttack, moveset_lib, clip_lib);
    for _ in 0..45 {
        stage.tick_stage(step, moveset_lib, clip_lib);
        if stage.dummy.combo_hits >= 1
            && stage.in_cancel_window
            && !stage.controller.is_in_hitstop()
        {
            break;
        }
    }

    let _ = stage.trigger_arena_input(CombatInput::LightAttack, moveset_lib, clip_lib);
    for _ in 0..45 {
        stage.tick_stage(step, moveset_lib, clip_lib);
        if stage.dummy.combo_hits >= 2
            && !stage.active_hitboxes.is_empty()
            && stage.in_cancel_window
        {
            break;
        }
    }

    stage.arena_running = false;
    stage.frame_for_mode();
    stage.needs_render = true;
}

/// Adds two non-destructive NLA strips (`walk_cycle` FullBody `[0..3.0s]` + `light_jab` UpperBody
/// `[0.8..1.6s]`) onto `Steve_Hero` (or actor 0) in `Scene` mode so Dope Sheet NLA strips and
/// main-viewport layered NLA evaluation can be visually verified immediately.
fn stage_demo_nla_scene(state: &mut StudioState, preserve_seek: bool) {
    state.anim_stage.mode = AnimateStageMode::Scene;
    let actor_idx = state
        .sequence
        .actors
        .iter()
        .position(|a| a.name.eq_ignore_ascii_case("Steve_Hero"))
        .or_else(|| (!state.sequence.actors.is_empty()).then_some(0));
    let Some(idx) = actor_idx else {
        return;
    };

    let actor = &mut state.sequence.actors[idx];
    actor.nla_strips.clear();
    let _walk_id = actor.add_nla_strip(NlaStrip {
        id: 0,
        clip_id: "walk_cycle".to_owned(),
        start_s: 0.0,
        duration_s: 3.0,
        trim_in_s: 0.0,
        speed: 1.0,
        repeat: true,
        blend_in_s: 0.15,
        blend_out_s: 0.15,
        weight: 1.0,
        mask: BoneMask::FullBody,
        muted: false,
    });
    let jab_id = actor.add_nla_strip(NlaStrip {
        id: 0,
        clip_id: "light_jab".to_owned(),
        start_s: 0.8,
        duration_s: 0.8,
        trim_in_s: 0.0,
        speed: 1.0,
        repeat: true,
        blend_in_s: 0.10,
        blend_out_s: 0.10,
        weight: 1.0,
        mask: BoneMask::UpperBody,
        muted: false,
    });
    let actor_name = actor.name.clone();
    let actor_pos = actor.root_position.sample(0.96, Vec3::ZERO);

    state.dope_sheet.collapsed_actors.remove(&idx);
    state.dope_sheet.collapsed_nla_actors.remove(&idx);
    state.dope_sheet.selected_nla_strip = Some((idx, jab_id));
    state.selection = Selection::ActorBone {
        actor: idx,
        bone: BoneId::RightArm,
    };

    if !preserve_seek {
        state.sequence.current_time = 0.96_f64.min(state.sequence.duration);
        state.sequence.playing = false;
        for vp in &mut state.viewports {
            vp.camera_binding = ViewportCameraBinding::EditorPerspective;
            vp.editor_camera.target = actor_pos + Vec3::new(0.0, 1.05, 0.0);
            vp.editor_camera.distance = 4.2;
            vp.editor_camera.yaw = 0.52;
            vp.editor_camera.pitch = 0.22;
        }
    }
    state.status_message = format!(
        "Staged NLA demo on {actor_name}: walk_cycle [0..3.0s FullBody] + light_jab [0.8..1.6s UpperBody]"
    );
}

/// Appends a crisp 12-edge 3D wireframe box built from thin entity cuboids so selected blocks,
/// entities, and voxel sculpt highlights stay 100% visible under both Vanilla and Iris/Complementary
/// shader packs (where `gbuffers_line` is skipped).
fn push_solid_block_outline_frame(
    out: &mut Vec<horizon_client_render::mesher::Vertex>,
    center: Vec3,
    size: Vec3,
    thickness: f32,
    rgba: u32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let half = size * 0.5;
    let uvs = [white_uv; 6];
    let full_bright = 0x00F0_00F0u32;

    // 4 edges parallel to X
    for sy in [-half.y, half.y] {
        for sz in [-half.z, half.z] {
            push_entity_box_uv(
                out,
                Mat4::from_translation(center + Vec3::new(0.0, sy, sz)),
                Vec3::new(size.x + thickness, thickness, thickness),
                cam_pos,
                uvs,
                rgba,
                full_bright,
            );
        }
    }
    // 4 edges parallel to Y
    for sx in [-half.x, half.x] {
        for sz in [-half.z, half.z] {
            push_entity_box_uv(
                out,
                Mat4::from_translation(center + Vec3::new(sx, 0.0, sz)),
                Vec3::new(thickness, size.y + thickness, thickness),
                cam_pos,
                uvs,
                rgba,
                full_bright,
            );
        }
    }
    // 4 edges parallel to Z
    for sx in [-half.x, half.x] {
        for sy in [-half.y, half.y] {
            push_entity_box_uv(
                out,
                Mat4::from_translation(center + Vec3::new(sx, sy, 0.0)),
                Vec3::new(thickness, thickness, size.z + thickness),
                cam_pos,
                uvs,
                rgba,
                full_bright,
            );
        }
    }
}

#[cfg(test)]
mod mod_device_tests {
    use super::McRustStudioHost;

    #[test]
    fn smart_device_classification_excludes_non_electrical_light_color_variants() {
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:white_lamp[powered=true]"
        ));
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_ceiling_light[powered=false]"
        ));
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:television[facing=south,powered=true]"
        ));
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:computer[facing=north,powered=false]"
        ));
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_stove[facing=south,lit=false]"
        ));
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_fridge[facing=south,open=false]"
        ));
        assert!(McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_lightswitch[powered=true]"
        ));

        // White (`light_`) color variants of plumbing/cabinetry & the generator itself must NOT be nodes!
        assert!(!McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_electricity_generator[facing=north,powered=true]"
        ));
        assert!(!McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_bathtub[facing=north]"
        ));
        assert!(!McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_toilet[facing=north]"
        ));
        assert!(!McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_sink[facing=north]"
        ));
        assert!(!McRustStudioHost::is_smart_device_block(
            "refurbished_furniture:light_kitchen_cabinetry[facing=north]"
        ));
        assert!(!McRustStudioHost::is_smart_device_block("minecraft:oak_planks"));
    }

    #[test]
    fn launch_config_interactive_bare_launch_respects_workbench_flags() {
        let mut cfg = super::StudioLaunchConfig::default();
        assert!(cfg.is_interactive_bare_launch());

        cfg.workbench_category = Some("schematics".to_owned());
        assert!(!cfg.is_interactive_bare_launch());

        cfg.workbench_category = None;
        cfg.schematic_index = Some(2);
        assert!(!cfg.is_interactive_bare_launch());

        cfg.schematic_index = None;
        cfg.phase2_verify_demo = true;
        assert!(!cfg.is_interactive_bare_launch());

        cfg.phase2_verify_demo = false;
        cfg.open_workbench_drawer_on_settle = true;
        assert!(!cfg.is_interactive_bare_launch());
    }

    #[test]
    fn parse_workbench_category_covers_all_thirteen_categories() {
        use super::{equipment_slot_from_ordinal, parse_workbench_category};
        use horizon_client::studio_host::StudioEquipmentSlot;
        use studio_editor::ui::WorkbenchCategory;

        let cases = [
            ("blocks", WorkbenchCategory::Blocks),
            ("decor", WorkbenchCategory::Decor),
            ("Characters", WorkbenchCategory::Characters),
            ("equipment", WorkbenchCategory::Equipment),
            ("items", WorkbenchCategory::Items),
            ("SCHEMATICS", WorkbenchCategory::Schematics),
            ("props", WorkbenchCategory::Props),
            ("lights", WorkbenchCategory::Lights),
            ("particles", WorkbenchCategory::Particles),
            ("cameras", WorkbenchCategory::Cameras),
            ("audio", WorkbenchCategory::Audio),
            ("triggers", WorkbenchCategory::Triggers),
            ("physics", WorkbenchCategory::Physics),
        ];
        for (raw, expected) in cases {
            assert_eq!(parse_workbench_category(raw), Some(expected));
        }
        assert_eq!(parse_workbench_category("unknown"), None);

        assert_eq!(equipment_slot_from_ordinal(0), StudioEquipmentSlot::MainHand);
        assert_eq!(equipment_slot_from_ordinal(1), StudioEquipmentSlot::OffHand);
        assert_eq!(equipment_slot_from_ordinal(2), StudioEquipmentSlot::Feet);
        assert_eq!(equipment_slot_from_ordinal(3), StudioEquipmentSlot::Legs);
        assert_eq!(equipment_slot_from_ordinal(4), StudioEquipmentSlot::Chest);
        assert_eq!(equipment_slot_from_ordinal(5), StudioEquipmentSlot::Head);
        assert_eq!(equipment_slot_from_ordinal(6), StudioEquipmentSlot::Body);
        assert_eq!(equipment_slot_from_ordinal(7), StudioEquipmentSlot::Saddle);
        assert_eq!(equipment_slot_from_ordinal(99), StudioEquipmentSlot::MainHand);
    }

    #[test]
    fn reload_project_schematics_replaces_only_project_scope_and_loads_world_dir() {
        use super::{reload_project_schematics, schematic_filename_slug};
        use crate::world_project::schematics_dir_for_world;
        use studio_world::{Schematic, SchematicLibrary, SchematicScope};

        let mut lib = SchematicLibrary::with_starters();
        let starter_count = lib.items.len();

        let mut global_schem = Schematic::empty("Shared Fountain", [2, 2, 2]);
        global_schem.set_voxel(0, 0, 0, Some("minecraft:stone_bricks"));
        lib.add_or_replace_with_scope(global_schem, SchematicScope::Global);

        let mut old_proj = Schematic::empty("Old World Gate", [2, 2, 2]);
        old_proj.set_voxel(0, 0, 0, Some("minecraft:oak_planks"));
        let old_proj_idx = lib.add_or_replace_with_scope(old_proj, SchematicScope::Project);
        lib.selected = Some(old_proj_idx);

        let unique = std::env::temp_dir().join(format!(
            "mc_rust_studio_proj_schem_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&unique);
        let proj_dir = schematics_dir_for_world(&unique);

        let mut new_proj = Schematic::empty("New World Shrine", [3, 3, 3]);
        new_proj.set_voxel(1, 0, 1, Some("minecraft:gold_block"));
        assert_eq!(schematic_filename_slug(&new_proj), "new_world_shrine");
        SchematicLibrary::save_schematic_to_dir(&new_proj, &proj_dir)
            .expect("save project schematic");

        reload_project_schematics(&mut lib, Some(&unique));

        assert_eq!(lib.items.len(), lib.scopes.len());
        assert_eq!(lib.items.len(), starter_count + 2);
        assert!(lib.find_by_name("Shared Fountain").is_some());
        assert!(lib.find_by_name("Old World Gate").is_none());
        let loaded_idx = lib
            .items
            .iter()
            .position(|s| s.name == "New World Shrine")
            .expect("new project schematic loaded");
        assert_eq!(lib.scope_of(loaded_idx), SchematicScope::Project);
        assert!(lib.selected.is_some_and(|sel| sel < lib.items.len()));

        let _ = std::fs::remove_dir_all(&unique);
    }

    #[test]
    fn phase3_schematic_studio_cli_parsers_and_bare_launch_checks() {
        use super::{
            StudioLaunchConfig, find_vanilla_structure_entry, parse_schematic_layer_mode,
            parse_voxel_coord_u32, parse_voxel_subarea_u32,
        };
        use std::path::PathBuf;
        use studio_editor::ui::BlueprintLayerMode;
        use studio_world::VanillaStructureEntry;

        assert_eq!(parse_schematic_layer_mode("all"), Some(BlueprintLayerMode::All));
        assert_eq!(parse_schematic_layer_mode("UpTo"), Some(BlueprintLayerMode::UpTo));
        assert_eq!(parse_schematic_layer_mode("up_to"), Some(BlueprintLayerMode::UpTo));
        assert_eq!(parse_schematic_layer_mode("up-to"), Some(BlueprintLayerMode::UpTo));
        assert_eq!(parse_schematic_layer_mode("SINGLE"), Some(BlueprintLayerMode::Single));
        assert_eq!(parse_schematic_layer_mode("invalid"), None);

        assert_eq!(parse_voxel_coord_u32("1,2,3"), Ok([1, 2, 3]));
        assert_eq!(parse_voxel_coord_u32(" 0, 12 , 4 "), Ok([0, 12, 4]));
        assert!(parse_voxel_coord_u32("1,2").is_err());
        assert!(parse_voxel_coord_u32("-1,2,3").is_err());
        assert!(parse_voxel_coord_u32("a,2,3").is_err());

        assert_eq!(
            parse_voxel_subarea_u32("0,1,2:5,6,7"),
            Ok(([0, 1, 2], [5, 6, 7]))
        );
        assert!(parse_voxel_subarea_u32("0,1,2").is_err());
        assert!(parse_voxel_subarea_u32("0,1,2:3,4,5:6,7,8").is_err());
        assert!(parse_voxel_subarea_u32("0,1:3,4,5").is_err());

        let entries = vec![
            VanillaStructureEntry {
                rel_id: "igloo/top_alt".to_owned(),
                category: "igloo".to_owned(),
                display_name: "Igloo Top Alt".to_owned(),
                path: PathBuf::from("igloo/top_alt.nbt"),
            },
            VanillaStructureEntry {
                rel_id: "igloo/top".to_owned(),
                category: "igloo".to_owned(),
                display_name: "Igloo Top".to_owned(),
                path: PathBuf::from("igloo/top.nbt"),
            },
            VanillaStructureEntry {
                rel_id: "village/plains/houses/plains_small_house_1".to_owned(),
                category: "village".to_owned(),
                display_name: "Plains Small House 1".to_owned(),
                path: PathBuf::from("village/plains_small_house_1.nbt"),
            },
        ];
        // Exact rel_id match beats earlier prefix/substring entry
        assert_eq!(
            find_vanilla_structure_entry(&entries, "IGLOO/TOP").map(|e| e.rel_id.as_str()),
            Some("igloo/top")
        );
        // Substring match works on display_name
        assert_eq!(
            find_vanilla_structure_entry(&entries, "Small House 1").map(|e| e.rel_id.as_str()),
            Some("village/plains/houses/plains_small_house_1")
        );
        assert!(find_vanilla_structure_entry(&entries, "   ").is_none());
        assert!(find_vanilla_structure_entry(&entries, "nonexistent_fortress").is_none());

        // Every Phase 3 CLI flag marks launch as non-bare so Welcome Hub never overlays Studio
        let mut cfg = StudioLaunchConfig::default();
        assert!(cfg.is_interactive_bare_launch());
        assert!(!cfg.has_schematic_studio_cli());

        cfg.open_schematic_studio_on_settle = true;
        assert!(!cfg.is_interactive_bare_launch());
        assert!(cfg.has_schematic_studio_cli());
        cfg.open_schematic_studio_on_settle = false;

        cfg.schematic_layer_mode = Some(BlueprintLayerMode::Single);
        assert!(!cfg.is_interactive_bare_launch());
        cfg.schematic_layer_mode = None;

        cfg.schematic_layer = Some(3);
        assert!(!cfg.is_interactive_bare_launch());
        cfg.schematic_layer = None;

        cfg.schematic_highlight = Some("oak_planks".to_owned());
        assert!(!cfg.is_interactive_bare_launch());
        cfg.schematic_highlight = None;

        cfg.schematic_all_layers = true;
        assert!(!cfg.is_interactive_bare_launch());
        cfg.schematic_all_layers = false;

        cfg.schematic_select_voxel = Some([1, 2, 3]);
        assert!(!cfg.is_interactive_bare_launch());
        cfg.schematic_select_voxel = None;

        cfg.schematic_subarea = Some(([0, 0, 0], [3, 3, 3]));
        assert!(!cfg.is_interactive_bare_launch());
        cfg.schematic_subarea = None;

        cfg.load_vanilla_structure = Some("igloo/top".to_owned());
        assert!(!cfg.is_interactive_bare_launch());
        cfg.load_vanilla_structure = None;

        assert!(cfg.is_interactive_bare_launch());
    }

    #[test]
    fn phase4_anim_stage_cli_parsers_persistence_and_demo_helpers() {
        use super::{
            StudioLaunchConfig, build_clip_mob_pose, parse_animate_stage_mode,
            reload_project_animation_clips, reload_project_movesets, run_moveset_demo_combo,
            stage_demo_nla_scene,
        };
        use studio_editor::ui::{AnimStageState, AnimateStageMode, StudioState};
        use studio_timeline::{
            AnimationClip, AnimationClipLibrary, BoneMask, ClipScope, ClipTargetKind, MovesetAsset,
            MovesetLibrary,
        };

        // 1. CLI mode parser & bare-launch gating
        assert_eq!(
            parse_animate_stage_mode("scene"),
            Some(AnimateStageMode::Scene)
        );
        assert_eq!(
            parse_animate_stage_mode("clip"),
            Some(AnimateStageMode::ClipStudio)
        );
        assert_eq!(
            parse_animate_stage_mode("CLIP_STUDIO"),
            Some(AnimateStageMode::ClipStudio)
        );
        assert_eq!(
            parse_animate_stage_mode("moveset"),
            Some(AnimateStageMode::Moveset)
        );
        assert_eq!(parse_animate_stage_mode("invalid"), None);

        let mut cfg = StudioLaunchConfig::default();
        assert!(cfg.is_interactive_bare_launch());
        assert!(!cfg.has_anim_stage_cli());
        cfg.animate_mode = Some(AnimateStageMode::ClipStudio);
        assert!(!cfg.is_interactive_bare_launch());
        assert!(cfg.has_anim_stage_cli());
        cfg.animate_mode = None;
        cfg.clip_id = Some("light_jab".to_owned());
        assert!(!cfg.is_interactive_bare_launch());
        cfg.clip_id = None;
        cfg.clip_time_s = Some(0.18);
        assert!(!cfg.is_interactive_bare_launch());
        cfg.clip_time_s = None;
        cfg.clip_mob_kind = Some("minecraft:warden".to_owned());
        assert!(!cfg.is_interactive_bare_launch());
        cfg.clip_mob_kind = None;
        cfg.moveset_demo_combo = true;
        assert!(!cfg.is_interactive_bare_launch());
        cfg.moveset_demo_combo = false;
        cfg.demo_nla_scene = true;
        assert!(!cfg.is_interactive_bare_launch());
        cfg.demo_nla_scene = false;
        assert!(cfg.is_interactive_bare_launch());

        // 2. Deterministic Moveset 2-hit combo lands with active Hitbox + Cancel Ring + flashing Dummy!
        let clip_lib = AnimationClipLibrary::with_starters();
        let moveset_lib = MovesetLibrary::with_starters();
        let mut stage = AnimStageState::default();
        run_moveset_demo_combo(&mut stage, &moveset_lib, &clip_lib);
        assert_eq!(stage.mode, AnimateStageMode::Moveset);
        assert!(!stage.arena_running);
        assert_eq!(stage.dummy.combo_hits, 2);
        assert!(stage.dummy.hp < stage.dummy.max_hp);
        assert!(stage.dummy.hurt_flash_s > 0.0);
        assert!(stage.dummy.hitstun_s > 0.0);
        assert!(!stage.active_hitboxes.is_empty());
        assert!(stage.in_cancel_window);

        // 3. Mob pose sampling extracts non-zero attack progress for combat clips
        let jab = clip_lib.find("light_jab").expect("light_jab starter");
        let mob_pose = build_clip_mob_pose(Some(jab), 0.18);
        assert!(mob_pose.attack_progress > 0.25 && mob_pose.attack_progress < 0.75);
        assert!(mob_pose.age_ticks > 3.0);

        // 4. NLA scene demo stages 2 overlapping non-destructive strips cleanly
        let mut state = StudioState::default();
        stage_demo_nla_scene(&mut state, false);
        assert_eq!(state.anim_stage.mode, AnimateStageMode::Scene);
        assert!(!state.sequence.actors.is_empty());
        let strips = &state.sequence.actors[0].nla_strips;
        assert_eq!(strips.len(), 2);
        assert_eq!(strips[0].clip_id, "walk_cycle");
        assert_eq!(strips[0].mask, BoneMask::FullBody);
        assert_eq!(strips[1].clip_id, "light_jab");
        assert_eq!(strips[1].mask, BoneMask::UpperBody);

        // 5. Project clip & moveset reload purges stale Project assets cleanly
        let unique = std::env::temp_dir().join(format!(
            "mc_rust_studio_phase4_reload_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&unique);
        let global_ms_dir = unique.join("global_movesets");
        let world_dir = unique.join("world_a");
        let proj_anim_dir = crate::world_project::animations_dir_for_world(&world_dir);
        let proj_ms_dir = crate::world_project::movesets_dir_for_world(&world_dir);

        let proj_clip = AnimationClip::empty("World Slam", ClipTargetKind::Humanoid7, 0.5, false);
        let _ = AnimationClipLibrary::save_clip_to_dir(&proj_clip, &proj_anim_dir)
            .expect("save project clip");

        let mut clips = AnimationClipLibrary::with_starters();
        clips.add_or_replace_with_scope(
            AnimationClip::empty("Global Wave", ClipTargetKind::Humanoid7, 0.6, true),
            ClipScope::Global,
        );
        clips.add_or_replace_with_scope(
            AnimationClip::empty("Stale Old", ClipTargetKind::Humanoid7, 0.4, false),
            ClipScope::Project,
        );
        reload_project_animation_clips(&mut clips, Some(&world_dir));
        assert!(clips.find("global_wave").is_some());
        assert!(clips.find("stale_old").is_none());
        assert!(clips.find("world_slam").is_some());

        let mut ms_asset = MovesetAsset::brawler_starter();
        ms_asset.id = "world_samurai".to_owned();
        ms_asset.name = "World Samurai".to_owned();
        let _ = ms_asset.save_to_dir(&proj_ms_dir).expect("save project moveset");

        let mut movesets = MovesetLibrary::with_starters();
        reload_project_movesets(&mut movesets, &global_ms_dir, Some(&world_dir));
        assert!(movesets.find("brawler_starter").is_some());
        assert!(movesets.find("world_samurai").is_some());
        reload_project_movesets(&mut movesets, &global_ms_dir, None);
        assert!(movesets.find("world_samurai").is_none());

        let _ = std::fs::remove_dir_all(&unique);
    }
}
