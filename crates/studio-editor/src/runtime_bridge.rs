//! Unified V8 Runtime Bridge — single reactive spine connecting Horizon hooks, `SignalBus`,
//! `Blackboard`, Visual Node Graph (`studio-logic`), Rhai Scripts (`studio-scripting`),
//! Declarative Behaviors & RPG Runtime (`studio-gameplay`), Non-Destructive `CutscenePlayer`
//! (`studio-timeline`), In-Project `SceneRegistry` (`studio-world`), Play-in-Editor snapshot &
//! world-change journal (`play_session`), and Universal `EditHistory` (`edit_history`).

use crate::edit_history::UndoKind;
use crate::play_session::{PLAY_SUMMON_TAG, PlaySessionSnapshot};
use crate::ui::pose_library;
use crate::ui::{
    ActiveNpcMove, StudioCommand, StudioRuntimeMode, StudioState, ViewportCameraBinding,
};
use glam::{IVec3, Vec3};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use studio_cinematics::{PostFxPreset, PostFxStack};
use studio_gameplay::{
    BehaviorAction, BehaviorContext, CameraOverrideMode, GameEvent, PlayerControllerMode,
    PrefabVisual, QuestOutcome, QuestSignal, RpgCommand, RpgOutcome, RpgSession, SaveSlot,
    SpeechBubbleState, TitleCardState, read_slot, save_path, write_slot,
};
use studio_logic::{
    DEFAULT_ANIM_BLEND_IN, GameSignal, LogicEffect, LogicEvent, SignalSource, Value, signal_names,
    to_logic_event,
};
use studio_scripting::ScriptEffect;
use studio_timeline::{
    ActorAnimController, AnimNotifyKind, AnimWindowKind, AnimationClip, BoneId, CameraPose,
    Interpolation, RigTrack, SequencerDoc, SequencerEvent, SequencerEventKind, hitbox_overlaps_aabb,
};
use studio_world::BlockStateSpec;

/// Active Play Mode combat hitbox exposed each frame by [`tick_play_mode_anim_controllers`]
/// for `studio-engine` world-space hit detection and debug visualization.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayActiveHitbox {
    pub actor: String,
    pub window_id: u64,
    pub bone: String,
    pub bone_world_matrix: glam::Mat4,
    pub offset: [f32; 3],
    pub half_extents: [f32; 3],
    pub damage: f32,
    pub knockback: [f32; 3],
    pub hitstop_s: f32,
}

/// Default toast display lifetime in seconds.
const DEFAULT_TOAST_SECONDS: f32 = 4.2;

/// Cooldown after a portal transition so the player does not immediately re-trigger a return portal.
const PORTAL_COOLDOWN_S: f32 = 1.8;

// ── 1. Unified Signal Dispatch & Cascade Engine ──────────────────────────────

/// Pushes a [`GameSignal`] onto `state.signal_bus` and drains the resulting reactive cascade
/// across `Blackboard`, Visual Node Graph, Rhai Scripts, Declarative Behaviors, and `RpgSession`.
/// Cascade depth is strictly bounded by [`SignalBus::MAX_CASCADE`] to prevent infinite loops.
pub fn dispatch_signal(state: &mut StudioState, signal: GameSignal) {
    state.signal_bus.emit(signal);
    drain_signal_bus(state);
}

/// Convenience wrapper converting a legacy/Horizon [`LogicEvent`] into a [`GameSignal`] and
/// running the full unified V8 dispatch pipeline.
pub fn dispatch_logic_event(state: &mut StudioState, event: LogicEvent) {
    let signal = GameSignal::from(event);
    dispatch_signal(state, signal);
}

/// Drains all queued signals on `state.signal_bus` up to [`SignalBus::MAX_CASCADE`] steps.
pub fn drain_signal_bus(state: &mut StudioState) {
    let mut steps = 0usize;
    while let Some(sig) = state.signal_bus.pop_capped(&mut steps) {
        log_signal(state, &sig);

        // 1. Visual Node Graph (`studio-logic`)
        state.logic_runtime.bind_blackboard(&state.blackboard);
        let graph_effects = state.logic_runtime.fire_signal(&sig);
        sync_graph_vars_to_blackboard(state);
        apply_effects(state, graph_effects);

        // 2. Embedded Rhai Scripting (`studio-scripting`)
        if state.scripts.has_any_event_handler() {
            let bb_strings = state.blackboard.to_string_map();
            state.scripts.import_vars(&bb_strings);
            let mut script_effs = run_rhai_for_signal(state, &sig);
            let exported = state.scripts.export_vars();
            state.blackboard.merge_string_map(&exported);
            emit_blackboard_var_changes(state);
            if !script_effs.is_empty() {
                let drained = std::mem::take(&mut script_effs);
                apply_script_effects(state, drained);
            }
        }

        // 3. Declarative Gameplay Behaviors (`studio-gameplay::BehaviorRegistry`)
        if let Some(game_ev) = signal_to_game_event(&sig) {
            dispatch_behavior_event(state, game_ev);
        }

        // 4. Data-Driven RPG Session (`studio-gameplay::RpgSession`)
        if state.rpg_session.is_some() {
            handle_signal_in_rpg(state, &sig);
        }
    }
}

fn log_signal(state: &mut StudioState, sig: &GameSignal) {
    if sig.name == signal_names::VAR_CHANGED {
        return;
    }
    let summary = if sig.args.is_empty() {
        format!("[signal] {}", sig.name)
    } else {
        let preview: Vec<String> = sig
            .args
            .iter()
            .take(3)
            .map(|(k, v)| format!("{k}={}", v.as_text()))
            .collect();
        format!("[signal] {} ({})", sig.name, preview.join(", "))
    };
    state.push_event_log(summary);
}

fn sync_graph_vars_to_blackboard(state: &mut StudioState) {
    let pairs: Vec<(String, Value)> = state
        .logic_runtime
        .export_vars()
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (k, v) in pairs {
        state.blackboard.set(k, v);
    }
    emit_blackboard_var_changes(state);
}

fn emit_blackboard_var_changes(state: &mut StudioState) {
    let changed = state.blackboard.take_changed();
    for name in changed {
        state.signal_bus.emit(
            GameSignal::new(signal_names::VAR_CHANGED, SignalSource::Graph)
                .with("name", Value::Text(name)),
        );
    }
}

fn run_rhai_for_signal(state: &mut StudioState, sig: &GameSignal) -> Vec<ScriptEffect> {
    let mut out = Vec::new();
    let str_args = sig.to_string_args();

    // Generic V8 callback `on_event(name, args_map)`
    out.extend(state.scripts.call_on_event(&sig.name, &str_args));

    // Preserve backwards compatibility with legacy named Rhai lifecycle hooks
    if let Some(ev) = to_logic_event(sig) {
        let legacy = match ev {
            LogicEvent::Start => state.scripts.call_on_start(),
            LogicEvent::TriggerEnter { ref zone, .. } => {
                let suppress_legacy = state.active_logic_dialogue.is_some();
                state
                    .scripts
                    .call_on_trigger_enter(zone)
                    .into_iter()
                    .filter(|e| !(suppress_legacy && matches!(e, ScriptEffect::ShowDialogue(_))))
                    .collect()
            }
            LogicEvent::BlockBroken { ref block, pos } => {
                state
                    .scripts
                    .call_on_block_break(block, pos[0], pos[1], pos[2])
            }
            LogicEvent::BlockPlaced { ref block, pos } => {
                state
                    .scripts
                    .call_on_block_place(block, pos[0], pos[1], pos[2])
            }
            LogicEvent::EntityInteracted {
                ref entity,
                ref custom_name,
            } => state.scripts.call_on_entity_interact(entity, custom_name),
            LogicEvent::NpcInteract { ref npc } => state.scripts.call_on_entity_interact(npc, npc),
            _ => Vec::new(),
        };
        out.extend(legacy);
    }
    out
}

fn signal_to_game_event(sig: &GameSignal) -> Option<GameEvent> {
    match sig.name.as_str() {
        signal_names::BLOCK_PLACED => Some(GameEvent::BlockPlaced {
            pos: [
                sig.arg_i64("x") as i32,
                sig.arg_i64("y") as i32,
                sig.arg_i64("z") as i32,
            ],
            state: sig.arg_str("block"),
        }),
        signal_names::BLOCK_BROKEN => Some(GameEvent::BlockBroken {
            pos: [
                sig.arg_i64("x") as i32,
                sig.arg_i64("y") as i32,
                sig.arg_i64("z") as i32,
            ],
            state: sig.arg_str("block"),
        }),
        signal_names::ITEM_USED => Some(GameEvent::ItemUsed {
            item: sig.arg_str("item"),
        }),
        signal_names::ITEM_PICKED_UP => Some(GameEvent::ItemPickedUp {
            item: sig.arg_str("item"),
            count: sig.arg_i64("count").max(1) as u32,
        }),
        signal_names::NPC_INTERACT => Some(GameEvent::NpcInteract {
            npc: sig.arg_str("npc"),
        }),
        signal_names::ENTITY_INTERACT => {
            let custom = sig.arg_str("custom_name");
            let entity = sig.arg_str("entity");
            Some(GameEvent::NpcInteract {
                npc: if custom.is_empty() { entity } else { custom },
            })
        }
        signal_names::ZONE_ENTER => Some(GameEvent::EnterZone {
            zone: sig.arg_str("zone"),
        }),
        signal_names::ENTITY_DAMAGED => Some(GameEvent::Damage {
            amount: sig.arg_f64("amount") as f32,
            cause: sig.arg_str("cause"),
        }),
        signal_names::ENTITY_DIED => Some(GameEvent::EntityDied {
            entity: sig.arg_str("entity"),
            killer: sig.arg_str("killer"),
        }),
        other if other != signal_names::START && other != signal_names::VAR_CHANGED => {
            Some(GameEvent::Custom {
                name: other.to_string(),
                payload: sig.to_string_args(),
            })
        }
        _ => None,
    }
}

/// Evaluates declarative [`studio_gameplay::BehaviorRegistry`] rules with live Blackboard + RPG context.
pub fn dispatch_behavior_event(state: &mut StudioState, event: GameEvent) {
    let ev_kind = event.kind();
    if !state
        .behaviors
        .behaviors
        .iter()
        .any(|b| b.enabled && b.trigger == ev_kind)
    {
        return;
    }
    let flags = state.blackboard.to_string_map();
    let (stats, quest_states, items, player_health) = if let Some(sess) = &state.rpg_session {
        let mut item_counts = BTreeMap::new();
        for stack in &sess.inventory.slots {
            *item_counts.entry(stack.item.clone()).or_insert(0u32) += stack.count;
        }
        let hp = sess.player.values.get("hp").copied().map(|v| v as f32);
        (
            sess.player.values.clone(),
            sess.quests.status_map(),
            item_counts,
            hp,
        )
    } else {
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), None)
    };
    let ctx = BehaviorContext {
        rules: Some(&state.game_rules),
        player_health,
        flags,
        stats,
        quest_states,
        items,
    };
    let actions = state.behaviors.dispatch(&event, &ctx);
    if !actions.is_empty() {
        apply_behavior_actions(state, actions);
    }
}

