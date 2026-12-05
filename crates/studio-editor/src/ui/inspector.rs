//! Properties Inspector panel: World/Shaders/Saves/Export, Director Camera,
//! Actor Bones (Skins, Bendable Limbs, 2-Bone IK, Rotations with Auto-Key), IK Targets,
//! Blockbench `.bbmodel` props, and Narrative Trigger Zones.

use super::theme;
use super::workspace::Workspace;
use super::{PlacedModel, Selection, StudioCommand, StudioState};
use crate::gizmo::GizmoMode;
use glam::Vec3;
use std::path::PathBuf;
use studio_logic::{Value, node_inspector};
use studio_rigging::CustomModel;
use studio_timeline::{BoneId, Interpolation};

pub fn draw_inspector(state: &mut StudioState, ui: &mut egui::Ui) {
    if state.workspace == Workspace::Logic {
        draw_logic_node_inspector(state, ui);
        return;
    }

    let t = state.sequence.current_time;
    let interp = state.active_interpolation;
    let eps = 0.5 / state.sequence.fps.max(1.0);
    let auto_key = state.auto_key;

    egui::ScrollArea::vertical()
        .id_salt("studio_inspector_scroll")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Curve:");
                egui::ComboBox::from_id_salt("interp_combo")
                    .selected_text(state.active_interpolation.label())
                    .show_ui(ui, |ui| {
                        for mode in Interpolation::ALL {
                            ui.selectable_value(
                                &mut state.active_interpolation,
                                mode,
                                mode.label(),
                            );
                        }
                    });
            });
            ui.separator();

            match state.selection {
                Selection::WorldStage => {
                    ui.heading("World & Lighting");
                    ui.add(
                        egui::Slider::new(&mut state.time_of_day, 0.0..=1.0).text("Time of Day"),
                    );
                    ui.checkbox(&mut state.overlays.show_stage, "Render Stage");
                    ui.checkbox(&mut state.overlays.show_grid, "Show Grid");
                    ui.checkbox(&mut state.overlays.show_skeleton, "Show Skeleton");
                    ui.checkbox(&mut state.overlays.show_camera_path, "Show Camera Path");
                    ui.checkbox(&mut state.overlays.show_trigger_zone, "Show Trigger Zone");
                    ui.small(format!(
                        "Persisted Voxel Edits: {} blocks",
                        state.sequence.world_edits.len()
                    ));

                    ui.separator();
                    ui.heading("3D Onion Skinning");
                    ui.checkbox(&mut state.overlays.onion_skin_enabled, "Enable Ghost Frames");
                    if state.overlays.onion_skin_enabled {
                        ui.add(
                            egui::Slider::new(&mut state.overlays.onion_skin_prev, 0..=5)
                                .text("Prev (Cyan)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut state.overlays.onion_skin_next, 0..=5)
                                .text("Next (Orange)"),
                        );
                        ui.add(
                            egui::Slider::new(&mut state.overlays.onion_skin_step_frames, 1..=20)
                                .text("Frame Step"),
                        );
                    }

                    ui.separator();
                    ui.heading("Minecraft World (.mca Save)");
                    ui.text_edit_singleline(&mut state.world_save_input);
                    ui.horizontal(|ui| {
                        if ui.button("Load Save").clicked() {
                            let p = PathBuf::from(state.world_save_input.trim());
                            if !p.as_os_str().is_empty() {
                                state.pending_commands.push(StudioCommand::LoadWorldSave(p));
                            }
                        }
                        if ui.button("Default Courtyard").clicked() {
                            state.pending_commands.push(StudioCommand::ResetStudioStage);
                        }
                    });

                    ui.separator();
                    ui.heading("Iris / OptiFine Shader Pack");
                    ui.text_edit_singleline(&mut state.shader_pack_input);
                    ui.horizontal(|ui| {
                        if ui.button("Apply Shader").clicked() {
                            let p = PathBuf::from(state.shader_pack_input.trim());
                            if !p.as_os_str().is_empty() {
                                state
                                    .pending_commands
                                    .push(StudioCommand::LoadShaderPack(Some(p)));
                            }
                        }
                        if ui.button("Disable").clicked() {
                            state
                                .pending_commands
                                .push(StudioCommand::LoadShaderPack(None));
                        }
                    });

                    ui.separator();
                    ui.heading("Import Blockbench (.bbmodel)");
                    ui.text_edit_singleline(&mut state.bbmodel_path_input);
                    if ui.button("Import .bbmodel").clicked() {
                        let p = PathBuf::from(state.bbmodel_path_input.trim());
                        match CustomModel::load_bbmodel(&p) {
                            Ok(model) => {
                                let name = model.name.clone();
                                let has_tex = model.embedded_texture.is_some();
                                let idx = state.custom_models.len();
                                state.custom_models.push(PlacedModel {
                                    model,
                                    position: Vec3::new(-1.8, 0.0, -1.8),
                                    rotation_deg: Vec3::ZERO,
                                    texture_slot: None,
                                });
                                if has_tex {
                                    state
                                        .pending_commands
                                        .push(StudioCommand::UploadBbModelTexture(idx));
                                }
                                state.selection = Selection::CustomModel(idx);
                                state.status_message = if has_tex {
                                    format!("Imported Blockbench '{name}' with embedded texture")
                                } else {
                                    format!("Imported Blockbench '{name}'")
                                };
                            }
                            Err(e) => {
                                state.status_message = format!(".bbmodel error: {e}");
                            }
                        }
                    }

                    ui.separator();
                    ui.heading("Deterministic Render Export");
                    ui.horizontal(|ui| {
                        ui.label("Output:");
                        ui.text_edit_singleline(&mut state.export_dir_input);
                    });
                    ui.add(egui::Slider::new(&mut state.export_fps, 24..=120).text("FPS"));
                    ui.checkbox(&mut state.export_encode_mp4, "Encode MP4 (FFmpeg)");
                    if ui.button("Export Sequence").clicked() {
                        state.pending_commands.push(StudioCommand::ExportSequence {
                            output_dir: PathBuf::from(state.export_dir_input.trim()),
                            fps: state.export_fps,
                            encode_mp4: state.export_encode_mp4,
                        });
                    }
                }
                Selection::DirectorCamera => {
                    ui.heading("Director Camera");
                    let mut pose = state.sequence.camera.sample(t);
                    let mut changed = false;

                    ui.label("Position");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(egui::DragValue::new(&mut pose.position.x).speed(0.05).prefix("X:"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut pose.position.y).speed(0.05).prefix("Y:"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut pose.position.z).speed(0.05).prefix("Z:"))
                            .changed();
                    });

                    ui.label("Look-At Target");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(egui::DragValue::new(&mut pose.target.x).speed(0.05).prefix("X:"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut pose.target.y).speed(0.05).prefix("Y:"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut pose.target.z).speed(0.05).prefix("Z:"))
                            .changed();
                    });

                    changed |= ui
                        .add(egui::Slider::new(&mut pose.fov_degrees, 20.0..=110.0).text("FOV"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut pose.roll_degrees, -90.0..=90.0).text("Roll deg"))
                        .changed();

                    let has_key = state
                        .sequence
                        .camera
                        .position
                        .key_times()
                        .iter()
                        .any(|&kt| (kt - t).abs() <= eps);
                    let manual = ui.button("+ Insert Camera Keyframe (I)").clicked();
                    if manual || (changed && (auto_key || has_key)) {
                        state.sequence.camera.set_key(t, pose, interp);
                    } else if changed {
                        state.status_message =
                            "Auto-Key OFF — enable Auto-Key or click Insert Camera Keyframe"
                                .to_string();
                    }
                }
                Selection::ActorBone { actor, bone } => {
                    let skins = state.available_skins.clone();
                    let Some(rig) = state.sequence.actors.get_mut(actor) else {
                        return;
                    };
                    ui.heading(format!("{} :: {}", rig.name, bone.label()));

                    ui.horizontal(|ui| {
                        ui.label("Skin:");
                        egui::ComboBox::from_id_salt(("skin_combo", actor))
                            .selected_text(&rig.skin_name)
                            .show_ui(ui, |ui| {
                                for s in &skins {
                                    ui.selectable_value(&mut rig.skin_name, s.clone(), s);
                                }
                            });
                    });
                    ui.checkbox(&mut rig.bendable_limbs, "Bendable Limbs (Elbows & Knees)");
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 78.0).max(80.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut state.custom_skin_path_input)
                                .desired_width(w)
                                .hint_text("custom_skin.png"),
                        );
                        if ui.small_button("Load .png").clicked() {
                            let p = PathBuf::from(state.custom_skin_path_input.trim());
                            if !p.as_os_str().is_empty() {
                                state.pending_commands.push(StudioCommand::LoadCustomSkin {
                                    actor,
                                    path: p,
                                });
                            }
                        }
                    });
                    ui.separator();

                    if bone == BoneId::Root {
                        let mut pos = rig.root_position.sample(t, Vec3::ZERO);
                        let mut pos_changed = false;
                        ui.label("Root World Position");
                        ui.horizontal(|ui| {
                            pos_changed |= ui
                                .add(egui::DragValue::new(&mut pos.x).speed(0.05).prefix("X:"))
                                .changed();
                            pos_changed |= ui
                                .add(egui::DragValue::new(&mut pos.y).speed(0.05).prefix("Y:"))
                                .changed();
                            pos_changed |= ui
                                .add(egui::DragValue::new(&mut pos.z).speed(0.05).prefix("Z:"))
                                .changed();
                        });
                        if pos_changed {
                            let has_key = rig
                                .root_position
                                .key_times()
                                .iter()
                                .any(|&kt| (kt - t).abs() <= eps);
                            if auto_key || has_key {
                                rig.root_position.set_key(t, pos, interp);
                            }
                        }
                        ui.add_space(6.0);
                    }

                    if bone.is_limb() {
                        let mut ik_on = rig.is_ik_enabled(bone);
                        if ui
                            .checkbox(&mut ik_on, "Enable 2-Bone IK (3D Handle)")
                            .changed()
                        {
                            rig.set_ik_enabled(bone, ik_on, t, interp);
                            if ik_on {
                                state.selection = Selection::IkTarget { actor, bone };
                                state.gizmo_mode = GizmoMode::Translate;
                                state.status_message = format!(
                                    "2-Bone IK enabled on {} — drag magenta diamond in 3D",
                                    bone.label()
                                );
                                return;
                            }
                        }
                        if !ik_on {
                            let mut bend = rig.limb_bend_at(bone, t);
                            if ui
                                .add(
                                    egui::Slider::new(&mut bend, -135.0..=135.0)
                                        .text("Bend deg"),
                                )
                                .changed()
                            {
                                let has_key = rig
                                    .limb_bends_deg
                                    .get(&bone)
                                    .is_some_and(|ch| {
                                        ch.keys.iter().any(|k| (k.time - t).abs() <= eps)
                                    });
                                if auto_key || has_key {
                                    rig.set_limb_bend(bone, t, bend, interp);
                                }
                            }
                        }
                        ui.add_space(4.0);
                    }

                    let mut rot = rig.bone_rotation_at(bone, t);
                    let mut rot_changed = false;
                    ui.label("Local Rotation (deg)");
                    rot_changed |= ui
                        .add(egui::Slider::new(&mut rot.x, -180.0..=180.0).text("Pitch (X)"))
                        .changed();
                    rot_changed |= ui
                        .add(egui::Slider::new(&mut rot.y, -180.0..=180.0).text("Yaw (Y)"))
                        .changed();
                    rot_changed |= ui
                        .add(egui::Slider::new(&mut rot.z, -180.0..=180.0).text("Roll (Z)"))
                        .changed();

                    let has_rot_key = rig
                        .bone_rotations_deg
                        .get(&bone)
                        .is_some_and(|tr| tr.key_times().iter().any(|&kt| (kt - t).abs() <= eps));

                    if ui.button("+ Insert Bone Keyframe (I)").clicked() {
                        rig.set_bone_rotation(bone, t, rot, interp);
                        if bone == BoneId::Root {
                            let p = rig.root_position.sample(t, Vec3::ZERO);
                            rig.root_position.set_key(t, p, interp);
                        }
                    } else if rot_changed {
                        if auto_key || has_rot_key {
                            rig.set_bone_rotation(bone, t, rot, interp);
                        } else {
                            state.status_message =
                                "Auto-Key OFF — enable Auto-Key or press I to keyframe".to_string();
                        }
                    }

                    if !auto_key {
                        ui.add_space(4.0);
                        ui.small(
                            egui::RichText::new("Auto-Key is OFF — press I to insert new keys")
                                .color(theme::AMBER),
                        );
                    }
                }
                Selection::IkTarget { actor, bone } => {
                    let Some(rig) = state.sequence.actors.get_mut(actor) else {
                        return;
                    };
                    ui.heading(format!("IK Target: {} :: {}", rig.name, bone.label()));
                    let mut target = rig.ik_target_at(bone, t);
                    let mut changed = false;
                    ui.label("World Target Position");
                    ui.horizontal(|ui| {
                        changed |= ui
                            .add(egui::DragValue::new(&mut target.x).speed(0.04).prefix("X:"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut target.y).speed(0.04).prefix("Y:"))
                            .changed();
                        changed |= ui
                            .add(egui::DragValue::new(&mut target.z).speed(0.04).prefix("Z:"))
                            .changed();
                    });
                    let has_key = rig
                        .ik_targets
                        .get(&bone)
                        .is_some_and(|tr| tr.key_times().iter().any(|&kt| (kt - t).abs() <= eps));
                    if ui.button("+ Insert IK Keyframe (I)").clicked()
                        || (changed && (auto_key || has_key))
                    {
                        rig.set_ik_target(bone, t, target, interp);
                    }
                    if ui.button("Disable 2-Bone IK (Back to FK)").clicked() {
                        rig.set_ik_enabled(bone, false, t, interp);
                        state.selection = Selection::ActorBone { actor, bone };
                    }
                }
                Selection::CustomModel(idx) => {
                    if let Some(placed) = state.custom_models.get_mut(idx) {
                        ui.heading(format!("Blockbench: {}", placed.model.name));
                        ui.small(format!(
                            "Cubes: {} | Root Bones: {}",
                            placed.model.cubes.len(),
                            placed.model.root_bones.len()
                        ));
                        ui.label("Position");
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut placed.position.x).speed(0.05).prefix("X:"));
                            ui.add(egui::DragValue::new(&mut placed.position.y).speed(0.05).prefix("Y:"));
                            ui.add(egui::DragValue::new(&mut placed.position.z).speed(0.05).prefix("Z:"));
                        });
                        ui.label("Rotation (deg)");
                        ui.add(egui::Slider::new(&mut placed.rotation_deg.y, -180.0..=180.0).text("Yaw"));
                        ui.add(egui::Slider::new(&mut placed.rotation_deg.x, -180.0..=180.0).text("Pitch"));
                    }
                }
                Selection::TriggerZone => {
                    ui.heading(&state.sequence.trigger.name);
                    ui.label("Center");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut state.sequence.trigger.center.x).speed(0.05).prefix("X:"));
                        ui.add(egui::DragValue::new(&mut state.sequence.trigger.center.y).speed(0.05).prefix("Y:"));
                        ui.add(egui::DragValue::new(&mut state.sequence.trigger.center.z).speed(0.05).prefix("Z:"));
                    });
                    ui.label("Size");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut state.sequence.trigger.size.x).speed(0.05).prefix("W:"));
                        ui.add(egui::DragValue::new(&mut state.sequence.trigger.size.y).speed(0.05).prefix("H:"));
                        ui.add(egui::DragValue::new(&mut state.sequence.trigger.size.z).speed(0.05).prefix("D:"));
                    });
                    ui.separator();
                    ui.label(format!(
                        "Dialogue Nodes: {}",
                        state.sequence.trigger.dialogue.len()
                    ));
                    if ui.button("Test Dialogue Now").clicked() {
                        state.trigger_demo_dialogue();
                    }
                }
            }
        });
}

