//! Visual node graph for NPC dialogue, triggers, and game logic:
//! - [`graph`]: serializable [`NodeGraph`], [`NodeKind`] schema, validation, and [`demo_graph`].
//! - [`runtime`]: pure deterministic [`GraphRuntime`] with [`LogicEvent`] and [`LogicEffect`].
//! - [`editor`]: `egui 0.38` visual node-graph editor widget ([`node_editor`]) and [`node_inspector`].

pub mod editor;
pub mod graph;
pub mod runtime;

pub use editor::{NodeEditorResponse, NodeEditorState, node_editor, node_inspector};
pub use graph::{
    CompareOp, Diagnostic, DiagnosticSeverity, EXTENSION_KEY, Link, Node, NodeCategory, NodeGraph,
    NodeId, NodeKind, NodeSchema, PortKind, PortSpec, Value, demo_graph,
};
pub use runtime::{
    DEFAULT_MAX_STEPS_PER_TICK, DEFAULT_TRAIL_SECONDS, DialogueView, GraphRuntime, LogicEffect,
    LogicEvent,
};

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
}
