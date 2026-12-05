//! Scene Outliner panel: World/Shaders/Export, Director Camera, Narrative Trigger,
//! Actors & Bone Hierarchy, and imported Blockbench `.bbmodel` props.

use super::theme;
use super::{Selection, StudioState};
use glam::Vec3;
use studio_timeline::{BoneId, RigPalette};

pub fn draw_outliner(state: &mut StudioState, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Scene Tree");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("+ Actor").clicked() {
                let n = state.sequence.actors.len() + 1;
                let idx = state.sequence.add_actor(
                    format!("Actor_{n:02}"),
                    Vec3::new((n as f32 - 1.5) * 1.6, 0.0, 1.5),
                    if n % 2 == 0 {
                        RigPalette::guardian()
                    } else {
                        RigPalette::steve()
                    },
                );
                state.selection = Selection::ActorBone {
                    actor: idx,
                    bone: BoneId::Root,
                };
                state.status_message = format!("Added Actor_{n:02}");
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

            ui.add_space(6.0);
            ui.small(egui::RichText::new("Actors").color(theme::TEXT_MUTED));
            let actor_count = state.sequence.actors.len();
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

            if !state.custom_models.is_empty() {
                ui.add_space(8.0);
                ui.small(egui::RichText::new("Blockbench Props").color(theme::TEXT_MUTED));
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
}
