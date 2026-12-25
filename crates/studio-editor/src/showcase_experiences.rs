//! Builders and validation tests for the flagship playable MC Rust Studio showcase experiences:
//! 1. **Animation Sandbox** (`build_animation_sandbox_experience`) — Flat Studio Stage + 3-Point Lights + Animated Actors
//! 2. **Narrative Adventure: Eldergrove Shrine** (`build_narrative_adventure_experience` / `build_mini_rpg_experience`) — Shrine at Y=64 + 3-Choice Branching Quest + Real MC 26.3 Nodes + Archway ZoneTrigger
//! 3. **The Whispering Cave** (`build_narrative_cave_experience`) — NarrativeCraft / Ink Story
//! 4. **Minecraft Surfer** (`build_subway_surfer_experience`) — Infinite 3-Lane Runner + Officer Warden
//! 9. **Minecraft Dungeons — Creeper Woods** (`build_minecraft_dungeons_experience`) — Isometric ARPG + Loot + Redstone Golem Boss
//! 10. **The Sign in the Dark** (`build_cave_fall_animation_experience`) — 4-Shot Cinematic Steve Animation + Sealed Dark Cave Spotlight Fall

use crate::ui::rig_palette_for_skin;
use glam::{IVec3, Vec3};
use std::collections::BTreeMap;
use studio_cinematics::{
    AspectRatioGuide, AtmosphereConfig, AtmospherePreset, CameraLensConfig, CinematicsState,
    LensPreset, LightKind, ParticleEmitter, ParticleKind, PostFxPreset, PostFxStack, SceneLight,
    SceneLightingState, kelvin_to_rgb,
};
use studio_gameplay::{
    BehaviorRegistry, CameraOverrideMode, CollectibleItem, DungeonsConfig, EngineOverrides,
    ExperienceUiConfig, GameRules, HudLayoutConfig, HudOverrideMode, InteractKey, InteractionKind,
    LaneRunnerConfig, MainMenuConfig, MenuButtonAction, MenuButtonDef, MenuStyle,
    NPC_WORLD_EXTENSION_KEY, NpcAgentState, NpcBehaviorKind, NpcWorldState, ObjectiveDef,
    ObjectiveKind, PlayGamemode, PlayerControllerMode, PrefabDef, PrefabVisual, QuestDef,
    QuestStage, RULES_EXTENSION_KEY, Reward, RpgProject, SIDESCROLLER_EXTENSION_KEY,
    SideScrollerConfig, SimsConfig, SimsFloorView, SimsWallMode, SpawnerDef, SurvivorsConfig,
    TextStyleConfig, TextStylePreset, TriggerAction, UI_CONFIG_EXTENSION_KEY,
    UI_DESIGNER_EXTENSION_KEY, UiStudioDocument, WHEELIE_DEFAULT_ORIGIN_Y, WheelieConfig,
    WorldInteraction, build_dungeons_world_blocks, build_fishing_river_blocks,
    build_sidescroller_world_blocks, build_sims_initial_world_blocks,
    build_survivors_overworld_blocks, build_wheelie_world_blocks,
};
use studio_logic::{
    DIALOGUE_TREE_EXTENSION_KEY, DialogueTree, EXTENSION_KEY as LOGIC_EXTENSION_KEY,
    NarrativeAction, NodeGraph, NodeKind, Value, compile_story_to_graph,
};
use studio_timeline::{
    AudioTrack, AudioTrackClip, BoneId, CameraCut, CameraPose, CameraTrack, CutsceneClipDef,
    EnvCurves, Interpolation, NamedCamera, NamedSequence, NarrativeTrigger, ReturnCamera,
    RigPalette, RigTrack, Sequence, SequencerDoc, SequencerEvent, SequencerEventKind,
    VoxelBlockPatch,
};
use studio_world::{
    Portal, SceneDef, SceneRegistry, SceneRules, SpawnPoint, WorldProject, WorldProjectManager,
    WorldTemplate, scenes::DEFAULT_SUPERFLAT_PRESET,
};

fn patch(x: i32, y: i32, z: i32, block_id: &str) -> VoxelBlockPatch {
    VoxelBlockPatch {
        x,
        y,
        z,
        block_id: block_id.to_string(),
    }
}

