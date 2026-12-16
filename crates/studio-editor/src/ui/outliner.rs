//! Scene Outliner v2 panel: Search & Compact Type Filter, Unified `+ Add` Menu,
//! Multi-Select (Ctrl/Shift-click), Inline Rename, Vector Visibility Toggles,
//! Color-Coded Godot/Unity Scene Rows, Per-Row Context Menus (Focus | Duplicate | Rename | Delete),
//! and Live Horizon Entity Hierarchy.

use super::theme;
use super::workbench::{self, UiOutcome};
use super::{Selection, StudioCommand, StudioState};
use crate::gizmo::GizmoMode;
use crate::selection::SelectionSet;
use egui::{Align, Color32, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use glam::Vec3;
use studio_timeline::{AttachmentTarget, BoneId};

const ENTITY_PURPLE: Color32 = Color32::from_rgb(176, 128, 240);
const MODEL_SAND: Color32 = Color32::from_rgb(206, 184, 148);
const ITEM_PROP_CYAN: Color32 = Color32::from_rgb(84, 214, 232);
const SOFT_BLUE_TEXT: Color32 = Color32::from_rgb(142, 180, 232);

/// Type filter options for Outliner v2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutlinerFilter {
    #[default]
    All,
    Actors,
    Lights,
    Particles,
    Zones,
    Models,
    Live,
}

impl OutlinerFilter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Actors,
        Self::Lights,
        Self::Particles,
        Self::Zones,
        Self::Models,
        Self::Live,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Actors => "Actors",
            Self::Lights => "Lights",
            Self::Particles => "Particles",
            Self::Zones => "Zones",
            Self::Models => "Models",
            Self::Live => "Live",
        }
    }

    fn allows(self, section: Self) -> bool {
        self == Self::All || self == section
    }
}

/// Undo/camera/mutation signals returned by [`draw_outliner_v2`] so callers can
/// record clean edit history transactions and focus the viewport camera.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutlinerOutcome {
    pub begin_edit: Option<String>,
    pub commit_edit: bool,
    pub focus: Option<Vec3>,
    pub duplicated: bool,
    pub deleted: bool,
}