fn handle_signal_in_rpg(state: &mut StudioState, sig: &GameSignal) {
    // Check if an entity damage/death signal maps to a live spawned RPG agent (`<prefab>#<id>`).
    if sig.name == signal_names::ENTITY_DAMAGED {
        let ent = sig.arg_str("entity");
        let amount = sig.arg_f64("amount");
        if let Some(agent_id) = match_agent_id(state, &ent) {
            apply_rpg_command(
                state,
                RpgCommand::DamageAgent {
                    id: agent_id,
                    amount,
                },
            );
            return;
        }
    }
    if sig.name == signal_names::ENTITY_DIED {
        let ent = sig.arg_str("entity");
        if let Some(agent_id) = match_agent_id(state, &ent) {
            apply_rpg_command(
                state,
                RpgCommand::DamageAgent {
                    id: agent_id,
                    amount: 100_000.0,
                },
            );
            return;
        }
    }

    // Check if player interacted with a shopkeeper/quest-giver prefab custom name
    if sig.name == signal_names::ENTITY_INTERACT || sig.name == signal_names::NPC_INTERACT {
        let who = if !sig.arg_str("custom_name").is_empty() {
            sig.arg_str("custom_name")
        } else if !sig.arg_str("npc").is_empty() {
            sig.arg_str("npc")
        } else {
            sig.arg_str("entity")
        };
        if !who.is_empty() {
            // Interacting with a shopkeeper NPC (e.g. "Village Apothecary") opens the RPG Shop UI!
            let lower = who.to_ascii_lowercase();
            if (lower.contains("apothecary") || lower.contains("merchant") || lower.contains("shop"))
                && let Some(first_shop) = state.rpg_project.shops.first()
            {
                state.rpg_active_shop = Some(first_shop.id.clone());
                state.rpg_inventory_open = false;
            }
            let talk_sig = QuestSignal::talk_to(who);
            apply_rpg_command(state, RpgCommand::Signal(talk_sig));
        }
    }

    let quest_sig = match sig.name.as_str() {
        signal_names::ITEM_PICKED_UP => Some(QuestSignal::new(
            "item.picked_up",
            sig.arg_str("item"),
            sig.arg_i64("count").max(1) as u32,
        )),
        signal_names::ENTITY_DIED => {
            let subject = sig.arg_str("entity");
            Some(QuestSignal::new("entity.died", subject, 1))
        }
        signal_names::ZONE_ENTER => {
            Some(QuestSignal::new("zone.enter", sig.arg_str("zone"), 1))
        }
        other
            if other != signal_names::START
                && other != signal_names::VAR_CHANGED
                && other != signal_names::NPC_INTERACT
                && other != signal_names::ENTITY_INTERACT =>
        {
            Some(QuestSignal::new(other, other, 1))
        }
        _ => None,
    };
    if let Some(qs) = quest_sig {
        apply_rpg_command(state, RpgCommand::Signal(qs));
    }
}

fn match_agent_id(state: &StudioState, raw_name: &str) -> Option<String> {
    let sess = state.rpg_session.as_ref()?;
    let trimmed = raw_name.trim();
    if sess.agents.contains_key(trimmed) {
        return Some(trimmed.to_string());
    }
    if let Some((_, id_part)) = trimmed.rsplit_once('#')
        && sess.agents.contains_key(id_part)
    {
        return Some(id_part.to_string());
    }
    sess.agents
        .values()
        .find(|a| a.alive && a.prefab.eq_ignore_ascii_case(trimmed))
        .map(|a| a.id.clone())
}

// ── 2. Unified Effect Funnel ─────────────────────────────────────────────────

/// Executes a batch of [`LogicEffect`]s through the single unified V8 funnel.
pub fn apply_effects(state: &mut StudioState, effects: Vec<LogicEffect>) {
    for eff in effects {
        apply_effect(state, eff);
    }
}