fn build_actor(name: &str, skin: &str, palette: RigPalette, pos: Vec3, yaw_deg: f32) -> RigTrack {
    let mut rig = RigTrack {
        name: name.to_string(),
        skin_name: skin.to_string(),
        palette,
        bendable_limbs: true,
        ..Default::default()
    };
    rig.root_position
        .set_key(0.0, pos, Interpolation::SmoothStep);
    rig.root_position
        .set_key(3.0, pos, Interpolation::SmoothStep);
    rig.root_position
        .set_key(6.0, pos, Interpolation::SmoothStep);
    rig.set_bone_rotation(
        BoneId::Root,
        0.0,
        Vec3::new(0.0, yaw_deg, 0.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::Head,
        0.0,
        Vec3::new(-4.0, -8.0, 0.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::Head,
        3.0,
        Vec3::new(3.0, 10.0, 0.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::Head,
        6.0,
        Vec3::new(-4.0, -8.0, 0.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::RightArm,
        0.0,
        Vec3::new(-18.0, 0.0, 8.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::RightArm,
        3.0,
        Vec3::new(-32.0, 0.0, 14.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::RightArm,
        6.0,
        Vec3::new(-18.0, 0.0, 8.0),
        Interpolation::SmoothStep,
    );
    rig.set_bone_rotation(
        BoneId::LeftArm,
        0.0,
        Vec3::new(-10.0, 0.0, -6.0),
        Interpolation::SmoothStep,
    );
    rig.set_limb_bend(BoneId::RightArm, 0.0, -24.0, Interpolation::SmoothStep);
    rig.set_limb_bend(BoneId::LeftArm, 0.0, -16.0, Interpolation::SmoothStep);
    rig
}

fn showcase_world_project_manager(title: &str, template: WorldTemplate) -> WorldProjectManager {
    let mut mgr = WorldProjectManager::default();
    let idx = mgr.add_or_update(WorldProject::new(title, template));
    mgr.select(idx);
    mgr
}

/// Showcase 0: **Animation Sandbox** — Clean flat studio stage centered at `(0, 64, 0)` with
/// 3-point Cinema 4D dynamic lights (warm key spot, cyan rim, soft fill), 2 animated Minecraft
/// actors (`Steve_Hero` & `Alex_Director`) with smooth walk/wave keyframes, crane Director Camera,
/// and `WorldTemplate::Superflat`.
pub fn build_animation_sandbox_experience() -> Sequence {
    let mut edits: Vec<VoxelBlockPatch> = Vec::new();
    let base_y = 64i32;

    // Clean flat studio stage platform centered at (0, 64, 0) (surface at y = 63 so actors stand at y = 64)
    for x in -6i32..=6 {
        for z in -6i32..=6 {
            let is_border = x.abs() == 6 || z.abs() == 6;
            let is_corner_light = x.abs() == 5 && z.abs() == 5;
            let blk = if is_corner_light {
                "minecraft:sea_lantern"
            } else if is_border {
                "minecraft:chiseled_stone_bricks"
            } else if (x + z).rem_euclid(2) == 0 {
                "minecraft:smooth_stone"
            } else {
                "minecraft:polished_andesite"
            };
            edits.push(patch(x, base_y - 1, z, blk));
        }
    }

    // Sleek studio backdrop wall along z = -6 with mounted lanterns
    for x in -5..=5 {
        for dy in 0..=3 {
            let blk = if dy == 3 && x % 4 == 0 {
                "minecraft:sea_lantern"
            } else {
                "minecraft:polished_deepslate"
            };
            edits.push(patch(x, base_y + dy, -6, blk));
        }
    }
    edits.push(patch(-4, base_y + 1, -5, "minecraft:lantern"));
    edits.push(patch(4, base_y + 1, -5, "minecraft:lantern"));

    // Actor 1: Steve_Hero — smooth walk & friendly wave on the flat stage
    let mut steve = RigTrack {
        name: "Steve_Hero".to_string(),
        skin_name: "steve".to_string(),
        palette: RigPalette::steve(),
        bendable_limbs: true,
        ..Default::default()
    };
    steve.root_position.set_key(
        0.0,
        Vec3::new(-1.8, 64.0, 1.4),
        Interpolation::SmoothStep,
    );
    steve.root_position.set_key(
        2.0,
        Vec3::new(-1.4, 64.0, 0.2),
        Interpolation::SmoothStep,
    );
    steve.root_position.set_key(
        4.0,
        Vec3::new(-1.4, 64.0, 0.2),
        Interpolation::SmoothStep,
    );
    steve.root_position.set_key(
        6.0,
        Vec3::new(-1.8, 64.0, 1.4),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Root,
        0.0,
        Vec3::new(0.0, 26.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Root,
        3.0,
        Vec3::new(0.0, 42.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Root,
        6.0,
        Vec3::new(0.0, 26.0, 0.0),
        Interpolation::SmoothStep,
    );
    // Walk leg stride 0..2s and 4..6s
    for &(t, swing) in &[
        (0.0, 0.0f32),
        (0.5, 28.0),
        (1.0, -28.0),
        (1.5, 24.0),
        (2.0, 0.0),
        (4.0, 0.0),
        (4.5, -24.0),
        (5.0, 24.0),
        (6.0, 0.0),
    ] {
        steve.set_bone_rotation(
            BoneId::LeftLeg,
            t,
            Vec3::new(swing, 0.0, 0.0),
            Interpolation::SmoothStep,
        );
        steve.set_bone_rotation(
            BoneId::RightLeg,
            t,
            Vec3::new(-swing, 0.0, 0.0),
            Interpolation::SmoothStep,
        );
    }
    // Wave with right arm while paused at center (2..4s)
    steve.set_bone_rotation(
        BoneId::RightArm,
        0.0,
        Vec3::new(-12.0, 0.0, 6.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        2.3,
        Vec3::new(-140.0, 0.0, 22.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        2.9,
        Vec3::new(-145.0, 0.0, -14.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        3.5,
        Vec3::new(-140.0, 0.0, 22.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        4.2,
        Vec3::new(-12.0, 0.0, 6.0),
        Interpolation::SmoothStep,
    );
    steve.set_limb_bend(BoneId::RightArm, 2.3, -28.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::LeftArm, 0.0, -14.0, Interpolation::SmoothStep);

    // Actor 2: Alex_Director — gesturing and waving back from stage right
    let mut alex = RigTrack {
        name: "Alex_Director".to_string(),
        skin_name: "alex".to_string(),
        palette: RigPalette::guardian(),
        bendable_limbs: true,
        ..Default::default()
    };
    alex.root_position.set_key(
        0.0,
        Vec3::new(1.8, 64.0, 0.4),
        Interpolation::SmoothStep,
    );
    alex.root_position.set_key(
        6.0,
        Vec3::new(1.8, 64.0, 0.4),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::Root,
        0.0,
        Vec3::new(0.0, -34.0, 0.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::Head,
        0.0,
        Vec3::new(-3.0, -12.0, 0.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::Head,
        3.0,
        Vec3::new(4.0, 14.0, 0.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::Head,
        6.0,
        Vec3::new(-3.0, -12.0, 0.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::LeftArm,
        0.0,
        Vec3::new(-18.0, 0.0, -10.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::LeftArm,
        2.5,
        Vec3::new(-128.0, 0.0, -24.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::LeftArm,
        3.3,
        Vec3::new(-132.0, 0.0, 10.0),
        Interpolation::SmoothStep,
    );
    alex.set_bone_rotation(
        BoneId::LeftArm,
        4.5,
        Vec3::new(-18.0, 0.0, -10.0),
        Interpolation::SmoothStep,
    );
    alex.set_limb_bend(BoneId::LeftArm, 2.5, -24.0, Interpolation::SmoothStep);
    alex.set_limb_bend(BoneId::RightArm, 0.0, -18.0, Interpolation::SmoothStep);

    // Crane Director Camera orbiting gracefully above (0, 65.4, 0)
    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-5.2, 66.2, 6.8),
            target: Vec3::new(0.0, 65.4, 0.4),
            fov_degrees: 50.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        2.0,
        CameraPose {
            position: Vec3::new(0.0, 68.0, 7.6),
            target: Vec3::new(0.0, 65.3, 0.2),
            fov_degrees: 46.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        4.0,
        CameraPose {
            position: Vec3::new(5.4, 66.5, 6.0),
            target: Vec3::new(0.0, 65.4, 0.4),
            fov_degrees: 48.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(-5.2, 66.2, 6.8),
            target: Vec3::new(0.0, 65.4, 0.4),
            fov_degrees: 50.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );

    // 3-Point Dynamic Cinema 4D Studio Lighting Rig (Warm Key Spot, Cyan Rim, Soft Fill)
    let key_pos = Vec3::new(-3.8, 68.5, 4.2);
    let rim_pos = Vec3::new(4.2, 67.6, -3.8);
    let stage_center = Vec3::new(0.0, 65.2, 0.2);

    let mut stage_motes = ParticleEmitter::new(10, ParticleKind::Dust, Vec3::new(0.0, 65.2, 0.0));
    stage_motes.name = "Stage Air Motes".to_string();
    stage_motes.rate = 14.0;

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Warm Key Spot".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: (stage_center - key_pos).normalize(),
                    inner_angle_deg: 20.0,
                    outer_angle_deg: 38.0,
                },
                position: key_pos,
                color_rgb: kelvin_to_rgb(3400.0),
                kelvin: 3400.0,
                use_kelvin: true,
                intensity: 1.9,
                range: 20.0,
                volumetric_cone: true,
                volumetric_opacity: 0.26,
            },
            SceneLight {
                id: 2,
                name: "Cyan Rim Light".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: (stage_center - rim_pos).normalize(),
                    inner_angle_deg: 22.0,
                    outer_angle_deg: 44.0,
                },
                position: rim_pos,
                color_rgb: [0.18, 0.92, 1.0],
                kelvin: 9000.0,
                use_kelvin: false,
                intensity: 1.65,
                range: 18.0,
                volumetric_cone: true,
                volumetric_opacity: 0.22,
            },
            SceneLight {
                id: 3,
                name: "Soft Fill Light".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(4.2, 66.2, 3.8),
                color_rgb: kelvin_to_rgb(5600.0),
                kelvin: 5600.0,
                use_kelvin: true,
                intensity: 1.05,
                range: 16.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
        emitters: vec![stage_motes],
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.16;
    postfx.film_grain = 0.04;

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    // Clean Minimal Cinema Logic Graph (0 diagnostics)
    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([80.0, 80.0], NodeKind::OnStart);
    let n_sub = graph.add_node(
        [360.0, 80.0],
        NodeKind::ShowSubtitle {
            text: "Animation Sandbox — Press Space or F5 to preview".to_string(),
            seconds: 4.5,
        },
    );
    let _ = graph.connect((n_start, 0), (n_sub, 0));

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::VanillaMinecraft,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: false,
            title: "ANIMATION SANDBOX".to_string(),
            subtitle: "Flat Studio Stage • 3-Point Cinema 4D Lighting • Rigged Actors".to_string(),
            bg_camera_pos: [-5.2, 66.2, 6.8],
            bg_camera_target: [0.0, 65.4, 0.4],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Enter Stage".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: false,
            objective_text: "Animation Sandbox — Space plays timeline, Right-Click inserts objects"
                .to_string(),
            score_label: "FRAME".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::Vanilla1To1,
        camera_mode: CameraOverrideMode::VanillaPlayer,
        play_gamemode: PlayGamemode::Creative,
        allow_vanilla_inventory: true,
        interact_key: InteractKey::KeyF,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut extensions = BTreeMap::new();
    extensions.insert(
        WorldProjectManager::EXTENSION_KEY.to_string(),
        showcase_world_project_manager(
            "Animation Sandbox",
            WorldTemplate::Superflat {
                seed: 42,
                preset: DEFAULT_SUPERFLAT_PRESET.to_string(),
                structures: false,
            },
        )
        .to_extension_value()
        .unwrap_or(serde_json::Value::Null),
    );
    overrides.save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::creative().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::vanilla_preset().to_extension_value(),
    );
    extensions.insert(
        NPC_WORLD_EXTENSION_KEY.to_string(),
        NpcWorldState::default().to_value(),
    );
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::new("Animation Sandbox").to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.22));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.0, 64.0, 6.0]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Animation Sandbox".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(
            "// Animation Sandbox — Studio Stage Hook\nfn on_start() { log(\"Animation Sandbox stage ready.\"); }\n"
                .to_string(),
        ),
    );

    Sequence {
        name: "Animation Sandbox".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![steve, alex],
        trigger: NarrativeTrigger {
            name: "Stage_Center_Zone".to_string(),
            center: Vec3::new(0.0, 65.0, 0.0),
            size: Vec3::new(4.0, 2.5, 4.0),
            dialogue: NarrativeTrigger::demo().dialogue,
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Showcase 1: **Narrative Adventure — Eldergrove Shrine** — Real built Eldergrove Shrine at `Y = 64`
/// (stone brick archway, glowing lanterns, gold altar, campfire), Guardian NPC (`NPC_Guardian_02`),
/// rich 3-choice branching Node Graph using real Minecraft 26.3 nodes (`RunMcCommand`, `SetTimeOfDay`,
/// `GiveItem`, `SummonEntity`, `SetPostFx`, `PlayCutscene`, `ShowTitleCard`, `WorldSpeechBubble`),
/// plus `ZoneTrigger` at the archway entrance!
pub fn build_narrative_adventure_experience() -> Sequence {
    let mut edits: Vec<VoxelBlockPatch> = Vec::new();
    let y0 = 64i32;

    // 1. Eldergrove Courtyard Stone Floor (y = 63 so player & actors stand cleanly at Y = 64)
    for x in -6i32..=6 {
        for z in -6i32..=6 {
            let blk = if x.abs() <= 1 && z >= -3 {
                "minecraft:mossy_stone_bricks"
            } else if (x + z).rem_euclid(3) == 0 {
                "minecraft:cracked_stone_bricks"
            } else {
                "minecraft:stone_bricks"
            };
            edits.push(patch(x, y0 - 1, z, blk));
        }
    }

    // 2. Grand Stone Brick Archway Entrance at z = 3 (with glowing lanterns)
    for dy in 0..=3 {
        edits.push(patch(-2, y0 + dy, 3, "minecraft:stone_bricks"));
        edits.push(patch(2, y0 + dy, 3, "minecraft:stone_bricks"));
    }
    for x in -2..=2 {
        edits.push(patch(x, y0 + 4, 3, "minecraft:chiseled_stone_bricks"));
    }
    edits.push(patch(-1, y0 + 3, 3, "minecraft:mossy_stone_bricks"));
    edits.push(patch(1, y0 + 3, 3, "minecraft:mossy_stone_bricks"));
    edits.push(patch(0, y0 + 3, 3, "minecraft:lantern"));
    edits.push(patch(-2, y0 + 2, 4, "minecraft:lantern"));
    edits.push(patch(2, y0 + 2, 4, "minecraft:lantern"));

    // 3. Ancient Golden Altar at z = -3
    for x in -2..=2 {
        edits.push(patch(x, y0 - 1, -3, "minecraft:chiseled_stone_bricks"));
        edits.push(patch(x, y0 - 1, -2, "minecraft:mossy_stone_bricks"));
    }
    edits.push(patch(0, y0, -3, "minecraft:gold_block"));
    edits.push(patch(0, y0 + 1, -3, "minecraft:sea_lantern"));
    edits.push(patch(-1, y0, -3, "minecraft:chiseled_stone_bricks"));
    edits.push(patch(1, y0, -3, "minecraft:chiseled_stone_bricks"));
    edits.push(patch(-1, y0 + 1, -3, "minecraft:lantern"));
    edits.push(patch(1, y0 + 1, -3, "minecraft:lantern"));

    // Flanked ruined pillars with lanterns
    for dy in 0..=2 {
        edits.push(patch(-4, y0 + dy, -3, "minecraft:mossy_stone_bricks"));
        edits.push(patch(4, y0 + dy, -3, "minecraft:mossy_stone_bricks"));
    }
    edits.push(patch(-4, y0 + 3, -3, "minecraft:lantern"));
    edits.push(patch(4, y0 + 3, -3, "minecraft:lantern"));

    // 4. Cozy Courtyard Campfire + Oak Log Benches
    edits.push(patch(-2, y0 - 1, 0, "minecraft:cobblestone"));
    edits.push(patch(-2, y0, 0, "minecraft:campfire"));
    edits.push(patch(-3, y0, 1, "minecraft:oak_log"));
    edits.push(patch(-1, y0, 1, "minecraft:oak_log"));

    // 5. Three Treasure Pedestals for Sun Relics
    edits.push(patch(-4, y0, 1, "minecraft:chiseled_stone_bricks"));
    edits.push(patch(0, y0, -2, "minecraft:gold_block"));
    edits.push(patch(4, y0, 1, "minecraft:chiseled_stone_bricks"));
    edits.push(patch(4, y0 + 1, 0, "minecraft:lantern"));

    // Actors standing at Y = 64
    let guardian = build_actor(
        "NPC_Guardian_02",
        "kai",
        RigPalette::guardian(),
        Vec3::new(1.6, 64.0, -1.2),
        -32.0,
    );
    let explorer = build_actor(
        "Hero_Explorer",
        "alex",
        RigPalette::steve(),
        Vec3::new(-4.0, 64.0, -0.8),
        112.0,
    );

    // Director camera framing the archway, campfire, Guardian & Golden Altar
    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-4.8, 67.0, 6.4),
            target: Vec3::new(0.2, 65.3, -1.0),
            fov_degrees: 54.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        3.0,
        CameraPose {
            position: Vec3::new(3.2, 66.6, 5.4),
            target: Vec3::new(0.0, 65.2, -2.0),
            fov_degrees: 50.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(-4.8, 67.0, 6.4),
            target: Vec3::new(0.2, 65.3, -1.0),
            fov_degrees: 54.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );

    // Alternate Victory Cutscene sequence
    let mut victory_cam = CameraTrack::default();
    victory_cam.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(0.0, 66.4, 4.8),
            target: Vec3::new(0.5, 65.6, -2.5),
            fov_degrees: 48.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    victory_cam.set_key(
        2.5,
        CameraPose {
            position: Vec3::new(-3.4, 67.8, 1.6),
            target: Vec3::new(0.5, 65.6, -2.5),
            fov_degrees: 44.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    victory_cam.set_key(
        5.0,
        CameraPose {
            position: Vec3::new(3.4, 67.2, 2.4),
            target: Vec3::new(0.5, 65.6, -2.5),
            fov_degrees: 50.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    let victory_seq = NamedSequence {
        name: "Victory_Altar".to_string(),
        duration: 5.0,
        fps: 60.0,
        camera: victory_cam,
        actors: vec![guardian.clone()],
        audio_tracks: Vec::new(),
        audio_clips: Vec::new(),
    };

    // Rich Branching Quest NodeGraph (0 validation diagnostics) using real Minecraft 26.3 nodes:
    // RunMcCommand, SetTimeOfDay, GiveItem, SummonEntity, SetPostFx, PlayCutscene, ShowTitleCard, WorldSpeechBubble
    let mut graph = NodeGraph::new();

    // Branch A: OnStart -> Objective -> Title Card -> Clear Weather
    let n_start = graph.add_node([60.0, 60.0], NodeKind::OnStart);
    let n_obj = graph.add_node(
        [300.0, 60.0],
        NodeKind::SetObjective {
            text: "Step under the Archway & speak with the Eldergrove Guardian [F]".to_string(),
        },
    );
    let n_intro_title = graph.add_node(
        [580.0, 60.0],
        NodeKind::ShowTitleCard {
            title: "ELDERGROVE SHRINE".to_string(),
            subtitle: "An interactive Minecraft 26.3 Narrative Adventure".to_string(),
            seconds: 3.8,
        },
    );
    let n_weather = graph.add_node(
        [860.0, 60.0],
        NodeKind::RunMcCommand {
            command: "/weather clear".to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_obj, 0));
    let _ = graph.connect((n_obj, 0), (n_intro_title, 0));
    let _ = graph.connect((n_intro_title, 0), (n_weather, 0));

    // Branch B: Archway Entrance ZoneTrigger -> Guardian Greeting + Cinema PostFX
    let n_arch = graph.add_node(
        [60.0, 220.0],
        NodeKind::OnTriggerEnter {
            zone: "shrine_archway_entrance".to_string(),
        },
    );
    let n_arch_bubble = graph.add_node(
        [340.0, 220.0],
        NodeKind::WorldSpeechBubble {
            speaker: "NPC_Guardian_02".to_string(),
            text: "Welcome beneath the Eldergrove Archway! Approach the Golden Altar and press [F]."
                .to_string(),
            seconds: 4.5,
        },
    );
    let n_arch_fx = graph.add_node(
        [640.0, 220.0],
        NodeKind::SetPostFx {
            preset: "Cinema 35mm".to_string(),
            intensity: 0.65,
        },
    );
    let _ = graph.connect((n_arch, 0), (n_arch_bubble, 0));
    let _ = graph.connect((n_arch_bubble, 0), (n_arch_fx, 0));

    // Branch C: Guardian NPC Interaction -> Speech Bubble -> 3 Meaningful Dialogue Choices
    let n_talk = graph.add_node(
        [60.0, 460.0],
        NodeKind::OnNpcInteract {
            npc: "NPC_Guardian_02".to_string(),
        },
    );
    let n_greet = graph.add_node(
        [320.0, 460.0],
        NodeKind::WorldSpeechBubble {
            speaker: "NPC_Guardian_02".to_string(),
            text: "Traveler! The Golden Altar responds to your resolve. How will you awaken Eldergrove?"
                .to_string(),
            seconds: 4.5,
        },
    );
    let n_choice = graph.add_node(
        [620.0, 460.0],
        NodeKind::Choice {
            prompt: "Choose your Shrine Blessing:".to_string(),
            options: vec![
                "Invoke Golden Sunset & Claim Relic Blessing".to_string(),
                "Summon an Allay Spirit Guide at the Altar".to_string(),
                "Awaken Twilight Mood (Dramatic Cinema FX)".to_string(),
            ],
        },
    );

    // Choice 0: Solar Blessing -> SetVar -> SetTimeOfDay(sunset) -> GiveItem(emeralds) -> PlayCutscene
    let n_c0_var = graph.add_node(
        [940.0, 320.0],
        NodeKind::SetVar {
            name: "shrine_path".to_string(),
            value: Value::Text("solar".to_string()),
        },
    );
    let n_c0_time = graph.add_node([1200.0, 320.0], NodeKind::SetTimeOfDay { time: 0.49 });
    let n_c0_give = graph.add_node(
        [1460.0, 320.0],
        NodeKind::GiveItem {
            item: "minecraft:emerald".to_string(),
            count: 5,
        },
    );
    let n_c0_cut = graph.add_node(
        [1720.0, 320.0],
        NodeKind::PlayCutscene {
            sequence: "Victory_Altar".to_string(),
        },
    );

    // Choice 1: Summon Allay Guide -> SetVar -> SummonEntity -> RunMcCommand -> WorldSpeechBubble
    let n_c1_var = graph.add_node(
        [940.0, 480.0],
        NodeKind::SetVar {
            name: "shrine_path".to_string(),
            value: Value::Text("spirit".to_string()),
        },
    );
    let n_c1_summon = graph.add_node(
        [1200.0, 480.0],
        NodeKind::SummonEntity {
            kind: "minecraft:allay".to_string(),
            pos: [0.0, 66.0, -2.0],
            custom_name: "Shrine Spirit".to_string(),
        },
    );
    let n_c1_cmd = graph.add_node(
        [1480.0, 480.0],
        NodeKind::RunMcCommand {
            command: "/time set 12500".to_string(),
        },
    );
    let n_c1_say = graph.add_node(
        [1740.0, 480.0],
        NodeKind::WorldSpeechBubble {
            speaker: "NPC_Guardian_02".to_string(),
            text: "A Shrine Spirit answers your call! Follow its glow across the ruins.".to_string(),
            seconds: 4.2,
        },
    );

    // Choice 2: Twilight Ritual -> SetVar -> SetTimeOfDay(night) -> SetPostFx -> ShowTitleCard
    let n_c2_var = graph.add_node(
        [940.0, 640.0],
        NodeKind::SetVar {
            name: "shrine_path".to_string(),
            value: Value::Text("twilight".to_string()),
        },
    );
    let n_c2_time = graph.add_node([1200.0, 640.0], NodeKind::SetTimeOfDay { time: 0.78 });
    let n_c2_fx = graph.add_node(
        [1460.0, 640.0],
        NodeKind::SetPostFx {
            preset: "Moody Cave".to_string(),
            intensity: 0.72,
        },
    );
    let n_c2_title = graph.add_node(
        [1720.0, 640.0],
        NodeKind::ShowTitleCard {
            title: "TWILIGHT OF ELDERGROVE".to_string(),
            subtitle: "Ancient lanterns awaken beneath the moon".to_string(),
            seconds: 3.6,
        },
    );

    let _ = graph.connect((n_talk, 0), (n_greet, 0));
    let _ = graph.connect((n_greet, 0), (n_choice, 0));
    let _ = graph.connect((n_choice, 0), (n_c0_var, 0));
    let _ = graph.connect((n_c0_var, 0), (n_c0_time, 0));
    let _ = graph.connect((n_c0_time, 0), (n_c0_give, 0));
    let _ = graph.connect((n_c0_give, 0), (n_c0_cut, 0));

    let _ = graph.connect((n_choice, 1), (n_c1_var, 0));
    let _ = graph.connect((n_c1_var, 0), (n_c1_summon, 0));
    let _ = graph.connect((n_c1_summon, 0), (n_c1_cmd, 0));
    let _ = graph.connect((n_c1_cmd, 0), (n_c1_say, 0));

    let _ = graph.connect((n_choice, 2), (n_c2_var, 0));
    let _ = graph.connect((n_c2_var, 0), (n_c2_time, 0));
    let _ = graph.connect((n_c2_time, 0), (n_c2_fx, 0));
    let _ = graph.connect((n_c2_fx, 0), (n_c2_title, 0));

    // Branch D: All 3 Sun Relics collected victory sequence
    let n_all = graph.add_node(
        [60.0, 760.0],
        NodeKind::OnTriggerEnter {
            zone: "all_relics_collected".to_string(),
        },
    );
    let n_title = graph.add_node(
        [340.0, 760.0],
        NodeKind::ShowTitleCard {
            title: "ELDERGROVE RESTORED".to_string(),
            subtitle: "All 3 Sun Relics returned to the Golden Altar!".to_string(),
            seconds: 4.0,
        },
    );
    let n_reward = graph.add_node(
        [640.0, 760.0],
        NodeKind::GiveItem {
            item: "minecraft:nether_star".to_string(),
            count: 1,
        },
    );
    let n_cut = graph.add_node(
        [920.0, 760.0],
        NodeKind::PlayCutscene {
            sequence: "Victory_Altar".to_string(),
        },
    );
    let _ = graph.connect((n_all, 0), (n_title, 0));
    let _ = graph.connect((n_title, 0), (n_reward, 0));
    let _ = graph.connect((n_reward, 0), (n_cut, 0));

    // Cinematics at Y = 64: Golden Sunset + Warm Campfire + Altar Volumetric Spot + Fire/Embers/Magic Particles
    let mut campfire_fire =
        ParticleEmitter::new(10, ParticleKind::Fire, Vec3::new(-1.5, 64.45, 0.5));
    campfire_fire.name = "Campfire Flames".to_string();
    campfire_fire.rate = 22.0;
    let mut campfire_embers =
        ParticleEmitter::new(11, ParticleKind::Embers, Vec3::new(-1.5, 64.75, 0.5));
    campfire_embers.name = "Sunset Embers".to_string();
    let mut altar_magic =
        ParticleEmitter::new(12, ParticleKind::Magic, Vec3::new(0.5, 65.6, -2.5));
    altar_magic.name = "Altar Aura".to_string();
    altar_magic.color_rgb = [1.0, 0.85, 0.32];

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Campfire Glow".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-1.5, 65.25, 0.5),
                color_rgb: kelvin_to_rgb(2400.0),
                kelvin: 2400.0,
                use_kelvin: true,
                intensity: 1.85,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
            SceneLight {
                id: 2,
                name: "Altar Sunbeam".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(0.0, -0.88, -0.47).normalize(),
                    inner_angle_deg: 16.0,
                    outer_angle_deg: 34.0,
                },
                position: Vec3::new(0.5, 69.4, -0.6),
                color_rgb: kelvin_to_rgb(3600.0),
                kelvin: 3600.0,
                use_kelvin: true,
                intensity: 1.75,
                range: 18.0,
                volumetric_cone: true,
                volumetric_opacity: 0.30,
            },
            SceneLight {
                id: 3,
                name: "Archway Lantern Rim".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.5, 67.2, 3.2),
                color_rgb: kelvin_to_rgb(2800.0),
                kelvin: 2800.0,
                use_kelvin: true,
                intensity: 1.35,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig {
            preset: AtmospherePreset::GoldenSunset,
            fog_enabled: true,
            fog_color: [0.92, 0.56, 0.34],
            fog_start: 28.0,
            fog_end: 120.0,
            haze_intensity: 0.26,
            ambient_tint: [1.0, 0.86, 0.72],
        },
        emitters: vec![campfire_fire, campfire_embers, altar_magic],
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.22;
    postfx.film_grain = 0.08;
    postfx.temperature = 0.10;
    postfx.saturation = 1.08;

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::VanillaMinecraft,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "ELDERGROVE SHRINE".to_string(),
            subtitle: "Branching Narrative Adventure • Real Minecraft 26.3 Shrine".to_string(),
            bg_camera_pos: [-4.8, 67.0, 6.4],
            bg_camera_target: [0.2, 65.3, -1.0],
            theme: MenuStyle::VanillaMinecraft,
            buttons: vec![
                MenuButtonDef {
                    label: "Play Adventure".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Talk to Guardian".to_string(),
                    action: MenuButtonAction::FireLogicEvent("NPC_Guardian_02".to_string()),
                },
                MenuButtonDef {
                    label: "Options".to_string(),
                    action: MenuButtonAction::OpenOptions,
                },
                MenuButtonDef {
                    label: "Quit to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: false,
            objective_text: "Enter the Archway & speak with the Eldergrove Guardian [E]".to_string(),
            score_label: "RELICS".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    // NPC AI & World Interactions (Guardian Talk + Archway Entrance ZoneTrigger + Noir Memory Zone)
    let npc_world = NpcWorldState {
        agents: vec![NpcAgentState {
            actor_name: "NPC_Guardian_02".to_string(),
            behavior: NpcBehaviorKind::LookAtPlayer,
            current_waypoint: 0,
            pos: Vec3::new(1.6, 64.0, -1.2),
            yaw_deg: -32.0,
            walk_phase: 0.0,
            moving: false,
        }],
        interactions: vec![
            WorldInteraction {
                id: "talk_guardian".to_string(),
                label: "[F] Talk to Eldergrove Guardian".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "NPC_Guardian_02".to_string(),
                },
                position: Vec3::new(1.6, 64.9, -1.2),
                radius: 4.2,
                event_name: "talk_guardian".to_string(),
                one_shot: false,
                triggered: false,
                ..WorldInteraction::default()
            },
            WorldInteraction {
                id: "shrine_archway_entrance".to_string(),
                label: "Shrine Archway Entrance (Noir + Twine Dialogue)".to_string(),
                kind: InteractionKind::ZoneTrigger,
                position: Vec3::new(0.0, 64.9, 3.0),
                radius: 2.8,
                event_name: "shrine_archway_entrance".to_string(),
                one_shot: false,
                triggered: false,
                invisible_in_play: true,
                repeatable: true,
                actions: vec![
                    TriggerAction::StartDialogueTree {
                        passage_title: "Arrival".to_string(),
                    },
                    TriggerAction::TransitionPostFx {
                        preset: "Noir".to_string(),
                        duration_s: 2.5,
                    },
                ],
                ..WorldInteraction::default()
            },
        ],
    };

    let collectibles = vec![
        CollectibleItem {
            id: 1,
            pos: Vec3::new(-3.5, 65.55, 1.5),
            item_id: "minecraft:sun_relic_west".to_string(),
            points: 100,
            collected: false,
        },
        CollectibleItem {
            id: 2,
            pos: Vec3::new(0.5, 65.55, -1.5),
            item_id: "minecraft:sun_relic_altar".to_string(),
            points: 150,
            collected: false,
        },
        CollectibleItem {
            id: 3,
            pos: Vec3::new(4.5, 65.55, 1.5),
            item_id: "minecraft:sun_relic_east".to_string(),
            points: 100,
            collected: false,
        },
    ];

    let rhai_script = r#"// Eldergrove Shrine — Narrative Adventure Script
fn on_start() {
    log("Eldergrove Shrine initialized at Y=64 with 3 branching dialogue paths.");
}
fn on_trigger(zone) {
    if zone == "shrine_archway_entrance" {
        log("Player stepped through the Eldergrove Stone Archway!");
    } else if zone == "all_relics_collected" {
        log("All 3 Sun Relics collected! Playing Victory Altar cutscene.");
    }
}
"#;

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::Vanilla1To1,
        camera_mode: CameraOverrideMode::VanillaPlayer,
        play_gamemode: PlayGamemode::Adventure,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_item_drop: false,
        interact_key: InteractKey::KeyF,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut extensions = BTreeMap::new();
    extensions.insert(
        WorldProjectManager::EXTENSION_KEY.to_string(),
        showcase_world_project_manager(
            "Eldergrove Shrine",
            WorldTemplate::VanillaOverworld {
                seed: 2026,
                structures: true,
            },
        )
        .to_extension_value()
        .unwrap_or(serde_json::Value::Null),
    );
    overrides.save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::survival().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::rpg_preset().to_extension_value(),
    );
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::demo_twine_story().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        "collectibles".to_string(),
        serde_json::to_value(&collectibles).unwrap_or(serde_json::Value::Null),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.49));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.0, 64.0, 5.5]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Eldergrove Shrine".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "Eldergrove Shrine".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![guardian, explorer],
        trigger: NarrativeTrigger {
            name: "Altar_Sanctuary_Zone".to_string(),
            center: Vec3::new(0.5, 65.0, -1.8),
            size: Vec3::new(3.2, 2.4, 2.8),
            dialogue: NarrativeTrigger::demo().dialogue,
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: vec![victory_seq],
        extensions,
    }
}

/// Showcase 1 alias: **Ruins of Eldergrove** Mini-RPG experience (delegates to the upgraded
/// Y=64 [`build_narrative_adventure_experience`]).
pub fn build_mini_rpg_experience() -> Sequence {
    build_narrative_adventure_experience()
}

/// Showcase 2: **The Whispering Cave** — NarrativeCraft / Ink story experience with dramatic
/// moody cave mouth, Chloe escort NPC AI, 35mm DoF + letterbox PostFX, volumetric cave beam,
/// and compiled Ink story graph.
pub fn build_narrative_cave_experience() -> Sequence {
    let mut edits: Vec<VoxelBlockPatch> = Vec::new();

    // Mossy stone forest trail leading straight into the Whispering Cave mouth
    for z in -7..=5 {
        edits.push(patch(0, -1, z, "minecraft:mossy_cobblestone"));
        if z % 2 == 0 {
            edits.push(patch(-1, -1, z, "minecraft:moss_block"));
            edits.push(patch(1, -1, z, "minecraft:mossy_stone_bricks"));
        }
    }

    // Rugged deepslate + mossy cliff wall & hollow cave mouth (z = -4..-8)
    for x in -7i32..=7 {
        for z in -8i32..=-4 {
            for y in 0i32..=6 {
                let in_opening = (-2..=2).contains(&x) && y <= 3 && !(x.abs() == 2 && y == 3);
                if in_opening && z > -8 {
                    edits.push(patch(x, y, z, "minecraft:air"));
                    continue;
                }
                let is_cliff = z <= -5
                    || x.abs() >= 3
                    || y >= 4
                    || (x.abs() == 2 && y == 3);
                if is_cliff {
                    // Taper cliff roof naturally at outer edges
                    if y == 6 && x.abs() >= 5 {
                        continue;
                    }
                    if y == 5 && x.abs() >= 6 {
                        continue;
                    }
                    let blk = if y >= 5 {
                        "minecraft:moss_block"
                    } else if (x + y + z).rem_euclid(4) == 0 {
                        "minecraft:mossy_cobblestone"
                    } else if (x * 3 + z).rem_euclid(3) == 0 {
                        "minecraft:cobbled_deepslate"
                    } else {
                        "minecraft:deepslate"
                    };
                    edits.push(patch(x, y, z, blk));
                }
            }
        }
    }
    // Glowing cave mouth sconces & amethyst crystals
    edits.push(patch(0, 3, -4, "minecraft:soul_lantern"));
    edits.push(patch(-2, 1, -4, "minecraft:sea_lantern"));
    edits.push(patch(2, 1, -4, "minecraft:sea_lantern"));
    edits.push(patch(-2, 0, -6, "minecraft:amethyst_block"));
    edits.push(patch(2, 0, -6, "minecraft:amethyst_block"));
    edits.push(patch(0, 0, -6, "minecraft:sea_lantern"));
    edits.push(patch(1, 0, -7, "minecraft:soul_lantern"));

    // Trailhead mossy stump with warm lantern + glowing campfire near Chloe
    edits.push(patch(-2, 0, 0, "minecraft:spruce_log"));
    edits.push(patch(-2, 1, 0, "minecraft:lantern"));
    edits.push(patch(2, 0, 1, "minecraft:campfire"));
    edits.push(patch(3, 0, 0, "minecraft:spruce_log"));
    edits.push(patch(3, 1, 0, "minecraft:lantern"));

    // Additional moody dark spruce tree framing the right side
    for y in 0..=5 {
        edits.push(patch(5, y, -1, "minecraft:spruce_log"));
    }
    for lx in -2i32..=2 {
        for lz in -2i32..=2 {
            for ly in 2..=4 {
                if lx == 0 && lz == 0 {
                    continue;
                }
                if lx.abs() == 2 && lz.abs() == 2 && ly >= 3 {
                    continue;
                }
                edits.push(patch(5 + lx, ly, -1 + lz, "minecraft:spruce_leaves"));
            }
        }
    }
    edits.push(patch(5, 6, -1, "minecraft:spruce_leaves"));

    // Chloe actor standing beside the warm trailhead campfire looking toward the player
    let chloe = build_actor(
        "Chloe",
        "alex",
        RigPalette::guardian(),
        Vec3::new(1.5, 0.0, 1.1),
        -34.0,
    );

    let story_source = r#"// The Whispering Cave — NarrativeCraft Story Script
#trigger Chloe

=== intro ===
#title Everything here runs in-game! | The Whispering Cave — Chapter I
#fade 0.0 1.2
#fx Moody Horror Cave 0.72
#sound cave_rumble
#objective Follow Chloe to the Whispering Cave
Chloe: "All right, we are not too far from the cave."
#wait 2.2
#give minecraft:filled_map 1
Chloe: "Use the map if you get lost in the mist."
* [You don't know what's inside?] -> ask_cave
* [I wonder what's inside...] -> wonder_cave

=== ask_cave ===
~ cave_trust = "cautious"
#sound dialogue_open
Chloe: "We are going to find out together. Just stay close."
#wait 2.0
Chloe: "Keep your lantern up — the stone hums louder ahead."
-> cave_threshold

=== wonder_cave ===
~ cave_trust = "curious"
#sound quest_complete
Chloe: "Some say ancient builders left a star crystal deep inside."
-> cave_threshold

=== cave_threshold ===
#npc_follow Chloe true
#objective Enter the Whispering Cave with Chloe
#sound cave_rumble
Chloe: "Here we are. Listen closely — the cave is whispering."
"#;

    let graph = compile_story_to_graph(story_source, "Chloe")
        .expect("narrative_cave story script must compile cleanly");

    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-2.8, 2.3, 5.4),
            target: Vec3::new(0.4, 1.5, -2.8),
            fov_degrees: 42.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(-1.8, 2.0, 4.2),
            target: Vec3::new(0.4, 1.5, -3.5),
            fov_degrees: 40.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );

    // Moody twilight lighting + cyan volumetric cave beam + warm lantern near Chloe
    let mut dust = ParticleEmitter::new(10, ParticleKind::Dust, Vec3::new(0.0, 1.4, -1.2));
    dust.name = "Forest Mist Motes".to_string();
    dust.rate = 16.0;
    let mut cave_wisps = ParticleEmitter::new(11, ParticleKind::Magic, Vec3::new(0.2, 1.1, -4.5));
    cave_wisps.name = "Cave Whisper Wisps".to_string();
    cave_wisps.color_rgb = [0.22, 0.90, 1.0];
    cave_wisps.rate = 20.0;

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Cave Soul Beam".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(0.0, -0.58, 0.81).normalize(),
                    inner_angle_deg: 18.0,
                    outer_angle_deg: 38.0,
                },
                position: Vec3::new(0.2, 3.4, -5.2),
                color_rgb: [0.20, 0.88, 1.0],
                kelvin: 9200.0,
                use_kelvin: false,
                intensity: 2.2,
                range: 18.0,
                volumetric_cone: true,
                volumetric_opacity: 0.36,
            },
            SceneLight {
                id: 2,
                name: "Trail Lantern".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-1.6, 1.6, 0.6),
                color_rgb: kelvin_to_rgb(2600.0),
                kelvin: 2600.0,
                use_kelvin: true,
                intensity: 1.65,
                range: 11.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
            SceneLight {
                id: 3,
                name: "Amethyst Depths".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.6, 1.2, -6.5),
                color_rgb: [0.68, 0.28, 1.0],
                kelvin: 8000.0,
                use_kelvin: false,
                intensity: 1.5,
                range: 12.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig {
            preset: AtmospherePreset::MoodyCave,
            fog_enabled: true,
            fog_color: [0.16, 0.22, 0.34],
            fog_start: 16.0,
            fog_end: 72.0,
            haze_intensity: 0.28,
            ambient_tint: [0.74, 0.80, 0.96],
        },
        emitters: vec![dust, cave_wisps],
    };

    let mut lens = CameraLensConfig::default();
    lens.apply_preset(LensPreset::Cinema35mm);
    lens.dof_enabled = true;
    lens.focus_distance = 6.2;
    lens.dof_strength = 0.32;
    lens.aperture_fstop = 2.4;

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
    postfx.exposure = 0.16;
    postfx.contrast = 1.12;
    postfx.saturation = 1.04;
    postfx.temperature = -0.08;
    postfx.vignette = 0.22;
    postfx.chromatic_aberration = 0.08;
    postfx.film_grain = 0.10;
    postfx.letterbox_aspect = 2.39;

    let cinematics = CinematicsState {
        lighting,
        lens,
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::VanillaMinecraft,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "THE WHISPERING CAVE".to_string(),
            subtitle: "An interactive NarrativeCraft story running natively in MC Rust Studio"
                .to_string(),
            bg_camera_pos: [-2.4, 2.3, 6.2],
            bg_camera_target: [0.3, 1.5, -2.5],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Begin Chapter I".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Speak with Chloe".to_string(),
                    action: MenuButtonAction::FireLogicEvent("Chloe".to_string()),
                },
                MenuButtonDef {
                    label: "Options".to_string(),
                    action: MenuButtonAction::OpenOptions,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: false,
            objective_text: "Talk to Chloe [E] at the Whispering Cave trailhead".to_string(),
            score_label: "SCORE".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let npc_world = NpcWorldState {
        agents: vec![NpcAgentState {
            actor_name: "Chloe".to_string(),
            behavior: NpcBehaviorKind::LeadPlayerTo {
                points: vec![Vec3::new(0.4, 0.0, -2.0), Vec3::new(0.2, 0.0, -4.6)],
                wait_dist: 5.5,
                speed: 2.6,
            },
            current_waypoint: 0,
            pos: Vec3::new(1.5, 0.0, 1.1),
            yaw_deg: -34.0,
            walk_phase: 0.0,
            moving: false,
        }],
        interactions: vec![WorldInteraction {
            id: "talk_chloe".to_string(),
            label: "[F] Talk to Chloe".to_string(),
            kind: InteractionKind::NpcTalk {
                npc_name: "Chloe".to_string(),
            },
            position: Vec3::new(1.5, 0.9, 1.1),
            radius: 4.5,
            event_name: "talk_chloe".to_string(),
            one_shot: false,
            triggered: false,
            ..WorldInteraction::default()
        }],
    };

    let mut overrides = EngineOverrides {
        hud_mode: HudOverrideMode::SelectiveLayers,
        camera_mode: CameraOverrideMode::VanillaPlayer,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };
    overrides.set_layer_hidden("minecraft:player_health", true);

    let mut extensions = BTreeMap::new();
    extensions.insert(
        WorldProjectManager::EXTENSION_KEY.to_string(),
        showcase_world_project_manager(
            "The Whispering Cave",
            WorldTemplate::VanillaOverworld {
                seed: 7331,
                structures: true,
            },
        )
        .to_extension_value()
        .unwrap_or(serde_json::Value::Null),
    );
    overrides.save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        "story_script".to_string(),
        serde_json::Value::String(story_source.to_string()),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.475));
    extensions.insert("world_spawn".to_string(), serde_json::json!([-1.4, 0.0, 4.2]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("The Whispering Cave".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(
            "// The Whispering Cave — NarrativeCraft Hook\nfn on_start() { log(\"Chapter I ready.\"); }\n"
                .to_string(),
        ),
    );

    Sequence {
        name: "The Whispering Cave".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![chloe],
        trigger: NarrativeTrigger {
            name: "Cave_Threshold_Zone".to_string(),
            center: Vec3::new(0.2, 1.2, -4.0),
            size: Vec3::new(3.5, 2.5, 2.5),
            dialogue: NarrativeTrigger::demo().dialogue,
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Showcase 3: **MineRunners: Subway Dash** — 3-Lane Minecraft Subway Surfers arcade runner!
///
/// Exact lane collision alignment (`lane_spacing = 2.0`, `HALF_WIDTH = 0.26`):
/// - Lane `-1` (`x = -2.0`) -> voxel columns `x in {-3, -2}`
/// - Lane `0`  (`x =  0.0`) -> voxel columns `x in {-1,  0}`
/// - Lane `+1` (`x = +2.0`) -> voxel columns `x in { 1,  2}`
/// - Raised neon curbs at `x = -4` and `x = +3`, arch pillars at `x = -5` and `x = +4`.
pub fn build_subway_surfer_experience() -> Sequence {
    let mut edits: Vec<VoxelBlockPatch> = Vec::new();

    // 1. Clear all base Courtyard Studio props along the entire starting zone so nothing blocks the runway
    for z in -6..=12 {
        for x in -6..=6 {
            for y in 0..=6 {
                edits.push(patch(x, y, z, "minecraft:air"));
            }
        }
    }

    // 2. Build 104-block 3-lane Neon Subway Track (z = -6..=98)
    for z in -6i32..=98 {
        for x in -4i32..=3 {
            let floor_blk = if x == -4 || x == 3 {
                "minecraft:purple_concrete"
            } else if z.rem_euclid(8) == 0 && (x == -2 || x == 0 || x == 2) {
                "minecraft:sea_lantern"
            } else if x == -2 || x == -3 {
                "minecraft:polished_deepslate"
            } else if x == -1 || x == 0 {
                "minecraft:deepslate_tiles"
            } else {
                "minecraft:polished_deepslate"
            };
            edits.push(patch(x, -1, z, floor_blk));
        }

        // Raised vibrant neon curbs flanking the 3 lanes
        let curb_blk = if z.rem_euclid(4) < 2 {
            "minecraft:cyan_concrete"
        } else {
            "minecraft:magenta_concrete"
        };
        edits.push(patch(-4, 0, z, curb_blk));
        edits.push(patch(3, 0, z, curb_blk));
    }

    // 3. Vibrant Neon Subway Arches every 12 blocks
    for &az in &[8, 20, 32, 44, 56, 68, 80, 92] {
        for y in 0..=4 {
            let col_blk = if y == 2 {
                "minecraft:sea_lantern"
            } else {
                "minecraft:deepslate_bricks"
            };
            edits.push(patch(-5, y, az, col_blk));
            edits.push(patch(4, y, az, col_blk));
        }
        for x in -5..=4 {
            let beam_blk = if x == -1 || x == 0 {
                "minecraft:glowstone"
            } else if (x + az).rem_euclid(2) == 0 {
                "minecraft:cyan_concrete"
            } else {
                "minecraft:magenta_concrete"
            };
            edits.push(patch(x, 5, az, beam_blk));
        }
    }

    // Helper closures for exact lane voxel columns
    let lane_cols = |lane: i32| -> [i32; 2] {
        match lane {
            -1 => [-3, -2],
            0 => [-1, 0],
            _ => [1, 2],
        }
    };

    // 4. Low 1-block Jump Hurdles (y = 0, jump cleanly over with Space!)
    for &(z, lane) in &[
        (16, 0),
        (28, -1),
        (28, 1),
        (42, 0),
        (58, -1),
        (58, 0),
        (74, 1),
    ] {
        for x in lane_cols(lane) {
            edits.push(patch(x, 0, z, "minecraft:redstone_block"));
        }
    }

    // 5. High Overhead Slide Barriers (y = 1..=2, leaving y = 0 open to slide underneath with S!)
    for &(z, lane, blk) in &[
        (24, 0, "minecraft:oak_planks"),
        (38, 1, "minecraft:cyan_concrete"),
        (52, 0, "minecraft:magenta_concrete"),
        (66, -1, "minecraft:cyan_concrete"),
        (84, 0, "minecraft:gold_block"),
    ] {
        for x in lane_cols(lane) {
            edits.push(patch(x, 1, z, blk));
            edits.push(patch(x, 2, z, "minecraft:glowstone"));
        }
    }

    // 6. Full Subway Train-Car Blockers (3 blocks long, 2 blocks tall — dodge with A/D!)
    for &(z_start, lane, body_blk) in &[
        (11, 1, "minecraft:blue_concrete"),
        (11, -1, "minecraft:orange_concrete"),
        (33, -1, "minecraft:orange_concrete"),
        (47, 1, "minecraft:lime_concrete"),
        (62, 0, "minecraft:red_concrete"),
        (77, -1, "minecraft:blue_concrete"),
    ] {
        for dz in 0..=2 {
            for x in lane_cols(lane) {
                let blk = if dz == 0 {
                    "minecraft:glowstone"
                } else {
                    body_blk
                };
                edits.push(patch(x, 0, z_start + dz, blk));
                edits.push(patch(x, 1, z_start + dz, body_blk));
            }
        }
    }

    // 7. Grand Gold/Diamond Finish Gate at z = 95
    for y in 0..=5 {
        edits.push(patch(-4, y, 95, "minecraft:gold_block"));
        edits.push(patch(3, y, 95, "minecraft:gold_block"));
    }
    for x in -4..=3 {
        edits.push(patch(x, 5, 95, "minecraft:diamond_block"));
    }

    // 8. 28 Floating Glowing Coins & Jump-Arc Diamond Gems along the 3 lanes
    let mut collectibles: Vec<CollectibleItem> = Vec::new();
    let mut cid = 1u32;
    let mut push_coin = |lane: i32, y: f32, z: f32, item_id: &str, pts: u32| {
        collectibles.push(CollectibleItem {
            id: cid,
            pos: Vec3::new(lane as f32 * 2.0, y, z),
            item_id: item_id.to_string(),
            points: pts,
            collected: false,
        });
        cid += 1;
    };

    // Opening center lane welcome coin trail
    for &z in &[4.0, 6.0, 8.0, 10.0, 12.0] {
        push_coin(0, 0.95, z, "minecraft:gold_nugget", 25);
    }
    // Jump arc diamond over z=16 center hurdle
    push_coin(0, 1.95, 16.0, "minecraft:diamond", 100);
    // Side lane coin streak
    for &z in &[18.0, 20.0, 22.0] {
        push_coin(1, 0.95, z, "minecraft:gold_nugget", 25);
    }
    // Low slide emerald under z=24 overhead bar
    push_coin(0, 0.55, 24.0, "minecraft:emerald", 75);
    // Center safe trail past dual hurdles at z=28
    for &z in &[27.0, 29.0, 31.0] {
        push_coin(0, 0.95, z, "minecraft:gold_nugget", 25);
    }
    // Right/Left lane gems
    for &z in &[34.0, 36.0] {
        push_coin(1, 0.95, z, "minecraft:gold_nugget", 25);
    }
    push_coin(1, 0.55, 38.0, "minecraft:emerald", 75);
    push_coin(0, 1.95, 42.0, "minecraft:diamond", 100);
    for &z in &[46.0, 48.0, 50.0] {
        push_coin(-1, 0.95, z, "minecraft:gold_nugget", 25);
    }
    push_coin(0, 0.55, 52.0, "minecraft:emerald", 75);
    for &z in &[56.0, 58.0, 60.0] {
        push_coin(1, 0.95, z, "minecraft:gold_nugget", 25);
    }
    push_coin(-1, 0.55, 66.0, "minecraft:emerald", 75);
    for &z in &[70.0, 74.0, 80.0, 88.0] {
        push_coin(0, 1.15, z, "minecraft:diamond", 100);
    }

    // Cheering spectators safely outside the neon curbs
    let spec_left = build_actor(
        "Spectator_Left",
        "steve",
        RigPalette::steve(),
        Vec3::new(-5.2, 0.0, 9.5),
        90.0,
    );
    let spec_right = build_actor(
        "Spectator_Right",
        "kai",
        RigPalette::guardian(),
        Vec3::new(4.8, 0.0, 16.5),
        -90.0,
    );

    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(0.0, 3.8, -5.4),
            target: Vec3::new(0.0, 1.4, 14.0),
            fov_degrees: 68.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );

    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([80.0, 80.0], NodeKind::OnStart);
    let n_mode = graph.add_node(
        [340.0, 80.0],
        NodeKind::SetPlayerMode {
            mode: "LaneRunner3D".to_string(),
        },
    );
    let n_obj = graph.add_node(
        [640.0, 80.0],
        NodeKind::SetObjective {
            text: "Outrun the Warden! A/D Switch Lanes | SPACE Jump | S Slide | R Restart"
                .to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_mode, 0));
    let _ = graph.connect((n_mode, 0), (n_obj, 0));

    // Vibrant Neon Night lighting + volumetric cyan arch spotlight + magic sparks
    let mut sparks_l = ParticleEmitter::new(10, ParticleKind::Magic, Vec3::new(-4.0, 2.2, 8.0));
    sparks_l.name = "Neon Arch Sparks L".to_string();
    sparks_l.color_rgb = [0.18, 0.94, 1.0];
    let mut sparks_r = ParticleEmitter::new(11, ParticleKind::Magic, Vec3::new(3.0, 2.2, 8.0));
    sparks_r.name = "Neon Arch Sparks R".to_string();
    sparks_r.color_rgb = [1.0, 0.24, 0.86];

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Neon Start Beam".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(0.0, -0.78, 0.62).normalize(),
                    inner_angle_deg: 20.0,
                    outer_angle_deg: 42.0,
                },
                position: Vec3::new(0.0, 5.0, 8.0),
                color_rgb: [0.22, 0.92, 1.0],
                kelvin: 9000.0,
                use_kelvin: false,
                intensity: 1.9,
                range: 18.0,
                volumetric_cone: true,
                volumetric_opacity: 0.26,
            },
            SceneLight {
                id: 2,
                name: "Magenta Arch 1".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 4.2, 20.0),
                color_rgb: [1.0, 0.22, 0.85],
                kelvin: 6500.0,
                use_kelvin: false,
                intensity: 1.8,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 3,
                name: "Cyan Arch 2".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 4.2, 32.0),
                color_rgb: [0.18, 0.95, 1.0],
                kelvin: 8500.0,
                use_kelvin: false,
                intensity: 1.8,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 4,
                name: "Gold Hurdle Glow".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 3.6, 44.0),
                color_rgb: [1.0, 0.82, 0.20],
                kelvin: 3200.0,
                use_kelvin: false,
                intensity: 1.7,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 5,
                name: "Officer Warden Alert".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 2.8, -2.5),
                color_rgb: [0.16, 0.88, 0.96],
                kelvin: 9500.0,
                use_kelvin: false,
                intensity: 2.0,
                range: 16.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig {
            preset: AtmospherePreset::NeonNight,
            fog_enabled: true,
            fog_color: [0.06, 0.04, 0.16],
            fog_start: 30.0,
            fog_end: 110.0,
            haze_intensity: 0.36,
            ambient_tint: [0.70, 0.62, 1.0],
        },
        emitters: vec![sparks_l, sparks_r],
    };

    let postfx = PostFxStack {
        enabled: true,
        preset: PostFxPreset::Custom,
        exposure: 0.08,
        contrast: 1.16,
        saturation: 1.24,
        temperature: -0.06,
        tint: 0.10,
        vignette: 0.22,
        chromatic_aberration: 0.08,
        film_grain: 0.04,
        glitch_intensity: 0.0,
        vhs_intensity: 0.0,
        retro_pixel_size: 1.0,
        retro_color_steps: 0.0,
        letterbox_aspect: 0.0,
        fade_black: 0.0,
        flash_white: 0.0,
        ..Default::default()
    };

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::LaneRunner3D,
        lane_runner: LaneRunnerConfig {
            lane_spacing: 2.0,
            base_speed: 9.5,
            max_speed: 22.0,
            accel_per_sec: 0.45,
            jump_velocity: 10.5,
            slide_duration: 0.65,
            start_z: 0.0,
        },
        main_menu: MainMenuConfig {
            enabled: true,
            title: "MINECRAFT SURFER".to_string(),
            subtitle: "ESCAPE OFFICER WARDEN • INFINITE 3-LANE RUNNER".to_string(),
            bg_camera_pos: [0.0, 3.8, -5.4],
            bg_camera_target: [0.0, 1.4, 14.0],
            theme: MenuStyle::ArcadeNeon,
            buttons: vec![
                MenuButtonDef {
                    label: "START RUN".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Options".to_string(),
                    action: MenuButtonAction::OpenOptions,
                },
                MenuButtonDef {
                    label: "Quit to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: true,
            objective_text: "A/D Switch Lanes  |  SPACE Jump  |  S Slide  |  R Restart"
                .to_string(),
            score_label: "SCORE".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 9.5,
        },
        text_style: TextStyleConfig::default(),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::LaneRunner3D,
        play_gamemode: PlayGamemode::CustomLocked,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut extensions = BTreeMap::new();
    extensions.insert(
        WorldProjectManager::EXTENSION_KEY.to_string(),
        showcase_world_project_manager(
            "Minecraft Surfer",
            WorldTemplate::EmptyVoid {
                seed: 777,
                starter_platform: false,
            },
        )
        .to_extension_value()
        .unwrap_or(serde_json::Value::Null),
    );
    overrides.save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::arcade_preset().to_extension_value(),
    );
    extensions.insert(
        NPC_WORLD_EXTENSION_KEY.to_string(),
        NpcWorldState::default().to_value(),
    );
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::new("Minecraft Surfer").to_extension_value(),
    );
    extensions.insert(
        "collectibles".to_string(),
        serde_json::to_value(&collectibles).unwrap_or(serde_json::Value::Null),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.78));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.0, 0.0, 0.0]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Minecraft Surfer".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(
            "// Minecraft Surfer — Infinite 3-Lane Runner Hook\nfn on_start() { log(\"Minecraft Surfer track ready! Escape Officer Warden!\"); }\n"
                .to_string(),
        ),
    );

    Sequence {
        name: "Minecraft Surfer".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![spec_left, spec_right],
        trigger: NarrativeTrigger {
            name: "Finish_Gate_Zone".to_string(),
            center: Vec3::new(0.0, 1.5, 95.0),
            size: Vec3::new(8.0, 4.0, 2.0),
            dialogue: Vec::new(),
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Showcase 5: **DOOMCRAFT: Deep Dark (FPS)** — Moody obsidian & deepslate subterranean arena
/// centered at `Y = 64` with sculk-lit core dais, crimson hellgate columns, high-contrast Cinema
/// PostFX, custom FPS HUD overrides (`HudOverrideMode::CustomOnly`), validated starter Logic Graph,
/// and embedded Rhai combat hook.
pub fn build_doomcraft_fps_experience() -> Sequence {
    let mut edits: Vec<VoxelBlockPatch> = Vec::new();
    let y0 = 64i32;

    // 1. Enclosed 21x21 Deep Dark arena floor (y = 63 so player & mobs stand cleanly at Y = 64)
    for x in -10i32..=10 {
        for z in -10i32..=10 {
            let is_outer = x.abs() == 10 || z.abs() == 10;
            let is_core = x.abs() <= 2 && z.abs() <= 2;
            let is_lane = x == 0 || z == 0;
            let blk = if is_outer {
                "minecraft:crying_obsidian"
            } else if is_core {
                if (x + z).rem_euclid(2) == 0 {
                    "minecraft:sculk"
                } else {
                    "minecraft:polished_deepslate"
                }
            } else if is_lane && (x + z).rem_euclid(3) == 0 {
                "minecraft:gilded_blackstone"
            } else if (x + z).rem_euclid(2) == 0 {
                "minecraft:deepslate_bricks"
            } else {
                "minecraft:polished_deepslate"
            };
            edits.push(patch(x, y0 - 1, z, blk));
        }
    }

    // 2. Perimeter fortress walls (4 blocks high) with glowing redstone/soul-lantern accents
    for x in -10i32..=10 {
        for dy in 0..=4 {
            let accent = dy == 2 && x % 4 == 0;
            let blk = if accent {
                "minecraft:redstone_block"
            } else if dy == 4 {
                "minecraft:crying_obsidian"
            } else {
                "minecraft:deepslate_bricks"
            };
            edits.push(patch(x, y0 + dy, -10, blk));
            edits.push(patch(x, y0 + dy, 10, blk));
        }
    }
    for z in -9i32..=9 {
        for dy in 0..=4 {
            let accent = dy == 2 && z % 4 == 0;
            let blk = if accent {
                "minecraft:redstone_block"
            } else if dy == 4 {
                "minecraft:crying_obsidian"
            } else {
                "minecraft:deepslate_bricks"
            };
            edits.push(patch(-10, y0 + dy, z, blk));
            edits.push(patch(10, y0 + dy, z, blk));
        }
    }

    // 3. Four tactical cover pillars with soul lanterns + glowing magma trims
    for &(px, pz) in &[(-5, -5), (5, -5), (-5, 5), (5, 5)] {
        for dy in 0..=3 {
            let blk = if dy == 0 {
                "minecraft:gilded_blackstone"
            } else if dy == 3 {
                "minecraft:crying_obsidian"
            } else {
                "minecraft:polished_deepslate"
            };
            edits.push(patch(px, y0 + dy, pz, blk));
        }
        edits.push(patch(px, y0 + 4, pz, "minecraft:soul_lantern"));
    }

    // 4. Central Sculk Altar Core & Crimson Hellgate Archway at z = -8
    edits.push(patch(0, y0, 0, "minecraft:sculk"));
    edits.push(patch(0, y0 + 1, 0, "minecraft:soul_lantern"));
    for dy in 0..=3 {
        edits.push(patch(-2, y0 + dy, -8, "minecraft:crying_obsidian"));
        edits.push(patch(2, y0 + dy, -8, "minecraft:crying_obsidian"));
    }
    for x in -2..=2 {
        edits.push(patch(x, y0 + 4, -8, "minecraft:redstone_block"));
    }

    // Director preview camera sweeping across the Deep Dark FPS Arena
    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(0.0, 67.2, 8.8),
            target: Vec3::new(0.0, 65.4, -3.5),
            fov_degrees: 72.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        3.0,
        CameraPose {
            position: Vec3::new(5.6, 66.8, 6.2),
            target: Vec3::new(0.0, 65.2, -2.0),
            fov_degrees: 68.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(0.0, 67.2, 8.8),
            target: Vec3::new(0.0, 65.4, -3.5),
            fov_degrees: 72.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );

    // Moody Deep Dark lighting: crimson hellgate key + sculk cyan core + ember sparks
    let mut hell_embers = ParticleEmitter::new(10, ParticleKind::Fire, Vec3::new(0.0, 65.6, -7.5));
    hell_embers.name = "Hellgate Embers".to_string();
    hell_embers.rate = 24.0;
    hell_embers.color_rgb = [1.0, 0.34, 0.14];

    let mut sculk_spores = ParticleEmitter::new(11, ParticleKind::Magic, Vec3::new(0.0, 65.4, 0.0));
    sculk_spores.name = "Sculk Core Spores".to_string();
    sculk_spores.rate = 18.0;
    sculk_spores.color_rgb = [0.14, 0.88, 0.96];

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Sculk Core Spot".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(0.0, -1.0, 0.0),
                    inner_angle_deg: 24.0,
                    outer_angle_deg: 46.0,
                },
                position: Vec3::new(0.0, 71.0, 0.0),
                color_rgb: [0.12, 0.88, 0.96],
                kelvin: 9200.0,
                use_kelvin: false,
                intensity: 2.1,
                range: 22.0,
                volumetric_cone: true,
                volumetric_opacity: 0.30,
            },
            SceneLight {
                id: 2,
                name: "Crimson Hellgate Glow".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 67.0, -7.2),
                color_rgb: [1.0, 0.22, 0.14],
                kelvin: 2200.0,
                use_kelvin: false,
                intensity: 2.2,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
            SceneLight {
                id: 3,
                name: "West Brazier Rim".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-5.0, 68.5, 5.0),
                color_rgb: kelvin_to_rgb(2600.0),
                kelvin: 2600.0,
                use_kelvin: true,
                intensity: 1.4,
                range: 15.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 4,
                name: "East Brazier Rim".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(5.0, 68.5, 5.0),
                color_rgb: kelvin_to_rgb(2600.0),
                kelvin: 2600.0,
                use_kelvin: true,
                intensity: 1.4,
                range: 15.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig {
            preset: AtmospherePreset::MoodyCave,
            fog_enabled: true,
            fog_color: [0.03, 0.05, 0.09],
            fog_start: 10.0,
            fog_end: 46.0,
            haze_intensity: 0.42,
            ambient_tint: [0.56, 0.68, 0.86],
        },
        emitters: vec![hell_embers, sculk_spores],
    };

    // High-contrast Cinema PostFX tuned for moody Deep Dark FPS combat
    let postfx = PostFxStack {
        enabled: true,
        preset: PostFxPreset::Custom,
        exposure: -0.05,
        contrast: 1.24,
        saturation: 1.08,
        temperature: -0.08,
        tint: 0.04,
        vignette: 0.36,
        chromatic_aberration: 0.06,
        film_grain: 0.06,
        glitch_intensity: 0.0,
        vhs_intensity: 0.0,
        retro_pixel_size: 1.0,
        retro_color_steps: 0.0,
        letterbox_aspect: 0.0,
        fade_black: 0.0,
        flash_white: 0.0,
        ..Default::default()
    };

    let mut lens = CameraLensConfig::default();
    lens.apply_preset(LensPreset::Wide24mm);

    let cinematics = CinematicsState {
        lighting,
        lens,
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    // Validated starter Logic Graph (0 diagnostics)
    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 80.0], NodeKind::OnStart);
    let n_obj = graph.add_node(
        [320.0, 80.0],
        NodeKind::SetObjective {
            text: "DOOMCRAFT: Deep Dark — WASD Move | LMB Fire | 1-3 Weapons | Survive the Horde"
                .to_string(),
        },
    );
    let n_title = graph.add_node(
        [600.0, 80.0],
        NodeKind::ShowTitleCard {
            title: "DOOMCRAFT: DEEP DARK".to_string(),
            subtitle: "Classic First-Person Arena • Purge the Sculk Horde".to_string(),
            seconds: 3.2,
        },
    );
    let n_night = graph.add_node([880.0, 80.0], NodeKind::SetTimeOfDay { time: 0.82 });
    let n_clear = graph.add_node(
        [1140.0, 80.0],
        NodeKind::RunMcCommand {
            command: "/weather clear".to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_obj, 0));
    let _ = graph.connect((n_obj, 0), (n_title, 0));
    let _ = graph.connect((n_title, 0), (n_night, 0));
    let _ = graph.connect((n_night, 0), (n_clear, 0));

    let n_core_trig = graph.add_node(
        [60.0, 260.0],
        NodeKind::OnTriggerEnter {
            zone: "deep_dark_arena_core".to_string(),
        },
    );
    let n_core_sub = graph.add_node(
        [340.0, 260.0],
        NodeKind::ShowSubtitle {
            text: "THE WARDEN AWAKENS! Sculk sensors tripped — hostile wave inbound!".to_string(),
            seconds: 3.5,
        },
    );
    let n_core_sfx = graph.add_node(
        [640.0, 260.0],
        NodeKind::PlaySound {
            sound: "warden_roar".to_string(),
            volume: 0.9,
            pitch: 1.0,
        },
    );
    let _ = graph.connect((n_core_trig, 0), (n_core_sub, 0));
    let _ = graph.connect((n_core_sub, 0), (n_core_sfx, 0));

    let npc_world = NpcWorldState {
        agents: Vec::new(),
        interactions: vec![WorldInteraction {
            id: "deep_dark_arena_core".to_string(),
            label: "Sculk Core Ambush Zone".to_string(),
            kind: InteractionKind::ZoneTrigger,
            position: Vec3::new(0.0, 64.5, 0.0),
            radius: 3.5,
            event_name: "deep_dark_arena_core".to_string(),
            one_shot: true,
            triggered: false,
            ..WorldInteraction::default()
        }],
    };

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::ClassicDoomFps,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "DOOMCRAFT: DEEP DARK".to_string(),
            subtitle: "CLASSIC FIRST-PERSON ARENA • SCULK HORDE SURVIVAL".to_string(),
            bg_camera_pos: [0.0, 67.2, 8.8],
            bg_camera_target: [0.0, 65.4, -3.5],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "ENTER ARENA".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Options".to_string(),
                    action: MenuButtonAction::OpenOptions,
                },
                MenuButtonDef {
                    label: "Quit to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: true,
            objective_text: "WASD Move  |  LMB Fire  |  1-3 Weapons  |  R Restart".to_string(),
            score_label: "KILLS".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::default(),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::FirstPersonDoom,
        play_gamemode: PlayGamemode::CustomLocked,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut doom_world = WorldProject::new(
        "DOOMCRAFT: Deep Dark",
        WorldTemplate::EmptyVoid {
            seed: 666,
            starter_platform: false,
        },
    );
    doom_world.id = "doomcraft_fps".to_string();
    doom_world.folder_name = "doomcraft_fps".to_string();
    doom_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(doom_world);
    world_mgr.select(idx);

    let rhai_script = r#"// DOOMCRAFT: Deep Dark (FPS) — Arena Combat Hook
fn on_start() {
    log("DOOMCRAFT: Deep Dark arena armed. Lock and load!");
    set_postfx("Moody Cave");
}

fn on_trigger_enter(zone) {
    if zone == "deep_dark_arena_core" {
        log("Arena core breached — spawning reinforcements!");
        run_command("/title @p actionbar \"WAVE INBOUND\"");
    }
}
"#;

    let mut extensions = BTreeMap::new();
    extensions.insert(
        WorldProjectManager::EXTENSION_KEY.to_string(),
        world_mgr
            .to_extension_value()
            .unwrap_or(serde_json::Value::Null),
    );
    overrides.save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::arcade_preset().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::new("DOOMCRAFT: Deep Dark").to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.82));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.0, 64.0, 8.0]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("DOOMCRAFT: Deep Dark".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "DOOMCRAFT: Deep Dark".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: Vec::new(),
        trigger: NarrativeTrigger {
            name: "deep_dark_arena_core".to_string(),
            center: Vec3::new(0.0, 65.0, 0.0),
            size: Vec3::new(5.0, 3.0, 5.0),
            dialogue: Vec::new(),
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Showcase 5: **Riverfront Fishing (Stardew Horizon Edition)** — Real Minecraft 26.3 river valley
/// (`minecraft:water` + oak plank dock + lantern posts + wildflower riverbanks + 26-tree Spruce & Oak
/// distant forest), opening wooden boat-row intro, 3rd-person over-the-shoulder casting camera,
/// authentic Stardew Valley vertical fishing minigame bar, 8 fish species, and 3D catch celebration!
pub fn build_riverfront_fishing_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let edits: Vec<VoxelBlockPatch> = build_fishing_river_blocks(origin)
        .into_iter()
        .map(|(p, block_id)| VoxelBlockPatch {
            x: p.x,
            y: p.y,
            z: p.z,
            block_id,
        })
        .collect();

    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-4.5, 67.6, -11.5),
            target: Vec3::new(0.5, 65.4, 10.0),
            fov_degrees: 62.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        4.0,
        CameraPose {
            position: Vec3::new(4.8, 68.2, -9.2),
            target: Vec3::new(0.0, 65.4, 14.0),
            fov_degrees: 60.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );
    camera.set_key(
        8.0,
        CameraPose {
            position: Vec3::new(-4.5, 67.6, -11.5),
            target: Vec3::new(0.5, 65.4, 10.0),
            fov_degrees: 62.0,
            roll_degrees: 0.0,
        },
        Interpolation::CatmullRom,
    );

    let mut river_fireflies = ParticleEmitter::new(10, ParticleKind::Magic, Vec3::new(0.5, 65.8, 6.0));
    river_fireflies.name = "River Sunbeam Motes".to_string();
    river_fireflies.rate = 14.0;
    river_fireflies.spread = 8.0;
    river_fireflies.rise_speed = 0.25;
    river_fireflies.size = 0.16;
    river_fireflies.color_rgb = [1.0, 0.92, 0.56];

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Dock Lantern West".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-3.5, 67.2, -8.5),
                color_rgb: kelvin_to_rgb(2700.0),
                kelvin: 2700.0,
                use_kelvin: true,
                intensity: 1.5,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 2,
                name: "Dock Lantern East".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(3.5, 67.2, -8.5),
                color_rgb: kelvin_to_rgb(2700.0),
                kelvin: 2700.0,
                use_kelvin: true,
                intensity: 1.5,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 3,
                name: "Golden River Sun Rim".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(8.0, 74.0, 22.0),
                color_rgb: kelvin_to_rgb(4400.0),
                kelvin: 4400.0,
                use_kelvin: true,
                intensity: 1.8,
                range: 42.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig {
            preset: AtmospherePreset::ClearDay,
            fog_enabled: true,
            fog_color: [0.84, 0.78, 0.68],
            fog_start: 24.0,
            fog_end: 96.0,
            haze_intensity: 0.22,
            ambient_tint: [1.0, 0.94, 0.84],
        },
        emitters: vec![river_fireflies],
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.16;
    postfx.film_grain = 0.03;
    postfx.temperature = 0.08;
    postfx.saturation = 1.12;
    postfx.bloom_glow = 0.14;

    let mut lens = CameraLensConfig::default();
    lens.apply_preset(LensPreset::Cinema35mm);

    let cinematics = CinematicsState {
        lighting,
        lens,
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 80.0], NodeKind::OnStart);
    let n_obj = graph.add_node(
        [320.0, 80.0],
        NodeKind::SetObjective {
            text: "Dockmaster: SPACE/LMB Cast & Hold to Reel | Catch All 8 River Species"
                .to_string(),
        },
    );
    let n_clear = graph.add_node(
        [620.0, 80.0],
        NodeKind::RunMcCommand {
            command: "/weather clear".to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_obj, 0));
    let _ = graph.connect((n_obj, 0), (n_clear, 0));

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::OverTheShoulderFishing,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "RIVERFRONT FISHING".to_string(),
            subtitle: "STARDEW HORIZON EDITION • CAST, REEL & COLLECT 8 SPECIES".to_string(),
            bg_camera_pos: [-4.5, 67.6, -11.5],
            bg_camera_target: [0.5, 65.4, 10.0],
            theme: MenuStyle::VanillaMinecraft,
            buttons: vec![
                MenuButtonDef {
                    label: "Launch Boat & Fish".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Quit to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: false,
            objective_text: "SPACE / LMB to Cast & Reel  |  R Reset Boat".to_string(),
            score_label: "GOLD".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::OverTheShoulderFishing,
        play_gamemode: PlayGamemode::CustomLocked,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut river_world = WorldProject::new(
        "Riverfront Fishing",
        WorldTemplate::EmptyVoid {
            seed: 4242,
            starter_platform: false,
        },
    );
    river_world.id = "riverfront_fishing".to_string();
    river_world.folder_name = "riverfront_fishing".to_string();
    river_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(river_world);
    world_mgr.select(idx);

    let rhai_script = r#"// Riverfront Fishing — Stardew Horizon Edition Hook
fn on_start() {
    log("Riverfront Fishing ready! Row out onto the river and cast your line.");
}
"#;

    let mut extensions = BTreeMap::new();
    extensions.insert(
        WorldProjectManager::EXTENSION_KEY.to_string(),
        world_mgr
            .to_extension_value()
            .unwrap_or(serde_json::Value::Null),
    );
    overrides.save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::vanilla_preset().to_extension_value(),
    );
    extensions.insert(
        NPC_WORLD_EXTENSION_KEY.to_string(),
        NpcWorldState::default().to_value(),
    );
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::new("Riverfront Fishing").to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.34));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.5, 65.5, -7.0]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Riverfront Fishing".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "Riverfront Fishing".to_string(),
        fps: 60.0,
        duration: 8.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: Vec::new(),
        trigger: NarrativeTrigger {
            name: "river_dock".to_string(),
            center: Vec3::new(0.0, 65.5, -8.0),
            size: Vec3::new(6.0, 3.0, 4.0),
            dialogue: Vec::new(),
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Builds the scenic Minecraft 26.3 village & crypt blocks for **Emerald Vale RPG** at `origin`.
pub fn build_emerald_vale_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut out = Vec::new();
    let mut put = |dx: i32, dy: i32, dz: i32, id: &str| {
        out.push((origin + IVec3::new(dx, dy, dz), id.to_string()));
    };

    // 1. Cobblestone & moss village square (x = -10..=10, z = -8..=14)
    for dz in -8i32..=14 {
        for dx in -10i32..=10 {
            let border = dx.abs() == 10 || dz == -8 || dz == 14;
            let road = dx.abs() <= 2;
            let block = if border {
                "minecraft:oak_leaves[persistent=true]"
            } else if road {
                if (dx + dz) % 3 == 0 {
                    "minecraft:mossy_cobblestone"
                } else {
                    "minecraft:stone_bricks"
                }
            } else if (dx.abs() + dz.abs()) % 5 == 0 {
                "minecraft:moss_block"
            } else {
                "minecraft:grass_block"
            };
            put(dx, -1, dz, block);
        }
    }

    // 2. Elder Rowan's timber-framed market stall on the west side (x = -6..-3, z = 0..4)
    for dx in -6..=-3 {
        for dz in 0..=4 {
            put(dx, -1, dz, "minecraft:oak_planks");
            put(dx, 3, dz, "minecraft:spruce_planks");
        }
    }
    for (px, pz) in [(-6, 0), (-3, 0), (-6, 4), (-3, 4)] {
        for dy in 0..=2 {
            put(px, dy, pz, "minecraft:oak_log");
        }
    }
    put(-3, 0, 2, "minecraft:barrel");
    put(-3, 1, 1, "minecraft:lantern");
    put(-3, 1, 3, "minecraft:lantern");

    // 3. Village Lantern Posts along central road
    for &(px, pz) in &[(-3, -4), (3, -4), (-3, 7), (3, 7)] {
        put(px, 0, pz, "minecraft:cobblestone_wall");
        put(px, 1, pz, "minecraft:oak_fence");
        put(px, 2, pz, "minecraft:oak_fence");
        put(px, 3, pz, "minecraft:lantern");
    }

    // 4. Glowing Ancient Portal Arch at z = 13 (Village -> Crypt)
    for dy in 0..=4 {
        put(-2, dy, 13, "minecraft:crying_obsidian");
        put(2, dy, 13, "minecraft:crying_obsidian");
    }
    for dx in -2..=2 {
        put(dx, 4, 13, "minecraft:polished_deepslate");
    }
    put(-1, 4, 13, "minecraft:sea_lantern");
    put(1, 4, 13, "minecraft:sea_lantern");
    put(0, 5, 13, "minecraft:gold_block");

    // 5. Restless Crypt Subterranean Hall (x = -10..=10, z = 24..=42)
    // Fully roofed vaulted deepslate sanctuary so Crypt Zombies live in atmospheric soul-lit shade
    // and NEVER catch fire in daylight!
    for dz in 24i32..=42 {
        for dx in -10i32..=10 {
            let border = dx.abs() == 10 || dz == 42 || (dz == 24 && dx.abs() > 2);
            let floor_block = if border {
                "minecraft:deepslate_bricks"
            } else if (dx + dz) % 4 == 0 {
                "minecraft:cracked_deepslate_bricks"
            } else {
                "minecraft:deepslate_tiles"
            };
            put(dx, -1, dz, floor_block);

            // Solid deepslate ceiling at y = 6 (blocks 100% of direct sunlight across entire Crypt)
            let roof_block = if dx.abs() == 10 || dz == 24 || dz == 42 {
                "minecraft:polished_deepslate"
            } else {
                "minecraft:deepslate_bricks"
            };
            put(dx, 6, dz, roof_block);
        }
    }
    // Crypt enclosure walls (west x=-10, east x=10, back z=42, front gateway z=24 with wide arch)
    for dy in 0..=5 {
        for dx in -10..=10 {
            put(dx, dy, 42, "minecraft:deepslate_bricks");
            if dx.abs() > 2 || dy >= 4 {
                put(dx, dy, 24, "minecraft:deepslate_bricks");
            }
        }
        for dz in 25..=41 {
            put(-10, dy, dz, "minecraft:deepslate_bricks");
            put(10, dy, dz, "minecraft:deepslate_bricks");
        }
    }
    // Glowing entrance trim around the Crypt arch (z = 24)
    put(-2, 4, 24, "minecraft:crying_obsidian");
    put(2, 4, 24, "minecraft:crying_obsidian");
    put(0, 4, 24, "minecraft:soul_lantern[hanging=true]");

    // Interior Crypt columns + hanging soul lanterns for dramatic lighting
    for &(px, pz) in &[(-5, 29), (5, 29), (-5, 37), (5, 37)] {
        for dy in 0..=5 {
            put(px, dy, pz, "minecraft:deepslate_bricks");
        }
        put(px, 5, pz + 1, "minecraft:soul_lantern[hanging=true]");
    }
    put(0, 5, 31, "minecraft:soul_lantern[hanging=true]");
    put(0, 5, 35, "minecraft:soul_lantern[hanging=true]");
    // Central Crypt Altar
    for dx in -1..=1 {
        for dz in 34..=36 {
            put(dx, 0, dz, "minecraft:chiseled_deepslate");
        }
    }
    put(0, 1, 35, "minecraft:diamond_block");

    out
}

