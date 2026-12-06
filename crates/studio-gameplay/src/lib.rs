//! Horizon-native Studio Overrides, Custom UI/HUD, Minecraft 26.3 Rules, Controller Modes,
//! Narrative NPCs, and Declarative Behaviors (zero duplicate Minecraft engine clones).
//!
//! - [`overrides`]: Horizon-native [`EngineOverrides`] (15 individual vanilla HUD layer toggles,
//!   camera override mode, world simulation mode, Cinema 4D FX & Live Logic toggles).
//! - [`rules`]: schema-driven [`GameRules`] + Survival/Creative/Adventure presets +
//!   [`GameRules::to_horizon_commands`] translating rules to real Minecraft 26.3 commands.
//! - [`menu_hud`]: modular Main Menu, custom Studio HUD overlays (Objective Tracker & Arcade
//!   Score/Coins/Speed), cinematic title cards, NarrativeCraft speech bubbles, and prompts.
//! - [`controller_modes`]: pure camera & WASD remapping math for `VanillaMinecraft`,
//!   `TopDownRpg`, `SideScroller2D`, `LaneRunner3D`, `ClassicDoomFps`, and `LockedCinematic`.
//! - [`npc_ai`]: autonomous NPC waypoint/follow/lead behaviors & world interaction triggers.
//! - [`surfer`]: **Minecraft Surfer** deterministic infinite 3-lane runner engine, permanent
//!   Start Plaza, chunk-gated dynamic Horizon track streaming, cinematic intro cutscene,
//!   Warden chaser AI, and custom arcade `egui` overlays.
//! - [`doom_fps`]: **DOOMCRAFT: Deep Dark** authentic Classic DOOM FPS engine over real
//!   Horizon Minecraft 26.3 E1M1 ("Sculk Hangar") worlds & mobs, 4 weapons, and `egui` overlays.
//! - [`behavior`]: [`GameEvent`] bus and JSON-declarative [`BehaviorRegistry`] emitting
//!   Horizon-native commands, mob spawns, gamerules, and Rhai hooks.
//! - [`panels`]: reusable `egui 0.38` panels ([`engine_overrides_panel`], [`rules_panel`],
//!   [`behaviors_panel`], [`ui_menu_editor_panel`]).

pub mod behavior;
pub mod controller_modes;
pub mod doom_fps;
pub mod menu_hud;
pub mod npc_ai;
pub mod overrides;
pub mod panels;
pub mod rules;
pub mod surfer;

