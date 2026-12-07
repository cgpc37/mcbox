//! Properties Inspector v2 panel: Blender 4.2 matte graphite progressive disclosure,
//! overflow-proof `studio_ui_kit` property rows & sliders, actionable `WorldStage` Environment &
//! Quick Insert, Visual "WHEN -> DO" Trigger & Interaction Builder bridged 1-click to the Node
//! Graph, calm empty states, and automatic [`EditBoundary`] undo transaction tracking across all
//! selection types.

use super::theme;
use super::workspace::Workspace;
use super::{PlacedModel, Selection, StudioCommand, StudioState, StudioTab};
use crate::edit_history::{EditBoundary, edit_boundary};
use crate::gizmo::GizmoMode;
use egui::{Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};
use glam::Vec3;
use std::path::PathBuf;
use studio_cinematics::{
    AtmosphereConfig, AtmospherePreset, LightKind, ParticleEmitter, ParticleKind, PostFxPreset,
    SceneLight, kelvin_to_rgb,
};
use studio_gameplay::{InteractionKind, TriggerAction};
use studio_logic::{NodeKind, Value, node_inspector};
use studio_rigging::CustomModel;
use studio_timeline::{BoneId, CameraPose, Interpolation};

const POS_DRAG_SPEED: f64 = 0.05;
const SIZE_DRAG_SPEED: f64 = 0.05;
const DIR_DRAG_SPEED: f64 = 0.02;
const NUM_DRAG_SPEED: f64 = 0.1;

const ACCENT_BLUE_BORDER: Color32 = Color32::from_rgb(106, 148, 212);
const SOFT_BLUE_TEXT: Color32 = Color32::from_rgb(142, 180, 232);

/// Blender 4.2 matte segmented toggle chip (`ACCENT_BLUE` active, `BG_ELEVATED` idle).
fn blender_toggle_chip(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    label: &str,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let mut text = RichText::new(label).size(10.5).color(if active {
        Color32::WHITE
    } else {
        theme::TEXT_SECONDARY
    });
    if active {
        text = text.strong();
    }
    let btn = egui::Button::new(text)
        .fill(if active {
            theme::ACCENT_BLUE
        } else {
            theme::BG_ELEVATED
        })
        .stroke(Stroke::new(
            1.0,
            if active {
                ACCENT_BLUE_BORDER
            } else {
                theme::BORDER_SUBTLE
            },
        ))
        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
    let resp = ui.add_sized([width, height], btn);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Full-width or fixed-width Blender 4.2 primary steel-blue button.
fn blender_primary_cta(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(11.0)
            .strong()
            .color(Color32::WHITE),
    )
    .fill(theme::ACCENT_BLUE)
    .stroke(Stroke::new(1.0, ACCENT_BLUE_BORDER))
    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8));
    let resp = ui.add_sized([width, height], btn);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Muted industrial green CTA reserved strictly for Play / Test trigger actions.
fn blender_test_cta(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let fill = if hovered {
            theme::ACCENT_GREEN
        } else {
            theme::ACCENT_GREEN_SOLID_BG
        };
        let stroke_col = if hovered {
            theme::ACCENT_GREEN_BRIGHT
        } else {
            theme::ACCENT_GREEN
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CORNER_RADIUS_U8),
            fill,
            Stroke::new(1.0, stroke_col),
            StrokeKind::Inside,
        );
        let galley = painter.layout_no_wrap(
            label.to_string(),
            egui::FontId::proportional(11.0),
            Color32::WHITE,
        );
        let icon_sz = 10.0f32;
        let gap = 5.0f32;
        let content_w = icon_sz + gap + galley.size().x;
        let start_x = (rect.center().x - content_w * 0.5).max(rect.left() + 5.0);
        let play_rect = Rect::from_min_size(
            Pos2::new(start_x, rect.center().y - icon_sz * 0.5),
            Vec2::splat(icon_sz),
        );
        theme::paint_play(painter, play_rect, Color32::WHITE);
        let text_pos = Pos2::new(
            start_x + icon_sz + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        painter
            .with_clip_rect(rect.shrink(2.0))
            .galley(text_pos, galley, Color32::WHITE);
    }
    if !tooltip.is_empty() {
        resp = resp.on_hover_text(tooltip);
    }
    resp
}

/// Renders a compact matte Blender 4.2 "WHEN -> DO" summary strip with a steel-blue left accent bar.
fn draw_when_do_summary(ui: &mut egui::Ui, when_text: &str, do_text: &str) {
    let resp = Frame::new()
        .fill(theme::BG_SURFACE)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .inner_margin(Margin {
            left: 10,
            right: 8,
            top: 5,
            bottom: 5,
        })
        .show(ui, |ui| {
            ui.set_width((ui.available_width() - 18.0).max(80.0));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new("WHEN")
                        .size(10.0)
                        .strong()
                        .color(SOFT_BLUE_TEXT),
                );
                ui.label(
                    RichText::new(when_text)
                        .size(10.5)
                        .color(theme::TEXT_PRIMARY),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new("DO")
                        .size(10.0)
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                );
                ui.label(
                    RichText::new(do_text)
                        .size(10.5)
                        .color(theme::TEXT_SECONDARY),
                );
            });
        })
        .response;
    let bar = Rect::from_min_size(
        Pos2::new(resp.rect.left() + 1.0, resp.rect.top() + 2.0),
        Vec2::new(2.5, (resp.rect.height() - 4.0).max(2.0)),
    );
    ui.painter()
        .rect_filled(bar, CornerRadius::same(1), theme::ACCENT_BLUE);
}

/// Undo edit-boundary signals emitted by [`draw_inspector_v2`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectorOutcome {
    pub begin_edit: Option<String>,
    pub commit_edit: bool,
}

impl InspectorOutcome {
    /// Applies a widget [`EditBoundary`] to this frame's outcome.
    pub fn record_boundary(&mut self, boundary: EditBoundary, label: impl Into<String>) {
        match boundary {
            EditBoundary::None => {}
            EditBoundary::Began => {
                self.begin_edit = Some(label.into());
            }
            EditBoundary::Committed => {
                self.commit_edit = true;
            }
            EditBoundary::Instant => {
                self.begin_edit = Some(label.into());
                self.commit_edit = true;
            }
        }
    }

    /// Marks an immediate single-frame discrete mutation (e.g. button press or Reset).
    pub fn record_instant(&mut self, label: impl Into<String>) {
        self.begin_edit = Some(label.into());
        self.commit_edit = true;
    }
}

fn track_edit(resp: &egui::Response, outcome: &mut InspectorOutcome, label: &str) -> bool {
    outcome.record_boundary(edit_boundary(resp), label);
    resp.changed()
}

/// Renders a polished Inspector header with semantic pill badge, truncated object title,
/// and optional right-aligned Reset button. Returns `true` when Reset was clicked.
fn draw_object_header(
    ui: &mut egui::Ui,
    badge: &str,
    tone: theme::PillTone,
    title: &str,
    reset_tooltip: Option<&str>,
) -> bool {
    let mut reset_clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        theme::status_pill(ui, badge, tone);

        let reset_reserve = if reset_tooltip.is_some() { 56.0 } else { 0.0 };
        let title_w = (ui.available_width() - reset_reserve).max(60.0);
        ui.allocate_ui_with_layout(
            Vec2::new(title_w, 22.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_max_width(title_w);
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .strong()
                            .size(13.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .truncate(),
                )
                .on_hover_text(title);
            },
        );

        if let Some(tip) = reset_tooltip {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::styled_button(ui, "Reset", theme::ButtonRole::Ghost)
                    .on_hover_text(tip)
                    .clicked()
                {
                    reset_clicked = true;
                }
            });
        }
    });
    ui.add_space(4.0);
    reset_clicked
}

/// Responsive 3-component `Vec3` property row that never clips in narrow 260-320px docks.
#[allow(clippy::too_many_arguments)]
fn property_vec3(
    ui: &mut egui::Ui,
    label: &str,
    vec: &mut Vec3,
    prefixes: [&str; 3],
    speed: f64,
    range: Option<std::ops::RangeInclusive<f32>>,
    outcome: &mut InspectorOutcome,
    edit_label: &str,
) -> bool {
    theme::property_row(ui, label, None, |ui, control_w| {
        let gap = 4.0;
        let cell_w = ((control_w - gap * 2.0) / 3.0).max(32.0);
        ui.spacing_mut().item_spacing.x = gap;
        ui.spacing_mut().interact_size.x = cell_w;

        let mut changed = false;
        let mut draw_axis = |val: &mut f32, prefix: &str| {
            let mut dv = egui::DragValue::new(val).speed(speed).prefix(prefix);
            if let Some(ref r) = range {
                dv = dv.range(r.clone());
            }
            changed |= track_edit(&ui.add(dv), outcome, edit_label);
        };
        draw_axis(&mut vec.x, prefixes[0]);
        draw_axis(&mut vec.y, prefixes[1]);
        draw_axis(&mut vec.z, prefixes[2]);
        changed
    })
}

/// Responsive single-line text field property row.
fn property_text_row(
    ui: &mut egui::Ui,
    label: &str,
    buf: &mut String,
    hint: &str,
    outcome: &mut InspectorOutcome,
    edit_label: &str,
) -> bool {
    theme::property_row(ui, label, None, |ui, control_w| {
        let resp = ui.add(
            egui::TextEdit::singleline(buf)
                .desired_width((control_w - 2.0).max(48.0))
                .hint_text(hint),
        );
        track_edit(&resp, outcome, edit_label)
    })
}

fn draw_interpolation_row(ui: &mut egui::Ui, interp: &mut Interpolation) {
    theme::property_row(
        ui,
        "Keyframe Curve",
        Some("Default interpolation curve used when inserting keyframes"),
        |ui, control_w| {
            egui::ComboBox::from_id_salt("interp_combo")
                .width((control_w - 4.0).max(80.0))
                .selected_text(interp.label())
                .show_ui(ui, |ui| {
                    for mode in Interpolation::ALL {
                        ui.selectable_value(interp, mode, mode.label());
                    }
                });
        },
    );
}

/// Backwards-compatible wrapper delegating to [`draw_inspector_v2`].
pub fn draw_inspector(state: &mut StudioState, ui: &mut egui::Ui) {
    let _ = draw_inspector_v2(state, ui);
}

/// Draws Inspector v2 and returns [`InspectorOutcome`] describing any undo edit boundaries.
pub fn draw_inspector_v2(state: &mut StudioState, ui: &mut egui::Ui) -> InspectorOutcome {
    let mut outcome = InspectorOutcome::default();

    if state.workspace == Workspace::Logic {
        draw_logic_node_inspector(state, ui, &mut outcome);
        return outcome;
    }

    let t = state.sequence.current_time;
    let interp = state.active_interpolation;
    let eps = 0.5 / state.sequence.fps.max(1.0);
    let auto_key = state.auto_key;

    egui::ScrollArea::vertical()
        .id_salt("studio_inspector_scroll")
        .show(ui, |ui| match state.selection {
            Selection::WorldStage => {
                draw_world_stage_inspector(state, ui, &mut outcome);
            }
            Selection::DirectorCamera => {
                draw_director_camera_inspector(state, ui, t, interp, eps, auto_key, &mut outcome);
            }
            Selection::ActorBone { actor, bone } => {
                draw_actor_bone_inspector(
                    state,
                    ui,
                    actor,
                    bone,
                    t,
                    interp,
                    eps,
                    auto_key,
                    &mut outcome,
                );
            }
            Selection::IkTarget { actor, bone } => {
                draw_ik_target_inspector(
                    state,
                    ui,
                    actor,
                    bone,
                    t,
                    interp,
                    eps,
                    auto_key,
                    &mut outcome,
                );
            }
            Selection::CustomModel(idx) => {
                draw_custom_model_inspector(state, ui, idx, &mut outcome);
            }
            Selection::TriggerZone => {
                draw_trigger_zone_inspector(state, ui, &mut outcome);
            }
            Selection::LiveEntity(entity_id) => {
                draw_live_entity_inspector(state, ui, entity_id, &mut outcome);
            }
            Selection::SceneLight(idx) => {
                draw_scene_light_inspector(state, ui, idx, &mut outcome);
            }
            Selection::ParticleEmitter(idx) => {
                draw_particle_emitter_inspector(state, ui, idx, &mut outcome);
            }
            Selection::Interaction(idx) => {
                draw_interaction_inspector(state, ui, idx, &mut outcome);
            }
        });

    outcome
}