/// Single authoritative executor for every [`LogicEffect`] (both legacy and V8 variants).
pub fn apply_effect(state: &mut StudioState, eff: LogicEffect) {
    match eff {
        LogicEffect::ShowDialogue(mut view) => {
            view.text = state.blackboard.interpolate(&view.text);
            state.active_dialogue_node = None;
            state.push_event_log(format!(
                "[dialogue] {}: {}",
                view.speaker,
                view.text.chars().take(48).collect::<String>()
            ));
            state.active_logic_dialogue = Some(view);
        }
        LogicEffect::HideDialogue => {
            state.active_logic_dialogue = None;
        }
        LogicEffect::ShowSubtitle { text, seconds } => {
            let text = state.blackboard.interpolate(&text);
            state.push_event_log(format!("[subtitle] {text}"));
            state.status_message = text.clone();
            state.active_subtitle = Some((text, seconds.max(0.5)));
        }
        LogicEffect::SetTimeOfDay { time } => {
            record_play_time(state);
            state.time_of_day = time.clamp(0.0, 1.0);
            let ticks = (state.time_of_day * 24_000.0).round() as i64;
            state.pending_commands.push(StudioCommand::SetTimeOfDay(ticks));
            state.push_event_log(format!(
                "[world] Time of day set to {:.2} ({ticks} ticks)",
                state.time_of_day
            ));
        }
        LogicEffect::GiveItem { item, count } => {
            let prev = state
                .logic_runtime
                .inventory_snapshot
                .get(&item)
                .copied()
                .unwrap_or(0);
            state
                .logic_runtime
                .set_item_count(item.clone(), prev.saturating_add(count));
            if state.rpg_project.item(&item).is_some() && state.rpg_session.is_some() {
                apply_rpg_command(
                    state,
                    RpgCommand::GiveItem {
                        item: item.clone(),
                        count,
                    },
                );
            } else {
                let cmd = format!("/give @p {item} {count}");
                state.pending_commands.push(StudioCommand::RunMcCommand(cmd));
                let msg = format!("Gave +{count} {item}");
                state.push_event_log(format!("[item] {msg}"));
                state.status_message = msg;
            }
        }
        LogicEffect::GiveCustomItem { item, count } => {
            let prev = state
                .logic_runtime
                .inventory_snapshot
                .get(&item)
                .copied()
                .unwrap_or(0);
            state
                .logic_runtime
                .set_item_count(item.clone(), prev.saturating_add(count));
            if state.rpg_session.is_some() {
                apply_rpg_command(
                    state,
                    RpgCommand::GiveItem {
                        item: item.clone(),
                        count,
                    },
                );
            } else {
                let label = state
                    .rpg_project
                    .item(&item)
                    .map(|d| d.display_name.clone())
                    .unwrap_or_else(|| item.clone());
                push_toast(state, format!("+{count} {label}"));
            }
            if let Some(def) = state.rpg_project.item(&item)
                && !def.icon_mc_item.is_empty()
            {
                state.pending_commands.push(StudioCommand::RunMcCommand(format!(
                    "/give @p {} {count}",
                    def.icon_mc_item
                )));
            }
        }
        LogicEffect::PlaceBlock { pos, state: block } => {
            let spec = BlockStateSpec::parse(&block).unwrap_or_else(|_| BlockStateSpec::new(&block));
            let full = spec.to_state_string();
            state.push_event_log(format!(
                "[logic] PlaceBlock {full} @ ({},{},{})",
                pos[0], pos[1], pos[2]
            ));
            state.pending_commands.push(StudioCommand::BulkVoxelApply {
                edits: vec![(IVec3::from_array(pos), full.clone())],
                label: format!("Logic Place {full}"),
            });
        }
        LogicEffect::RunRhaiScript { source } => {
            state.push_event_log("[logic] Running inline Rhai snippet");
            let bb = state.blackboard.to_string_map();
            state.scripts.import_vars(&bb);
            let script_effs = state.scripts.eval_snippet(&source);
            let exported = state.scripts.export_vars();
            state.blackboard.merge_string_map(&exported);
            emit_blackboard_var_changes(state);
            apply_script_effects(state, script_effs);
        }
        LogicEffect::PlayCutscene { sequence } => {
            // Non-destructive V8 CutscenePlayer path first (NEVER overwrites authored Sequence!)
            let gameplay_pose = current_gameplay_camera_pose(state);
            let doc = state.sequencer.clone();
            if state.cutscene.start(&doc, &sequence, gameplay_pose) {
                state.active_cutscene_name = Some(sequence.clone());
                state.active_cutscene_lock_camera = state.cutscene.locks_input(&doc);
                state.push_event_log(format!(
                    "[cutscene] Started non-destructive Sequencer clip '{sequence}'"
                ));
                state.status_message = format!("Playing cutscene: {sequence}");
            } else {
                // Legacy fallback: play active director timeline (never call destructive
                // `load_named_sequence` during Play Mode — PIE snapshot also protects the doc).
                let switched = if state.runtime_mode == StudioRuntimeMode::Editor {
                    state.sequence.load_named_sequence(&sequence)
                } else {
                    false
                };
                if !switched {
                    state.sequence.playing = true;
                    state.sequence.current_time = 0.0;
                }
                state.active_viewport_mut().camera_binding =
                    ViewportCameraBinding::DirectorTimeline;
                state.push_event_log(format!(
                    "[cutscene] Playing '{sequence}' ({})",
                    if switched {
                        "named clip"
                    } else {
                        "active timeline"
                    }
                ));
                state.status_message = format!("Playing cutscene: {sequence}");
            }
        }
        LogicEffect::SwitchCamera { camera } => {
            let c = camera.to_ascii_lowercase();
            if c.contains("player") || c.contains("first") || c.contains("third") {
                state.active_viewport_mut().camera_binding =
                    ViewportCameraBinding::LiveMinecraftPlayer;
            } else if c.contains("editor") || c.contains("orbit") {
                state.active_viewport_mut().camera_binding =
                    ViewportCameraBinding::EditorPerspective;
            } else {
                state.active_viewport_mut().camera_binding =
                    ViewportCameraBinding::DirectorTimeline;
            }
            state.push_event_log(format!("[camera] Switched camera to '{camera}'"));
        }
        LogicEffect::MoveNpc { npc, target, speed } => {
            if let Some(actor_idx) = state.find_actor_index(&npc) {
                state.active_npc_moves.retain(|m| m.actor_idx != actor_idx);
                state.active_npc_moves.push(ActiveNpcMove {
                    actor_idx,
                    npc_key: npc.clone(),
                    target: Vec3::from_array(target),
                    speed: speed.max(0.25),
                });
                state.push_event_log(format!(
                    "[npc] Moving '{npc}' to ({:.1}, {:.1}, {:.1})",
                    target[0], target[1], target[2]
                ));
            }
        }
        LogicEffect::PlayAnimation {
            actor,
            clip,
            blend_in,
            looping,
        } => {
            let actor_name = resolve_target_actor_name(state, &actor);
            if let Some(found_clip) = state.clip_library.find(&clip).cloned() {
                let tags = {
                    let ctrl = state
                        .actor_controllers
                        .entry(actor_name.clone())
                        .or_default();
                    ctrl.play_clip(&found_clip.id, blend_in.max(0.0), looping);
                    ctrl.current_action_id = None;
                    ctrl.active_window_tags(&state.clip_library)
                };
                state
                    .play_hit_targets
                    .retain(|(a, _, _)| !a.eq_ignore_ascii_case(&actor_name));
                sync_actor_windows_to_logic(state, &actor_name, tags);
                state.push_event_log(format!(
                    "[anim] Playing clip '{}' on {actor_name} (blend {:.2}s, loop={looping})",
                    found_clip.name, blend_in
                ));
            } else if let Some(actor_idx) = state.find_actor_index(&actor_name) {
                let q = clip.trim().to_ascii_lowercase();
                let pose = state
                    .pose_library
                    .built_in
                    .iter()
                    .chain(state.pose_library.user_poses.iter())
                    .find(|p| {
                        let name = p.name.to_ascii_lowercase();
                        name == q || name.starts_with(&q) || name.contains(&q)
                    })
                    .cloned();
                if let Some(pose) = pose {
                    // Only mutate authored keyframes in Editor mode; in Play mode log cleanly
                    // so playtesting never pollutes the authored Sequence!
                    if state.runtime_mode == StudioRuntimeMode::Editor {
                        let t = state.sequence.current_time;
                        let interp = state.active_interpolation;
                        if let Some(rig) = state.sequence.actors.get_mut(actor_idx) {
                            pose_library::apply_pose_to_actor(rig, &pose, t, interp);
                        }
                    }
                    state.push_event_log(format!(
                        "[anim] Pose '{}' triggered on {actor_name}",
                        pose.name
                    ));
                } else {
                    state.push_event_log(format!(
                        "[anim] Clip or pose '{clip}' not found for {actor_name}"
                    ));
                }
            }
        }
        LogicEffect::TriggerAction { actor, action } => {
            let actor_name = resolve_target_actor_name(state, &actor);
            let moveset_id = state
                .actor_controllers
                .get(&actor_name)
                .and_then(|c| c.moveset_id.clone())
                .or_else(|| state.actor_moveset_bindings.get(&actor_name).cloned())
                .unwrap_or_else(|| "brawler_starter".to_string());
            let resolved_ms = state
                .moveset_library
                .find(&moveset_id)
                .or_else(|| state.moveset_library.movesets.first())
                .cloned();
            if let Some(ms) = resolved_ms {
                let (triggered, tags) = {
                    let ctrl = state
                        .actor_controllers
                        .entry(actor_name.clone())
                        .or_insert_with(|| ActorAnimController::with_moveset(&ms));
                    if ctrl.moveset_id.is_none() {
                        ctrl.set_moveset(&ms);
                    }
                    let ok = ctrl.trigger_action(&action, &ms, &state.clip_library);
                    (ok, ctrl.active_window_tags(&state.clip_library))
                };
                if triggered {
                    state
                        .play_hit_targets
                        .retain(|(a, _, _)| !a.eq_ignore_ascii_case(&actor_name));
                    sync_actor_windows_to_logic(state, &actor_name, tags);
                    state.push_event_log(format!(
                        "[anim] Triggered action '{action}' on {actor_name} ({})",
                        ms.name
                    ));
                } else {
                    state.push_event_log(format!(
                        "[anim] Action '{action}' not found in moveset '{}' for {actor_name}",
                        ms.name
                    ));
                }
            }
        }
        LogicEffect::SetMoveset { actor, moveset } => {
            let actor_name = resolve_target_actor_name(state, &actor);
            if let Some(found) = state.moveset_library.find(&moveset).cloned() {
                let ctrl = state
                    .actor_controllers
                    .entry(actor_name.clone())
                    .or_insert_with(|| ActorAnimController::with_moveset(&found));
                ctrl.set_moveset(&found);
                state
                    .actor_moveset_bindings
                    .insert(actor_name.clone(), found.id.clone());
                state.push_event_log(format!(
                    "[anim] Set moveset '{}' on {actor_name}",
                    found.name
                ));
            } else {
                state.push_event_log(format!(
                    "[anim] Moveset '{moveset}' not found for {actor_name}"
                ));
            }
        }
        LogicEffect::ApplyCombatHit {
            target,
            damage,
            knockback,
        } => {
            let dmg = damage.max(0.0);
            if let Some(entity_id) = resolve_combat_target_entity_id(state, &target) {
                state.pending_commands.push(StudioCommand::ApplyCombatHit {
                    entity_id,
                    damage: dmg,
                    knockback: Vec3::from_array(knockback),
                    hurt_ticks: 10,
                });
                state.push_event_log(format!(
                    "[combat] Applied {dmg:.1} dmg to '{target}' (entity #{entity_id})"
                ));
            } else {
                state.push_event_log(format!(
                    "[combat] No live entity matched combat hit target '{target}'"
                ));
            }
            if state.rpg_session.is_some()
                && let Some(agent_id) = match_agent_id(state, &target)
            {
                apply_rpg_command(
                    state,
                    RpgCommand::DamageAgent {
                        id: agent_id,
                        amount: f64::from(dmg),
                    },
                );
            }
        }
        LogicEffect::VarChanged { name, value } => {
            state.blackboard.set(name.clone(), value.clone());
            emit_blackboard_var_changes(state);
            state.push_event_log(format!("[var] {name} = {}", value.as_text()));
        }
        LogicEffect::FadeScreen { to_black, seconds } => {
            let target = to_black.clamp(0.0, 1.0);
            state.screen_fade_target = target;
            if seconds <= 0.01 {
                state.screen_fade_black = target;
                state.cinematics.postfx.fade_black = target;
                state.screen_fade_rate = 0.0;
            } else {
                state.screen_fade_rate =
                    (target - state.screen_fade_black).abs().max(0.01) / seconds;
            }
            state.push_event_log(format!("[fade] Target {target:.2} over {seconds:.2}s"));
        }
        LogicEffect::SetObjective { text } => {
            let text = state.blackboard.interpolate(&text);
            state.ui_config.hud.objective_text = text.clone();
            state.ui_config.hud.show_objective = true;
            state.push_event_log(format!("[objective] {text}"));
        }
        LogicEffect::SetPostFx { preset, intensity } => {
            if let Some(p) = StudioState::resolve_postfx_preset(&preset) {
                let clean = PostFxStack::from_preset(PostFxPreset::Clean);
                let target = PostFxStack::from_preset(p);
                state.cinematics.postfx = clean.lerp_towards(&target, intensity.clamp(0.0, 1.0));
                state.cinematics.postfx.enabled = true;
                state.cinematics.postfx.fade_black = state.screen_fade_black;
                state.push_event_log(format!(
                    "[postfx] Applied {} ({:.0}%)",
                    p.label(),
                    intensity.clamp(0.0, 1.0) * 100.0
                ));
            } else {
                state.push_event_log(format!("[postfx] Unknown preset '{preset}'"));
            }
        }
        LogicEffect::NpcFollow { npc, follow_player } => {
            state.npc_world.set_npc_follow(&npc, follow_player, 3.6);
            state.push_event_log(format!("[npc] {npc} follow_player = {follow_player}"));
        }
        LogicEffect::SetPlayerMode { mode } => {
            if let Some(parsed) = PlayerControllerMode::from_name(&mode) {
                state.ui_config.player_mode = parsed;
                state.engine_overrides.camera_mode = match parsed {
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
                state.push_event_log(format!("[mode] Player mode -> {}", parsed.label()));
            } else {
                state.push_event_log(format!("[mode] Unknown player mode '{mode}'"));
            }
        }
        LogicEffect::ShowTitleCard {
            title,
            subtitle,
            seconds,
        } => {
            let title = state.blackboard.interpolate(&title);
            let subtitle = state.blackboard.interpolate(&subtitle);
            state.push_event_log(format!("[title] {title} | {subtitle}"));
            state.title_card = Some(TitleCardState::show(title, subtitle, seconds));
        }
        LogicEffect::WorldSpeechBubble {
            speaker,
            text,
            seconds,
        } => {
            let text = state.blackboard.interpolate(&text);
            let world_pos = state
                .npc_world
                .agents
                .iter()
                .find(|a| a.actor_name.eq_ignore_ascii_case(&speaker))
                .map(|a| a.pos + Vec3::new(0.0, 2.25, 0.0))
                .or_else(|| {
                    state.find_actor_index(&speaker).and_then(|idx| {
                        state
                            .runtime_actor_positions
                            .get(&idx)
                            .copied()
                            .or_else(|| {
                                state.sequence.actors.get(idx).map(|rig| {
                                    rig.root_position
                                        .sample(state.sequence.current_time, Vec3::ZERO)
                                })
                            })
                            .map(|p| p + Vec3::new(0.0, 2.25, 0.0))
                    })
                })
                .unwrap_or(Vec3::new(0.0, 2.25, 0.0));
            state.push_event_log(format!("[speech] {speaker}: {text}"));
            state.speech_bubble = Some(SpeechBubbleState::new(speaker, text, world_pos, seconds));
        }
        LogicEffect::PlaySound {
            sound,
            volume,
            pitch,
        } => {
            state.push_event_log(format!("[sound] {sound} (vol {volume:.2}, pitch {pitch:.2})"));
            state.pending_commands.push(StudioCommand::PlaySoundPitched {
                sound,
                volume,
                pitch,
                spatial_pos: None,
            });
        }
        LogicEffect::RunMcCommand { command } => {
            let command = state.blackboard.interpolate(&command);
            state.push_event_log(format!("[mc] {command}"));
            state
                .pending_commands
                .push(StudioCommand::RunMcCommand(command));
        }
        LogicEffect::SetBlock { pos, block_state } => {
            let spec = BlockStateSpec::parse(&block_state)
                .unwrap_or_else(|_| BlockStateSpec::new(&block_state));
            let full = spec.to_state_string();
            state.push_event_log(format!(
                "[mc] SetBlock {full} @ ({},{},{})",
                pos[0], pos[1], pos[2]
            ));
            state.pending_commands.push(StudioCommand::BulkVoxelApply {
                edits: vec![(IVec3::from_array(pos), full.clone())],
                label: format!("Logic SetBlock {full}"),
            });
        }
        LogicEffect::SummonEntity {
            kind,
            pos,
            custom_name,
        } => {
            record_play_summon(state, PLAY_SUMMON_TAG);
            state.push_event_log(format!(
                "[mc] Summon {kind} ({custom_name}) @ ({:.1},{:.1},{:.1})",
                pos[0], pos[1], pos[2]
            ));
            state.pending_commands.push(StudioCommand::SummonEntity {
                kind,
                pos: Vec3::from_array(pos),
                custom_name,
            });
        }
        LogicEffect::SetGamerule { rule, value } => {
            record_play_gamerule(state, &rule);
            let cmd = format!("/gamerule {rule} {value}");
            state.push_event_log(format!("[mc] {cmd}"));
            state.pending_commands.push(StudioCommand::RunMcCommand(cmd));
        }
        LogicEffect::SetVanillaHudVisible { layer, visible } => {
            state.apply_vanilla_hud_visibility(&layer, visible);
        }
        // ── New V8 Effects ────────────────────────────────────────────────────
        LogicEffect::EmitEvent { name, args } => {
            let mut sig = GameSignal::new(name, SignalSource::Graph);
            sig.args = args;
            state.signal_bus.emit(sig);
        }
        LogicEffect::ModifyStat {
            target,
            stat,
            delta,
        } => {
            if state.rpg_session.is_some() {
                apply_rpg_command(
                    state,
                    RpgCommand::ModifyStat {
                        target,
                        stat,
                        delta,
                    },
                );
            } else {
                state.blackboard.add_number(&stat, delta);
                emit_blackboard_var_changes(state);
            }
        }
        LogicEffect::StartQuest { quest } => {
            if state.rpg_session.is_none() && !state.rpg_project.quests.is_empty() {
                state.rpg_session = Some(RpgSession::new(&state.rpg_project));
            }
            if state.rpg_session.is_some() {
                apply_rpg_command(state, RpgCommand::StartQuest(quest));
            }
        }
        LogicEffect::AdvanceObjective {
            quest,
            objective,
            amount,
        } => {
            if state.rpg_session.is_some() {
                apply_rpg_command(
                    state,
                    RpgCommand::AdvanceObjective {
                        quest,
                        objective,
                        amount,
                    },
                );
            }
        }
        LogicEffect::SpawnPrefab { prefab, pos } => {
            if state.rpg_session.is_none() && state.rpg_project.prefab(&prefab).is_some() {
                state.rpg_session = Some(RpgSession::new(&state.rpg_project));
            }
            if state.rpg_session.is_some() {
                apply_rpg_command(state, RpgCommand::SpawnPrefab { prefab, pos });
            }
        }
        LogicEffect::LoadScene { scene, spawn } => {
            execute_load_scene(state, &scene, &spawn);
        }
        LogicEffect::SaveGame { slot } => {
            execute_save_game(state, slot);
        }
        LogicEffect::LoadGame { slot } => {
            execute_load_game(state, slot);
        }
        LogicEffect::PasteSchematic {
            schematic,
            origin,
            rotation,
            flip_x,
            flip_z,
            skip_air,
        } => {
            let resolved = if schematic.trim().is_empty() {
                state.schematics.selected_schematic().cloned()
            } else {
                state.schematics.find_by_name(&schematic).cloned()
            };
            if let Some(s) = resolved {
                let anchor = IVec3::from(origin);
                let transformed = s.transformed(rotation, flip_x, flip_z);
                let edits = transformed.to_world_edits(anchor, skip_air);
                if !edits.is_empty() {
                    state.push_event_log(format!(
                        "[logic/schematic] Pasted '{}' ({}°, {} blocks) @ ({}, {}, {})",
                        s.name,
                        u32::from(rotation % 4) * 90,
                        edits.len(),
                        anchor.x,
                        anchor.y,
                        anchor.z
                    ));
                    state.pending_commands.push(StudioCommand::BulkVoxelApply {
                        edits,
                        label: format!("Logic Paste '{}'", s.name),
                    });
                }
            } else {
                state.push_event_log(format!(
                    "[logic/schematic] Schematic '{schematic}' not found in library"
                ));
            }
        }
    }
}

/// Converts [`ScriptEffect`]s into [`LogicEffect`]s and funnels them through [`apply_effect`],
/// keeping script-only legacy effects handled cleanly.
pub fn apply_script_effects(state: &mut StudioState, effects: Vec<ScriptEffect>) {
    let t = state.sequence.current_time;
    for eff in effects {
        match script_effect_to_logic(eff) {
            Ok(logic_eff) => apply_effect(state, logic_eff),
            Err(ScriptEffect::Log(msg)) => {
                let msg = state.blackboard.interpolate(&msg);
                state.push_event_log(format!("[rhai] {msg}"));
                state.status_message = msg;
            }
            Err(ScriptEffect::PlayCutscene) => {
                state.active_viewport_mut().camera_binding =
                    ViewportCameraBinding::DirectorTimeline;
                state.sequence.playing = true;
            }
            Err(ScriptEffect::StopCutscene) => {
                state.cutscene.stop();
                state.active_cutscene_name = None;
                state.active_viewport_mut().camera_binding =
                    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
                        ViewportCameraBinding::LiveMinecraftPlayer
                    } else {
                        ViewportCameraBinding::EditorPerspective
                    };
            }
            Err(ScriptEffect::ShowDialogue(node)) => {
                state.active_dialogue_node = Some(node);
            }
            Err(ScriptEffect::SetActorPos { actor, x, y, z }) => {
                if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
                    state
                        .runtime_actor_positions
                        .insert(actor, Vec3::new(x, y, z));
                } else if let Some(rig) = state.sequence.actors.get_mut(actor) {
                    rig.root_position
                        .set_key(t, Vec3::new(x, y, z), Interpolation::Linear);
                }
            }
            Err(ScriptEffect::SetActorYaw { actor, yaw_deg }) => {
                if state.runtime_mode == StudioRuntimeMode::Editor
                    && let Some(rig) = state.sequence.actors.get_mut(actor)
                {
                    let mut rot = rig.bone_rotation_at(studio_timeline::BoneId::Root, t);
                    rot.y = yaw_deg;
                    rig.set_bone_rotation(
                        studio_timeline::BoneId::Root,
                        t,
                        rot,
                        Interpolation::Linear,
                    );
                }
            }
            Err(_) => {}
        }
    }
}