fn draw_logic_node_inspector(state: &mut StudioState, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .id_salt("logic_node_inspector_scroll")
        .show(ui, |ui| {
            if let Some(node_id) = state.logic_editor_state.primary_selected {
                let changed = node_inspector(ui, &mut state.logic_graph, node_id);
                if changed {
                    state.logic_diagnostics = state.logic_graph.validate();
                    state.sync_extensions_to_sequence();
                    if state.play_session.is_none() {
                        state.logic_runtime.reload_graph(&state.logic_graph);
                    }
                }
            } else {
                ui.heading("Node Inspector");
                ui.add_space(4.0);
                ui.small(
                    egui::RichText::new("Select a node in the Node Graph to edit its properties, or right-click the canvas to add nodes.")
                        .color(theme::TEXT_MUTED),
                );
            }

            ui.add_space(8.0);
            ui.separator();
            ui.strong("Graph Initial Variables");
            ui.add_space(4.0);

            let keys: Vec<String> = state.logic_graph.variables.keys().cloned().collect();
            let mut vars_changed = false;
            if keys.is_empty() {
                ui.small(egui::RichText::new("(no variables defined)").color(theme::TEXT_MUTED));
            } else {
                for key in keys {
                    if let Some(val) = state.logic_graph.variables.get_mut(&key) {
                        ui.horizontal(|ui| {
                            ui.monospace(&key);
                            ui.label("=");
                            match val {
                                Value::Bool(b) => {
                                    vars_changed |= ui.checkbox(b, "").changed();
                                }
                                Value::Number(n) => {
                                    vars_changed |= ui
                                        .add(egui::DragValue::new(n).speed(0.1))
                                        .changed();
                                }
                                Value::Text(s) | Value::Entity(s) => {
                                    vars_changed |= ui
                                        .add(
                                            egui::TextEdit::singleline(s)
                                                .desired_width(f32::INFINITY),
                                        )
                                        .changed();
                                }
                            }
                        });
                    }
                }
            }
            if vars_changed {
                state.sync_extensions_to_sequence();
                if state.play_session.is_none() {
                    state.logic_runtime.reload_graph(&state.logic_graph);
                }
            }
        });
}