/// Builds **Showcase #6: RPG: Emerald Vale** — a 100% DATA-DRIVEN Minecraft 26.3 RPG built purely
/// from V8 creator primitives (`RpgProject`, `SceneRegistry`, `SequencerDoc`, `NodeGraph` V8 nodes,
/// `DialogueTree`, and Rhai `on_event`) with ZERO bespoke game-engine Rust code!
pub fn build_emerald_vale_rpg_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let edits: Vec<VoxelBlockPatch> = build_emerald_vale_blocks(origin)
        .into_iter()
        .map(|(p, b)| patch(p.x, p.y, p.z, &b))
        .collect();

    // 1. 100% Data-Driven RPG Project (Stats, Items, Loot, Shop, Quests, FSM Prefabs, Spawners)
    let mut rpg = RpgProject::starter_fantasy();
    // Ensure a dedicated flagship quest "restless_crypt" matching Emerald Vale village + crypt!
    rpg.quests.retain(|q| q.id != "restless_crypt");
    rpg.quests.insert(
        0,
        QuestDef {
            id: "restless_crypt".to_string(),
            title: "The Restless Crypt".to_string(),
            description: "Speak with Elder Rowan, defeat 3 Crypt Zombies, and recover the Ancient Relic."
                .to_string(),
            prerequisites: Vec::new(),
            stages: vec![
                QuestStage {
                    id: "talk_elder".to_string(),
                    text: "Speak with Elder Rowan at the Village Stall".to_string(),
                    objectives: vec![ObjectiveDef {
                        id: "speak_rowan".to_string(),
                        text: "Talk to Elder Rowan".to_string(),
                        kind: ObjectiveKind::TalkTo {
                            npc: "Elder Rowan".to_string(),
                        },
                        optional: false,
                    }],
                },
                QuestStage {
                    id: "clear_crypt".to_string(),
                    text: "Enter the eastern Crypt Portal and clear the undead".to_string(),
                    objectives: vec![
                        ObjectiveDef {
                            id: "slay_zombies".to_string(),
                            text: "Defeat Crypt Zombies".to_string(),
                            kind: ObjectiveKind::Kill {
                                entity_or_prefab: "zombie_grunt".to_string(),
                                count: 3,
                            },
                            optional: false,
                        },
                        ObjectiveDef {
                            id: "recover_relic".to_string(),
                            text: "Recover the Ancient Relic".to_string(),
                            kind: ObjectiveKind::Collect {
                                item: "ancient_relic".to_string(),
                                count: 1,
                            },
                            optional: false,
                        },
                    ],
                },
            ],
            rewards: vec![
                Reward::Stat {
                    stat: "gold".to_string(),
                    delta: 50.0,
                },
                Reward::Stat {
                    stat: "xp".to_string(),
                    delta: 120.0,
                },
                Reward::Item {
                    item: "iron_sword".to_string(),
                    count: 1,
                },
            ],
            auto_start: true,
        },
    );
    // Align spawners and patrol waypoints cleanly onto Emerald Vale Village & Crypt coordinates
    // using authentic Minecraft 26.3 textured entities (Villager, Wandering Trader, Iron Golem, Zombies).
    for prefab in &mut rpg.prefabs {
        if prefab.id == "zombie_grunt"
            && let Some(fsm) = &mut prefab.fsm
        {
            fsm.patrol = vec![[-3.5, 64.0, 33.0], [3.5, 64.0, 35.0]];
            fsm.aggro_radius = 12.0;
            fsm.leash_radius = 18.0;
        } else if prefab.id == "villager_quest_giver" {
            prefab.display_name = "Village Apothecary".to_string();
            prefab.visual = PrefabVisual::McEntity {
                kind: "minecraft:wandering_trader".to_string(),
            };
        }
    }
    if rpg.prefab("elder_rowan").is_none() {
        let mut elder_stats = BTreeMap::new();
        elder_stats.insert("hp".to_string(), 100.0);
        rpg.prefabs.push(PrefabDef {
            id: "elder_rowan".to_string(),
            display_name: "Elder Rowan".to_string(),
            visual: PrefabVisual::McEntity {
                kind: "minecraft:villager".to_string(),
            },
            stats: elder_stats,
            fsm: None,
            loot_table: None,
            dialogue: Some("elder_intro".to_string()),
            on_interact_event: Some("elder.talk".to_string()),
            on_death_event: None,
            respawn_s: None,
        });
    }
    if rpg.prefab("vale_sentinel").is_none() {
        let mut golem_stats = BTreeMap::new();
        golem_stats.insert("hp".to_string(), 100.0);
        rpg.prefabs.push(PrefabDef {
            id: "vale_sentinel".to_string(),
            display_name: "Vale Sentinel".to_string(),
            visual: PrefabVisual::McEntity {
                kind: "minecraft:iron_golem".to_string(),
            },
            stats: golem_stats,
            fsm: None,
            loot_table: None,
            dialogue: None,
            on_interact_event: None,
            on_death_event: None,
            respawn_s: None,
        });
    }
    for sp in &mut rpg.spawners {
        if sp.prefab == "zombie_grunt" {
            sp.pos = [0.0, 64.0, 33.5];
            sp.count = 3;
            sp.radius = 3.5;
        } else if sp.prefab == "villager_quest_giver" {
            // East village plaza Wandering Trader apothecary!
            sp.pos = [4.5, 64.0, 2.0];
            sp.count = 1;
            sp.radius = 0.0;
        }
    }
    rpg.spawners.push(SpawnerDef {
        id: "elder_rowan_spawner".to_string(),
        prefab: "elder_rowan".to_string(),
        pos: [-4.2, 64.0, 2.0],
        count: 1,
        radius: 0.0,
    });
    rpg.spawners.push(SpawnerDef {
        id: "vale_sentinel_spawner".to_string(),
        prefab: "vale_sentinel".to_string(),
        pos: [-3.8, 64.0, 10.5],
        count: 1,
        radius: 0.0,
    });

    // 2. Multi-Scene Registry (Village <-> Restless Crypt with Portals & Per-Scene Rules)
    let scene_registry = SceneRegistry {
        start_scene: "village".to_string(),
        scenes: vec![
            SceneDef {
                id: "village".to_string(),
                display_name: "Emerald Vale Village".to_string(),
                bounds_min: [-12.0, 60.0, -10.0],
                bounds_max: [12.0, 96.0, 16.0],
                spawns: vec![SpawnPoint {
                    id: "village_square".to_string(),
                    pos: [0.5, 64.0, -4.5],
                    yaw: 0.0,
                }],
                portals: vec![Portal {
                    id: "portal_to_crypt".to_string(),
                    center: [0.0, 65.5, 13.0],
                    size: [3.2, 3.6, 2.0],
                    target_scene: "crypt".to_string(),
                    target_spawn: "crypt_gate".to_string(),
                    fade_s: 0.45,
                }],
                rules: SceneRules {
                    time_ticks: Some(4200),
                    weather: Some("clear".to_string()),
                    gamerules: BTreeMap::new(),
                    music: Some("exploration".to_string()),
                },
            },
            SceneDef {
                id: "crypt".to_string(),
                display_name: "The Restless Crypt".to_string(),
                bounds_min: [-12.0, 60.0, 22.0],
                bounds_max: [12.0, 96.0, 44.0],
                spawns: vec![SpawnPoint {
                    id: "crypt_gate".to_string(),
                    pos: [0.5, 64.0, 27.5],
                    yaw: 0.0,
                }],
                portals: vec![Portal {
                    id: "portal_to_village".to_string(),
                    center: [0.0, 65.5, 25.0],
                    size: [3.2, 3.6, 2.0],
                    target_scene: "village".to_string(),
                    target_spawn: "village_square".to_string(),
                    fade_s: 0.45,
                }],
                rules: SceneRules {
                    time_ticks: Some(18000),
                    weather: Some("clear".to_string()),
                    gamerules: BTreeMap::new(),
                    music: Some("dungeon".to_string()),
                },
            },
        ],
    };

    // 3. Master Sequencer Document (`crypt_reveal` cutscene with 2 Named Cameras, Cuts, Events & Env Curves)
    let mut cam_village = CameraTrack::default();
    cam_village.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-9.5, 69.5, -6.5),
            target: Vec3::new(0.0, 65.5, 6.0),
            fov_degrees: 56.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    cam_village.set_key(
        2.2,
        CameraPose {
            position: Vec3::new(-4.5, 67.2, 3.0),
            target: Vec3::new(0.0, 66.0, 13.0),
            fov_degrees: 50.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );

    let mut cam_crypt = CameraTrack::default();
    cam_crypt.set_key(
        2.0,
        CameraPose {
            position: Vec3::new(5.2, 67.4, 27.2),
            target: Vec3::new(0.0, 65.4, 34.5),
            fov_degrees: 48.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    cam_crypt.set_key(
        4.6,
        CameraPose {
            position: Vec3::new(-3.2, 66.8, 29.0),
            target: Vec3::new(0.0, 65.5, 35.0),
            fov_degrees: 42.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );

    let mut env = EnvCurves::default();
    env.time_of_day.set_key(0.0, 0.20, Interpolation::SmoothStep);
    env.time_of_day.set_key(4.6, 0.52, Interpolation::SmoothStep);
    env.letterbox.set_key(0.0, 0.0, Interpolation::SmoothStep);
    env.letterbox.set_key(0.45, 1.0, Interpolation::SmoothStep);
    env.letterbox.set_key(4.1, 1.0, Interpolation::SmoothStep);
    env.letterbox.set_key(4.6, 0.0, Interpolation::SmoothStep);
    env.fade.set_key(0.0, 0.65, Interpolation::SmoothStep);
    env.fade.set_key(0.4, 0.0, Interpolation::SmoothStep);

    let sequencer = SequencerDoc {
        cameras: vec![
            NamedCamera {
                id: 1,
                name: "Cam_Village_Wide".to_string(),
                track: cam_village.clone(),
                lens_mm: 35.0,
            },
            NamedCamera {
                id: 2,
                name: "Cam_Crypt_Gate".to_string(),
                track: cam_crypt,
                lens_mm: 50.0,
            },
        ],
        cuts: vec![
            CameraCut {
                id: 10,
                camera_id: 1,
                start: 0.0,
                end: 2.2,
                blend_s: 0.0,
            },
            CameraCut {
                id: 11,
                camera_id: 2,
                start: 2.2,
                end: 4.6,
                blend_s: 0.45,
            },
        ],
        events: vec![
            SequencerEvent {
                id: 20,
                time: 0.35,
                kind: SequencerEventKind::Subtitle {
                    speaker: "Elder Rowan".to_string(),
                    text: "Beyond the eastern arch sleeps the Restless Crypt...".to_string(),
                    seconds: 2.6,
                },
                label: "Elder Intro Line".to_string(),
            },
            SequencerEvent {
                id: 21,
                time: 2.25,
                kind: SequencerEventKind::FireLogicEvent {
                    name: "crypt_gate_opened".to_string(),
                },
                label: "Reveal Crypt Gate".to_string(),
            },
            SequencerEvent {
                id: 22,
                time: 3.35,
                kind: SequencerEventKind::PlaySfx {
                    sound: "fanfare".to_string(),
                    volume: 0.85,
                },
                label: "Crypt Reveal Sting".to_string(),
            },
        ],
        env,
        clips: vec![CutsceneClipDef {
            name: "crypt_reveal".to_string(),
            start: 0.0,
            end: 4.6,
            lock_input: true,
            letterbox_aspect: 2.39,
            blend_in_s: 0.45,
            blend_out_s: 0.55,
            skippable: true,
            return_camera: ReturnCamera::Player,
        }],
    };

    // 4. Visual Node Graph using new V8 reactive nodes (0 validation diagnostics!)
    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 60.0], NodeKind::OnStart);
    let n_welcome = graph.add_node(
        [320.0, 60.0],
        NodeKind::ShowSubtitle {
            text: "Welcome to Emerald Vale! Speak to Elder Rowan [F], visit the Apothecary [F], or press [Tab] for Inventory."
                .to_string(),
            seconds: 4.5,
        },
    );
    let _ = graph.connect((n_start, 0), (n_welcome, 0));

    let n_quest_upd = graph.add_node(
        [60.0, 210.0],
        NodeKind::OnQuestUpdated {
            quest: "restless_crypt".to_string(),
            stage: "clear_crypt".to_string(),
        },
    );
    let n_cutscene = graph.add_node(
        [340.0, 210.0],
        NodeKind::PlayCutscene {
            sequence: "crypt_reveal".to_string(),
        },
    );
    let _ = graph.connect((n_quest_upd, 0), (n_cutscene, 0));

    let n_died = graph.add_node(
        [60.0, 360.0],
        NodeKind::OnEntityDied {
            entity_filter: "zombie_grunt".to_string(),
        },
    );
    let n_slain_sub = graph.add_node(
        [340.0, 360.0],
        NodeKind::ShowSubtitle {
            text: "A Crypt Zombie falls! Search the spoils for the Ancient Relic.".to_string(),
            seconds: 3.0,
        },
    );
    let _ = graph.connect((n_died, 0), (n_slain_sub, 0));

    let n_elder = graph.add_node(
        [60.0, 510.0],
        NodeKind::OnNpcInteract {
            npc: "Elder Rowan".to_string(),
        },
    );
    let n_elder_say = graph.add_node(
        [340.0, 510.0],
        NodeKind::ShowSubtitle {
            text: "Elder Rowan: Step through the northern arch and cleanse the Crypt!".to_string(),
            seconds: 3.8,
        },
    );
    let _ = graph.connect((n_elder, 0), (n_elder_say, 0));

    // 5. Embedded Rhai reacting to V8 unified signals (`on_event`)
    let rhai_src = r#"// Emerald Vale RPG — Data-Driven Rhai Event Reactions
fn on_start() {
    log("Emerald Vale RPG initialized (100% data-driven V8 systems)");
}

fn on_event(name, args) {
    if name == "player.level_up" {
        log("Hero leveled up! Emerald Vale celebrates.");
    }
    if name == "crypt_gate_opened" {
        log("The ancient seal of the Restless Crypt breaks!");
    }
}
"#;

    // 6. Actors + NPC Interactions + Lighting & Atmosphere
    let elder_actor = build_actor(
        "Elder Rowan",
        "ari",
        RigPalette {
            skin: [0.85, 0.68, 0.54],
            hair: [0.86, 0.86, 0.88],
            shirt: [0.18, 0.52, 0.34],
            pants: [0.24, 0.22, 0.28],
        },
        Vec3::new(-4.0, 64.0, 2.0),
        90.0,
    );
    let sentinel_actor = build_actor(
        "Vale_Sentinel",
        "steve",
        RigPalette {
            skin: [0.82, 0.66, 0.52],
            hair: [0.22, 0.20, 0.24],
            shirt: [0.24, 0.36, 0.56],
            pants: [0.20, 0.20, 0.26],
        },
        Vec3::new(-3.8, 64.0, 10.5),
        160.0,
    );

    let npc_world = NpcWorldState {
        agents: vec![NpcAgentState {
            actor_name: "Elder Rowan".to_string(),
            behavior: NpcBehaviorKind::LookAtPlayer,
            current_waypoint: 0,
            pos: Vec3::new(-4.0, 64.0, 2.0),
            yaw_deg: 90.0,
            walk_phase: 0.0,
            moving: false,
        }],
        interactions: vec![
            WorldInteraction {
                id: "talk_elder_rowan".to_string(),
                label: "[F] Speak with Elder Rowan".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "Elder Rowan".to_string(),
                },
                position: Vec3::new(-4.0, 65.0, 2.0),
                radius: 3.6,
                box_size: None,
                event_name: "Elder Rowan".to_string(),
                one_shot: false,
                triggered: false,
                mc_command: String::new(),
                rhai_snippet: String::new(),
                color_rgb: [88, 224, 142],
                invisible_in_play: false,
                repeatable: true,
                inside_last_frame: false,
                actions: Vec::new(),
            },
            WorldInteraction {
                id: "open_apothecary_shop".to_string(),
                label: "[F] Trade with Village Apothecary".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "Village Apothecary".to_string(),
                },
                position: Vec3::new(4.5, 65.0, 2.0),
                radius: 3.4,
                box_size: None,
                event_name: "Village Apothecary".to_string(),
                one_shot: false,
                triggered: false,
                mc_command: String::new(),
                rhai_snippet: String::new(),
                color_rgb: [248, 208, 62],
                invisible_in_play: false,
                repeatable: true,
                inside_last_frame: false,
                actions: Vec::new(),
            },
        ],
    };

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Village Stall Lantern".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-3.0, 66.2, 2.0),
                color_rgb: kelvin_to_rgb(2800.0),
                kelvin: 2800.0,
                use_kelvin: true,
                intensity: 2.4,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.25,
            },
            SceneLight {
                id: 2,
                name: "Portal Arcane Glow".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 67.5, 13.0),
                color_rgb: [0.35, 0.82, 1.0],
                kelvin: 7500.0,
                use_kelvin: false,
                intensity: 3.2,
                range: 18.0,
                volumetric_cone: true,
                volumetric_opacity: 0.30,
            },
            SceneLight {
                id: 3,
                name: "Crypt Soul Beacon".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.0, 67.2, 35.0),
                color_rgb: [0.28, 0.92, 0.98],
                kelvin: 8200.0,
                use_kelvin: false,
                intensity: 2.8,
                range: 20.0,
                volumetric_cone: true,
                volumetric_opacity: 0.28,
            },
        ],
        selected_light: Some(0),
        next_id: 10,
        atmosphere: AtmosphereConfig {
            preset: AtmospherePreset::ClearDay,
            fog_enabled: true,
            fog_color: [0.80, 0.78, 0.72],
            fog_start: 24.0,
            fog_end: 96.0,
            haze_intensity: 0.18,
            ambient_tint: [1.0, 0.96, 0.88],
        },
        emitters: Vec::new(),
    };

    let mut lens = CameraLensConfig::default();
    lens.apply_preset(LensPreset::Cinema35mm);

    let cinematics = CinematicsState {
        lighting,
        lens,
        postfx: PostFxStack::from_preset(PostFxPreset::Clean),
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        custom_presets: Vec::new(),
    };

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::VanillaMinecraft,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: false,
            title: "EMERALD VALE".to_string(),
            subtitle: "100% Data-Driven Minecraft 26.3 RPG".to_string(),
            bg_camera_pos: [-8.0, 68.0, -6.0],
            bg_camera_target: [0.0, 65.5, 8.0],
            theme: MenuStyle::VanillaMinecraft,
            buttons: vec![
                MenuButtonDef {
                    label: "Begin Adventure".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Quit to Editor".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: false,
            show_score_counter: false,
            objective_text: String::new(),
            score_label: "GOLD".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let mut overrides = EngineOverrides::vanilla_1to1();
    overrides.hud_mode = HudOverrideMode::Vanilla1To1;
    overrides.camera_mode = CameraOverrideMode::VanillaPlayer;
    overrides.play_gamemode = PlayGamemode::Adventure;
    overrides.allow_vanilla_inventory = false;
    overrides.allow_villager_trading = false;
    overrides.allow_vanilla_containers = false;
    overrides.allow_item_drop = false;
    overrides.interact_key = InteractKey::KeyF;
    overrides.cinematics_fx = true;
    overrides.logic_and_scripts = true;

    let mut rpg_world = WorldProject::new(
        "Emerald Vale RPG",
        WorldTemplate::Superflat {
            seed: 202608,
            preset: DEFAULT_SUPERFLAT_PRESET.to_string(),
            structures: false,
        },
    );
    rpg_world.id = "emerald_vale_rpg".to_string();
    rpg_world.folder_name = "emerald_vale_rpg".to_string();
    rpg_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(rpg_world);
    world_mgr.select(idx);

    let mut extensions = BTreeMap::new();
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::default().to_value(),
    );
    extensions.insert(
        "behaviors".to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::rpg_preset().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::demo_twine_story().to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.18));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.5, 64.0, -4.5]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Emerald Vale RPG".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_src.to_string()),
    );
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);
    rpg.write_extensions(&mut extensions);
    scene_registry.write_extensions(&mut extensions);
    sequencer.write_extensions(&mut extensions);

    Sequence {
        name: "Emerald Vale RPG".to_string(),
        duration: 5.0,
        fps: 30.0,
        current_time: 0.0,
        playing: false,
        looping: false,
        time_scale: 1.0,
        camera: cam_village,
        actors: vec![elder_actor, sentinel_actor],
        trigger: NarrativeTrigger {
            name: "village_square".to_string(),
            center: Vec3::new(0.0, 65.5, 0.0),
            size: Vec3::new(6.0, 3.0, 6.0),
            dialogue: Vec::new(),
        },
        world_edits: edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Builds **Emerald Kingdom 2D** — a complete, authorable single-level Mario-style 2D Orthographic
/// Side-Scroller platformer built out of real Minecraft 26.3 blocks & mobs (`?` Gold Lucky Blocks,
/// Breakable Bricks, Green Terracotta Warp Pipes, Slime Bounce Pads, Lava Ravine, Staircase,
/// Goal Flagpole & Castle) with optional 1-click Retro CRT + Fisheye GPU Post-FX!
pub fn build_sidescroller_2d_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let world_edits: Vec<VoxelBlockPatch> = build_sidescroller_world_blocks(origin)
        .into_iter()
        .map(|(p, id)| patch(p.x, p.y, p.z, &id))
        .collect();

    let mut cam = CameraTrack::default();
    cam.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(10.0, 67.5, 18.5),
            target: Vec3::new(10.0, 67.5, 0.5),
            fov_degrees: 35.0,
            roll_degrees: 0.0,
        },
        Interpolation::Linear,
    );

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Meadow Lantern".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.5, 66.2, -0.5),
                color_rgb: kelvin_to_rgb(2800.0),
                kelvin: 2800.0,
                use_kelvin: true,
                intensity: 1.5,
                range: 12.0,
                volumetric_cone: false,
                volumetric_opacity: 0.0,
            },
            SceneLight {
                id: 2,
                name: "Ravine Lava Glow".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(55.0, 63.5, 0.0),
                color_rgb: kelvin_to_rgb(1800.0),
                kelvin: 1800.0,
                use_kelvin: true,
                intensity: 2.2,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.0,
            },
        ],
        selected_light: None,
        next_id: 3,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
        emitters: Vec::new(),
    };

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx: PostFxStack::from_preset(PostFxPreset::Clean),
        ..Default::default()
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::SideScroller2D,
        play_gamemode: PlayGamemode::CustomLocked,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        sidescroller_orthographic: true,
        sidescroller_ortho_half_height: 7.5,
        sidescroller_camera_distance: 18.0,
        sidescroller_lookahead: 2.2,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut sc_world = WorldProject::new(
        "Emerald Kingdom 2D",
        WorldTemplate::EmptyVoid {
            seed: 1985,
            starter_platform: false,
        },
    );
    sc_world.id = "sidescroller_2d".to_string();
    sc_world.folder_name = "sidescroller_2d".to_string();
    sc_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(sc_world);
    world_mgr.select(idx);

    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 60.0], NodeKind::OnStart);
    let n_title = graph.add_node(
        [320.0, 60.0],
        NodeKind::ShowTitleCard {
            title: "WORLD 1-1".to_string(),
            subtitle: "EMERALD KINGDOM 2D — ORTHOGRAPHIC PLATFORMER".to_string(),
            seconds: 2.8,
        },
    );
    let n_obj = graph.add_node(
        [620.0, 60.0],
        NodeKind::SetObjective {
            text: "A/D Move | SPACE Jump | F1 Toggle Retro CRT Filter | Reach the Goal Flagpole"
                .to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_title, 0));
    let _ = graph.connect((n_title, 0), (n_obj, 0));

    let n_crt = graph.add_node(
        [60.0, 220.0],
        NodeKind::OnTriggerEnter {
            zone: "retro_crt_toggle".to_string(),
        },
    );
    let n_crt_sub = graph.add_node(
        [340.0, 220.0],
        NodeKind::ShowSubtitle {
            text: "Retro CRT Filter Toggled".to_string(),
            seconds: 2.2,
        },
    );
    let _ = graph.connect((n_crt, 0), (n_crt_sub, 0));

    let n_goal = graph.add_node(
        [60.0, 380.0],
        NodeKind::OnTriggerEnter {
            zone: "goal_flagpole".to_string(),
        },
    );
    let n_clear = graph.add_node(
        [340.0, 380.0],
        NodeKind::ShowTitleCard {
            title: "COURSE CLEAR!".to_string(),
            subtitle: "Flagpole reached — Emerald Kingdom 2D Complete".to_string(),
            seconds: 4.0,
        },
    );
    let _ = graph.connect((n_goal, 0), (n_clear, 0));

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::SideScroller2D,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "EMERALD KINGDOM 2D".to_string(),
            subtitle: "WORLD 1-1 • ORTHOGRAPHIC 2D PLATFORMER".to_string(),
            bg_camera_pos: [10.0, 67.5, 18.5],
            bg_camera_target: [10.0, 67.5, 0.5],
            theme: MenuStyle::ArcadeNeon,
            buttons: vec![
                MenuButtonDef {
                    label: "Start World 1-1".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: true,
            objective_text: "WORLD 1-1 — Reach the Goal Flagpole!".to_string(),
            score_label: "SCORE".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::NeonArcade),
    };

    let mut extensions = BTreeMap::new();
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        "cinematics".to_string(),
        serde_json::to_value(&cinematics).unwrap_or(serde_json::Value::Null),
    );
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::arcade_preset().to_extension_value(),
    );
    extensions.insert(
        NPC_WORLD_EXTENSION_KEY.to_string(),
        NpcWorldState::default().to_value(),
    );
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        DialogueTree::new("Emerald Kingdom 2D").to_extension_value(),
    );
    extensions.insert(
        SIDESCROLLER_EXTENSION_KEY.to_string(),
        serde_json::to_value(SideScrollerConfig::default()).unwrap_or(serde_json::Value::Null),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.22));
    extensions.insert("world_spawn".to_string(), serde_json::json!([2.5, 64.0, 0.5]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Emerald Kingdom 2D".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(
            "// Emerald Kingdom 2D — World 1-1 Hook\nfn on_start() { log(\"WORLD 1-1 ready!\"); }\n"
                .to_string(),
        ),
    );
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);

    Sequence {
        name: "Emerald Kingdom 2D".to_string(),
        duration: 5.0,
        fps: 30.0,
        current_time: 0.0,
        playing: false,
        looping: false,
        time_scale: 1.0,
        camera: cam,
        actors: Vec::new(),
        trigger: NarrativeTrigger {
            name: "world_1_1".to_string(),
            center: Vec3::new(10.0, 66.0, 0.5),
            size: Vec3::new(6.0, 3.0, 2.0),
            dialogue: Vec::new(),
        },
        world_edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Builds **Minecraft Dungeons — Creeper Woods** — a complete isometric ARPG showcase spanning
/// Hero's Camp (Camp Blacksmith, Village Merchant, Camp Elder), Creeper Woods Trail + Ambush Gate #1,
/// Enchanted Ruins Clearing, and the Ember Citadel Boss Arena (Redstone Golem & Obsidian Victory Chest),
/// wired with `CameraOverrideMode::IsometricArpg`, authorable `DungeonsConfig`, warm twilight
/// cinematics, a 7-branch dedicated `LogicGraph`, and a dedicated Hero's Camp `DialogueTree`.
pub fn build_minecraft_dungeons_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let world_edits: Vec<VoxelBlockPatch> = build_dungeons_world_blocks(origin)
        .into_iter()
        .map(|(p, id)| patch(p.x, p.y, p.z, &id))
        .collect();

    // Animated Hero & Hero's Camp Actors positioned directly at their stalls in `build_dungeons_world_blocks`
    let hero = build_actor(
        "Hero_Kai",
        "kai",
        rig_palette_for_skin("kai").1,
        Vec3::new(0.5, 64.0, 6.0),
        0.0,
    );
    let blacksmith = build_actor(
        "Camp Blacksmith",
        "zuri",
        rig_palette_for_skin("zuri").1,
        Vec3::new(-6.5, 64.0, 7.5),
        -70.0,
    );
    let merchant = build_actor(
        "Village Merchant",
        "ari",
        rig_palette_for_skin("ari").1,
        Vec3::new(6.5, 64.0, 7.5),
        70.0,
    );
    let elder = build_actor(
        "Camp Elder",
        "efe",
        rig_palette_for_skin("efe").1,
        Vec3::new(0.5, 64.0, 12.5),
        180.0,
    );

    // Classic Minecraft Dungeons isometric 3/4 establishing camera sweep
    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-9.5, 74.0, -3.5),
            target: Vec3::new(0.5, 65.0, 7.5),
            fov_degrees: 36.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        3.0,
        CameraPose {
            position: Vec3::new(-8.5, 75.0, 18.0),
            target: Vec3::new(0.5, 65.0, 29.0),
            fov_degrees: 36.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(-9.5, 74.0, -3.5),
            target: Vec3::new(0.5, 65.0, 7.5),
            fov_degrees: 36.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );

    // Warm Hero's Camp campfire & Ember Citadel dynamic lights
    let mut camp_embers = ParticleEmitter::new(10, ParticleKind::Fire, Vec3::new(0.5, 64.8, 7.5));
    camp_embers.name = "Hero's Camp Campfire".to_string();
    camp_embers.rate = 12.0;

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Campfire Glow".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.5, 65.8, 7.5),
                color_rgb: kelvin_to_rgb(2400.0),
                kelvin: 2400.0,
                use_kelvin: true,
                intensity: 2.2,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 2,
                name: "Blacksmith Forge".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-8.0, 66.0, 7.5),
                color_rgb: kelvin_to_rgb(2000.0),
                kelvin: 2000.0,
                use_kelvin: true,
                intensity: 1.9,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.2,
            },
            SceneLight {
                id: 3,
                name: "Ember Citadel Core".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(0.0, -1.0, 0.0),
                    inner_angle_deg: 18.0,
                    outer_angle_deg: 42.0,
                },
                position: Vec3::new(0.5, 76.0, 90.0),
                color_rgb: [1.0, 0.34, 0.18],
                kelvin: 2200.0,
                use_kelvin: false,
                intensity: 2.8,
                range: 28.0,
                volumetric_cone: true,
                volumetric_opacity: 0.30,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::FoggyForest),
        emitters: vec![camp_embers],
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.20;
    postfx.contrast = 1.08;

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    // Dedicated 7-branch LogicGraph for Minecraft Dungeons — Creeper Woods (0 diagnostics)
    let mut graph = NodeGraph::new();

    // Branch 1: OnStart -> Title Card + Mission Objective
    let n_start = graph.add_node([60.0, 40.0], NodeKind::OnStart);
    let n_title = graph.add_node(
        [320.0, 40.0],
        NodeKind::ShowTitleCard {
            title: "MINECRAFT DUNGEONS".to_string(),
            subtitle: "CREEPER WOODS — STORM THE EMBER CITADEL".to_string(),
            seconds: 3.5,
        },
    );
    let n_obj = graph.add_node(
        [620.0, 40.0],
        NodeKind::SetObjective {
            text: "Prepare at Hero's Camp & march through Creeper Woods to defeat the Redstone Golem"
                .to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_title, 0));
    let _ = graph.connect((n_title, 0), (n_obj, 0));

    // Branch 2: Camp Blacksmith interaction
    let n_bs = graph.add_node(
        [60.0, 170.0],
        NodeKind::OnNpcInteract {
            npc: "Camp Blacksmith".to_string(),
        },
    );
    let n_bs_sub = graph.add_node(
        [340.0, 170.0],
        NodeKind::ShowSubtitle {
            text: "Camp Blacksmith: Bring me Emeralds and I will forge higher Power gear!".to_string(),
            seconds: 3.5,
        },
    );
    let _ = graph.connect((n_bs, 0), (n_bs_sub, 0));

    // Branch 3: Village Merchant interaction
    let n_vm = graph.add_node(
        [60.0, 290.0],
        NodeKind::OnNpcInteract {
            npc: "Village Merchant".to_string(),
        },
    );
    let n_vm_sub = graph.add_node(
        [340.0, 290.0],
        NodeKind::ShowSubtitle {
            text: "Village Merchant: Rare weapons, bows, armor & artifacts fresh from the market!"
                .to_string(),
            seconds: 3.5,
        },
    );
    let _ = graph.connect((n_vm, 0), (n_vm_sub, 0));

    // Branch 4: Camp Elder interaction
    let n_ce = graph.add_node(
        [60.0, 410.0],
        NodeKind::OnNpcInteract {
            npc: "Camp Elder".to_string(),
        },
    );
    let n_ce_sub = graph.add_node(
        [340.0, 410.0],
        NodeKind::ShowSubtitle {
            text: "Camp Elder: Break through Ambush Gate #1 and shatter the Redstone Golem!".to_string(),
            seconds: 4.0,
        },
    );
    let _ = graph.connect((n_ce, 0), (n_ce_sub, 0));

    // Branch 5: Ambush Gate #1 trigger
    let n_gate = graph.add_node(
        [60.0, 530.0],
        NodeKind::OnTriggerEnter {
            zone: "ambush_gate_1".to_string(),
        },
    );
    let n_gate_sub = graph.add_node(
        [340.0, 530.0],
        NodeKind::ShowSubtitle {
            text: "Ambush Gate #1 sealed! Defeat the Creeper Woods patrol to advance!".to_string(),
            seconds: 3.8,
        },
    );
    let _ = graph.connect((n_gate, 0), (n_gate_sub, 0));

    // Branch 6: Ember Citadel Boss Arena trigger
    let n_boss_zone = graph.add_node(
        [60.0, 650.0],
        NodeKind::OnTriggerEnter {
            zone: "citadel_boss_arena".to_string(),
        },
    );
    let n_boss_title = graph.add_node(
        [340.0, 650.0],
        NodeKind::ShowTitleCard {
            title: "REDSTONE GOLEM".to_string(),
            subtitle: "GUARDIAN OF EMBER CITADEL".to_string(),
            seconds: 3.2,
        },
    );
    let _ = graph.connect((n_boss_zone, 0), (n_boss_title, 0));

    // Branch 7: Redstone Golem defeated -> Victory banner
    let n_boss_die = graph.add_node(
        [60.0, 770.0],
        NodeKind::OnEntityDied {
            entity_filter: "boss_redstone_golem".to_string(),
        },
    );
    let n_victory = graph.add_node(
        [340.0, 770.0],
        NodeKind::ShowTitleCard {
            title: "MISSION COMPLETE!".to_string(),
            subtitle: "Ember Citadel liberated — Claim the Obsidian Boss Chest!".to_string(),
            seconds: 4.5,
        },
    );
    let _ = graph.connect((n_boss_die, 0), (n_victory, 0));

    // Interactive Camp & Gate WorldInteractions (5 interactive zones/stalls)
    let npc_world = NpcWorldState {
        agents: Vec::new(),
        interactions: vec![
            WorldInteraction {
                id: "camp_blacksmith".to_string(),
                label: "Camp Blacksmith".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "Camp Blacksmith".to_string(),
                },
                position: Vec3::new(-6.5, 64.0, 7.5),
                radius: 3.0,
                ..WorldInteraction::default()
            },
            WorldInteraction {
                id: "village_merchant".to_string(),
                label: "Village Merchant".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "Village Merchant".to_string(),
                },
                position: Vec3::new(6.5, 64.0, 7.5),
                radius: 3.0,
                ..WorldInteraction::default()
            },
            WorldInteraction {
                id: "camp_elder".to_string(),
                label: "Camp Elder".to_string(),
                kind: InteractionKind::NpcTalk {
                    npc_name: "Camp Elder".to_string(),
                },
                position: Vec3::new(0.5, 64.0, 12.5),
                radius: 3.2,
                ..WorldInteraction::default()
            },
            WorldInteraction {
                id: "ambush_gate_1".to_string(),
                label: "Ambush Gate #1".to_string(),
                kind: InteractionKind::ZoneTrigger,
                position: Vec3::new(0.5, 65.0, 42.0),
                radius: 4.5,
                ..WorldInteraction::default()
            },
            WorldInteraction {
                id: "citadel_boss_arena".to_string(),
                label: "Ember Citadel Boss Arena".to_string(),
                kind: InteractionKind::ZoneTrigger,
                position: Vec3::new(0.5, 65.0, 74.0),
                radius: 5.0,
                ..WorldInteraction::default()
            },
        ],
    };

    // Dedicated Hero's Camp DialogueTree (zero Eldergrove / Chloe leakage!)
    let mut dialogue_tree = DialogueTree::new("Hero's Camp — Creeper Woods");
    let p_elder = dialogue_tree.add_passage(
        "Camp Elder Briefing",
        "Camp Elder",
        "Welcome back to Hero's Camp! The Arch-Illager's forces have fortified Creeper Woods and awakened the Redstone Golem in Ember Citadel.",
        [40.0, 120.0],
    );
    let p_smith = dialogue_tree.add_passage(
        "Blacksmith Forge",
        "Camp Blacksmith",
        "My anvil burns hot! Salvage spare drops for Emeralds and I will upgrade your weapon, bow, or armor.",
        [360.0, 40.0],
    );
    let p_merch = dialogue_tree.add_passage(
        "Merchant Stall",
        "Village Merchant",
        "Fine blades, enchanted bows, and glowing artifacts — all stocked for heroes heading into Creeper Woods!",
        [360.0, 220.0],
    );
    dialogue_tree.entry_passage_id = p_elder;
    if let Some(p) = dialogue_tree.passage_mut(p_elder) {
        p.portrait_skin = "efe".to_string();
        p.on_enter_actions = vec![NarrativeAction::SetObjective {
            text: "Cross the bridge into Creeper Woods".to_string(),
        }];
    }
    if let Some(p) = dialogue_tree.passage_mut(p_smith) {
        p.portrait_skin = "zuri".to_string();
    }
    if let Some(p) = dialogue_tree.passage_mut(p_merch) {
        p.portrait_skin = "ari".to_string();
    }
    let _ = dialogue_tree.add_choice(p_elder, "Visit the Camp Blacksmith", Some(p_smith));
    let _ = dialogue_tree.add_choice(p_elder, "Browse the Village Merchant", Some(p_merch));
    let _ = dialogue_tree.add_choice(p_elder, "March into Creeper Woods", None);

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::IsometricArpg,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "MINECRAFT DUNGEONS".to_string(),
            subtitle: "CREEPER WOODS • ISOMETRIC ARPG".to_string(),
            bg_camera_pos: [-9.5, 74.0, -3.5],
            bg_camera_target: [0.5, 65.0, 7.5],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Play Mission".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: true,
            objective_text: "Creeper Woods — Defeat the Redstone Golem in Ember Citadel"
                .to_string(),
            score_label: "EMERALDS".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::IsometricArpg,
        play_gamemode: PlayGamemode::Adventure,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        interact_key: InteractKey::KeyF,
        iso_yaw_deg: -135.0,
        iso_pitch_deg: 40.0,
        iso_distance: 15.5,
        iso_fov_deg: 36.0,
        iso_lookahead: 1.6,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut dungeons_world = WorldProject::new(
        "Minecraft Dungeons — Creeper Woods",
        WorldTemplate::EmptyVoid {
            seed: 202611,
            starter_platform: false,
        },
    );
    dungeons_world.id = "minecraft_dungeons".to_string();
    dungeons_world.folder_name = "minecraft_dungeons".to_string();
    dungeons_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(dungeons_world);
    world_mgr.select(idx);

    let rhai_script = r#"// Minecraft Dungeons — Creeper Woods Mission Script
