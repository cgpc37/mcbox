//! Scene Outliner panel: World/Shaders/Export, Director Camera, Dynamic Lights,
//! Triggers & Interactions, Particle Emitters, Timeline Actors & Bone Hierarchy,
//! 3D Models (`.bbmodel`), and Live Horizon Minecraft Entities.

use super::theme;
use super::{Selection, StudioCommand, StudioState};
use crate::gizmo::GizmoMode;
use egui::RichText;
use studio_cinematics::ParticleKind;
use studio_timeline::BoneId;

pub fn draw_outliner(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Scene Tree");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("+ Actor").clicked() {
                let pos = state.default_insert_anchor();
                let skin = if state.sequence.actors.len().is_multiple_of(2) {
                    "steve"
                } else {
                    "kai"
                };
                state.insert_animated_actor_at(skin, pos);
            }
        });
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("scene_outliner_scroll")
        .show(ui, |ui| {
            ui.selectable_value(
                &mut state.selection,
                Selection::WorldStage,
                "[World] Shaders & Export",
            );
            ui.selectable_value(
                &mut state.selection,
                Selection::DirectorCamera,
                "[Cam] Director Camera",
            );
            ui.selectable_value(
                &mut state.selection,
                Selection::TriggerZone,
                format!("[Zone] {}", state.sequence.trigger.name),
            );

            // 1. Dynamic Lights (N) with + Point and + Spot quick-add buttons
            ui.add_space(6.0);
            let light_count = state.cinematics.lighting.lights.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("Dynamic Lights ({light_count})"))
                    .strong()
                    .color(theme::AMBER),
            )
            .id_salt("outliner_dynamic_lights")
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .small_button("+ Point")
                        .on_hover_text("Add a warm 2800K Point Light at viewport camera focus")
                        .clicked()
                    {
                        let anchor = state.default_insert_anchor();
                        state.insert_warm_point_light_at(anchor);
                    }
                    if ui
                        .small_button("+ Spot")
                        .on_hover_text("Add a Volumetric Spotlight at viewport camera focus")
                        .clicked()
                    {
                        let anchor = state.default_insert_anchor();
                        state.insert_volumetric_spotlight_at(anchor);
                    }
                });
                if state.cinematics.lighting.lights.is_empty() {
                    ui.small(RichText::new("(no dynamic lights)").color(theme::TEXT_MUTED));
                } else {
                    let mut picked_light: Option<usize> = None;
                    for (idx, light) in state.cinematics.lighting.lights.iter().enumerate() {
                        let selected = state.selection == Selection::SceneLight(idx);
                        let status = if light.enabled { "" } else { " [off]" };
                        let label = format!(
                            "[{}] {}{status} ({:.0},{:.0},{:.0})",
                            light.kind.short_badge(),
                            light.name,
                            light.position.x,
                            light.position.y,
                            light.position.z
                        );
                        if ui.selectable_label(selected, label).clicked() {
                            picked_light = Some(idx);
                        }
                    }
                    if let Some(idx) = picked_light {
                        state.selection = Selection::SceneLight(idx);
                        state.cinematics.lighting.selected_light = Some(idx);
                        state.gizmo_mode = GizmoMode::Translate;
                    }
                }
            });

            // 2. Triggers & Interactions (N) with + Zone and + [E] Talk quick-add buttons
            ui.add_space(4.0);
            let inter_count = state.npc_world.interactions.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("Triggers & Interactions ({inter_count})"))
                    .strong()
                    .color(theme::CYAN),
            )
            .id_salt("outliner_triggers_interactions")
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .small_button("+ Zone")
                        .on_hover_text("Add a Walk-In Trigger Zone at viewport camera focus")
                        .clicked()
                    {
                        let anchor = state.default_insert_anchor();
                        state.insert_trigger_zone_at(anchor);
                    }
                    if ui
                        .small_button("+ [E] Talk")
                        .on_hover_text("Add an [E] NPC Talk interaction at viewport camera focus")
                        .clicked()
                    {
                        let anchor = state.default_insert_anchor();
                        state.insert_npc_talk_interaction_at("NPC_Guardian_02", anchor);
                    }
                });
                if state.npc_world.interactions.is_empty() {
                    ui.small(
                        RichText::new("(no triggers or interactions)").color(theme::TEXT_MUTED),
                    );
                } else {
                    let mut picked_inter: Option<usize> = None;
                    for (idx, inter) in state.npc_world.interactions.iter().enumerate() {
                        let selected = state.selection == Selection::Interaction(idx);
                        let label = format!(
                            "[{}] {} ({:.0},{:.0},{:.0})",
                            inter.kind.label(),
                            inter.label,
                            inter.position.x,
                            inter.position.y,
                            inter.position.z
                        );
                        if ui.selectable_label(selected, label).clicked() {
                            picked_inter = Some(idx);
                        }
                    }
                    if let Some(idx) = picked_inter {
                        state.selection = Selection::Interaction(idx);
                        state.gizmo_mode = GizmoMode::Translate;
                    }
                }
            });

            // 3. Particle Emitters (N) with + Emitter quick-add button
            ui.add_space(4.0);
            let emit_count = state.cinematics.lighting.emitters.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("Particle Emitters ({emit_count})"))
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            )
            .id_salt("outliner_particle_emitters")
            .default_open(emit_count > 0)
            .show(ui, |ui| {
                if ui
                    .small_button("+ Emitter")
                    .on_hover_text("Add a Magic Particle Emitter at viewport camera focus")
                    .clicked()
                {
                    let anchor = state.default_insert_anchor();
                    state.insert_particle_emitter_at(ParticleKind::Magic, anchor);
                }
                if state.cinematics.lighting.emitters.is_empty() {
                    ui.small(RichText::new("(no particle emitters)").color(theme::TEXT_MUTED));
                } else {
                    let mut picked_emit: Option<usize> = None;
                    for (idx, emitter) in state.cinematics.lighting.emitters.iter().enumerate() {
                        let selected = state.selection == Selection::ParticleEmitter(idx);
                        let status = if emitter.enabled { "" } else { " [off]" };
                        let label = format!(
                            "[{}] {}{status} ({:.0},{:.0},{:.0})",
                            emitter.kind.label(),
                            emitter.name,
                            emitter.position.x,
                            emitter.position.y,
                            emitter.position.z
                        );
                        if ui.selectable_label(selected, label).clicked() {
                            picked_emit = Some(idx);
                        }
                    }
                    if let Some(idx) = picked_emit {
                        state.selection = Selection::ParticleEmitter(idx);
                        state.gizmo_mode = GizmoMode::Translate;
                    }
                }
            });

            // 4. Timeline Actors (N)
            ui.add_space(4.0);
            let actor_count = state.sequence.actors.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("Timeline Actors ({actor_count})")).strong(),
            )
            .id_salt("outliner_timeline_actors")
            .default_open(true)
            .show(ui, |ui| {
                for actor_idx in 0..actor_count {
                    let actor_name = state.sequence.actors[actor_idx].name.clone();
                    egui::CollapsingHeader::new(format!("[Rig] {actor_name}"))
                        .id_salt(("actor_tree", actor_idx))
                        .default_open(actor_idx == 0)
                        .show(ui, |ui| {
                            for bone in BoneId::ALL {
                                let indent = match bone {
                                    BoneId::Root => "",
                                    BoneId::Body => "  > ",
                                    _ => "      > ",
                                };
                                ui.selectable_value(
                                    &mut state.selection,
                                    Selection::ActorBone {
                                        actor: actor_idx,
                                        bone,
                                    },
                                    format!("{indent}{}", bone.label()),
                                );
                            }
                        });
                }
            });

            // 5. 3D Models (.bbmodel) (N)
            ui.add_space(4.0);
            let model_count = state.custom_models.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("3D Models (.bbmodel) ({model_count})")).strong(),
            )
            .id_salt("outliner_custom_models")
            .default_open(model_count > 0)
            .show(ui, |ui| {
                if state.custom_models.is_empty() {
                    ui.small(
                        RichText::new("Right-click 3D Viewport to insert 3D Props or import .bbmodel")
                            .color(theme::TEXT_MUTED),
                    );
                } else {
                    for (i, placed) in state.custom_models.iter().enumerate() {
                        ui.selectable_value(
                            &mut state.selection,
                            Selection::CustomModel(i),
                            format!(
                                "[Model] {} ({} cubes)",
                                placed.model.name,
                                placed.model.cubes.len()
                            ),
                        );
                    }
                }
            });

            // 6. Live Minecraft 26.3 Entities streamed from Horizon + quick Summon form
            ui.add_space(6.0);
            ui.separator();
            let ent_count = state.telemetry.entities.len();
            egui::CollapsingHeader::new(
                RichText::new(format!("Live Minecraft Entities ({ent_count})"))
                    .strong()
                    .color(theme::ACCENT_GREEN_BRIGHT),
            )
            .id_salt("outliner_live_mc_entities")
            .default_open(true)
            .show(ui, |ui| {
                // Quick Summon Form
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.small(
                        RichText::new("Summon Entity at Camera Focus").color(theme::TEXT_MUTED),
                    );
                    ui.add_space(2.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut state.summon_entity_kind)
                            .desired_width(f32::INFINITY)
                            .hint_text("minecraft:villager"),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (label, id) in [
                            ("Villager", "minecraft:villager"),
                            ("Warden", "minecraft:warden"),
                            ("Allay", "minecraft:allay"),
                            ("Iron Golem", "minecraft:iron_golem"),
                        ] {
                            if ui.small_button(label).clicked() {
                                state.summon_entity_kind = id.to_string();
                            }
                        }
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut state.summon_entity_name)
                            .desired_width(f32::INFINITY)
                            .hint_text("Custom Name (optional)"),
                    );
                    if ui
                        .button("Summon")
                        .on_hover_text(
                            "Summon this real Minecraft 26.3 entity at the active viewport camera focus",
                        )
                        .clicked()
                    {
                        let kind = state.summon_entity_kind.trim().to_string();
                        if !kind.is_empty() {
                            let pos = state.default_insert_anchor();
                            let custom_name = state.summon_entity_name.trim().to_string();
                            state.pending_commands.push(StudioCommand::SummonEntity {
                                kind: kind.clone(),
                                pos,
                                custom_name: custom_name.clone(),
                            });
                            state.push_event_log(format!(
                                "[summon] {kind} '{}' @ ({:.1},{:.1},{:.1})",
                                custom_name, pos.x, pos.y, pos.z
                            ));
                            state.status_message = format!("Summoned {kind}");
                        }
                    }
                });

                ui.add_space(4.0);
                if state.telemetry.entities.is_empty() {
                    ui.small(
                        RichText::new(if state.telemetry.in_world {
                            "No live entities reported nearby."
                        } else {
                            "Open a World Project to inspect live Minecraft entities."
                        })
                        .color(theme::TEXT_MUTED),
                    );
                } else {
                    let mut picked: Option<u32> = None;
                    for ent in &state.telemetry.entities {
                        let selected = state.selection == Selection::LiveEntity(ent.id)
                            || state.telemetry.selected_entity_id == Some(ent.id);
                        let tag = if ent.is_mob { "[Mob]" } else { "[Ent]" };
                        let short_kind = ent
                            .kind
                            .strip_prefix("minecraft:")
                            .unwrap_or(&ent.kind);
                        let label = match &ent.custom_name {
                            Some(name) if !name.trim().is_empty() => {
                                format!(
                                    "{tag} {name} ({short_kind}) ({:.0},{:.0},{:.0})",
                                    ent.pos.x, ent.pos.y, ent.pos.z
                                )
                            }
                            _ => format!(
                                "{tag} {short_kind} #{} ({:.0},{:.0},{:.0})",
                                ent.id, ent.pos.x, ent.pos.y, ent.pos.z
                            ),
                        };
                        if ui.selectable_label(selected, label).clicked() {
                            picked = Some(ent.id);
                        }
                    }
                    if let Some(id) = picked {
                        state.telemetry.selected_entity_id = Some(id);
                        state.selection = Selection::LiveEntity(id);
                        state.status_message = format!("Selected live entity #{id}");
                    }
                }
            });
        });
}