fn draw_world_stage_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    outcome: &mut InspectorOutcome,
) {
    if draw_object_header(
        ui,
        "WORLD",
        theme::PillTone::Info,
        "World Stage",
        Some("Reset Time of Day to Noon (6000 ticks)"),
    ) {
        state.time_of_day = 0.25;
        state
            .pending_commands
            .push(StudioCommand::SetTimeOfDay(6000));
        outcome.record_instant("Reset Time of Day");
    }

    // 1. Environment (Open by default)
    theme::collapsible_section(ui, "insp_world_environment", "Environment", None, true, |ui| {
        let tod_resp = theme::property_slider(
            ui,
            "Time of Day",
            &mut state.time_of_day,
            0.0..=1.0,
            "",
            Some("0.04 Morning | 0.25 Noon | 0.50 Sunset | 0.75 Night"),
        );
        if track_edit(&tod_resp, outcome, "Change Time of Day") {
            let ticks = (state.time_of_day * 24_000.0).round() as i64;
            state
                .pending_commands
                .push(StudioCommand::SetTimeOfDay(ticks));
        }

        // Quick-time preset chips
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let presets: [(&str, f32, i64); 4] = [
                ("Morning", 0.042, 1000),
                ("Noon", 0.25, 6000),
                ("Sunset", 0.50, 12000),
                ("Night", 0.75, 18000),
            ];
            let chip_w = ((ui.available_width() - 12.0) / 4.0).max(44.0);
            for (label, norm, ticks) in presets {
                let active = (state.time_of_day - norm).abs() < 0.04;
                if blender_toggle_chip(
                    ui,
                    chip_w,
                    22.0,
                    label,
                    active,
                    &format!("Set world time to {label} ({ticks} ticks)"),
                )
                .clicked()
                {
                    state.time_of_day = norm;
                    state
                        .pending_commands
                        .push(StudioCommand::SetTimeOfDay(ticks));
                    outcome.record_instant(format!("Set Time: {label}"));
                }
            }
        });

        ui.add_space(4.0);
        // Atmosphere / Sky preset
        let current_atmo = state.cinematics.lighting.atmosphere.preset;
        let mut next_atmo = current_atmo;
        theme::property_row(
            ui,
            "Atmosphere",
            Some("Sky fog, haze, and ambient color preset"),
            |ui, control_w| {
                egui::ComboBox::from_id_salt("world_stage_atmo_combo")
                    .width((control_w - 4.0).max(80.0))
                    .selected_text(current_atmo.label())
                    .show_ui(ui, |ui| {
                        for &preset in AtmospherePreset::PRESETS {
                            ui.selectable_value(&mut next_atmo, preset, preset.label());
                        }
                    });
            },
        );
        if next_atmo != current_atmo {
            state.cinematics.lighting.atmosphere = AtmosphereConfig::from_preset(next_atmo);
            state.engine_overrides.cinematics_fx = true;
            state.sync_extensions_to_sequence();
            outcome.record_instant("Change Atmosphere Preset");
        }

        // Quick Minecraft Weather controls
        theme::property_row(
            ui,
            "Weather",
            Some("Dispatch /weather command to the live Horizon world"),
            |ui, control_w| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = ((control_w - 8.0) / 3.0).max(38.0);
                for (label, cmd) in [
                    ("Clear", "/weather clear"),
                    ("Rain", "/weather rain"),
                    ("Storm", "/weather thunder"),
                ] {
                    if ui
                        .add_sized(
                            [w, 20.0],
                            egui::Button::new(
                                RichText::new(label)
                                    .size(10.5)
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .fill(theme::BG_ELEVATED)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                        )
                        .on_hover_text(format!("Run {cmd}"))
                        .clicked()
                    {
                        state
                            .pending_commands
                            .push(StudioCommand::RunMcCommand(cmd.to_string()));
                        state.status_message = format!("Weather set to {label}");
                    }
                }
            },
        );

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut state.overlays.show_stage, "Stage Floor");
            ui.checkbox(&mut state.overlays.show_grid, "Grid");
        });
    });

    ui.add_space(6.0);

    // 2. Scene Quick Insert Card (Open by default)
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("Scene Quick Insert")
                .strong()
                .size(11.5)
                .color(theme::TEXT_PRIMARY),
        );
        ui.add_space(4.0);
        let avail = ui.available_width().max(120.0);
        let half_w = ((avail - 6.0) * 0.5).max(56.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui
                .add_sized(
                    [half_w, 24.0],
                    egui::Button::new(
                        RichText::new("+ Actor")
                            .size(11.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(theme::BG_ELEVATED)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                )
                .on_hover_text("Insert an animated humanoid Actor at the camera focus")
                .clicked()
            {
                let pos = state.default_insert_anchor();
                let idx = state.insert_animated_actor_at("steve", pos);
                state.selection = Selection::ActorBone {
                    actor: idx,
                    bone: BoneId::Root,
                };
                outcome.record_instant("Add Actor");
            }
            if ui
                .add_sized(
                    [half_w, 24.0],
                    egui::Button::new(
                        RichText::new("+ Light")
                            .size(11.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(theme::BG_ELEVATED)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                )
                .on_hover_text("Insert a warm 2800K Point Light at the camera focus")
                .clicked()
            {
                let pos = state.default_insert_anchor();
                let idx = state.insert_warm_point_light_at(pos);
                state.selection = Selection::SceneLight(idx);
                outcome.record_instant("Add Point Light");
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui
                .add_sized(
                    [half_w, 24.0],
                    egui::Button::new(
                        RichText::new("+ Trigger Volume")
                            .size(11.0)
                            .color(SOFT_BLUE_TEXT),
                    )
                    .fill(theme::BG_ELEVATED)
                    .stroke(Stroke::new(1.0, theme::ACCENT_BLUE))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                )
                .on_hover_text("Insert an invisible Doorway (2x3x1) Walk-In Trigger Volume at the camera focus")
                .clicked()
            {
                let pos = state.default_insert_anchor();
                let idx = state.insert_trigger_zone_at(pos);
                if let Some(inter) = state.npc_world.interactions.get_mut(idx) {
                    inter.label = format!("Doorway Trigger {}", idx + 1);
                    inter.box_size = Some(Vec3::new(2.0, 3.0, 1.0));
                }
                state.sync_extensions_to_sequence();
                state.selection = Selection::Interaction(idx);
                outcome.record_instant("Add Trigger Volume");
            }
            if ui
                .add_sized(
                    [half_w, 24.0],
                    egui::Button::new(
                        RichText::new("Entity Library...")
                            .size(11.0)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(theme::BG_ELEVATED)
                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                )
                .on_hover_text("Browse 85+ Minecraft entities, mobs, NPCs, and 3D models")
                .clicked()
            {
                let anchor = state.default_insert_anchor();
                let center = ui.ctx().content_rect().center();
                state.open_entity_library_picker(anchor, center);
            }
        });
    });

    ui.add_space(6.0);

    // 3. Viewport Guides & Onion Skinning (Collapsed by default)
    let onion_badge = if state.overlays.onion_skin_enabled {
        Some(("Onion ON", theme::PillTone::Info))
    } else {
        None
    };
    theme::collapsible_section(
        ui,
        "insp_world_guides_onion",
        "Viewport Guides & Onion Skinning",
        onion_badge,
        false,
        |ui| {
            ui.checkbox(&mut state.overlays.show_skeleton, "Show Rig Skeleton");
            ui.checkbox(&mut state.overlays.show_camera_path, "Show Camera Path");
            ui.checkbox(&mut state.overlays.show_trigger_zone, "Show Trigger Zones");
            ui.add_space(4.0);
            ui.checkbox(
                &mut state.overlays.onion_skin_enabled,
                "Enable 3D Onion Skinning",
            );
            if state.overlays.onion_skin_enabled {
                theme::property_slider_u32(
                    ui,
                    "Prev (Cyan)",
                    &mut state.overlays.onion_skin_prev,
                    0..=5,
                    "",
                    None,
                );
                theme::property_slider_u32(
                    ui,
                    "Next (Orange)",
                    &mut state.overlays.onion_skin_next,
                    0..=5,
                    "",
                    None,
                );
                theme::property_slider_u32(
                    ui,
                    "Frame Step",
                    &mut state.overlays.onion_skin_step_frames,
                    1..=20,
                    "f",
                    None,
                );
            }
        },
    );

    ui.add_space(4.0);

    // 4. Project I/O & Export (Collapsed by default)
    theme::collapsible_section(
        ui,
        "insp_world_project_io",
        "Project I/O & Export",
        None,
        false,
        |ui| {
            ui.label(RichText::new("Minecraft World (.mca)").size(11.0).strong());
            ui.add(
                egui::TextEdit::singleline(&mut state.world_save_input)
                    .desired_width(f32::INFINITY)
                    .hint_text("Path to .mca save folder..."),
            );
            ui.horizontal(|ui| {
                if theme::styled_button(ui, "Import .mca", theme::ButtonRole::Secondary).clicked() {
                    let p = PathBuf::from(state.world_save_input.trim());
                    if !p.as_os_str().is_empty() {
                        state
                            .pending_commands
                            .push(StudioCommand::ImportMcaWorld(p));
                    }
                }
                if theme::styled_button(ui, "World Projects", theme::ButtonRole::Ghost).clicked() {
                    state.set_workspace(Workspace::Build);
                    state.focus_tab(StudioTab::SceneManager);
                }
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new("Iris / OptiFine Shader Pack")
                    .size(11.0)
                    .strong(),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.shader_pack_input)
                    .desired_width(f32::INFINITY)
                    .hint_text("Shader pack folder or .zip..."),
            );
            ui.horizontal(|ui| {
                if theme::styled_button(ui, "Apply Shader", theme::ButtonRole::Secondary).clicked()
                {
                    let p = PathBuf::from(state.shader_pack_input.trim());
                    if !p.as_os_str().is_empty() {
                        state
                            .pending_commands
                            .push(StudioCommand::LoadShaderPack(Some(p)));
                    }
                }
                if theme::styled_button(ui, "Disable", theme::ButtonRole::Ghost).clicked() {
                    state
                        .pending_commands
                        .push(StudioCommand::LoadShaderPack(None));
                }
            });

            ui.add_space(6.0);
            ui.label(
                RichText::new("Import Blockbench (.bbmodel)")
                    .size(11.0)
                    .strong(),
            );
            ui.add(
                egui::TextEdit::singleline(&mut state.bbmodel_path_input)
                    .desired_width(f32::INFINITY)
                    .hint_text("model.bbmodel"),
            );
            if theme::styled_button(ui, "Import .bbmodel", theme::ButtonRole::Secondary).clicked() {
                let p = PathBuf::from(state.bbmodel_path_input.trim());
                match CustomModel::load_bbmodel(&p) {
                    Ok(model) => {
                        let name = model.name.clone();
                        let has_tex = model.embedded_texture.is_some();
                        let idx = state.custom_models.len();
                        state.custom_models.push(PlacedModel {
                            model,
                            position: state.active_camera().target,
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
                        outcome.record_instant("Import Blockbench Model");
                    }
                    Err(e) => {
                        state.status_message = format!(".bbmodel error: {e}");
                    }
                }
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("Deterministic Render Export")
                    .size(11.0)
                    .strong(),
            );
            theme::property_row(ui, "Output Dir", None, |ui, control_w| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.export_dir_input)
                        .desired_width((control_w - 2.0).max(48.0)),
                );
            });
            theme::property_slider_u32(ui, "FPS", &mut state.export_fps, 24..=120, "", None);
            ui.checkbox(&mut state.export_encode_mp4, "Encode MP4 (FFmpeg)");
            if theme::styled_button(ui, "Export Sequence", theme::ButtonRole::Primary).clicked() {
                state.pending_commands.push(StudioCommand::ExportSequence {
                    output_dir: PathBuf::from(state.export_dir_input.trim()),
                    fps: state.export_fps,
                    encode_mp4: state.export_encode_mp4,
                });
            }
        },
    );
}

fn draw_director_camera_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    t: f64,
    interp: Interpolation,
    eps: f64,
    auto_key: bool,
    outcome: &mut InspectorOutcome,
) {
    let reset = draw_object_header(
        ui,
        "CAM",
        theme::PillTone::Info,
        "Director Camera",
        Some("Reset Director Camera pose at current playhead"),
    );
    let mut pose = state.sequence.camera.sample(t);
    let mut changed = false;

    if reset {
        pose = CameraPose {
            position: Vec3::new(6.0, 3.6, 7.0),
            target: Vec3::new(0.0, 1.3, 0.0),
            fov_degrees: 52.0,
            roll_degrees: 0.0,
        };
        state.sequence.camera.set_key(t, pose, interp);
        outcome.record_instant("Reset Director Camera");
    }

    theme::collapsible_section(
        ui,
        "insp_dircam_essential",
        "Transform & Optics",
        None,
        true,
        |ui| {
            changed |= property_vec3(
                ui,
                "Position",
                &mut pose.position,
                ["X:", "Y:", "Z:"],
                POS_DRAG_SPEED,
                None,
                outcome,
                "Edit Camera Position",
            );
            changed |= property_vec3(
                ui,
                "Look-At",
                &mut pose.target,
                ["X:", "Y:", "Z:"],
                POS_DRAG_SPEED,
                None,
                outcome,
                "Edit Camera Target",
            );
            changed |= track_edit(
                &theme::property_slider(ui, "FOV", &mut pose.fov_degrees, 20.0..=110.0, " deg", None),
                outcome,
                "Edit Camera FOV",
            );
            changed |= track_edit(
                &theme::property_slider(
                    ui,
                    "Roll",
                    &mut pose.roll_degrees,
                    -90.0..=90.0,
                    " deg",
                    None,
                ),
                outcome,
                "Edit Camera Roll",
            );

            ui.add_space(4.0);
            let has_key = state
                .sequence
                .camera
                .position
                .key_times()
                .iter()
                .any(|&kt| (kt - t).abs() <= eps);
            let manual = theme::styled_button(
                ui,
                "+ Insert Camera Keyframe (I)",
                theme::ButtonRole::Primary,
            )
            .clicked();
            if manual {
                state.sequence.camera.set_key(t, pose, interp);
                outcome.record_instant("Insert Camera Keyframe");
            } else if changed && (auto_key || has_key) {
                state.sequence.camera.set_key(t, pose, interp);
            } else if changed {
                state.status_message =
                    "Auto-Key OFF - enable Auto-Key or click Insert Camera Keyframe".to_string();
            }
        },
    );

    ui.add_space(4.0);
    theme::collapsible_section(
        ui,
        "insp_dircam_advanced",
        "Keyframe Curve",
        None,
        false,
        |ui| {
            draw_interpolation_row(ui, &mut state.active_interpolation);
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_actor_bone_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    actor: usize,
    bone: BoneId,
    t: f64,
    interp: Interpolation,
    eps: f64,
    auto_key: bool,
    outcome: &mut InspectorOutcome,
) {
    let skins = state.available_skins.clone();
    let Some(actor_name) = state.sequence.actors.get(actor).map(|r| r.name.clone()) else {
        theme::empty_state_card(
            ui,
            "Actor Unavailable",
            "The selected actor is no longer in the active sequence.",
            None,
        );
        return;
    };

    let header_title = format!("{actor_name} :: {}", bone.label());
    let reset = draw_object_header(
        ui,
        "ACTOR",
        theme::PillTone::Info,
        &header_title,
        Some("Reset bone rotation (and scale on Root / bend on limbs)"),
    );

    if reset {
        if let Some(rig) = state.sequence.actors.get_mut(actor) {
            rig.set_bone_rotation(bone, t, Vec3::ZERO, interp);
            if bone.is_limb() {
                rig.set_limb_bend(bone, t, 0.0, interp);
            }
        }
        if bone == BoneId::Root
            && let Some(fx) = state.cinematics.actor_fx.get_mut(&actor_name)
        {
            fx.scale = 1.0;
            state.sync_extensions_to_sequence();
        }
        outcome.record_instant("Reset Actor Bone");
    }

    let mut switch_to_ik = false;

    // 1. Transform (Open by default)
    theme::collapsible_section(ui, "insp_actor_transform", "Transform", None, true, |ui| {
        let Some(rig) = state.sequence.actors.get_mut(actor) else {
            return;
        };

        if bone == BoneId::Root {
            let mut pos = rig.root_position.sample(t, Vec3::ZERO);
            let pos_changed = property_vec3(
                ui,
                "Root Pos",
                &mut pos,
                ["X:", "Y:", "Z:"],
                POS_DRAG_SPEED,
                None,
                outcome,
                "Move Actor Root",
            );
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
        }

        if bone.is_limb() {
            let mut ik_on = rig.is_ik_enabled(bone);
            if track_edit(
                &ui.checkbox(&mut ik_on, "Enable 2-Bone IK (3D Handle)"),
                outcome,
                "Toggle 2-Bone IK",
            ) {
                rig.set_ik_enabled(bone, ik_on, t, interp);
                if ik_on {
                    switch_to_ik = true;
                }
            }
            if !ik_on {
                let mut bend = rig.limb_bend_at(bone, t);
                if track_edit(
                    &theme::property_slider(ui, "Limb Bend", &mut bend, -135.0..=135.0, " deg", None),
                    outcome,
                    "Edit Limb Bend",
                ) {
                    let has_key = rig.limb_bends_deg.get(&bone).is_some_and(|ch| {
                        ch.keys.iter().any(|k| (k.time - t).abs() <= eps)
                    });
                    if auto_key || has_key {
                        rig.set_limb_bend(bone, t, bend, interp);
                    }
                }
            }
        }

        let mut rot = rig.bone_rotation_at(bone, t);
        let mut rot_changed = false;
        rot_changed |= track_edit(
            &theme::property_slider(ui, "Pitch (X)", &mut rot.x, -180.0..=180.0, " deg", None),
            outcome,
            "Rotate Bone",
        );
        rot_changed |= track_edit(
            &theme::property_slider(ui, "Yaw (Y)", &mut rot.y, -180.0..=180.0, " deg", None),
            outcome,
            "Rotate Bone",
        );
        rot_changed |= track_edit(
            &theme::property_slider(ui, "Roll (Z)", &mut rot.z, -180.0..=180.0, " deg", None),
            outcome,
            "Rotate Bone",
        );

        let has_rot_key = rig
            .bone_rotations_deg
            .get(&bone)
            .is_some_and(|tr| tr.key_times().iter().any(|&kt| (kt - t).abs() <= eps));

        ui.add_space(4.0);
        if theme::styled_button(ui, "+ Insert Bone Keyframe (I)", theme::ButtonRole::Primary)
            .clicked()
        {
            rig.set_bone_rotation(bone, t, rot, interp);
            if bone == BoneId::Root {
                let p = rig.root_position.sample(t, Vec3::ZERO);
                rig.root_position.set_key(t, p, interp);
            }
            outcome.record_instant("Insert Bone Keyframe");
        } else if rot_changed {
            if auto_key || has_rot_key {
                rig.set_bone_rotation(bone, t, rot, interp);
            } else {
                state.status_message =
                    "Auto-Key OFF - enable Auto-Key or press I to keyframe".to_string();
            }
        }

        if !auto_key {
            ui.add_space(2.0);
            ui.small(
                RichText::new("Auto-Key is OFF - press I to insert new keys").color(theme::AMBER),
            );
        }
    });

    if switch_to_ik {
        state.selection = Selection::IkTarget { actor, bone };
        state.gizmo_mode = GizmoMode::Translate;
        state.status_message = format!(
            "2-Bone IK enabled on {} - drag magenta diamond in 3D",
            bone.label()
        );
        return;
    }

    ui.add_space(4.0);

    // 2. Rig & Skin (Open by default)
    theme::collapsible_section(ui, "insp_actor_rig_skin", "Rig & Skin", None, true, |ui| {
        if let Some(rig) = state.sequence.actors.get_mut(actor) {
            let prev_skin = rig.skin_name.clone();
            theme::property_row(ui, "Skin", None, |ui, control_w| {
                egui::ComboBox::from_id_salt(("skin_combo", actor))
                    .width((control_w - 4.0).max(80.0))
                    .selected_text(&rig.skin_name)
                    .show_ui(ui, |ui| {
                        for s in &skins {
                            ui.selectable_value(&mut rig.skin_name, s.clone(), s);
                        }
                    });
            });
            if rig.skin_name != prev_skin {
                outcome.record_instant("Change Actor Skin");
            }
            track_edit(
                &ui.checkbox(&mut rig.bendable_limbs, "Bendable Limbs (Elbows & Knees)"),
                outcome,
                "Toggle Bendable Limbs",
            );
        }
    });

    ui.add_space(4.0);

    // 3. Advanced: Custom Skin, Scale & Curve (Collapsed by default)
    theme::collapsible_section(
        ui,
        "insp_actor_advanced",
        "Advanced (Scale, Curve & Skin PNG)",
        None,
        false,
        |ui| {
            if bone == BoneId::Root {
                let mut scale = state
                    .cinematics
                    .actor_fx
                    .get(&actor_name)
                    .map(|fx| fx.scale)
                    .unwrap_or(1.0);
                if track_edit(
                    &theme::property_slider(ui, "Uniform Scale", &mut scale, 0.2..=5.0, "x", None),
                    outcome,
                    "Scale Actor",
                ) {
                    state
                        .cinematics
                        .actor_fx
                        .entry(actor_name)
                        .or_default()
                        .scale = scale;
                    state.engine_overrides.cinematics_fx = true;
                    state.sync_extensions_to_sequence();
                }
            }

            draw_interpolation_row(ui, &mut state.active_interpolation);

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 78.0).max(70.0);
                ui.add(
                    egui::TextEdit::singleline(&mut state.custom_skin_path_input)
                        .desired_width(w)
                        .hint_text("custom_skin.png"),
                );
                if theme::styled_button(ui, "Load .png", theme::ButtonRole::Secondary).clicked() {
                    let p = PathBuf::from(state.custom_skin_path_input.trim());
                    if !p.as_os_str().is_empty() {
                        state.pending_commands.push(StudioCommand::LoadCustomSkin {
                            actor,
                            path: p,
                        });
                    }
                }
            });
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_ik_target_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    actor: usize,
    bone: BoneId,
    t: f64,
    interp: Interpolation,
    eps: f64,
    auto_key: bool,
    outcome: &mut InspectorOutcome,
) {
    let Some(actor_name) = state.sequence.actors.get(actor).map(|r| r.name.clone()) else {
        return;
    };
    let title = format!("{actor_name} :: {}", bone.label());
    let reset = draw_object_header(
        ui,
        "IK",
        theme::PillTone::Warn,
        &title,
        Some("Reset IK target to default forward-kinematics hand/foot position"),
    );

    let mut disable_ik = false;
    theme::collapsible_section(ui, "insp_ik_essential", "IK Target", None, true, |ui| {
        let Some(rig) = state.sequence.actors.get_mut(actor) else {
            return;
        };
        if reset {
            rig.ik_targets.remove(&bone);
            let fk_pos = rig.ik_target_at(bone, t);
            rig.set_ik_target(bone, t, fk_pos, interp);
            outcome.record_instant("Reset IK Target");
        }
        let mut target = rig.ik_target_at(bone, t);
        let changed = property_vec3(
            ui,
            "World Target",
            &mut target,
            ["X:", "Y:", "Z:"],
            POS_DRAG_SPEED,
            None,
            outcome,
            "Move IK Target",
        );
        let has_key = rig
            .ik_targets
            .get(&bone)
            .is_some_and(|tr| tr.key_times().iter().any(|&kt| (kt - t).abs() <= eps));

        ui.add_space(4.0);
        if theme::styled_button(ui, "+ Insert IK Keyframe (I)", theme::ButtonRole::Primary)
            .clicked()
        {
            rig.set_ik_target(bone, t, target, interp);
            outcome.record_instant("Insert IK Keyframe");
        } else if changed && (auto_key || has_key) {
            rig.set_ik_target(bone, t, target, interp);
        }
        if theme::styled_button(
            ui,
            "Disable 2-Bone IK (Back to FK)",
            theme::ButtonRole::Secondary,
        )
        .clicked()
        {
            rig.set_ik_enabled(bone, false, t, interp);
            disable_ik = true;
            outcome.record_instant("Disable 2-Bone IK");
        }
    });

    if disable_ik {
        state.selection = Selection::ActorBone { actor, bone };
        return;
    }

    ui.add_space(4.0);
    theme::collapsible_section(ui, "insp_ik_curve", "Keyframe Curve", None, false, |ui| {
        draw_interpolation_row(ui, &mut state.active_interpolation);
    });
}

fn draw_custom_model_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    idx: usize,
    outcome: &mut InspectorOutcome,
) {
    let Some(placed) = state.custom_models.get_mut(idx) else {
        theme::empty_state_card(
            ui,
            "Model Unavailable",
            "The selected 3D model is no longer in the scene.",
            None,
        );
        return;
    };

    let title = placed.model.name.clone();
    if draw_object_header(
        ui,
        "MODEL",
        theme::PillTone::Neutral,
        &title,
        Some("Reset rotation to (0, 0, 0)"),
    ) {
        placed.rotation_deg = Vec3::ZERO;
        outcome.record_instant("Reset Model Rotation");
    }

    let badge = format!("{} cubes", placed.model.cubes.len());
    theme::collapsible_section(
        ui,
        "insp_model_transform",
        "Transform",
        Some((&badge, theme::PillTone::Neutral)),
        true,
        |ui| {
            property_vec3(
                ui,
                "Position",
                &mut placed.position,
                ["X:", "Y:", "Z:"],
                POS_DRAG_SPEED,
                None,
                outcome,
                "Move Model",
            );
            track_edit(
                &theme::property_slider(
                    ui,
                    "Yaw",
                    &mut placed.rotation_deg.y,
                    -180.0..=180.0,
                    " deg",
                    None,
                ),
                outcome,
                "Rotate Model",
            );
            track_edit(
                &theme::property_slider(
                    ui,
                    "Pitch",
                    &mut placed.rotation_deg.x,
                    -180.0..=180.0,
                    " deg",
                    None,
                ),
                outcome,
                "Rotate Model",
            );
            track_edit(
                &theme::property_slider(
                    ui,
                    "Roll",
                    &mut placed.rotation_deg.z,
                    -180.0..=180.0,
                    " deg",
                    None,
                ),
                outcome,
                "Rotate Model",
            );
        },
    );

    ui.add_space(4.0);
    theme::collapsible_section(ui, "insp_model_info", "Model Info", None, false, |ui| {
        ui.small(
            RichText::new(format!(
                "Cubes: {} | Root Bones: {}",
                placed.model.cubes.len(),
                placed.model.root_bones.len()
            ))
            .color(theme::TEXT_SECONDARY),
        );
    });
}