fn on_start() {
    log("Minecraft Dungeons — Creeper Woods mission initialized!");
}

fn on_trigger_enter(zone) {
    if zone == "ambush_gate_1" {
        log("Ambush Gate #1 engaged — clear all Creeper Woods monsters!");
    } else if zone == "citadel_boss_arena" {
        log("Redstone Golem awakened inside Ember Citadel!");
    }
}
"#;

    let mut extensions = BTreeMap::new();
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);
    DungeonsConfig::default().save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::dungeons_preset().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        dialogue_tree.to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.22));
    extensions.insert("world_spawn".to_string(), serde_json::json!([0.5, 64.0, 6.0]));
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("Minecraft Dungeons — Creeper Woods".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "Minecraft Dungeons — Creeper Woods".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![hero, blacksmith, merchant, elder],
        trigger: NarrativeTrigger {
            name: "heros_camp_plaza".to_string(),
            center: Vec3::new(0.5, 65.0, 7.5),
            size: Vec3::new(10.0, 3.0, 10.0),
            dialogue: Vec::new(),
        },
        world_edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Builds **MCBOX Survivors — Overworld Horde** — a cave-free Overworld isometric wave-survival
/// showcase (112×112 sealed terrain, Cherry Blossom Grove, shallow wading pond, ancient stone
/// shrines & central campfire clearing) configured with `CameraOverrideMode::IsometricArpg`,
/// `PlayerControllerMode::IsometricArpg`, `WorldTemplate::Superflat`, daytime sunlit Overworld
/// lighting (`time_of_day = 0.16`), and [`SurvivorsConfig`].
pub fn build_minecraft_survivors_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let world_edits: Vec<VoxelBlockPatch> = build_survivors_overworld_blocks(origin)
        .into_iter()
        .map(|(p, id)| patch(p.x, p.y, p.z, &id))
        .collect();

    // Featured Overworld Champion hero standing near the campfire clearing
    let hero = build_actor(
        "Survivor_Steve",
        "steve",
        rig_palette_for_skin("steve").1,
        Vec3::new(0.5, 65.0, 2.5),
        180.0,
    );

    // Sweeping sunlit 3/4 isometric establishing camera around the Overworld campfire clearing
    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-11.0, 78.5, -10.5),
            target: Vec3::new(0.5, 65.5, 1.5),
            fov_degrees: 38.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        3.0,
        CameraPose {
            position: Vec3::new(11.5, 79.0, -9.5),
            target: Vec3::new(0.5, 65.5, 1.5),
            fov_degrees: 38.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(-11.0, 78.5, -10.5),
            target: Vec3::new(0.5, 65.5, 1.5),
            fov_degrees: 38.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );

    // Golden Overworld morning sun + warm central campfire point light at (0.5, 65.5, 0.5)
    let mut campfire_embers = ParticleEmitter::new(10, ParticleKind::Fire, Vec3::new(0.5, 65.2, 0.5));
    campfire_embers.name = "Overworld Campfire Embers".to_string();
    campfire_embers.rate = 10.0;

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Overworld Campfire".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(0.5, 65.5, 0.5),
                color_rgb: kelvin_to_rgb(2500.0),
                kelvin: 2500.0,
                use_kelvin: true,
                intensity: 2.0,
                range: 18.0,
                volumetric_cone: false,
                volumetric_opacity: 0.18,
            },
            SceneLight {
                id: 2,
                name: "Overworld Morning Sun Key".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(-0.35, -0.88, 0.32).normalize(),
                    inner_angle_deg: 28.0,
                    outer_angle_deg: 58.0,
                },
                position: Vec3::new(18.0, 92.0, -16.0),
                color_rgb: kelvin_to_rgb(5600.0),
                kelvin: 5600.0,
                use_kelvin: true,
                intensity: 1.65,
                range: 64.0,
                volumetric_cone: false,
                volumetric_opacity: 0.12,
            },
        ],
        selected_light: Some(0),
        next_id: 16,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
        emitters: vec![campfire_embers],
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Clean);
    postfx.enabled = false;
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.10;
    postfx.saturation = 1.08;
    postfx.contrast = 1.04;

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    // Dedicated LogicGraph for MCBOX Survivors (0 validation diagnostics)
    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 60.0], NodeKind::OnStart);
    let n_title = graph.add_node(
        [320.0, 60.0],
        NodeKind::ShowTitleCard {
            title: "MCBOX SURVIVORS".to_string(),
            subtitle: "OVERWORLD HORDE — SURVIVE THE WAVES".to_string(),
            seconds: 3.0,
        },
    );
    let n_obj = graph.add_node(
        [620.0, 60.0],
        NodeKind::SetObjective {
            text: "Slay Overworld hordes, draft 3-card upgrades, loot chests & defeat Champions"
                .to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_title, 0));
    let _ = graph.connect((n_title, 0), (n_obj, 0));

    let npc_world = NpcWorldState {
        agents: Vec::new(),
        interactions: vec![WorldInteraction {
            id: "survivors_campfire_clearing".to_string(),
            label: "Overworld Campfire Clearing".to_string(),
            kind: InteractionKind::ZoneTrigger,
            position: Vec3::new(0.5, 65.0, 0.5),
            radius: 6.0,
            ..WorldInteraction::default()
        }],
    };

    let mut dialogue_tree = DialogueTree::new("MCBOX Survivors — Overworld Clearing");
    let p_intro = dialogue_tree.add_passage(
        "Horde Warning",
        "Overworld Scout",
        "Mobs are closing in from the woodland, cherry grove, and ancient shrines! Gather XP orbs, claim treasure chests with [E], and launch Wind Charge Mace air-slams with [Space]!",
        [60.0, 120.0],
    );
    dialogue_tree.entry_passage_id = p_intro;
    if let Some(p) = dialogue_tree.passage_mut(p_intro) {
        p.portrait_skin = "steve".to_string();
    }

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::IsometricArpg,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: true,
            title: "MCBOX SURVIVORS".to_string(),
            subtitle: "OVERWORLD HORDE • WAVE SURVIVAL".to_string(),
            bg_camera_pos: [-11.0, 78.5, -10.5],
            bg_camera_target: [0.5, 65.5, 1.5],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Play Survivors".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: true,
            objective_text: "Survive escalating Overworld waves & defeat Champion bosses"
                .to_string(),
            score_label: "KILLS".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::IsometricArpg,
        play_gamemode: PlayGamemode::Adventure,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        interact_key: InteractKey::KeyE,
        iso_yaw_deg: -135.0,
        iso_pitch_deg: 30.0,
        iso_distance: 8.6,
        iso_fov_deg: 56.0,
        iso_lookahead: 1.4,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut survivors_world = WorldProject::new(
        "MCBOX Survivors — Overworld Horde",
        WorldTemplate::Superflat {
            seed: 202624,
            preset: DEFAULT_SUPERFLAT_PRESET.to_string(),
            structures: false,
        },
    );
    survivors_world.id = "mcbox_survivors".to_string();
    survivors_world.folder_name = "mcbox_survivors".to_string();
    survivors_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(survivors_world);
    world_mgr.select(idx);

    let rhai_script = r#"// MCBOX Survivors — Overworld Horde Script