impl OutlinerOutcome {
    fn record_instant(&mut self, label: impl Into<String>) {
        self.begin_edit = Some(label.into());
        self.commit_edit = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenameTarget {
    Actor(usize),
    Light(usize),
    Emitter(usize),
    Interaction(usize),
    CustomModel(usize),
    ItemProp(usize),
}

#[derive(Clone, Debug, Default)]
struct OutlinerUiState {
    search: String,
    filter: OutlinerFilter,
    renaming: Option<RenameTarget>,
    rename_buf: String,
    focus_rename_input: bool,
    dragging_parent_child: Option<Selection>,
}

#[derive(Clone, Debug)]
enum RowAction {
    Focus(Vec3),
    Duplicate(Selection),
    StartRename(RenameTarget, String),
    CommitRename(RenameTarget, String),
    CancelRename,
    Delete(Selection),
    ToggleLightVis(usize),
    ToggleEmitterVis(usize),
    ToggleInteractionVis(usize),
    ToggleActorVis(usize),
    ToggleTriggerZoneVis,
}

/// Backwards-compatible wrapper delegating to [`draw_outliner_v2`] with a
/// persisted egui-local [`SelectionSet`].
pub fn draw_outliner(state: &mut StudioState, ui: &mut egui::Ui) {
    let sel_id = egui::Id::unique("studio_outliner_compat_selection_set");
    let mut sel: SelectionSet = ui
        .data_mut(|d| d.get_temp::<SelectionSet>(sel_id))
        .unwrap_or_default();
    let _ = draw_outliner_v2(state, &mut sel, ui, None);
    ui.data_mut(|d| d.insert_temp(sel_id, sel));
}

/// Draws Outliner v2 with unified search + `+ Add` menu, compact filter selector,
/// color-coded truncated scene rows with right-aligned vector eye toggles,
/// inline rename, Ctrl/Shift multi-select, and per-row context menus.
pub fn draw_outliner_v2(
    state: &mut StudioState,
    sel: &mut SelectionSet,
    ui: &mut egui::Ui,
    filter_override: Option<&str>,
) -> OutlinerOutcome {
    let mut outcome = OutlinerOutcome::default();
    sel.sync_from_single(state.selection);

    let ui_state_id = egui::Id::unique("studio_outliner_v2_ui_state");
    let mut ui_state: OutlinerUiState = ui
        .data_mut(|d| d.get_temp::<OutlinerUiState>(ui_state_id))
        .unwrap_or_default();

    if let Some(ovr) = filter_override {
        ui_state.search = ovr.to_string();
    }

    // Top bar: Search bar + crisp "+ Add" menu button
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let add_reserve = 64.0f32;
        let search_w = (ui.available_width() - add_reserve).max(90.0);
        ui.allocate_ui_with_layout(
            Vec2::new(search_w, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_max_width(search_w);
                theme::search_filter_bar(ui, &mut ui_state.search, "Search scene...");
            },
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let add_label = RichText::new("+ Add")
                .size(11.5)
                .strong()
                .color(SOFT_BLUE_TEXT);
            ui.menu_button(add_label, |ui| {
                ui.set_min_width(220.0);
                let pos = state.default_insert_anchor();
                let mut quick_out = UiOutcome::default();
                workbench::draw_quick_create_menu(ui, state, pos, &mut quick_out);
                if quick_out.created {
                    sel.set_only(state.selection);
                }
                if let Some(label) = quick_out.begin_edit {
                    outcome.begin_edit = Some(label);
                }
                if quick_out.commit_edit {
                    outcome.commit_edit = true;
                }
                if let Some(focus) = quick_out.focus {
                    outcome.focus = Some(focus);
                }
            });
        });
    });

    // Compact single-row filter selector (never wraps across 2-3 lines)
    let counts = FilterCounts::from_state(state);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let current_count = counts.count_for(ui_state.filter);
        let selected_text = format!("Filter: {} ({current_count})", ui_state.filter.label());
        let combo_w = (ui.available_width() - 68.0).clamp(112.0, 176.0);
        egui::ComboBox::from_id_salt("outliner_type_filter_combo")
            .width(combo_w)
            .selected_text(RichText::new(selected_text).size(11.0))
            .show_ui(ui, |ui| {
                for opt in OutlinerFilter::ALL {
                    let label = format!("{} ({})", opt.label(), counts.count_for(opt));
                    ui.selectable_value(&mut ui_state.filter, opt, label);
                }
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if sel.is_multi() {
                theme::status_pill(ui, &format!("{} sel", sel.len()), theme::PillTone::Info);
            } else if ui_state.filter != OutlinerFilter::All {
                if theme::styled_button(ui, "Reset", theme::ButtonRole::Ghost)
                    .on_hover_text("Show all scene categories")
                    .clicked()
                {
                    ui_state.filter = OutlinerFilter::All;
                }
            } else {
                ui.label(
                    RichText::new(format!("{} items", counts.all))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
            }
        });
    });

    ui.add_space(2.0);
    ui.separator();

    let query_lower = ui_state.search.trim().to_ascii_lowercase();
    let searching = !query_lower.is_empty();
    let filter = ui_state.filter;
    let t = state.sequence.current_time;

    // Pre-compute visible selection order so Shift+click range selection is exact
    let visible_order = collect_visible_order(state, filter, &query_lower);

    let modifiers = ui.input(|i| i.modifiers);
    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let pointer_released = ui.input(|i| i.pointer.primary_released());
    let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
    if esc_pressed {
        ui_state.dragging_parent_child = None;
    }
    let active_drag_child = ui_state.dragging_parent_child;
    let mut started_drag_child: Option<Selection> = None;
    let mut pending_reparent: Option<(Selection, AttachmentTarget)> = None;
    let mut hovered_drop_label: Option<String> = None;

    let mut clicked_row: Option<Selection> = None;
    let mut action: Option<RowAction> = None;
    let mut reset_filters_clicked = false;
    let mut quick_add_actor_clicked = false;

    egui::ScrollArea::vertical()
        .id_salt("scene_outliner_scroll")
        .show(ui, |ui| {
            if visible_order.is_empty() {
                ui.add_space(6.0);
                if searching || filter != OutlinerFilter::All {
                    if theme::empty_state_card(
                        ui,
                        "No Matching Objects",
                        "No scene objects match the current search or category filter.",
                        Some("Clear Filter"),
                    ) {
                        reset_filters_clicked = true;
                    }
                } else if theme::empty_state_card(
                    ui,
                    "Scene Is Empty",
                    "Use + Add above to insert Actors, Lights, Triggers, or browse the Entity Library.",
                    Some("+ Add Actor"),
                ) {
                    quick_add_actor_clicked = true;
                }
                return;
            }

            // Core Stage / Camera / Default Trigger rows
            if filter == OutlinerFilter::All {
                if matches_query("world stage shaders export environment", &query_lower) {
                    let s = Selection::WorldStage;
                    let selected = is_row_selected(state, sel, s);
                    let resp = draw_scene_row(
                        ui,
                        theme::TEXT_SECONDARY,
                        "World & Environment",
                        selected,
                        true,
                        "World stage environment, lighting, and scene settings (drop an attached object here to detach to World)",
                        None,
                    );
                    if let Some(child) = active_drag_child
                        && pointer_pos.is_some_and(|p| resp.row.rect.contains(p))
                    {
                        paint_drop_target_highlight(ui.painter(), resp.row.rect);
                        hovered_drop_label = Some("World (Detach)".to_string());
                        if pointer_released {
                            pending_reparent = Some((child, AttachmentTarget::World));
                        }
                    }
                    if resp.row.clicked() {
                        clicked_row = Some(s);
                    }
                }
                if matches_query("director camera cam", &query_lower) {
                    let s = Selection::DirectorCamera;
                    let selected = is_row_selected(state, sel, s);
                    let cam_pos = state.sequence.camera.sample(t).position;
                    let tip = format!(
                        "Director Camera\nPos: ({:.1}, {:.1}, {:.1})",
                        cam_pos.x, cam_pos.y, cam_pos.z
                    );
                    let resp = draw_scene_row(
                        ui,
                        theme::ACCENT_BLUE,
                        "Director Camera",
                        selected,
                        true,
                        &tip,
                        None,
                    );
                    if resp.row.clicked() {
                        clicked_row = Some(s);
                    }
                    resp.row.context_menu(|ui| {
                        if ui.button("Focus").clicked() {
                            action = Some(RowAction::Focus(cam_pos));
                            ui.close();
                        }
                    });
                }
            }

            if filter.allows(OutlinerFilter::Zones) {
                let trig_name = state.sequence.trigger.name.clone();
                if matches_query(&trig_name, &query_lower)
                    || matches_query("trigger zone narrative", &query_lower)
                {
                    let s = Selection::TriggerZone;
                    let selected = is_row_selected(state, sel, s);
                    let trig_pos = state.sequence.trigger.center;
                    let tip = format!(
                        "{trig_name}\nType: Narrative Trigger Zone\nPos: ({:.1}, {:.1}, {:.1})",
                        trig_pos.x, trig_pos.y, trig_pos.z
                    );
                    let resp = draw_scene_row(
                        ui,
                        theme::ACCENT_BLUE,
                        &trig_name,
                        selected,
                        state.overlays.show_trigger_zone,
                        &tip,
                        Some((
                            state.overlays.show_trigger_zone,
                            theme::ACCENT_BLUE,
                            "Toggle Trigger Zone overlay",
                        )),
                    );
                    if resp.eye_clicked {
                        action = Some(RowAction::ToggleTriggerZoneVis);
                    }
                    if resp.row.clicked() {
                        clicked_row = Some(s);
                    }
                    resp.row.context_menu(|ui| {
                        if ui.button("Focus").clicked() {
                            action = Some(RowAction::Focus(trig_pos));
                            ui.close();
                        }
                    });
                }
            }

            // 1. Timeline Actors
            if filter.allows(OutlinerFilter::Actors) {
                let total = state.sequence.actors.len();
                let matched_indices: Vec<usize> = state
                    .sequence
                    .actors
                    .iter()
                    .enumerate()
                    .filter(|(_, rig)| {
                        matches_query(&rig.name, &query_lower)
                            || matches_query(&rig.skin_name, &query_lower)
                            || matches_query("actor rig", &query_lower)
                            || BoneId::ALL
                                .iter()
                                .any(|b| matches_query(b.label(), &query_lower))
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = ("outliner_actors_sec", searching && !matched_indices.is_empty());
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Actors",
                        Some((&badge, theme::PillTone::Neutral)),
                        total > 0 || filter == OutlinerFilter::Actors,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new("No actors yet. Use + Add to insert one.")
                                        .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for actor_idx in matched_indices {
                                let rig = &state.sequence.actors[actor_idx];
                                let actor_name = rig.name.clone();
                                let skin_name = rig.skin_name.clone();
                                let root_pos = rig.root_position.sample(t, Vec3::ZERO)
                                    + Vec3::new(0.0, 1.0, 0.0);
                                let visible = state
                                    .cinematics
                                    .actor_fx
                                    .get(&actor_name)
                                    .map(|fx| fx.opacity > 0.01)
                                    .unwrap_or(true);
                                let target = RenameTarget::Actor(actor_idx);
                                let root_sel = Selection::ActorBone {
                                    actor: actor_idx,
                                    bone: BoneId::Root,
                                };

                                if ui_state.renaming == Some(target) {
                                    if let Some(a) = draw_inline_rename(ui, &mut ui_state, target) {
                                        action = Some(a);
                                    }
                                } else {
                                    let selected = is_row_selected(state, sel, root_sel);
                                    let vis_text = if visible { "Visible" } else { "Hidden" };
                                    let tip = format!(
                                        "{actor_name}\nType: Animated Actor ({skin_name}, {vis_text})\nPos: ({:.1}, {:.1}, {:.1})\nDouble-click to rename | Right-click for menu",
                                        root_pos.x, root_pos.y, root_pos.z
                                    );
                                    let resp = draw_scene_row(
                                        ui,
                                        theme::ACCENT_GREEN,
                                        &actor_name,
                                        selected,
                                        visible,
                                        &tip,
                                        Some((
                                            visible,
                                            theme::ACCENT_GREEN,
                                            "Toggle actor visibility (opacity)",
                                        )),
                                    );
                                    if resp.eye_clicked {
                                        action = Some(RowAction::ToggleActorVis(actor_idx));
                                    }
                                    if let Some(child) = active_drag_child
                                        && pointer_pos.is_some_and(|p| resp.row.rect.contains(p))
                                    {
                                        let drop_bone = if matches!(child, Selection::ItemProp(_)) {
                                            BoneId::RightArm
                                        } else {
                                            BoneId::Root
                                        };
                                        paint_drop_target_highlight(ui.painter(), resp.row.rect);
                                        hovered_drop_label =
                                            Some(format!("{actor_name} :: {}", drop_bone.label()));
                                        if pointer_released {
                                            pending_reparent = Some((
                                                child,
                                                AttachmentTarget::ActorBone {
                                                    actor_name: actor_name.clone(),
                                                    bone: drop_bone,
                                                },
                                            ));
                                        }
                                    }
                                    if resp.row.double_clicked() {
                                        action = Some(RowAction::StartRename(
                                            target,
                                            actor_name.clone(),
                                        ));
                                    } else if resp.row.clicked() {
                                        clicked_row = Some(root_sel);
                                    }
                                    draw_row_context_menu(
                                        &resp.row,
                                        root_sel,
                                        root_pos,
                                        Some((target, actor_name.clone())),
                                        &mut action,
                                    );
                                }

                                let actor_matches_directly =
                                    matches_query(&actor_name, &query_lower)
                                        || matches_query(&skin_name, &query_lower)
                                        || matches_query("actor rig", &query_lower);
                                let bone_selected_for_actor = matches!(
                                    state.selection,
                                    Selection::ActorBone { actor: a, bone }
                                        if a == actor_idx && bone != BoneId::Root
                                ) || matches!(
                                    state.selection,
                                    Selection::IkTarget { actor: a, .. } if a == actor_idx
                                );
                                let auto_expand_bones = searching || bone_selected_for_actor;

                                ui.indent(("actor_bones_indent", actor_idx), |ui| {
                                    let mut bone_hdr = egui::CollapsingHeader::new(
                                        RichText::new(format!("Bones ({})", BoneId::ALL.len()))
                                            .size(11.0)
                                            .color(theme::TEXT_MUTED),
                                    )
                                    .id_salt(("actor_tree", actor_idx))
                                    .default_open(false);
                                    if auto_expand_bones {
                                        bone_hdr = bone_hdr.open(Some(true));
                                    }
                                    bone_hdr.show(ui, |ui| {
                                        for bone in BoneId::ALL {
                                            if searching
                                                && !actor_matches_directly
                                                && !matches_query(bone.label(), &query_lower)
                                            {
                                                continue;
                                            }
                                            let bone_sel = Selection::ActorBone {
                                                actor: actor_idx,
                                                bone,
                                            };
                                            let selected = is_row_selected(state, sel, bone_sel);
                                            let indent_px = match bone {
                                                BoneId::Root => 0.0,
                                                BoneId::Body => 8.0,
                                                _ => 16.0,
                                            };
                                            let bone_tip = format!(
                                                "{actor_name} :: {}\nPos: ({:.1}, {:.1}, {:.1})",
                                                bone.label(),
                                                root_pos.x,
                                                root_pos.y,
                                                root_pos.z
                                            );
                                            ui.horizontal(|ui| {
                                                if indent_px > 0.0 {
                                                    ui.add_space(indent_px);
                                                }
                                                let resp = draw_scene_row(
                                                    ui,
                                                    theme::ACCENT_GREEN.gamma_multiply(0.8),
                                                    bone.label(),
                                                    selected,
                                                    visible,
                                                    &bone_tip,
                                                    None,
                                                );
                                                if let Some(child) = active_drag_child
                                                    && pointer_pos.is_some_and(|p| resp.row.rect.contains(p))
                                                {
                                                    paint_drop_target_highlight(ui.painter(), resp.row.rect);
                                                    hovered_drop_label = Some(format!(
                                                        "{actor_name} :: {}",
                                                        bone.label()
                                                    ));
                                                    if pointer_released {
                                                        pending_reparent = Some((
                                                            child,
                                                            AttachmentTarget::ActorBone {
                                                                actor_name: actor_name.clone(),
                                                                bone,
                                                            },
                                                        ));
                                                    }
                                                }
                                                if resp.row.clicked() {
                                                    clicked_row = Some(bone_sel);
                                                }
                                            });
                                        }
                                    });
                                });
                            }
                        },
                    );
                }
            }

            // 2. Dynamic Lights
            if filter.allows(OutlinerFilter::Lights) {
                let total = state.cinematics.lighting.lights.len();
                let matched_indices: Vec<usize> = state
                    .cinematics
                    .lighting
                    .lights
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| {
                        matches_query(&l.name, &query_lower)
                            || matches_query(l.kind.label(), &query_lower)
                            || matches_query("light", &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = ("outliner_lights_sec", searching && !matched_indices.is_empty());
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Dynamic Lights",
                        Some((&badge, theme::PillTone::Neutral)),
                        total > 0 || filter == OutlinerFilter::Lights,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new("No dynamic lights. Use + Add to insert one.")
                                        .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_indices {
                                let light = &state.cinematics.lighting.lights[idx];
                                let row_sel = Selection::SceneLight(idx);
                                let selected = is_row_selected(state, sel, row_sel);
                                let target = RenameTarget::Light(idx);
                                let pos = light.position;
                                let light_name = light.name.clone();
                                let enabled = light.enabled;
                                let kind_label = light.kind.label();

                                if ui_state.renaming == Some(target) {
                                    if let Some(a) = draw_inline_rename(ui, &mut ui_state, target) {
                                        action = Some(a);
                                    }
                                } else {
                                    let status = if enabled { "On" } else { "Off" };
                                    let pkey = StudioState::object_parenting_key_for_light(light.id);
                                    let parent_suffix = state
                                        .object_parenting
                                        .get(&pkey)
                                        .map(|(pt, _)| pt.active_target(t as f32))
                                        .filter(|tgt| tgt.is_attached())
                                        .map(|tgt| format!(" [-> {}]", tgt.display_label()))
                                        .unwrap_or_default();
                                    let display_name = format!("{light_name}{parent_suffix}");
                                    let tip = format!(
                                        "{light_name}\nType: {kind_label} Light ({status})\nPos: ({:.1}, {:.1}, {:.1})\nDrag onto an Actor or Bone to parent · Double-click to rename",
                                        pos.x, pos.y, pos.z
                                    );
                                    let resp = draw_scene_row(
                                        ui,
                                        theme::AMBER,
                                        &display_name,
                                        selected,
                                        enabled,
                                        &tip,
                                        Some((enabled, theme::AMBER, "Toggle light enabled")),
                                    );
                                    if resp.row.drag_started() {
                                        started_drag_child = Some(row_sel);
                                    }
                                    if resp.eye_clicked {
                                        action = Some(RowAction::ToggleLightVis(idx));
                                    }
                                    if resp.row.double_clicked() {
                                        action = Some(RowAction::StartRename(
                                            target,
                                            light_name.clone(),
                                        ));
                                    } else if resp.row.clicked() {
                                        clicked_row = Some(row_sel);
                                    }
                                    draw_row_context_menu(
                                        &resp.row,
                                        row_sel,
                                        pos,
                                        Some((target, light_name)),
                                        &mut action,
                                    );
                                }
                            }
                        },
                    );
                }
            }

            // 3. Triggers & Interactions
            if filter.allows(OutlinerFilter::Zones) {
                let total = state.npc_world.interactions.len();
                let matched_indices: Vec<usize> = state
                    .npc_world
                    .interactions
                    .iter()
                    .enumerate()
                    .filter(|(_, inter)| {
                        matches_query(&inter.label, &query_lower)
                            || matches_query(&inter.event_name, &query_lower)
                            || matches_query(inter.kind.label(), &query_lower)
                            || matches_query("trigger zone interaction", &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = ("outliner_zones_sec", searching && !matched_indices.is_empty());
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Triggers & Interactions",
                        Some((&badge, theme::PillTone::Info)),
                        total > 0 || filter == OutlinerFilter::Zones,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new("No triggers yet. Use + Add to insert one.")
                                        .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_indices {
                                let inter = &state.npc_world.interactions[idx];
                                let row_sel = Selection::Interaction(idx);
                                let selected = is_row_selected(state, sel, row_sel);
                                let target = RenameTarget::Interaction(idx);
                                let pos = inter.position;
                                let inter_label = inter.label.clone();
                                let visible = !inter.invisible_in_play;
                                let kind_label = inter.kind.label();

                                if ui_state.renaming == Some(target) {
                                    if let Some(a) = draw_inline_rename(ui, &mut ui_state, target) {
                                        action = Some(a);
                                    }
                                } else {
                                    let vis_text = if visible {
                                        "Visible in Play"
                                    } else {
                                        "Hidden in Play"
                                    };
                                    let geom_text = if let Some(sz) = inter.box_size {
                                        format!("{:.1}×{:.1}×{:.1} Box", sz.x, sz.y, sz.z)
                                    } else {
                                        format!("r={:.1} Sphere", inter.radius)
                                    };
                                    let action_count = inter.actions.len();
                                    let tip = format!(
                                        "{inter_label}\nType: {kind_label} ({geom_text}, {action_count} actions, {vis_text})\nPos: ({:.1}, {:.1}, {:.1})\nDouble-click to rename | Right-click for menu",
                                        pos.x, pos.y, pos.z
                                    );
                                    let resp = draw_scene_row(
                                        ui,
                                        theme::ACCENT_BLUE,
                                        &inter_label,
                                        selected,
                                        visible,
                                        &tip,
                                        Some((
                                            visible,
                                            theme::ACCENT_BLUE,
                                            "Toggle visibility in Play mode",
                                        )),
                                    );
                                    if resp.eye_clicked {
                                        action = Some(RowAction::ToggleInteractionVis(idx));
                                    }
                                    if resp.row.double_clicked() {
                                        action = Some(RowAction::StartRename(
                                            target,
                                            inter_label.clone(),
                                        ));
                                    } else if resp.row.clicked() {
                                        clicked_row = Some(row_sel);
                                    }
                                    draw_row_context_menu(
                                        &resp.row,
                                        row_sel,
                                        pos,
                                        Some((target, inter_label)),
                                        &mut action,
                                    );
                                }
                            }
                        },
                    );
                }
            }

            // 4. Particle Emitters
            if filter.allows(OutlinerFilter::Particles) {
                let total = state.cinematics.lighting.emitters.len();
                let matched_indices: Vec<usize> = state
                    .cinematics
                    .lighting
                    .emitters
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| {
                        matches_query(&e.name, &query_lower)
                            || matches_query(e.kind.label(), &query_lower)
                            || matches_query("particle emitter", &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = (
                        "outliner_particles_sec",
                        searching && !matched_indices.is_empty(),
                    );
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Particle Emitters",
                        Some((&badge, theme::PillTone::Neutral)),
                        total > 0 || filter == OutlinerFilter::Particles,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new("No emitters yet. Use + Add to insert one.")
                                        .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_indices {
                                let emitter = &state.cinematics.lighting.emitters[idx];
                                let row_sel = Selection::ParticleEmitter(idx);
                                let selected = is_row_selected(state, sel, row_sel);
                                let target = RenameTarget::Emitter(idx);
                                let pos = emitter.position;
                                let emit_name = emitter.name.clone();
                                let enabled = emitter.enabled;
                                let kind_label = emitter.kind.label();

                                if ui_state.renaming == Some(target) {
                                    if let Some(a) = draw_inline_rename(ui, &mut ui_state, target) {
                                        action = Some(a);
                                    }
                                } else {
                                    let status = if enabled { "On" } else { "Off" };
                                    let pkey =
                                        StudioState::object_parenting_key_for_particle(emitter.id);
                                    let parent_suffix = state
                                        .object_parenting
                                        .get(&pkey)
                                        .map(|(pt, _)| pt.active_target(t as f32))
                                        .filter(|tgt| tgt.is_attached())
                                        .map(|tgt| format!(" [-> {}]", tgt.display_label()))
                                        .unwrap_or_default();
                                    let display_name = format!("{emit_name}{parent_suffix}");
                                    let tip = format!(
                                        "{emit_name}\nType: {kind_label} Particles ({status})\nPos: ({:.1}, {:.1}, {:.1})\nDrag onto an Actor or Bone to parent · Double-click to rename",
                                        pos.x, pos.y, pos.z
                                    );
                                    let resp = draw_scene_row(
                                        ui,
                                        theme::CYAN,
                                        &display_name,
                                        selected,
                                        enabled,
                                        &tip,
                                        Some((enabled, theme::CYAN, "Toggle emitter enabled")),
                                    );
                                    if resp.row.drag_started() {
                                        started_drag_child = Some(row_sel);
                                    }
                                    if resp.eye_clicked {
                                        action = Some(RowAction::ToggleEmitterVis(idx));
                                    }
                                    if resp.row.double_clicked() {
                                        action = Some(RowAction::StartRename(
                                            target,
                                            emit_name.clone(),
                                        ));
                                    } else if resp.row.clicked() {
                                        clicked_row = Some(row_sel);
                                    }
                                    draw_row_context_menu(
                                        &resp.row,
                                        row_sel,
                                        pos,
                                        Some((target, emit_name)),
                                        &mut action,
                                    );
                                }
                            }
                        },
                    );
                }
            }

            // 5. 3D Models (.bbmodel)
            if filter.allows(OutlinerFilter::Models) {
                let total = state.custom_models.len();
                let matched_indices: Vec<usize> = state
                    .custom_models
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| {
                        matches_query(&m.model.name, &query_lower)
                            || matches_query("model bbmodel prop", &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = ("outliner_models_sec", searching && !matched_indices.is_empty());
                    theme::collapsible_section(
                        ui,
                        salt,
                        "3D Models",
                        Some((&badge, theme::PillTone::Neutral)),
                        total > 0 || filter == OutlinerFilter::Models,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new(
                                        "Import .bbmodel or use + Add -> Browse Entity Library.",
                                    )
                                    .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_indices {
                                let placed = &state.custom_models[idx];
                                let row_sel = Selection::CustomModel(idx);
                                let selected = is_row_selected(state, sel, row_sel);
                                let target = RenameTarget::CustomModel(idx);
                                let pos = placed.position;
                                let model_name = placed.model.name.clone();
                                let cube_count = placed.model.cubes.len();

                                if ui_state.renaming == Some(target) {
                                    if let Some(a) = draw_inline_rename(ui, &mut ui_state, target) {
                                        action = Some(a);
                                    }
                                } else {
                                    let parent_suffix = {
                                        let tgt = placed.parent_track.active_target(t as f32);
                                        if tgt.is_attached() {
                                            format!(" [-> {}]", tgt.display_label())
                                        } else {
                                            String::new()
                                        }
                                    };
                                    let display_name = format!("{model_name}{parent_suffix}");
                                    let tip = format!(
                                        "{model_name}\nType: 3D Model ({cube_count} cubes)\nPos: ({:.1}, {:.1}, {:.1})\nDrag onto an Actor or Bone to parent · Double-click to rename",
                                        pos.x, pos.y, pos.z
                                    );
                                    let resp = draw_scene_row(
                                        ui,
                                        MODEL_SAND,
                                        &display_name,
                                        selected,
                                        true,
                                        &tip,
                                        None,
                                    );
                                    if resp.row.drag_started() {
                                        started_drag_child = Some(row_sel);
                                    }
                                    if resp.row.double_clicked() {
                                        action = Some(RowAction::StartRename(
                                            target,
                                            model_name.clone(),
                                        ));
                                    } else if resp.row.clicked() {
                                        clicked_row = Some(row_sel);
                                    }
                                    draw_row_context_menu(
                                        &resp.row,
                                        row_sel,
                                        pos,
                                        Some((target, model_name)),
                                        &mut action,
                                    );
                                }
                            }
                        },
                    );
                }
            }

            // 5b. 3D Minecraft Item Props
            if filter.allows(OutlinerFilter::Models) {
                let total = state.item_props.len();
                let matched_indices: Vec<usize> = state
                    .item_props
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        matches_query(&p.name, &query_lower)
                            || matches_query(&p.item_id, &query_lower)
                            || matches_query("item prop weapon tool", &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = (
                        "outliner_item_props_sec",
                        searching && !matched_indices.is_empty(),
                    );
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Item Props",
                        Some((&badge, theme::PillTone::Info)),
                        total > 0,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new(
                                        "Drag any item from Workbench -> Items into the 3D viewport.",
                                    )
                                    .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_indices {
                                let prop = &state.item_props[idx];
                                let row_sel = Selection::ItemProp(idx);
                                let selected = is_row_selected(state, sel, row_sel);
                                let target = RenameTarget::ItemProp(idx);
                                let pos = state
                                    .evaluate_item_prop_world_pose(idx, t as f32)
                                    .map(|(p, _)| p)
                                    .unwrap_or(prop.position);
                                let prop_name = prop.name.clone();
                                let item_id = prop.item_id.clone();
                                let parent_suffix = {
                                    let tgt = prop.parent_track.active_target(t as f32);
                                    if tgt.is_attached() {
                                        format!(" [-> {}]", tgt.display_label())
                                    } else {
                                        String::new()
                                    }
                                };

                                if ui_state.renaming == Some(target) {
                                    if let Some(a) = draw_inline_rename(ui, &mut ui_state, target) {
                                        action = Some(a);
                                    }
                                } else {
                                    let display = format!("{prop_name}{parent_suffix}");
                                    let tip = format!(
                                        "{prop_name}\nItem: {item_id}\nPos: ({:.1}, {:.1}, {:.1})\nDrag onto an Actor or Bone to parent · Double-click to rename",
                                        pos.x, pos.y, pos.z
                                    );
                                    let resp = draw_scene_row_with_delete(
                                        ui,
                                        ITEM_PROP_CYAN,
                                        &display,
                                        selected,
                                        true,
                                        &tip,
                                    );
                                    if resp.row.drag_started() {
                                        started_drag_child = Some(row_sel);
                                    }
                                    if resp.delete_clicked {
                                        action = Some(RowAction::Delete(row_sel));
                                    } else if resp.row.double_clicked() {
                                        action = Some(RowAction::StartRename(
                                            target,
                                            prop_name.clone(),
                                        ));
                                    } else if resp.row.clicked() {
                                        clicked_row = Some(row_sel);
                                    }
                                    draw_row_context_menu(
                                        &resp.row,
                                        row_sel,
                                        pos,
                                        Some((target, prop_name)),
                                        &mut action,
                                    );
                                }
                            }
                        },
                    );
                }
            }

            // 6. Live Minecraft Entities streamed from Horizon
            if filter.allows(OutlinerFilter::Live) {
                let total = state.telemetry.entities.len();
                let matched_indices: Vec<usize> = state
                    .telemetry
                    .entities
                    .iter()
                    .enumerate()
                    .filter(|(_, ent)| {
                        matches_query(&ent.kind, &query_lower)
                            || ent
                                .custom_name
                                .as_deref()
                                .is_some_and(|n| matches_query(n, &query_lower))
                            || matches_query("live entity mob", &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();

                if !searching || !matched_indices.is_empty() {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_indices.len(), total, searching);
                    let salt = ("outliner_live_sec", searching && !matched_indices.is_empty());
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Live Entities",
                        Some((&badge, theme::PillTone::Neutral)),
                        total > 0 || filter == OutlinerFilter::Live,
                        |ui| {
                            if matched_indices.is_empty() {
                                ui.small(
                                    RichText::new(if state.telemetry.in_world {
                                        "No live entities nearby. Use + Add -> Browse Entity Library."
                                    } else {
                                        "Open a World Project to inspect live Minecraft entities."
                                    })
                                    .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_indices {
                                let ent = &state.telemetry.entities[idx];
                                let row_sel = Selection::LiveEntity(ent.id);
                                let selected = is_row_selected(state, sel, row_sel)
                                    || state.telemetry.selected_entity_id == Some(ent.id);
                                let short_kind = ent
                                    .kind
                                    .strip_prefix("minecraft:")
                                    .unwrap_or(&ent.kind);
                                let display_name = match &ent.custom_name {
                                    Some(name) if !name.trim().is_empty() => name.clone(),
                                    _ => format!("{short_kind} #{}", ent.id),
                                };
                                let role = if ent.is_mob { "Mob" } else { "Entity" };
                                let tip = format!(
                                    "{display_name}\nType: Live {role} ({})\nID: #{} | Pos: ({:.1}, {:.1}, {:.1})",
                                    ent.kind, ent.id, ent.pos.x, ent.pos.y, ent.pos.z
                                );
                                let resp = draw_scene_row(
                                    ui,
                                    ENTITY_PURPLE,
                                    &display_name,
                                    selected,
                                    true,
                                    &tip,
                                    None,
                                );
                                if resp.row.clicked() {
                                    clicked_row = Some(row_sel);
                                }
                                draw_row_context_menu(
                                    &resp.row,
                                    row_sel,
                                    ent.pos + Vec3::new(0.0, 0.9, 0.0),
                                    None,
                                    &mut action,
                                );
                            }
                        },
                    );
                }
            }

            // Audio Clips section
            if filter == OutlinerFilter::All {
                let total_clips = state.sequence.audio_clips.len();
                let matched_clips: Vec<usize> = state
                    .sequence
                    .audio_clips
                    .iter()
                    .enumerate()
                    .filter(|(_, clip)| {
                        if !searching {
                            return true;
                        }
                        let src_label = clip.effective_source().display_label();
                        matches_query(&clip.name, &query_lower)
                            || matches_query(&src_label, &query_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();
                if total_clips > 0 || !searching {
                    ui.add_space(4.0);
                    let badge = count_badge(matched_clips.len(), total_clips, searching);
                    let salt = ("outliner_audio_sec", searching && !matched_clips.is_empty());
                    theme::collapsible_section(
                        ui,
                        salt,
                        "Audio Clips",
                        Some((&badge, theme::PillTone::Neutral)),
                        total_clips > 0,
                        |ui| {
                            if matched_clips.is_empty() {
                                ui.small(
                                    RichText::new("No audio clips yet. Open Audio & MC Sounds or drop a .wav/.ogg/.mp3.")
                                        .color(theme::TEXT_MUTED),
                                );
                                return;
                            }
                            for idx in matched_clips {
                                let clip = &state.sequence.audio_clips[idx];
                                let row_sel = Selection::AudioClip(clip.id);
                                let selected = is_row_selected(state, sel, row_sel);
                                let src = clip.effective_source();
                                let label = format!(
                                    "[{}] {} ({:.2}s)",
                                    src.source_badge(),
                                    clip.name,
                                    clip.start_time
                                );
                                let tip = format!(
                                    "{}\nSource: {}\nStart: {:.2}s | Vol: {:.0}% | Pitch: {:.2}x",
                                    clip.name,
                                    src.display_label(),
                                    clip.start_time,
                                    clip.volume * 100.0,
                                    clip.pitch
                                );
                                let resp = draw_scene_row(
                                    ui,
                                    Color32::from_rgb(96, 210, 198),
                                    &label,
                                    selected,
                                    !clip.muted,
                                    &tip,
                                    None,
                                );
                                if resp.row.clicked() {
                                    clicked_row = Some(row_sel);
                                }
                            }
                        },
                    );
                }
            }
        });

    if let Some(child) = started_drag_child {
        ui_state.dragging_parent_child = Some(child);
    }
    if let Some((child, target)) = pending_reparent {
        if state.reparent_selection_preserve_world(child, target).is_ok() {
            state.set_single_selection(child);
            sel.set_only(child);
        }
        ui_state.dragging_parent_child = None;
    } else if pointer_released && ui_state.dragging_parent_child.is_some() {
        ui_state.dragging_parent_child = None;
    } else if let Some(child) = ui_state.dragging_parent_child
        && let Some(pos) = pointer_pos
    {
        let child_lbl = parentable_child_label(state, child);
        let ghost = if let Some(tgt) = hovered_drop_label {
            format!("Parent '{child_lbl}' -> {tgt}")
        } else {
            format!("Drag '{child_lbl}' onto an Actor or Bone to parent")
        };
        egui::Area::new(egui::Id::unique("outliner_drag_parent_ghost"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos + Vec2::new(12.0, 12.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(22, 26, 32, 236))
                    .stroke(Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(ghost)
                                .size(10.5)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
            });
    }

    if reset_filters_clicked {
        ui_state.search.clear();
        ui_state.filter = OutlinerFilter::All;
    }
    if quick_add_actor_clicked {
        let pos = state.default_insert_anchor();
        let idx = state.insert_animated_actor_at("steve", pos);
        let next = Selection::ActorBone {
            actor: idx,
            bone: BoneId::Root,
        };
        set_primary_selection(state, next);
        sel.set_only(next);
        outcome.record_instant("Add Actor");
    }

    // Apply click / multi-select update
    if let Some(row_sel) = clicked_row {
        apply_selection_click(state, sel, row_sel, modifiers, &visible_order);
    }

    // Apply deferred context menu / toggle / rename action
    if let Some(act) = action {
        apply_row_action(state, sel, &mut ui_state, &mut outcome, act);
    }

    ui.data_mut(|d| d.insert_temp(ui_state_id, ui_state));
    outcome
}

struct FilterCounts {
    all: usize,
    actors: usize,
    lights: usize,
    particles: usize,
    zones: usize,
    models: usize,
    live: usize,
}

impl FilterCounts {
    fn from_state(state: &StudioState) -> Self {
        let actors = state.sequence.actors.len();
        let lights = state.cinematics.lighting.lights.len();
        let particles = state.cinematics.lighting.emitters.len();
        let zones = state.npc_world.interactions.len() + 1; // +1 for narrative trigger zone
        let models = state.custom_models.len() + state.item_props.len();
        let live = state.telemetry.entities.len();
        let all = 2 + actors + lights + particles + zones + models + live;
        Self {
            all,
            actors,
            lights,
            particles,
            zones,
            models,
            live,
        }
    }

    fn count_for(&self, filter: OutlinerFilter) -> usize {
        match filter {
            OutlinerFilter::All => self.all,
            OutlinerFilter::Actors => self.actors,
            OutlinerFilter::Lights => self.lights,
            OutlinerFilter::Particles => self.particles,
            OutlinerFilter::Zones => self.zones,
            OutlinerFilter::Models => self.models,
            OutlinerFilter::Live => self.live,
        }
    }
}

struct SceneRowResponse {
    row: egui::Response,
    eye_clicked: bool,
}

/// Renders a clean Godot/Unity-style single-line scene tree row:
/// `[6px color dot] [truncated display name] ... [optional right-aligned vector eye]`.
fn draw_scene_row(
    ui: &mut egui::Ui,
    dot_color: Color32,
    label: &str,
    selected: bool,
    visible: bool,
    tooltip: &str,
    eye: Option<(bool, Color32, &str)>,
) -> SceneRowResponse {
    let row_h = 21.0f32;
    let total_w = ui.available_width().max(80.0);
    let eye_w = if eye.is_some() { 20.0 } else { 0.0 };
    let main_w = (total_w - eye_w).max(48.0);

    let mut eye_clicked = false;
    let row_resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;

            let (main_rect, mut resp) =
                ui.allocate_exact_size(Vec2::new(main_w, row_h), Sense::click_and_drag());

            if ui.is_rect_visible(main_rect) {
                let hovered = resp.hovered();
                let full_bg_rect = if eye.is_some() {
                    Rect::from_min_size(main_rect.min, Vec2::new(total_w, row_h))
                } else {
                    main_rect
                };
                if selected {
                    ui.painter().rect(
                        full_bg_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        theme::ACCENT_BLUE_FILL,
                        Stroke::new(1.0, theme::ACCENT_BLUE),
                        StrokeKind::Inside,
                    );
                } else if hovered {
                    ui.painter().rect_filled(
                        full_bg_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        theme::BG_HOVER,
                    );
                }

                // 6px color-coded type dot
                let dot_center = Pos2::new(main_rect.left() + 9.0, main_rect.center().y);
                let effective_dot = if visible {
                    dot_color
                } else {
                    theme::TEXT_MUTED
                };
                ui.painter().circle_filled(dot_center, 3.0, effective_dot);

                // Clean truncated display name
                let text_rect = Rect::from_min_max(
                    Pos2::new(main_rect.left() + 18.0, main_rect.top()),
                    Pos2::new((main_rect.right() - 4.0).max(main_rect.left() + 20.0), main_rect.bottom()),
                );
                let text_col = if selected {
                    Color32::WHITE
                } else if !visible {
                    theme::TEXT_MUTED
                } else {
                    theme::TEXT_PRIMARY
                };
                let mut text = RichText::new(label).size(11.5).color(text_col);
                if selected {
                    text = text.strong();
                }
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(text_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.set_max_width(text_rect.width());
                        ui.add(
                            egui::Label::new(text)
                                .truncate()
                                .selectable(false)
                                .sense(Sense::empty()),
                        );
                    },
                );
            }

            if !tooltip.is_empty() {
                resp = resp.on_hover_text(tooltip);
            }

            if let Some((is_vis, active_col, eye_tip)) = eye
                && draw_eye_button(ui, is_vis, active_col, eye_tip)
            {
                eye_clicked = true;
            }

            resp
        })
        .inner;

    SceneRowResponse {
        row: row_resp,
        eye_clicked,
    }
}

struct ItemPropRowResponse {
    row: egui::Response,
    delete_clicked: bool,
}

fn draw_scene_row_with_delete(
    ui: &mut egui::Ui,
    dot_color: Color32,
    label: &str,
    selected: bool,
    visible: bool,
    tooltip: &str,
) -> ItemPropRowResponse {
    let row_h = 21.0f32;
    let total_w = ui.available_width().max(80.0);
    let del_w = 20.0f32;
    let main_w = (total_w - del_w).max(48.0);
    let mut delete_clicked = false;
    let row = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (main_rect, mut resp) =
                ui.allocate_exact_size(Vec2::new(main_w, row_h), Sense::click_and_drag());
            if ui.is_rect_visible(main_rect) {
                let full_bg_rect = Rect::from_min_size(main_rect.min, Vec2::new(total_w, row_h));
                if selected {
                    ui.painter().rect(
                        full_bg_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        theme::ACCENT_BLUE_FILL,
                        Stroke::new(1.0, theme::ACCENT_BLUE),
                        StrokeKind::Inside,
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(
                        full_bg_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        theme::BG_HOVER,
                    );
                }
                let dot_center = Pos2::new(main_rect.left() + 9.0, main_rect.center().y);
                ui.painter().circle_filled(
                    dot_center,
                    3.0,
                    if visible { dot_color } else { theme::TEXT_MUTED },
                );
                let text_rect = Rect::from_min_max(
                    Pos2::new(main_rect.left() + 18.0, main_rect.top()),
                    Pos2::new(
                        (main_rect.right() - 4.0).max(main_rect.left() + 20.0),
                        main_rect.bottom(),
                    ),
                );
                let mut text = RichText::new(label).size(11.5).color(if selected {
                    Color32::WHITE
                } else {
                    theme::TEXT_PRIMARY
                });
                if selected {
                    text = text.strong();
                }
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(text_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.set_max_width(text_rect.width());
                        ui.add(
                            egui::Label::new(text)
                                .truncate()
                                .selectable(false)
                                .sense(Sense::empty()),
                        );
                    },
                );
            }
            if !tooltip.is_empty() {
                resp = resp.on_hover_text(tooltip);
            }
            let (del_rect, del_resp) =
                ui.allocate_exact_size(Vec2::new(del_w, row_h), Sense::click());
            if ui.is_rect_visible(del_rect) {
                let col = if del_resp.hovered() {
                    theme::DANGER_RED
                } else {
                    theme::TEXT_MUTED
                };
                theme::paint_close_x(ui.painter(), del_rect.shrink(5.0), col);
            }
            if del_resp.on_hover_text("Delete Item Prop").clicked() {
                delete_clicked = true;
            }
            resp
        })
        .inner;
    ItemPropRowResponse {
        row,
        delete_clicked,
    }
}