pub use behavior::{
    BehaviorAction, BehaviorContext, BehaviorDef, BehaviorRegistry, Condition,
    EXTENSION_KEY as BEHAVIORS_EXTENSION_KEY, GameEvent, GameEventKind,
};
pub use controller_modes::{
    CollectibleItem, LaneRunnerConfig, ModeCameraOverride, PlayerControllerMode, RemappedMoveInput,
    compute_mode_camera_override, remap_wasd_for_mode,
};
pub use doom_fps::{
    DoomEndAction, DoomEnemy, DoomEnemyKind, DoomEvents, DoomFpsConfig, DoomFpsEngine, DoomInput,
    DoomMenuAction, DoomPhase, DoomPickup, DoomPickupKind, DoomProjectile, DoomProjectileKind,
    DoomWeaponKind, build_doom_e1m1_blocks, draw_doom_end_overlay,
    draw_doom_hud_and_weapon_overlay, draw_doom_menu_overlay, paint_doom_hud_and_weapon,
};
pub use menu_hud::{
    EXTENSION_KEY as UI_CONFIG_EXTENSION_KEY, ExperienceUiConfig, HudLayoutConfig, MainMenuConfig,
    MenuButtonAction, MenuButtonDef, MenuStyle, SpeechBubbleState, TitleCardState,
    draw_custom_hud_overlay, draw_interaction_prompt, draw_main_menu_overlay,
    draw_title_card_overlay, draw_world_speech_bubble,
};
pub use npc_ai::{
    DEFAULT_INTERACTION_COLOR_RGB, EXTENSION_KEY as NPC_WORLD_EXTENSION_KEY, InteractionKind,
    NpcAgentState, NpcBehaviorKind, NpcWorldState, WorldInteraction,
};
pub use overrides::{
    CameraOverrideMode, EXTENSION_KEY as ENGINE_OVERRIDES_EXTENSION_KEY, EngineOverrides,
    HORIZON_VANILLA_HUD_LAYERS, HudOverrideMode, WorldSimMode, engine_overrides_panel,
};
pub use panels::{
    BehaviorsPanelState, behaviors_panel, rules_panel, ui_menu_editor_panel,
};
pub use rules::{
    EXTENSION_KEY as RULES_EXTENSION_KEY, GameModePreset, GameRules, RULE_GROUPS, RuleField,
    RuleFieldKind, RuleValue,
};
pub use surfer::{
    DYNAMIC_START_Z, SurferBustedAction, SurferCoin, SurferConfig, SurferEngine, SurferEvents,
    SurferInput, SurferMenuAction, SurferObstacle, SurferObstacleKind, SurferPhase,
    SurferTrackDelta, draw_surfer_busted_overlay, draw_surfer_hud_overlay,
    draw_surfer_menu_overlay,
};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use std::collections::BTreeMap;

    #[test]
    fn overrides_default_vanilla_selective_layers_and_extensions_roundtrip() {
        let mut ov = EngineOverrides::default();
        assert_eq!(ov, EngineOverrides::vanilla_1to1());
        assert!(ov.is_pure_vanilla());
        assert_eq!(ov.custom_override_count(), 0);
        assert_eq!(HORIZON_VANILLA_HUD_LAYERS.len(), 15);
        assert!(!ov.should_hide_vanilla_layer("minecraft:hotbar"));
        assert!(ov.should_draw_custom_hud());

        // Selective cancellation of individual Horizon gui_layers
        ov.hud_mode = HudOverrideMode::SelectiveLayers;
        ov.set_layer_hidden("minecraft:crosshair", true);
        ov.set_layer_hidden("minecraft:crosshair", true); // deduped
        ov.set_layer_hidden("minecraft:chat", true);
        assert_eq!(ov.hidden_vanilla_layers.len(), 2);
        assert!(ov.should_hide_vanilla_layer("minecraft:crosshair"));
        assert!(ov.should_hide_vanilla_layer("minecraft:chat"));
        assert!(!ov.should_hide_vanilla_layer("minecraft:hotbar"));

        // CustomOnly hides every vanilla layer while keeping custom HUD active
        ov.hud_mode = HudOverrideMode::CustomOnly;
        assert!(ov.should_hide_vanilla_layer("minecraft:hotbar"));
        assert!(ov.should_draw_custom_hud());

        // HiddenForCutscene hides both vanilla and custom HUD
        ov.hud_mode = HudOverrideMode::HiddenForCutscene;
        assert!(ov.should_hide_vanilla_layer("minecraft:hotbar"));
        assert!(!ov.should_draw_custom_hud());

        ov.camera_mode = CameraOverrideMode::DirectorCinematic;
        ov.world_simulation = WorldSimMode::FrozenEditor;
        ov.cinematics_fx = true;
        ov.logic_and_scripts = true;
        assert!(!ov.is_pure_vanilla());
        assert_eq!(ov.custom_override_count(), 5);

        let mut ext = BTreeMap::new();
        ov.save_to_extensions(&mut ext);
        let loaded = EngineOverrides::load_from_extensions(&ext);
        assert_eq!(loaded, ov);
    }

    #[test]
    fn rules_schema_presets_and_horizon_commands() {
        let mut rules = GameRules::default();
        assert_eq!(rules, GameRules::survival());

        for field in GameRules::fields() {
            let v = rules
                .get(field.key)
                .unwrap_or_else(|| panic!("missing get() for {}", field.key));
            rules
                .set(field.key, v)
                .unwrap_or_else(|e| panic!("set() failed for {}: {e}", field.key));
        }

        rules.set("gravity", RuleValue::Float(999.0)).unwrap();
        assert_eq!(rules.gravity, 80.0);
        assert!(rules.set("gravity", RuleValue::Bool(true)).is_err());
        assert!(rules.set("nonexistent", RuleValue::Bool(false)).is_err());

        let survival_cmds = GameRules::survival().to_horizon_commands();
        assert!(survival_cmds.iter().any(|c| c == "/gamemode survival @p"));
        assert!(survival_cmds.iter().any(|c| c == "/difficulty normal"));
        assert!(survival_cmds.iter().any(|c| c == "/gamerule keep_inventory false"));
        assert!(survival_cmds.iter().any(|c| c == "/gamerule advance_time true"));
        assert!(
            survival_cmds
                .iter()
                .any(|c| c.starts_with("/attribute @p minecraft:max_health base set 20.00"))
        );

        let creative_cmds = GameRules::creative().to_horizon_commands();
        assert!(creative_cmds.iter().any(|c| c == "/gamemode creative @p"));
        assert!(creative_cmds.iter().any(|c| c == "/gamerule keep_inventory true"));
        assert!(creative_cmds.iter().any(|c| c == "/gamerule fall_damage false"));

        let adventure_cmds = GameRules::adventure().to_horizon_commands();
        assert!(adventure_cmds.iter().any(|c| c == "/gamemode adventure @p"));

        let val = rules.to_value();
        let back = GameRules::from_value(&val).unwrap();
        assert_eq!(back, rules);
    }

    #[test]
    fn controller_modes_camera_override_and_wasd_remapping() {
        let lane_cfg = LaneRunnerConfig::default();
        let ppos = Vec3::new(2.0, 64.0, 10.0);

        assert_eq!(
            PlayerControllerMode::from_name("Subway_Surfers"),
            Some(PlayerControllerMode::LaneRunner3D)
        );
        assert_eq!(
            PlayerControllerMode::from_name("top-down"),
            Some(PlayerControllerMode::TopDownRpg)
        );

        // Camera overrides
        assert!(compute_mode_camera_override(
            PlayerControllerMode::VanillaMinecraft,
            ppos,
            0.0,
            &lane_cfg
        )
        .is_none());
        assert!(compute_mode_camera_override(
            PlayerControllerMode::LockedCinematic,
            ppos,
            0.0,
            &lane_cfg
        )
        .is_none());

        let rpg_cam = compute_mode_camera_override(
            PlayerControllerMode::TopDownRpg,
            ppos,
            0.0,
            &lane_cfg,
        )
        .unwrap();
        assert!(rpg_cam.position.y > ppos.y + 10.0);
        assert!(rpg_cam.pitch_deg > 30.0);
        assert!(rpg_cam.hide_first_person_hand);

        let side_cam = compute_mode_camera_override(
            PlayerControllerMode::SideScroller2D,
            ppos,
            0.0,
            &lane_cfg,
        )
        .unwrap();
        assert!(side_cam.position.z > ppos.z + 8.0);

        let lane_cam = compute_mode_camera_override(
            PlayerControllerMode::LaneRunner3D,
            ppos,
            0.0,
            &lane_cfg,
        )
        .unwrap();
        assert!(lane_cam.position.z < ppos.z);
        assert!(lane_cam.target.z > ppos.z);

        // WASD remapping
        let vanilla = remap_wasd_for_mode(
            PlayerControllerMode::VanillaMinecraft,
            1.0,
            -0.5,
            true,
            true,
            false,
            45.0,
        );
        assert_eq!(vanilla.forward, 1.0);
        assert_eq!(vanilla.strafe, -0.5);
        assert!(vanilla.jump && vanilla.sprint);

        // TopDownRpg facing -Z (yaw=180): W (raw_forward=+1 -> desired world -Z) maps to local forward +1
        let rpg_move = remap_wasd_for_mode(
            PlayerControllerMode::TopDownRpg,
            1.0,
            0.0,
            false,
            false,
            false,
            180.0,
        );
        assert!((rpg_move.forward - 1.0).abs() < 1e-4);
        assert!(rpg_move.strafe.abs() < 1e-4);

        // SideScroller2D ignores W/S forward input when strafe == 0
        let side_idle = remap_wasd_for_mode(
            PlayerControllerMode::SideScroller2D,
            1.0,
            0.0,
            true,
            false,
            false,
            -90.0,
        );
        assert!(side_idle.forward.abs() < 1e-4);
        assert!(side_idle.strafe.abs() < 1e-4);
        assert!(side_idle.jump);

        // LaneRunner3D auto-runs forward along +Z (yaw=0 => forward=+1, sprint=true)
        let runner = remap_wasd_for_mode(
            PlayerControllerMode::LaneRunner3D,
            0.0,
            0.0,
            false,
            false,
            true,
            0.0,
        );
        assert!((runner.forward - 1.0).abs() < 1e-4);
        assert!(runner.sprint && runner.sneak);

        // LockedCinematic zeroes all movement
        let locked = remap_wasd_for_mode(
            PlayerControllerMode::LockedCinematic,
            1.0,
            1.0,
            true,
            true,
            true,
            0.0,
        );
        assert_eq!(locked, RemappedMoveInput::default());

        // Collectible pickup
        let mut coin = CollectibleItem {
            id: 7,
            pos: Vec3::new(0.0, 64.0, 5.0),
            item_id: "minecraft:gold_nugget".into(),
            points: 50,
            collected: false,
        };
        assert!(!coin.try_collect(Vec3::new(0.0, 64.0, 0.0), 1.0));
        assert!(coin.try_collect(Vec3::new(0.2, 64.0, 5.1), 1.0));
        assert!(!coin.try_collect(Vec3::new(0.2, 64.0, 5.1), 1.0));
    }

    #[test]
    fn menu_hud_speech_bubble_title_card_and_config_roundtrip() {
        let mut cfg = ExperienceUiConfig::default();
        cfg.main_menu.enabled = true;
        cfg.hud.show_score_counter = true;
        cfg.hud.objective_text = "Explore the Horizon world".into();
        cfg.hud.score_value = 1250;
        cfg.hud.coins_value = 14;
        cfg.hud.speed_value = 11.5;

        let val = cfg.to_value();
        let back = ExperienceUiConfig::from_value(&val).unwrap();
        assert_eq!(back, cfg);

        let mut card = TitleCardState::show("Chapter 1", "Horizon Native", 2.0);
        assert!(card.is_active());
        card.step(1.0);
        assert!((card.remaining - 1.0).abs() < 1e-4);
        card.step(2.0);
        assert!(!card.is_active());

        let mut bubble = SpeechBubbleState::new("Chloe", "Hello world!", Vec3::Y * 2.0, 1.5);
        assert!(bubble.step(0.1));
        assert!(!bubble.visible_text().is_empty());
        assert!(!bubble.is_fully_revealed());
        bubble.skip_reveal();
        assert!(bubble.is_fully_revealed());
        assert_eq!(bubble.visible_text(), "Hello world!");
        bubble.step(2.0);
        assert!(bubble.is_expired());
    }

    #[test]
    fn npc_ai_waypoints_lead_and_interactions() {
        let mut world = NpcWorldState {
            agents: vec![NpcAgentState::new(
                "Chloe",
                Vec3::new(0.0, 64.0, 0.0),
                NpcBehaviorKind::LeadPlayerTo {
                    points: vec![Vec3::new(0.0, 64.0, 5.0)],
                    wait_dist: 6.0,
                    speed: 4.0,
                },
            )],
            interactions: vec![
                WorldInteraction {
                    id: "talk_chloe".into(),
                    label: "[E] Talk to Chloe".into(),
                    kind: InteractionKind::NpcTalk {
                        npc_name: "Chloe".into(),
                    },
                    position: Vec3::new(0.0, 64.0, 1.0),
                    radius: 3.0,
                    event_name: "talk_chloe".into(),
                    one_shot: false,
                    triggered: false,
                    ..WorldInteraction::default()
                },
                WorldInteraction {
                    id: "enter_courtyard".into(),
                    label: "Courtyard".into(),
                    kind: InteractionKind::ZoneTrigger,
                    position: Vec3::new(0.0, 64.0, 0.5),
                    radius: 2.5,
                    event_name: "courtyard_entered".into(),
                    one_shot: true,
                    triggered: false,
                    ..WorldInteraction::default()
                },
            ],
        };

        let flat_ground = |_x: f32, _y: f32, _z: f32| 64.0;
        world.step_all(0.25, Vec3::new(0.0, 64.0, 0.5), &flat_ground);
        assert!(world.agents[0].pos.z > 0.5);
        assert!(world.agents[0].moving);

        let nearest = world.nearest_prompt_interaction(Vec3::new(0.0, 64.0, 0.5));
        assert_eq!(nearest.unwrap().1.id, "talk_chloe");

        let fired = world.poll_zone_triggers(Vec3::new(0.0, 64.0, 0.5));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].event_name, "courtyard_entered");
        // One-shot zone does not refire until reset
        assert!(world.poll_zone_triggers(Vec3::new(0.0, 64.0, 0.5)).is_empty());
        world.reset_triggers();
        assert_eq!(world.poll_zone_triggers(Vec3::new(0.0, 64.0, 0.5)).len(), 1);

        let val = world.to_value();
        let back = NpcWorldState::from_value(&val).unwrap();
        assert_eq!(back, world);
    }

    #[test]
    fn behavior_registry_dispatches_horizon_actions_and_roundtrips() {
        let reg = BehaviorRegistry::default_behaviors();
        let rules = GameRules::survival();
        let ctx = BehaviorContext {
            rules: Some(&rules),
            player_health: Some(18.0),
            flags: BTreeMap::new(),
        };

        let actions = reg.dispatch(
            &GameEvent::EnterZone {
                zone: "arena".into(),
            },
            &ctx,
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            BehaviorAction::RunMcCommand { command } if command == "/time set midnight"
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            BehaviorAction::SummonMob { kind, .. } if kind == "minecraft:skeleton"
        )));
        assert!(actions.iter().any(|a| matches!(
            a,
            BehaviorAction::SetGamerule { rule, value } if rule == "advance_time" && value == "false"
        )));

        let val = reg.to_value();
        let back = BehaviorRegistry::from_value(&val).unwrap();
        assert_eq!(back, reg);
    }

    #[test]
    fn all_egui_panels_and_overlays_render_without_panicking() {
        let ctx = egui::Context::default();
        let mut overrides = EngineOverrides {
            hud_mode: HudOverrideMode::SelectiveLayers,
            ..EngineOverrides::default()
        };
        overrides.set_layer_hidden("minecraft:crosshair", true);

        let mut rules = GameRules::default();
        let mut behaviors = BehaviorRegistry::default_behaviors();
        let mut beh_state = BehaviorsPanelState::default();
        let mut ui_cfg = ExperienceUiConfig::default();
        ui_cfg.hud.objective_text = "Reach the beacon".into();
        ui_cfg.hud.show_score_counter = true;
        ui_cfg.hud.speed_value = 12.0;
        let mut npcs = NpcWorldState::default();
        let mut preview_menu = false;
        let card = TitleCardState::show("Act I", "Horizon Native", 3.0);
        let mut bubble = SpeechBubbleState::new("Chloe", "Welcome to Horizon!", Vec3::ZERO, 3.0);
        bubble.skip_reveal();

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(420.0, 800.0));
                let _ = engine_overrides_panel(ui, &mut overrides);
                let _ = rules_panel(ui, &mut rules);
                let _ = behaviors_panel(ui, &mut behaviors, &mut beh_state);
                let _ = ui_menu_editor_panel(ui, &mut ui_cfg, &mut npcs, &mut preview_menu);

                let viewport = egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(640.0, 360.0),
                );
                draw_custom_hud_overlay(ui.painter(), viewport, &ui_cfg.hud);
                let _ = draw_main_menu_overlay(ui, viewport, &ui_cfg.main_menu);
                draw_title_card_overlay(ui, viewport, &card);
                draw_world_speech_bubble(ui, viewport, &bubble, Some(egui::pos2(320.0, 180.0)));
                draw_interaction_prompt(ui, viewport, "[E] Talk to Chloe");
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn world_interaction_command_trigger_rhai_color_and_legacy_serde_compat() {
        // 1. Legacy JSON without mc_command / rhai_snippet / color_rgb deserializes cleanly
        let legacy_json = serde_json::json!({
            "agents": [],
            "interactions": [{
                "id": "legacy_talk",
                "label": "[E] Talk",
                "kind": { "type": "NpcTalk", "npc_name": "Chloe" },
                "position": [1.0, 64.0, 2.0],
                "radius": 3.5,
                "event_name": "talk_chloe",
                "one_shot": false,
                "triggered": false
            }]
        });
        let loaded = NpcWorldState::from_value(&legacy_json).expect("legacy JSON should load");
        assert_eq!(loaded.interactions.len(), 1);
        let legacy = &loaded.interactions[0];
        assert!(legacy.mc_command.is_empty());
        assert!(legacy.rhai_snippet.is_empty());
        assert_eq!(legacy.color_rgb, DEFAULT_INTERACTION_COLOR_RGB);
        assert!(!legacy.has_mc_command());
        assert!(!legacy.has_rhai_snippet());

        // 2. CommandTrigger prompt mode vs auto_trigger mode + roundtrip
        let mut world = NpcWorldState {
            agents: Vec::new(),
            interactions: vec![
                WorldInteraction {
                    id: "lantern_cmd".into(),
                    label: "[E] Summon Lantern".into(),
                    kind: InteractionKind::CommandTrigger {
                        auto_trigger: false,
                    },
                    position: Vec3::new(0.0, 64.0, 1.0),
                    radius: 3.0,
                    event_name: "lantern_cmd".into(),
                    one_shot: false,
                    triggered: false,
                    mc_command: "/give @p minecraft:lantern 1".into(),
                    rhai_snippet: "log(\"Gave lantern\");".into(),
                    color_rgb: [255, 196, 48],
                },
                WorldInteraction {
                    id: "midnight_zone".into(),
                    label: "Midnight Gate".into(),
                    kind: InteractionKind::CommandTrigger { auto_trigger: true },
                    position: Vec3::new(0.0, 64.0, 0.5),
                    radius: 2.5,
                    event_name: "enter_midnight".into(),
                    one_shot: true,
                    triggered: false,
                    mc_command: "/time set midnight".into(),
                    rhai_snippet: String::new(),
                    color_rgb: [120, 96, 255],
                },
            ],
        };

        assert!(world.interactions[0].has_mc_command());
        assert!(world.interactions[0].has_rhai_snippet());
        assert_eq!(world.interactions[0].kind.label(), "Command Trigger");

        // Prompt lookup returns the manual [E] CommandTrigger and skips the auto_trigger one
        let nearest = world.nearest_prompt_interaction(Vec3::new(0.0, 64.0, 0.6));
        assert_eq!(nearest.unwrap().1.id, "lantern_cmd");

        // Zone polling fires the auto_trigger CommandTrigger and consumes one_shot
        let fired = world.poll_zone_triggers(Vec3::new(0.0, 64.0, 0.6));
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].id, "midnight_zone");
        assert_eq!(fired[0].mc_command, "/time set midnight");
        assert!(world.poll_zone_triggers(Vec3::new(0.0, 64.0, 0.6)).is_empty());

        let val = world.to_value();
        let back = NpcWorldState::from_value(&val).expect("roundtrip NpcWorldState");
        assert_eq!(back, world);
    }

    #[test]
    fn surfer_initial_track_and_solvability_guarantee_across_200_segments() {
        use glam::IVec3;

        let origin = IVec3::new(10, 64, 20);
        let mut engine = SurferEngine::new(origin, 42);
        assert_eq!(engine.phase, SurferPhase::TitleMenu);
        assert!((engine.player_y - 65.0).abs() < 1e-4);
        assert!((engine.player_z - 24.0).abs() < 1e-4);
        assert!((engine.player_yaw() - 165.0).abs() < 1e-4);
        assert!((engine.warden_pos.z - (origin.z as f32 - 5.5)).abs() < 1e-4);

        let initial = engine.prepare_initial_track();
        assert!(!initial.place_blocks.is_empty());
        assert!(initial.clear_blocks.is_empty());
        assert_eq!(engine.oldest_active_segment, 0);
        assert_eq!(engine.next_segment_idx, 7);
        assert!(engine.coins.len() >= 5, "starter coins must be placed");

        // Verify permanent Start Plaza spans z = origin.z - 10 .. origin.z + DYNAMIC_START_Z
        let plaza = engine.build_start_plaza_blocks();
        assert_eq!(plaza, engine.ensure_start_plaza_blocks());
        assert!(plaza.iter().all(|(p, _)| p.z >= origin.z - 10 && p.z < origin.z + DYNAMIC_START_Z));
        assert!(plaza.iter().any(|(p, b)| p.z == origin.z + 12 && b == "minecraft:sea_lantern"));
        assert!(plaza.iter().any(|(p, b)| p.z == origin.z + 24 && b == "minecraft:sea_lantern"));
        assert!(plaza.iter().any(|(_, b)| b == "minecraft:bedrock"));
        assert!(plaza.iter().any(|(_, b)| b == "minecraft:stone_bricks"));

        // Verify authentic Horizon blocks are present in generated track
        let has_block = |needle: &str| initial.place_blocks.iter().any(|(_, b)| b == needle);
        assert!(has_block("minecraft:deepslate_bricks"));
        assert!(has_block("minecraft:gravel"));
        assert!(has_block("minecraft:polished_deepslate"));
        assert!(has_block("minecraft:rail[shape=north_south]"));
        assert!(has_block("minecraft:sea_lantern"));
        assert!(has_block("minecraft:iron_bars"));
        assert!(has_block("minecraft:oak_stairs[facing=south]"));

        // Verify solvability across 200+ dynamic segments across 4 distinct seeds!
        for seed in [0u64, 42, 1337, 0xCAFE_BABE] {
            let mut e = SurferEngine::new(IVec3::new(0, 64, 0), seed);
            let _ = e.prepare_initial_track();
            e.start_run();
            e.skip_intro_to_running();

            for seg in 0..200 {
                // Teleport safely along sky to trigger generation of each segment without dying
                e.player_y = 75.0;
                e.player_z = (DYNAMIC_START_Z + seg * e.config.segment_length) as f32;
                let _ = e.step(0.016, SurferInput::default());

                let seg_z_start = (DYNAMIC_START_Z + seg * e.config.segment_length) as f32;
                let seg_z_end = (DYNAMIC_START_Z + (seg + 1) * e.config.segment_length) as f32;
                let mut solid_non_ramp_trains = 0;
                for lane in [-1i8, 0, 1] {
                    let has_solid_train = e.obstacles.iter().any(|o| {
                        o.lane == lane
                            && o.z_start >= seg_z_start
                            && o.z_start < seg_z_end
                            && matches!(
                                o.kind,
                                SurferObstacleKind::TrainCar {
                                    has_ramp: false,
                                    ..
                                }
                            )
                    });
                    if has_solid_train {
                        solid_non_ramp_trains += 1;
                    }
                }
                assert!(
                    solid_non_ramp_trains < 3,
                    "seed {seed} segment {seg} spawned impossible 3-wall train deadlock"
                );
            }
        }
    }

    #[test]
    fn surfer_infinite_streaming_cleanup_chunk_gating_and_restart_never_clears_plaza() {
        use glam::IVec3;

        let mut engine = SurferEngine::new(IVec3::new(0, 64, 0), 77);
        let _ = engine.prepare_initial_track();
        engine.start_run();
        engine.skip_intro_to_running();

        let mut total_placed = 0usize;
        let mut total_cleared = 0usize;

        // Fly safely high while streaming forward across ~12+ segments
        for _ in 0..300 {
            engine.player_y = 74.0;
            let (delta, _) = engine.step(0.05, SurferInput::default());
            // Behind-player cleanup MUST NEVER touch permanent Start Plaza (z < DYNAMIC_START_Z)
            assert!(
                delta.clear_blocks.iter().all(|(p, _)| p.z >= DYNAMIC_START_Z),
                "behind-player cleanup touched permanent Start Plaza!"
            );
            total_placed += delta.place_blocks.len();
            total_cleared += delta.clear_blocks.len();
        }

        assert!(total_placed > 0, "lookahead should generate new segments");
        assert!(total_cleared > 0, "behind-player cleanup should emit air clears");
        assert!(engine.next_segment_idx > 14);
        assert!(engine.oldest_active_segment > 4);

        // Restart run must ONLY clear dynamic segments (z >= DYNAMIC_START_Z), leave obstacles empty,
        // enter IntroCutscene, and stream dynamic segments strictly once chunks report loaded!
        let restart_delta = engine.restart_run();
        assert_eq!(engine.phase, SurferPhase::IntroCutscene);
        assert_eq!(engine.oldest_active_segment, 0);
        assert_eq!(engine.next_segment_idx, 0);
        assert!(engine.obstacles.is_empty(), "dynamic obstacles must start empty until chunks load");
        assert!(restart_delta.place_blocks.is_empty());
        assert!(!restart_delta.clear_blocks.is_empty());
        assert!(
            restart_delta
                .clear_blocks
                .iter()
                .all(|(p, b)| p.z >= DYNAMIC_START_Z && b == "minecraft:air"),
            "restart_run MUST NEVER clear permanent Start Plaza blocks!"
        );

        // While chunks are unloaded (cz >= 1 unloaded), ZERO dynamic segments or obstacles may spawn
        let blocked = engine.stream_segments_if_loaded(|_, cz| cz <= 0);
        assert!(blocked.is_empty());
        assert_eq!(engine.next_segment_idx, 0);
        assert!(engine.obstacles.is_empty());

        // Once chunks cz <= 3 confirm loaded, segments inside those chunks stream cleanly with obstacles
        let partial = engine.stream_segments_if_loaded(|_, cz| cz <= 3);
        assert!(!partial.place_blocks.is_empty());
        assert!(partial.place_blocks.iter().all(|(p, _)| p.z >= DYNAMIC_START_Z));
        assert!(engine.next_segment_idx > 0);
        assert!(!engine.obstacles.is_empty());

        // reset_to_menu also preserves Start Plaza strictly
        let reset_delta = engine.reset_to_menu();
        assert_eq!(engine.phase, SurferPhase::TitleMenu);
        assert!(
            reset_delta
                .clear_blocks
                .iter()
                .all(|(p, b)| p.z >= DYNAMIC_START_Z && b == "minecraft:air")
        );
    }

    #[test]
    fn surfer_cinematic_intro_cutscene_sequence_and_camera_sweep() {
        use glam::IVec3;

        let mut engine = SurferEngine::new(IVec3::new(0, 64, 0), 55);
        let _ = engine.prepare_initial_track();
        assert_eq!(engine.phase, SurferPhase::TitleMenu);
        assert!(engine.intro_caption().is_none());

        engine.start_run();
        assert_eq!(engine.phase, SurferPhase::IntroCutscene);
        assert_eq!(engine.intro_timer, 0.0);
        assert!((engine.player_yaw() - 165.0).abs() < 1e-4);

        let mut roar_count = 0u32;
        let mut startled_count = 0u32;
        let mut saw_run_caption = false;
        let mut peaked_jump = false;

        // Step smoothly in 25ms increments across the full 2.10s cinematic intro
        for _ in 0..95 {
            let (_, ev) = engine.step(0.025, SurferInput::default());
            if ev.warden_roar {
                roar_count += 1;
            }
            if ev.startled {
                startled_count += 1;
            }
            if engine.player_y > engine.track_surface_y() + 0.25 {
                peaked_jump = true;
            }
            if let Some((head, sub)) = engine.intro_caption()
                && head == "! OFFICER WARDEN !"
                && sub == "RUN!"
            {
                saw_run_caption = true;
            }
            let (cp, ct, fov) = engine.camera_override();
            assert!(cp.is_finite() && ct.is_finite() && fov > 45.0);
            if engine.phase == SurferPhase::Running {
                break;
            }
        }

        assert_eq!(roar_count, 1, "warden_roar must fire exactly once at ~0.35s");
        assert_eq!(startled_count, 1, "startled must fire exactly once at ~0.85s");
        assert!(peaked_jump, "startled jump must lift player off ground");
        assert!(saw_run_caption, "intro caption must display '! OFFICER WARDEN !' / 'RUN!'");
        assert_eq!(engine.phase, SurferPhase::Running);
        assert!((engine.player_yaw() - 0.0).abs() < 1e-4);
        assert!(engine.player_z >= 14.9, "takeoff sprint must carry player down Start Plaza to z=15");
    }

    #[test]
    fn surfer_lanes_coins_train_roof_ramp_duck_and_warden_bust_lifecycle() {
        use glam::IVec3;

        // 1. Starter coins + lane switching + speed ramp
        let mut engine = SurferEngine::new(IVec3::new(0, 64, 0), 42);
        let _ = engine.prepare_initial_track();
        engine.start_run();
        engine.skip_intro_to_running();
        assert_eq!(engine.phase, SurferPhase::Running);

        // Collect starter coins on lane 0 down the permanent Start Plaza (z = 17..25)
        let mut coins_ev = 0u32;
        for _ in 0..80 {
            let (_, ev) = engine.step(0.03, SurferInput::default());
            coins_ev += ev.collected_coins;
        }
        assert!(coins_ev >= 4, "should collect starter runway coins");
        assert_eq!(engine.coins_collected, coins_ev);
        assert!(engine.score >= u64::from(coins_ev) * 100);
        assert!(engine.best_score >= engine.score);
        assert!(engine.speed > engine.config.base_speed);

        // Lane switch left (+1) and clamp, then right (-1)
        let (_, ev_l1) = engine.step(
            0.02,
            SurferInput {
                move_left_pressed: true,
                ..SurferInput::default()
            },
        );
        assert!(ev_l1.lane_changed);
        assert_eq!(engine.player_lane, 1);

        // Clamping at +1
        let (_, ev_l2) = engine.step(
            0.02,
            SurferInput {
                move_left_pressed: true,
                ..SurferInput::default()
            },
        );
        assert!(!ev_l2.lane_changed);
        assert_eq!(engine.player_lane, 1);

        // Smooth lateral lerp settles onto lane +1 center
        for _ in 0..20 {
            let _ = engine.step(0.02, SurferInput::default());
        }
        assert!((engine.player_x - engine.lane_center_x(1)).abs() < 0.08);

        // 2. Climbing a ramp TrainCar onto roof (top_y = base_y + 3.0) and dropping off cleanly
        let mut ramp_engine = SurferEngine::new(IVec3::new(0, 64, 0), 99);
        ramp_engine.start_run();
        ramp_engine.skip_intro_to_running();
        ramp_engine.obstacles.push(SurferObstacle {
            id: 500,
            lane: 0,
            z_start: 10.0,
            z_end: 18.0,
            base_y: 65.0,
            top_y: 68.0,
            kind: SurferObstacleKind::TrainCar {
                length: 8.0,
                height: 3.0,
                has_ramp: true,
            },
        });
        let mut reached_roof = false;
        for _ in 0..80 {
            let (_, ev) = ramp_engine.step(0.025, SurferInput::default());
            assert!(!ev.busted, "climbing ramp train must not bust player");
            if (ramp_engine.player_y - 68.0).abs() < 0.05 && ramp_engine.grounded {
                reached_roof = true;
            }
        }
        assert!(reached_roof, "player must climb ramp onto train roof (y=68)");
        assert_eq!(ramp_engine.phase, SurferPhase::Running);
        assert!(
            (ramp_engine.player_y - 65.0).abs() < 0.05 && ramp_engine.grounded,
            "player must drop cleanly back to track level after passing train"
        );

        // 3. Stumble -> Warden closes in -> Second stumble -> BustedByWarden!
        let mut chase = SurferEngine::new(IVec3::new(0, 64, 0), 123);
        chase.start_run();
        chase.skip_intro_to_running();
        chase.obstacles.push(SurferObstacle {
            id: 600,
            lane: 0,
            z_start: 8.0,
            z_end: 9.0,
            base_y: 65.0,
            top_y: 66.1,
            kind: SurferObstacleKind::LowHurdle,
        });
        chase.obstacles.push(SurferObstacle {
            id: 601,
            lane: 0,
            z_start: 14.0,
            z_end: 15.0,
            base_y: 65.0,
            top_y: 68.0,
            kind: SurferObstacleKind::OverheadArch,
        });

        let mut stumbled_once = false;
        let mut busted = false;
        for _ in 0..80 {
            let (_, ev) = chase.step(0.025, SurferInput::default());
            if ev.stumbled {
                stumbled_once = true;
                assert!((chase.warden_distance - 2.2).abs() < 0.05);
                assert!(chase.stumble_timer > 4.0);
                assert!(chase.shake_intensity > 0.5);
                assert!(chase.hit_flash > 0.5);
            }
            if ev.busted {
                busted = true;
                break;
            }
        }
        assert!(stumbled_once, "first hurdle hit must trigger stumble");
        assert!(busted, "second hit while Warden is close must bust player");
        assert_eq!(chase.phase, SurferPhase::BustedByWarden);

        // 4. Ducking clears OverheadArch cleanly, and clean running pushes Warden back to 8.5
        let mut duck_test = SurferEngine::new(IVec3::new(0, 64, 0), 124);
        duck_test.start_run();
        duck_test.skip_intro_to_running();
        duck_test.obstacles.push(SurferObstacle {
            id: 700,
            lane: 0,
            z_start: 8.0,
            z_end: 9.0,
            base_y: 65.0,
            top_y: 68.0,
            kind: SurferObstacleKind::OverheadArch,
        });
        for _ in 0..30 {
            let (_, ev) = duck_test.step(
                0.025,
                SurferInput {
                    duck_held: true,
                    ..SurferInput::default()
                },
            );
            assert!(!ev.stumbled && !ev.busted);
        }
        assert!(duck_test.player_z > 9.5);
        assert_eq!(duck_test.player_height(), 0.9);

        // Run cleanly with no obstacles for 6 seconds -> Warden drops back to 8.5
        for _ in 0..120 {
            duck_test.obstacles.clear();
            let _ = duck_test.step(0.05, SurferInput::default());
        }
        assert!((duck_test.warden_distance - 8.5).abs() < 0.05);

        // 5. Head-on non-ramp TrainCar is an immediate fatal bust
        let mut crash = SurferEngine::new(IVec3::new(0, 64, 0), 125);
        crash.start_run();
        crash.skip_intro_to_running();
        crash.obstacles.push(SurferObstacle {
            id: 800,
            lane: 0,
            z_start: 8.0,
            z_end: 16.0,
            base_y: 65.0,
            top_y: 68.0,
            kind: SurferObstacleKind::TrainCar {
                length: 8.0,
                height: 3.0,
                has_ramp: false,
            },
        });
        for _ in 0..40 {
            let (_, ev) = crash.step(0.025, SurferInput::default());
            if ev.busted {
                break;
            }
        }
        assert_eq!(crash.phase, SurferPhase::BustedByWarden);

        // 6. Side-bump into an adjacent tall TrainCar causes stumble & bounces back to previous lane
        let mut bump = SurferEngine::new(IVec3::new(0, 64, 0), 126);
        bump.start_run();
        bump.skip_intro_to_running();
        bump.obstacles.push(SurferObstacle {
            id: 850,
            lane: 1,
            z_start: 2.0,
            z_end: 10.0,
            base_y: 65.0,
            top_y: 68.0,
            kind: SurferObstacleKind::TrainCar {
                length: 8.0,
                height: 3.0,
                has_ramp: false,
            },
        });
        let (_, ev_bump) = bump.step(
            0.02,
            SurferInput {
                move_left_pressed: true,
                ..SurferInput::default()
            },
        );
        assert!(ev_bump.stumbled, "sideways bump into tall train must stumble");
        assert!(!ev_bump.lane_changed);
        assert_eq!(bump.player_lane, 0, "must bounce back to previous lane");
        assert!((bump.warden_distance - 2.2).abs() < 0.05);

        // 7. Jumping cleanly clears a LowHurdle (no stumble) & lands back grounded
        let mut jump_test = SurferEngine::new(IVec3::new(0, 64, 0), 127);
        jump_test.start_run();
        jump_test.skip_intro_to_running();
        jump_test.obstacles.push(SurferObstacle {
            id: 860,
            lane: 0,
            z_start: 6.0,
            z_end: 7.0,
            base_y: 65.0,
            top_y: 66.1,
            kind: SurferObstacleKind::LowHurdle,
        });
        let (_, ev_j) = jump_test.step(
            0.025,
            SurferInput {
                jump_pressed: true,
                ..SurferInput::default()
            },
        );
        assert!(ev_j.jumped);
        assert!(!jump_test.grounded);
        for _ in 0..35 {
            let (_, ev) = jump_test.step(0.025, SurferInput::default());
            assert!(!ev.stumbled && !ev.busted, "jump must clear LowHurdle");
        }
        assert!(jump_test.player_z > 8.0);
        assert!(jump_test.grounded);

        // 8. Camera overrides across all 4 phases are finite & properly framed
        let (m_pos, m_tgt, m_fov) = engine.camera_override();
        assert!(m_pos.is_finite() && m_tgt.is_finite() && m_fov > 40.0);
        let (b_pos, b_tgt, b_fov) = crash.camera_override();
        assert!(b_pos.is_finite() && b_tgt.is_finite() && b_fov > 40.0);
        let mut intro_eng = SurferEngine::new(IVec3::new(0, 64, 0), 1);
        let (t_pos, t_tgt, t_fov) = intro_eng.camera_override();
        assert!(t_pos.is_finite() && t_tgt.is_finite() && t_fov > 40.0);
        intro_eng.start_run();
        let (i_pos, i_tgt, i_fov) = intro_eng.camera_override();
        assert!(i_pos.is_finite() && i_tgt.is_finite() && i_fov > 40.0);
    }

    #[test]
    fn surfer_overlays_render_headlessly_without_panicking() {
        use glam::IVec3;

        let ctx = egui::Context::default();
        let mut engine = SurferEngine::new(IVec3::new(0, 64, 0), 42);
        let _ = engine.prepare_initial_track();
        engine.start_run();
        engine.score = 12340;
        engine.best_score = 15000;
        engine.coins_collected = 42;
        engine.distance = 312.5;

        let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));

        // Render TitleMenu, IntroCutscene, Running (safe & danger close), and Busted overlays
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(1280.0, 720.0));
                assert!(draw_surfer_menu_overlay(ui, viewport, engine.best_score).is_none());

                // IntroCutscene banner ("! OFFICER WARDEN !" / "RUN!")
                engine.phase = SurferPhase::IntroCutscene;
                engine.intro_timer = 1.0;
                draw_surfer_hud_overlay(ui.painter(), viewport, &engine);

                engine.skip_intro_to_running();
                engine.warden_distance = 6.5;
                engine.hit_flash = 0.0;
                draw_surfer_hud_overlay(ui.painter(), viewport, &engine);

                engine.warden_distance = 2.2;
                engine.hit_flash = 0.75;
                draw_surfer_hud_overlay(ui.painter(), viewport, &engine);

                engine.phase = SurferPhase::BustedByWarden;
                assert!(draw_surfer_busted_overlay(ui, viewport, &engine).is_none());
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn doom_e1m1_level_blocks_and_controller_override_modes() {
        use glam::IVec3;

        assert_eq!(CameraOverrideMode::FirstPersonDoom.label(), "Classic DOOM FPS");
        assert!(CameraOverrideMode::ALL.contains(&CameraOverrideMode::FirstPersonDoom));
        assert_eq!(PlayerControllerMode::ClassicDoomFps.label(), "Classic DOOM FPS");
        assert_eq!(
            PlayerControllerMode::from_name("doomcraft"),
            Some(PlayerControllerMode::ClassicDoomFps)
        );
        let doom_cam = compute_mode_camera_override(
            PlayerControllerMode::ClassicDoomFps,
            Vec3::new(0.5, 65.0, 1.5),
            0.0,
            &LaneRunnerConfig::default(),
        )
        .unwrap();
        assert!((doom_cam.fov_deg - 78.0).abs() < 1e-4);
        assert!(doom_cam.hide_first_person_hand);

        let origin = IVec3::new(0, 64, 0);
        let blocks = build_doom_e1m1_blocks(origin);
        assert!(blocks.len() > 4000, "4-room E1M1 facility should emit rich block geometry");

        // Every block ID must be a valid canonical minecraft:* string
        assert!(blocks.iter().all(|(_, id)| id.starts_with("minecraft:")));
        let has_block = |needle: &str| blocks.iter().any(|(_, b)| b == needle);
        assert!(has_block("minecraft:polished_deepslate"));
        assert!(has_block("minecraft:deepslate_bricks"));
        assert!(has_block("minecraft:polished_blackstone_bricks"));
        assert!(has_block("minecraft:cut_copper"));
        assert!(has_block("minecraft:iron_block"));
        assert!(has_block("minecraft:sea_lantern"));
        assert!(has_block("minecraft:redstone_lamp[lit=true]"));
        assert!(has_block("minecraft:slime_block"));
        assert!(has_block("minecraft:emerald_block"));
        assert!(has_block("minecraft:sculk"));
        assert!(has_block("minecraft:crying_obsidian"));
        assert!(has_block("minecraft:soul_lantern[hanging=true]"));
        assert!(has_block("minecraft:red_concrete"));
        assert!(has_block("minecraft:obsidian"));

        // Verify all 3 blast doorways (z = 8, 24, 40) are unobstructed air at player height
        let engine = DoomFpsEngine::new(origin);
        for door_z in [8, 24, 40] {
            for dx in -2..=2 {
                for dy in 1..=4 {
                    assert!(
                        !engine.is_e1m1_solid(IVec3::new(dx, 64 + dy, door_z)),
                        "doorway block ({dx}, {}, {door_z}) must be open air",
                        64 + dy
                    );
                }
            }
        }
        // Every spawned enemy and pickup sits strictly in open air (never inside a wall/pillar)
        for enemy in &engine.enemies {
            let b = enemy.pos.floor().as_ivec3();
            assert!(
                !engine.is_e1m1_solid(b),
                "enemy {:?} at {:?} spawned inside solid block",
                enemy.kind,
                enemy.pos
            );
        }
        for pickup in &engine.pickups {
            let b = pickup.pos.floor().as_ivec3();
            assert!(
                !engine.is_e1m1_solid(b),
                "pickup {:?} at {:?} spawned inside solid block",
                pickup.kind,
                pickup.pos
            );
        }
    }

    #[test]
    fn doom_fps_movement_weapons_combat_ai_keycard_and_victory_lifecycle() {
        use glam::IVec3;

        let origin = IVec3::new(0, 64, 0);
        let mut engine = DoomFpsEngine::new(origin);
        assert_eq!(engine.phase, DoomPhase::TitleMenu);
        assert_eq!(engine.enemies_needing_spawn().len(), engine.total_enemies());

        engine.start_game();
        assert_eq!(engine.phase, DoomPhase::Playing);
        assert_eq!(engine.active_weapon, DoomWeaponKind::CombatShotgun);

        // Bind fake Horizon entity IDs to verify clean despawn tracking
        let spawn_ids: Vec<u64> = engine.enemies_needing_spawn().iter().map(|e| e.id).collect();
        for (i, eid) in spawn_ids.iter().enumerate() {
            engine.mark_enemy_spawned(*eid, 1000 + i as u64);
        }
        assert!(engine.enemies_needing_spawn().is_empty());

        // Build solid-block lookup from E1M1 blocks to test the exact `is_solid` closure API
        let solid_set: std::collections::HashSet<IVec3> = build_doom_e1m1_blocks(origin)
            .into_iter()
            .filter(|(_, id)| {
                id != "minecraft:air"
                    && !id.starts_with("minecraft:soul_lantern")
                    && !id.starts_with("minecraft:lantern")
            })
            .map(|(p, _)| p)
            .collect();
        let is_solid = |p: IVec3| solid_set.contains(&p);

        // 1. Movement & wall sliding: walk forward into Room 2 & verify we can't clip through walls
        let start_z = engine.player_pos.z;
        for _ in 0..20 {
            let _ = engine.step(
                0.04,
                DoomInput {
                    move_forward: 1.0,
                    ..DoomInput::default()
                },
                is_solid,
            );
        }
        assert!(engine.player_pos.z > start_z + 3.0, "player must move smoothly forward");

        // Push diagonally against Room 1 west wall (x = -5) to verify X wall-slide never penetrates
        engine.player_pos = Vec3::new(-4.1, 65.0, 2.0);
        engine.player_yaw_deg = 0.0;
        for _ in 0..30 {
            let _ = engine.step(
                0.03,
                DoomInput {
                    move_forward: 1.0,
                    move_strafe: 1.0,
                    ..DoomInput::default()
                },
                is_solid,
            );
        }
        assert!(engine.player_pos.x > -4.65 && engine.player_pos.x < 4.65);

        // 2. Red Keycard gate blocks entering Boss Vault (z = 40) until keycard collected
        engine.player_pos = Vec3::new(0.5, 65.0, 39.2);
        engine.player_yaw_deg = 0.0;
        for _ in 0..20 {
            let _ = engine.step(
                0.03,
                DoomInput {
                    move_forward: 1.0,
                    ..DoomInput::default()
                },
                is_solid,
            );
        }
        assert!(engine.player_pos.z < 40.0, "Boss Vault gate must block entry without Red Keycard");

        // Walk onto Red Keycard pickup at (8.5, 65.0, 32.5)
        engine.player_pos = Vec3::new(8.5, 65.0, 32.5);
        let ev_key = engine.step(0.02, DoomInput::default(), is_solid);
        assert_eq!(ev_key.pickup_collected, Some(DoomPickupKind::RedKeycard));
        assert!(ev_key.red_door_unlocked);
        assert!(engine.has_red_keycard);

        // 3. Test CombatShotgun 7-pellet close-range kill + dead_to_despawn emission
        engine.player_pos = Vec3::new(-2.0, 65.0, 12.5);
        engine.player_yaw_deg = 0.0; // Facing +Z straight at Zombie 1 at (-2.0, 65.0, 15.5)
        engine.player_pitch_deg = 0.0;
        let shells_before = engine.shells;
        let ev_shot = engine.step(
            0.02,
            DoomInput {
                fire_held: true,
                ..DoomInput::default()
            },
            is_solid,
        );
        assert_eq!(ev_shot.fired_weapon, Some(DoomWeaponKind::CombatShotgun));
        assert_eq!(engine.shells, shells_before - 1);
        assert!(ev_shot.enemy_hit, "point-blank shotgun blast must hit Zombie");
        assert!(ev_shot.enemies_killed >= 1, "7-pellet close blast (84 dmg) must slay 60-HP Zombie");
        let despawned = engine.drain_dead_to_despawn();
        assert!(!despawned.is_empty(), "slain bound mob must report its host entity ID for despawn");

        // 4. Test ChainsawAxe melee switch (slot 1) and unlimited ammo
        let ev_sw = engine.step(
            0.02,
            DoomInput {
                select_weapon: Some(1),
                ..DoomInput::default()
            },
            is_solid,
        );
        assert_eq!(ev_sw.weapon_switched, Some(DoomWeaponKind::ChainsawAxe));
        assert_eq!(engine.active_ammo_display(), "INF");

        // 5. Test Sculk Plasma pickup + projectile flight & BFG-9000 Boss kill + Exit Portal Victory!
        engine.player_pos = Vec3::new(-8.5, 65.0, 32.5);
        let ev_pl = engine.step(0.02, DoomInput::default(), is_solid);
        assert_eq!(ev_pl.pickup_collected, Some(DoomPickupKind::UnlockPlasma));
        assert!(engine.has_weapon(DoomWeaponKind::SculkPlasma));

        // Grab BFG-9000 in Boss Vault west alcove (-7.5, 65.0, 44.5)
        engine.player_pos = Vec3::new(-7.5, 65.0, 44.5);
        let ev_bfg_pick = engine.step(0.02, DoomInput::default(), is_solid);
        assert_eq!(ev_bfg_pick.pickup_collected, Some(DoomPickupKind::UnlockBfg));
        assert_eq!(engine.active_weapon, DoomWeaponKind::BfgWardenBuster);

        // Aim straight at Cyber-Warden Boss at (0.5, 65.0, 50.5) and blast BFG-9000 orbs!
        engine.player_pos = Vec3::new(0.5, 65.0, 43.0);
        engine.player_yaw_deg = 0.0;
        engine.player_pitch_deg = 0.0;
        engine.cells = 100;
        engine.health = 100;
        engine.armor = 100;
        let mut boss_slain = false;
        for _ in 0..220 {
            engine.health = 100; // keep alive while testing boss defeat
            let ev = engine.step(
                0.04,
                DoomInput {
                    fire_held: true,
                    ..DoomInput::default()
                },
                is_solid,
            );
            if ev.boss_defeated {
                boss_slain = true;
                break;
            }
        }
        assert!(boss_slain && engine.boss_defeated(), "BFG-9000 must vanquish the Cyber-Warden Boss");

        // Walk onto Exit Portal Beacon -> Victory!
        engine.player_pos = engine.exit_beacon_pos();
        let ev_win = engine.step(0.02, DoomInput::default(), is_solid);
        assert!(ev_win.victory);
        assert_eq!(engine.phase, DoomPhase::Victory);

        // 6. Test Creeper fuse & explosion + player death + restart cleanup
        engine.restart();
        assert_eq!(engine.phase, DoomPhase::Playing);
        engine.health = 25;
        engine.armor = 0;
        // Stand right next to Creeper 1 at (-4.5, 65.0, 32.5)
        engine.player_pos = Vec3::new(-4.5, 65.0, 30.8);
        let mut exploded = false;
        for _ in 0..60 {
            let ev = engine.step(0.04, DoomInput::default(), is_solid);
            if ev.creeper_exploded {
                exploded = true;
                break;
            }
        }
        assert!(exploded, "Creeper within 3.2m must fuse and explode");
        assert_eq!(engine.phase, DoomPhase::Dead, "Creeper blast at 25 HP must slay player");
    }

    #[test]
    fn doom_overlays_render_headlessly_across_all_phases_and_weapons() {
        use glam::IVec3;

        let ctx = egui::Context::default();
        let mut engine = DoomFpsEngine::new(IVec3::new(0, 64, 0));
        let viewport = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0));

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.set_min_size(egui::vec2(1280.0, 720.0));

                // TitleMenu
                assert!(draw_doom_menu_overlay(ui, viewport, &engine).is_none());

                // Playing across all 4 weapons + muzzle flash + boss bar + creeper warning + low HP face
                engine.start_game();
                engine.owned_weapons = [true; 4];
                engine.cells = 90;
                engine.has_red_keycard = true;
                engine.hitmarker_timer = 0.12;
                engine.muzzle_flash_timer = 0.1;
                engine.hurt_flash = 0.5;
                engine.pickup_flash = 0.4;
                engine.bfg_flash = 0.3;
                if let Some(boss) = engine
                    .enemies
                    .iter_mut()
                    .find(|e| e.kind == DoomEnemyKind::WardenBoss)
                {
                    boss.alert = true;
                    boss.hp = 180.0;
                }
                if let Some(creeper) = engine
                    .enemies
                    .iter_mut()
                    .find(|e| e.kind == DoomEnemyKind::Creeper)
                {
                    creeper.fusing = true;
                    creeper.fuse_timer = 0.6;
                }

                for (idx, weapon) in DoomWeaponKind::ALL.iter().enumerate() {
                    engine.active_weapon = *weapon;
                    engine.health = if idx == 3 { 25 } else { 88 };
                    engine.face_grin_timer = if idx == 1 { 0.5 } else { 0.0 };
                    draw_doom_hud_and_weapon_overlay(ui, viewport, &engine);
                }

                // Victory & Dead end screens
                engine.phase = DoomPhase::Victory;
                assert!(draw_doom_end_overlay(ui, viewport, &engine).is_none());

                engine.phase = DoomPhase::Dead;
                engine.health = 0;
                draw_doom_hud_and_weapon_overlay(ui, viewport, &engine);
                assert!(draw_doom_end_overlay(ui, viewport, &engine).is_none());
            });
        });
        out.textures_delta.clear();
    }
}