pub fn script_effect_to_logic(eff: ScriptEffect) -> Result<LogicEffect, ScriptEffect> {
    match eff {
        ScriptEffect::SetTimeOfDay(time) => Ok(LogicEffect::SetTimeOfDay { time }),
        ScriptEffect::RunMcCommand(command) => Ok(LogicEffect::RunMcCommand { command }),
        ScriptEffect::SetBlock { pos, block_state } => {
            Ok(LogicEffect::SetBlock { pos, block_state })
        }
        ScriptEffect::SummonEntity {
            kind,
            pos,
            custom_name,
        } => Ok(LogicEffect::SummonEntity {
            kind,
            pos,
            custom_name,
        }),
        ScriptEffect::SetGamerule { rule, value } => Ok(LogicEffect::SetGamerule { rule, value }),
        ScriptEffect::SetVanillaHudVisible { layer, visible } => {
            Ok(LogicEffect::SetVanillaHudVisible { layer, visible })
        }
        ScriptEffect::SetPostFx(preset) => Ok(LogicEffect::SetPostFx {
            preset,
            intensity: 1.0,
        }),
        ScriptEffect::Emit { name, args } => Ok(LogicEffect::EmitEvent {
            name,
            args: args
                .into_iter()
                .map(|(k, v)| (k, Value::Text(v)))
                .collect(),
        }),
        ScriptEffect::ModifyStat {
            target,
            stat,
            delta,
        } => Ok(LogicEffect::ModifyStat {
            target,
            stat,
            delta,
        }),
        ScriptEffect::StartQuest(quest) => Ok(LogicEffect::StartQuest { quest }),
        ScriptEffect::AdvanceObjective {
            quest,
            objective,
            amount,
        } => Ok(LogicEffect::AdvanceObjective {
            quest,
            objective,
            amount,
        }),
        ScriptEffect::GiveItem { item, count } => Ok(LogicEffect::GiveCustomItem { item, count }),
        ScriptEffect::SpawnPrefab { prefab, pos } => Ok(LogicEffect::SpawnPrefab { prefab, pos }),
        ScriptEffect::LoadScene { scene, spawn } => Ok(LogicEffect::LoadScene { scene, spawn }),
        ScriptEffect::SaveGame(slot) => Ok(LogicEffect::SaveGame { slot }),
        ScriptEffect::LoadGame(slot) => Ok(LogicEffect::LoadGame { slot }),
        ScriptEffect::PasteSchematic {
            schematic,
            origin,
            rotation,
            flip_x,
            flip_z,
            skip_air,
        } => Ok(LogicEffect::PasteSchematic {
            schematic,
            origin,
            rotation,
            flip_x,
            flip_z,
            skip_air,
        }),
        ScriptEffect::PlayAnimation {
            actor,
            clip,
            blend_in,
            looping,
        } => Ok(LogicEffect::PlayAnimation {
            actor,
            clip,
            blend_in,
            looping,
        }),
        ScriptEffect::TriggerAction { actor, action } => {
            Ok(LogicEffect::TriggerAction { actor, action })
        }
        ScriptEffect::SetMoveset { actor, moveset } => {
            Ok(LogicEffect::SetMoveset { actor, moveset })
        }
        ScriptEffect::ApplyCombatHit {
            target,
            damage,
            knockback,
        } => Ok(LogicEffect::ApplyCombatHit {
            target,
            damage,
            knockback,
        }),
        other => Err(other),
    }
}

/// Converts [`BehaviorAction`]s into [`LogicEffect`]s and executes them through the single funnel.
pub fn apply_behavior_actions(state: &mut StudioState, actions: Vec<BehaviorAction>) {
    let anchor = if state.telemetry.in_world {
        state.telemetry.player_pos
    } else {
        state.active_camera().target
    };
    for act in actions {
        match behavior_action_to_logic(act, anchor) {
            Ok(eff) => apply_effect(state, eff),
            Err(BehaviorAction::RemoveItem { item, count }) => {
                let prev = state
                    .logic_runtime
                    .inventory_snapshot
                    .get(&item)
                    .copied()
                    .unwrap_or(0);
                state
                    .logic_runtime
                    .set_item_count(item.clone(), prev.saturating_sub(count));
                if state.rpg_session.is_some() {
                    apply_rpg_command(
                        state,
                        RpgCommand::RemoveItem {
                            item: item.clone(),
                            count,
                        },
                    );
                }
                state.pending_commands.push(StudioCommand::RunMcCommand(format!(
                    "/clear @p {item} {count}"
                )));
                state.push_event_log(format!("[behavior] -{count} {item}"));
            }
            Err(BehaviorAction::DamagePlayer { amount, cause }) => {
                if state.rpg_session.is_some() {
                    apply_rpg_command(
                        state,
                        RpgCommand::ModifyStat {
                            target: "player".to_string(),
                            stat: "hp".to_string(),
                            delta: -(amount.max(0.0) as f64),
                        },
                    );
                }
                state.pending_commands.push(StudioCommand::RunMcCommand(format!(
                    "/damage @p {:.1}",
                    amount.max(0.0)
                )));
                state.push_event_log(format!("[behavior] Damage player {amount:.1} ({cause})"));
            }
            Err(BehaviorAction::HealPlayer { amount }) => {
                if state.rpg_session.is_some() {
                    apply_rpg_command(
                        state,
                        RpgCommand::ModifyStat {
                            target: "player".to_string(),
                            stat: "hp".to_string(),
                            delta: amount.max(0.0) as f64,
                        },
                    );
                }
                let amp = ((amount / 4.0).floor().max(0.0) as u32).min(4);
                state.pending_commands.push(StudioCommand::RunMcCommand(format!(
                    "/effect give @p minecraft:instant_health 1 {amp}"
                )));
                state.push_event_log(format!("[behavior] Heal player +{amount:.1}"));
            }
            Err(BehaviorAction::SetFlag { key, value }) => {
                state.blackboard.set(key.clone(), Value::Text(value.clone()));
                state
                    .logic_runtime
                    .vars
                    .insert(key.clone(), Value::Text(value.clone()));
                emit_blackboard_var_changes(state);
                state.push_event_log(format!("[flag] {key} = {value}"));
            }
            Err(BehaviorAction::RunRhaiHook { hook }) => {
                let bb = state.blackboard.to_string_map();
                state.scripts.import_vars(&bb);
                let effs = state.scripts.call_hook(&hook);
                let exported = state.scripts.export_vars();
                state.blackboard.merge_string_map(&exported);
                emit_blackboard_var_changes(state);
                apply_script_effects(state, effs);
            }
            Err(_) => {}
        }
    }
}

pub fn behavior_action_to_logic(
    act: BehaviorAction,
    anchor: Vec3,
) -> Result<LogicEffect, BehaviorAction> {
    match act {
        BehaviorAction::ShowMessage { text, seconds } => {
            Ok(LogicEffect::ShowSubtitle { text, seconds })
        }
        BehaviorAction::GiveItem { item, count } => Ok(LogicEffect::GiveItem { item, count }),
        BehaviorAction::PlaceBlock { pos, state } => Ok(LogicEffect::PlaceBlock { pos, state }),
        BehaviorAction::SetTimeOfDay { time } => Ok(LogicEffect::SetTimeOfDay { time }),
        BehaviorAction::PlaySound {
            sound,
            volume,
            pitch,
        } => Ok(LogicEffect::PlaySound {
            sound,
            volume,
            pitch,
        }),
        BehaviorAction::RunMcCommand { command } => Ok(LogicEffect::RunMcCommand { command }),
        BehaviorAction::SummonMob { kind, offset } => {
            let pos = anchor + Vec3::from_array(offset);
            Ok(LogicEffect::SummonEntity {
                kind,
                pos: pos.to_array(),
                custom_name: String::new(),
            })
        }
        BehaviorAction::SetGamerule { rule, value } => Ok(LogicEffect::SetGamerule { rule, value }),
        BehaviorAction::ModifyStat {
            target,
            stat,
            delta,
        } => Ok(LogicEffect::ModifyStat {
            target,
            stat,
            delta,
        }),
        BehaviorAction::StartQuest { quest } => Ok(LogicEffect::StartQuest { quest }),
        BehaviorAction::GiveCustomItem { item, count } => {
            Ok(LogicEffect::GiveCustomItem { item, count })
        }
        BehaviorAction::EmitEvent { name } => Ok(LogicEffect::EmitEvent {
            name,
            args: BTreeMap::new(),
        }),
        BehaviorAction::SpawnPrefab { prefab, offset } => {
            let pos = anchor + Vec3::from_array(offset);
            Ok(LogicEffect::SpawnPrefab {
                prefab,
                pos: pos.to_array(),
            })
        }
        other => Err(other),
    }
}

// ── 3. RPG Session Application & Outcome Adapter ─────────────────────────────

/// Applies an [`RpgCommand`] to `state.rpg_session` and processes every resulting [`RpgOutcome`].
pub fn apply_rpg_command(state: &mut StudioState, cmd: RpgCommand) {
    let outcomes = if let Some(sess) = &mut state.rpg_session {
        sess.apply(&state.rpg_project, cmd)
    } else {
        return;
    };
    process_rpg_outcomes(state, outcomes);
}