fn paint_drop_target_highlight(painter: &egui::Painter, rect: Rect) {
    painter.rect(
        rect,
        CornerRadius::same(theme::CHIP_RADIUS_U8),
        Color32::from_rgba_unmultiplied(64, 210, 148, 38),
        Stroke::new(1.6, theme::ACCENT_GREEN_BRIGHT),
        StrokeKind::Inside,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left() + 2.0, rect.bottom() - 1.0),
            Pos2::new(rect.right() - 2.0, rect.bottom() - 1.0),
        ],
        Stroke::new(2.0, theme::ACCENT_GREEN_BRIGHT),
    );
}

fn parentable_child_label(state: &StudioState, sel: Selection) -> String {
    match sel {
        Selection::ItemProp(idx) => state
            .item_props
            .get(idx)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| format!("Item Prop #{idx}")),
        Selection::CustomModel(idx) => state
            .custom_models
            .get(idx)
            .map(|m| m.model.name.clone())
            .unwrap_or_else(|| format!("Model #{idx}")),
        Selection::SceneLight(idx) => state
            .cinematics
            .lighting
            .lights
            .get(idx)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| format!("Light #{idx}")),
        Selection::ParticleEmitter(idx) => state
            .cinematics
            .lighting
            .emitters
            .get(idx)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| format!("Emitter #{idx}")),
        _ => "Object".to_string(),
    }
}