fn open_or_wire_narrative_trigger_in_logic_graph(state: &mut StudioState) {
    let zone_name = if state.sequence.trigger.name.trim().is_empty() {
        "narrative_trigger".to_string()
    } else {
        state.sequence.trigger.name.clone()
    };

    let existing_id = state.logic_graph.nodes.iter().find_map(|n| match &n.kind {
        NodeKind::OnTriggerEnter { zone } if zone.eq_ignore_ascii_case(&zone_name) => Some(n.id),
        _ => None,
    });

    let target_node_id = if let Some(id) = existing_id {
        id
    } else {
        state.begin_doc_edit("Wire Trigger Zone in Node Graph");
        let base_y = state
            .logic_graph
            .nodes
            .iter()
            .map(|n| n.pos[1])
            .fold(80.0f32, f32::max)
            + 180.0;
        let ev = state.logic_graph.add_node(
            [80.0, base_y],
            NodeKind::OnTriggerEnter {
                zone: zone_name.clone(),
            },
        );
        let sub = state.logic_graph.add_node(
            [380.0, base_y],
            NodeKind::ShowSubtitle {
                text: format!("Entered {zone_name}"),
                seconds: 3.0,
            },
        );
        let _ = state.logic_graph.connect((ev, 0), (sub, 0));
        state.logic_diagnostics = state.logic_graph.validate();
        if !state.is_playing_experience() {
            state.logic_runtime.reload_graph(&state.logic_graph);
        }
        state.sync_extensions_to_sequence();
        state.commit_doc_edit();
        ev
    };

    state.logic_editor_state.select_only(target_node_id);
    state.logic_editor_state.request_frame_all();
    state.set_workspace(Workspace::Logic);
    state.focus_tab(StudioTab::NodeGraph);
    state.status_message = format!("Opened '{zone_name}' in Node Graph");
}

fn draw_trigger_zone_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    outcome: &mut InspectorOutcome,
) {
    let title = state.sequence.trigger.name.clone();
    if draw_object_header(
        ui,
        "ZONE",
        theme::PillTone::Info,
        &title,
        Some("Reset Trigger Zone dimensions to default (2.6 x 2.2 x 2.6)"),
    ) {
        state.sequence.trigger.size = Vec3::new(2.6, 2.2, 2.6);
        outcome.record_instant("Reset Trigger Zone Size");
    }

    // Quick Test + 1-Click Node Graph bridge bar
    let avail = ui.available_width().max(140.0);
    let gap = 6.0;
    let test_w = ((avail - gap) * 0.44).max(74.0);
    let graph_w = (avail - gap - test_w).max(80.0);
    let mut open_graph = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        if blender_test_cta(
            ui,
            test_w,
            24.0,
            "Test Dialogue",
            "Preview this Trigger Zone's narrative dialogue right now",
        )
        .clicked()
        {
            state.trigger_demo_dialogue();
        }
        if blender_primary_cta(
            ui,
            graph_w,
            24.0,
            "Open in Node Graph",
            "Create or focus the wired OnTriggerEnter node for this zone in Workspace::Logic",
        )
        .clicked()
        {
            open_graph = true;
        }
    });

    ui.add_space(5.0);
    let sz = state.sequence.trigger.size;
    let dlg_count = state.sequence.trigger.dialogue.len();
    draw_when_do_summary(
        ui,
        &format!("Player enters {:.1}×{:.1}×{:.1} Box", sz.x, sz.y, sz.z),
        &format!(
            "{dlg_count} narrative dialogue {}",
            if dlg_count == 1 { "node" } else { "nodes" }
        ),
    );
    ui.add_space(6.0);

    theme::collapsible_section(
        ui,
        "insp_zone_bounds",
        "WHEN (Zone Volume)",
        None,
        true,
        |ui| {
            property_text_row(
                ui,
                "Zone Name",
                &mut state.sequence.trigger.name,
                "Archway_Encounter_Zone",
                outcome,
                "Rename Trigger Zone",
            );

            // 1-click quick size presets
            ui.add_space(2.0);
            ui.label(
                RichText::new("Quick Size Presets")
                    .size(10.5)
                    .color(theme::TEXT_MUTED),
            );
            let preset_avail = ui.available_width().max(120.0);
            let half_w = ((preset_avail - 4.0) * 0.5).max(58.0);
            let presets: [(&str, Vec3); 4] = [
                ("Doorway (2×3×1)", Vec3::new(2.0, 3.0, 1.0)),
                ("Corridor (4×3×2)", Vec3::new(4.0, 3.0, 2.0)),
                ("Room (6×4×6)", Vec3::new(6.0, 4.0, 6.0)),
                ("Default (2.6×2.2×2.6)", Vec3::new(2.6, 2.2, 2.6)),
            ];
            for row in presets.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for &(label, dims) in row {
                        let active = (state.sequence.trigger.size - dims).length() < 0.08;
                        if blender_toggle_chip(
                            ui,
                            half_w,
                            21.0,
                            label,
                            active,
                            "Set trigger volume dimensions immediately",
                        )
                        .clicked()
                        {
                            state.sequence.trigger.size = dims;
                            outcome.record_instant(format!("Set Zone Size: {label}"));
                        }
                    }
                });
            }

            ui.add_space(4.0);
            property_vec3(
                ui,
                "Center",
                &mut state.sequence.trigger.center,
                ["X:", "Y:", "Z:"],
                POS_DRAG_SPEED,
                None,
                outcome,
                "Move Trigger Zone",
            );
            property_vec3(
                ui,
                "Size",
                &mut state.sequence.trigger.size,
                ["W:", "H:", "D:"],
                SIZE_DRAG_SPEED,
                Some(0.25..=128.0),
                outcome,
                "Resize Trigger Zone",
            );
            ui.checkbox(&mut state.overlays.show_trigger_zone, "Show Volume in Viewport");
        },
    );

    ui.add_space(4.0);
    let count_badge = format!("{dlg_count} nodes");
    theme::collapsible_section(
        ui,
        "insp_zone_dialogue",
        "DO (Narrative Dialogue)",
        Some((&count_badge, theme::PillTone::Neutral)),
        true,
        |ui| {
            if let Some(first) = state.sequence.trigger.dialogue.first() {
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(&first.speaker)
                            .size(11.0)
                            .strong()
                            .color(SOFT_BLUE_TEXT),
                    );
                    ui.label(
                        RichText::new(&first.text)
                            .size(11.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                });
                ui.add_space(4.0);
            } else {
                ui.small(
                    RichText::new("No inline dialogue nodes. Click 'Open in Node Graph' to wire branching story logic.")
                        .color(theme::TEXT_MUTED),
                );
            }
            if theme::styled_button(ui, "Test Dialogue Now", theme::ButtonRole::Secondary).clicked()
            {
                state.trigger_demo_dialogue();
            }
        },
    );

    if open_graph {
        open_or_wire_narrative_trigger_in_logic_graph(state);
    }
}