fn on_start() {
    log("MCBOX Survivors — Overworld Horde initialized!");
}
"#;

    let mut extensions = BTreeMap::new();
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);
    SurvivorsConfig::default().save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::vanilla_preset().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        dialogue_tree.to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.51));
    extensions.insert(
        "world_spawn".to_string(),
        serde_json::json!([0.5, 65.0, 2.5]),
    );
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("MCBOX Survivors — Overworld Horde".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "MCBOX Survivors — Overworld Horde".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![hero],
        trigger: NarrativeTrigger {
            name: "survivors_campfire_clearing".to_string(),
            center: Vec3::new(0.5, 65.0, 0.5),
            size: Vec3::new(12.0, 4.0, 12.0),
            dialogue: Vec::new(),
        },
        world_edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Showcase: **BlockSims — Suburban Life** — Isometric *The Sims*-inspired life simulation
/// technical demo featuring a cave-free 2-story American suburban house (`49×49` lot) with live
/// `1F / 2F / Roof` floor switching, dynamic camera-aware `Walls Up / Cutaway / Walls Down`
/// voxel diffing, 13 Blockbench `.bbmodel` furniture/exterior assets, Radial Pie Menu, 6 Needs,
/// Steve & Alex household autonomy, and spinning 3D Plumbob.
pub fn build_blocksims_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let world_edits: Vec<VoxelBlockPatch> = build_sims_initial_world_blocks(
        origin,
        SimsFloorView::Floor1,
        SimsWallMode::Cutaway,
        -135.0,
    )
    .into_iter()
    .map(|(p, id)| patch(p.x, p.y, p.z, &id))
    .collect();

    // Featured household Sims standing neatly in the sunlit living room & kitchen
    let steve = build_actor(
        "Sim_Steve",
        "steve",
        rig_palette_for_skin("steve").1,
        Vec3::new(-4.5, 65.0, 1.5),
        25.0,
    );
    let alex = build_actor(
        "Sim_Alex",
        "alex",
        rig_palette_for_skin("alex").1,
        Vec3::new(5.5, 65.0, -3.5),
        -140.0,
    );

    // Warm sunlit isometric establishing camera framing the 2-story American suburban house
    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(-14.5, 81.0, 16.0),
            target: Vec3::new(0.0, 66.0, 0.0),
            fov_degrees: 42.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        3.0,
        CameraPose {
            position: Vec3::new(14.5, 81.0, 16.0),
            target: Vec3::new(0.0, 66.0, 0.0),
            fov_degrees: 42.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(-14.5, 81.0, 16.0),
            target: Vec3::new(0.0, 66.0, 0.0),
            fov_degrees: 42.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Suburban Morning Sun".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(-0.32, -0.88, -0.34).normalize(),
                    inner_angle_deg: 30.0,
                    outer_angle_deg: 62.0,
                },
                position: Vec3::new(16.0, 92.0, 18.0),
                color_rgb: kelvin_to_rgb(5500.0),
                kelvin: 5500.0,
                use_kelvin: true,
                intensity: 1.55,
                range: 72.0,
                volumetric_cone: false,
                volumetric_opacity: 0.10,
            },
            SceneLight {
                id: 2,
                name: "Living Room Warm Lamp".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(-4.5, 67.6, 0.5),
                color_rgb: kelvin_to_rgb(3100.0),
                kelvin: 3100.0,
                use_kelvin: true,
                intensity: 1.35,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.12,
            },
            SceneLight {
                id: 3,
                name: "Kitchen Ceiling Warm Light".to_string(),
                enabled: true,
                kind: LightKind::Point,
                position: Vec3::new(6.0, 67.6, -3.0),
                color_rgb: kelvin_to_rgb(3400.0),
                kelvin: 3400.0,
                use_kelvin: true,
                intensity: 1.25,
                range: 14.0,
                volumetric_cone: false,
                volumetric_opacity: 0.12,
            },
        ],
        selected_light: Some(0),
        next_id: 12,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
        emitters: Vec::new(),
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Clean);
    postfx.enabled = false;
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.06;
    postfx.saturation = 1.06;
    postfx.contrast = 1.02;

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    // Clean dedicated LogicGraph for BlockSims (0 validation diagnostics)
    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 60.0], NodeKind::OnStart);
    let n_title = graph.add_node(
        [320.0, 60.0],
        NodeKind::ShowTitleCard {
            title: "BLOCKSIMS — SUBURBAN LIFE".to_string(),
            subtitle: "2-STORY SUBURBAN HOME · FREE CAMERA · PIE MENU".to_string(),
            seconds: 2.8,
        },
    );
    let n_obj = graph.add_node(
        [620.0, 60.0],
        NodeKind::SetObjective {
            text: "Click any floor, furniture, or Sim to queue actions & care for Steve & Alex"
                .to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_title, 0));
    let _ = graph.connect((n_title, 0), (n_obj, 0));

    let npc_world = NpcWorldState::default();
    let dialogue_tree = DialogueTree::new("BlockSims — Suburban Life");

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::IsometricArpg,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: false,
            title: "BLOCKSIMS — SUBURBAN LIFE".to_string(),
            subtitle: "2-STORY SUBURBAN HOME • CUTAWAY WALLS • NEEDS & PIE MENU".to_string(),
            bg_camera_pos: [-14.5, 81.0, 16.0],
            bg_camera_target: [0.0, 66.0, 0.0],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Play Household".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: true,
            show_score_counter: false,
            objective_text:
                "WASD Pan · RMB Rotate · Scroll Zoom · Click Furniture/Floor for Pie Menu"
                    .to_string(),
            score_label: "SIMOLEONS".to_string(),
            score_value: 2450,
            coins_value: 2450,
            speed_value: 1.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::IsometricArpg,
        play_gamemode: PlayGamemode::Adventure,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        interact_key: InteractKey::KeyE,
        iso_yaw_deg: -135.0,
        iso_pitch_deg: 40.0,
        iso_distance: 18.0,
        iso_fov_deg: 42.0,
        iso_lookahead: 0.0,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut sims_world = WorldProject::new(
        "BlockSims — Suburban Life",
        WorldTemplate::Superflat {
            seed: 202630,
            preset: DEFAULT_SUPERFLAT_PRESET.to_string(),
            structures: false,
        },
    );
    sims_world.id = "blocksims_suburban".to_string();
    sims_world.folder_name = "blocksims_suburban".to_string();
    sims_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(sims_world);
    world_mgr.select(idx);

    let rhai_script = r#"// BlockSims — Suburban Life Household Script
