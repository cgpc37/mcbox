//! Pose Library Panel & Preset Persistence (`sequence.extensions["pose_library"]`).
//!
//! Includes 7 built-in presets (`Idle`, `Walk` 2-key cycle, `Wave`, `Sit`, `Hero`, `T-Pose`, `Reset`)
//! plus user-saved poses captured from the currently selected actor at the playhead.

use super::theme;
use super::StudioState;
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use studio_timeline::{BoneId, Interpolation, RigTrack};

/// A saved humanoid character pose (single-frame or 2-key cycle like Walk).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PosePreset {
    pub name: String,
    #[serde(default)]
    pub built_in: bool,
    #[serde(default)]
    pub bone_rotations: BTreeMap<BoneId, [f32; 3]>,
    #[serde(default)]
    pub limb_bends: BTreeMap<BoneId, f32>,
    #[serde(default)]
    pub second_frame_rotations: Option<BTreeMap<BoneId, [f32; 3]>>,
    #[serde(default)]
    pub second_frame_bends: Option<BTreeMap<BoneId, f32>>,
    #[serde(default)]
    pub cycle_offset_secs: f64,
}

/// Manages built-in + user-saved poses and persistence via `Sequence.extensions`.
#[derive(Clone, Debug)]
pub struct PoseLibrary {
    pub built_in: Vec<PosePreset>,
    pub user_poses: Vec<PosePreset>,
    pub new_pose_name: String,
}

impl Default for PoseLibrary {
    fn default() -> Self {
        Self {
            built_in: default_builtin_poses(),
            user_poses: Vec::new(),
            new_pose_name: "My Pose".to_string(),
        }
    }
}

impl PoseLibrary {
    /// Captures the actor's evaluated rotations and limb bends at `time` into a `PosePreset`.
    pub fn capture_from_actor(name: String, rig: &RigTrack, time: f64) -> PosePreset {
        let mut bone_rotations = BTreeMap::new();
        let mut limb_bends = BTreeMap::new();
        for bone in BoneId::ALL {
            let r = rig.bone_rotation_at(bone, time);
            bone_rotations.insert(bone, r.to_array());
            if bone.is_limb() {
                limb_bends.insert(bone, rig.limb_bend_at(bone, time));
            }
        }
        PosePreset {
            name,
            built_in: false,
            bone_rotations,
            limb_bends,
            second_frame_rotations: None,
            second_frame_bends: None,
            cycle_offset_secs: 0.0,
        }
    }

    /// Serializes user poses for `sequence.extensions["pose_library"]`.
    pub fn to_extension_value(&self) -> serde_json::Value {
        serde_json::to_value(&self.user_poses).unwrap_or_else(|_| serde_json::json!([]))
    }

    /// Loads user poses from `sequence.extensions["pose_library"]`.
    pub fn load_from_extension_value(&mut self, val: &serde_json::Value) {
        if let Ok(mut list) = serde_json::from_value::<Vec<PosePreset>>(val.clone()) {
            for p in &mut list {
                p.built_in = false;
            }
            self.user_poses = list;
        }
    }
}

/// Applies `pose` to `rig` at `time`, inserting keyframes (and a second keyframe for 2-key cycles).
pub fn apply_pose_to_actor(
    rig: &mut RigTrack,
    pose: &PosePreset,
    time: f64,
    interp: Interpolation,
) {
    for bone in BoneId::ALL {
        let rot = pose
            .bone_rotations
            .get(&bone)
            .copied()
            .map(Vec3::from_array)
            .unwrap_or(Vec3::ZERO);
        rig.set_bone_rotation(bone, time, rot, interp);
        if bone.is_limb() {
            let bend = pose.limb_bends.get(&bone).copied().unwrap_or(0.0);
            rig.set_limb_bend(bone, time, bend, interp);
        }
    }

    if let Some(second_rots) = &pose.second_frame_rotations {
        let t2 = time + pose.cycle_offset_secs.max(0.1);
        for bone in BoneId::ALL {
            let rot = second_rots
                .get(&bone)
                .copied()
                .map(Vec3::from_array)
                .unwrap_or(Vec3::ZERO);
            rig.set_bone_rotation(bone, t2, rot, interp);
            if bone.is_limb() {
                let bend = pose
                    .second_frame_bends
                    .as_ref()
                    .and_then(|m| m.get(&bone))
                    .copied()
                    .unwrap_or(0.0);
                rig.set_limb_bend(bone, t2, bend, interp);
            }
        }
    }
}