fn draw_live_entity_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    entity_id: u32,
    _outcome: &mut InspectorOutcome,
) {
    let mut move_cmd: Option<StudioCommand> = None;
    let mut despawn_id: Option<u32> = None;
    if let Some(ent) = state
        .telemetry
        .entities
        .iter_mut()
        .find(|e| e.id == entity_id)
    {
        let title = ent
            .custom_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&ent.kind)
            .to_string();
        let reset = draw_object_header(
            ui,
            "LIVE",
            theme::PillTone::Info,
            &title,
            Some("Reset Yaw and Pitch to 0 deg"),
        );

        let mut changed = false;
        if reset {
            ent.yaw = 0.0;
            ent.pitch = 0.0;
            changed = true;
        }

        let id_badge = format!("#{}", ent.id);
        theme::collapsible_section(
            ui,
            "insp_live_entity_transform",
            "Transform",
            Some((&id_badge, theme::PillTone::Neutral)),
            true,
            |ui| {
                theme::property_row(ui, "Entity Kind", None, |ui, _| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&ent.kind)
                                .monospace()
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        )
                        .truncate(),
                    );
                });

                theme::property_row(ui, "World Pos", None, |ui, control_w| {
                    let gap = 4.0;
                    let cell_w = ((control_w - gap * 2.0) / 3.0).max(32.0);
                    ui.spacing_mut().item_spacing.x = gap;
                    ui.spacing_mut().interact_size.x = cell_w;
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut ent.pos.x)
                                .speed(POS_DRAG_SPEED)
                                .prefix("X:"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut ent.pos.y)
                                .speed(POS_DRAG_SPEED)
                                .prefix("Y:"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut ent.pos.z)
                                .speed(POS_DRAG_SPEED)
                                .prefix("Z:"),
                        )
                        .changed();
                });

                changed |=
                    theme::property_slider(ui, "Yaw", &mut ent.yaw, -180.0..=180.0, " deg", None)
                        .changed();
                changed |=
                    theme::property_slider(ui, "Pitch", &mut ent.pitch, -90.0..=90.0, " deg", None)
                        .changed();
            },
        );

        if changed {
            move_cmd = Some(StudioCommand::MoveEntity {
                id: ent.id,
                pos: ent.pos,
                yaw: ent.yaw,
                pitch: ent.pitch,
            });
        }
        ui.add_space(6.0);
        if theme::styled_button(ui, "Despawn Entity", theme::ButtonRole::Danger).clicked() {
            despawn_id = Some(ent.id);
        }
    } else {
        theme::empty_state_card(
            ui,
            "Entity Not Loaded",
            &format!("Live entity #{entity_id} is no longer active in the world."),
            None,
        );
    }

    if let Some(cmd) = move_cmd {
        state.pending_commands.push(cmd);
    }
    if let Some(id) = despawn_id {
        state.pending_commands.push(StudioCommand::DespawnEntity(id));
        state.selection = Selection::WorldStage;
        state.status_message = format!("Queued despawn for entity #{id}");
    }
}

fn draw_scene_light_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    idx: usize,
    outcome: &mut InspectorOutcome,
) {
    if idx >= state.cinematics.lighting.lights.len() {
        theme::empty_state_card(
            ui,
            "Light Removed",
            "The selected dynamic light no longer exists in the scene.",
            None,
        );
        return;
    }
    state.cinematics.lighting.selected_light = Some(idx);

    let mut changed = false;
    let mut delete_requested = false;
    {
        let light = &mut state.cinematics.lighting.lights[idx];
        let title = light.name.clone();
        if draw_object_header(
            ui,
            "LIGHT",
            theme::PillTone::Warn,
            &title,
            Some("Reset light color, intensity, range and cone to defaults"),
        ) {
            let defaults = SceneLight::new(light.id, light.kind.clone(), light.position);
            light.color_rgb = defaults.color_rgb;
            light.kelvin = defaults.kelvin;
            light.use_kelvin = defaults.use_kelvin;
            light.intensity = defaults.intensity;
            light.range = defaults.range;
            light.volumetric_cone = defaults.volumetric_cone;
            light.volumetric_opacity = defaults.volumetric_opacity;
            changed = true;
            outcome.record_instant("Reset Light");
        }

        // Essential properties (Open by default)
        theme::collapsible_section(
            ui,
            ("insp_light_essential", idx),
            "Light Properties",
            None,
            true,
            |ui| {
                changed |= property_text_row(
                    ui,
                    "Name",
                    &mut light.name,
                    "Light name...",
                    outcome,
                    "Rename Light",
                );
                changed |= track_edit(
                    &ui.checkbox(&mut light.enabled, "Enabled"),
                    outcome,
                    "Toggle Light Enabled",
                );

                let is_spot = matches!(light.kind, LightKind::Spot { .. });
                theme::property_row(ui, "Kind", None, |ui, _| {
                    if ui.selectable_label(!is_spot, "Point").clicked() && is_spot {
                        light.kind = LightKind::Point;
                        light.volumetric_cone = false;
                        changed = true;
                        outcome.record_instant("Change Light Kind");
                    }
                    if ui.selectable_label(is_spot, "Spot").clicked() && !is_spot {
                        light.kind = LightKind::Spot {
                            direction: -Vec3::Y,
                            inner_angle_deg: 18.0,
                            outer_angle_deg: 36.0,
                        };
                        light.volumetric_cone = true;
                        changed = true;
                        outcome.record_instant("Change Light Kind");
                    }
                });

                changed |= property_vec3(
                    ui,
                    "Position",
                    &mut light.position,
                    ["X:", "Y:", "Z:"],
                    POS_DRAG_SPEED,
                    None,
                    outcome,
                    "Move Light",
                );

                if track_edit(
                    &ui.checkbox(&mut light.use_kelvin, "Use Kelvin Temperature"),
                    outcome,
                    "Toggle Kelvin Temperature",
                ) {
                    if light.use_kelvin {
                        light.color_rgb = kelvin_to_rgb(light.kelvin);
                    }
                    changed = true;
                }
                if track_edit(
                    &theme::property_slider(
                        ui,
                        "Kelvin",
                        &mut light.kelvin,
                        1000.0..=12000.0,
                        " K",
                        None,
                    ),
                    outcome,
                    "Edit Light Kelvin",
                ) {
                    light.use_kelvin = true;
                    light.color_rgb = kelvin_to_rgb(light.kelvin);
                    changed = true;
                }
                theme::property_row(ui, "RGB Tint", None, |ui, _| {
                    let mut rgb = light.effective_rgb();
                    if track_edit(
                        &ui.color_edit_button_rgb(&mut rgb),
                        outcome,
                        "Edit Light Color",
                    ) {
                        light.color_rgb = rgb;
                        light.use_kelvin = false;
                        changed = true;
                    }
                });

                changed |= track_edit(
                    &theme::property_slider(ui, "Intensity", &mut light.intensity, 0.0..=6.0, "", None),
                    outcome,
                    "Edit Light Intensity",
                );
                changed |= track_edit(
                    &theme::property_slider(
                        ui,
                        "Range",
                        &mut light.range,
                        1.0..=64.0,
                        " blk",
                        None,
                    ),
                    outcome,
                    "Edit Light Range",
                );
            },
        );

        ui.add_space(4.0);

        // Advanced: Volumetric & Spotlight Cone (Collapsed by default)
        let is_spot = matches!(light.kind, LightKind::Spot { .. });
        let cone_badge = if is_spot {
            Some(("Spot", theme::PillTone::Warn))
        } else if light.volumetric_cone {
            Some(("Cone ON", theme::PillTone::Info))
        } else {
            None
        };
        theme::collapsible_section(
            ui,
            ("insp_light_volumetric_spot", idx),
            "Volumetric & Spotlight Cone",
            cone_badge,
            false,
            |ui| {
                changed |= track_edit(
                    &ui.checkbox(&mut light.volumetric_cone, "Volumetric Cone"),
                    outcome,
                    "Toggle Volumetric Cone",
                );
                if light.volumetric_cone {
                    changed |= track_edit(
                        &theme::property_slider(
                            ui,
                            "Cone Opacity",
                            &mut light.volumetric_opacity,
                            0.0..=1.0,
                            "",
                            None,
                        ),
                        outcome,
                        "Edit Cone Opacity",
                    );
                }

                if let LightKind::Spot {
                    direction,
                    inner_angle_deg,
                    outer_angle_deg,
                } = &mut light.kind
                {
                    if track_edit(
                        &theme::property_slider(
                            ui,
                            "Inner Angle",
                            inner_angle_deg,
                            2.0..=85.0,
                            " deg",
                            None,
                        ),
                        outcome,
                        "Edit Spot Inner Angle",
                    ) {
                        if *outer_angle_deg < *inner_angle_deg + 1.0 {
                            *outer_angle_deg = (*inner_angle_deg + 1.0).min(89.0);
                        }
                        changed = true;
                    }
                    if track_edit(
                        &theme::property_slider(
                            ui,
                            "Outer Angle",
                            outer_angle_deg,
                            5.0..=89.0,
                            " deg",
                            None,
                        ),
                        outcome,
                        "Edit Spot Outer Angle",
                    ) {
                        if *inner_angle_deg > *outer_angle_deg - 1.0 {
                            *inner_angle_deg = (*outer_angle_deg - 1.0).max(2.0);
                        }
                        changed = true;
                    }
                    let mut dir = *direction;
                    let mut dir_changed = property_vec3(
                        ui,
                        "Direction",
                        &mut dir,
                        ["X:", "Y:", "Z:"],
                        DIR_DRAG_SPEED,
                        None,
                        outcome,
                        "Edit Spot Direction",
                    );
                    if theme::styled_button(
                        ui,
                        "Point Straight Down (-Y)",
                        theme::ButtonRole::Secondary,
                    )
                    .clicked()
                    {
                        dir = -Vec3::Y;
                        dir_changed = true;
                        outcome.record_instant("Point Spot Down");
                    }
                    if dir_changed {
                        let norm = dir.normalize_or_zero();
                        *direction = if norm.length_squared() < 1e-6 {
                            -Vec3::Y
                        } else {
                            norm
                        };
                        changed = true;
                    }
                }
            },
        );

        ui.add_space(6.0);
        if theme::styled_button(ui, "Delete Light", theme::ButtonRole::Danger).clicked() {
            delete_requested = true;
        }
    }

    if delete_requested {
        if let Some(removed) = state.cinematics.lighting.remove_light(idx) {
            state.selection = state
                .cinematics
                .lighting
                .selected_light
                .map(Selection::SceneLight)
                .unwrap_or(Selection::WorldStage);
            state.sync_extensions_to_sequence();
            state.status_message = format!("Deleted light '{}'", removed.name);
            outcome.record_instant("Delete Light");
        }
    } else if changed {
        state.engine_overrides.cinematics_fx = true;
        state.sync_extensions_to_sequence();
    }
}

fn draw_particle_emitter_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    idx: usize,
    outcome: &mut InspectorOutcome,
) {
    if idx >= state.cinematics.lighting.emitters.len() {
        theme::empty_state_card(
            ui,
            "Emitter Removed",
            "The selected particle emitter no longer exists in the scene.",
            None,
        );
        return;
    }

    let mut changed = false;
    let mut delete_requested = false;
    {
        let emitter = &mut state.cinematics.lighting.emitters[idx];
        let title = emitter.name.clone();
        if draw_object_header(
            ui,
            "FX",
            theme::PillTone::Info,
            &title,
            Some("Reset emitter rate, spread, rise speed, size and color to preset defaults"),
        ) {
            let defaults = ParticleEmitter::new(emitter.id, emitter.kind, emitter.position);
            emitter.rate = defaults.rate;
            emitter.spread = defaults.spread;
            emitter.rise_speed = defaults.rise_speed;
            emitter.size = defaults.size;
            emitter.color_rgb = defaults.color_rgb;
            changed = true;
            outcome.record_instant("Reset Emitter");
        }

        // Essential (Open by default)
        theme::collapsible_section(
            ui,
            ("insp_emitter_essential", idx),
            "Emitter Properties",
            None,
            true,
            |ui| {
                changed |= property_text_row(
                    ui,
                    "Name",
                    &mut emitter.name,
                    "Emitter name...",
                    outcome,
                    "Rename Emitter",
                );
                changed |= track_edit(
                    &ui.checkbox(&mut emitter.enabled, "Enabled"),
                    outcome,
                    "Toggle Emitter Enabled",
                );
                let prev_kind = emitter.kind;
                theme::property_row(ui, "Kind", None, |ui, control_w| {
                    egui::ComboBox::from_id_salt(("emitter_kind_combo", idx))
                        .width((control_w - 4.0).max(80.0))
                        .selected_text(emitter.kind.label())
                        .show_ui(ui, |ui| {
                            for &kind in ParticleKind::ALL {
                                ui.selectable_value(&mut emitter.kind, kind, kind.label());
                            }
                        });
                });
                if emitter.kind != prev_kind {
                    emitter.color_rgb = emitter.kind.default_color();
                    changed = true;
                    outcome.record_instant("Change Emitter Kind");
                }

                changed |= property_vec3(
                    ui,
                    "Position",
                    &mut emitter.position,
                    ["X:", "Y:", "Z:"],
                    POS_DRAG_SPEED,
                    None,
                    outcome,
                    "Move Emitter",
                );
                changed |= track_edit(
                    &theme::property_slider(ui, "Rate", &mut emitter.rate, 0.0..=120.0, "/s", None),
                    outcome,
                    "Edit Emitter Rate",
                );
                theme::property_row(ui, "Color", None, |ui, _| {
                    changed |= track_edit(
                        &ui.color_edit_button_rgb(&mut emitter.color_rgb),
                        outcome,
                        "Edit Emitter Color",
                    );
                });
            },
        );

        ui.add_space(4.0);

        // Advanced shaping (Collapsed by default)
        theme::collapsible_section(
            ui,
            ("insp_emitter_advanced", idx),
            "Advanced Shaping & Velocity",
            None,
            false,
            |ui| {
                changed |= track_edit(
                    &theme::property_slider(ui, "Spread", &mut emitter.spread, 0.0..=8.0, "", None),
                    outcome,
                    "Edit Emitter Spread",
                );
                changed |= track_edit(
                    &theme::property_slider(
                        ui,
                        "Rise Speed",
                        &mut emitter.rise_speed,
                        -5.0..=8.0,
                        "",
                        None,
                    ),
                    outcome,
                    "Edit Emitter Rise Speed",
                );
                changed |= track_edit(
                    &theme::property_slider(ui, "Size", &mut emitter.size, 0.05..=2.5, "", None),
                    outcome,
                    "Edit Emitter Size",
                );
            },
        );

        ui.add_space(6.0);
        if theme::styled_button(ui, "Delete Emitter", theme::ButtonRole::Danger).clicked() {
            delete_requested = true;
        }
    }

    if delete_requested {
        if let Some(removed) = state.cinematics.lighting.remove_emitter(idx) {
            state.selection = if !state.cinematics.lighting.emitters.is_empty() {
                Selection::ParticleEmitter(idx.min(state.cinematics.lighting.emitters.len() - 1))
            } else {
                Selection::WorldStage
            };
            state.sync_extensions_to_sequence();
            state.status_message = format!("Deleted particle emitter '{}'", removed.name);
            outcome.record_instant("Delete Emitter");
        }
    } else if changed {
        state.engine_overrides.cinematics_fx = true;
        state.sync_extensions_to_sequence();
    }
}