fn matches_query(haystack: &str, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    haystack.to_ascii_lowercase().contains(query_lower)
}

fn count_badge(matched: usize, total: usize, searching: bool) -> String {
    if searching {
        format!("{matched}/{total}")
    } else {
        format!("{total}")
    }
}

fn is_row_selected(state: &StudioState, sel: &SelectionSet, row: Selection) -> bool {
    sel.contains(row) || state.selection == row
}

/// Zero-tofu vector visibility eye toggle button backed by `studio_ui_kit::icons::paint_eye`.
fn draw_eye_button(ui: &mut egui::Ui, visible: bool, active_color: Color32, tooltip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(20.0, 21.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        if hovered {
            ui.painter().rect_filled(
                rect.shrink(1.5),
                CornerRadius::same(theme::CHIP_RADIUS_U8),
                theme::BG_ELEVATED,
            );
        }
        let icon_color = if hovered {
            Color32::WHITE
        } else if visible {
            active_color
        } else {
            theme::TEXT_MUTED
        };
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(13.0));
        theme::paint_eye(ui.painter(), icon_rect, visible, icon_color);
    }
    resp.on_hover_text(tooltip).clicked()
}

fn draw_inline_rename(
    ui: &mut egui::Ui,
    ui_state: &mut OutlinerUiState,
    target: RenameTarget,
) -> Option<RowAction> {
    let resp = ui.add(
        egui::TextEdit::singleline(&mut ui_state.rename_buf)
            .desired_width(ui.available_width().max(80.0)),
    );
    if ui_state.focus_rename_input {
        resp.request_focus();
        ui_state.focus_rename_input = false;
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        return Some(RowAction::CancelRename);
    }
    if resp.lost_focus() {
        return Some(RowAction::CommitRename(target, ui_state.rename_buf.clone()));
    }
    None
}