fn on_start() {
    log("BlockSims — Suburban Life initialized!");
}
"#;

    let mut extensions = BTreeMap::new();
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);
    SimsConfig::default().save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::vanilla_preset().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        dialogue_tree.to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.16));
    extensions.insert(
        "world_spawn".to_string(),
        serde_json::json!([0.5, 65.0, 2.5]),
    );
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("BlockSims — Suburban Life".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "BlockSims — Suburban Life".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![steve, alex],
        trigger: NarrativeTrigger {
            name: "suburban_home_lot".to_string(),
            center: Vec3::new(0.0, 65.0, 0.0),
            size: Vec3::new(22.0, 10.0, 16.0),
            dialogue: Vec::new(),
        },
        world_edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Showcase: **MCBOX Wheelie — Sky Balance** — High-altitude Minecraft wheel-balancing obstacle
/// course above the sunlit 3D clouds (`Y = 208`), featuring a Nano Banana 3 pixel-art `.bbmodel`
/// `"WHEELIE"` oak-and-iron wheel, an articulated 64×64 Minecraft rider balancing & pedaling atop
/// it, floating wood/metal jumps, narrow oak balance beam, smooth 90° curved bridges, 2 giant
/// counter-rotating circular turntable discs, 3 swinging oak barrel-log pendulums on iron chains,
/// and a festive pennant-bunting Finish Deck!
pub fn build_wheelie_experience() -> Sequence {
    let origin = IVec3::new(0, WHEELIE_DEFAULT_ORIGIN_Y, 0);
    let oy = origin.y as f32;
    let world_edits: Vec<VoxelBlockPatch> = build_wheelie_world_blocks(origin)
        .into_iter()
        .map(|(p, id)| patch(p.x, p.y, p.z, &id))
        .collect();

    let steve = build_actor(
        "Wheelie_Rider",
        "steve",
        rig_palette_for_skin("steve").1,
        Vec3::new(0.5, oy + 1.4, -1.5),
        180.0,
    );

    let mut camera = CameraTrack::default();
    camera.set_key(
        0.0,
        CameraPose {
            position: Vec3::new(0.5, oy + 3.1, 3.0),
            target: Vec3::new(0.5, oy + 1.9, -12.0),
            fov_degrees: 56.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );
    camera.set_key(
        6.0,
        CameraPose {
            position: Vec3::new(4.2, oy + 4.4, -6.0),
            target: Vec3::new(0.5, oy + 1.6, -24.0),
            fov_degrees: 56.0,
            roll_degrees: 0.0,
        },
        Interpolation::SmoothStep,
    );

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Sky Course Sunlight".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(-0.28, -0.90, -0.32).normalize(),
                    inner_angle_deg: 35.0,
                    outer_angle_deg: 72.0,
                },
                position: Vec3::new(24.0, oy + 42.0, -40.0),
                color_rgb: kelvin_to_rgb(5600.0),
                kelvin: 5600.0,
                use_kelvin: true,
                intensity: 1.45,
                range: 180.0,
                volumetric_cone: false,
                volumetric_opacity: 0.08,
            },
        ],
        selected_light: Some(0),
        next_id: 2,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
        emitters: Vec::new(),
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Clean);
    postfx.enabled = false;
    postfx.letterbox_aspect = 0.0;
    postfx.vignette = 0.04;
    postfx.saturation = 1.08;
    postfx.contrast = 1.02;

    let cinematics = CinematicsState {
        lighting,
        lens: CameraLensConfig::default(),
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    let mut graph = NodeGraph::new();
    let n_start = graph.add_node([60.0, 60.0], NodeKind::OnStart);
    let n_obj = graph.add_node(
        [320.0, 60.0],
        NodeKind::SetObjective {
            text: "Balance on the WHEELIE wheel across the sky course to the Finish Bunting!"
                .to_string(),
        },
    );
    let _ = graph.connect((n_start, 0), (n_obj, 0));

    let npc_world = NpcWorldState::default();
    let dialogue_tree = DialogueTree::new("MCBOX Wheelie — Sky Balance");

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::VanillaMinecraft,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: false,
            title: "MCBOX WHEELIE — SKY BALANCE".to_string(),
            subtitle: "SKY OBSTACLE COURSE • WHEEL BALANCE PHYSICS".to_string(),
            bg_camera_pos: [0.5, oy + 3.1, 3.0],
            bg_camera_target: [0.5, oy + 1.9, -12.0],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Start Ride".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: false,
            show_score_counter: false,
            objective_text: "W/S Roll • A/D Balance & Turn • Space Jump • R Checkpoint"
                .to_string(),
            score_label: "SPEED".to_string(),
            score_value: 0,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::CustomOnly,
        camera_mode: CameraOverrideMode::DirectorCinematic,
        play_gamemode: PlayGamemode::Adventure,
        allow_vanilla_inventory: false,
        allow_villager_trading: false,
        allow_vanilla_containers: false,
        allow_vanilla_entity_interact: false,
        allow_item_drop: false,
        allow_block_breaking: false,
        allow_block_placing: false,
        interact_key: InteractKey::KeyE,
        cinematics_fx: true,
        logic_and_scripts: true,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut wheelie_world = WorldProject::new(
        "MCBOX Wheelie — Sky Balance",
        WorldTemplate::EmptyVoid {
            seed: 202642,
            starter_platform: false,
        },
    );
    wheelie_world.id = "wheelie_sky_balance".to_string();
    wheelie_world.folder_name = "wheelie_sky_balance".to_string();
    wheelie_world.creative = false;
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(wheelie_world);
    world_mgr.select(idx);

    let rhai_script = r#"// MCBOX Wheelie — Sky Balance Course Script
fn on_start() {
    log("MCBOX Wheelie — Sky Balance initialized!");
}
"#;

    let mut extensions = BTreeMap::new();
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);
    WheelieConfig::default().save_to_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::adventure().to_value(),
    );
    extensions.insert(
        studio_gameplay::BEHAVIORS_EXTENSION_KEY.to_string(),
        BehaviorRegistry::default_behaviors().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::vanilla_preset().to_extension_value(),
    );
    extensions.insert(NPC_WORLD_EXTENSION_KEY.to_string(), npc_world.to_value());
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        dialogue_tree.to_extension_value(),
    );
    // Crisp sunlit daytime sky (mid-morning ~4500 ticks -> bright azure sky + glowing white clouds!)
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.18));
    extensions.insert(
        "world_spawn".to_string(),
        serde_json::json!([0.5, oy, -1.5]),
    );
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("MCBOX Wheelie — Sky Balance".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(rhai_script.to_string()),
    );

    Sequence {
        name: "MCBOX Wheelie — Sky Balance".to_string(),
        fps: 60.0,
        duration: 6.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![steve],
        trigger: NarrativeTrigger {
            name: "wheelie_sky_course".to_string(),
            center: Vec3::new(24.0, oy, -72.0),
            size: Vec3::new(80.0, 24.0, 160.0),
            dialogue: Vec::new(),
        },
        world_edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: Vec::new(),
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

/// Exact timeline timestamp (in seconds) when the 3x3 cracked stone trap floor shatters
/// beneath Steve's feet in *"The Sign in the Dark"* (`cave_fall`).
pub const CAVE_FALL_BREAK_TIME_S: f64 = 6.2;

/// Builds the complete Minecraft 26.3 block set for *"The Sign in the Dark"* (`cave_fall`),
/// anchored relative to `origin` (typically `(0, 64, 0)`):
/// - **Sealed Pitch-Black Underground Cavern** (`y = 28..62`, `x = -12..=12, z = -12..=12`):
///   solid deepslate/tuff/moss floor at `y = 28`, light-tight double walls (`x = +/-11, +/-12`,
///   `z = +/-11, +/-12`), organic overhanging stalactite ledges & pointed dripstone around the
///   outer perimeter (`r = 7..10`, keeping Shot 4's camera orbit corridor clear), and a thick
///   ceiling (`y = 62, 63`) with a single breakable 3x3 `cracked_stone_bricks` trap at `(0, 63, 0)`
///   over an air pocket at `y = 62`.
/// - **Surface Rocky Woodland Path** (`y = 64+`, `x = -12..=12, z = -12..=12`):
///   winding stone/coarse_dirt trail from `(0, 63, -8)` to `(0, 63, 3)` framed by spruce trees,
///   mossy boulders, ferns, short grass, and oak fence posts — leaving `(0, 64, 3)` completely
///   unobstructed for the high-detail 3D carved sad-face wooden signpost at `(0.5, 64.0, 3.25)`.
pub fn build_cave_fall_world_blocks(origin: glam::IVec3) -> Vec<(glam::IVec3, String)> {
    let mut blocks: BTreeMap<(i32, i32, i32), &'static str> = BTreeMap::new();
    let mut set = |dx: i32, dy: i32, dz: i32, id: &'static str| {
        blocks.insert((origin.x + dx, origin.y + dy, origin.z + dz), id);
    };

    let hash3 = |x: i32, y: i32, z: i32| -> i32 {
        (x.wrapping_mul(374_761_393)
            .wrapping_add(y.wrapping_mul(668_265_263))
            .wrapping_add(z.wrapping_mul(2_147_483_647 ^ 0x5bd1_e995)))
        .rem_euclid(100)
    };

    // 1. Explicitly carve the hollow underground cavern interior (`y = 29..=61`, `dy = -35..=-3`)
    //    so the set works identically on BOTH `Superflat` and `EmptyVoid` worlds.
    for dy in -35..=-3 {
        for dx in -10..=10 {
            for dz in -10..=10 {
                set(dx, dy, dz, "minecraft:air");
            }
        }
    }

    // 2. Solid Cavern Floor (`dy = -36` -> `y = 28`) across `x = -12..=12, z = -12..=12`
    for dx in -12..=12 {
        for dz in -12..=12 {
            let h = hash3(dx, -36, dz);
            let r_sq = dx * dx + dz * dz;
            let floor_blk = if r_sq <= 20 && h < 18 {
                "minecraft:moss_block"
            } else if h < 44 {
                "minecraft:deepslate"
            } else if h < 78 {
                "minecraft:cobbled_deepslate"
            } else {
                "minecraft:tuff"
            };
            set(dx, -36, dz, floor_blk);

            // Subtle outer perimeter cave rubble mounds at `y = 29` (`dy = -35`)
            if r_sq >= 64 && dx.abs() <= 10 && dz.abs() <= 10 && h < 42 {
                let rubble = if h < 16 {
                    "minecraft:moss_block"
                } else if h < 30 {
                    "minecraft:cobbled_deepslate"
                } else {
                    "minecraft:tuff"
                };
                set(dx, -35, dz, rubble);
            }
        }
    }

    // 3. Completely Sealed Double-Thick 4 Cavern Walls (`x = +/-11, +/-12` and `z = +/-11, +/-12`, `y = 28..=63`)
    for dy in -36_i32..=-1 {
        for dx in -12_i32..=12 {
            for dz in -12_i32..=12 {
                if dx.abs() < 11 && dz.abs() < 11 {
                    continue;
                }
                let h = hash3(dx, dy, dz);
                let wall_blk = if dy <= -22 {
                    if h < 52 {
                        "minecraft:deepslate"
                    } else if h < 82 {
                        "minecraft:cobbled_deepslate"
                    } else {
                        "minecraft:tuff"
                    }
                } else if dy <= -10 {
                    if h < 36 {
                        "minecraft:deepslate"
                    } else if h < 66 {
                        "minecraft:tuff"
                    } else if h < 86 {
                        "minecraft:cobbled_deepslate"
                    } else {
                        "minecraft:stone"
                    }
                } else if h < 45 {
                    "minecraft:stone"
                } else if h < 72 {
                    "minecraft:tuff"
                } else if h < 90 {
                    "minecraft:cobbled_deepslate"
                } else {
                    "minecraft:deepslate"
                };
                set(dx, dy, dz, wall_blk);
            }
        }
    }

    // 4. Jagged Overhanging Cave Ledges & Stalactites (`r = 7..10`)
    //    Keep Shot 4's negative-Z camera orbit corridor (`dz < 0 && r^2 < 74`) wide open so the
    //    sweeping orbit camera never clips into cave rock!
    for dy in -34..=-3 {
        for dx in -10..=10 {
            for dz in -10..=10 {
                let r_sq = dx * dx + dz * dz;
                let min_r_sq = if dz < 0 { 74 } else { 54 };
                if r_sq < min_r_sq {
                    continue;
                }
                let h = hash3(dx, dy, dz);
                let wall_edge = dx.abs() >= 9 || dz.abs() >= 9;
                let ledge_band = (dy + 34).rem_euclid(7) <= 2;
                let outer_jut = (wall_edge && (ledge_band || h < 42))
                    || (r_sq >= 82 && h < 58)
                    || (dz >= 7 && ledge_band && h < 48);
                if outer_jut {
                    let rock = if dy <= -20 {
                        if h < 45 {
                            "minecraft:deepslate"
                        } else if h < 78 {
                            "minecraft:cobbled_deepslate"
                        } else {
                            "minecraft:tuff"
                        }
                    } else if h < 45 {
                        "minecraft:tuff"
                    } else if h < 78 {
                        "minecraft:cobbled_deepslate"
                    } else {
                        "minecraft:stone"
                    };
                    set(dx, dy, dz, rock);
                }
            }
        }
    }

    // Pointed dripstone stalactites hanging from the upper cavern ceiling perimeter (`r >= 8`)
    for dx in -10..=10 {
        for dz in -10..=10 {
            let r_sq = dx * dx + dz * dz;
            if r_sq < 64 || (dz < 0 && r_sq < 76) {
                continue;
            }
            let h = hash3(dx, -3, dz);
            if h < 18 {
                let drop_len = 1 + (h % 3);
                for k in 0..drop_len {
                    set(dx, -3 - k, dz, "minecraft:pointed_dripstone");
                }
            }
        }
    }

    // 5. Thick Cavern Ceiling at `y = 62` (`dy = -2`) and Surface Ground at `y = 63` (`dy = -1`)
    for dx in -12_i32..=12 {
        for dz in -12_i32..=12 {
            let in_trap_3x3 = dx.abs() <= 1 && dz.abs() <= 1;
            let h = hash3(dx, -2, dz);

            // Sub-ceiling at `y = 62` (`dy = -2`): air directly below the 3x3 trap, solid rock elsewhere
            if in_trap_3x3 {
                set(dx, -2, dz, "minecraft:air");
            } else {
                let sub_blk = if h < 55 {
                    "minecraft:stone"
                } else {
                    "minecraft:deepslate"
                };
                set(dx, -2, dz, sub_blk);
            }

            // Surface floor at `y = 63` (`dy = -1`)
            if in_trap_3x3 {
                // Single breakable 3x3 trapdoor centered at `(0, 63, 0)`
                set(dx, -1, dz, "minecraft:cracked_stone_bricks");
            } else {
                // Winding rocky woodland path from `(0, 63, -8)` straight to `(0, 63, 3)`
                let path_center_x = if dz <= -7 { -1 } else { 0 };
                let on_path = (-10..=4).contains(&dz) && (dx - path_center_x).abs() <= 1;
                let path_edge = (-10..=4).contains(&dz) && (dx - path_center_x).abs() == 2 && h < 35;

                let surface_blk = if on_path {
                    if h < 42 {
                        "minecraft:coarse_dirt"
                    } else if h < 72 {
                        "minecraft:cobblestone"
                    } else if h < 88 {
                        "minecraft:mossy_cobblestone"
                    } else {
                        "minecraft:stone"
                    }
                } else if path_edge {
                    if h < 60 {
                        "minecraft:coarse_dirt"
                    } else {
                        "minecraft:moss_block"
                    }
                } else if h < 18 {
                    "minecraft:moss_block"
                } else if h < 28 {
                    "minecraft:coarse_dirt"
                } else {
                    "minecraft:grass_block"
                };
                set(dx, -1, dz, surface_blk);
            }
        }
    }

    // 6. Surface Rocky Woodland Set Dressing (`y = 64+`, `dy >= 0`)
    //    Spruce trees framing the woodland clearing (leaving all 3 surface camera sightlines & `(0, 64, 3)` clear)
    let spruce_trees: [(i32, i32, i32); 9] = [
        (-7, -7, 6),
        (-8, -1, 7),
        (-7, 5, 6),
        (-4, 9, 7),
        (0, 10, 6),
        (4, 9, 7),
        (8, 5, 6),
        (8, -2, 7),
        (7, -8, 6),
    ];
    for &(tx, tz, height) in &spruce_trees {
        for ty in 0..height {
            set(tx, ty, tz, "minecraft:spruce_log");
        }
        // Layered spruce foliage cone
        for (layer_y, radius) in [
            (height - 4, 2i32),
            (height - 3, 2),
            (height - 2, 1),
            (height - 1, 1),
            (height, 0),
        ] {
            if layer_y < 2 {
                continue;
            }
            for lx in -radius..=radius {
                for lz in -radius..=radius {
                    if radius == 2 && lx.abs() == 2 && lz.abs() == 2 {
                        continue;
                    }
                    let bx = tx + lx;
                    let bz = tz + lz;
                    if bx.abs() <= 12 && bz.abs() <= 12 {
                        if lx == 0 && lz == 0 && layer_y < height {
                            continue;
                        }
                        set(bx, layer_y, bz, "minecraft:spruce_leaves");
                    }
                }
            }
        }
    }

    // Mossy woodland boulders flanking the path (kept outside camera frustums)
    for &(bx, bz) in &[(-4, -5), (-5, 2), (5, 5), (-4, 6), (5, -1)] {
        set(bx, 0, bz, "minecraft:mossy_cobblestone");
        set(bx + 1, 0, bz, "minecraft:cobblestone");
        set(bx, 0, bz + 1, "minecraft:moss_block");
        set(bx, 1, bz, "minecraft:mossy_cobblestone");
    }

    // Oak fence posts framing the path & wooden signpost clearing
    for &(fx, fz) in &[(-2, 3), (2, 3), (-2, -4), (2, -6)] {
        set(fx, 0, fz, "minecraft:oak_fence");
    }

    // Woodland short grass & ferns along outer meadow margins (never blocking path or signpost)
    for dx in -11_i32..=11 {
        for dz in -11_i32..=11 {
            if dx.abs() <= 2 && dz <= 4 {
                continue;
            }
            let pos_key = (origin.x + dx, origin.y, origin.z + dz);
            if blocks.contains_key(&pos_key) {
                continue;
            }
            let ground = blocks.get(&(origin.x + dx, origin.y - 1, origin.z + dz));
            if !matches!(ground, Some(&"minecraft:grass_block" | &"minecraft:moss_block")) {
                continue;
            }
            let h = hash3(dx, 0, dz);
            if h < 12 {
                blocks.insert(pos_key, "minecraft:short_grass");
            } else if h < 18 {
                blocks.insert(pos_key, "minecraft:fern");
            }
        }
    }

    // Guarantee `(0, 64, 3)` has NO vanilla block so the 3D carved sad-face wooden signpost
    // at `(0.5, 64.0, 3.25)` renders completely unobstructed!
    blocks.remove(&(origin.x, origin.y, origin.z + 3));
    blocks.remove(&(origin.x, origin.y + 1, origin.z + 3));

    blocks
        .into_iter()
        .map(|((x, y, z), id)| (IVec3::new(x, y, z), id.to_string()))
        .collect()
}