const SOUND_PRESETS: &[(&str, &str)] = &[
    ("Wooden Door Open", "minecraft:block.wooden_door.open"),
    ("Wooden Door Close", "minecraft:block.wooden_door.close"),
    ("Iron Door Open", "minecraft:block.iron_door.open"),
    ("Chest Open", "minecraft:block.chest.open"),
    ("Lever Click", "minecraft:block.lever.click"),
    ("Level Up Chime", "minecraft:entity.player.levelup"),
    ("Portal Travel", "minecraft:block.portal.travel"),
    ("Bell Ring", "minecraft:block.bell.use"),
    ("Thunder Clap", "minecraft:entity.lightning_bolt.thunder"),
];

const PARTICLE_PRESETS: &[(&str, &str)] = &[
    ("Happy Villager (Sparkles)", "minecraft:happy_villager"),
    ("Enchant Glint", "minecraft:enchant"),
    ("Portal Swirl", "minecraft:portal"),
    ("Flame Burst", "minecraft:flame"),
    ("Soul Fire", "minecraft:soul_fire_flame"),
    ("Heart", "minecraft:heart"),
    ("End Rod", "minecraft:end_rod"),
    ("Explosion Puff", "minecraft:explosion"),
];

fn parse_tp_command(cmd: &str) -> Option<[f32; 3]> {
    let trimmed = cmd.trim().trim_start_matches('/');
    let mut parts = trimmed.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("tp") {
        return None;
    }
    let target = parts.next()?;
    if target != "@p" && target != "@s" {
        return None;
    }
    let x = parts.next()?.parse::<f32>().ok()?;
    let y = parts.next()?.parse::<f32>().ok()?;
    let z = parts.next()?.parse::<f32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([x, y, z])
}

fn parse_weather_command(cmd: &str) -> Option<&'static str> {
    let trimmed = cmd.trim().trim_start_matches('/');
    let mut parts = trimmed.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("weather") {
        return None;
    }
    let mode = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    match mode.to_ascii_lowercase().as_str() {
        "clear" => Some("clear"),
        "rain" => Some("rain"),
        "thunder" => Some("thunder"),
        _ => None,
    }
}

fn parse_playsound_command(cmd: &str) -> Option<String> {
    let trimmed = cmd.trim().trim_start_matches('/');
    let mut parts = trimmed.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("playsound") {
        return None;
    }
    let sound = parts.next()?;
    Some(sound.to_string())
}

fn parse_particle_command(cmd: &str) -> Option<(String, u32)> {
    let trimmed = cmd.trim().trim_start_matches('/');
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() < 2 || !parts[0].eq_ignore_ascii_case("particle") {
        return None;
    }
    let particle = parts[1].to_string();
    let count = parts
        .get(9)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(20);
    Some((particle, count))
}

fn parse_emit_rhai(snippet: &str) -> Option<String> {
    let trimmed = snippet.trim().trim_end_matches(';').trim();
    let inner = trimmed.strip_prefix("emit(")?.strip_suffix(')')?.trim();
    let unquoted = inner.strip_prefix('"')?.strip_suffix('"')?;
    Some(unquoted.replace("\\\"", "\""))
}

fn format_emit_rhai(event_name: &str) -> String {
    let escaped = event_name.replace('"', "\\\"");
    format!("emit(\"{escaped}\");")
}

fn trigger_action_card_title(act: &TriggerAction) -> &'static str {
    match act {
        TriggerAction::RunMcCommand { command } => {
            if parse_tp_command(command).is_some() {
                "Teleport Player"
            } else if parse_weather_command(command).is_some() {
                "Change Weather"
            } else if parse_playsound_command(command).is_some() {
                "Play Sound"
            } else if parse_particle_command(command).is_some() {
                "Spawn Particles"
            } else {
                "MC Command"
            }
        }
        TriggerAction::RunRhai { snippet } => {
            if parse_emit_rhai(snippet).is_some() {
                "Fire Node Graph Event"
            } else {
                "Rhai Script"
            }
        }
        TriggerAction::PlayAnimation { .. } => "Play Animation",
        TriggerAction::PasteSchematic { .. } => "Paste Schematic",
        TriggerAction::StartDialogueTree { .. } => "Start Dialogue Tree",
        TriggerAction::ShowOverlayText { .. } => "Show Banner / Speech",
        TriggerAction::PlayCutscene {
            lock_camera: true, ..
        } => "Play Cutscene (Locked Cam)",
        TriggerAction::PlayCutscene {
            lock_camera: false, ..
        } => "Play Cutscene (Free Cam)",
        TriggerAction::TransitionPostFx { .. } => "Fade Post-FX Mood",
        TriggerAction::TransitionTimeOfDay { .. } => "Transition Time of Day",
        TriggerAction::TriggerPhysicsImpulse { .. } => "Physics Blast Impulse",
    }
}

fn interaction_kind_human_label(kind: &InteractionKind) -> &'static str {
    match kind {
        InteractionKind::ZoneTrigger => "Walk-In Volume",
        InteractionKind::NpcTalk { .. } => "Click / [F] on NPC",
        InteractionKind::InspectPoint => "Click / [F] Inspect Point",
        InteractionKind::PickupItem { .. } => "Pickup Item",
        InteractionKind::CommandTrigger { .. } => "Command / Script Trigger",
    }
}

fn interaction_kind_hint(kind: &InteractionKind) -> &'static str {
    match kind {
        InteractionKind::ZoneTrigger => {
            "Fires automatically when the player walks into this invisible 3D volume."
        }
        InteractionKind::NpcTalk { .. } => {
            "Shows a [F] talk prompt near the linked NPC or Actor."
        }
        InteractionKind::InspectPoint => {
            "Shows an interactive [F]/[E] prompt when inspecting this point or prop."
        }
        InteractionKind::PickupItem { .. } => {
            "Collects the specified item when the player interacts within range."
        }
        InteractionKind::CommandTrigger { auto_trigger: true } => {
            "Runs attached actions & scripts automatically when the player enters."
        }
        InteractionKind::CommandTrigger {
            auto_trigger: false,
        } => "Runs attached actions & scripts when the player presses [E] inside the volume.",
    }
}

fn push_unique_ci(list: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return;
    }
    if !list.iter().any(|s| s.eq_ignore_ascii_case(trimmed)) {
        list.push(trimmed.to_string());
    }
}