/// Processes [`RpgOutcome`]s into Horizon commands, toasts, Blackboard updates, and reactive signals.
pub fn process_rpg_outcomes(state: &mut StudioState, outcomes: Vec<RpgOutcome>) {
    for outcome in outcomes {
        match outcome {
            RpgOutcome::StatChanged { target, change } => {
                if target == "player" {
                    state
                        .blackboard
                        .set(format!("stat_{}", change.stat), Value::Number(change.new));
                }
            }
            RpgOutcome::LevelUp { level } => {
                push_toast(state, format!("LEVEL UP! Reached Level {level}"));
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "fanfare".to_string(),
                    volume: 0.95,
                });
                state.signal_bus.emit(
                    GameSignal::new(signal_names::PLAYER_LEVEL_UP, SignalSource::Rpg)
                        .with("level", Value::Number(level as f64)),
                );
            }
            RpgOutcome::ItemAdded { item, count, .. } => {
                let label = state
                    .rpg_project
                    .item(&item)
                    .map(|d| d.display_name.clone())
                    .unwrap_or_else(|| item.clone());
                push_toast(state, format!("Looted +{count} {label}"));
                state.signal_bus.emit(
                    GameSignal::new(signal_names::ITEM_PICKED_UP, SignalSource::Rpg)
                        .with("item", Value::Text(item))
                        .with("count", Value::Number(count as f64)),
                );
            }
            RpgOutcome::ItemUsed { item, effects } => {
                let label = state
                    .rpg_project
                    .item(&item)
                    .map(|d| d.display_name.clone())
                    .unwrap_or(item);
                let summary = if effects.is_empty() {
                    format!("Used {label}")
                } else {
                    format!("Used {label}: {}", effects.join(", "))
                };
                push_toast(state, summary);
            }
            RpgOutcome::Quest(q_out) => match q_out {
                QuestOutcome::Started { quest } => {
                    let title = state
                        .rpg_project
                        .quest(&quest)
                        .map(|q| q.title.clone())
                        .unwrap_or_else(|| quest.clone());
                    push_toast(state, format!("Quest Started: {title}"));
                    state.push_event_log(format!("[quest] Started '{title}' ({quest})"));
                    state.signal_bus.emit(
                        GameSignal::new(signal_names::QUEST_UPDATED, SignalSource::Rpg)
                            .with("quest", Value::Text(quest))
                            .with("stage", Value::Text("started".to_string())),
                    );
                }
                QuestOutcome::ObjectiveProgress {
                    quest,
                    stage: _,
                    objective,
                    current,
                    target,
                } => {
                    state.push_event_log(format!(
                        "[quest] {quest}/{objective}: {current}/{target}"
                    ));
                    if current >= target {
                        state.signal_bus.emit(
                            GameSignal::new(signal_names::OBJECTIVE_COMPLETED, SignalSource::Rpg)
                                .with("quest", Value::Text(quest))
                                .with("objective", Value::Text(objective)),
                        );
                    }
                }
                QuestOutcome::StageAdvanced { quest, stage } => {
                    push_toast(state, format!("Quest Updated: {stage}"));
                    state.signal_bus.emit(
                        GameSignal::new(signal_names::QUEST_UPDATED, SignalSource::Rpg)
                            .with("quest", Value::Text(quest))
                            .with("stage", Value::Text(stage)),
                    );
                }
                QuestOutcome::Completed { quest, rewards } => {
                    let title = state
                        .rpg_project
                        .quest(&quest)
                        .map(|q| q.title.clone())
                        .unwrap_or_else(|| quest.clone());
                    push_toast(state, format!("Quest Complete: {title}!"));
                    state.push_event_log(format!(
                        "[quest] Completed '{title}' ({} rewards)",
                        rewards.len()
                    ));
                    state.pending_commands.push(StudioCommand::PlaySound {
                        sound: "fanfare".to_string(),
                        volume: 0.95,
                    });
                    state.signal_bus.emit(
                        GameSignal::new(signal_names::QUEST_UPDATED, SignalSource::Rpg)
                            .with("quest", Value::Text(quest))
                            .with("stage", Value::Text("completed".to_string())),
                    );
                }
                QuestOutcome::Failed { quest } => {
                    let title = state
                        .rpg_project
                        .quest(&quest)
                        .map(|q| q.title.clone())
                        .unwrap_or_else(|| quest.clone());
                    push_toast(state, format!("Quest Failed: {title}"));
                    state.signal_bus.emit(
                        GameSignal::new(signal_names::QUEST_UPDATED, SignalSource::Rpg)
                            .with("quest", Value::Text(quest))
                            .with("stage", Value::Text("failed".to_string())),
                    );
                }
            },
            RpgOutcome::AgentSpawned {
                id,
                prefab,
                pos,
                visual,
            } => {
                let display_name = state
                    .rpg_project
                    .prefab(&prefab)
                    .map(|p| p.display_name.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| prefab.clone());
                record_play_summon(state, PLAY_SUMMON_TAG);
                if let PrefabVisual::McEntity { kind } = visual {
                    state.pending_commands.push(StudioCommand::RpgSpawnAgent {
                        agent_id: id.clone(),
                        kind,
                        display_name: Some(display_name.clone()),
                        pos: Vec3::from_array(pos),
                        no_ai: true,
                    });
                }
                state.push_event_log(format!(
                    "[rpg] Spawned {display_name} ({id}) @ ({:.1}, {:.1}, {:.1})",
                    pos[0], pos[1], pos[2]
                ));
            }
            RpgOutcome::AgentMoved { id, pos } => {
                // Compute smooth facing yaw from target (or player) so Horizon mobs face their movement direction.
                let target_pos = state
                    .rpg_session
                    .as_ref()
                    .and_then(|s| s.agents.get(&id))
                    .and_then(|a| a.fsm.as_ref().and_then(|f| f.target))
                    .map(Vec3::from_array)
                    .unwrap_or(state.telemetry.player_pos);
                let cur = Vec3::from_array(pos);
                let delta = target_pos - cur;
                let yaw = if delta.x * delta.x + delta.z * delta.z > 1e-4 {
                    (-delta.x).atan2(delta.z).to_degrees()
                } else {
                    let to_p = state.telemetry.player_pos - cur;
                    (-to_p.x).atan2(to_p.z).to_degrees()
                };
                state.pending_commands.push(StudioCommand::RpgMoveAgent {
                    agent_id: id,
                    pos: cur,
                    yaw,
                });
            }
            RpgOutcome::AgentAttack { id, damage } => {
                state.push_event_log(format!("[combat] Agent {id} struck player for {damage:.1}"));
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "hit".to_string(),
                    volume: 0.75,
                });
            }
            RpgOutcome::AgentDied { id, prefab, loot } => {
                state.pending_commands.push(StudioCommand::RpgDespawnAgent {
                    agent_id: id,
                });
                state.push_event_log(format!(
                    "[combat] {prefab} defeated (dropped {} loot stacks)",
                    loot.len()
                ));
                state.signal_bus.emit(
                    GameSignal::new(signal_names::ENTITY_DIED, SignalSource::Rpg)
                        .with("entity", Value::Text(prefab))
                        .with("killer", Value::Text("player".to_string())),
                );
            }
            RpgOutcome::EmitEvent(name) => {
                state
                    .signal_bus
                    .emit(GameSignal::new(name, SignalSource::Rpg));
            }
            RpgOutcome::RunRhai(code) => {
                let effs = state.scripts.eval_snippet(&code);
                apply_script_effects(state, effs);
            }
            RpgOutcome::Toast(msg) => {
                push_toast(state, msg);
            }
        }
    }
}

pub fn push_toast(state: &mut StudioState, msg: impl Into<String>) {
    let msg = msg.into();
    state.push_event_log(format!("[toast] {msg}"));
    state.rpg_toasts.push((msg, DEFAULT_TOAST_SECONDS));
    if state.rpg_toasts.len() > 6 {
        state.rpg_toasts.remove(0);
    }
}

// ── 4. In-Project Scenes / Portals & Save Slots ──────────────────────────────

pub fn execute_load_scene(state: &mut StudioState, scene_id: &str, spawn_id: &str) {
    let Some(plan) = state.scene_registry.transition_plan(scene_id, spawn_id) else {
        state.push_event_log(format!(
            "[scene] Could not load scene '{scene_id}' (spawn '{spawn_id}')"
        ));
        return;
    };
    state.current_scene = scene_id.to_string();
    state.portal_cooldown_s = PORTAL_COOLDOWN_S;

    // Smooth fade out -> fade in envelope
    if plan.fade_out_s > 0.01 {
        state.screen_fade_black = 0.85;
        state.screen_fade_target = 0.0;
        state.screen_fade_rate = (0.85 / plan.fade_in_s.max(0.25)).max(0.4);
    }

    // Record time/gamerule changes into PIE journal before mutating Horizon
    record_play_time(state);
    if let Some(scene) = state.scene_registry.scene(scene_id).cloned() {
        for rule in scene.rules.gamerules.keys() {
            record_play_gamerule(state, rule);
        }
        if let Some(ticks) = scene.rules.time_ticks {
            state.time_of_day = ((ticks.rem_euclid(24_000)) as f32) / 24_000.0;
            state.pending_commands.push(StudioCommand::SetTimeOfDay(ticks));
        }
    }

    state
        .pending_commands
        .push(StudioCommand::TeleportPlayer(Vec3::from_array(plan.teleport)));
    for cmd in plan.commands {
        if !cmd.starts_with("/time set ") {
            state.pending_commands.push(StudioCommand::RunMcCommand(cmd));
        }
    }

    let display = state
        .scene_registry
        .scene(scene_id)
        .map(|s| s.display_name.clone())
        .unwrap_or_else(|| scene_id.to_string());
    push_toast(state, format!("Entered {display}"));
    state.signal_bus.emit(
        GameSignal::new(signal_names::SCENE_LOADED, SignalSource::Viewport)
            .with("scene", Value::Text(scene_id.to_string()))
            .with("spawn", Value::Text(spawn_id.to_string())),
    );
}

pub fn execute_save_game(state: &mut StudioState, slot: u8) {
    let dir = resolve_save_studio_dir(state);
    let Some(sess) = &state.rpg_session else {
        state.push_event_log("[save] No active RPG session to save");
        return;
    };
    let unix_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let save = SaveSlot {
        version: studio_gameplay::SAVE_SLOT_VERSION,
        slot,
        label: if state.active_experience_name.is_empty() {
            format!("Slot {slot}")
        } else {
            format!("{} — Slot {slot}", state.active_experience_name)
        },
        saved_unix_s: unix_s,
        scene_id: state.current_scene.clone(),
        player_pos: state.telemetry.player_pos.to_array(),
        player_yaw: state.telemetry.player_yaw,
        blackboard: state.blackboard.to_json_map(),
        rpg: sess.snapshot(),
    };
    let path = save_path(&dir, slot);
    match write_slot(&path, &save) {
        Ok(()) => {
            push_toast(state, format!("Saved Game (Slot {slot})"));
            state.push_event_log(format!("[save] Wrote slot {slot} to {}", path.display()));
        }
        Err(err) => {
            state.push_event_log(format!("[save] Failed to save slot {slot}: {err}"));
        }
    }
}

pub fn execute_load_game(state: &mut StudioState, slot: u8) {
    let dir = resolve_save_studio_dir(state);
    let path = save_path(&dir, slot);
    match read_slot(&path) {
        Ok(save) => {
            state.blackboard.merge_json_map(&save.blackboard);
            state.logic_runtime.bind_blackboard(&state.blackboard);
            let mut sess = RpgSession::new(&state.rpg_project);
            sess.restore(save.rpg);
            state.rpg_session = Some(sess);
            state.current_scene = save.scene_id;
            state
                .pending_commands
                .push(StudioCommand::TeleportPlayer(Vec3::from_array(
                    save.player_pos,
                )));
            push_toast(state, format!("Loaded Game (Slot {slot})"));
            state.push_event_log(format!("[save] Loaded slot {slot} from {}", path.display()));
        }
        Err(err) => {
            state.push_event_log(format!("[save] Failed to load slot {slot}: {err}"));
        }
    }
}

fn resolve_save_studio_dir(state: &StudioState) -> PathBuf {
    state
        .active_world_studio_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from(".local").join("studio_saves"))
}

// ── 5. Per-Frame Tick (Cutscenes, RPG FSM, Portals, Non-Destructive NPC Moves) ─