fn draw_row_context_menu(
    resp: &egui::Response,
    row_sel: Selection,
    focus_pos: Vec3,
    rename: Option<(RenameTarget, String)>,
    action: &mut Option<RowAction>,
) {
    resp.context_menu(|ui| {
        if ui.button("Focus").clicked() {
            *action = Some(RowAction::Focus(focus_pos));
            ui.close();
        }
        if ui.button("Duplicate").clicked() {
            *action = Some(RowAction::Duplicate(row_sel));
            ui.close();
        }
        if let Some((target, current_name)) = rename.clone()
            && ui.button("Rename").clicked()
        {
            *action = Some(RowAction::StartRename(target, current_name));
            ui.close();
        }
        ui.separator();
        if ui
            .button(RichText::new("Delete").color(theme::DANGER_RED))
            .clicked()
        {
            *action = Some(RowAction::Delete(row_sel));
            ui.close();
        }
    });
}

fn collect_visible_order(
    state: &StudioState,
    filter: OutlinerFilter,
    query_lower: &str,
) -> Vec<Selection> {
    let mut order = Vec::new();
    if filter == OutlinerFilter::All {
        if matches_query("world stage shaders export environment", query_lower) {
            order.push(Selection::WorldStage);
        }
        if matches_query("director camera cam", query_lower) {
            order.push(Selection::DirectorCamera);
        }
    }
    if filter.allows(OutlinerFilter::Zones) {
        let trig_name = &state.sequence.trigger.name;
        if matches_query(trig_name, query_lower)
            || matches_query("trigger zone narrative", query_lower)
        {
            order.push(Selection::TriggerZone);
        }
    }
    if filter.allows(OutlinerFilter::Actors) {
        for (i, rig) in state.sequence.actors.iter().enumerate() {
            let direct = matches_query(&rig.name, query_lower)
                || matches_query(&rig.skin_name, query_lower)
                || matches_query("actor rig", query_lower);
            if direct || BoneId::ALL.iter().any(|b| matches_query(b.label(), query_lower)) {
                order.push(Selection::ActorBone {
                    actor: i,
                    bone: BoneId::Root,
                });
                for bone in BoneId::ALL {
                    if bone != BoneId::Root && (direct || matches_query(bone.label(), query_lower)) {
                        order.push(Selection::ActorBone { actor: i, bone });
                    }
                }
            }
        }
    }
    if filter.allows(OutlinerFilter::Lights) {
        for (i, l) in state.cinematics.lighting.lights.iter().enumerate() {
            if matches_query(&l.name, query_lower)
                || matches_query(l.kind.label(), query_lower)
                || matches_query("light", query_lower)
            {
                order.push(Selection::SceneLight(i));
            }
        }
    }
    if filter.allows(OutlinerFilter::Zones) {
        for (i, inter) in state.npc_world.interactions.iter().enumerate() {
            if matches_query(&inter.label, query_lower)
                || matches_query(&inter.event_name, query_lower)
                || matches_query(inter.kind.label(), query_lower)
                || matches_query("trigger zone interaction", query_lower)
            {
                order.push(Selection::Interaction(i));
            }
        }
    }
    if filter.allows(OutlinerFilter::Particles) {
        for (i, e) in state.cinematics.lighting.emitters.iter().enumerate() {
            if matches_query(&e.name, query_lower)
                || matches_query(e.kind.label(), query_lower)
                || matches_query("particle emitter", query_lower)
            {
                order.push(Selection::ParticleEmitter(i));
            }
        }
    }
    if filter.allows(OutlinerFilter::Models) {
        for (i, m) in state.custom_models.iter().enumerate() {
            if matches_query(&m.model.name, query_lower)
                || matches_query("model bbmodel prop", query_lower)
            {
                order.push(Selection::CustomModel(i));
            }
        }
        for (i, p) in state.item_props.iter().enumerate() {
            if matches_query(&p.name, query_lower)
                || matches_query(&p.item_id, query_lower)
                || matches_query("item prop weapon tool", query_lower)
            {
                order.push(Selection::ItemProp(i));
            }
        }
    }
    if filter.allows(OutlinerFilter::Live) {
        for ent in &state.telemetry.entities {
            if matches_query(&ent.kind, query_lower)
                || ent
                    .custom_name
                    .as_deref()
                    .is_some_and(|n| matches_query(n, query_lower))
                || matches_query("live entity mob", query_lower)
            {
                order.push(Selection::LiveEntity(ent.id));
            }
        }
    }
    order
}

