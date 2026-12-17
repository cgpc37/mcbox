//! Visual node graph for NPC dialogue, triggers, and game logic:
//! - [`blackboard`]: shared typed [`Blackboard`] variable store with dirty tracking and interpolation.
//! - [`event_bus`]: unified [`GameSignal`] / [`SignalBus`] reactive event spine.
//! - [`graph`]: serializable [`NodeGraph`], [`NodeKind`] schema, validation, and [`demo_graph`].
//! - [`runtime`]: pure deterministic [`GraphRuntime`] with [`LogicEvent`] and [`LogicEffect`].
//! - [`editor`]: `egui 0.38` visual node-graph editor widget ([`node_editor`]) and [`node_inspector`].
//! - [`story_script`]: NarrativeCraft / Ink-like story script compiler and editor panel.
//! - [`dialogue_tree`]: Twine-inspired visual branching dialogue tree model, runtime, and editor.

pub mod blackboard;
pub mod dialogue_tree;
pub mod editor;
pub mod event_bus;
pub mod graph;
pub mod runtime;
pub mod story_script;

pub use blackboard::Blackboard;
pub use dialogue_tree::{
    DIALOGUE_TREE_EXTENSION_KEY, DialoguePassage, DialogueTree, DialogueTreeChoice,
    DialogueTreeEditorState, DialogueTreeRuntime, NarrativeAction, draw_dialogue_tree_editor,
};
pub use editor::{DEFAULT_ZOOM, NodeEditorResponse, NodeEditorState, node_editor, node_inspector};
pub use event_bus::{GameSignal, SignalBus, SignalSource, names as signal_names, to_logic_event};
pub use graph::{
    ANIM_WINDOW_KINDS, CompareOp, DEFAULT_ANIM_BLEND_IN, Diagnostic, DiagnosticSeverity,
    EXTENSION_KEY, Link, MathOperator, Node, NodeCategory, NodeGraph, NodeId, NodeKind, NodeSchema,
    PortKind, PortSpec, Value, demo_graph,
};
pub use runtime::{
    DEFAULT_MAX_STEPS_PER_TICK, DEFAULT_TRAIL_SECONDS, DialogueView, GraphRuntime, LogicEffect,
    LogicEvent,
};
pub use story_script::{DEMO_CAVE_STORY, compile_story_to_graph, story_script_panel};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_graph_is_valid_and_roundtrips_json() {
        let g = demo_graph();
        let diags = g.validate();
        assert!(
            diags.is_empty(),
            "expected demo_graph to have 0 diagnostics, got: {diags:#?}"
        );

        let val = g.to_value();
        // Verify human-readable tagged JSON format
        let nodes = val["nodes"].as_array().expect("nodes array");
        assert!(nodes.iter().all(|n| n["kind"]["type"].is_string()));

        let back = NodeGraph::from_value(&val).expect("deserialize demo_graph");
        assert_eq!(back, g);
    }

    #[test]
    fn port_type_compatibility_rules() {
        assert!(PortKind::Exec.can_connect_to(PortKind::Exec));
        assert!(!PortKind::Exec.can_connect_to(PortKind::Bool));
        assert!(!PortKind::Bool.can_connect_to(PortKind::Exec));
        assert!(PortKind::Bool.can_connect_to(PortKind::Bool));
        assert!(!PortKind::Bool.can_connect_to(PortKind::Number));
        assert!(PortKind::Number.can_connect_to(PortKind::Number));
        assert!(!PortKind::Text.can_connect_to(PortKind::Number));
        // Coercion into Text is allowed for display nodes
        assert!(PortKind::Number.can_connect_to(PortKind::Text));
        assert!(PortKind::Bool.can_connect_to(PortKind::Text));
        assert!(PortKind::Entity.can_connect_to(PortKind::Text));
    }

    #[test]
    fn validation_catches_dangling_mismatch_and_unreachable() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let branch = g.add_node([200.0, 0.0], NodeKind::Branch);
        let orphan = g.add_node([400.0, 0.0], NodeKind::ShowSubtitle {
            text: "never".into(),
            seconds: 2.0,
        });
        let get_var = g.add_node([0.0, 140.0], NodeKind::GetVar {
            name: "flag".into(),
        });

        g.connect((start, 0), (branch, 0)).unwrap();
        // Manually inject invalid links to test validator coverage
        g.links.push(Link {
            from: (999, 0),
            to: (branch, 0),
        });
        g.links.push(Link {
            from: (get_var, 1), // Number output
            to: (branch, 1),    // Bool input -> type mismatch
        });

        let diags = g.validate();
        assert!(diags.iter().any(|d| d.message.contains("Dangling link")));
        assert!(diags.iter().any(|d| d.message.contains("Type mismatch")));
        assert!(
            diags
                .iter()
                .any(|d| d.node == Some(orphan) && d.message.contains("unreachable"))
        );
    }

    #[test]
    fn runtime_guardian_dialogue_and_choice_flow() {
        let g = demo_graph();
        let mut rt = GraphRuntime::new(&g);

        // Talk to Guardian
        let eff = rt.fire(LogicEvent::NpcInteract {
            npc: "NPC_Guardian_02".into(),
        });
        let dlg = rt.pending_dialogue().expect("dialogue should be open");
        assert_eq!(dlg.speaker, "Guardian");
        assert_eq!(dlg.portrait_skin, "kai");
        assert_eq!(
            dlg.choices,
            vec![
                "Tell me about the ruins",
                "Give me a quest",
                "Goodbye"
            ]
        );
        assert!(eff.iter().any(|e| matches!(e, LogicEffect::ShowDialogue(_))));
        assert!(!rt.active_nodes().is_empty());

        // Pick Option 1: "Give me a quest" -> SetVar, GiveItem, PlayCutscene
        let quest_eff = rt.choose(1);
        assert!(rt.pending_dialogue().is_none());
        assert_eq!(quest_eff.first(), Some(&LogicEffect::HideDialogue));
        assert!(quest_eff.contains(&LogicEffect::VarChanged {
            name: "quest_state".into(),
            value: Value::Text("Active".into()),
        }));
        assert!(quest_eff.contains(&LogicEffect::GiveItem {
            item: "minecraft:lantern".into(),
            count: 1,
        }));
        assert!(quest_eff.contains(&LogicEffect::PlayCutscene {
            sequence: "Cutscene_01_Intro".into(),
        }));
        assert_eq!(
            rt.vars.get("quest_state"),
            Some(&Value::Text("Active".into()))
        );

        // Now trigger zone should take the TRUE branch (quest_state == Active)
        let zone_eff = rt.fire(LogicEvent::TriggerEnter {
            zone: "Archway_Encounter_Zone".into(),
            entity: "player".into(),
        });
        assert!(zone_eff.iter().any(|e| matches!(
            e,
            LogicEffect::ShowSubtitle { text, .. } if text.contains("lantern")
        )));
    }

    #[test]
    fn runtime_var_has_item_and_branch_logic() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let has_key = g.add_node([0.0, 120.0], NodeKind::HasItem {
            item: "minecraft:tripwire_hook".into(),
            count: 2,
        });
        let branch = g.add_node([220.0, 0.0], NodeKind::Branch);
        let win = g.add_node([460.0, -40.0], NodeKind::SetVar {
            name: "door".into(),
            value: Value::Text("open".into()),
        });
        let locked = g.add_node([460.0, 80.0], NodeKind::SetVar {
            name: "door".into(),
            value: Value::Text("locked".into()),
        });

        g.connect((start, 0), (branch, 0)).unwrap();
        g.connect((has_key, 0), (branch, 1)).unwrap();
        g.connect((branch, 0), (win, 0)).unwrap();
        g.connect((branch, 1), (locked, 0)).unwrap();

        let mut rt = GraphRuntime::new(&g);
        rt.set_item_count("minecraft:tripwire_hook", 1);
        rt.fire(LogicEvent::Start);
        assert_eq!(rt.vars.get("door"), Some(&Value::Text("locked".into())));

        // Using inventory query callback directly
        rt.fire_with_inventory(LogicEvent::Start, &|item, count| {
            item == "minecraft:tripwire_hook" && count <= 2
        });
        assert_eq!(rt.vars.get("door"), Some(&Value::Text("open".into())));
    }

    #[test]
    fn runtime_timers_wait_and_move_npc_durations() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let wait = g.add_node([200.0, 0.0], NodeKind::Wait { seconds: 1.5 });
        let mv = g.add_node([400.0, 0.0], NodeKind::MoveNpc {
            npc: "guard".into(),
            target: [6.0, 0.0, 0.0],
            speed: 3.0, // 2.0 seconds travel from origin
        });
        let done = g.add_node([640.0, 0.0], NodeKind::ShowSubtitle {
            text: "Arrived".into(),
            seconds: 2.0,
        });
        let timer = g.add_node([0.0, 200.0], NodeKind::OnTimer {
            seconds: 1.0,
            repeat: true,
        });
        let tick_sub = g.add_node([240.0, 200.0], NodeKind::ShowSubtitle {
            text: "Tick".into(),
            seconds: 1.0,
        });

        g.connect((start, 0), (wait, 0)).unwrap();
        g.connect((wait, 0), (mv, 0)).unwrap();
        g.connect((mv, 0), (done, 0)).unwrap();
        g.connect((timer, 0), (tick_sub, 0)).unwrap();

        let mut rt = GraphRuntime::new(&g);
        let e0 = rt.fire(LogicEvent::Start);
        assert!(e0.is_empty()); // waiting 1.5s
        assert!(rt.active_nodes().contains(&wait));

        let e1 = rt.tick(1.0); // timer fires once, wait still has 0.5s left
        assert_eq!(
            e1.iter()
                .filter(|e| matches!(e, LogicEffect::ShowSubtitle { text, .. } if text == "Tick"))
                .count(),
            1
        );
        assert!(!e1.iter().any(|e| matches!(e, LogicEffect::MoveNpc { .. })));

        let e2 = rt.tick(0.5); // wait completes -> MoveNpc emitted (takes 2.0s)
        assert!(e2.iter().any(|e| matches!(e, LogicEffect::MoveNpc { .. })));
        assert!(!e2.iter().any(|e| matches!(e, LogicEffect::ShowSubtitle { text, .. } if text == "Arrived")));

        let e3 = rt.tick(2.1); // MoveNpc arrives -> Arrived subtitle, timer fires twice more
        assert!(e3.iter().any(|e| matches!(e, LogicEffect::ShowSubtitle { text, .. } if text == "Arrived")));
        assert_eq!(rt.npc_positions.get("guard"), Some(&[6.0, 0.0, 0.0]));
    }

    #[test]
    fn runtime_infinite_loop_guard_stops_cycles() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let a = g.add_node([200.0, 0.0], NodeKind::SetVar {
            name: "x".into(),
            value: Value::Number(1.0),
        });
        let b = g.add_node([400.0, 0.0], NodeKind::SetVar {
            name: "x".into(),
            value: Value::Number(2.0),
        });
        g.connect((start, 0), (a, 0)).unwrap();
        g.connect((a, 0), (b, 0)).unwrap();
        // Force cycle b -> a directly
        g.links.push(Link {
            from: (b, 0),
            to: (a, 0),
        });

        let mut rt = GraphRuntime::new(&g);
        rt.max_steps_per_tick = 32;
        let eff = rt.fire(LogicEvent::Start);
        assert!(rt.loop_guard_tripped);
        assert_eq!(eff.len(), 32);
    }

    #[test]
    fn connect_replaces_existing_exec_input_link_and_duplicate_preserves_internal_links() {
        let mut g = NodeGraph::new();
        let a = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let b = g.add_node([0.0, 120.0], NodeKind::OnStart);
        let target = g.add_node([240.0, 60.0], NodeKind::ShowSubtitle {
            text: "Hi".into(),
            seconds: 2.0,
        });

        g.connect((a, 0), (target, 0)).unwrap();
        g.connect((b, 0), (target, 0)).unwrap();
        assert_eq!(g.links.len(), 1);
        assert_eq!(g.links[0].from, (b, 0));

        let dup = g.duplicate_nodes(&[b, target], [50.0, 50.0]);
        assert_eq!(dup.len(), 2);
        assert_eq!(g.links.len(), 2);
        assert!(g.links.iter().any(|l| l.from == (dup[0], 0) && l.to == (dup[1], 0)));
    }

    #[test]
    fn runtime_plain_dialogue_and_data_port_overrides() {
        let mut g = NodeGraph::new();
        let ev = g.add_node([0.0, 0.0], NodeKind::OnBlockPlaced {
            block: "minecraft:torch".into(),
        });
        let dlg = g.add_node([240.0, 0.0], NodeKind::Dialogue {
            speaker: "Narrator".into(),
            portrait_skin: "steve".into(),
            text: "fallback".into(),
        });
        let sub = g.add_node([500.0, 0.0], NodeKind::ShowSubtitle {
            text: "done".into(),
            seconds: 2.0,
        });
        g.connect((ev, 0), (dlg, 0)).unwrap();
        g.connect((ev, 1), (dlg, 1)).unwrap(); // block text overrides dialogue text
        g.connect((dlg, 0), (sub, 0)).unwrap();

        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::BlockPlaced {
            block: "minecraft:torch[facing=north]".into(),
            pos: [1, 2, 3],
        });
        assert!(eff.iter().any(|e| matches!(
            e,
            LogicEffect::ShowDialogue(v) if v.text == "minecraft:torch[facing=north]" && v.choices.is_empty()
        )));

        let next = rt.advance_dialogue();
        assert_eq!(next[0], LogicEffect::HideDialogue);
        assert!(next.contains(&LogicEffect::ShowSubtitle {
            text: "done".into(),
            seconds: 2.0,
        }));
    }

    #[test]
    fn headless_egui_node_editor_and_inspector_render_cleanly() {
        let ctx = egui::Context::default();
        let mut graph = demo_graph();
        let mut state = NodeEditorState::default();
        let first_id = graph.nodes[0].id;
        state.select_only(first_id);

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1440.0, 860.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = node_editor(ui, &mut graph, &mut state, &[first_id]);
                assert_eq!(resp.selected, Some(first_id));
            });
            egui::Panel::right("inspector").show(ctx, |ui| {
                let _ = node_inspector(ui, &mut graph, first_id);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn default_zoom_is_crisp_and_initial_auto_frame_clamps_minimum_zoom() {
        let state = NodeEditorState::default();
        assert!((state.zoom - 0.72).abs() < 1e-5, "zoom = {}", state.zoom);

        // Render wide demo graph in a compact viewport -> initial auto-frame must clamp >= 0.62
        let ctx = egui::Context::default();
        let mut graph = demo_graph();
        let mut state = NodeEditorState::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(720.0, 480.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = node_editor(ui, &mut graph, &mut state, &[]);
            });
        });
        out.textures_delta.clear();
        assert!(
            state.zoom >= 0.62 - 1e-4,
            "initial auto-frame zoom should stay >= 0.62, got {}",
            state.zoom
        );
    }

    #[test]
    fn runtime_executes_all_v2_narrative_and_gameplay_nodes() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let fade = g.add_node(
            [260.0, 0.0],
            NodeKind::FadeScreen {
                to_black: 1.0,
                seconds: 1.2,
            },
        );
        let objective = g.add_node(
            [520.0, 0.0],
            NodeKind::SetObjective {
                text: "Reach the Whispering Cave".into(),
            },
        );
        let fx = g.add_node(
            [780.0, 0.0],
            NodeKind::SetPostFx {
                preset: "Moody Horror Cave".into(),
                intensity: 0.75,
            },
        );
        let follow = g.add_node(
            [1040.0, 0.0],
            NodeKind::NpcFollow {
                npc: "Chloe".into(),
                follow_player: true,
            },
        );
        let mode = g.add_node(
            [1300.0, 0.0],
            NodeKind::SetPlayerMode {
                mode: "LaneRunner3D".into(),
            },
        );
        let title = g.add_node(
            [1560.0, 0.0],
            NodeKind::ShowTitleCard {
                title: "The Whispering Cave".into(),
                subtitle: "Chapter I".into(),
                seconds: 4.0,
            },
        );
        let bubble = g.add_node(
            [1820.0, 0.0],
            NodeKind::WorldSpeechBubble {
                speaker: "Chloe".into(),
                text: "All right, we are not too far from the cave.".into(),
                seconds: 3.5,
            },
        );
        let sound = g.add_node(
            [2080.0, 0.0],
            NodeKind::PlaySound {
                sound: "cave_rumble".into(),
                volume: 0.85,
                pitch: 1.0,
            },
        );

        for (a, b) in [
            (start, fade),
            (fade, objective),
            (objective, fx),
            (fx, follow),
            (follow, mode),
            (mode, title),
            (title, bubble),
            (bubble, sound),
        ] {
            g.connect((a, 0), (b, 0)).unwrap();
        }

        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());

        // Roundtrip JSON + verify #[serde(default)] compatibility with minimal payloads
        let back = NodeGraph::from_value(&g.to_value()).unwrap();
        assert_eq!(back, g);
        let minimal_sound: NodeKind = serde_json::from_str(r#"{"type":"PlaySound"}"#).unwrap();
        assert_eq!(
            minimal_sound,
            NodeKind::PlaySound {
                sound: String::new(),
                volume: 1.0,
                pitch: 1.0,
            }
        );

        let mut rt = GraphRuntime::new(&g);
        let effects = rt.fire(LogicEvent::Start);
        assert_eq!(
            effects,
            vec![
                LogicEffect::FadeScreen {
                    to_black: 1.0,
                    seconds: 1.2
                },
                LogicEffect::SetObjective {
                    text: "Reach the Whispering Cave".into()
                },
                LogicEffect::SetPostFx {
                    preset: "Moody Horror Cave".into(),
                    intensity: 0.75
                },
                LogicEffect::NpcFollow {
                    npc: "Chloe".into(),
                    follow_player: true
                },
                LogicEffect::SetPlayerMode {
                    mode: "LaneRunner3D".into()
                },
                LogicEffect::ShowTitleCard {
                    title: "The Whispering Cave".into(),
                    subtitle: "Chapter I".into(),
                    seconds: 4.0
                },
                LogicEffect::WorldSpeechBubble {
                    speaker: "Chloe".into(),
                    text: "All right, we are not too far from the cave.".into(),
                    seconds: 3.5
                },
                LogicEffect::PlaySound {
                    sound: "cave_rumble".into(),
                    volume: 0.85,
                    pitch: 1.0,
                },
            ]
        );

        // Verify palette_entries covers every new node type
        let entries = NodeKind::palette_entries();
        assert!(entries.iter().any(|k| matches!(k, NodeKind::FadeScreen { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SetObjective { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SetPostFx { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::NpcFollow { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SetPlayerMode { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::ShowTitleCard { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::WorldSpeechBubble { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::PlaySound { .. })));
    }

    #[test]
    fn story_script_demo_compiles_cleanly_without_overlap_and_executes_branches() {
        let graph = compile_story_to_graph(DEMO_CAVE_STORY, "Chloe")
            .expect("DEMO_CAVE_STORY should compile");
        let diags = graph.validate();
        assert!(
            diags.is_empty(),
            "expected 0 diagnostics from compiled DEMO_CAVE_STORY, got: {diags:#?}"
        );

        // Ensure layout coordinates have zero overlapping node rectangles
        for i in 0..graph.nodes.len() {
            for j in (i + 1)..graph.nodes.len() {
                let a = &graph.nodes[i];
                let b = &graph.nodes[j];
                let overlap_x = (a.pos[0] - b.pos[0]).abs() < 248.0;
                let overlap_y = (a.pos[1] - b.pos[1]).abs() < 110.0;
                assert!(
                    !(overlap_x && overlap_y),
                    "nodes #{} ({:?}) and #{} ({:?}) overlap at {:?} and {:?}",
                    a.id,
                    a.kind.schema().title,
                    b.id,
                    b.kind.schema().title,
                    a.pos,
                    b.pos
                );
            }
        }

        // Execute through intro -> wait -> choice -> ask_cave -> wait -> cave_threshold!
        let mut rt = GraphRuntime::new(&graph);
        let eff0 = rt.fire(LogicEvent::NpcInteract {
            npc: "Chloe".into(),
        });
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::ShowTitleCard { title, .. } if title.contains("Whispering Cave"))));
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::FadeScreen { .. })));
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::SetPostFx { .. })));
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::SwitchCamera { camera } if camera == "wide_forest")));
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::PlaySound { sound, .. } if sound == "cave_rumble")));
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::SetObjective { .. })));
        assert!(eff0.iter().any(|e| matches!(e, LogicEffect::WorldSpeechBubble { speaker, .. } if speaker == "Chloe")));

        // Advance past `#wait 2.5` -> map given + second speech bubble + branching Choice!
        let eff1 = rt.tick(2.6);
        assert!(eff1.iter().any(|e| matches!(e, LogicEffect::GiveItem { item, count: 1 } if item == "minecraft:filled_map")));
        let dlg = rt.pending_dialogue().expect("choice prompt should be active");
        assert_eq!(dlg.choices.len(), 2);

        // Choose option 1 ("Lead the way, Chloe.") -> jumps into enter_cave -> cave_threshold!
        let eff2 = rt.choose(1);
        assert_eq!(rt.vars.get("cave_trust"), Some(&Value::Text("bold".into())));
        assert!(eff2.iter().any(|e| matches!(e, LogicEffect::PlaySound { sound, .. } if sound == "quest_complete")));
        assert!(eff2.iter().any(|e| matches!(e, LogicEffect::NpcFollow { npc, follow_player: true } if npc == "Chloe")));
        assert!(eff2.iter().any(|e| matches!(e, LogicEffect::SwitchCamera { camera } if camera == "cave_mouth")));
    }

    #[test]
    fn story_script_errors_on_unknown_knot_and_supports_all_directives() {
        let bad = "=== start ===\n* [Go nowhere] -> missing_knot\n";
        assert!(compile_story_to_graph(bad, "").is_err());

        let full = r#"
=== start ===
#cutscene CaveIntro
#mode LockedCinematic
~ score = 42
~ seen = true
#give minecraft:torch 4
#sound ui_click 0.5
#npc_follow Chloe false
{ seen == true } -> ending | fallback

=== ending ===
Chloe: "We made it!"

=== fallback ===
Chloe: "Try again."
"#;
        let g = compile_story_to_graph(full, "").expect("full script compiles");
        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());
        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::Start);
        assert!(eff.contains(&LogicEffect::PlayCutscene {
            sequence: "CaveIntro".into()
        }));
        assert!(eff.contains(&LogicEffect::SetPlayerMode {
            mode: "LockedCinematic".into()
        }));
        assert!(eff.contains(&LogicEffect::GiveItem {
            item: "minecraft:torch".into(),
            count: 4
        }));
        assert!(eff.contains(&LogicEffect::PlaySound {
            sound: "ui_click".into(),
            volume: 0.5,
            pitch: 1.0,
        }));
        assert!(eff.contains(&LogicEffect::NpcFollow {
            npc: "Chloe".into(),
            follow_player: false
        }));
        assert!(eff.iter().any(|e| matches!(e, LogicEffect::WorldSpeechBubble { text, .. } if text == "We made it!")));
        assert_eq!(rt.vars.get("score"), Some(&Value::Number(42.0)));
    }

    #[test]
    fn headless_egui_story_panel_and_new_node_inspectors_render_cleanly() {
        let ctx = egui::Context::default();
        let mut source = DEMO_CAVE_STORY.to_string();
        let mut status = String::new();
        let mut graph = NodeGraph::new();
        let mut ids = Vec::new();
        for (i, kind) in NodeKind::palette_entries().into_iter().enumerate() {
            ids.push(graph.add_node([(i % 4) as f32 * 280.0, (i / 4) as f32 * 200.0], kind));
        }

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1440.0, 900.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::Panel::left("story").show(ctx, |ui| {
                let _ = story_script_panel(ui, &mut source, &mut status);
            });
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for &id in &ids {
                        let _ = node_inspector(ui, &mut graph, id);
                    }
                });
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn real_mc_26_3_events_and_actions_execute_and_roundtrip_json() {
        let mut g = NodeGraph::new();

        // Track 1: OnBlockBreak("minecraft:diamond_ore") -> RunMcCommand -> SetBlock -> SummonEntity -> SetGamerule -> SetVanillaHudVisible
        let on_break = g.add_node(
            [0.0, 0.0],
            NodeKind::OnBlockBreak {
                block_filter: "minecraft:diamond_ore".into(),
            },
        );
        let run_cmd = g.add_node(
            [260.0, 0.0],
            NodeKind::RunMcCommand {
                command: "title @a title \"Diamonds!\"".into(),
            },
        );
        let set_blk = g.add_node(
            [520.0, 0.0],
            NodeKind::SetBlock {
                pos: [12, 64, -8],
                block_state: "minecraft:lantern[hanging=true]".into(),
            },
        );
        let summon = g.add_node(
            [780.0, 0.0],
            NodeKind::SummonEntity {
                kind: "minecraft:allay".into(),
                pos: [12.5, 65.0, -7.5],
                custom_name: "Spark".into(),
            },
        );
        let gamerule = g.add_node(
            [1040.0, 0.0],
            NodeKind::SetGamerule {
                rule: "doDaylightCycle".into(),
                value: "false".into(),
            },
        );
        let hud = g.add_node(
            [1300.0, 0.0],
            NodeKind::SetVanillaHudVisible {
                layer: "hotbar".into(),
                visible: false,
            },
        );

        for (a, b) in [
            (on_break, run_cmd),
            (run_cmd, set_blk),
            (set_blk, summon),
            (summon, gamerule),
            (gamerule, hud),
        ] {
            g.connect((a, 0), (b, 0)).unwrap();
        }

        // Track 2: OnBlockPlace("") wildcard -> ShowSubtitle wired from event block output port
        let on_place = g.add_node(
            [0.0, 220.0],
            NodeKind::OnBlockPlace {
                block_filter: String::new(),
            },
        );
        let place_sub = g.add_node(
            [260.0, 220.0],
            NodeKind::ShowSubtitle {
                text: "fallback".into(),
                seconds: 2.0,
            },
        );
        g.connect((on_place, 0), (place_sub, 0)).unwrap();
        g.connect((on_place, 1), (place_sub, 1)).unwrap();

        // Track 3: OnEntityInteract("minecraft:villager") -> ShowSubtitle wired from custom name port 2
        let on_interact = g.add_node(
            [0.0, 420.0],
            NodeKind::OnEntityInteract {
                entity_filter: "minecraft:villager".into(),
            },
        );
        let entity_sub = g.add_node(
            [260.0, 420.0],
            NodeKind::ShowSubtitle {
                text: "fallback".into(),
                seconds: 2.5,
            },
        );
        g.connect((on_interact, 0), (entity_sub, 0)).unwrap();
        g.connect((on_interact, 2), (entity_sub, 1)).unwrap();

        // Graph must validate cleanly with 0 diagnostics
        let diags = g.validate();
        assert!(diags.is_empty(), "expected 0 diagnostics, got: {diags:#?}");

        // Full JSON roundtrip
        let val = g.to_value();
        let back = NodeGraph::from_value(&val).expect("roundtrip real-MC node graph");
        assert_eq!(back, g);

        // Minimal serde default payloads for every new NodeKind
        let min_hud: NodeKind =
            serde_json::from_str(r#"{"type":"SetVanillaHudVisible"}"#).unwrap();
        assert_eq!(
            min_hud,
            NodeKind::SetVanillaHudVisible {
                layer: String::new(),
                visible: true,
            }
        );
        let min_break: NodeKind = serde_json::from_str(r#"{"type":"OnBlockBreak"}"#).unwrap();
        assert_eq!(
            min_break,
            NodeKind::OnBlockBreak {
                block_filter: String::new()
            }
        );

        let mut rt = GraphRuntime::new(&g);

        // Non-matching block break emits nothing
        assert!(
            rt.fire(LogicEvent::BlockBroken {
                block: "minecraft:stone".into(),
                pos: [0, 60, 0],
            })
            .is_empty()
        );

        // Matching diamond_ore break executes the entire real-MC action chain!
        let break_eff = rt.fire(LogicEvent::BlockBroken {
            block: "minecraft:diamond_ore".into(),
            pos: [12, 63, -8],
        });
        assert_eq!(
            break_eff,
            vec![
                LogicEffect::RunMcCommand {
                    command: "title @a title \"Diamonds!\"".into(),
                },
                LogicEffect::SetBlock {
                    pos: [12, 64, -8],
                    block_state: "minecraft:lantern[hanging=true]".into(),
                },
                LogicEffect::SummonEntity {
                    kind: "minecraft:allay".into(),
                    pos: [12.5, 65.0, -7.5],
                    custom_name: "Spark".into(),
                },
                LogicEffect::SetGamerule {
                    rule: "doDaylightCycle".into(),
                    value: "false".into(),
                },
                LogicEffect::SetVanillaHudVisible {
                    layer: "hotbar".into(),
                    visible: false,
                },
            ]
        );

        // Wildcard OnBlockPlace fires on any placed block and forwards block state on port 1
        let place_eff = rt.fire(LogicEvent::BlockPlaced {
            block: "minecraft:oak_stairs[facing=east,half=bottom]".into(),
            pos: [1, 64, 2],
        });
        assert_eq!(
            place_eff,
            vec![LogicEffect::ShowSubtitle {
                text: "minecraft:oak_stairs[facing=east,half=bottom]".into(),
                seconds: 2.0,
            }]
        );

        // Entity interaction fires on villager and ignores sheep
        assert!(
            rt.fire(LogicEvent::EntityInteracted {
                entity: "minecraft:sheep".into(),
                custom_name: String::new(),
            })
            .is_empty()
        );
        let ent_eff = rt.fire(LogicEvent::EntityInteracted {
            entity: "minecraft:villager".into(),
            custom_name: "Blacksmith".into(),
        });
        assert_eq!(
            ent_eff,
            vec![LogicEffect::ShowSubtitle {
                text: "Blacksmith".into(),
                seconds: 2.5,
            }]
        );

        // Palette covers all legacy + real-MC + V8 + PasteSchematic + Phase 4 combat nodes (39 + 21 + 1 + 5 = 66)
        let entries = NodeKind::palette_entries();
        assert_eq!(entries.len(), 66);
        assert!(entries.iter().any(|k| matches!(k, NodeKind::OnBlockBreak { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::OnBlockPlace { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::OnEntityInteract { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::RunMcCommand { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SetBlock { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::PasteSchematic { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SummonEntity { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SetGamerule { .. })));
        assert!(
            entries
                .iter()
                .any(|k| matches!(k, NodeKind::SetVanillaHudVisible { .. }))
        );
    }

    #[test]
    fn paste_schematic_node_emits_logic_effect_and_roundtrips_json() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let paste = g.add_node(
            [260.0, 0.0],
            NodeKind::PasteSchematic {
                schematic: "Stone Archway".into(),
                x: 4,
                y: 64,
                z: -12,
                rotation: 5,
                flip_x: true,
                flip_z: false,
                skip_air: false,
            },
        );
        let done_sub = g.add_node(
            [540.0, 0.0],
            NodeKind::ShowSubtitle {
                text: "Archway pasted!".into(),
                seconds: 2.0,
            },
        );
        g.connect((start, 0), (paste, 0)).unwrap();
        g.connect((paste, 0), (done_sub, 0)).unwrap();

        let diags = g.validate();
        assert!(diags.is_empty(), "expected 0 diagnostics, got: {diags:#?}");

        let roundtripped = NodeGraph::from_value(&g.to_value()).expect("roundtrip graph");
        assert_eq!(roundtripped, g);

        // Minimal serde defaults
        let min_paste: NodeKind = serde_json::from_str(r#"{"type":"PasteSchematic"}"#).unwrap();
        assert_eq!(
            min_paste,
            NodeKind::PasteSchematic {
                schematic: String::new(),
                x: 0,
                y: 0,
                z: 0,
                rotation: 0,
                flip_x: false,
                flip_z: false,
                skip_air: true,
            }
        );

        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::Start);
        assert_eq!(
            eff,
            vec![
                LogicEffect::PasteSchematic {
                    schematic: "Stone Archway".into(),
                    origin: [4, 64, -12],
                    rotation: 1,
                    flip_x: true,
                    flip_z: false,
                    skip_air: false,
                },
                LogicEffect::ShowSubtitle {
                    text: "Archway pasted!".into(),
                    seconds: 2.0,
                },
            ]
        );
    }

    #[test]
    fn real_mc_event_filters_support_short_ids_custom_names_and_data_overrides() {
        let mut g = NodeGraph::new();
        let ev = g.add_node(
            [0.0, 0.0],
            NodeKind::OnEntityInteract {
                entity_filter: "Elder".into(),
            },
        );
        let flag = g.add_node(
            [0.0, 140.0],
            NodeKind::GetVar {
                name: "show_hud".into(),
            },
        );
        let hud = g.add_node(
            [280.0, 0.0],
            NodeKind::SetVanillaHudVisible {
                layer: "all".into(),
                visible: true,
            },
        );
        g.variables.insert("show_hud".into(), Value::Bool(false));
        g.connect((ev, 0), (hud, 0)).unwrap();
        g.connect((flag, 2), (hud, 1)).unwrap(); // Bool output overrides `visible`

        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::EntityInteracted {
            entity: "minecraft:villager".into(),
            custom_name: "Elder".into(),
        });
        assert_eq!(
            eff,
            vec![LogicEffect::SetVanillaHudVisible {
                layer: "all".into(),
                visible: false,
            }]
        );
    }

    #[test]
    fn blackboard_set_reports_change_and_dirty() {
        let mut bb = Blackboard::new();
        assert!(bb.set("gold", Value::Number(10.0)));
        // Setting the identical value reports no change.
        assert!(!bb.set("gold", Value::Number(10.0)));
        assert_eq!(bb.take_changed(), vec!["gold".to_string()]);
        assert!(bb.take_changed().is_empty());

        let total = bb.add_number("gold", 25.0);
        assert!((total - 35.0).abs() < 1e-9);
        assert_eq!(bb.get_number("gold"), 35.0);
        assert_eq!(bb.take_changed(), vec!["gold".to_string()]);

        assert!(bb.set("flag", Value::Bool(true)));
        assert!(bb.get_bool("flag"));
        assert_eq!(bb.get_string("flag"), "true");
        assert_eq!(bb.get("missing"), None);
    }

    #[test]
    fn blackboard_interpolate_vars() {
        let mut bb = Blackboard::new();
        bb.set("gold", Value::Number(120.0));
        bb.set("hero", Value::Text("Alex".into()));
        bb.set("alive", Value::Bool(true));

        let out = bb.interpolate("Hello {var:hero}, gold={var:gold}, hp={stat:hp}, missing={var:none}, alive={var:alive}");
        assert_eq!(out, "Hello Alex, gold=120, hp={stat:hp}, missing=, alive=true");

        // Unclosed placeholder is preserved verbatim.
        assert_eq!(bb.interpolate("raw {var:unclosed"), "raw {var:unclosed");
    }

    #[test]
    fn blackboard_string_bridge_roundtrip_types() {
        let mut src = Blackboard::new();
        src.set("gold", Value::Number(42.5));
        src.set("kills", Value::Number(3.0));
        src.set("has_key", Value::Bool(true));
        src.set("locked", Value::Bool(false));
        src.set("title", Value::Text("Emerald Vale".into()));

        let str_map = src.to_string_map();
        assert_eq!(str_map.get("gold").map(String::as_str), Some("42.5"));
        assert_eq!(str_map.get("kills").map(String::as_str), Some("3"));
        assert_eq!(str_map.get("has_key").map(String::as_str), Some("true"));
        assert_eq!(str_map.get("locked").map(String::as_str), Some("false"));
        assert_eq!(str_map.get("title").map(String::as_str), Some("Emerald Vale"));

        let mut dst = Blackboard::new();
        dst.merge_string_map(&str_map);
        assert_eq!(dst.get("gold"), Some(&Value::Number(42.5)));
        assert_eq!(dst.get("kills"), Some(&Value::Number(3.0)));
        assert_eq!(dst.get("has_key"), Some(&Value::Bool(true)));
        assert_eq!(dst.get("locked"), Some(&Value::Bool(false)));
        assert_eq!(dst.get("title"), Some(&Value::Text("Emerald Vale".into())));
    }

    #[test]
    fn blackboard_json_bridge_and_empty_serde_defaults() {
        let empty: Blackboard = serde_json::from_str("{}").expect("empty blackboard json");
        assert!(empty.vars.is_empty());

        let mut bb = Blackboard::new();
        bb.set("hp", Value::Number(18.5));
        bb.set("cleared", Value::Bool(true));
        bb.set("scene", Value::Text("crypt".into()));

        let json_map = bb.to_json_map();
        let mut restored = Blackboard::new();
        restored.merge_json_map(&json_map);
        assert_eq!(restored.vars, bb.vars);
    }

    #[test]
    fn signal_logic_event_roundtrip_all_variants() {
        use std::collections::BTreeMap;

        let mut custom_payload = BTreeMap::new();
        custom_payload.insert("stage".into(), Value::Number(2.0));
        custom_payload.insert("boss".into(), Value::Text("warden".into()));

        let cases = vec![
            LogicEvent::Start,
            LogicEvent::TriggerEnter {
                zone: "courtyard".into(),
                entity: "player".into(),
            },
            LogicEvent::TriggerExit {
                zone: "courtyard".into(),
                entity: "player".into(),
            },
            LogicEvent::NpcInteract {
                npc: "elder".into(),
            },
            LogicEvent::BlockPlaced {
                block: "minecraft:torch".into(),
                pos: [1, 64, -3],
            },
            LogicEvent::BlockBroken {
                block: "minecraft:diamond_ore".into(),
                pos: [-5, 12, 8],
            },
            LogicEvent::EntityInteracted {
                entity: "minecraft:villager".into(),
                custom_name: "Blacksmith".into(),
            },
            LogicEvent::ItemUsed {
                item: "minecraft:lantern".into(),
            },
            LogicEvent::EntityDamaged {
                entity: "minecraft:zombie".into(),
                amount: 4.5,
                cause: "minecraft:player_attack".into(),
            },
            LogicEvent::EntityDied {
                entity: "minecraft:zombie".into(),
                killer: "Steve".into(),
            },
            LogicEvent::ItemPickedUp {
                item: "minecraft:emerald".into(),
                count: 5,
            },
            LogicEvent::KeyPressed { key: "k".into() },
            LogicEvent::VarChanged {
                name: "gold".into(),
            },
            LogicEvent::QuestUpdated {
                quest: "restless_crypt".into(),
                stage: "completed".into(),
            },
            LogicEvent::SequencerMarker {
                sequence: "crypt_reveal".into(),
                marker: "title_hit".into(),
            },
            LogicEvent::PlayerRespawned,
            LogicEvent::AnimNotify {
                actor: "Steve".into(),
                event_name: "slash_hit".into(),
            },
            LogicEvent::HitboxHit {
                attacker: "Steve".into(),
                target: "Zombie_01".into(),
                damage: 14.5,
            },
            LogicEvent::Custom {
                name: "boss.phase_two".into(),
                payload: custom_payload,
            },
        ];

        for ev in cases {
            let sig = GameSignal::from(ev.clone());
            let back = to_logic_event(&sig).expect("signal should convert back to LogicEvent");
            assert_eq!(back, ev, "roundtrip mismatch for signal {:?}", sig);
        }

        // Empty-name signal yields None
        assert_eq!(
            to_logic_event(&GameSignal::new("", SignalSource::Editor)),
            None
        );
    }

    #[test]
    fn signal_bus_cascade_cap() {
        // 1. Direct emit + drain caps at MAX_CASCADE and caps history at 256.
        let mut bus = SignalBus::new();
        for i in 0..300 {
            bus.emit(
                GameSignal::new(format!("ev_{i}"), SignalSource::Graph)
                    .with("idx", Value::Number(f64::from(i))),
            );
        }
        assert_eq!(bus.history.len(), SignalBus::MAX_HISTORY);
        assert_eq!(bus.history.front().unwrap().name, "ev_44");
        assert_eq!(bus.history.back().unwrap().name, "ev_299");
        let drained = bus.drain();
        assert_eq!(drained.len(), SignalBus::MAX_CASCADE);
        assert!(bus.is_empty());

        // 2. Infinite self-re-emitting cascade stops cleanly at MAX_CASCADE.
        let mut cascade_bus = SignalBus::new();
        cascade_bus.emit(GameSignal::new("loop", SignalSource::Graph));
        let processed = cascade_bus.drain_cascade(|sig| vec![sig]);
        assert_eq!(processed, SignalBus::MAX_CASCADE);
        assert!(cascade_bus.is_empty());
    }

    #[test]
    fn graph_on_custom_event_fires_by_name() {
        let mut g = NodeGraph::new();
        let on_ev = g.add_node(
            [0.0, 0.0],
            NodeKind::OnCustomEvent {
                name: "crypt_gate_opened".into(),
            },
        );
        let sub = g.add_node(
            [260.0, 0.0],
            NodeKind::ShowSubtitle {
                text: "fallback".into(),
                seconds: 2.0,
            },
        );
        g.connect((on_ev, 0), (sub, 0)).unwrap();
        g.connect((on_ev, 1), (sub, 1)).unwrap();
        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());

        let mut rt = GraphRuntime::new(&g);
        assert!(
            rt.fire(LogicEvent::Custom {
                name: "other_event".into(),
                payload: Default::default(),
            })
            .is_empty()
        );
        let eff = rt.fire_signal(&GameSignal::new("crypt_gate_opened", SignalSource::Rpg));
        assert_eq!(
            eff,
            vec![LogicEffect::ShowSubtitle {
                text: "crypt_gate_opened".into(),
                seconds: 2.0,
            }]
        );
    }

    #[test]
    fn graph_on_entity_died_filters_entity() {
        let mut g = NodeGraph::new();
        let on_died = g.add_node(
            [0.0, 0.0],
            NodeKind::OnEntityDied {
                entity_filter: "zombie".into(),
            },
        );
        let sub = g.add_node(
            [260.0, 0.0],
            NodeKind::ShowSubtitle {
                text: "fallback".into(),
                seconds: 3.0,
            },
        );
        g.connect((on_died, 0), (sub, 0)).unwrap();
        g.connect((on_died, 2), (sub, 1)).unwrap(); // killer output -> subtitle text
        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());

        let mut rt = GraphRuntime::new(&g);
        assert!(
            rt.fire(LogicEvent::EntityDied {
                entity: "minecraft:skeleton".into(),
                killer: "Steve".into(),
            })
            .is_empty()
        );
        let eff = rt.fire(LogicEvent::EntityDied {
            entity: "minecraft:zombie".into(),
            killer: "Steve".into(),
        });
        assert_eq!(
            eff,
            vec![LogicEffect::ShowSubtitle {
                text: "Steve".into(),
                seconds: 3.0,
            }]
        );
    }

    #[test]
    fn graph_emit_event_effect() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let emit = g.add_node(
            [240.0, 0.0],
            NodeKind::EmitEvent {
                name: "boss_spawned".into(),
            },
        );
        g.connect((start, 0), (emit, 0)).unwrap();

        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::Start);
        assert_eq!(
            eff,
            vec![LogicEffect::EmitEvent {
                name: "boss_spawned".into(),
                args: Default::default(),
            }]
        );
    }

    #[test]
    fn graph_advance_objective_effect() {
        let mut g = NodeGraph::new();
        let on_died = g.add_node(
            [0.0, 0.0],
            NodeKind::OnEntityDied {
                entity_filter: "zombie_grunt".into(),
            },
        );
        let adv = g.add_node(
            [260.0, 0.0],
            NodeKind::AdvanceObjective {
                quest: "restless_crypt".into(),
                objective: "kill_zombies".into(),
                amount: 1,
            },
        );
        g.connect((on_died, 0), (adv, 0)).unwrap();

        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::EntityDied {
            entity: "zombie_grunt".into(),
            killer: "player".into(),
        });
        assert_eq!(
            eff,
            vec![LogicEffect::AdvanceObjective {
                quest: "restless_crypt".into(),
                objective: "kill_zombies".into(),
                amount: 1,
            }]
        );
    }

    #[test]
    fn old_graph_json_without_new_nodes_loads() {
        let legacy_json = r#"{
            "nodes": [
                { "id": 1, "pos": [0.0, 0.0], "kind": { "type": "OnStart" } },
                { "id": 2, "pos": [240.0, 0.0], "kind": { "type": "ShowSubtitle", "text": "Legacy Hello", "seconds": 2.5 } }
            ],
            "links": [
                { "from": [1, 0], "to": [2, 0] }
            ],
            "variables": {
                "score": { "type": "Number", "value": 7.0 }
            }
        }"#;
        let g: NodeGraph = serde_json::from_str(legacy_json).expect("legacy graph should parse");
        assert!(g.validate().is_empty());
        let mut rt = GraphRuntime::new(&g);
        assert_eq!(rt.export_vars().get("score"), Some(&Value::Number(7.0)));
        let eff = rt.fire(LogicEvent::Start);
        assert_eq!(
            eff,
            vec![LogicEffect::ShowSubtitle {
                text: "Legacy Hello".into(),
                seconds: 2.5,
            }]
        );
    }

    #[test]
    fn graph_v8_actions_math_blackboard_and_random_chance() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let get_base = g.add_node(
            [0.0, 140.0],
            NodeKind::GetVar {
                name: "base_dmg".into(),
            },
        );
        let math = g.add_node(
            [220.0, 140.0],
            NodeKind::MathOp {
                op: MathOperator::Mul,
                a: 0.0,
                b: -2.0,
            },
        );
        let mod_stat = g.add_node(
            [240.0, 0.0],
            NodeKind::ModifyStat {
                target: "player".into(),
                stat: "hp".into(),
                delta: 0.0,
            },
        );
        let chance = g.add_node([480.0, 0.0], NodeKind::RandomChance { p: 1.0 });
        let start_q = g.add_node(
            [720.0, -40.0],
            NodeKind::StartQuest {
                quest: "restless_crypt".into(),
            },
        );
        let spawn = g.add_node(
            [960.0, -40.0],
            NodeKind::SpawnPrefab {
                prefab: "zombie_grunt".into(),
                pos: [10.0, 64.0, -5.0],
            },
        );
        let scene = g.add_node(
            [1200.0, -40.0],
            NodeKind::LoadScene {
                scene: "crypt".into(),
                spawn: "entry".into(),
            },
        );
        let save = g.add_node([1440.0, -40.0], NodeKind::SaveGame { slot: 1 });
        let load = g.add_node([1680.0, -40.0], NodeKind::LoadGame { slot: 1 });
        let item = g.add_node(
            [1920.0, -40.0],
            NodeKind::GiveCustomItem {
                item: "ancient_relic".into(),
                count: 2,
            },
        );

        g.connect((get_base, 1), (math, 0)).unwrap();
        g.connect((math, 0), (mod_stat, 1)).unwrap();
        for (a, b) in [
            (start, mod_stat),
            (mod_stat, chance),
            (chance, start_q),
            (start_q, spawn),
            (spawn, scene),
            (scene, save),
            (save, load),
            (load, item),
        ] {
            g.connect((a, 0), (b, 0)).unwrap();
        }
        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());

        let mut bb = Blackboard::new();
        bb.set("base_dmg", Value::Number(7.5));

        let mut rt = GraphRuntime::new(&g);
        rt.bind_blackboard(&bb);
        let eff = rt.fire(LogicEvent::Start);
        assert_eq!(
            eff,
            vec![
                LogicEffect::ModifyStat {
                    target: "player".into(),
                    stat: "hp".into(),
                    delta: -15.0,
                },
                LogicEffect::StartQuest {
                    quest: "restless_crypt".into(),
                },
                LogicEffect::SpawnPrefab {
                    prefab: "zombie_grunt".into(),
                    pos: [10.0, 64.0, -5.0],
                },
                LogicEffect::LoadScene {
                    scene: "crypt".into(),
                    spawn: "entry".into(),
                },
                LogicEffect::SaveGame { slot: 1 },
                LogicEffect::LoadGame { slot: 1 },
                LogicEffect::GiveCustomItem {
                    item: "ancient_relic".into(),
                    count: 2,
                },
            ]
        );
    }

    #[test]
    fn phase4_combat_nodes_serde_legacy_compat_and_headless_ui() {
        // Legacy PlayAnimation JSON (without blend_in / looping) deserializes cleanly
        let legacy_play: NodeKind =
            serde_json::from_str(r#"{"type":"PlayAnimation","actor":"Steve","clip":"wave"}"#)
                .expect("legacy PlayAnimation deserializes");
        assert_eq!(
            legacy_play,
            NodeKind::PlayAnimation {
                actor: "Steve".into(),
                clip: "wave".into(),
                blend_in: DEFAULT_ANIM_BLEND_IN,
                looping: false,
            }
        );

        // Minimal payloads for all 5 new Phase 4 NodeKinds
        let min_trigger: NodeKind = serde_json::from_str(r#"{"type":"TriggerAction"}"#).unwrap();
        assert_eq!(
            min_trigger,
            NodeKind::TriggerAction {
                actor: String::new(),
                action: String::new(),
            }
        );
        let min_moveset: NodeKind = serde_json::from_str(r#"{"type":"SetMoveset"}"#).unwrap();
        assert_eq!(
            min_moveset,
            NodeKind::SetMoveset {
                actor: String::new(),
                moveset: String::new(),
            }
        );
        let min_notify: NodeKind = serde_json::from_str(r#"{"type":"OnAnimNotify"}"#).unwrap();
        assert_eq!(
            min_notify,
            NodeKind::OnAnimNotify {
                actor: String::new(),
                event_name: String::new(),
            }
        );
        assert!(min_notify.is_event());
        let min_hit: NodeKind = serde_json::from_str(r#"{"type":"OnHitboxHit"}"#).unwrap();
        assert_eq!(
            min_hit,
            NodeKind::OnHitboxHit {
                actor: String::new(),
            }
        );
        assert!(min_hit.is_event());
        let min_window: NodeKind = serde_json::from_str(r#"{"type":"IsInAnimWindow"}"#).unwrap();
        assert_eq!(
            min_window,
            NodeKind::IsInAnimWindow {
                actor: String::new(),
                window_kind: "cancel".into(),
            }
        );

        // Legacy LogicEffect::PlayAnimation JSON deserializes with defaults
        let legacy_eff: LogicEffect =
            serde_json::from_str(r#"{"type":"PlayAnimation","actor":"Steve","clip":"wave"}"#)
                .expect("legacy LogicEffect::PlayAnimation deserializes");
        assert_eq!(
            legacy_eff,
            LogicEffect::PlayAnimation {
                actor: "Steve".into(),
                clip: "wave".into(),
                blend_in: DEFAULT_ANIM_BLEND_IN,
                looping: false,
            }
        );

        // Palette contains all 5 new Phase 4 nodes
        let entries = NodeKind::palette_entries();
        assert!(entries.iter().any(|k| matches!(k, NodeKind::TriggerAction { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::SetMoveset { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::OnAnimNotify { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::OnHitboxHit { .. })));
        assert!(entries.iter().any(|k| matches!(k, NodeKind::IsInAnimWindow { .. })));

        // Build a complete Phase 4 graph, validate with 0 diagnostics, round-trip JSON, and render in headless egui
        let mut g = NodeGraph::new();
        let on_notify = g.add_node(
            [0.0, 0.0],
            NodeKind::OnAnimNotify {
                actor: "player".into(),
                event_name: "combo_open".into(),
            },
        );
        let in_win = g.add_node(
            [260.0, 0.0],
            NodeKind::IsInAnimWindow {
                actor: "player".into(),
                window_kind: "cancel".into(),
            },
        );
        let trigger = g.add_node(
            [520.0, -60.0],
            NodeKind::TriggerAction {
                actor: "player".into(),
                action: "heavy_slash".into(),
            },
        );
        let set_ms = g.add_node(
            [520.0, 100.0],
            NodeKind::SetMoveset {
                actor: "player".into(),
                moveset: "greatsword".into(),
            },
        );
        let play = g.add_node(
            [780.0, 100.0],
            NodeKind::PlayAnimation {
                actor: "player".into(),
                clip: "idle_ready".into(),
                blend_in: 0.2,
                looping: true,
            },
        );
        let on_hit = g.add_node(
            [0.0, 260.0],
            NodeKind::OnHitboxHit {
                actor: "player".into(),
            },
        );
        let hit_sub = g.add_node(
            [260.0, 260.0],
            NodeKind::ShowSubtitle {
                text: "hit".into(),
                seconds: 1.5,
            },
        );

        g.connect((on_notify, 0), (in_win, 0)).unwrap();
        g.connect((in_win, 0), (trigger, 0)).unwrap();
        g.connect((in_win, 1), (set_ms, 0)).unwrap();
        g.connect((set_ms, 0), (play, 0)).unwrap();
        g.connect((on_hit, 0), (hit_sub, 0)).unwrap();
        g.connect((on_hit, 1), (hit_sub, 1)).unwrap();

        let diags = g.validate();
        assert!(diags.is_empty(), "expected 0 diagnostics, got: {diags:#?}");

        let back = NodeGraph::from_value(&g.to_value()).expect("roundtrip Phase 4 graph");
        assert_eq!(back, g);

        let ctx = egui::Context::default();
        let mut state = NodeEditorState::default();
        state.select_only(in_win);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1440.0, 860.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = node_editor(ui, &mut g, &mut state, &[on_notify, in_win, trigger]);
            });
            egui::Panel::right("phase4_inspector").show(ctx, |ui| {
                for id in [on_notify, in_win, trigger, set_ms, play, on_hit] {
                    let _ = node_inspector(ui, &mut g, id);
                }
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn phase4_play_animation_trigger_action_and_set_moveset_effects() {
        let mut g = NodeGraph::new();
        let start = g.add_node([0.0, 0.0], NodeKind::OnStart);
        let set_ms = g.add_node(
            [240.0, 0.0],
            NodeKind::SetMoveset {
                actor: "Steve".into(),
                moveset: "katana_fighter".into(),
            },
        );
        let play = g.add_node(
            [480.0, 0.0],
            NodeKind::PlayAnimation {
                actor: "Steve".into(),
                clip: "combat_stance".into(),
                blend_in: 0.25,
                looping: true,
            },
        );
        let trig = g.add_node(
            [720.0, 0.0],
            NodeKind::TriggerAction {
                actor: "Steve".into(),
                action: "iaijutsu_draw".into(),
            },
        );
        g.connect((start, 0), (set_ms, 0)).unwrap();
        g.connect((set_ms, 0), (play, 0)).unwrap();
        g.connect((play, 0), (trig, 0)).unwrap();
        assert!(g.validate().is_empty());

        let mut rt = GraphRuntime::new(&g);
        let eff = rt.fire(LogicEvent::Start);
        assert_eq!(
            eff,
            vec![
                LogicEffect::SetMoveset {
                    actor: "Steve".into(),
                    moveset: "katana_fighter".into(),
                },
                LogicEffect::PlayAnimation {
                    actor: "Steve".into(),
                    clip: "combat_stance".into(),
                    blend_in: 0.25,
                    looping: true,
                },
                LogicEffect::TriggerAction {
                    actor: "Steve".into(),
                    action: "iaijutsu_draw".into(),
                },
            ]
        );
    }

    #[test]
    fn phase4_on_anim_notify_exact_and_wildcard_matching() {
        let mut g = NodeGraph::new();
        // Exact actor + exact event_name
        let exact = g.add_node(
            [0.0, 0.0],
            NodeKind::OnAnimNotify {
                actor: "Steve".into(),
                event_name: "footstep_left".into(),
            },
        );
        let exact_sfx = g.add_node(
            [260.0, 0.0],
            NodeKind::PlaySound {
                sound: "step_stone".into(),
                volume: 0.8,
                pitch: 1.0,
            },
        );
        g.connect((exact, 0), (exact_sfx, 0)).unwrap();

        // Wildcard actor + specific event_name, forwarding actor to TriggerAction & event to ShowSubtitle
        let any_actor = g.add_node(
            [0.0, 180.0],
            NodeKind::OnAnimNotify {
                actor: String::new(),
                event_name: "spawn_vfx".into(),
            },
        );
        let vfx_trigger = g.add_node(
            [260.0, 180.0],
            NodeKind::TriggerAction {
                actor: "fallback".into(),
                action: "spark_burst".into(),
            },
        );
        let vfx_sub = g.add_node(
            [520.0, 180.0],
            NodeKind::ShowSubtitle {
                text: "fallback".into(),
                seconds: 1.0,
            },
        );
        g.connect((any_actor, 0), (vfx_trigger, 0)).unwrap();
        g.connect((any_actor, 1), (vfx_trigger, 1)).unwrap(); // actor -> TriggerAction.actor
        g.connect((vfx_trigger, 0), (vfx_sub, 0)).unwrap();
        g.connect((any_actor, 2), (vfx_sub, 1)).unwrap(); // event -> ShowSubtitle.text

        // Specific actor + wildcard event_name
        let any_event = g.add_node(
            [0.0, 360.0],
            NodeKind::OnAnimNotify {
                actor: "Boss".into(),
                event_name: String::new(),
            },
        );
        let boss_sub = g.add_node(
            [260.0, 360.0],
            NodeKind::ShowSubtitle {
                text: "boss".into(),
                seconds: 2.0,
            },
        );
        g.connect((any_event, 0), (boss_sub, 0)).unwrap();
        g.connect((any_event, 2), (boss_sub, 1)).unwrap();

        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());
        let mut rt = GraphRuntime::new(&g);

        // Non-matching actor/event fires nothing
        assert!(
            rt.fire(LogicEvent::AnimNotify {
                actor: "Alex".into(),
                event_name: "footstep_left".into(),
            })
            .is_empty()
        );

        // Exact match fires Steve/footstep_left
        let eff1 = rt.fire(LogicEvent::AnimNotify {
            actor: "Steve".into(),
            event_name: "footstep_left".into(),
        });
        assert_eq!(
            eff1,
            vec![LogicEffect::PlaySound {
                sound: "step_stone".into(),
                volume: 0.8,
                pitch: 1.0,
            }]
        );

        // Wildcard actor matches Alex/spawn_vfx and forwards actor + event_name outputs
        let eff2 = rt.fire(LogicEvent::AnimNotify {
            actor: "Alex".into(),
            event_name: "spawn_vfx".into(),
        });
        assert_eq!(
            eff2,
            vec![
                LogicEffect::TriggerAction {
                    actor: "Alex".into(),
                    action: "spark_burst".into(),
                },
                LogicEffect::ShowSubtitle {
                    text: "spawn_vfx".into(),
                    seconds: 1.0,
                },
            ]
        );

        // Wildcard event_name matches Boss/roar via SignalBus too
        let eff3 = rt.fire_signal(
            &GameSignal::new(signal_names::ANIM_NOTIFY, SignalSource::Sequencer)
                .with("actor", Value::Entity("Boss".into()))
                .with("event_name", Value::Text("roar".into())),
        );
        assert_eq!(
            eff3,
            vec![LogicEffect::ShowSubtitle {
                text: "roar".into(),
                seconds: 2.0,
            }]
        );
    }

    #[test]
    fn phase4_on_hitbox_hit_filters_and_forwards_target_and_damage() {
        let mut g = NodeGraph::new();
        let on_hit = g.add_node(
            [0.0, 0.0],
            NodeKind::OnHitboxHit {
                actor: "Steve".into(),
            },
        );
        let react = g.add_node(
            [260.0, 0.0],
            NodeKind::PlayAnimation {
                actor: "fallback".into(),
                clip: "hit_stagger".into(),
                blend_in: 0.05,
                looping: false,
            },
        );
        let dmg_stat = g.add_node(
            [520.0, 0.0],
            NodeKind::ModifyStat {
                target: "enemy".into(),
                stat: "damage_taken".into(),
                delta: 0.0,
            },
        );
        let sub = g.add_node(
            [780.0, 0.0],
            NodeKind::ShowSubtitle {
                text: "fallback".into(),
                seconds: 1.5,
            },
        );
        g.connect((on_hit, 0), (react, 0)).unwrap();
        g.connect((on_hit, 1), (react, 1)).unwrap(); // target -> PlayAnimation.actor
        g.connect((react, 0), (dmg_stat, 0)).unwrap();
        g.connect((on_hit, 2), (dmg_stat, 1)).unwrap(); // damage -> ModifyStat.delta
        g.connect((dmg_stat, 0), (sub, 0)).unwrap();
        g.connect((on_hit, 1), (sub, 1)).unwrap(); // target -> ShowSubtitle.text

        // Wildcard attacker listener
        let any_hit = g.add_node(
            [0.0, 220.0],
            NodeKind::OnHitboxHit {
                actor: String::new(),
            },
        );
        let any_sfx = g.add_node(
            [260.0, 220.0],
            NodeKind::PlaySound {
                sound: "hit_clang".into(),
                volume: 1.0,
                pitch: 1.0,
            },
        );
        g.connect((any_hit, 0), (any_sfx, 0)).unwrap();

        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());
        let mut rt = GraphRuntime::new(&g);

        // Hit from other attacker fires ONLY wildcard node
        let other_eff = rt.fire(LogicEvent::HitboxHit {
            attacker: "Goblin".into(),
            target: "Steve".into(),
            damage: 6.0,
        });
        assert_eq!(
            other_eff,
            vec![LogicEffect::PlaySound {
                sound: "hit_clang".into(),
                volume: 1.0,
                pitch: 1.0,
            }]
        );

        // Hit from Steve fires both Steve's node (with target + damage forwarded) and wildcard node
        let steve_eff = rt.fire(LogicEvent::HitboxHit {
            attacker: "Steve".into(),
            target: "Warden_Boss".into(),
            damage: 22.5,
        });
        assert_eq!(
            steve_eff,
            vec![
                LogicEffect::PlayAnimation {
                    actor: "Warden_Boss".into(),
                    clip: "hit_stagger".into(),
                    blend_in: 0.05,
                    looping: false,
                },
                LogicEffect::ModifyStat {
                    target: "enemy".into(),
                    stat: "damage_taken".into(),
                    delta: 22.5,
                },
                LogicEffect::ShowSubtitle {
                    text: "Warden_Boss".into(),
                    seconds: 1.5,
                },
                LogicEffect::PlaySound {
                    sound: "hit_clang".into(),
                    volume: 1.0,
                    pitch: 1.0,
                },
            ]
        );
    }

    #[test]
    fn phase4_is_in_anim_window_branches_true_and_false() {
        let mut g = NodeGraph::new();
        let on_key = g.add_node(
            [0.0, 0.0],
            NodeKind::OnKeyPressed { key: "j".into() },
        );
        let check_cancel = g.add_node(
            [240.0, 0.0],
            NodeKind::IsInAnimWindow {
                actor: "player".into(),
                window_kind: "cancel".into(),
            },
        );
        let combo_next = g.add_node(
            [520.0, -60.0],
            NodeKind::TriggerAction {
                actor: "player".into(),
                action: "combo_finisher".into(),
            },
        );
        let locked_sub = g.add_node(
            [520.0, 80.0],
            NodeKind::ShowSubtitle {
                text: "not_cancelable".into(),
                seconds: 1.0,
            },
        );
        g.connect((on_key, 0), (check_cancel, 0)).unwrap();
        g.connect((check_cancel, 0), (combo_next, 0)).unwrap();
        g.connect((check_cancel, 1), (locked_sub, 0)).unwrap();

        assert!(g.validate().is_empty(), "diags: {:?}", g.validate());
        let mut rt = GraphRuntime::new(&g);

        // 1. No active windows -> takes FALSE branch
        let eff_false_1 = rt.fire(LogicEvent::KeyPressed { key: "j".into() });
        assert_eq!(
            eff_false_1,
            vec![LogicEffect::ShowSubtitle {
                text: "not_cancelable".into(),
                seconds: 1.0,
            }]
        );
        assert!(!rt.is_actor_in_window("player", "cancel"));

        // 2. Different window active ("hitbox", "parry") -> still takes FALSE branch for "cancel"
        rt.set_actor_anim_windows("player", ["hitbox".to_string(), "parry".to_string()]);
        assert!(rt.is_actor_in_window("player", "hitbox"));
        assert!(rt.is_actor_in_window("player", "PARRY"));
        assert!(!rt.is_actor_in_window("player", "cancel"));
        let eff_false_2 = rt.fire(LogicEvent::KeyPressed { key: "j".into() });
        assert_eq!(
            eff_false_2,
            vec![LogicEffect::ShowSubtitle {
                text: "not_cancelable".into(),
                seconds: 1.0,
            }]
        );

        // 3. Cancel window active -> takes TRUE branch!
        rt.set_actor_anim_windows(
            "player",
            ["cancel".to_string(), "invulnerable".to_string(), "guard".to_string()],
        );
        assert!(rt.is_actor_in_window("player", "cancel"));
        assert!(rt.is_actor_in_window("player", "invulnerable"));
        assert!(rt.is_actor_in_window("player", "guard"));
        let eff_true = rt.fire(LogicEvent::KeyPressed { key: "j".into() });
        assert_eq!(
            eff_true,
            vec![LogicEffect::TriggerAction {
                actor: "player".into(),
                action: "combo_finisher".into(),
            }]
        );

        // 4. Clearing windows reverts back to FALSE branch
        rt.set_actor_anim_windows("player", std::iter::empty());
        assert!(!rt.is_actor_in_window("player", "cancel"));
        let eff_cleared = rt.fire(LogicEvent::KeyPressed { key: "j".into() });
        assert_eq!(
            eff_cleared,
            vec![LogicEffect::ShowSubtitle {
                text: "not_cancelable".into(),
                seconds: 1.0,
            }]
        );
    }
}