/// Built-in 7-preset Minecraft humanoid pose catalog.
pub fn default_builtin_poses() -> Vec<PosePreset> {
    let mk = |name: &str,
              rots: &[(BoneId, [f32; 3])],
              bends: &[(BoneId, f32)]|
     -> PosePreset {
        PosePreset {
            name: name.to_string(),
            built_in: true,
            bone_rotations: rots.iter().copied().collect(),
            limb_bends: bends.iter().copied().collect(),
            second_frame_rotations: None,
            second_frame_bends: None,
            cycle_offset_secs: 0.0,
        }
    };

    let idle = mk(
        "Idle",
        &[
            (BoneId::Head, [-3.0, 6.0, 0.0]),
            (BoneId::Body, [0.0, 0.0, 0.0]),
            (BoneId::RightArm, [-6.0, 0.0, 5.0]),
            (BoneId::LeftArm, [-4.0, 0.0, -5.0]),
            (BoneId::RightLeg, [3.0, 0.0, 2.0]),
            (BoneId::LeftLeg, [-3.0, 0.0, -2.0]),
        ],
        &[
            (BoneId::RightArm, -14.0),
            (BoneId::LeftArm, -12.0),
            (BoneId::RightLeg, 4.0),
            (BoneId::LeftLeg, 4.0),
        ],
    );

    let mut walk = mk(
        "Walk (2-Key)",
        &[
            (BoneId::Body, [4.0, 0.0, 0.0]),
            (BoneId::Head, [-2.0, 0.0, 0.0]),
            (BoneId::LeftLeg, [34.0, 0.0, 0.0]),
            (BoneId::RightLeg, [-34.0, 0.0, 0.0]),
            (BoneId::RightArm, [26.0, 0.0, 4.0]),
            (BoneId::LeftArm, [-26.0, 0.0, -4.0]),
        ],
        &[
            (BoneId::LeftLeg, 26.0),
            (BoneId::RightLeg, 6.0),
            (BoneId::RightArm, -20.0),
            (BoneId::LeftArm, -16.0),
        ],
    );
    walk.second_frame_rotations = Some(
        [
            (BoneId::Body, [4.0, 0.0, 0.0]),
            (BoneId::Head, [-2.0, 0.0, 0.0]),
            (BoneId::LeftLeg, [-34.0, 0.0, 0.0]),
            (BoneId::RightLeg, [34.0, 0.0, 0.0]),
            (BoneId::RightArm, [-26.0, 0.0, 4.0]),
            (BoneId::LeftArm, [26.0, 0.0, -4.0]),
        ]
        .into_iter()
        .collect(),
    );
    walk.second_frame_bends = Some(
        [
            (BoneId::LeftLeg, 6.0),
            (BoneId::RightLeg, 26.0),
            (BoneId::RightArm, -16.0),
            (BoneId::LeftArm, -20.0),
        ]
        .into_iter()
        .collect(),
    );
    walk.cycle_offset_secs = 0.45;

    let wave = mk(
        "Wave",
        &[
            (BoneId::Head, [-6.0, 10.0, 5.0]),
            (BoneId::RightArm, [-145.0, 0.0, 28.0]),
            (BoneId::LeftArm, [-10.0, 0.0, -8.0]),
            (BoneId::RightLeg, [2.0, 0.0, 2.0]),
            (BoneId::LeftLeg, [-2.0, 0.0, -2.0]),
        ],
        &[(BoneId::RightArm, -38.0), (BoneId::LeftArm, -16.0)],
    );

    let sit = mk(
        "Sit",
        &[
            (BoneId::Body, [-6.0, 0.0, 0.0]),
            (BoneId::Head, [4.0, 0.0, 0.0]),
            (BoneId::RightLeg, [-84.0, 8.0, 4.0]),
            (BoneId::LeftLeg, [-84.0, -8.0, -4.0]),
            (BoneId::RightArm, [-28.0, 0.0, 8.0]),
            (BoneId::LeftArm, [-28.0, 0.0, -8.0]),
        ],
        &[
            (BoneId::RightLeg, 74.0),
            (BoneId::LeftLeg, 74.0),
            (BoneId::RightArm, -24.0),
            (BoneId::LeftArm, -24.0),
        ],
    );

    let hero = mk(
        "Hero",
        &[
            (BoneId::Body, [-8.0, -12.0, 0.0]),
            (BoneId::Head, [-6.0, 14.0, 0.0]),
            (BoneId::RightArm, [-125.0, -15.0, 22.0]),
            (BoneId::LeftArm, [24.0, 18.0, -24.0]),
            (BoneId::RightLeg, [-18.0, 0.0, 10.0]),
            (BoneId::LeftLeg, [20.0, 0.0, -10.0]),
        ],
        &[
            (BoneId::RightArm, -22.0),
            (BoneId::LeftArm, -48.0),
            (BoneId::RightLeg, 18.0),
            (BoneId::LeftLeg, 10.0),
        ],
    );

    let t_pose = mk(
        "T-Pose",
        &[
            (BoneId::RightArm, [0.0, 0.0, 90.0]),
            (BoneId::LeftArm, [0.0, 0.0, -90.0]),
        ],
        &[],
    );

    let reset = mk("Reset", &[], &[]);

    vec![idle, walk, wave, sit, hero, t_pose, reset]
}