fn apply_selection_click(
    state: &mut StudioState,
    sel: &mut SelectionSet,
    row_sel: Selection,
    modifiers: egui::Modifiers,
    visible_order: &[Selection],
) {
    if modifiers.ctrl || modifiers.command {
        sel.toggle(row_sel);
        let active = sel.primary_or_first().unwrap_or(Selection::WorldStage);
        set_primary_selection(state, active);
    } else if modifiers.shift {
        let anchor = sel.primary_or_first().unwrap_or(state.selection);
        if let (Some(a), Some(b)) = (
            visible_order.iter().position(|&s| s == anchor),
            visible_order.iter().position(|&s| s == row_sel),
        ) {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            sel.extend(visible_order[lo..=hi].iter().copied());
            sel.primary = Some(row_sel);
        } else {
            sel.add(row_sel);
        }
        set_primary_selection(state, row_sel);
    } else {
        sel.set_only(row_sel);
        set_primary_selection(state, row_sel);
    }
}

fn set_primary_selection(state: &mut StudioState, target: Selection) {
    state.selection = target;
    match target {
        Selection::SceneLight(idx) => {
            state.cinematics.lighting.selected_light = Some(idx);
            state.gizmo_mode = GizmoMode::Translate;
        }
        Selection::ParticleEmitter(_)
        | Selection::Interaction(_)
        | Selection::ItemProp(_) => {
            state.gizmo_mode = GizmoMode::Translate;
        }
        Selection::LiveEntity(id) => {
            state.telemetry.selected_entity_id = Some(id);
            state.status_message = format!("Selected live entity #{id}");
        }
        _ => {}
    }
}