/// Builds **The Sign in the Dark** (`cave_fall`) — a 14-second, 60 FPS, 4-shot choreographed
/// 3D cinematic Minecraft animation starring `Steve`:
/// - **Shot 1 (`0.0s..3.0s`)**: Tracking surface walk along the rocky woodland trail.
/// - **Shot 2 (`3.0s..5.4s`)**: Dramatic dolly-zoom onto the carved wooden sad-face sign `:(`.
/// - **Shot 3 (`5.4s..6.8s`)**: Low-angle shock looking down as the 3x3 cracked stone trapdoor
///   shatters at `t = 6.2s` and Steve plunges downward.
/// - **Shot 4 (`6.8s..14.0s`)**: Slow-motion weightless fall down the pitch-black cavern shaft
///   under a dramatic volumetric ceiling spotlight beam.
pub fn build_cave_fall_animation_experience() -> Sequence {
    let origin = IVec3::new(0, 64, 0);
    let world_edits: Vec<VoxelBlockPatch> = build_cave_fall_world_blocks(origin)
        .into_iter()
        .map(|(p, b)| patch(p.x, p.y, p.z, &b))
        .collect();

    // ── Actor: Steve (rendered with authentic Minecraft 26.3 Steve skin texture) ──
    let mut steve = RigTrack {
        name: "Steve".to_string(),
        skin_name: "steve".to_string(),
        palette: RigPalette::steve(),
        bendable_limbs: true,
        ..Default::default()
    };

    // Shot 1 (0.0s -> 2.8s): Natural walking cycle along +Z toward the wooden sad-face sign at z = 3.25
    let walk_steps = 8usize;
    let walk_start_z = -5.2f32;
    let walk_end_z = 0.35f32;
    for step in 0..=walk_steps {
        let t = step as f64 * 0.35;
        let frac = step as f32 / walk_steps as f32;
        let z = walk_start_z + (walk_end_z - walk_start_z) * frac;
        let bob_y = if step == 0 || step == walk_steps {
            64.0
        } else if step % 2 == 1 {
            64.07
        } else {
            64.0
        };
        steve
            .root_position
            .set_key(t, Vec3::new(0.5, bob_y, z), Interpolation::SmoothStep);

        let stride_sign = if step == 0 || step == walk_steps {
            0.0f32
        } else if step % 2 == 1 {
            1.0
        } else {
            -1.0
        };
        let leg_pitch = stride_sign * 34.0;
        let arm_pitch = stride_sign * 30.0;
        steve.set_bone_rotation(
            BoneId::RightLeg,
            t,
            Vec3::new(leg_pitch, 0.0, 0.0),
            Interpolation::SmoothStep,
        );
        steve.set_bone_rotation(
            BoneId::LeftLeg,
            t,
            Vec3::new(-leg_pitch, 0.0, 0.0),
            Interpolation::SmoothStep,
        );
        steve.set_bone_rotation(
            BoneId::RightArm,
            t,
            Vec3::new(-arm_pitch, 0.0, 4.0),
            Interpolation::SmoothStep,
        );
        steve.set_bone_rotation(
            BoneId::LeftArm,
            t,
            Vec3::new(arm_pitch, 0.0, -4.0),
            Interpolation::SmoothStep,
        );
        steve.set_bone_rotation(
            BoneId::Body,
            t,
            Vec3::new(3.5, stride_sign * 4.0, 0.0),
            Interpolation::SmoothStep,
        );
        steve.set_limb_bend(
            BoneId::RightLeg,
            t,
            if stride_sign < 0.0 { 22.0 } else { 8.0 },
            Interpolation::SmoothStep,
        );
        steve.set_limb_bend(
            BoneId::LeftLeg,
            t,
            if stride_sign > 0.0 { 22.0 } else { 8.0 },
            Interpolation::SmoothStep,
        );
        steve.set_limb_bend(BoneId::RightArm, t, -14.0, Interpolation::SmoothStep);
        steve.set_limb_bend(BoneId::LeftArm, t, -14.0, Interpolation::SmoothStep);
    }

    // Face +Z throughout the surface walk, stop, and shock; then turn toward the Shot 4 camera
    // so Steve's real face, torso, and upward-reaching arms catch the overhead spotlight beam!
    steve.set_bone_rotation(BoneId::Root, 0.0, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::Root, 6.76, Vec3::ZERO, Interpolation::Constant);
    steve.set_bone_rotation(
        BoneId::Root,
        6.8,
        Vec3::new(0.0, 162.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Root,
        14.0,
        Vec3::new(0.0, 198.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Head,
        0.0,
        Vec3::new(-2.0, 0.0, 0.0),
        Interpolation::SmoothStep,
    );

    // Shot 2 (2.8s -> 5.4s): Stopping on the cracked trap floor & curiously staring at the sad sign
    steve
        .root_position
        .set_key(3.0, Vec3::new(0.5, 64.0, 0.45), Interpolation::SmoothStep);
    steve
        .root_position
        .set_key(5.4, Vec3::new(0.5, 64.0, 0.45), Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::Body, 3.0, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::Body, 5.4, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::RightLeg, 3.0, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::LeftLeg, 3.0, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::RightLeg, 5.4, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_bone_rotation(BoneId::LeftLeg, 5.4, Vec3::ZERO, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::RightLeg, 3.0, 0.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::LeftLeg, 3.0, 0.0, Interpolation::SmoothStep);
    steve.set_bone_rotation(
        BoneId::RightArm,
        3.0,
        Vec3::new(-6.0, 0.0, 5.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftArm,
        3.0,
        Vec3::new(-6.0, 0.0, -5.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        5.3,
        Vec3::new(-6.0, 0.0, 5.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftArm,
        5.3,
        Vec3::new(-6.0, 0.0, -5.0),
        Interpolation::SmoothStep,
    );
    // Gentle curious head tilt gazing at `:(`
    steve.set_bone_rotation(
        BoneId::Head,
        3.1,
        Vec3::new(-4.0, 0.0, 10.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Head,
        5.3,
        Vec3::new(-4.0, 2.0, 10.0),
        Interpolation::SmoothStep,
    );

    // Shot 3 (5.4s -> 6.8s): Looking down in shock at the cracking stone + floor shatters at 6.2s!
    steve.set_bone_rotation(
        BoneId::Head,
        6.0,
        Vec3::new(38.0, 0.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Body,
        6.0,
        Vec3::new(12.0, 0.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        6.0,
        Vec3::new(20.0, 0.0, 12.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftArm,
        6.0,
        Vec3::new(20.0, 0.0, -12.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightLeg,
        6.0,
        Vec3::new(6.0, 0.0, 4.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftLeg,
        6.0,
        Vec3::new(-6.0, 0.0, -4.0),
        Interpolation::SmoothStep,
    );

    // 6.2s BREAK! Floor shatters — arms fly skyward, rapid drop into the dark shaft!
    steve.root_position.set_key(
        CAVE_FALL_BREAK_TIME_S,
        Vec3::new(0.5, 64.0, 0.45),
        Interpolation::Linear,
    );
    steve
        .root_position
        .set_key(6.45, Vec3::new(0.5, 62.6, 0.48), Interpolation::Linear);
    steve
        .root_position
        .set_key(6.78, Vec3::new(0.5, 58.2, 0.5), Interpolation::Constant);

    steve.set_bone_rotation(
        BoneId::RightArm,
        6.45,
        Vec3::new(-135.0, 0.0, 32.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftArm,
        6.45,
        Vec3::new(-135.0, 0.0, -32.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Head,
        6.55,
        Vec3::new(-18.0, 0.0, 0.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Body,
        6.55,
        Vec3::new(-24.0, 6.0, -4.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightLeg,
        6.55,
        Vec3::new(28.0, 0.0, 6.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftLeg,
        6.55,
        Vec3::new(-18.0, 0.0, -6.0),
        Interpolation::SmoothStep,
    );

    // Shot 4 (6.8s -> 14.0s): CINEMATIC SLOW-MOTION WEIGHTLESS FALL IN THE DARK CAVE!
    steve
        .root_position
        .set_key(6.8, Vec3::new(0.5, 55.5, 0.5), Interpolation::SmoothStep);
    steve
        .root_position
        .set_key(8.8, Vec3::new(0.5, 51.5, 0.5), Interpolation::Linear);
    steve
        .root_position
        .set_key(11.0, Vec3::new(0.5, 47.2, 0.5), Interpolation::Linear);
    steve
        .root_position
        .set_key(13.2, Vec3::new(0.5, 42.5, 0.5), Interpolation::Linear);
    steve
        .root_position
        .set_key(14.0, Vec3::new(0.5, 40.8, 0.5), Interpolation::SmoothStep);

    // Heroic dramatic falling pose: Torso gently arched back catching the downward ceiling spotlight
    // with arms thrown wide skyward so Steve's iconic Minecraft face stays 100% unobstructed!
    steve.set_bone_rotation(
        BoneId::Body,
        6.8,
        Vec3::new(-22.0, 10.0, -5.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Body,
        10.4,
        Vec3::new(-22.0, -4.0, 2.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Body,
        14.0,
        Vec3::new(-21.0, -14.0, 6.0),
        Interpolation::SmoothStep,
    );

    // Head tilted slightly up toward the distant sunlit ceiling hole while facing the camera
    steve.set_bone_rotation(
        BoneId::Head,
        6.8,
        Vec3::new(-8.0, 4.0, -3.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::Head,
        14.0,
        Vec3::new(-8.0, -6.0, 4.0),
        Interpolation::SmoothStep,
    );

    // Both arms thrown wide & reaching skyward toward the shaft of light (never covering his face!)
    // Negative Z on RightArm / positive Z on LeftArm abducts both arms outward into a heroic V-pose!
    steve.set_bone_rotation(
        BoneId::RightArm,
        6.8,
        Vec3::new(-146.0, 0.0, -34.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightArm,
        14.0,
        Vec3::new(-136.0, 0.0, -44.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftArm,
        6.8,
        Vec3::new(-146.0, 0.0, 34.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftArm,
        14.0,
        Vec3::new(-136.0, 0.0, 44.0),
        Interpolation::SmoothStep,
    );
    steve.set_limb_bend(BoneId::RightArm, 6.8, -14.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::RightArm, 14.0, -22.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::LeftArm, 6.8, -14.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::LeftArm, 14.0, -22.0, Interpolation::SmoothStep);

    // Dramatic asymmetric slow-motion mid-air leg silhouette
    steve.set_bone_rotation(
        BoneId::RightLeg,
        6.8,
        Vec3::new(34.0, 0.0, 8.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::RightLeg,
        14.0,
        Vec3::new(26.0, 0.0, 12.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftLeg,
        6.8,
        Vec3::new(-14.0, 0.0, -6.0),
        Interpolation::SmoothStep,
    );
    steve.set_bone_rotation(
        BoneId::LeftLeg,
        14.0,
        Vec3::new(-22.0, 0.0, -10.0),
        Interpolation::SmoothStep,
    );
    steve.set_limb_bend(BoneId::RightLeg, 6.8, 52.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::RightLeg, 14.0, 58.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::LeftLeg, 6.8, 18.0, Interpolation::SmoothStep);
    steve.set_limb_bend(BoneId::LeftLeg, 14.0, 26.0, Interpolation::SmoothStep);

    // ── 4-Shot Director Camera Choreography (crisp cuts at 3.0s, 5.4s, 6.8s via Constant holds) ──
    let mut camera = CameraTrack::default();
    let shot1_a = CameraPose {
        position: Vec3::new(4.2, 65.8, -7.2),
        target: Vec3::new(0.5, 65.2, -3.5),
        fov_degrees: 46.0,
        roll_degrees: 0.0,
    };
    let shot1_b = CameraPose {
        position: Vec3::new(3.4, 65.5, -2.6),
        target: Vec3::new(0.5, 65.2, 1.8),
        fov_degrees: 44.0,
        roll_degrees: 0.0,
    };
    camera.set_key(0.0, shot1_a, Interpolation::SmoothStep);
    camera.set_key(2.98, shot1_b, Interpolation::Constant);

    let shot2_a = CameraPose {
        position: Vec3::new(0.5, 65.50, -0.25),
        target: Vec3::new(0.5, 65.45, 3.25),
        fov_degrees: 42.0,
        roll_degrees: 0.0,
    };
    let shot2_b = CameraPose {
        position: Vec3::new(0.5, 65.48, 0.78),
        target: Vec3::new(0.5, 65.45, 3.25),
        fov_degrees: 36.0,
        roll_degrees: 0.0,
    };
    camera.set_key(3.0, shot2_a, Interpolation::SmoothStep);
    camera.set_key(5.38, shot2_b, Interpolation::Constant);

    let shot3_a = CameraPose {
        position: Vec3::new(2.7, 64.9, 2.5),
        target: Vec3::new(0.5, 64.5, 0.5),
        fov_degrees: 48.0,
        roll_degrees: 0.0,
    };
    let shot3_b = CameraPose {
        position: Vec3::new(2.5, 65.4, 2.3),
        target: Vec3::new(0.5, 62.2, 0.5),
        fov_degrees: 52.0,
        roll_degrees: 0.0,
    };
    camera.set_key(5.4, shot3_a, Interpolation::SmoothStep);
    camera.set_key(6.78, shot3_b, Interpolation::Constant);

    let shot4_a = CameraPose {
        position: Vec3::new(4.8, 56.8, -6.0),
        target: Vec3::new(0.5, 56.2, 0.5),
        fov_degrees: 44.0,
        roll_degrees: 0.0,
    };
    let shot4_b = CameraPose {
        position: Vec3::new(1.8, 50.6, -7.0),
        target: Vec3::new(0.5, 49.8, 0.5),
        fov_degrees: 44.0,
        roll_degrees: 0.0,
    };
    let shot4_c = CameraPose {
        position: Vec3::new(-4.2, 42.6, -6.2),
        target: Vec3::new(0.5, 42.0, 0.5),
        fov_degrees: 44.0,
        roll_degrees: 0.0,
    };
    camera.set_key(6.8, shot4_a, Interpolation::SmoothStep);
    camera.set_key(10.2, shot4_b, Interpolation::SmoothStep);
    camera.set_key(14.0, shot4_c, Interpolation::SmoothStep);

    // Matching 4-camera SequencerDoc with clean cuts & named cameras
    let mut cam1_track = CameraTrack::default();
    cam1_track.set_key(0.0, shot1_a, Interpolation::SmoothStep);
    cam1_track.set_key(3.0, shot1_b, Interpolation::SmoothStep);

    let mut cam2_track = CameraTrack::default();
    cam2_track.set_key(3.0, shot2_a, Interpolation::SmoothStep);
    cam2_track.set_key(5.4, shot2_b, Interpolation::SmoothStep);

    let mut cam3_track = CameraTrack::default();
    cam3_track.set_key(5.4, shot3_a, Interpolation::SmoothStep);
    cam3_track.set_key(6.8, shot3_b, Interpolation::SmoothStep);

    let mut cam4_track = CameraTrack::default();
    cam4_track.set_key(6.8, shot4_a, Interpolation::SmoothStep);
    cam4_track.set_key(10.2, shot4_b, Interpolation::SmoothStep);
    cam4_track.set_key(14.0, shot4_c, Interpolation::SmoothStep);

    let seq_doc = SequencerDoc {
        cameras: vec![
            NamedCamera {
                id: 1,
                name: "Shot 1: Woodland Walk".to_string(),
                track: cam1_track,
                lens_mm: 35.0,
            },
            NamedCamera {
                id: 2,
                name: "Shot 2: Sad Sign Dolly-Zoom".to_string(),
                track: cam2_track,
                lens_mm: 85.0,
            },
            NamedCamera {
                id: 3,
                name: "Shot 3: Trap Floor Shatter".to_string(),
                track: cam3_track,
                lens_mm: 28.0,
            },
            NamedCamera {
                id: 4,
                name: "Shot 4: Slow-Mo Cave Spotlight".to_string(),
                track: cam4_track,
                lens_mm: 50.0,
            },
        ],
        cuts: vec![
            CameraCut {
                id: 101,
                camera_id: 1,
                start: 0.0,
                end: 3.0,
                blend_s: 0.0,
            },
            CameraCut {
                id: 102,
                camera_id: 2,
                start: 3.0,
                end: 5.4,
                blend_s: 0.0,
            },
            CameraCut {
                id: 103,
                camera_id: 3,
                start: 5.4,
                end: 6.8,
                blend_s: 0.0,
            },
            CameraCut {
                id: 104,
                camera_id: 4,
                start: 6.8,
                end: 14.0,
                blend_s: 0.0,
            },
        ],
        events: Vec::new(),
        env: EnvCurves::default(),
        clips: vec![CutsceneClipDef {
            name: "the_sign_in_the_dark".to_string(),
            start: 0.0,
            end: 14.0,
            lock_input: true,
            letterbox_aspect: 2.39,
            blend_in_s: 0.0,
            blend_out_s: 0.35,
            skippable: true,
            return_camera: ReturnCamera::Player,
        }],
    };

    // ── Cinematics Lighting, Volumetric Spotlight, Dust Motes & 2.39:1 Cinema35mm Letterbox ──
    let mut dust_motes = ParticleEmitter::new(10, ParticleKind::Dust, Vec3::new(0.5, 50.0, 0.5));
    dust_motes.name = "Cave Shaft Dust Motes".to_string();
    dust_motes.rate = 14.0;

    let lighting = SceneLightingState {
        lights: vec![
            SceneLight {
                id: 1,
                name: "Cave Hole Spotlight".to_string(),
                enabled: true,
                kind: LightKind::Spot {
                    direction: Vec3::new(0.0, -1.0, 0.0),
                    inner_angle_deg: 10.0,
                    outer_angle_deg: 22.0,
                },
                position: Vec3::new(0.5, 63.2, 0.5),
                color_rgb: [1.0, 0.94, 0.78],
                kelvin: 4400.0,
                use_kelvin: false,
                intensity: 3.6,
                range: 42.0,
                volumetric_cone: true,
                volumetric_opacity: 0.42,
            },
            SceneLight {
                id: 2,
                name: "Moonlight Cave Rim".to_string(),
                enabled: false,
                kind: LightKind::Spot {
                    direction: Vec3::new(-0.42, -0.72, 0.55).normalize(),
                    inner_angle_deg: 18.0,
                    outer_angle_deg: 36.0,
                },
                position: Vec3::new(4.2, 56.5, -4.4),
                color_rgb: [0.56, 0.74, 1.0],
                kelvin: 8400.0,
                use_kelvin: false,
                intensity: 0.35,
                range: 12.0,
                volumetric_cone: false,
                volumetric_opacity: 0.12,
            },
        ],
        selected_light: Some(0),
        next_id: 20,
        atmosphere: AtmosphereConfig::from_preset(AtmospherePreset::ClearDay),
        emitters: vec![dust_motes],
    };

    let mut postfx = PostFxStack::from_preset(PostFxPreset::Cinema35mm);
    postfx.enabled = true;
    postfx.letterbox_aspect = 2.39;
    postfx.vignette = 0.28;
    postfx.film_grain = 0.05;

    let lens = CameraLensConfig {
        aspect_guide: AspectRatioGuide::Anamorphic239,
        ..CameraLensConfig::default()
    };

    let cinematics = CinematicsState {
        lighting,
        lens,
        postfx,
        actor_fx: BTreeMap::new(),
        camera_cuts: Default::default(),
        ..Default::default()
    };

    let ui_config = ExperienceUiConfig {
        player_mode: PlayerControllerMode::VanillaMinecraft,
        lane_runner: LaneRunnerConfig::default(),
        main_menu: MainMenuConfig {
            enabled: false,
            title: "THE SIGN IN THE DARK".to_string(),
            subtitle: "4-Shot 3D Cinematic Minecraft Animation".to_string(),
            bg_camera_pos: [4.2, 65.8, -7.2],
            bg_camera_target: [0.5, 65.2, -3.5],
            theme: MenuStyle::CinematicDark,
            buttons: vec![
                MenuButtonDef {
                    label: "Watch Short".to_string(),
                    action: MenuButtonAction::StartExperience,
                },
                MenuButtonDef {
                    label: "Return to Studio".to_string(),
                    action: MenuButtonAction::QuitToEditor,
                },
            ],
        },
        hud: HudLayoutConfig {
            show_objective: false,
            show_score_counter: false,
            objective_text: String::new(),
            score_label: "SHOT".to_string(),
            score_value: 1,
            coins_value: 0,
            speed_value: 0.0,
        },
        text_style: TextStyleConfig::from_preset(TextStylePreset::CinematicTypewriter),
    };

    let overrides = EngineOverrides {
        hud_mode: HudOverrideMode::Vanilla1To1,
        camera_mode: CameraOverrideMode::VanillaPlayer,
        play_gamemode: PlayGamemode::Creative,
        allow_vanilla_inventory: true,
        interact_key: InteractKey::KeyF,
        cinematics_fx: true,
        logic_and_scripts: false,
        ..EngineOverrides::vanilla_1to1()
    };

    let mut cave_world = WorldProject::new(
        "The Sign in the Dark",
        WorldTemplate::Superflat {
            seed: 202614,
            preset: DEFAULT_SUPERFLAT_PRESET.to_string(),
            structures: false,
        },
    );
    cave_world.id = "cave_fall_short".to_string();
    cave_world.folder_name = "cave_fall_short".to_string();
    let mut world_mgr = WorldProjectManager::default();
    let idx = world_mgr.add_or_update(cave_world);
    world_mgr.select(idx);

    // Strictly isolated clean NodeGraph, DialogueTree & Vanilla UI Studio preset
    let graph = NodeGraph::new();
    let dialogue_tree = DialogueTree::new("The Sign in the Dark");

    let mut extensions = BTreeMap::new();
    if let Ok(val) = world_mgr.to_extension_value() {
        extensions.insert(WorldProjectManager::EXTENSION_KEY.to_string(), val);
    }
    overrides.save_to_extensions(&mut extensions);
    seq_doc.write_extensions(&mut extensions);
    extensions.insert(LOGIC_EXTENSION_KEY.to_string(), graph.to_value());
    extensions.insert(
        RULES_EXTENSION_KEY.to_string(),
        GameRules::creative().to_value(),
    );
    extensions.insert("cinematics".to_string(), cinematics.to_json_value());
    extensions.insert(UI_CONFIG_EXTENSION_KEY.to_string(), ui_config.to_value());
    extensions.insert(
        UI_DESIGNER_EXTENSION_KEY.to_string(),
        UiStudioDocument::vanilla_preset().to_extension_value(),
    );
    extensions.insert(
        NPC_WORLD_EXTENSION_KEY.to_string(),
        NpcWorldState::default().to_value(),
    );
    extensions.insert(
        DIALOGUE_TREE_EXTENSION_KEY.to_string(),
        dialogue_tree.to_extension_value(),
    );
    extensions.insert("time_of_day".to_string(), serde_json::json!(0.25));
    extensions.insert(
        "world_spawn".to_string(),
        serde_json::json!([0.5, 64.0, -5.2]),
    );
    extensions.insert(
        "experience_name".to_string(),
        serde_json::Value::String("The Sign in the Dark".to_string()),
    );
    extensions.insert(
        "rhai_script".to_string(),
        serde_json::Value::String(
            "// The Sign in the Dark — 4-Shot Cinematic Short\nfn on_start() { log(\"The Sign in the Dark ready.\"); }\n"
                .to_string(),
        ),
    );

    Sequence {
        name: "The Sign in the Dark".to_string(),
        fps: 60.0,
        duration: 14.0,
        current_time: 0.0,
        playing: false,
        looping: true,
        time_scale: 1.0,
        camera,
        actors: vec![steve],
        trigger: NarrativeTrigger {
            name: "Sad_Sign_Trapdoor".to_string(),
            center: Vec3::new(0.5, 64.0, 0.5),
            size: Vec3::new(3.0, 2.0, 3.0),
            dialogue: Vec::new(),
        },
        world_edits,
        audio_tracks: AudioTrack::default_tracks(),
        audio_clips: {
            // Editable modular timeline audio clips for "The Sign in the Dark":
            // Each clip references a legal Minecraft sound event (resolved at runtime from the
            // user's local Minecraft build, never packaged) with a procedural fallback synth if
            // local MC sounds have not been imported yet — and can be swapped in 1 click for any
            // custom .wav / .ogg / .mp3 / .flac audio file!
            let mut footsteps = AudioTrackClip::new_minecraft(
                1,
                1, // SFX track
                "Grass Footsteps",
                "minecraft:block.grass.step",
                1,
                0.75,
                Some("block_place"),
            );
            footsteps.volume = 0.7;

            let mut floor_shatter = AudioTrackClip::new_minecraft(
                2,
                1, // SFX track
                "Floor Shatter",
                "minecraft:block.deepslate.break",
                1,
                6.20,
                Some("cave_fall.floor_break"),
            );
            floor_shatter.volume = 1.0;

            let mut drop_whoosh = AudioTrackClip::new_minecraft(
                3,
                1, // SFX track
                "Drop Whoosh",
                "minecraft:entity.ender_dragon.flap",
                2,
                6.26,
                Some("cave_fall.whoosh"),
            );
            drop_whoosh.volume = 0.75;
            drop_whoosh.pitch = 1.25;
            drop_whoosh.fade_out_s = 0.25;

            let mut impact = AudioTrackClip::new_minecraft(
                4,
                1, // SFX track
                "Cavern Impact",
                "minecraft:entity.player.big_fall",
                1,
                7.45,
                Some("cave_fall.impact"),
            );
            impact.volume = 0.95;

            let mut cave_bed = AudioTrackClip::new_minecraft(
                5,
                4, // Ambience track
                "Deep Cavern Ambience",
                "minecraft:ambient.cave",
                3,
                6.80,
                None,
            );
            cave_bed.volume = 0.55;
            cave_bed.fade_in_s = 0.6;
            cave_bed.fade_out_s = 1.2;

            vec![footsteps, floor_shatter, drop_whoosh, impact, cave_bed]
        },
        audio_overrides: BTreeMap::new(),
        extra_sequences: Vec::new(),
        extensions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use studio_gameplay::{DUNGEONS_EXTENSION_KEY, SIMS_EXTENSION_KEY, SURVIVORS_EXTENSION_KEY};

    fn workspace_experiences_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("experiences")
    }

    fn assert_experience_valid(seq: &Sequence, expected_mode: PlayerControllerMode) {
        let cin_val = seq
            .extensions
            .get("cinematics")
            .expect("experience missing extensions[\"cinematics\"]");
        let cin: CinematicsState =
            serde_json::from_value(cin_val.clone()).expect("cinematics deserialization");
        assert!(
            !cin.lighting.lights.is_empty(),
            "{}: expected scene lights",
            seq.name
        );

        let graph_val = seq
            .extensions
            .get(LOGIC_EXTENSION_KEY)
            .expect("experience missing extensions[\"logic_graph\"]");
        let graph = NodeGraph::from_value(graph_val).expect("logic_graph deserialization");
        let diags = graph.validate();
        assert!(
            diags.is_empty(),
            "{}: logic graph validation diagnostics: {:?}",
            seq.name,
            diags
        );

        let ui_val = seq
            .extensions
            .get(UI_CONFIG_EXTENSION_KEY)
            .expect("experience missing extensions[\"ui_config\"]");
        let ui = ExperienceUiConfig::from_value(ui_val).expect("ui_config deserialization");
        assert_eq!(ui.player_mode, expected_mode);

        let npc_val = seq
            .extensions
            .get(NPC_WORLD_EXTENSION_KEY)
            .expect("experience missing extensions[\"npc_world\"]");
        let _npc = NpcWorldState::from_value(npc_val).expect("npc_world deserialization");
    }

    #[test]
    fn builders_produce_valid_experiences() {
        let sandbox = build_animation_sandbox_experience();
        assert_experience_valid(&sandbox, PlayerControllerMode::VanillaMinecraft);
        assert_eq!(sandbox.actors.len(), 2);
        assert_eq!(sandbox.actors[0].name, "Steve_Hero");
        assert_eq!(sandbox.actors[1].name, "Alex_Director");
        let sandbox_cin: CinematicsState =
            serde_json::from_value(sandbox.extensions["cinematics"].clone()).unwrap();
        assert_eq!(sandbox_cin.lighting.lights.len(), 3);
        let sandbox_world = WorldProjectManager::from_extension_value(
            &sandbox.extensions[WorldProjectManager::EXTENSION_KEY],
        )
        .unwrap();
        assert!(matches!(
            sandbox_world.active_project().unwrap().template,
            WorldTemplate::Superflat { .. }
        ));
        let sandbox_json = serde_json::to_string(&sandbox).expect("serialize sandbox");
        let sandbox_rt: Sequence = serde_json::from_str(&sandbox_json).expect("roundtrip sandbox");
        assert_experience_valid(&sandbox_rt, PlayerControllerMode::VanillaMinecraft);

        let narrative = build_narrative_adventure_experience();
        assert_experience_valid(&narrative, PlayerControllerMode::VanillaMinecraft);
        assert!(!narrative.extra_sequences.is_empty());
        assert!(narrative.world_edits.iter().any(|e| e.y == 64));
        assert!(narrative
            .extensions
            .contains_key(WorldProjectManager::EXTENSION_KEY));
        let narrative_ov = EngineOverrides::load_from_extensions(&narrative.extensions);
        assert!(narrative_ov.cinematics_fx && narrative_ov.logic_and_scripts);
        let narrative_graph =
            NodeGraph::from_value(&narrative.extensions[LOGIC_EXTENSION_KEY]).unwrap();
        assert!(narrative_graph.validate().is_empty());
        assert!(narrative_graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::Choice { options, .. } if options.len() == 3
        )));
        assert!(narrative_graph
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::RunMcCommand { .. })));
        assert!(narrative_graph
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::SummonEntity { .. })));
        let narrative_npc =
            NpcWorldState::from_value(&narrative.extensions[NPC_WORLD_EXTENSION_KEY]).unwrap();
        assert!(narrative_npc
            .interactions
            .iter()
            .any(|i| matches!(i.kind, InteractionKind::ZoneTrigger)));
        let narrative_json = serde_json::to_string(&narrative).expect("serialize narrative");
        let narrative_rt: Sequence =
            serde_json::from_str(&narrative_json).expect("roundtrip narrative");
        assert_experience_valid(&narrative_rt, PlayerControllerMode::VanillaMinecraft);

        let rpg = build_mini_rpg_experience();
        assert_experience_valid(&rpg, PlayerControllerMode::VanillaMinecraft);
        assert!(!rpg.extra_sequences.is_empty());
        assert!(rpg
            .extensions
            .contains_key(WorldProjectManager::EXTENSION_KEY));
        let rpg_ov = EngineOverrides::load_from_extensions(&rpg.extensions);
        assert!(rpg_ov.cinematics_fx && rpg_ov.logic_and_scripts);

        let cave = build_narrative_cave_experience();
        assert_experience_valid(&cave, PlayerControllerMode::VanillaMinecraft);
        assert!(cave.extensions.contains_key("story_script"));
        let cave_ov = EngineOverrides::load_from_extensions(&cave.extensions);
        assert!(cave_ov.should_hide_vanilla_layer("minecraft:player_health"));

        let runner = build_subway_surfer_experience();
        assert_experience_valid(&runner, PlayerControllerMode::LaneRunner3D);
        let runner_ov = EngineOverrides::load_from_extensions(&runner.extensions);
        assert_eq!(runner_ov.hud_mode, HudOverrideMode::CustomOnly);
        assert_eq!(runner_ov.camera_mode, CameraOverrideMode::LaneRunner3D);
        let runner_ui =
            ExperienceUiConfig::from_value(&runner.extensions[UI_CONFIG_EXTENSION_KEY]).unwrap();
        assert_eq!(runner_ui.main_menu.title, "MINECRAFT SURFER");
        assert_eq!(
            runner_ui.main_menu.subtitle,
            "ESCAPE OFFICER WARDEN • INFINITE 3-LANE RUNNER"
        );
        let runner_world = WorldProjectManager::from_extension_value(
            &runner.extensions[WorldProjectManager::EXTENSION_KEY],
        )
        .unwrap();
        assert_eq!(
            runner_world.active_project().unwrap().template,
            WorldTemplate::EmptyVoid {
                seed: 777,
                starter_platform: false
            }
        );
        let coins: Vec<CollectibleItem> =
            serde_json::from_value(runner.extensions["collectibles"].clone()).unwrap();
        assert!(coins.len() >= 24);
        let runner_json = serde_json::to_string(&runner).expect("serialize runner");
        let runner_rt: Sequence = serde_json::from_str(&runner_json).expect("roundtrip runner");
        assert_experience_valid(&runner_rt, PlayerControllerMode::LaneRunner3D);

        let doom = build_doomcraft_fps_experience();
        assert_experience_valid(&doom, PlayerControllerMode::ClassicDoomFps);
        let doom_ov = EngineOverrides::load_from_extensions(&doom.extensions);
        assert_eq!(doom_ov.hud_mode, HudOverrideMode::CustomOnly);
        assert_eq!(doom_ov.camera_mode, CameraOverrideMode::FirstPersonDoom);
        assert!(doom_ov.cinematics_fx && doom_ov.logic_and_scripts);
        let doom_world = WorldProjectManager::from_extension_value(
            &doom.extensions[WorldProjectManager::EXTENSION_KEY],
        )
        .unwrap();
        assert_eq!(doom_world.active_project().unwrap().id, "doomcraft_fps");
        let doom_cin: CinematicsState =
            serde_json::from_value(doom.extensions["cinematics"].clone()).unwrap();
        assert!(doom_cin.postfx.enabled);
        assert!(doom_cin.postfx.contrast > 1.15);
        assert!(doom_cin.lighting.lights.len() >= 4);
        let mut rhai_rt = studio_scripting::ScriptRuntime::default();
        rhai_rt.source = doom.extensions["rhai_script"]
            .as_str()
            .expect("rhai_script string")
            .to_string();
        rhai_rt
            .compile()
            .expect("doomcraft starter Rhai script compiles cleanly");
        let doom_json = serde_json::to_string(&doom).expect("serialize doomcraft");
        let doom_rt: Sequence = serde_json::from_str(&doom_json).expect("roundtrip doomcraft");
        assert_experience_valid(&doom_rt, PlayerControllerMode::ClassicDoomFps);

        let fishing = build_riverfront_fishing_experience();
        assert_experience_valid(&fishing, PlayerControllerMode::OverTheShoulderFishing);
        let fishing_ov = EngineOverrides::load_from_extensions(&fishing.extensions);
        assert_eq!(fishing_ov.hud_mode, HudOverrideMode::CustomOnly);
        assert_eq!(
            fishing_ov.camera_mode,
            CameraOverrideMode::OverTheShoulderFishing
        );
        assert!(fishing.world_edits.iter().any(|e| e.block_id == "minecraft:water"));
        assert!(fishing.world_edits.iter().any(|e| e.block_id == "minecraft:spruce_leaves"));
        let fishing_json = serde_json::to_string(&fishing).expect("serialize fishing");
        let fishing_rt: Sequence =
            serde_json::from_str(&fishing_json).expect("roundtrip fishing");
        assert_experience_valid(&fishing_rt, PlayerControllerMode::OverTheShoulderFishing);

        let rpg = build_emerald_vale_rpg_experience();
        assert_experience_valid(&rpg, PlayerControllerMode::VanillaMinecraft);
        let rpg_ov = EngineOverrides::load_from_extensions(&rpg.extensions);
        assert_eq!(rpg_ov.play_gamemode, PlayGamemode::Adventure);
        assert!(rpg_ov.vanilla_inventory_blocked());
        assert_eq!(rpg_ov.interact_key, InteractKey::KeyF);
        let surfer_ov_check = EngineOverrides::load_from_extensions(&runner.extensions);
        assert_eq!(surfer_ov_check.play_gamemode, PlayGamemode::CustomLocked);
        assert!(surfer_ov_check.vanilla_inventory_blocked());
        assert!(surfer_ov_check.vanilla_hotbar_blocked());
        let fishing_ov_check = EngineOverrides::load_from_extensions(&fishing.extensions);
        assert_eq!(fishing_ov_check.play_gamemode, PlayGamemode::CustomLocked);
        assert!(fishing_ov_check.vanilla_inventory_blocked());
        let rpg_data = RpgProject::from_extensions(&rpg.extensions);
        assert!(
            rpg_data.validate().is_empty(),
            "Emerald Vale RPG validation errors: {:?}",
            rpg_data.validate()
        );
        let regions = SceneRegistry::from_extensions(&rpg.extensions);
        assert_eq!(regions.scenes.len(), 2);
        let seq_doc = SequencerDoc::from_extensions(&rpg.extensions);
        assert_eq!(seq_doc.cameras.len(), 2);
        assert!(seq_doc.clip("crypt_reveal").is_some());
        let mut rhai_rpg = studio_scripting::ScriptRuntime::default();
        rhai_rpg.source = rpg.extensions["rhai_script"]
            .as_str()
            .expect("rhai_script")
            .to_string();
        rhai_rpg
            .compile()
            .expect("Emerald Vale Rhai script compiles cleanly");
    }

    #[test]
    fn emerald_vale_rpg_completes_quest_and_pie_restores_bit_exact() {
        use crate::ui::{StudioCommand, StudioRuntimeMode, StudioState};
        use studio_gameplay::QuestStatus;
        use studio_logic::{LogicEffect, LogicEvent};

        let mut state = StudioState::default();
        state.sequence = build_emerald_vale_rpg_experience();
        state.sync_extensions_from_sequence();
        state.sync_extensions_to_sequence();

        let pre_play_json = serde_json::to_string(&state.sequence).expect("pre-play json");

        // Enter Play-in-Editor (captures bit-exact snapshot + spawns RPG session)
        state.set_runtime_mode(StudioRuntimeMode::PlayInHorizon);
        assert!(state.play_session.is_some());
        assert!(state.rpg_session.is_some());
        let spawn_cmds = state.take_commands();
        assert!(
            spawn_cmds
                .iter()
                .any(|c| matches!(c, StudioCommand::RpgSpawnAgent { .. })),
            "RPG spawners must use native StudioCommand::RpgSpawnAgent"
        );
        assert!(
            !spawn_cmds.iter().any(|c| matches!(
                c,
                StudioCommand::RunMcCommand(s) if s.contains("/tag") || s.contains("/tp") || s.contains("/kill")
            )),
            "RPG spawn must NEVER emit blocking /tag, /tp, or /kill slash commands: {spawn_cmds:?}"
        );

        // Tick RPG FSM patrol and verify agent movement uses native zero-blocking RpgMoveAgent (NEVER /tp!)
        state.tick_runtime(0.05);
        let move_cmds = state.take_commands();
        assert!(
            move_cmds
                .iter()
                .any(|c| matches!(c, StudioCommand::RpgMoveAgent { .. })),
            "Patrolling RPG agents must emit native StudioCommand::RpgMoveAgent"
        );
        assert!(
            !move_cmds.iter().any(|c| matches!(c, StudioCommand::RunMcCommand(s) if s.contains("/tp"))),
            "RPG FSM movement must NEVER emit blocking /tp commands: {move_cmds:?}"
        );

        // Record a simulated gameplay block mutation inside the PIE WorldChangeJournal
        if let Some(snap) = &mut state.play_session {
            snap.journal
                .record_block(IVec3::new(1, 64, 1), "minecraft:grass_block");
        }
        state.apply_logic_effects(vec![
            LogicEffect::MoveNpc {
                npc: "Elder Rowan".to_string(),
                target: [5.0, 64.0, 5.0],
                speed: 4.0,
            },
            LogicEffect::PlaceBlock {
                pos: [1, 64, 1],
                state: "minecraft:gold_block".to_string(),
            },
        ]);
        state.tick_runtime(0.05);

        // Drive Emerald Vale quest purely via unified reactive signals:
        // 1) Talk to Elder Rowan -> advances stage to `clear_crypt` & fires OnQuestUpdated -> starts `crypt_reveal` cutscene!
        state.dispatch_live_mc_event(LogicEvent::NpcInteract {
            npc: "Elder Rowan".to_string(),
        });
        assert!(
            state.cutscene.is_active(),
            "OnQuestUpdated should start non-destructive crypt_reveal cutscene"
        );
        state.tick_runtime(0.5);

        // 2) Defeat 3 zombie_grunts & loot ancient_relic -> completes quest + triggers Level Up!
        for _ in 0..3 {
            state.dispatch_live_mc_event(LogicEvent::EntityDied {
                entity: "zombie_grunt".to_string(),
                killer: "player".to_string(),
            });
        }
        state.dispatch_live_mc_event(LogicEvent::ItemPickedUp {
            item: "ancient_relic".to_string(),
            count: 1,
        });

        let sess = state.rpg_session.as_ref().expect("rpg session active");
        assert_eq!(
            sess.quests.status("restless_crypt"),
            QuestStatus::Completed,
            "Emerald Vale quest must complete from data-driven signals"
        );
        assert!(
            sess.player.get("level") >= 2.0,
            "Reward XP should trigger Level Up (got level={})",
            sess.player.get("level")
        );

        // 3) Return to Editor Mode -> MUST restore authored Sequence bit-for-bit & queue RevertPieBlocks!
        let _ = state.take_commands();
        state.set_runtime_mode(StudioRuntimeMode::Editor);
        let cmds = state.take_commands();
        assert!(
            cmds.iter().any(|c| matches!(c, StudioCommand::RevertPieBlocks { edits } if !edits.is_empty())),
            "PIE exit must queue StudioCommand::RevertPieBlocks"
        );
        assert!(
            cmds.iter().any(|c| matches!(c, StudioCommand::DespawnPieEntities)),
            "PIE exit must queue native StudioCommand::DespawnPieEntities"
        );
        assert!(
            !cmds.iter().any(|c| matches!(c, StudioCommand::RunMcCommand(s) if s.contains("/kill"))),
            "PIE exit must NEVER emit noisy /kill @e chat commands: {cmds:?}"
        );
        assert!(state.rpg_session.is_none());
        assert!(!state.cutscene.is_active());
        assert!(state.runtime_actor_positions.is_empty());

        state.sync_extensions_to_sequence();
        let post_stop_json = serde_json::to_string(&state.sequence).expect("post-stop json");
        assert_eq!(
            pre_play_json, post_stop_json,
            "PIE Stop must restore the authored Sequence JSON bit-for-bit with zero junk keyframes"
        );
    }

    #[test]
    #[ignore]
    fn write_showcase_experience_files() {
        let dir = workspace_experiences_dir();
        std::fs::create_dir_all(&dir).expect("create examples/experiences");

        let specs = [
            ("mini_rpg.mcstudio.json", build_mini_rpg_experience()),
            ("narrative_cave.mcstudio.json", build_narrative_cave_experience()),
            ("subway_surfer_mc.mcstudio.json", build_subway_surfer_experience()),
        ];
        for (file, seq) in specs {
            let path = dir.join(file);
            seq.save_json(&path).expect("save showcase json");
        }
    }

    #[test]
    fn all_three_showcase_experience_files_deserialize_cleanly() {
        let dir = workspace_experiences_dir();
        let specs = [
            ("mini_rpg.mcstudio.json", PlayerControllerMode::VanillaMinecraft),
            ("narrative_cave.mcstudio.json", PlayerControllerMode::VanillaMinecraft),
            ("subway_surfer_mc.mcstudio.json", PlayerControllerMode::LaneRunner3D),
        ];
        for (file, expected_mode) in specs {
            let path = dir.join(file);
            assert!(
                path.is_file(),
                "expected showcase experience file at {}",
                path.display()
            );
            let seq = Sequence::load_json(&path)
                .unwrap_or_else(|e| panic!("failed loading {}: {e}", path.display()));
            assert_experience_valid(&seq, expected_mode);
        }
    }

    #[test]
    fn sidescroller_2d_and_vanilla_restrictions_are_authored_correctly() {
        let sc = build_sidescroller_2d_experience();
        assert!(sc.world_edits.len() > 2500);
        let sc_ov = EngineOverrides::load_from_extensions(&sc.extensions);
        assert_eq!(sc_ov.camera_mode, CameraOverrideMode::SideScroller2D);
        assert!(sc_ov.sidescroller_orthographic);
        assert!(sc_ov.villager_trading_blocked());
        assert!(sc_ov.vanilla_containers_blocked());
        assert!(sc_ov.vanilla_inventory_blocked());

        let rpg = build_emerald_vale_rpg_experience();
        let rpg_ov = EngineOverrides::load_from_extensions(&rpg.extensions);
        assert_eq!(rpg_ov.play_gamemode, PlayGamemode::Adventure);
        assert!(rpg_ov.villager_trading_blocked());
        assert!(rpg_ov.vanilla_containers_blocked());
        assert!(rpg_ov.vanilla_inventory_blocked());

        let nar = build_narrative_adventure_experience();
        let nar_ov = EngineOverrides::load_from_extensions(&nar.extensions);
        assert_eq!(nar_ov.play_gamemode, PlayGamemode::Adventure);
        assert!(nar_ov.villager_trading_blocked());
        assert!(nar_ov.vanilla_containers_blocked());
    }

    #[test]
    fn minecraft_dungeons_showcase_validates_cleanly() {
        let dungeons = build_minecraft_dungeons_experience();
        assert_experience_valid(&dungeons, PlayerControllerMode::IsometricArpg);
        assert_eq!(dungeons.name, "Minecraft Dungeons — Creeper Woods");
        assert_eq!(
            dungeons.extensions["experience_name"].as_str(),
            Some("Minecraft Dungeons — Creeper Woods")
        );
        assert!(
            (dungeons.extensions["time_of_day"].as_f64().unwrap() - 0.22).abs() < 1e-4
        );
        assert_eq!(
            dungeons.extensions["world_spawn"],
            serde_json::json!([0.5, 64.0, 6.0])
        );

        // World blocks generated from build_dungeons_world_blocks(IVec3::new(0, 64, 0))
        assert!(
            dungeons.world_edits.len() > 4000,
            "expected complete 4-zone Dungeons world (>4000 blocks), got {}",
            dungeons.world_edits.len()
        );
        assert!(dungeons
            .world_edits
            .iter()
            .any(|b| b.block_id == "minecraft:campfire"));
        assert!(dungeons
            .world_edits
            .iter()
            .any(|b| b.block_id == "minecraft:crying_obsidian"));

        // Hero & Hero's Camp NPCs
        let actor_names: Vec<&str> = dungeons.actors.iter().map(|a| a.name.as_str()).collect();
        assert!(actor_names.contains(&"Hero_Kai"));
        assert!(actor_names.contains(&"Camp Blacksmith"));
        assert!(actor_names.contains(&"Village Merchant"));
        assert!(actor_names.contains(&"Camp Elder"));

        // Isometric ARPG EngineOverrides + vanilla restrictions
        let ov = EngineOverrides::load_from_extensions(&dungeons.extensions);
        assert_eq!(ov.camera_mode, CameraOverrideMode::IsometricArpg);
        assert_eq!(ov.hud_mode, HudOverrideMode::CustomOnly);
        assert_eq!(ov.play_gamemode, PlayGamemode::Adventure);
        assert!((ov.iso_yaw_deg - (-135.0)).abs() < 1e-4);
        assert!((ov.iso_pitch_deg - 40.0).abs() < 1e-4);
        assert!((ov.iso_distance - 15.5).abs() < 1e-4);
        assert!((ov.iso_fov_deg - 36.0).abs() < 1e-4);
        assert!((ov.iso_lookahead - 1.6).abs() < 1e-4);
        assert!(!ov.allow_vanilla_inventory);
        assert!(!ov.allow_villager_trading);
        assert!(!ov.allow_vanilla_containers);
        assert!(!ov.allow_item_drop);
        assert!(!ov.allow_block_breaking);
        assert!(!ov.allow_block_placing);

        // Authorable DungeonsConfig extension roundtrip
        let dg_val = dungeons
            .extensions
            .get(DUNGEONS_EXTENSION_KEY)
            .expect("dungeons_config extension present");
        let cfg = DungeonsConfig::from_value(dg_val).expect("DungeonsConfig deserialize");
        assert_eq!(cfg, DungeonsConfig::default());

        // Dedicated 7-branch LogicGraph
        let graph =
            NodeGraph::from_value(&dungeons.extensions[LOGIC_EXTENSION_KEY]).expect("logic graph");
        assert!(graph.validate().is_empty(), "diagnostics: {:?}", graph.validate());
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::ShowTitleCard { title, .. } if title == "MINECRAFT DUNGEONS"
        )));
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::OnNpcInteract { npc } if npc == "Camp Blacksmith"
        )));
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::OnNpcInteract { npc } if npc == "Village Merchant"
        )));
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::OnNpcInteract { npc } if npc == "Camp Elder"
        )));
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::OnTriggerEnter { zone } if zone == "ambush_gate_1"
        )));
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::OnTriggerEnter { zone } if zone == "citadel_boss_arena"
        )));
        assert!(graph.nodes.iter().any(|n| matches!(
            &n.kind,
            NodeKind::OnEntityDied { entity_filter } if entity_filter == "boss_redstone_golem"
        )));

        // Interactive Camp & Gate WorldInteractions
        let npc_world =
            NpcWorldState::from_value(&dungeons.extensions[NPC_WORLD_EXTENSION_KEY]).unwrap();
        assert_eq!(npc_world.interactions.len(), 5);

        // Dedicated Hero's Camp DialogueTree (zero Eldergrove/Chloe leakage)
        let tree = DialogueTree::from_extension_value(
            &dungeons.extensions[DIALOGUE_TREE_EXTENSION_KEY],
        )
        .expect("dungeons dialogue tree");
        assert!(tree.passages.len() >= 3);
        let tree_json = serde_json::to_string(&tree).unwrap();
        assert!(tree_json.contains("Camp Elder"));
        assert!(tree_json.contains("Camp Blacksmith"));
        assert!(!tree_json.contains("Eldergrove"));
        assert!(!tree_json.contains("Chloe"));

        // Rhai script compiles cleanly + Sequence JSON roundtrips
        let mut rhai_rt = studio_scripting::ScriptRuntime::default();
        rhai_rt.source = dungeons.extensions["rhai_script"]
            .as_str()
            .expect("rhai_script")
            .to_string();
        rhai_rt
            .compile()
            .expect("Minecraft Dungeons Rhai script compiles cleanly");

        let json = serde_json::to_string(&dungeons).expect("serialize dungeons");
        let rt: Sequence = serde_json::from_str(&json).expect("roundtrip dungeons");
        assert_experience_valid(&rt, PlayerControllerMode::IsometricArpg);
    }

    #[test]
    fn minecraft_survivors_showcase_validates_cleanly() {
        let survivors = build_minecraft_survivors_experience();
        assert_experience_valid(&survivors, PlayerControllerMode::IsometricArpg);
        assert_eq!(survivors.name, "MCBOX Survivors — Overworld Horde");
        assert_eq!(
            survivors.extensions["experience_name"].as_str(),
            Some("MCBOX Survivors — Overworld Horde")
        );
        assert!(
            (survivors.extensions["time_of_day"].as_f64().unwrap() - 0.51).abs() < 1e-4
        );
        assert_eq!(
            survivors.extensions["world_spawn"],
            serde_json::json!([0.5, 65.0, 2.5])
        );
        assert!(!survivors.world_edits.is_empty());

        let ov = EngineOverrides::load_from_extensions(&survivors.extensions);
        assert_eq!(ov.camera_mode, CameraOverrideMode::IsometricArpg);
        assert_eq!(ov.hud_mode, HudOverrideMode::CustomOnly);
        assert!((ov.iso_yaw_deg - (-135.0)).abs() < 1e-4);
        assert!((ov.iso_pitch_deg - 30.0).abs() < 1e-4);
        assert!((ov.iso_distance - 8.6).abs() < 1e-4);
        assert!((ov.iso_fov_deg - 56.0).abs() < 1e-4);

        let world_mgr = WorldProjectManager::from_extension_value(
            &survivors.extensions[WorldProjectManager::EXTENSION_KEY],
        )
        .expect("world_projects extension");
        let wp = world_mgr.active_project().expect("active world project");
        assert_eq!(wp.id, "mcbox_survivors");
        assert_eq!(wp.folder_name, "mcbox_survivors");
        assert!(matches!(wp.template, WorldTemplate::Superflat { .. }));

        assert!(survivors.extensions.contains_key(SURVIVORS_EXTENSION_KEY));
        let cfg = SurvivorsConfig::load_from_extensions(&survivors.extensions);
        assert_eq!(cfg, SurvivorsConfig::default());
    }

    #[test]
    fn blocksims_showcase_validates_cleanly() {
        let sims = build_blocksims_experience();
        assert_experience_valid(&sims, PlayerControllerMode::IsometricArpg);
        assert_eq!(sims.name, "BlockSims — Suburban Life");
        assert_eq!(
            sims.extensions["experience_name"].as_str(),
            Some("BlockSims — Suburban Life")
        );
        assert!((sims.extensions["time_of_day"].as_f64().unwrap() - 0.16).abs() < 1e-4);
        assert!(!sims.world_edits.is_empty());

        let ov = EngineOverrides::load_from_extensions(&sims.extensions);
        assert_eq!(ov.camera_mode, CameraOverrideMode::IsometricArpg);
        assert_eq!(ov.hud_mode, HudOverrideMode::CustomOnly);

        let world_mgr = WorldProjectManager::from_extension_value(
            &sims.extensions[WorldProjectManager::EXTENSION_KEY],
        )
        .expect("world_projects extension");
        let wp = world_mgr.active_project().expect("active world project");
        assert_eq!(wp.id, "blocksims_suburban");
        assert_eq!(wp.folder_name, "blocksims_suburban");
        assert!(matches!(wp.template, WorldTemplate::Superflat { .. }));

        assert!(sims.extensions.contains_key(SIMS_EXTENSION_KEY));
        let cfg = SimsConfig::load_from_extensions(&sims.extensions);
        assert_eq!(cfg, SimsConfig::default());
    }

    #[test]
    fn strict_logic_and_dialogue_isolation_across_projects() {
        use crate::ui::StudioState;
        use studio_gameplay::UiThemePreset;

        let mut state = StudioState::default();

        // 1. Load Emerald Vale RPG
        state.sequence = build_emerald_vale_rpg_experience();
        state.sync_extensions_from_sequence();
        assert!(state.logic_graph.validate().is_empty());
        assert_eq!(state.ui_studio.theme, UiThemePreset::FantasyRpg);
        let rpg_graph_json = serde_json::to_string(&state.logic_graph).unwrap();
        assert!(
            rpg_graph_json.contains("Elder Rowan"),
            "Emerald Vale RPG should show its own RPG graph"
        );

        // 2. Switch to Emerald Kingdom 2D -> MUST show ONLY 2D platformer logic, empty dialogue & ArcadeNeon UI
        state.sequence = build_sidescroller_2d_experience();
        state.sync_extensions_from_sequence();
        assert_experience_valid(&state.sequence, PlayerControllerMode::SideScroller2D);
        assert!(state.logic_graph.validate().is_empty());
        assert_eq!(state.ui_studio.theme, UiThemePreset::ArcadeNeon);
        let sc_graph_json = serde_json::to_string(&state.logic_graph).unwrap();
        assert!(sc_graph_json.contains("WORLD 1-1"));
        assert!(sc_graph_json.contains("Retro CRT Filter Toggled"));
        assert!(sc_graph_json.contains("COURSE CLEAR!"));
        assert!(sc_graph_json.contains("goal_flagpole"));
        assert!(
            !sc_graph_json.contains("Eldergrove") && !sc_graph_json.contains("Elder Rowan"),
            "Zero Eldergrove/RPG nodes may leak into 2D Side-Scroller"
        );
        assert!(
            state.dialogue_tree.passages.is_empty(),
            "2D Side-Scroller must have a clean empty DialogueTree"
        );

        // 3. Switch to Minecraft Dungeons -> MUST show ONLY Dungeons logic, Camp dialogue & MinecraftDungeons UI
        state.sequence = build_minecraft_dungeons_experience();
        state.sync_extensions_from_sequence();
        assert!(state.logic_graph.validate().is_empty());
        assert_eq!(state.ui_studio.theme, UiThemePreset::MinecraftDungeons);
        let dg_graph_json = serde_json::to_string(&state.logic_graph).unwrap();
        assert!(dg_graph_json.contains("MINECRAFT DUNGEONS"));
        assert!(dg_graph_json.contains("ambush_gate_1"));
        assert!(dg_graph_json.contains("boss_redstone_golem"));
        assert!(
            !dg_graph_json.contains("Eldergrove")
                && !dg_graph_json.contains("Elder Rowan")
                && !dg_graph_json.contains("WORLD 1-1"),
            "Zero foreign showcase nodes may leak into Minecraft Dungeons"
        );
        let dg_tree_json = serde_json::to_string(&state.dialogue_tree).unwrap();
        assert!(dg_tree_json.contains("Camp Elder"));
        assert!(!dg_tree_json.contains("Eldergrove") && !dg_tree_json.contains("Chloe"));

        // 3b. Switch directly from Minecraft Dungeons -> Emerald Kingdom 2D -> ui_studio switches cleanly!
        state.sequence = build_sidescroller_2d_experience();
        state.sync_extensions_from_sequence();
        assert_eq!(state.ui_studio.theme, UiThemePreset::ArcadeNeon);

        // 3c. Verify Narrative Adventure carries FantasyRpg UI preset
        state.sequence = build_narrative_adventure_experience();
        state.sync_extensions_from_sequence();
        assert_eq!(state.ui_studio.theme, UiThemePreset::FantasyRpg);

        // 4. Verify all other showcases also carry authentic isolated LogicGraphs, DialogueTrees & UiStudio presets
        for (seq, expected_marker, expected_theme) in [
            (
                build_subway_surfer_experience(),
                "Outrun the Warden!",
                UiThemePreset::ArcadeNeon,
            ),
            (
                build_doomcraft_fps_experience(),
                "THE WARDEN AWAKENS!",
                UiThemePreset::ArcadeNeon,
            ),
            (
                build_riverfront_fishing_experience(),
                "Dockmaster",
                UiThemePreset::VanillaMinecraft,
            ),
            (
                build_animation_sandbox_experience(),
                "Animation Sandbox — Press Space or F5 to preview",
                UiThemePreset::VanillaMinecraft,
            ),
        ] {
            state.sequence = seq;
            state.sync_extensions_from_sequence();
            assert_eq!(
                state.ui_studio.theme, expected_theme,
                "{}: unexpected UiStudio theme preset",
                state.sequence.name
            );
            assert!(
                state.logic_graph.validate().is_empty(),
                "{}: invalid logic graph",
                state.sequence.name
            );
            let json = serde_json::to_string(&state.logic_graph).unwrap();
            assert!(
                json.contains(expected_marker),
                "{}: missing authentic logic marker '{expected_marker}'",
                state.sequence.name
            );
            assert!(
                !json.contains("Eldergrove") && !json.contains("Elder Rowan"),
                "{}: leaked Eldergrove/RPG logic nodes",
                state.sequence.name
            );
            assert!(
                state.dialogue_tree.passages.is_empty(),
                "{}: must have a clean empty DialogueTree",
                state.sequence.name
            );
        }

        // 5. Switch to a fresh blank user world -> ZERO logic nodes, ZERO dialogue passages & default Vanilla UI
        state.sequence = Sequence {
            name: "Blank User World".to_string(),
            fps: 60.0,
            duration: 6.0,
            current_time: 0.0,
            playing: false,
            looping: true,
            time_scale: 1.0,
            camera: CameraTrack::default(),
            actors: Vec::new(),
            trigger: NarrativeTrigger {
                name: "Blank_Zone".to_string(),
                center: Vec3::ZERO,
                size: Vec3::splat(2.0),
                dialogue: Vec::new(),
            },
            world_edits: Vec::new(),
            audio_tracks: AudioTrack::default_tracks(),
            audio_clips: Vec::new(),
            audio_overrides: BTreeMap::new(),
            extra_sequences: Vec::new(),
            extensions: BTreeMap::new(),
        };
        state.sync_extensions_from_sequence();
        assert_eq!(state.ui_studio, UiStudioDocument::default());
        assert_eq!(state.ui_studio.theme, UiThemePreset::VanillaMinecraft);
        assert!(
            state.logic_graph.nodes.is_empty(),
            "Blank User World must have 0 logic nodes, found {}",
            state.logic_graph.nodes.len()
        );
        assert!(
            state.dialogue_tree.passages.is_empty(),
            "Blank User World must have 0 dialogue passages"
        );
    }

    #[test]
    fn cave_fall_animation_experience_world_shots_and_isolation_validate() {
        use crate::ui::StudioState;
        use studio_gameplay::UiThemePreset;

        assert!((CAVE_FALL_BREAK_TIME_S - 6.2).abs() < 1e-6);

        let origin = IVec3::new(0, 64, 0);
        let world_blocks = build_cave_fall_world_blocks(origin);
        let block_map: std::collections::HashMap<IVec3, String> = world_blocks.into_iter().collect();

        // 1. Sealed dark cavern floor, walls, ceiling, 3x3 trapdoor, and unobstructed signpost spot
        assert!(block_map.contains_key(&IVec3::new(0, 28, 0)));
        assert!(block_map.contains_key(&IVec3::new(12, 45, 0)));
        assert!(block_map.contains_key(&IVec3::new(-12, 45, 0)));
        assert!(block_map.contains_key(&IVec3::new(0, 45, 12)));
        assert!(block_map.contains_key(&IVec3::new(0, 45, -12)));
        // Hollow interior carved explicitly as air for Superflat compatibility
        assert_eq!(
            block_map.get(&IVec3::new(0, 48, 0)).map(String::as_str),
            Some("minecraft:air")
        );
        // 3x3 breakable trapdoor at y = 63 with air directly below at y = 62
        for dx in -1..=1 {
            for dz in -1..=1 {
                assert_eq!(
                    block_map.get(&IVec3::new(dx, 63, dz)).map(String::as_str),
                    Some("minecraft:cracked_stone_bricks")
                );
                assert_eq!(
                    block_map.get(&IVec3::new(dx, 62, dz)).map(String::as_str),
                    Some("minecraft:air")
                );
            }
        }
        // Signpost spot at (0, 64, 3) MUST NOT have a vanilla block
        assert!(
            !block_map.contains_key(&IVec3::new(0, 64, 3)),
            "(0, 64, 3) must remain empty for the 3D carved sad-face wooden signpost"
        );
        assert!(block_map.values().any(|b| b == "minecraft:spruce_log"));
        assert!(block_map.values().any(|b| b == "minecraft:pointed_dripstone"));
        assert!(block_map.values().any(|b| b == "minecraft:oak_fence"));

        // 2. Sequence metadata, Steve 4-shot animation, and crisp 4-shot camera cuts
        let seq = build_cave_fall_animation_experience();
        assert_experience_valid(&seq, PlayerControllerMode::VanillaMinecraft);
        assert_eq!(seq.name, "The Sign in the Dark");
        assert!((seq.duration - 14.0).abs() < 1e-4);
        assert!((seq.fps - 60.0).abs() < 1e-4);
        assert_eq!(seq.actors.len(), 1);
        let steve = &seq.actors[0];
        assert_eq!(steve.name, "Steve");
        assert_eq!(steve.skin_name, "steve");

        // Shot 1 walk progression -> Shot 2 settled -> Shot 3 break drop -> Shot 4 slow-mo fall
        let p0 = steve.root_position.sample(0.0, Vec3::ZERO);
        let p28 = steve.root_position.sample(2.8, Vec3::ZERO);
        let p45 = steve.root_position.sample(4.5, Vec3::ZERO);
        let p68 = steve.root_position.sample(6.8, Vec3::ZERO);
        let p14 = steve.root_position.sample(14.0, Vec3::ZERO);
        assert!((p0.z - (-5.2)).abs() < 0.05);
        assert!((p28.z - 0.35).abs() < 0.05);
        assert!((p45.y - 64.0).abs() < 0.05);
        assert!((p68.y - 55.5).abs() < 0.1);
        assert!((p14.y - 40.8).abs() < 0.1);

        // Shot 3 shock look down & Shot 4 arched torso + reaching arms
        let head_shock = steve.bone_rotation_at(BoneId::Head, 6.0);
        assert!(head_shock.x > 30.0, "expected head looking down at 6.0s: {head_shock:?}");
        let body_fall = steve.bone_rotation_at(BoneId::Body, 9.0);
        assert!(body_fall.x < -20.0, "expected torso arched back in Shot 4: {body_fall:?}");
        let r_arm_fall = steve.bone_rotation_at(BoneId::RightArm, 9.0);
        assert!(r_arm_fall.x < -120.0, "expected arm reaching skyward in Shot 4: {r_arm_fall:?}");

        // Crisp 4-shot camera cuts at 3.0s, 5.4s, 6.8s
        let c_shot1 = seq.camera.sample(0.0);
        let c_shot2_start = seq.camera.sample(3.0);
        let c_shot2_end = seq.camera.sample(5.38);
        let c_shot3 = seq.camera.sample(5.4);
        let c_shot4_start = seq.camera.sample(6.8);
        let c_shot4_end = seq.camera.sample(14.0);
        assert!((c_shot1.position - Vec3::new(4.2, 65.8, -7.2)).length() < 0.05);
        assert!((c_shot2_start.target - Vec3::new(0.5, 65.45, 3.25)).length() < 0.05);
        assert!((c_shot2_end.fov_degrees - 36.0).abs() < 0.2);
        assert!((c_shot3.position - Vec3::new(2.7, 64.9, 2.5)).length() < 0.05);
        assert!((c_shot4_start.position - Vec3::new(4.8, 56.8, -6.0)).length() < 0.05);
        assert!((c_shot4_end.position - Vec3::new(-4.2, 42.6, -6.2)).length() < 0.05);

        // SequencerDoc carries all 4 named cameras and 4 cuts
        let seq_doc = SequencerDoc::from_extensions(&seq.extensions);
        assert_eq!(seq_doc.cameras.len(), 4);
        assert_eq!(seq_doc.cuts.len(), 4);

        // Cinematics lighting, volumetric spotlight, dust emitter, Cinema35mm & 2.39:1 letterbox
        let cin: CinematicsState =
            serde_json::from_value(seq.extensions["cinematics"].clone()).unwrap();
        assert_eq!(cin.postfx.preset, PostFxPreset::Cinema35mm);
        assert_eq!(cin.lens.aspect_guide, AspectRatioGuide::Anamorphic239);
        assert!((cin.postfx.letterbox_aspect - 2.39).abs() < 0.05);
        let spot = cin
            .lighting
            .lights
            .iter()
            .find(|l| l.name == "Cave Hole Spotlight")
            .expect("Cave Hole Spotlight must exist");
        assert!(spot.volumetric_cone);
        assert!((spot.intensity - 3.6).abs() < 0.05);
        assert!((spot.range - 42.0).abs() < 0.1);
        assert!(cin
            .lighting
            .emitters
            .iter()
            .any(|e| e.kind == ParticleKind::Dust));
        assert!((seq.extensions["time_of_day"].as_f64().unwrap() - 0.25).abs() < 1e-4);

        // Strict project isolation when switching from RPG -> The Sign in the Dark
        let mut state = StudioState::default();
        state.sequence = build_emerald_vale_rpg_experience();
        state.sync_extensions_from_sequence();
        state.sequence = seq;
        state.sync_extensions_from_sequence();
        assert!(state.logic_graph.nodes.is_empty());
        assert!(state.dialogue_tree.passages.is_empty());
        assert_eq!(state.ui_studio.theme, UiThemePreset::VanillaMinecraft);
    }
}