pub fn draw_pose_library(state: &mut StudioState, ui: &mut egui::Ui) {
    let target_actor_idx = state
        .selected_actor_bone()
        .map(|(a, _)| a)
        .unwrap_or(0);
    let actor_label = state
        .sequence
        .actors
        .get(target_actor_idx)
        .map(|r| r.name.clone())
        .unwrap_or_else(|| "No Actor".to_string());

    ui.horizontal(|ui| {
        ui.strong("Pose Library");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.small(
                egui::RichText::new(&actor_label).color(theme::ACCENT_GREEN_BRIGHT),
            );
        });
    });

    // Save current pose row
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 88.0).max(80.0);
        ui.add(
            egui::TextEdit::singleline(&mut state.pose_library.new_pose_name)
                .desired_width(w)
                .hint_text("Pose name..."),
        );
        if ui
            .button("Save Pose")
            .on_hover_text("Capture the selected actor's current bone pose at the playhead")
            .clicked()
            && let Some(rig) = state.sequence.actors.get(target_actor_idx)
        {
            let name = state.pose_library.new_pose_name.trim().to_string();
            let name = if name.is_empty() {
                format!("Pose {}", state.pose_library.user_poses.len() + 1)
            } else {
                name
            };
            let preset =
                PoseLibrary::capture_from_actor(name.clone(), rig, state.sequence.current_time);
            if let Some(existing) = state
                .pose_library
                .user_poses
                .iter_mut()
                .find(|p| p.name == name)
            {
                *existing = preset;
            } else {
                state.pose_library.user_poses.push(preset);
            }
            state.sync_extensions_to_sequence();
            state.status_message = format!("Saved pose '{name}' from {actor_label}");
        }
    });
    ui.separator();

    let mut apply_preset: Option<PosePreset> = None;
    let mut delete_user_idx: Option<usize> = None;

    egui::ScrollArea::vertical()
        .id_salt("pose_library_scroll")
        .show(ui, |ui| {
            ui.small(egui::RichText::new("Built-in Poses").color(theme::TEXT_MUTED));
            ui.add_space(4.0);
            draw_pose_grid(ui, &state.pose_library.built_in, &mut apply_preset, None);

            if !state.pose_library.user_poses.is_empty() {
                ui.add_space(8.0);
                ui.separator();
                ui.small(egui::RichText::new("Saved Poses").color(theme::TEXT_MUTED));
                ui.add_space(4.0);
                draw_pose_grid(
                    ui,
                    &state.pose_library.user_poses,
                    &mut apply_preset,
                    Some(&mut delete_user_idx),
                );
            }
        });

    if let Some(idx) = delete_user_idx
        && idx < state.pose_library.user_poses.len()
    {
        let removed = state.pose_library.user_poses.remove(idx);
        state.sync_extensions_to_sequence();
        state.status_message = format!("Deleted pose '{}'", removed.name);
    }

    if let Some(pose) = apply_preset {
        let t = state.sequence.current_time;
        let interp = state.active_interpolation;
        if let Some(rig) = state.sequence.actors.get_mut(target_actor_idx) {
            apply_pose_to_actor(rig, &pose, t, interp);
            let name = rig.name.clone();
            state.status_message = format!(
                "Applied pose '{}' to {} @ frame {}",
                pose.name,
                name,
                state.sequence.current_frame()
            );
        }
    }
}