/// Ticks all V8 runtime subsystems cleanly every frame.
pub fn tick_v8_runtime(state: &mut StudioState, dt: f32) {
    // 1. Decay pixel-art toast notifications
    state.rpg_toasts.retain_mut(|(_, rem)| {
        *rem -= dt;
        *rem > 0.0
    });

    if state.portal_cooldown_s > 0.0 {
        state.portal_cooldown_s = (state.portal_cooldown_s - dt).max(0.0);
    }

    // 2. Non-destructive CutscenePlayer tick
    if state.cutscene.is_active() {
        let gameplay_pose = current_gameplay_camera_pose(state);
        let frame = state
            .cutscene
            .tick(&state.sequencer, &state.sequence, dt as f64, gameplay_pose);

        // Apply fade & letterbox from cutscene envelope
        if frame.fade > 0.001 || state.screen_fade_target <= 0.01 {
            state.screen_fade_black = frame.fade.clamp(0.0, 1.0);
            state.cinematics.postfx.fade_black = state.screen_fade_black;
        }
        if let Some(tod) = frame.env.time_of_day {
            let prev_ticks = (state.time_of_day * 24_000.0).round() as i64;
            state.time_of_day = tod.clamp(0.0, 1.0);
            let ticks = (state.time_of_day * 24_000.0).round() as i64;
            if (ticks - prev_ticks).abs() >= 80 {
                state.pending_commands.push(StudioCommand::SetTimeOfDay(ticks));
            }
        }

        // Fire crossed SequencerEvents once per crossing!
        let fired = frame.fired.clone();
        let finished = frame.finished;
        state.last_cutscene_frame = Some(frame);
        for ev in fired {
            fire_sequencer_event(state, ev);
        }
        if finished {
            state.active_cutscene_name = None;
            state.active_cutscene_lock_camera = false;
            state.last_cutscene_frame = None;
            state.push_event_log("[cutscene] Cutscene finished — returned control cleanly");
        }
    } else if state.last_cutscene_frame.is_some() {
        state.last_cutscene_frame = None;
    }

    // 3. Play-mode-only RPG FSM tick & portal detection
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
        let player_pos = if state.telemetry.in_world {
            state.telemetry.player_pos
        } else {
            state.world_spawn
        };

        if state.rpg_session.is_some() {
            let outcomes = if let Some(sess) = &mut state.rpg_session {
                sess.tick(&state.rpg_project, player_pos.to_array(), dt)
            } else {
                Vec::new()
            };
            if !outcomes.is_empty() {
                process_rpg_outcomes(state, outcomes);
            }
        }

        // Check in-project portal volumes when cooldown has elapsed
        if state.portal_cooldown_s <= 0.0
            && let Some(portal) = state.scene_registry.portal_at(player_pos.to_array()).cloned()
        {
            execute_load_scene(state, &portal.target_scene, &portal.target_spawn);
        }

        // Tick real-time Play Mode actor animation controllers, notifies, window tags, and hitboxes
        tick_play_mode_anim_controllers(state, dt);

        // Drain any signals emitted during tick
        if !state.signal_bus.is_empty() {
            drain_signal_bus(state);
        }
    }
}

/// Resolves a target actor name (falling back to the first authored actor or `"Hero"` when empty).
fn resolve_target_actor_name(state: &StudioState, raw_actor: &str) -> String {
    let trimmed = raw_actor.trim();
    if trimmed.is_empty() {
        return state
            .sequence
            .actors
            .first()
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "Hero".to_string());
    }
    if let Some(idx) = state.find_actor_index(trimmed) {
        return state.sequence.actors[idx].name.clone();
    }
    trimmed.to_string()
}

/// Resolves a combat hit target string against live Horizon entities (by numeric ID, custom name,
/// entity kind, or nearest live mob as fallback).
fn resolve_combat_target_entity_id(state: &StudioState, raw_target: &str) -> Option<u32> {
    let q = raw_target.trim();
    if !q.is_empty() {
        if let Ok(num_id) = q.parse::<u32>()
            && state.telemetry.entities.iter().any(|e| e.id == num_id)
        {
            return Some(num_id);
        }
        if let Some(ent) = state.telemetry.entities.iter().find(|e| {
            e.custom_name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(q))
        }) {
            return Some(ent.id);
        }
        if let Some(ent) = state.telemetry.entities.iter().find(|e| {
            let suffix = e.kind.rsplit_once(':').map(|(_, s)| s).unwrap_or(&e.kind);
            e.kind.eq_ignore_ascii_case(q) || suffix.eq_ignore_ascii_case(q)
        }) {
            return Some(ent.id);
        }
    }
    // Fallback: nearest live mob to player position (or first available entity)
    let origin = if state.telemetry.in_world {
        state.telemetry.player_pos
    } else {
        state.world_spawn
    };
    state
        .telemetry
        .entities
        .iter()
        .filter(|e| e.is_mob)
        .min_by(|a, b| {
            a.pos
                .distance_squared(origin)
                .total_cmp(&b.pos.distance_squared(origin))
        })
        .or_else(|| state.telemetry.entities.first())
        .map(|e| e.id)
}

fn sync_actor_windows_to_logic(state: &mut StudioState, actor_name: &str, tags: Vec<String>) {
    state
        .logic_runtime
        .set_actor_anim_windows(actor_name, tags.clone());
    let short = StudioState::actor_short_id(actor_name);
    if !short.is_empty() && !short.eq_ignore_ascii_case(actor_name) {
        state.logic_runtime.set_actor_anim_windows(&short, tags);
    }
}

/// Dispatches a [`LogicEvent::HitboxHit`] signal into `studio-logic` / Rhai / Behaviors.
pub fn emit_hitbox_hit(state: &mut StudioState, attacker: &str, target: &str, damage: f32) {
    dispatch_logic_event(
        state,
        LogicEvent::HitboxHit {
            attacker: attacker.to_string(),
            target: target.to_string(),
            damage,
        },
    );
}

/// Ticks all active Play Mode [`ActorAnimController`]s, syncs `IsInAnimWindow` tags into
/// `state.logic_runtime`, dispatches crossed [`AnimNotifyKind`] events (`EmitLogicEvent`,
/// `PlaySfx`, `CameraShake`, `SpawnVfx`, `Footstep`), refreshes `state.active_play_hitboxes`
/// for `studio-engine`, and checks active hitboxes against live Horizon entities.
pub fn tick_play_mode_anim_controllers(state: &mut StudioState, dt: f32) {
    if state.actor_controllers.is_empty() {
        state.active_play_hitboxes.clear();
        return;
    }

    let dt = dt.max(0.0);
    let actor_keys: Vec<String> = state.actor_controllers.keys().cloned().collect();
    let mut fired_logic_notifies: Vec<(String, String)> = Vec::new();
    let mut new_active_hitboxes: Vec<PlayActiveHitbox> = Vec::new();
    let mut live_window_keys: Vec<(String, u64)> = Vec::new();

    for actor_name in actor_keys {
        let moveset_id = state
            .actor_controllers
            .get(&actor_name)
            .and_then(|c| c.moveset_id.clone())
            .or_else(|| state.actor_moveset_bindings.get(&actor_name).cloned());
        let ms_opt = moveset_id
            .as_deref()
            .and_then(|id| state.moveset_library.find(id))
            .cloned();

        let (out, tags) = {
            let Some(ctrl) = state.actor_controllers.get_mut(&actor_name) else {
                continue;
            };
            let out = ctrl.tick(dt, ms_opt.as_ref(), &state.clip_library);
            let tags = ctrl.active_window_tags(&state.clip_library);
            (out, tags)
        };

        sync_actor_windows_to_logic(state, &actor_name, tags);

        for notify in out.notifies {
            match notify.kind {
                AnimNotifyKind::EmitLogicEvent { event_name } => {
                    fired_logic_notifies.push((actor_name.clone(), event_name));
                }
                AnimNotifyKind::PlaySfx {
                    sound_id,
                    volume,
                    pitch,
                } => {
                    state.pending_commands.push(StudioCommand::PlaySoundPitched {
                        sound: sound_id,
                        volume,
                        pitch,
                        spatial_pos: None,
                    });
                }
                AnimNotifyKind::CameraShake {
                    intensity,
                    duration_s,
                } => {
                    state.push_event_log(format!(
                        "[anim/shake] {actor_name}: intensity={intensity:.2} dur={duration_s:.2}s"
                    ));
                }
                AnimNotifyKind::SpawnVfx { kind, bone } => {
                    state.push_event_log(format!("[anim/vfx] {actor_name}: {kind} @ {bone}"));
                }
                AnimNotifyKind::Footstep => {
                    state.push_event_log(format!("[anim/step] {actor_name}: {}", notify.label));
                }
            }
        }

        if !out.active_hitboxes.is_empty() {
            // Compute world-space rig pose for this actor so hitboxes carry exact world matrices
            let actor_rig = if let Some(idx) = state.find_actor_index(&actor_name) {
                let mut rig = state.sequence.actors[idx].clone();
                if let Some(&rt_pos) = state.runtime_actor_positions.get(&idx) {
                    rig.root_position
                        .set_key(0.0, rt_pos, Interpolation::Linear);
                }
                rig
            } else {
                let mut rig = RigTrack {
                    name: actor_name.clone(),
                    ..Default::default()
                };
                let origin = if state.telemetry.in_world {
                    state.telemetry.player_pos
                } else {
                    state.world_spawn
                };
                rig.root_position
                    .set_key(0.0, origin, Interpolation::Linear);
                rig
            };
            let (bones, _) = state
                .actor_controllers
                .get(&actor_name)
                .map(|c| c.evaluate_rig_pose(&actor_rig, &state.clip_library))
                .unwrap_or_default();

            for win in out.active_hitboxes {
                live_window_keys.push((actor_name.clone(), win.id));
                if let AnimWindowKind::Hitbox {
                    bone,
                    offset,
                    half_extents,
                    damage,
                    knockback,
                    hitstop_s,
                } = win.kind
                {
                    let bone_mat = AnimationClip::bone_from_name(&bone)
                        .and_then(|bid| bones.iter().find(|b| b.id == bid))
                        .or_else(|| bones.iter().find(|b| b.id == BoneId::RightArm))
                        .or_else(|| bones.iter().find(|b| b.id == BoneId::Body))
                        .map(|b| b.world_matrix)
                        .unwrap_or_else(|| {
                            glam::Mat4::from_translation(actor_rig.root_position.sample(0.0, Vec3::ZERO))
                        });
                    new_active_hitboxes.push(PlayActiveHitbox {
                        actor: actor_name.clone(),
                        window_id: win.id,
                        bone,
                        bone_world_matrix: bone_mat,
                        offset,
                        half_extents,
                        damage,
                        knockback,
                        hitstop_s,
                    });
                }
            }
        }
    }

    // Prune hit deduplication entries only once the actor's clip time has actually exited that
    // hitbox window (so hitstop freeze frames and the exit-from-hitstop boundary never re-hit!).
    state.play_hit_targets.retain(|(a, wid, _)| {
        live_window_keys.iter().any(|(la, lw)| la == a && lw == wid)
            || state.actor_controllers.get(a).is_some_and(|ctrl| {
                state
                    .clip_library
                    .find(&ctrl.current_clip_id)
                    .is_some_and(|clip| {
                        clip.active_hitboxes_at(ctrl.current_time_s)
                            .iter()
                            .any(|w| w.id == *wid)
                    })
            })
    });

    // Check active Play Mode hitboxes against live Horizon entities
    let mut hitbox_hits: Vec<(String, String, f32)> = Vec::new();
    if !new_active_hitboxes.is_empty() && !state.telemetry.entities.is_empty() {
        let entities = state.telemetry.entities.clone();
        for hb in &new_active_hitboxes {
            for ent in &entities {
                let key = (hb.actor.clone(), hb.window_id, ent.id);
                if state.play_hit_targets.contains(&key) {
                    continue;
                }
                let ent_min = Vec3::new(ent.pos.x - 0.4, ent.pos.y, ent.pos.z - 0.4);
                let ent_max = Vec3::new(ent.pos.x + 0.4, ent.pos.y + 1.9, ent.pos.z + 0.4);
                if hitbox_overlaps_aabb(
                    hb.bone_world_matrix,
                    hb.offset,
                    hb.half_extents,
                    ent_min,
                    ent_max,
                ) {
                    state.play_hit_targets.insert(key);
                    if let Some(ctrl) = state.actor_controllers.get_mut(&hb.actor) {
                        ctrl.mark_hit_confirmed();
                        ctrl.trigger_hitstop(hb.hitstop_s);
                    }
                    state.pending_commands.push(StudioCommand::ApplyCombatHit {
                        entity_id: ent.id,
                        damage: hb.damage.max(0.0),
                        knockback: Vec3::from_array(hb.knockback),
                        hurt_ticks: 10,
                    });
                    let target_label = ent
                        .custom_name
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| ent.kind.clone());
                    hitbox_hits.push((hb.actor.clone(), target_label, hb.damage));
                }
            }
        }
    }

    state.active_play_hitboxes = new_active_hitboxes;

    // Fire AnimNotify & HitboxHit events after releasing mutable borrows
    for (actor, event_name) in fired_logic_notifies {
        dispatch_logic_event(state, LogicEvent::AnimNotify { actor, event_name });
    }
    for (attacker, target, damage) in hitbox_hits {
        emit_hitbox_hit(state, &attacker, &target, damage);
    }
}