fn apply_row_action(
    state: &mut StudioState,
    sel: &mut SelectionSet,
    ui_state: &mut OutlinerUiState,
    outcome: &mut OutlinerOutcome,
    action: RowAction,
) {
    match action {
        RowAction::Focus(pos) => {
            state.active_camera_mut().target = pos;
            outcome.focus = Some(pos);
            state.status_message = format!(
                "Focused camera on ({:.1}, {:.1}, {:.1})",
                pos.x, pos.y, pos.z
            );
        }
        RowAction::StartRename(target, current) => {
            ui_state.renaming = Some(target);
            ui_state.rename_buf = current;
            ui_state.focus_rename_input = true;
        }
        RowAction::CancelRename => {
            ui_state.renaming = None;
            ui_state.rename_buf.clear();
            ui_state.focus_rename_input = false;
        }
        RowAction::CommitRename(target, raw_name) => {
            ui_state.renaming = None;
            ui_state.focus_rename_input = false;
            let trimmed = raw_name.trim().to_string();
            if trimmed.is_empty() {
                return;
            }
            match target {
                RenameTarget::Actor(idx) => {
                    if let Some(rig) = state.sequence.actors.get_mut(idx)
                        && rig.name != trimmed
                    {
                        let old_name = rig.name.clone();
                        rig.name = trimmed.clone();
                        if let Some(fx) = state.cinematics.actor_fx.remove(&old_name) {
                            state.cinematics.actor_fx.insert(trimmed.clone(), fx);
                        }
                        state.sync_extensions_to_sequence();
                        state.status_message = format!("Renamed actor to '{trimmed}'");
                        outcome.record_instant("Rename Actor");
                    }
                }
                RenameTarget::Light(idx) => {
                    if let Some(light) = state.cinematics.lighting.lights.get_mut(idx)
                        && light.name != trimmed
                    {
                        light.name = trimmed.clone();
                        state.sync_extensions_to_sequence();
                        state.status_message = format!("Renamed light to '{trimmed}'");
                        outcome.record_instant("Rename Light");
                    }
                }
                RenameTarget::Emitter(idx) => {
                    if let Some(emitter) = state.cinematics.lighting.emitters.get_mut(idx)
                        && emitter.name != trimmed
                    {
                        emitter.name = trimmed.clone();
                        state.sync_extensions_to_sequence();
                        state.status_message = format!("Renamed emitter to '{trimmed}'");
                        outcome.record_instant("Rename Emitter");
                    }
                }
                RenameTarget::Interaction(idx) => {
                    if let Some(inter) = state.npc_world.interactions.get_mut(idx)
                        && inter.label != trimmed
                    {
                        inter.label = trimmed.clone();
                        state.sync_extensions_to_sequence();
                        state.status_message = format!("Renamed interaction to '{trimmed}'");
                        outcome.record_instant("Rename Interaction");
                    }
                }
                RenameTarget::CustomModel(idx) => {
                    if let Some(placed) = state.custom_models.get_mut(idx)
                        && placed.model.name != trimmed
                    {
                        placed.model.name = trimmed.clone();
                        state.status_message = format!("Renamed model to '{trimmed}'");
                        outcome.record_instant("Rename Model");
                    }
                }
                RenameTarget::ItemProp(idx) => {
                    if let Some(prop) = state.item_props.get_mut(idx)
                        && prop.name != trimmed
                    {
                        prop.name = trimmed.clone();
                        state.sync_extensions_to_sequence();
                        state.status_message = format!("Renamed item prop to '{trimmed}'");
                        outcome.record_instant("Rename Item Prop");
                    }
                }
            }
        }
        RowAction::ToggleLightVis(idx) => {
            if let Some(light) = state.cinematics.lighting.lights.get_mut(idx) {
                light.enabled = !light.enabled;
                state.engine_overrides.cinematics_fx = true;
                state.sync_extensions_to_sequence();
                outcome.record_instant("Toggle Light Visibility");
            }
        }
        RowAction::ToggleEmitterVis(idx) => {
            if let Some(emitter) = state.cinematics.lighting.emitters.get_mut(idx) {
                emitter.enabled = !emitter.enabled;
                state.engine_overrides.cinematics_fx = true;
                state.sync_extensions_to_sequence();
                outcome.record_instant("Toggle Emitter Visibility");
            }
        }
        RowAction::ToggleInteractionVis(idx) => {
            if let Some(inter) = state.npc_world.interactions.get_mut(idx) {
                inter.invisible_in_play = !inter.invisible_in_play;
                state.sync_extensions_to_sequence();
                outcome.record_instant("Toggle Interaction Visibility");
            }
        }
        RowAction::ToggleActorVis(idx) => {
            if let Some(name) = state.sequence.actors.get(idx).map(|r| r.name.clone()) {
                let fx = state.cinematics.actor_fx.entry(name).or_default();
                fx.opacity = if fx.opacity > 0.01 { 0.0 } else { 1.0 };
                state.engine_overrides.cinematics_fx = true;
                state.sync_extensions_to_sequence();
                outcome.record_instant("Toggle Actor Visibility");
            }
        }
        RowAction::ToggleTriggerZoneVis => {
            state.overlays.show_trigger_zone = !state.overlays.show_trigger_zone;
        }
        RowAction::Duplicate(target) => {
            duplicate_selection(state, sel, outcome, target);
        }
        RowAction::Delete(target) => {
            delete_selection(state, sel, outcome, target);
        }
    }
}