fn draw_pose_grid(
    ui: &mut egui::Ui,
    poses: &[PosePreset],
    out_apply: &mut Option<PosePreset>,
    mut out_delete: Option<&mut Option<usize>>,
) {
    let avail = ui.available_width().max(160.0);
    let cols = if avail >= 270.0 { 3 } else { 2 };
    let gap = 6.0;
    let card_w = ((avail - gap * (cols - 1) as f32) / cols as f32).max(74.0);
    let card_h = 58.0;

    egui::Grid::new(if out_delete.is_some() {
        "user_poses_grid"
    } else {
        "builtin_poses_grid"
    })
    .num_columns(cols)
    .spacing([gap, gap])
    .show(ui, |ui| {
        for (idx, pose) in poses.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
            let hovered = resp.hovered();
            let fill = if hovered {
                theme::BG_HOVER
            } else {
                theme::BG_SURFACE
            };
            let stroke = if hovered {
                Stroke::new(1.2, theme::ACCENT_GREEN)
            } else {
                Stroke::new(1.0, theme::BORDER_SUBTLE)
            };
            let painter = ui.painter();
            painter.rect_filled(rect, theme::CORNER_RADIUS_F32, fill);
            painter.rect_stroke(
                rect,
                theme::CORNER_RADIUS_F32,
                stroke,
                egui::StrokeKind::Inside,
            );

            // Stick-figure preview on top portion of the pose card
            let icon_rect = Rect::from_min_max(
                rect.left_top() + Vec2::new(6.0, 4.0),
                Pos2::new(rect.right() - 6.0, rect.bottom() - 18.0),
            );
            draw_pose_silhouette(
                painter,
                icon_rect,
                pose,
                if hovered {
                    theme::ACCENT_GREEN_BRIGHT
                } else {
                    theme::TEXT_SECONDARY
                },
            );

            painter.text(
                Pos2::new(rect.center().x, rect.bottom() - 9.0),
                Align2::CENTER_CENTER,
                &pose.name,
                FontId::proportional(11.0),
                if hovered {
                    Color32::WHITE
                } else {
                    theme::TEXT_PRIMARY
                },
            );

            // Small delete 'x' corner for user poses
            let mut deleted_this = false;
            if let Some(del_slot) = out_delete.as_deref_mut() {
                let x_rect = Rect::from_min_size(
                    Pos2::new(rect.right() - 16.0, rect.top() + 2.0),
                    Vec2::splat(14.0),
                );
                let x_hov = ui
                    .input(|i| i.pointer.hover_pos())
                    .is_some_and(|p| x_rect.contains(p));
                painter.text(
                    x_rect.center(),
                    Align2::CENTER_CENTER,
                    "x",
                    FontId::monospace(10.0),
                    if x_hov {
                        theme::DANGER_RED
                    } else {
                        theme::TEXT_MUTED
                    },
                );
                if resp.clicked() && x_hov {
                    *del_slot = Some(idx);
                    deleted_this = true;
                }
            }

            if resp.clicked() && !deleted_this {
                *out_apply = Some(pose.clone());
            }
            resp.on_hover_text(if pose.second_frame_rotations.is_some() {
                format!(
                    "Apply '{}' (inserts 2-key cycle at playhead + {:.2}s)",
                    pose.name, pose.cycle_offset_secs
                )
            } else {
                format!("Apply '{}' pose to selected actor at playhead", pose.name)
            });

            if (idx + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
}

fn draw_pose_silhouette(painter: &egui::Painter, rect: Rect, pose: &PosePreset, col: Color32) {
    let cx = rect.center().x;
    let head_y = rect.top() + 6.0;
    let shoulder_y = head_y + 6.0;
    let hip_y = shoulder_y + 11.0;
    let st = Stroke::new(1.8, col);

    painter.circle_stroke(Pos2::new(cx, head_y), 3.6, st);
    painter.line_segment([Pos2::new(cx, shoulder_y), Pos2::new(cx, hip_y)], st);

    let arm_dir = |bone: BoneId, side: f32| -> Vec2 {
        let rot = pose.bone_rotations.get(&bone).copied().unwrap_or([0.0; 3]);
        // Map roll (Z) & pitch (X) to expressive 2D preview angle
        let z_rad = rot[2].to_radians();
        let x_lift = (-rot[0] / 180.0).clamp(-1.0, 1.0);
        let dx = side * (0.28 + z_rad.sin().abs() * 0.72);
        let dy = (1.0 - x_lift * 1.45 - z_rad.sin().abs() * 0.65).clamp(-1.0, 1.0);
        Vec2::new(dx, dy).normalized() * 10.5
    };

    let leg_dir = |bone: BoneId, side: f32| -> Vec2 {
        let rot = pose.bone_rotations.get(&bone).copied().unwrap_or([0.0; 3]);
        let spread = side * 0.28 + (rot[0] / 95.0) * 0.55;
        let dy = (1.0 - (rot[0].abs() / 160.0) * 0.45).max(0.35);
        Vec2::new(spread, dy).normalized() * 11.0
    };

    let sh_l = Pos2::new(cx - 2.5, shoulder_y);
    let sh_r = Pos2::new(cx + 2.5, shoulder_y);
    painter.line_segment([sh_l, sh_l + arm_dir(BoneId::RightArm, -1.0)], st);
    painter.line_segment([sh_r, sh_r + arm_dir(BoneId::LeftArm, 1.0)], st);

    let hp_l = Pos2::new(cx - 2.0, hip_y);
    let hp_r = Pos2::new(cx + 2.0, hip_y);
    painter.line_segment([hp_l, hp_l + leg_dir(BoneId::RightLeg, -1.0)], st);
    painter.line_segment([hp_r, hp_r + leg_dir(BoneId::LeftLeg, 1.0)], st);
}