fn draw_interaction_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    idx: usize,
    outcome: &mut InspectorOutcome,
) {
    if idx >= state.npc_world.interactions.len() {
        theme::empty_state_card(
            ui,
            "Trigger Removed",
            "The selected trigger or interaction no longer exists.",
            None,
        );
        return;
    }

    // Snapshot scene lists up-front so we can populate real dropdowns without borrow conflicts
    let mut actor_names: Vec<String> = Vec::new();
    for actor in &state.sequence.actors {
        push_unique_ci(&mut actor_names, &actor.name);
    }
    for agent in &state.npc_world.agents {
        push_unique_ci(&mut actor_names, &agent.actor_name);
    }
    for ent in &state.telemetry.entities {
        if let Some(name) = &ent.custom_name {
            push_unique_ci(&mut actor_names, name);
        }
    }

    let mut sequence_names: Vec<String> = Vec::new();
    push_unique_ci(&mut sequence_names, &state.sequence.name);
    for extra in &state.sequence.extra_sequences {
        push_unique_ci(&mut sequence_names, &extra.name);
    }
    for clip in &state.sequencer.clips {
        push_unique_ci(&mut sequence_names, &clip.name);
    }

    let schematic_choices: Vec<(String, [u32; 3], usize)> = state
        .schematics
        .items
        .iter()
        .map(|s| (s.name.clone(), s.size, s.voxels.len()))
        .collect();

    let mut dialogue_passages: Vec<String> = Vec::new();
    for passage in &state.dialogue_tree.passages {
        push_unique_ci(&mut dialogue_passages, &passage.title);
    }

    // Detect if this trigger is already wired to a Node Graph event node
    let wired_in_graph = {
        let inter = &state.npc_world.interactions[idx];
        match &inter.kind {
            InteractionKind::NpcTalk { npc_name } => {
                let short = StudioState::actor_short_id(npc_name);
                state.logic_graph.nodes.iter().any(|n| match &n.kind {
                    NodeKind::OnNpcInteract { npc } => {
                        npc.eq_ignore_ascii_case(npc_name)
                            || (!short.is_empty() && StudioState::actor_short_id(npc) == short)
                    }
                    _ => false,
                })
            }
            _ => {
                let ev = if inter.event_name.trim().is_empty() {
                    inter.id.trim()
                } else {
                    inter.event_name.trim()
                };
                !ev.is_empty()
                    && state.logic_graph.nodes.iter().any(|n| match &n.kind {
                        NodeKind::OnTriggerEnter { zone } => zone.eq_ignore_ascii_case(ev),
                        _ => false,
                    })
            }
        }
    };

    let mut changed = false;
    let mut delete_requested = false;
    let mut test_now_requested = false;
    let mut open_node_graph_requested = false;

    {
        let inter = &mut state.npc_world.interactions[idx];

        // Auto-fill Event Name nicely from ID when blank
        if inter.event_name.trim().is_empty() {
            inter.event_name = if inter.id.trim().is_empty() {
                format!("trigger_{}", idx + 1)
            } else {
                inter.id.clone()
            };
        }

        // ── Header: Badge + Editable Label + Reset ──────────────────────────
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            theme::status_pill(ui, "TRIG", theme::PillTone::Info);

            let reset_reserve = 52.0;
            let label_w = (ui.available_width() - reset_reserve).max(70.0);
            let label_resp = ui.add(
                egui::TextEdit::singleline(&mut inter.label)
                    .desired_width(label_w)
                    .hint_text("Trigger label..."),
            );
            changed |= track_edit(&label_resp, outcome, "Rename Interaction");

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::styled_button(ui, "Reset", theme::ButtonRole::Ghost)
                    .on_hover_text("Reset volume to Doorway (2x3x1) / radius 2.5 and re-arm trigger")
                    .clicked()
                {
                    if inter.box_size.is_some() {
                        inter.box_size = Some(Vec3::new(2.0, 3.0, 1.0));
                    } else {
                        inter.radius = 2.5;
                    }
                    inter.triggered = false;
                    inter.inside_last_frame = false;
                    changed = true;
                    outcome.record_instant("Reset Interaction");
                }
            });
        });

        ui.add_space(4.0);

        // ── Quick Action Bar: Test Now (Green Play CTA) + Open in Node Graph (Steel-Blue CTA) ──
        let avail = ui.available_width().max(140.0);
        let gap = 6.0;
        let test_w = ((avail - gap) * 0.40).max(74.0);
        let graph_w = (avail - gap - test_w).max(88.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if blender_test_cta(
                ui,
                test_w,
                24.0,
                "Test Now",
                "Execute this trigger's actions, schematics, animations, scripts & node event immediately",
            )
            .clicked()
            {
                test_now_requested = true;
            }
            let graph_tip = if wired_in_graph {
                "Focus the existing wired trigger event node in Workspace::Logic"
            } else {
                "Create & wire an OnTriggerEnter / OnNpcInteract node in Workspace::Logic"
            };
            if blender_primary_cta(ui, graph_w, 24.0, "Open in Node Graph", graph_tip).clicked() {
                open_node_graph_requested = true;
            }
        });

        // ── Compact WHEN -> DO Summary Banner ───────────────────────────────
        ui.add_space(5.0);
        let geom_desc = if let Some(sz) = inter.box_size {
            format!("{:.1}×{:.1}×{:.1} Box", sz.x, sz.y, sz.z)
        } else {
            format!("r={:.1} Sphere", inter.radius)
        };
        let when_summary = match &inter.kind {
            InteractionKind::ZoneTrigger => format!("Walk into {geom_desc}"),
            InteractionKind::NpcTalk { npc_name } => {
                let target = if npc_name.trim().is_empty() {
                    "NPC"
                } else {
                    npc_name.trim()
                };
                format!("Click / [F] on '{target}' ({geom_desc})")
            }
            InteractionKind::InspectPoint => format!("Click / [F] Inspect ({geom_desc})"),
            InteractionKind::PickupItem { item_id, count } => {
                let short = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
                format!("Pickup {count}× {short}")
            }
            InteractionKind::CommandTrigger { auto_trigger: true } => {
                format!("Walk into {geom_desc} (Auto)")
            }
            InteractionKind::CommandTrigger {
                auto_trigger: false,
            } => format!("Press [E] in {geom_desc}"),
        };
        let mut do_parts: Vec<String> = Vec::new();
        if !inter.actions.is_empty() {
            let preview: Vec<&str> = inter
                .actions
                .iter()
                .take(2)
                .map(trigger_action_card_title)
                .collect();
            let more = if inter.actions.len() > 2 {
                format!(" +{} more", inter.actions.len() - 2)
            } else {
                String::new()
            };
            do_parts.push(format!("{}{more}", preview.join(", ")));
        }
        if wired_in_graph {
            do_parts.push("Node Graph".to_string());
        }
        if inter.has_mc_command() {
            do_parts.push("MC Cmd".to_string());
        }
        if inter.has_rhai_snippet() {
            do_parts.push("Rhai".to_string());
        }
        let do_summary = if do_parts.is_empty() {
            "No actions yet — add below or open Node Graph".to_string()
        } else {
            do_parts.join(" + ")
        };
        draw_when_do_summary(ui, &when_summary, &do_summary);
        ui.add_space(6.0);

        // ── Section 1: WHEN (Trigger Condition) ─────────────────────────────
        let geom_badge = if inter.box_size.is_some() {
            "Box"
        } else {
            "Sphere"
        };
        theme::collapsible_section(
            ui,
            ("insp_trig_when", idx),
            "WHEN (Trigger Condition)",
            Some((geom_badge, theme::PillTone::Info)),
            true,
            |ui| {
                // Visual selector for InteractionKind
                let current_kind_label = interaction_kind_human_label(&inter.kind);
                theme::property_row(
                    ui,
                    "Trigger Type",
                    Some("How the player activates this trigger or interaction"),
                    |ui, control_w| {
                        egui::ComboBox::from_id_salt(("interaction_kind_combo", idx))
                            .width((control_w - 4.0).max(96.0))
                            .selected_text(current_kind_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        matches!(inter.kind, InteractionKind::ZoneTrigger),
                                        "Walk-In Volume",
                                    )
                                    .clicked()
                                    && !matches!(inter.kind, InteractionKind::ZoneTrigger)
                                {
                                    inter.kind = InteractionKind::ZoneTrigger;
                                    if inter.box_size.is_none() {
                                        inter.box_size = Some(Vec3::new(2.0, 3.0, 1.0));
                                    }
                                    changed = true;
                                    outcome.record_instant("Change Trigger Type");
                                }
                                if ui
                                    .selectable_label(
                                        matches!(inter.kind, InteractionKind::NpcTalk { .. }),
                                        "Click / [F] on NPC",
                                    )
                                    .clicked()
                                    && !matches!(inter.kind, InteractionKind::NpcTalk { .. })
                                {
                                    let default_npc = actor_names
                                        .first()
                                        .cloned()
                                        .unwrap_or_else(|| "NPC_Guardian_02".to_string());
                                    inter.kind = InteractionKind::NpcTalk {
                                        npc_name: default_npc,
                                    };
                                    changed = true;
                                    outcome.record_instant("Change Trigger Type");
                                }
                                if ui
                                    .selectable_label(
                                        matches!(inter.kind, InteractionKind::InspectPoint),
                                        "Click / [F] Inspect Point",
                                    )
                                    .clicked()
                                    && !matches!(inter.kind, InteractionKind::InspectPoint)
                                {
                                    inter.kind = InteractionKind::InspectPoint;
                                    changed = true;
                                    outcome.record_instant("Change Trigger Type");
                                }
                                if ui
                                    .selectable_label(
                                        matches!(inter.kind, InteractionKind::PickupItem { .. }),
                                        "Pickup Item",
                                    )
                                    .clicked()
                                    && !matches!(inter.kind, InteractionKind::PickupItem { .. })
                                {
                                    inter.kind = InteractionKind::PickupItem {
                                        item_id: "minecraft:emerald".to_string(),
                                        count: 1,
                                    };
                                    changed = true;
                                    outcome.record_instant("Change Trigger Type");
                                }
                                if ui
                                    .selectable_label(
                                        matches!(inter.kind, InteractionKind::CommandTrigger { .. }),
                                        "Command / Script Trigger",
                                    )
                                    .clicked()
                                    && !matches!(inter.kind, InteractionKind::CommandTrigger { .. })
                                {
                                    inter.kind =
                                        InteractionKind::CommandTrigger { auto_trigger: true };
                                    changed = true;
                                    outcome.record_instant("Change Trigger Type");
                                }
                            });
                    },
                );

                ui.label(
                    RichText::new(interaction_kind_hint(&inter.kind))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );

                // Kind-specific controls (real scene Actors dropdown for NpcTalk!)
                match &mut inter.kind {
                    InteractionKind::NpcTalk { npc_name } => {
                        if !actor_names.is_empty() {
                            let selected_actor = if npc_name.trim().is_empty() {
                                "Pick Scene Actor...".to_string()
                            } else {
                                npc_name.clone()
                            };
                            theme::property_row(
                                ui,
                                "Scene Actor",
                                Some("Link this interaction directly to an Actor in your scene"),
                                |ui, control_w| {
                                    egui::ComboBox::from_id_salt(("npc_talk_actor_combo", idx))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(&selected_actor)
                                        .show_ui(ui, |ui| {
                                            for name in &actor_names {
                                                if ui
                                                    .selectable_label(
                                                        npc_name.eq_ignore_ascii_case(name),
                                                        name,
                                                    )
                                                    .clicked()
                                                {
                                                    *npc_name = name.clone();
                                                    changed = true;
                                                    outcome.record_instant("Select Trigger Actor");
                                                }
                                            }
                                        });
                                },
                            );
                        }
                        changed |= property_text_row(
                            ui,
                            "NPC Name",
                            npc_name,
                            "NPC_Guardian_02",
                            outcome,
                            "Edit NPC Name",
                        );
                    }
                    InteractionKind::PickupItem { item_id, count } => {
                        changed |= property_text_row(
                            ui,
                            "Item",
                            item_id,
                            "minecraft:emerald",
                            outcome,
                            "Edit Pickup Item",
                        );
                        theme::property_row(ui, "Count", None, |ui, _| {
                            changed |= track_edit(
                                &ui.add(egui::DragValue::new(count).range(1..=64)),
                                outcome,
                                "Edit Pickup Count",
                            );
                        });
                    }
                    InteractionKind::CommandTrigger { auto_trigger } => {
                        changed |= track_edit(
                            &ui.checkbox(auto_trigger, "Auto-Trigger on Walk-In"),
                            outcome,
                            "Toggle Auto-Trigger",
                        );
                    }
                    InteractionKind::ZoneTrigger | InteractionKind::InspectPoint => {}
                }

                ui.add_space(4.0);

                // Volume Geometry toggle: Box Volume (WxHxD) vs Sphere Radius
                let is_box = inter.box_size.is_some();
                theme::property_row(
                    ui,
                    "Volume Shape",
                    Some("Switch between a 3D Box AABB (great for doorways/rooms) or Sphere radius"),
                    |ui, control_w| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let half = ((control_w - 4.0) * 0.5).max(52.0);
                        if blender_toggle_chip(
                            ui,
                            half,
                            21.0,
                            "Box (W×H×D)",
                            is_box,
                            "Use a rectangular 3D box volume centered at Position",
                        )
                        .clicked()
                            && !is_box
                        {
                            let d = (inter.radius * 2.0).clamp(1.0, 12.0);
                            inter.box_size = Some(Vec3::new(d.min(4.0), 3.0, d.min(4.0)));
                            changed = true;
                            outcome.record_instant("Switch Trigger to Box Volume");
                        }
                        if blender_toggle_chip(
                            ui,
                            half,
                            21.0,
                            "Sphere Radius",
                            !is_box,
                            "Use a spherical distance radius around Position",
                        )
                        .clicked()
                            && is_box
                        {
                            inter.box_size = None;
                            changed = true;
                            outcome.record_instant("Switch Trigger to Sphere Radius");
                        }
                    },
                );

                // 1-Click Size Presets (2x2 clean matte grid)
                ui.add_space(2.0);
                ui.label(
                    RichText::new("1-Click Volume Presets")
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
                let preset_w = ((ui.available_width() - 4.0) * 0.5).max(58.0);
                let doorway = Vec3::new(2.0, 3.0, 1.0);
                let corridor = Vec3::new(4.0, 3.0, 2.0);
                let room = Vec3::new(6.0, 4.0, 6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let is_doorway = inter
                        .box_size
                        .is_some_and(|s| (s - doorway).length() < 0.08);
                    if blender_toggle_chip(
                        ui,
                        preset_w,
                        21.0,
                        "Doorway (2×3×1)",
                        is_doorway,
                        "Set volume to a 2x3x1 doorway trigger box",
                    )
                    .clicked()
                    {
                        inter.box_size = Some(doorway);
                        changed = true;
                        outcome.record_instant("Trigger Preset: Doorway");
                    }
                    let is_corridor = inter
                        .box_size
                        .is_some_and(|s| (s - corridor).length() < 0.08);
                    if blender_toggle_chip(
                        ui,
                        preset_w,
                        21.0,
                        "Corridor (4×3×2)",
                        is_corridor,
                        "Set volume to a 4x3x2 corridor trigger box",
                    )
                    .clicked()
                    {
                        inter.box_size = Some(corridor);
                        changed = true;
                        outcome.record_instant("Trigger Preset: Corridor");
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let is_room = inter.box_size.is_some_and(|s| (s - room).length() < 0.08);
                    if blender_toggle_chip(
                        ui,
                        preset_w,
                        21.0,
                        "Room (6×4×6)",
                        is_room,
                        "Set volume to a 6x4x6 room trigger box",
                    )
                    .clicked()
                    {
                        inter.box_size = Some(room);
                        changed = true;
                        outcome.record_instant("Trigger Preset: Room");
                    }
                    let is_point = inter.box_size.is_none() && (inter.radius - 2.5).abs() < 0.08;
                    if blender_toggle_chip(
                        ui,
                        preset_w,
                        21.0,
                        "Point (r=2.5)",
                        is_point,
                        "Set volume to a spherical point trigger (radius 2.5 blocks)",
                    )
                    .clicked()
                    {
                        inter.box_size = None;
                        inter.radius = 2.5;
                        changed = true;
                        outcome.record_instant("Trigger Preset: Point");
                    }
                });

                ui.add_space(4.0);
                changed |= property_vec3(
                    ui,
                    "Position",
                    &mut inter.position,
                    ["X:", "Y:", "Z:"],
                    POS_DRAG_SPEED,
                    None,
                    outcome,
                    "Move Interaction",
                );

                if let Some(box_sz) = &mut inter.box_size {
                    changed |= property_vec3(
                        ui,
                        "Box Size",
                        box_sz,
                        ["X:", "Y:", "Z:"],
                        SIZE_DRAG_SPEED,
                        Some(0.25..=128.0),
                        outcome,
                        "Resize Trigger Box",
                    );
                } else {
                    changed |= track_edit(
                        &theme::property_slider(
                            ui,
                            "Radius",
                            &mut inter.radius,
                            0.5..=24.0,
                            " blk",
                            Some("Activation sphere radius in blocks"),
                        ),
                        outcome,
                        "Edit Trigger Radius",
                    );
                }

                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    let prev_repeat = inter.repeatable;
                    let prev_once = inter.one_shot;
                    if track_edit(
                        &ui.checkbox(&mut inter.repeatable, "Repeatable"),
                        outcome,
                        "Toggle Repeatable",
                    ) {
                        if inter.repeatable && !prev_repeat {
                            inter.one_shot = false;
                        }
                        changed = true;
                    }
                    if track_edit(
                        &ui.checkbox(&mut inter.one_shot, "One-Shot"),
                        outcome,
                        "Toggle One-Shot",
                    ) {
                        if inter.one_shot && !prev_once {
                            inter.repeatable = false;
                        }
                        changed = true;
                    }
                    if inter.triggered
                        && theme::styled_button(ui, "Re-arm", theme::ButtonRole::Secondary)
                            .on_hover_text("Reset triggered state so this volume can fire again")
                            .clicked()
                    {
                        inter.triggered = false;
                        inter.inside_last_frame = false;
                        changed = true;
                        outcome.record_instant("Re-arm Trigger");
                    }
                });

                changed |= track_edit(
                    &ui.checkbox(
                        &mut inter.invisible_in_play,
                        "Hide Volume in Play Mode",
                    ),
                    outcome,
                    "Toggle Hide Volume in Play Mode",
                );
            },
        );

        ui.add_space(4.0);

        // ── Section 2: DO (Visual Actions — No Command Blocks Needed!) ──────
        let actions_badge = format!("{}", inter.actions.len());
        let actions_tone = if inter.actions.is_empty() {
            theme::PillTone::Neutral
        } else {
            theme::PillTone::Info
        };
        let default_seq = sequence_names
            .first()
            .cloned()
            .unwrap_or_else(|| "Cutscene_01".to_string());
        let default_schem = schematic_choices
            .first()
            .map(|(n, _, _)| n.clone())
            .unwrap_or_else(|| "Stone Archway".to_string());
        let default_passage = dialogue_passages
            .first()
            .cloned()
            .unwrap_or_else(|| "Arrival".to_string());
        let default_event = inter.event_name.clone();
        let trigger_pos = inter.position;

        theme::collapsible_section(
            ui,
            ("insp_trig_do_actions", idx),
            "DO (Visual Actions)",
            Some((&actions_badge, actions_tone)),
            true,
            |ui| {
                ui.horizontal(|ui| {
                    ui.menu_button(
                        RichText::new("+ Add Action")
                            .size(11.5)
                            .strong()
                            .color(SOFT_BLUE_TEXT),
                        |ui| {
                            ui.set_min_width(240.0);

                            // 1. Play Animation / Cutscene
                            ui.menu_button("Play Animation / Cutscene", |ui| {
                                ui.set_min_width(210.0);
                                if ui.button("Play Animation Clip").clicked() {
                                    inter.actions.push(TriggerAction::PlayAnimation {
                                        sequence_name: default_seq.clone(),
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Play Animation Action");
                                    ui.close();
                                }
                                if ui.button("Play Cutscene (Locked Camera)").clicked() {
                                    inter.actions.push(TriggerAction::PlayCutscene {
                                        sequence_name: default_seq.clone(),
                                        lock_camera: true,
                                        duration_s: 4.5,
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Locked Cutscene Action");
                                    ui.close();
                                }
                                if ui.button("Play Cutscene (Free Camera)").clicked() {
                                    inter.actions.push(TriggerAction::PlayCutscene {
                                        sequence_name: default_seq.clone(),
                                        lock_camera: false,
                                        duration_s: 4.0,
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Free Cutscene Action");
                                    ui.close();
                                }
                            });

                            // 2. Show Dialogue / Speech
                            ui.menu_button("Show Dialogue / Speech", |ui| {
                                ui.set_min_width(210.0);
                                if ui.button("Start Dialogue Tree").clicked() {
                                    inter.actions.push(TriggerAction::StartDialogueTree {
                                        passage_title: default_passage.clone(),
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Dialogue Action");
                                    ui.close();
                                }
                                if ui.button("Show Screen Banner / Speech").clicked() {
                                    inter.actions.push(TriggerAction::ShowOverlayText {
                                        text: "Objective Updated".to_string(),
                                        duration_s: 3.0,
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Banner Action");
                                    ui.close();
                                }
                            });

                            // 3. Paste Schematic (Open Door / Spawn Build)
                            ui.menu_button("Paste Schematic (Open Door / Spawn Build)", |ui| {
                                ui.set_min_width(220.0);
                                if schematic_choices.is_empty() {
                                    if ui.button("Paste Active Schematic").clicked() {
                                        inter.actions.push(TriggerAction::PasteSchematic {
                                            schematic_name: default_schem.clone(),
                                            offset: [0, 0, 0],
                                        });
                                        changed = true;
                                        outcome.record_instant("Add Paste Schematic Action");
                                        ui.close();
                                    }
                                } else {
                                    for (name, size, blocks) in &schematic_choices {
                                        let row_lbl = format!(
                                            "{name}  ({}×{}×{}, {blocks} blk)",
                                            size[0], size[1], size[2]
                                        );
                                        if ui.button(row_lbl).clicked() {
                                            inter.actions.push(TriggerAction::PasteSchematic {
                                                schematic_name: name.clone(),
                                                offset: [0, 0, 0],
                                            });
                                            changed = true;
                                            outcome.record_instant("Add Paste Schematic Action");
                                            ui.close();
                                        }
                                    }
                                }
                            });

                            // 4. Teleport Player
                            if ui.button("Teleport Player").clicked() {
                                inter.actions.push(TriggerAction::RunMcCommand {
                                    command: format!(
                                        "/tp @p {:.1} {:.1} {:.1}",
                                        trigger_pos.x, trigger_pos.y, trigger_pos.z
                                    ),
                                });
                                changed = true;
                                outcome.record_instant("Add Teleport Player Action");
                                ui.close();
                            }

                            // 5. Change Time / Weather / Post-FX
                            ui.menu_button("Change Time / Weather / Post-FX", |ui| {
                                ui.set_min_width(210.0);
                                if ui.button("Transition Time of Day").clicked() {
                                    inter.actions.push(TriggerAction::TransitionTimeOfDay {
                                        target_ticks: 18_000,
                                        duration_s: 3.5,
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Time Transition Action");
                                    ui.close();
                                }
                                if ui.button("Change Weather (Clear / Rain / Storm)").clicked() {
                                    inter.actions.push(TriggerAction::RunMcCommand {
                                        command: "/weather rain".to_string(),
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Weather Action");
                                    ui.close();
                                }
                                if ui.button("Fade Post-FX Mood").clicked() {
                                    inter.actions.push(TriggerAction::TransitionPostFx {
                                        preset: PostFxPreset::Noir.label().to_string(),
                                        duration_s: 2.0,
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Post-FX Action");
                                    ui.close();
                                }
                            });

                            // 6. Play Sound / Particles
                            ui.menu_button("Play Sound / Particles", |ui| {
                                ui.set_min_width(210.0);
                                if ui.button("Play Sound Effect").clicked() {
                                    inter.actions.push(TriggerAction::RunMcCommand {
                                        command: format!(
                                            "/playsound {} master @p",
                                            SOUND_PRESETS[0].1
                                        ),
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Play Sound Action");
                                    ui.close();
                                }
                                if ui.button("Spawn Particle Burst").clicked() {
                                    inter.actions.push(TriggerAction::RunMcCommand {
                                        command: format!(
                                            "/particle {} ~ ~1 ~ 0.5 0.5 0.5 0.1 20",
                                            PARTICLE_PRESETS[0].1
                                        ),
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Spawn Particles Action");
                                    ui.close();
                                }
                                if ui.button("Physics Blast Impulse").clicked() {
                                    inter.actions.push(TriggerAction::TriggerPhysicsImpulse {
                                        radius: 8.0,
                                        strength: 14.0,
                                    });
                                    changed = true;
                                    outcome.record_instant("Add Physics Impulse Action");
                                    ui.close();
                                }
                            });

                            // 7. Fire Node Graph Event
                            if ui.button("Fire Node Graph Event").clicked() {
                                inter.actions.push(TriggerAction::RunRhai {
                                    snippet: format_emit_rhai(&default_event),
                                });
                                changed = true;
                                outcome.record_instant("Add Node Graph Event Action");
                                ui.close();
                            }

                            ui.separator();
                            if ui.button("Raw Minecraft Command...").clicked() {
                                inter.actions.push(TriggerAction::RunMcCommand {
                                    command: "/say Trigger activated".to_string(),
                                });
                                changed = true;
                                outcome.record_instant("Add MC Command Action");
                                ui.close();
                            }
                            if ui.button("Raw Rhai Script Snippet...").clicked() {
                                inter.actions.push(TriggerAction::RunRhai {
                                    snippet: "log(\"trigger fired\");".to_string(),
                                });
                                changed = true;
                                outcome.record_instant("Add Rhai Script Action");
                                ui.close();
                            }
                        },
                    );
                });

                ui.add_space(4.0);
                if inter.actions.is_empty() {
                    ui.small(
                        RichText::new(
                            "Add an action above, or click 'Open in Node Graph' for branching logic & variables.",
                        )
                        .color(theme::TEXT_MUTED),
                    );
                }

                let mut remove_act: Option<usize> = None;
                for (a_idx, act) in inter.actions.iter_mut().enumerate() {
                    let card_title = trigger_action_card_title(act);
                    theme::card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("#{}", a_idx + 1))
                                    .size(10.5)
                                    .strong()
                                    .color(SOFT_BLUE_TEXT),
                            );
                            ui.label(
                                RichText::new(card_title)
                                    .size(11.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::icon_button(
                                    ui,
                                    18.0,
                                    false,
                                    true,
                                    "Remove action",
                                    theme::paint_close_x,
                                )
                                .clicked()
                                {
                                    remove_act = Some(a_idx);
                                }
                            });
                        });
                        ui.add_space(3.0);

                        match act {
                            TriggerAction::PlayAnimation { sequence_name } => {
                                let selected_display = if sequence_name.trim().is_empty() {
                                    "Select Animation...".to_string()
                                } else {
                                    sequence_name.clone()
                                };
                                theme::property_row(
                                    ui,
                                    "Animation",
                                    Some("Choose an animation sequence from this project"),
                                    |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_play_anim_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(&selected_display)
                                        .show_ui(ui, |ui| {
                                            for seq in &sequence_names {
                                                if ui
                                                    .selectable_label(
                                                        sequence_name.eq_ignore_ascii_case(seq),
                                                        seq,
                                                    )
                                                    .clicked()
                                                {
                                                    *sequence_name = seq.clone();
                                                    changed = true;
                                                    outcome.record_instant("Select Animation Clip");
                                                }
                                            }
                                        });
                                    },
                                );
                            }
                            TriggerAction::PasteSchematic {
                                schematic_name,
                                offset,
                            } => {
                                let selected_display = if schematic_name.trim().is_empty() {
                                    "(Active Schematic)".to_string()
                                } else {
                                    schematic_name.clone()
                                };
                                theme::property_row(
                                    ui,
                                    "Schematic",
                                    Some("Paste a saved schematic build at Trigger Position + Offset (e.g. swap a closed door for an open doorway)"),
                                    |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_paste_schem_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(&selected_display)
                                        .show_ui(ui, |ui| {
                                            for (name, size, blocks) in &schematic_choices {
                                                let item_lbl = format!(
                                                    "{name} ({}×{}×{})",
                                                    size[0], size[1], size[2]
                                                );
                                                let resp = ui
                                                    .selectable_label(
                                                        schematic_name.eq_ignore_ascii_case(name),
                                                        item_lbl,
                                                    )
                                                    .on_hover_text(format!("{blocks} blocks"));
                                                if resp.clicked() {
                                                    *schematic_name = name.clone();
                                                    changed = true;
                                                    outcome.record_instant("Select Schematic");
                                                }
                                            }
                                        });
                                    },
                                );
                                theme::property_row(
                                    ui,
                                    "Offset",
                                    Some("Block offset (X, Y, Z) relative to the trigger position"),
                                    |ui, control_w| {
                                        let gap = 4.0;
                                        let cell_w = ((control_w - gap * 2.0) / 3.0).max(32.0);
                                        ui.spacing_mut().item_spacing.x = gap;
                                        ui.spacing_mut().interact_size.x = cell_w;
                                        for (axis, prefix) in
                                            offset.iter_mut().zip(["X:", "Y:", "Z:"])
                                        {
                                            changed |= track_edit(
                                                &ui.add(
                                                    egui::DragValue::new(axis)
                                                        .speed(1)
                                                        .prefix(prefix),
                                                ),
                                                outcome,
                                                "Edit Schematic Offset",
                                            );
                                        }
                                    },
                                );
                            }
                            TriggerAction::PlayCutscene {
                                sequence_name,
                                lock_camera,
                                duration_s,
                            } => {
                                let selected_display = if sequence_name.trim().is_empty() {
                                    "Select Sequence...".to_string()
                                } else {
                                    sequence_name.clone()
                                };
                                theme::property_row(
                                    ui,
                                    "Clip",
                                    Some("Sequence clip to play when triggered"),
                                    |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_cutscene_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(&selected_display)
                                        .show_ui(ui, |ui| {
                                            for seq in &sequence_names {
                                                if ui
                                                    .selectable_label(
                                                        sequence_name.eq_ignore_ascii_case(seq),
                                                        seq,
                                                    )
                                                    .clicked()
                                                {
                                                    *sequence_name = seq.clone();
                                                    changed = true;
                                                    outcome.record_instant("Select Cutscene Clip");
                                                }
                                            }
                                        });
                                    },
                                );
                                changed |= track_edit(
                                    &ui.checkbox(lock_camera, "Lock Director Camera"),
                                    outcome,
                                    "Toggle Cutscene Camera Lock",
                                );
                                changed |= track_edit(
                                    &theme::property_slider(
                                        ui,
                                        "Duration",
                                        duration_s,
                                        0.5..=30.0,
                                        " s",
                                        None,
                                    ),
                                    outcome,
                                    "Edit Cutscene Duration",
                                );
                            }
                            TriggerAction::StartDialogueTree { passage_title } => {
                                let selected_display = if passage_title.trim().is_empty() {
                                    "(Entry Passage)".to_string()
                                } else {
                                    passage_title.clone()
                                };
                                theme::property_row(
                                    ui,
                                    "Passage",
                                    Some("Passage in your Twine Dialogue Tree to start"),
                                    |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_dialogue_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(&selected_display)
                                        .show_ui(ui, |ui| {
                                            if ui
                                                .selectable_label(
                                                    passage_title.trim().is_empty(),
                                                    "(Entry Passage)",
                                                )
                                                .clicked()
                                            {
                                                passage_title.clear();
                                                changed = true;
                                                outcome.record_instant("Select Dialogue Passage");
                                            }
                                            for title in &dialogue_passages {
                                                if ui
                                                    .selectable_label(
                                                        passage_title.eq_ignore_ascii_case(title),
                                                        title,
                                                    )
                                                    .clicked()
                                                {
                                                    *passage_title = title.clone();
                                                    changed = true;
                                                    outcome
                                                        .record_instant("Select Dialogue Passage");
                                                }
                                            }
                                        });
                                    },
                                );
                            }
                            TriggerAction::ShowOverlayText { text, duration_s } => {
                                changed |= property_text_row(
                                    ui,
                                    "Message",
                                    text,
                                    "Banner / subtitle text...",
                                    outcome,
                                    "Edit Overlay Text",
                                );
                                changed |= track_edit(
                                    &theme::property_slider(
                                        ui,
                                        "Show Time",
                                        duration_s,
                                        0.5..=15.0,
                                        " s",
                                        None,
                                    ),
                                    outcome,
                                    "Edit Overlay Duration",
                                );
                            }
                            TriggerAction::TransitionPostFx { preset, duration_s } => {
                                let resolved = PostFxPreset::from_name(preset)
                                    .map(|p| p.label().to_string())
                                    .unwrap_or_else(|| {
                                        if preset.trim().is_empty() {
                                            "Noir".to_string()
                                        } else {
                                            preset.clone()
                                        }
                                    });
                                theme::property_row(
                                    ui,
                                    "Post-FX",
                                    Some("Smoothly blend screen Post-FX into this look"),
                                    |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_postfx_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(&resolved)
                                        .show_ui(ui, |ui| {
                                            for &p in PostFxPreset::PRESETS {
                                                let active = PostFxPreset::from_name(preset)
                                                    == Some(p);
                                                if ui.selectable_label(active, p.label()).clicked()
                                                {
                                                    *preset = p.label().to_string();
                                                    changed = true;
                                                    outcome.record_instant("Select Post-FX Preset");
                                                }
                                            }
                                        });
                                    },
                                );
                                changed |= track_edit(
                                    &theme::property_slider(
                                        ui,
                                        "Fade",
                                        duration_s,
                                        0.2..=15.0,
                                        " s",
                                        None,
                                    ),
                                    outcome,
                                    "Edit PostFX Fade",
                                );
                            }
                            TriggerAction::TransitionTimeOfDay {
                                target_ticks,
                                duration_s,
                            } => {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let chip_w = ((ui.available_width() - 12.0) / 4.0).max(40.0);
                                    for (lbl, ticks) in [
                                        ("Dawn", 1_000i64),
                                        ("Noon", 6_000),
                                        ("Sunset", 12_000),
                                        ("Night", 18_000),
                                    ] {
                                        let active = (*target_ticks - ticks).abs() < 400;
                                        if blender_toggle_chip(
                                            ui,
                                            chip_w,
                                            20.0,
                                            lbl,
                                            active,
                                            &format!("Transition sky to {lbl} ({ticks} ticks)"),
                                        )
                                        .clicked()
                                        {
                                            *target_ticks = ticks;
                                            changed = true;
                                            outcome.record_instant("Set Time Transition Preset");
                                        }
                                    }
                                });
                                theme::property_row(ui, "Target Ticks", None, |ui, _| {
                                    changed |= track_edit(
                                        &ui.add(
                                            egui::DragValue::new(target_ticks)
                                                .range(0..=24_000)
                                                .speed(100),
                                        ),
                                        outcome,
                                        "Edit Target Time",
                                    );
                                });
                                changed |= track_edit(
                                    &theme::property_slider(
                                        ui,
                                        "Duration",
                                        duration_s,
                                        0.2..=20.0,
                                        " s",
                                        None,
                                    ),
                                    outcome,
                                    "Edit Time Transition Duration",
                                );
                            }
                            TriggerAction::TriggerPhysicsImpulse { radius, strength } => {
                                changed |= track_edit(
                                    &theme::property_slider(
                                        ui,
                                        "Radius",
                                        radius,
                                        1.0..=30.0,
                                        " blk",
                                        None,
                                    ),
                                    outcome,
                                    "Edit Impulse Radius",
                                );
                                changed |= track_edit(
                                    &theme::property_slider(
                                        ui,
                                        "Strength",
                                        strength,
                                        1.0..=40.0,
                                        "",
                                        None,
                                    ),
                                    outcome,
                                    "Edit Impulse Strength",
                                );
                            }
                            TriggerAction::RunMcCommand { command } => {
                                if let Some(mut dest) = parse_tp_command(command) {
                                    let mut dest_vec = Vec3::from_array(dest);
                                    let mut tp_changed = property_vec3(
                                        ui,
                                        "Target Pos",
                                        &mut dest_vec,
                                        ["X:", "Y:", "Z:"],
                                        POS_DRAG_SPEED,
                                        None,
                                        outcome,
                                        "Edit Teleport Target",
                                    );
                                    if theme::styled_button(
                                        ui,
                                        "Use Trigger Position",
                                        theme::ButtonRole::Ghost,
                                    )
                                    .clicked()
                                    {
                                        dest_vec = trigger_pos;
                                        tp_changed = true;
                                        outcome.record_instant("Snap Teleport to Trigger");
                                    }
                                    if tp_changed {
                                        dest = dest_vec.to_array();
                                        *command = format!(
                                            "/tp @p {:.1} {:.1} {:.1}",
                                            dest[0], dest[1], dest[2]
                                        );
                                        changed = true;
                                    }
                                } else if let Some(weather) = parse_weather_command(command) {
                                    theme::property_row(ui, "Weather", None, |ui, control_w| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let w = ((control_w - 8.0) / 3.0).max(38.0);
                                        for (lbl, key) in [
                                            ("Clear", "clear"),
                                            ("Rain", "rain"),
                                            ("Storm", "thunder"),
                                        ] {
                                            if blender_toggle_chip(
                                                ui,
                                                w,
                                                20.0,
                                                lbl,
                                                weather == key,
                                                &format!("Set weather to {lbl}"),
                                            )
                                            .clicked()
                                            {
                                                *command = format!("/weather {key}");
                                                changed = true;
                                                outcome.record_instant("Edit Weather Action");
                                            }
                                        }
                                    });
                                } else if let Some(sound_id) = parse_playsound_command(command) {
                                    let preset_label = SOUND_PRESETS
                                        .iter()
                                        .find(|(_, id)| *id == sound_id)
                                        .map(|(lbl, _)| *lbl)
                                        .unwrap_or(&sound_id);
                                    theme::property_row(ui, "Sound", None, |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_sound_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(preset_label)
                                        .show_ui(ui, |ui| {
                                            for &(lbl, id) in SOUND_PRESETS {
                                                if ui
                                                    .selectable_label(sound_id == id, lbl)
                                                    .clicked()
                                                {
                                                    *command =
                                                        format!("/playsound {id} master @p");
                                                    changed = true;
                                                    outcome.record_instant("Select Sound Effect");
                                                }
                                            }
                                        });
                                    });
                                } else if let Some((particle_id, mut count)) =
                                    parse_particle_command(command)
                                {
                                    let preset_label = PARTICLE_PRESETS
                                        .iter()
                                        .find(|(_, id)| *id == particle_id)
                                        .map(|(lbl, _)| *lbl)
                                        .unwrap_or(&particle_id);
                                    let mut next_particle = particle_id.clone();
                                    let mut particle_changed = false;
                                    theme::property_row(ui, "Effect", None, |ui, control_w| {
                                        egui::ComboBox::from_id_salt((
                                            "trig_particle_combo",
                                            idx,
                                            a_idx,
                                        ))
                                        .width((control_w - 4.0).max(90.0))
                                        .selected_text(preset_label)
                                        .show_ui(ui, |ui| {
                                            for &(lbl, id) in PARTICLE_PRESETS {
                                                if ui
                                                    .selectable_label(particle_id == id, lbl)
                                                    .clicked()
                                                {
                                                    next_particle = id.to_string();
                                                    particle_changed = true;
                                                    outcome
                                                        .record_instant("Select Particle Effect");
                                                }
                                            }
                                        });
                                    });
                                    if track_edit(
                                        &theme::property_slider_u32(
                                            ui,
                                            "Count",
                                            &mut count,
                                            1..=120,
                                            "",
                                            None,
                                        ),
                                        outcome,
                                        "Edit Particle Count",
                                    ) {
                                        particle_changed = true;
                                    }
                                    if particle_changed {
                                        *command = format!(
                                            "/particle {next_particle} ~ ~1 ~ 0.5 0.5 0.5 0.1 {count}"
                                        );
                                        changed = true;
                                    }
                                } else {
                                    changed |= property_text_row(
                                        ui,
                                        "Command",
                                        command,
                                        "/weather clear",
                                        outcome,
                                        "Edit Trigger MC Command",
                                    );
                                }
                            }
                            TriggerAction::RunRhai { snippet } => {
                                if let Some(mut ev_name) = parse_emit_rhai(snippet) {
                                    if property_text_row(
                                        ui,
                                        "Event",
                                        &mut ev_name,
                                        "door_opened",
                                        outcome,
                                        "Edit Node Graph Event",
                                    ) {
                                        *snippet = format_emit_rhai(&ev_name);
                                        changed = true;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.small(
                                            RichText::new("Fires SignalBus / Node Graph listeners.")
                                                .color(theme::TEXT_MUTED),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if theme::styled_button(
                                                ui,
                                                "Graph ->",
                                                theme::ButtonRole::Ghost,
                                            )
                                            .clicked()
                                            {
                                                open_node_graph_requested = true;
                                            }
                                        });
                                    });
                                } else {
                                    changed |= property_text_row(
                                        ui,
                                        "Rhai",
                                        snippet,
                                        "log(\"trigger fired\");",
                                        outcome,
                                        "Edit Trigger Rhai Snippet",
                                    );
                                }
                            }
                        }
                    });
                    ui.add_space(3.0);
                }

                if let Some(rm) = remove_act {
                    inter.actions.remove(rm);
                    changed = true;
                    outcome.record_instant("Remove Trigger Action");
                }
            },
        );

        ui.add_space(4.0);

        // ── Section 3: Advanced: Node Event, MC Command & Rhai Script ───────
        let has_advanced_script = inter.has_mc_command() || inter.has_rhai_snippet();
        let adv_badge = if has_advanced_script {
            Some(("Active", theme::PillTone::Info))
        } else {
            None
        };
        theme::collapsible_section(
            ui,
            ("insp_trig_advanced", idx),
            "Advanced: Node Event, MC Command & Rhai Script",
            adv_badge,
            has_advanced_script,
            |ui| {
                changed |= property_text_row(
                    ui,
                    "Event Name",
                    &mut inter.event_name,
                    &inter.id,
                    outcome,
                    "Edit Event Name",
                );
                changed |= property_text_row(
                    ui,
                    "MC Command",
                    &mut inter.mc_command,
                    "/time set night (optional)",
                    outcome,
                    "Edit Interaction Command",
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Rhai Script (optional)")
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                );
                let rhai_resp = ui.add(
                    egui::TextEdit::multiline(&mut inter.rhai_snippet)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("// e.g. set_var(\"door_open\", \"true\");"),
                );
                changed |= track_edit(&rhai_resp, outcome, "Edit Trigger Rhai Script");

                ui.add_space(3.0);
                theme::property_row(
                    ui,
                    "Wireframe Color",
                    Some("Viewport gizmo outline color for this trigger volume"),
                    |ui, _| {
                        changed |= track_edit(
                            &ui.color_edit_button_srgb(&mut inter.color_rgb),
                            outcome,
                            "Edit Trigger Wireframe Color",
                        );
                        let default_rgb = studio_gameplay::WorldInteraction::default().color_rgb;
                        if inter.color_rgb != default_rgb
                            && theme::styled_button(ui, "Default", theme::ButtonRole::Ghost)
                                .clicked()
                        {
                            inter.color_rgb = default_rgb;
                            changed = true;
                            outcome.record_instant("Reset Trigger Color");
                        }
                    },
                );
            },
        );

        ui.add_space(6.0);
        if theme::styled_button(ui, "Delete Trigger", theme::ButtonRole::Danger).clicked() {
            delete_requested = true;
        }
    }

    if delete_requested {
        let removed = state.npc_world.interactions.remove(idx);
        state.selection = if !state.npc_world.interactions.is_empty() {
            Selection::Interaction(idx.min(state.npc_world.interactions.len() - 1))
        } else {
            Selection::WorldStage
        };
        state.sync_extensions_to_sequence();
        state.status_message = format!("Deleted interaction '{}'", removed.label);
        outcome.record_instant("Delete Interaction");
    } else {
        if changed {
            state.sync_extensions_to_sequence();
        }
        if test_now_requested {
            state.execute_interaction_actions(idx);
        }
        if open_node_graph_requested {
            state.open_or_wire_interaction_in_logic_graph(idx);
        }
    }
}

fn draw_logic_node_inspector(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    outcome: &mut InspectorOutcome,
) {
    egui::ScrollArea::vertical()
        .id_salt("logic_node_inspector_scroll")
        .show(ui, |ui| {
            if let Some(node_id) = state.logic_editor_state.primary_selected {
                draw_object_header(ui, "NODE", theme::PillTone::Info, "Logic Node", None);
                let changed = node_inspector(ui, &mut state.logic_graph, node_id);
                if changed {
                    state.logic_diagnostics = state.logic_graph.validate();
                    state.sync_extensions_to_sequence();
                    if !state.is_playing_experience() {
                        state.logic_runtime.reload_graph(&state.logic_graph);
                    }
                    outcome.record_instant("Edit Logic Node");
                }
            } else {
                draw_object_header(ui, "NODE", theme::PillTone::Info, "Node Inspector", None);
                if theme::empty_state_card(
                    ui,
                    "No Node Selected",
                    "Click any node in the Logic Graph to inspect its fields, or right-click the canvas to add Events, Conditions, and Actions.",
                    Some("+ Add On Start Node"),
                ) {
                    let offset = state.logic_graph.nodes.len() as f32 * 28.0;
                    let nid = state
                        .logic_graph
                        .add_node([120.0 + offset, 120.0 + offset * 0.5], NodeKind::OnStart);
                    state.logic_editor_state.select_only(nid);
                    state.logic_editor_state.request_frame_all();
                    state.logic_diagnostics = state.logic_graph.validate();
                    state.sync_extensions_to_sequence();
                    if !state.is_playing_experience() {
                        state.logic_runtime.reload_graph(&state.logic_graph);
                    }
                    outcome.record_instant("Add Logic Node");
                }
            }

            ui.add_space(6.0);

            let keys: Vec<String> = state.logic_graph.variables.keys().cloned().collect();
            let var_badge = format!("{}", keys.len());
            let mut vars_changed = false;
            theme::collapsible_section(
                ui,
                "insp_logic_initial_vars",
                "Graph Initial Variables",
                Some((&var_badge, theme::PillTone::Neutral)),
                !keys.is_empty(),
                |ui| {
                    if keys.is_empty() {
                        ui.small(
                            RichText::new("No initial variables defined in this graph.")
                                .color(theme::TEXT_MUTED),
                        );
                    } else {
                        for key in keys {
                            if let Some(val) = state.logic_graph.variables.get_mut(&key) {
                                theme::property_row(ui, &key, None, |ui, control_w| match val {
                                    Value::Bool(b) => {
                                        vars_changed |= track_edit(
                                            &ui.checkbox(b, ""),
                                            outcome,
                                            "Edit Graph Variable",
                                        );
                                    }
                                    Value::Number(n) => {
                                        vars_changed |= track_edit(
                                            &ui.add(egui::DragValue::new(n).speed(NUM_DRAG_SPEED)),
                                            outcome,
                                            "Edit Graph Variable",
                                        );
                                    }
                                    Value::Text(s) | Value::Entity(s) => {
                                        vars_changed |= track_edit(
                                            &ui.add(
                                                egui::TextEdit::singleline(s)
                                                    .desired_width((control_w - 2.0).max(48.0)),
                                            ),
                                            outcome,
                                            "Edit Graph Variable",
                                        );
                                    }
                                });
                            }
                        }
                    }
                },
            );
            if vars_changed {
                state.sync_extensions_to_sequence();
                if !state.is_playing_experience() {
                    state.logic_runtime.reload_graph(&state.logic_graph);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_action_recipe_parsers_roundtrip_cleanly() {
        assert_eq!(
            parse_tp_command("/tp @p 12.5 64.0 -8.25"),
            Some([12.5, 64.0, -8.25])
        );
        assert_eq!(parse_tp_command("/say hello"), None);

        assert_eq!(parse_weather_command("/weather rain"), Some("rain"));
        assert_eq!(parse_weather_command("/weather thunder"), Some("thunder"));
        assert_eq!(parse_weather_command("/weather snow"), None);

        assert_eq!(
            parse_playsound_command("/playsound minecraft:block.wooden_door.open master @p"),
            Some("minecraft:block.wooden_door.open".to_string())
        );

        assert_eq!(
            parse_particle_command("/particle minecraft:happy_villager ~ ~1 ~ 0.5 0.5 0.5 0.1 25"),
            Some(("minecraft:happy_villager".to_string(), 25))
        );

        let rhai = format_emit_rhai("doorway_entered");
        assert_eq!(parse_emit_rhai(&rhai), Some("doorway_entered".to_string()));
        assert_eq!(parse_emit_rhai("log(\"hello\");"), None);
    }

    #[test]
    fn headless_interaction_and_trigger_zone_inspectors_render_all_actions_cleanly() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        let idx = state.insert_trigger_zone_at(Vec3::new(4.0, 64.0, -2.0));
        {
            let inter = &mut state.npc_world.interactions[idx];
            inter.box_size = Some(Vec3::new(2.0, 3.0, 1.0));
            inter.mc_command = "/say entered".into();
            inter.rhai_snippet = "set_var(\"opened\", \"true\");".into();
            inter.actions = vec![
                TriggerAction::PlayAnimation {
                    sequence_name: state.sequence.name.clone(),
                },
                TriggerAction::PasteSchematic {
                    schematic_name: "Stone Archway".into(),
                    offset: [0, 0, -2],
                },
                TriggerAction::PlayCutscene {
                    sequence_name: state.sequence.name.clone(),
                    lock_camera: true,
                    duration_s: 4.5,
                },
                TriggerAction::StartDialogueTree {
                    passage_title: "Arrival".into(),
                },
                TriggerAction::ShowOverlayText {
                    text: "Door unlocked!".into(),
                    duration_s: 3.0,
                },
                TriggerAction::TransitionPostFx {
                    preset: "Noir".into(),
                    duration_s: 2.0,
                },
                TriggerAction::TransitionTimeOfDay {
                    target_ticks: 18_000,
                    duration_s: 3.5,
                },
                TriggerAction::TriggerPhysicsImpulse {
                    radius: 6.0,
                    strength: 12.0,
                },
                TriggerAction::RunMcCommand {
                    command: "/tp @p 4.0 64.0 -2.0".into(),
                },
                TriggerAction::RunMcCommand {
                    command: "/weather rain".into(),
                },
                TriggerAction::RunMcCommand {
                    command: "/playsound minecraft:block.wooden_door.open master @p".into(),
                },
                TriggerAction::RunMcCommand {
                    command: "/particle minecraft:happy_villager ~ ~1 ~ 0.5 0.5 0.5 0.1 20".into(),
                },
                TriggerAction::RunMcCommand {
                    command: "/say custom".into(),
                },
                TriggerAction::RunRhai {
                    snippet: format_emit_rhai("door_opened"),
                },
                TriggerAction::RunRhai {
                    snippet: "log(\"custom\");".into(),
                },
            ];
        }

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 900.0))),
            ..Default::default()
        };

        for sel in [
            Selection::Interaction(idx),
            Selection::TriggerZone,
            Selection::WorldStage,
        ] {
            state.selection = sel;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                let _ = draw_inspector_v2(&mut state, ui);
            });
            out.textures_delta.clear();
        }

        // Also test Sphere mode + NpcTalk kind
        state.npc_world.interactions[idx].box_size = None;
        state.npc_world.interactions[idx].kind = InteractionKind::NpcTalk {
            npc_name: "Steve".into(),
        };
        state.selection = Selection::Interaction(idx);
        let mut out = ctx.run_ui(raw, |ui| {
            let _ = draw_inspector_v2(&mut state, ui);
        });
        out.textures_delta.clear();

        // Wiring existing narrative TriggerZone focuses its existing Node Graph entry without duplicating;
        // wiring a brand-new zone name creates and links fresh nodes cleanly.
        open_or_wire_narrative_trigger_in_logic_graph(&mut state);
        assert_eq!(state.workspace, Workspace::Logic);
        assert!(state.status_message.contains("Node Graph"));

        state.sequence.trigger.name = "brand_new_door_zone".to_string();
        let before = state.logic_graph.nodes.len();
        open_or_wire_narrative_trigger_in_logic_graph(&mut state);
        assert_eq!(state.workspace, Workspace::Logic);
        assert!(state.logic_graph.nodes.len() > before);
    }
}