fn duplicate_selection(
    state: &mut StudioState,
    sel: &mut SelectionSet,
    outcome: &mut OutlinerOutcome,
    target: Selection,
) {
    match target {
        Selection::SceneLight(idx) => {
            if let Some(mut copy) = state.cinematics.lighting.lights.get(idx).cloned() {
                let id = state.cinematics.lighting.next_id.max(1);
                state.cinematics.lighting.next_id = id.saturating_add(1);
                copy.id = id;
                copy.name = format!("{} Copy", copy.name);
                copy.position += Vec3::new(1.0, 0.0, 0.0);
                let name = copy.name.clone();
                state.cinematics.lighting.lights.push(copy);
                let new_idx = state.cinematics.lighting.lights.len() - 1;
                let new_sel = Selection::SceneLight(new_idx);
                set_primary_selection(state, new_sel);
                sel.set_only(new_sel);
                state.engine_overrides.cinematics_fx = true;
                state.sync_extensions_to_sequence();
                state.status_message = format!("Duplicated light '{name}'");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Light");
            }
        }
        Selection::ParticleEmitter(idx) => {
            if let Some(mut copy) = state.cinematics.lighting.emitters.get(idx).cloned() {
                let id = state.cinematics.lighting.next_id.max(1);
                state.cinematics.lighting.next_id = id.saturating_add(1);
                copy.id = id;
                copy.name = format!("{} Copy", copy.name);
                copy.position += Vec3::new(1.0, 0.0, 0.0);
                let name = copy.name.clone();
                state.cinematics.lighting.emitters.push(copy);
                let new_idx = state.cinematics.lighting.emitters.len() - 1;
                let new_sel = Selection::ParticleEmitter(new_idx);
                set_primary_selection(state, new_sel);
                sel.set_only(new_sel);
                state.engine_overrides.cinematics_fx = true;
                state.sync_extensions_to_sequence();
                state.status_message = format!("Duplicated emitter '{name}'");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Emitter");
            }
        }
        Selection::Interaction(idx) => {
            if let Some(mut copy) = state.npc_world.interactions.get(idx).cloned() {
                let n = state.npc_world.interactions.len() + 1;
                copy.id = format!("{}_copy_{n}", copy.id);
                copy.event_name = format!("{}_copy_{n}", copy.event_name);
                copy.label = format!("{} Copy", copy.label);
                copy.position += Vec3::new(1.0, 0.0, 0.0);
                copy.triggered = false;
                let label = copy.label.clone();
                state.npc_world.interactions.push(copy);
                let new_idx = state.npc_world.interactions.len() - 1;
                let new_sel = Selection::Interaction(new_idx);
                set_primary_selection(state, new_sel);
                sel.set_only(new_sel);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Duplicated interaction '{label}'");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Interaction");
            }
        }
        Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => {
            if let Some(mut copy) = state.sequence.actors.get(actor).cloned() {
                copy.name = format!("{} Copy", copy.name);
                for k in &mut copy.root_position.x.keys {
                    k.value += 1.0;
                }
                let name = copy.name.clone();
                state.sequence.actors.push(copy);
                let new_idx = state.sequence.actors.len() - 1;
                let new_sel = Selection::ActorBone {
                    actor: new_idx,
                    bone: BoneId::Root,
                };
                set_primary_selection(state, new_sel);
                sel.set_only(new_sel);
                state.status_message = format!("Duplicated actor '{name}'");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Actor");
            }
        }
        Selection::CustomModel(idx) => {
            if let Some(mut copy) = state.custom_models.get(idx).cloned() {
                copy.model.name = format!("{} Copy", copy.model.name);
                copy.position += Vec3::new(1.0, 0.0, 0.0);
                let name = copy.model.name.clone();
                state.custom_models.push(copy);
                let new_idx = state.custom_models.len() - 1;
                let new_sel = Selection::CustomModel(new_idx);
                set_primary_selection(state, new_sel);
                sel.set_only(new_sel);
                state.status_message = format!("Duplicated model '{name}'");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Model");
            }
        }
        Selection::ItemProp(idx) => {
            if let Some(mut copy) = state.item_props.get(idx).cloned() {
                let id = state.next_item_prop_id.max(1);
                state.next_item_prop_id = id.saturating_add(1);
                copy.id = id;
                copy.name = format!("{} Copy", copy.name);
                copy.position += Vec3::new(1.0, 0.0, 0.0);
                copy.parent_track.clear();
                copy.transform_track = studio_timeline::ObjectTransformTrack::default();
                let name = copy.name.clone();
                state.item_props.push(copy);
                let new_idx = state.item_props.len() - 1;
                let new_sel = Selection::ItemProp(new_idx);
                set_primary_selection(state, new_sel);
                sel.set_only(new_sel);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Duplicated item prop '{name}'");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Item Prop");
            }
        }
        Selection::LiveEntity(id) => {
            if let Some(ent) = state
                .telemetry
                .entities
                .iter()
                .find(|e| e.id == id)
                .cloned()
            {
                let pos = ent.pos + Vec3::new(1.0, 0.0, 0.0);
                let custom_name = ent.custom_name.unwrap_or_default();
                state.pending_commands.push(StudioCommand::SummonEntity {
                    kind: ent.kind.clone(),
                    pos,
                    custom_name,
                });
                state.status_message = format!("Duplicated live entity {}", ent.kind);
                outcome.duplicated = true;
            }
        }
        Selection::WorldBlock(pos) => {
            let dst = pos + glam::IVec3::Y;
            let block_id = state
                .selected_block_id
                .clone()
                .filter(|b| !b.is_empty() && b != "minecraft:air")
                .unwrap_or_else(|| state.active_block_spec().id.clone());
            state.pending_commands.push(StudioCommand::BulkVoxelApply {
                label: format!("Duplicate Block ({}, {}, {})", dst.x, dst.y, dst.z),
                edits: vec![(dst, block_id.clone())],
            });
            let next = Selection::WorldBlock(dst);
            state.selection = next;
            sel.set_only(next);
            state.selected_block_id = Some(block_id);
            state.status_message = format!("Duplicated block to ({}, {}, {})", dst.x, dst.y, dst.z);
            outcome.duplicated = true;
        }
        Selection::AudioClip(id) => {
            if let Some(orig) = state.sequence.audio_clip_by_id(id).cloned() {
                let mut copy = orig;
                copy.id = 0;
                copy.name = format!("{} Copy", copy.name);
                copy.start_time = (copy.start_time + 0.5).min(state.sequence.duration);
                let new_id = state.sequence.add_audio_clip(copy);
                let next = Selection::AudioClip(new_id);
                state.selection = next;
                sel.set_only(next);
                state.status_message = format!("Duplicated audio clip -> #{new_id}");
                outcome.duplicated = true;
                outcome.record_instant("Duplicate Audio Clip");
            }
        }
        Selection::AudioTrack(_)
        | Selection::WorldStage
        | Selection::DirectorCamera
        | Selection::TriggerZone => {}
    }
}

fn delete_selection(
    state: &mut StudioState,
    sel: &mut SelectionSet,
    outcome: &mut OutlinerOutcome,
    target: Selection,
) {
    match target {
        Selection::SceneLight(idx) => {
            if let Some(removed) = state.cinematics.lighting.remove_light(idx) {
                let next = state
                    .cinematics
                    .lighting
                    .selected_light
                    .map(Selection::SceneLight)
                    .unwrap_or(Selection::WorldStage);
                state.selection = next;
                sel.set_only(next);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Deleted light '{}'", removed.name);
                outcome.deleted = true;
                outcome.record_instant("Delete Light");
            }
        }
        Selection::ParticleEmitter(idx) => {
            if let Some(removed) = state.cinematics.lighting.remove_emitter(idx) {
                let next = if !state.cinematics.lighting.emitters.is_empty() {
                    Selection::ParticleEmitter(
                        idx.min(state.cinematics.lighting.emitters.len() - 1),
                    )
                } else {
                    Selection::WorldStage
                };
                state.selection = next;
                sel.set_only(next);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Deleted emitter '{}'", removed.name);
                outcome.deleted = true;
                outcome.record_instant("Delete Emitter");
            }
        }
        Selection::Interaction(idx) => {
            if idx < state.npc_world.interactions.len() {
                let removed = state.npc_world.interactions.remove(idx);
                let next = if !state.npc_world.interactions.is_empty() {
                    Selection::Interaction(idx.min(state.npc_world.interactions.len() - 1))
                } else {
                    Selection::WorldStage
                };
                state.selection = next;
                sel.set_only(next);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Deleted interaction '{}'", removed.label);
                outcome.deleted = true;
                outcome.record_instant("Delete Interaction");
            }
        }
        Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => {
            if actor < state.sequence.actors.len() {
                let removed = state.sequence.actors.remove(actor);
                let next = if !state.sequence.actors.is_empty() {
                    Selection::ActorBone {
                        actor: actor.min(state.sequence.actors.len() - 1),
                        bone: BoneId::Root,
                    }
                } else {
                    Selection::WorldStage
                };
                state.selection = next;
                sel.set_only(next);
                state.status_message = format!("Deleted actor '{}'", removed.name);
                outcome.deleted = true;
                outcome.record_instant("Delete Actor");
            }
        }
        Selection::CustomModel(idx) => {
            if idx < state.custom_models.len() {
                let removed = state.custom_models.remove(idx);
                let next = if !state.custom_models.is_empty() {
                    Selection::CustomModel(idx.min(state.custom_models.len() - 1))
                } else {
                    Selection::WorldStage
                };
                state.selection = next;
                sel.set_only(next);
                state.status_message = format!("Deleted model '{}'", removed.model.name);
                outcome.deleted = true;
                outcome.record_instant("Delete Model");
            }
        }
        Selection::ItemProp(idx) => {
            if idx < state.item_props.len() {
                let removed = state.item_props.remove(idx);
                let next = if !state.item_props.is_empty() {
                    Selection::ItemProp(idx.min(state.item_props.len() - 1))
                } else {
                    Selection::WorldStage
                };
                state.selection = next;
                sel.set_only(next);
                state.sync_extensions_to_sequence();
                state.status_message = format!("Deleted item prop '{}'", removed.name);
                outcome.deleted = true;
                outcome.record_instant("Delete Item Prop");
            }
        }
        Selection::LiveEntity(id) => {
            state.pending_commands.push(StudioCommand::DespawnEntity(id));
            state.selection = Selection::WorldStage;
            sel.set_only(Selection::WorldStage);
            state.status_message = format!("Queued despawn for entity #{id}");
            outcome.deleted = true;
        }
        Selection::WorldBlock(pos) => {
            state.pending_commands.push(StudioCommand::BulkVoxelApply {
                label: format!("Delete Block ({}, {}, {})", pos.x, pos.y, pos.z),
                edits: vec![(pos, "minecraft:air".to_string())],
            });
            state.selected_block_id = None;
            state.selection = Selection::WorldStage;
            sel.set_only(Selection::WorldStage);
            state.status_message = format!("Deleted block at ({}, {}, {})", pos.x, pos.y, pos.z);
            outcome.deleted = true;
        }
        Selection::AudioClip(id) => {
            if let Some(pos) = state.sequence.audio_clips.iter().position(|c| c.id == id) {
                let removed = state.sequence.audio_clips.remove(pos);
                state.selection = Selection::WorldStage;
                sel.set_only(Selection::WorldStage);
                state.status_message = format!("Deleted audio clip '{}'", removed.name);
                outcome.deleted = true;
                outcome.record_instant("Delete Audio Clip");
            }
        }
        Selection::AudioTrack(_)
        | Selection::WorldStage
        | Selection::DirectorCamera
        | Selection::TriggerZone => {}
    }
}