fn fire_sequencer_event(state: &mut StudioState, ev: SequencerEvent) {
    let seq_name = state
        .cutscene
        .active_clip_name()
        .unwrap_or("sequencer")
        .to_string();
    match ev.kind {
        SequencerEventKind::FireLogicEvent { name } => {
            state.signal_bus.emit(
                GameSignal::new(signal_names::SEQ_MARKER, SignalSource::Sequencer)
                    .with("sequence", Value::Text(seq_name))
                    .with("marker", Value::Text(name.clone())),
            );
            state.signal_bus.emit(GameSignal::new(name, SignalSource::Sequencer));
            drain_signal_bus(state);
        }
        SequencerEventKind::Subtitle {
            speaker,
            text,
            seconds,
        } => {
            let line = if speaker.trim().is_empty() {
                text
            } else {
                format!("{speaker}: {text}")
            };
            apply_effect(
                state,
                LogicEffect::ShowSubtitle {
                    text: line,
                    seconds,
                },
            );
        }
        SequencerEventKind::PlaySfx { sound, volume } => {
            apply_effect(
                state,
                LogicEffect::PlaySound {
                    sound,
                    volume,
                    pitch: 1.0,
                },
            );
        }
        SequencerEventKind::SetVar { name, value } => {
            let v = json_to_logic_value(&value);
            state.blackboard.set(name, v);
            emit_blackboard_var_changes(state);
            drain_signal_bus(state);
        }
        SequencerEventKind::PlayActorPose { actor, pose } => {
            apply_effect(
                state,
                LogicEffect::PlayAnimation {
                    actor,
                    clip: pose,
                    blend_in: DEFAULT_ANIM_BLEND_IN,
                    looping: false,
                },
            );
        }
        SequencerEventKind::Fade { to_black, seconds } => {
            apply_effect(
                state,
                LogicEffect::FadeScreen { to_black, seconds },
            );
        }
    }
}

fn json_to_logic_value(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => Value::Number(n.as_f64().unwrap_or(0.0)),
        serde_json::Value::String(s) => Value::Text(s.clone()),
        other => Value::Text(other.to_string()),
    }
}

pub fn current_gameplay_camera_pose(state: &StudioState) -> CameraPose {
    if state.telemetry.in_world {
        let eye = state.telemetry.player_pos + Vec3::new(0.0, 1.62, 0.0);
        let yaw = state.telemetry.player_yaw.to_radians();
        let pitch = state.telemetry.player_pitch.to_radians();
        let dir = Vec3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        )
        .normalize_or(Vec3::Z);
        CameraPose {
            position: eye,
            target: eye + dir * 10.0,
            fov_degrees: 70.0,
            roll_degrees: 0.0,
        }
    } else {
        let cam = state.active_camera();
        CameraPose {
            position: cam.eye_position(),
            target: cam.target,
            fov_degrees: 60.0,
            roll_degrees: 0.0,
        }
    }
}

// ── 6. Play-in-Editor (PIE) Snapshot & Complete World/Doc Restore ────────────

/// Captures a bit-exact project snapshot and initializes isolated runtime sessions on PIE start.
pub fn begin_play_session(state: &mut StudioState) {
    state.sync_extensions_to_sequence();
    let player_pos = if state.telemetry.in_world {
        state.telemetry.player_pos
    } else {
        state.world_spawn
    };
    let time_ticks = if state.telemetry.in_world {
        state.telemetry.world_time_ticks
    } else {
        (state.time_of_day * 24_000.0).round() as i64
    };
    let snapshot = PlaySessionSnapshot::capture(
        &state.sequence,
        player_pos,
        state.telemetry.player_yaw,
        time_ticks,
        state.play_frame_counter,
    );
    state.play_session = Some(snapshot);

    // Clear isolated play-only state
    state.runtime_actor_positions.clear();
    state.actor_controllers.clear();
    state.active_play_hitboxes.clear();
    state.play_hit_targets.clear();
    for (actor, ms_id) in state.actor_moveset_bindings.clone() {
        if let Some(ms) = state.moveset_library.find(&ms_id) {
            state
                .actor_controllers
                .insert(actor, ActorAnimController::with_moveset(ms));
        }
    }
    state.rpg_toasts.clear();
    state.rpg_inventory_open = false;
    state.rpg_active_shop = None;
    state.cutscene.stop();
    state.last_cutscene_frame = None;
    state.signal_bus.clear();
    state.portal_cooldown_s = 0.0;

    // Seed Blackboard from graph runtime vars
    state.blackboard.clear();
    sync_graph_vars_to_blackboard(state);

    // Initialize isolated RPG session if the project defines any RPG data
    let has_rpg = !state.rpg_project.stats.is_empty()
        || !state.rpg_project.quests.is_empty()
        || !state.rpg_project.items.is_empty()
        || !state.rpg_project.prefabs.is_empty()
        || !state.rpg_project.spawners.is_empty();
    if has_rpg {
        let project = state.rpg_project.clone();
        let mut sess = RpgSession::new(&project);
        let spawner_outcomes = sess.spawn_initial_spawners(&project);
        state.rpg_session = Some(sess);
        process_rpg_outcomes(state, spawner_outcomes);
    } else {
        state.rpg_session = None;
    }

    // Teleport to start scene spawn if defined in SceneRegistry
    if !state.scene_registry.start_scene.is_empty() {
        let start_scene = state.scene_registry.start_scene.clone();
        if let Some(scene) = state.scene_registry.scene(&start_scene).cloned() {
            state.current_scene = scene.id.clone();
            if let Some(spawn) = scene.spawns.first() {
                state
                    .pending_commands
                    .push(StudioCommand::TeleportPlayer(Vec3::from_array(spawn.pos)));
            }
        }
    }
}

/// Restores the authored [`Sequence`], all extensions, and reverts every block/entity/gamerule/time
/// mutation recorded in [`PlaySessionSnapshot::journal`] when leaving Play Mode.
pub fn end_play_session(state: &mut StudioState) {
    state.cutscene.stop();
    state.last_cutscene_frame = None;
    state.active_cutscene_name = None;
    state.active_cutscene_lock_camera = false;
    state.rpg_session = None;
    state.runtime_actor_positions.clear();
    state.actor_controllers.clear();
    state.active_play_hitboxes.clear();
    state.play_hit_targets.clear();
    state.rpg_toasts.clear();
    state.rpg_inventory_open = false;
    state.rpg_active_shop = None;
    state.signal_bus.clear();

    if let Some(snapshot) = state.play_session.take() {
        let blocks = snapshot.journal.block_count();
        let entities = snapshot.journal.summoned_count();
        let summary = snapshot.summary();

        match snapshot.restore_doc() {
            Ok(restored_seq) => {
                state.sequence = restored_seq;
                state.sync_extensions_from_sequence();
            }
            Err(err) => {
                state.push_event_log(format!("[pie] Snapshot restore failed: {err}"));
            }
        }

        let revert_edits = snapshot.journal.revert_block_edits();
        if !revert_edits.is_empty() {
            state.pending_commands.push(StudioCommand::RevertPieBlocks {
                edits: revert_edits,
            });
        }
        // Despawn all PIE-summoned Horizon entities cleanly via native entity IDs (zero `/kill @e` chat errors!).
        state.pending_commands.push(StudioCommand::DespawnPieEntities);
        for cmd in snapshot.journal.revert_commands() {
            if cmd.starts_with("/kill @e[tag=") || cmd.starts_with("/time set ") {
                continue;
            }
            state.pending_commands.push(StudioCommand::RunMcCommand(cmd));
        }
        state
            .pending_commands
            .push(StudioCommand::TeleportPlayer(snapshot.player_pos));
        state
            .pending_commands
            .push(StudioCommand::SetTimeOfDay(snapshot.time_ticks));

        let msg = format!(
            "Play session ended — {blocks} blocks, {entities} entities restored ({summary})"
        );
        state.push_event_log(format!("[pie] {msg}"));
        state.status_message = msg;
    }
}

fn record_play_summon(state: &mut StudioState, tag: &str) {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon
        && let Some(snap) = &mut state.play_session
    {
        snap.journal.record_summon(tag);
    }
}

fn record_play_gamerule(state: &mut StudioState, rule: &str) {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon
        && let Some(snap) = &mut state.play_session
    {
        let old = match rule {
            "doMobSpawning" | "doDaylightCycle" | "doWeatherCycle" | "naturalRegeneration" => {
                "true".to_string()
            }
            "keepInventory" => {
                if state.game_rules.keep_inventory {
                    "true"
                } else {
                    "false"
                }
                .to_string()
            }
            _ => "true".to_string(),
        };
        snap.journal.record_gamerule(rule, old);
    }
}

fn record_play_time(state: &mut StudioState) {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon
        && let Some(snap) = &mut state.play_session
    {
        snap.journal.record_time_if_unset(snap.time_ticks);
    }
}

// ── 7. Universal Undo / Redo Integration ─────────────────────────────────────

/// Captures the pre-edit serialized project snapshot (disabled during Play Mode).
pub fn begin_doc_edit(state: &mut StudioState, label: impl Into<String>) {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
        return;
    }
    state.sync_extensions_to_sequence();
    state.edit_history.begin(label, &state.sequence);
}

/// Commits the pending document edit snapshot if the project changed.
pub fn commit_doc_edit(state: &mut StudioState) -> bool {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
        state.edit_history.cancel_pending();
        return false;
    }
    state.sync_extensions_to_sequence();
    state.edit_history.commit(&state.sequence)
}

/// Performs a single unified Undo step across both Document edits and Voxel edits.
pub fn perform_universal_undo(state: &mut StudioState) {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
        state.status_message = "Undo disabled during Play Mode — press Shift+F5 to stop".to_string();
        return;
    }
    if let Some(kind) = state.edit_history.undo(&mut state.sequence) {
        match kind {
            UndoKind::Doc(label) => {
                state.sync_extensions_from_sequence();
                state.status_message = format!("Undid: {label}");
                state.push_event_log(format!("[undo] {label}"));
            }
            UndoKind::Voxel(label) => {
                state.pending_commands.push(StudioCommand::VoxelUndo);
                state.status_message = format!("Undid voxel: {label}");
            }
        }
    } else if state.voxel.history.undo_count() > 0 {
        state.pending_commands.push(StudioCommand::VoxelUndo);
    }
}

/// Performs a single unified Redo step across both Document edits and Voxel edits.
pub fn perform_universal_redo(state: &mut StudioState) {
    if state.runtime_mode == StudioRuntimeMode::PlayInHorizon {
        return;
    }
    if let Some(kind) = state.edit_history.redo(&mut state.sequence) {
        match kind {
            UndoKind::Doc(label) => {
                state.sync_extensions_from_sequence();
                state.status_message = format!("Redid: {label}");
                state.push_event_log(format!("[redo] {label}"));
            }
            UndoKind::Voxel(label) => {
                state.pending_commands.push(StudioCommand::VoxelRedo);
                state.status_message = format!("Redid voxel: {label}");
            }
        }
    } else if state.voxel.history.redo_count() > 0 {
        state.pending_commands.push(StudioCommand::VoxelRedo);
    }
}

/// Refreshes the cached `state.sequencer` from `state.sequence.extensions`.
pub fn refresh_sequencer_cache(state: &mut StudioState) {
    state.sequencer = SequencerDoc::from_sequence(&state.sequence);
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_world::Schematic;

    #[test]
    fn logic_and_script_paste_schematic_emit_transformed_bulk_voxel_apply() {
        let mut state = StudioState::default();
        let mut custom = Schematic::empty("Gate Stub", [3, 2, 1]);
        custom.set_voxel(0, 0, 0, Some("minecraft:oak_stairs[facing=north]"));
        custom.set_voxel(2, 0, 0, Some("minecraft:stone_bricks"));
        state.schematics.add_or_replace(custom);
        let _ = state.take_commands();

        apply_effect(
            &mut state,
            LogicEffect::PasteSchematic {
                schematic: "Gate Stub".to_string(),
                origin: [10, 64, -4],
                rotation: 1,
                flip_x: false,
                flip_z: false,
                skip_air: true,
            },
        );

        let cmds = state.take_commands();
        let bulk = cmds
            .iter()
            .find_map(|c| match c {
                StudioCommand::BulkVoxelApply { edits, label } => Some((edits, label)),
                _ => None,
            })
            .expect("LogicEffect::PasteSchematic should emit BulkVoxelApply");
        assert_eq!(bulk.1, "Logic Paste 'Gate Stub'");
        assert_eq!(bulk.0.len(), 2);
        // Rotated 90° CW around Y: facing=north -> facing=east
        assert!(
            bulk.0
                .iter()
                .any(|(_, st)| st == "minecraft:oak_stairs[facing=east]"),
            "expected rotated stair facing=east in edits: {:?}",
            bulk.0
        );
        assert!(
            bulk.0
                .iter()
                .all(|(pos, _)| pos.y == 64 && pos.x >= 10 && pos.z >= -4)
        );

        // Also verify ScriptEffect::PasteSchematic funnels through apply_script_effects cleanly
        apply_script_effects(
            &mut state,
            vec![ScriptEffect::PasteSchematic {
                schematic: "Gate Stub".to_string(),
                origin: [0, 70, 0],
                rotation: 0,
                flip_x: false,
                flip_z: false,
                skip_air: false,
            }],
        );
        let script_cmds = state.take_commands();
        let script_edits = script_cmds
            .iter()
            .find_map(|c| match c {
                StudioCommand::BulkVoxelApply { edits, .. } => Some(edits),
                _ => None,
            })
            .expect("ScriptEffect::PasteSchematic should emit BulkVoxelApply");
        // skip_air=false writes full 3x2x1=6 volume including air
        assert_eq!(script_edits.len(), 6);
    }

    #[test]
    fn play_mode_anim_effects_scripts_notifies_hitboxes_and_windows_work_end_to_end() {
        use crate::ui::LiveEntityEntry;
        use studio_gameplay::TriggerAction;
        use studio_logic::{NodeGraph, NodeKind};

        let mut state = StudioState::default();
        state.runtime_mode = StudioRuntimeMode::PlayInHorizon;
        let actor_name = state.sequence.actors[0].name.clone();
        // Position actor 0 at origin and place a live mob right in front within jab/launcher reach
        state.runtime_actor_positions.insert(0, Vec3::ZERO);
        state.telemetry.in_world = true;
        state.telemetry.player_pos = Vec3::ZERO;
        state.telemetry.entities.push(LiveEntityEntry {
            id: 42,
            kind: "minecraft:zombie".to_string(),
            custom_name: Some("ArenaZombie".to_string()),
            pos: Vec3::new(0.0, 0.0, 1.35),
            yaw: 180.0,
            pitch: 0.0,
            is_mob: true,
        });

        // Build a NodeGraph wiring OnAnimNotify ("heavy_finisher") -> SetVar & OnHitboxHit -> SetVar
        let mut graph = NodeGraph::new();
        let notify_node = graph.add_node(
            [0.0, 0.0],
            NodeKind::OnAnimNotify {
                actor: actor_name.clone(),
                event_name: "heavy_finisher".to_string(),
            },
        );
        let notify_var = graph.add_node(
            [200.0, 0.0],
            NodeKind::SetVar {
                name: "finisher_fired".to_string(),
                value: Value::Text("yes".to_string()),
            },
        );
        graph.connect((notify_node, 0), (notify_var, 0)).unwrap();

        let hit_node = graph.add_node(
            [0.0, 150.0],
            NodeKind::OnHitboxHit {
                actor: actor_name.clone(),
            },
        );
        let hit_var = graph.add_node(
            [200.0, 150.0],
            NodeKind::SetVar {
                name: "hitbox_landed".to_string(),
                value: Value::Text("yes".to_string()),
            },
        );
        graph.connect((hit_node, 0), (hit_var, 0)).unwrap();

        // Also wire an IsInAnimWindow check triggered by custom event "check_cancel"
        let check_ev = graph.add_node(
            [0.0, 300.0],
            NodeKind::OnCustomEvent {
                name: "check_cancel".to_string(),
            },
        );
        let check_win = graph.add_node(
            [180.0, 300.0],
            NodeKind::IsInAnimWindow {
                actor: actor_name.clone(),
                window_kind: "cancel".to_string(),
            },
        );
        let cancel_yes = graph.add_node(
            [380.0, 280.0],
            NodeKind::SetVar {
                name: "in_cancel".to_string(),
                value: Value::Text("true".to_string()),
            },
        );
        graph.connect((check_ev, 0), (check_win, 0)).unwrap();
        graph.connect((check_win, 0), (cancel_yes, 0)).unwrap();

        state.logic_graph = graph;
        state.logic_runtime.reload_graph(&state.logic_graph);
        let _ = state.take_commands();

        // 1. SetMoveset via LogicEffect
        apply_effect(
            &mut state,
            LogicEffect::SetMoveset {
                actor: String::new(), // empty resolves to first actor
                moveset: "brawler_starter".to_string(),
            },
        );
        assert_eq!(
            state
                .actor_controllers
                .get(&actor_name)
                .and_then(|c| c.moveset_id.as_deref()),
            Some("brawler_starter")
        );

        // 2. PlayAnimation via LogicEffect
        apply_effect(
            &mut state,
            LogicEffect::PlayAnimation {
                actor: actor_name.clone(),
                clip: "light_jab".to_string(),
                blend_in: 0.08,
                looping: false,
            },
        );
        assert_eq!(
            state
                .actor_controllers
                .get(&actor_name)
                .map(|c| c.current_clip_id.as_str()),
            Some("light_jab")
        );

        // Tick into light_jab's CancelWindow (0.18..0.38), accounting for 0.04s hitstop on impact!
        for _ in 0..18 {
            tick_play_mode_anim_controllers(&mut state, 1.0 / 60.0);
        }
        assert!(
            state.logic_runtime.is_actor_in_window(&actor_name, "cancel"),
            "expected cancel window active on light_jab around t=0.26s; actor={actor_name:?}, ctrl={:?}, windows={:?}",
            state.actor_controllers.get(&actor_name),
            state.logic_runtime.active_anim_windows
        );
        dispatch_signal(
            &mut state,
            GameSignal::new("check_cancel", SignalSource::Graph),
        );
        assert_eq!(
            state.blackboard.get("in_cancel").map(Value::as_text).as_deref(),
            Some("true")
        );

        // 3. TriggerAction (`heavy_launcher`, emits `heavy_finisher` notify @ 0.22s & hitbox @ 0.20..0.36s)
        apply_effect(
            &mut state,
            LogicEffect::TriggerAction {
                actor: actor_name.clone(),
                action: "heavy_launcher".to_string(),
            },
        );
        assert_eq!(
            state
                .actor_controllers
                .get(&actor_name)
                .and_then(|c| c.current_action_id.as_deref()),
            Some("heavy_launcher")
        );

        // Step across 0.22s (plus 0.07s hitstop freeze when hitbox connects @ 0.20s) so both HitboxHit & AnimNotify fire!
        for _ in 0..28 {
            tick_play_mode_anim_controllers(&mut state, 1.0 / 60.0);
        }
        assert_eq!(
            state
                .blackboard
                .get("finisher_fired")
                .map(Value::as_text)
                .as_deref(),
            Some("yes"),
            "OnAnimNotify('heavy_finisher') should fire during heavy_launcher"
        );
        assert_eq!(
            state
                .blackboard
                .get("hitbox_landed")
                .map(Value::as_text)
                .as_deref(),
            Some("yes"),
            "OnHitboxHit should fire when heavy_launcher overlaps ArenaZombie"
        );
        let cmds = state.take_commands();
        assert!(
            cmds.iter()
                .any(|c| matches!(c, StudioCommand::ApplyCombatHit { entity_id: 42, .. })),
            "expected StudioCommand::ApplyCombatHit for entity #42"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                StudioCommand::PlaySoundPitched { sound, .. } if sound == "combat.heavy_launch"
            )),
            "expected PlaySfx notify command from heavy_launcher"
        );

        // 4. ScriptEffect::{PlayAnimation, TriggerAction, SetMoveset, ApplyCombatHit} funnel cleanly
        apply_script_effects(
            &mut state,
            vec![
                ScriptEffect::SetMoveset {
                    actor: actor_name.clone(),
                    moveset: "brawler_starter".to_string(),
                },
                ScriptEffect::PlayAnimation {
                    actor: actor_name.clone(),
                    clip: "walk_cycle".to_string(),
                    blend_in: 0.12,
                    looping: true,
                },
                ScriptEffect::ApplyCombatHit {
                    target: "ArenaZombie".to_string(),
                    damage: 7.5,
                    knockback: [0.0, 0.4, 0.3],
                },
            ],
        );
        assert_eq!(
            state
                .actor_controllers
                .get(&actor_name)
                .map(|c| c.current_clip_id.as_str()),
            Some("walk_cycle")
        );
        let script_cmds = state.take_commands();
        assert!(script_cmds.iter().any(|c| matches!(
            c,
            StudioCommand::ApplyCombatHit {
                entity_id: 42,
                damage,
                hurt_ticks: 10,
                ..
            } if (*damage - 7.5).abs() < 1e-3
        )));

        // 5. TriggerAction::PlayAnimation & TriggerMovesetAction execute cleanly
        state.execute_trigger_actions(
            &[TriggerAction::TriggerMovesetAction {
                actor: actor_name.clone(),
                action: "uppercut".to_string(),
            }],
            Vec3::ZERO,
        );
        assert_eq!(
            state
                .actor_controllers
                .get(&actor_name)
                .and_then(|c| c.current_action_id.as_deref()),
            Some("uppercut")
        );
    }

    #[test]
    fn nla_strips_override_additive_and_moveset_bindings_persist_across_save_load() {
        use studio_timeline::{BoneMask, NlaStrip, Sequence};

        let mut state = StudioState::default();
        state.sequence.actors[0].override_additive = false;
        state.sequence.actors[0].add_nla_strip(NlaStrip {
            id: 0,
            clip_id: "walk_cycle".to_string(),
            start_s: 0.5,
            duration_s: 2.5,
            trim_in_s: 0.1,
            speed: 1.25,
            repeat: true,
            blend_in_s: 0.2,
            blend_out_s: 0.2,
            weight: 0.9,
            mask: BoneMask::UpperBody,
            muted: false,
        });
        let actor_name = state.sequence.actors[0].name.clone();
        state
            .actor_moveset_bindings
            .insert(actor_name.clone(), "brawler_starter".to_string());
        state.sync_extensions_to_sequence();

        let json = serde_json::to_string_pretty(&state.sequence).expect("serialize sequence");
        let loaded_seq: Sequence = serde_json::from_str(&json).expect("deserialize sequence");

        let mut restored = StudioState::default();
        restored.sequence = loaded_seq;
        restored.sync_extensions_from_sequence();

        assert!(!restored.sequence.actors[0].override_additive);
        assert_eq!(restored.sequence.actors[0].nla_strips.len(), 1);
        let s = &restored.sequence.actors[0].nla_strips[0];
        assert_eq!(s.clip_id, "walk_cycle");
        assert_eq!(s.mask, BoneMask::UpperBody);
        assert!(s.repeat);
        assert_eq!(
            restored
                .actor_moveset_bindings
                .get(&actor_name)
                .map(String::as_str),
            Some("brawler_starter")
        );
    }
}
