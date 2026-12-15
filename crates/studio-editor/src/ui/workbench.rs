//! Unified `+` Creation Workbench (Blender 4.2 Matte Graphite + Mine-imator Category Rail).
//!
//! Consolidates every Studio creation surface — Blocks, Characters & Mobs, Schematics,
//! 3D Props, Lights, Particles, Cameras, Audio, Triggers, and Physics — into:
//! - [`draw_workbench_panel`]: permanent dockable `StudioTab::Workbench` panel (`Workspace::Build`).
//! - [`draw_workbench_drawer`]: floating `Shift+A` / T-Shelf `+` slide-out drawer over the viewport.
//! - [`draw_quick_create_menu`]: single deduplicated quick-create menu shared by the Top Menu Bar
//!   (`Scene`), Outliner (`+ Add`), and 3D Viewport right-click context menu.

use super::{
    BuiltinPropKind, PlacedModel, Selection, StudioCommand, StudioState, ViewportCameraBinding,
    audio_browser, block_palette, schematics_panel, theme, viewport_overlays,
};
use crate::entity_library::{ENTITY_LIBRARY, EntityLibraryCategory, search_entity_library};
use crate::gizmo::GizmoMode;
use crate::voxel_edit::VoxelEditTool;
use egui::{
    Align, Align2, Area, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Order,
    Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Vec2,
};
use glam::Vec3;
use std::path::PathBuf;
use studio_cinematics::{LightKind, ParticleKind, SceneLight, kelvin_to_rgb};
use studio_gameplay::{InteractionKind, WorldInteraction};
use studio_rigging::CustomModel;
use studio_timeline::CameraPose;

/// Left vertical matte category rail width (Blender/Mine-imator compact rail).
const RAIL_WIDTH: f32 = 38.0;
/// Left vertical matte rail background (`#232323`).
const RAIL_BG: Color32 = Color32::from_rgb(35, 35, 35);

/// All 10 unified creation categories in the `+` Creation Workbench.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum WorkbenchCategory {
    #[default]
    Blocks,
    Characters,
    Schematics,
    Props,
    Lights,
    Particles,
    Cameras,
    Audio,
    Triggers,
    Physics,
}

impl WorkbenchCategory {
    /// Display order on the left 38px matte category rail.
    pub const ALL: [Self; 10] = [
        Self::Blocks,
        Self::Characters,
        Self::Schematics,
        Self::Props,
        Self::Lights,
        Self::Particles,
        Self::Cameras,
        Self::Audio,
        Self::Triggers,
        Self::Physics,
    ];

    /// Human-readable category title shown in the Workbench header and search badges.
    pub fn label(self) -> &'static str {
        match self {
            Self::Blocks => "Blocks",
            Self::Characters => "Characters",
            Self::Schematics => "Schematics",
            Self::Props => "Props",
            Self::Lights => "Lights",
            Self::Particles => "Particles",
            Self::Cameras => "Cameras",
            Self::Audio => "Audio",
            Self::Triggers => "Triggers",
            Self::Physics => "Physics",
        }
    }

    /// Compact 3-letter glyph label for tooltips and narrow badges.
    pub fn short_glyph(self) -> &'static str {
        match self {
            Self::Blocks => "BLK",
            Self::Characters => "CHR",
            Self::Schematics => "SCH",
            Self::Props => "PRP",
            Self::Lights => "LGT",
            Self::Particles => "PRT",
            Self::Cameras => "CAM",
            Self::Audio => "AUD",
            Self::Triggers => "TRG",
            Self::Physics => "PHY",
        }
    }

    /// Descriptive hover tooltip for each rail button.
    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Blocks => "Blocks — Minecraft 26.3 Block Catalog, BlockStates & Hotbar",
            Self::Characters => {
                "Characters & Mobs — Rigged Actors & MC 26.3 Entities with live 3D preview"
            }
            Self::Schematics => {
                "Schematics & Structures — 3D Prefabs, Turntable, Capture & Disk I/O"
            }
            Self::Props => "3D Props — Built-in Multi-Cube Models & Blockbench (.bbmodel) Import",
            Self::Lights => "Lights — Warm Key, Cyan Rim, Volumetric Spotlight & Soft Fill",
            Self::Particles => "Particles — Magic, Fire, Smoke, Dust, Snow, Hearts & Portal FX",
            Self::Cameras => "Cameras — Director Camera Framing, View Snapshot & Look-At Presets",
            Self::Audio => "Audio — Legal MC Sounds, SFX Overrides & Custom Audio Browser",
            Self::Triggers => "Triggers — Doorway/Corridor/Room Boxes, [F] Talk, [E] Inspect & Pickup",
            Self::Physics => "Physics — Dynamic Rigid-Body Blocks, Ragdoll Dummies & Bouncy Props",
        }
    }

    /// Subtle accent color used for category pills and cards.
    pub fn accent(self) -> Color32 {
        match self {
            Self::Blocks => theme::ACCENT_GREEN,
            Self::Characters => theme::CYAN,
            Self::Schematics => theme::ACCENT_BLUE,
            Self::Props => theme::AMBER,
            Self::Lights => Color32::from_rgb(245, 198, 92),
            Self::Particles => Color32::from_rgb(186, 134, 248),
            Self::Cameras => Color32::from_rgb(122, 178, 242),
            Self::Audio => Color32::from_rgb(106, 206, 168),
            Self::Triggers => Color32::from_rgb(92, 202, 146),
            Self::Physics => Color32::from_rgb(232, 138, 86),
        }
    }
}

/// Persistent UI state for both the docked `StudioTab::Workbench` panel and floating `Shift+A` drawer.
#[derive(Clone, Debug, Default)]
pub struct WorkbenchState {
    pub category: WorkbenchCategory,
    pub search: String,
    pub drawer_open: bool,
    pub drawer_pinned: bool,
    pub drawer_anchor: Option<Vec3>,
}

/// Action, undo-history, and popup signals returned by Workbench & Quick Create UI helpers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiOutcome {
    pub begin_edit: Option<String>,
    pub commit_edit: bool,
    pub focus: Option<Vec3>,
    pub created: bool,
    pub close_menu: bool,
}

impl UiOutcome {
    /// Marks that a scene creation/edit occurred and should record an undo entry.
    pub fn record_created(&mut self, label: impl Into<String>) {
        self.begin_edit = Some(label.into());
        self.commit_edit = true;
        self.created = true;
    }

    /// Marks that a non-mutating or menu-closing action occurred (e.g. opening the drawer).
    pub fn request_close(&mut self) {
        self.close_menu = true;
    }
}

/// Returns the effective world-space spawn anchor (`drawer_anchor` when opened from the viewport,
/// falling back to `state.default_insert_anchor()`).
fn effective_spawn_anchor(state: &StudioState) -> Vec3 {
    state
        .workbench
        .drawer_anchor
        .filter(|p| p.is_finite())
        .unwrap_or_else(|| state.default_insert_anchor())
}

// ============================================================================
// Public Entry Points
// ============================================================================

/// Renders the unified `+` Creation Workbench inside the docked `StudioTab::Workbench` panel.
pub fn draw_workbench_panel(ui: &mut egui::Ui, state: &mut StudioState, outcome: &mut UiOutcome) {
    draw_workbench_contents(ui, state, outcome, false);
}

/// Renders the floating `Shift+A` / T-Shelf `+` slide-out Creation Workbench drawer anchored
/// cleanly alongside `viewport_rect`.
pub fn draw_workbench_drawer(
    ctx: &egui::Context,
    state: &mut StudioState,
    outcome: &mut UiOutcome,
    viewport_rect: Rect,
) {
    let was_open_id = Id::unique("studio_workbench_drawer_was_open");
    let was_open: bool = ctx.data(|d| d.get_temp(was_open_id)).unwrap_or(false);

    if !state.workbench.drawer_open {
        if was_open {
            ctx.data_mut(|d| d.insert_temp(was_open_id, false));
        }
        return;
    }

    let opened_this_frame = !was_open;
    ctx.data_mut(|d| d.insert_temp(was_open_id, true));

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.workbench.drawer_open = false;
        ctx.data_mut(|d| d.insert_temp(was_open_id, false));
        return;
    }

    let screen = ctx.content_rect();
    let base_rect = if viewport_rect.width() >= 120.0 && viewport_rect.height() >= 120.0 {
        viewport_rect
    } else {
        screen
    };

    let drawer_w = (base_rect.width() - 68.0).clamp(310.0, 412.0);
    let drawer_h = (base_rect.height() - 24.0).clamp(300.0, 620.0);
    let pos_x = (base_rect.left() + 50.0).clamp(
        screen.left() + 8.0,
        (screen.right() - drawer_w - 8.0).max(screen.left() + 8.0),
    );
    let pos_y = (base_rect.top() + 12.0).clamp(
        screen.top() + 8.0,
        (screen.bottom() - drawer_h - 8.0).max(screen.top() + 8.0),
    );

    let area_resp = Area::new(Id::unique("studio_workbench_floating_drawer"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(pos_x, pos_y))
        .interactable(true)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme::BG_PANEL)
                .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                .inner_margin(Margin::ZERO)
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 22,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                })
                .show(ui, |ui| {
                    ui.set_width(drawer_w);
                    ui.set_max_width(drawer_w);
                    ui.set_min_height(drawer_h);
                    ui.set_max_height(drawer_h);
                    draw_workbench_contents(ui, state, outcome, true);
                });
        });

    // Auto-close after spawning when unpinned
    if !state.workbench.drawer_pinned && (outcome.created || outcome.close_menu) {
        state.workbench.drawer_open = false;
        ctx.data_mut(|d| d.insert_temp(was_open_id, false));
        return;
    }

    // Dismiss on outside click when unpinned (ignoring opening frame & foreground popups/combos)
    if !opened_this_frame && !state.workbench.drawer_pinned {
        let drawer_rect = area_resp.response.rect;
        let clicked_outside = ctx.input(|i| {
            let pressed = i.pointer.any_pressed();
            let pos = i.pointer.interact_pos();
            pressed
                && pos.is_some_and(|p| {
                    !drawer_rect.contains(p)
                        && ctx
                            .layer_id_at(p)
                            .is_none_or(|layer| layer.order < Order::Foreground)
                })
        });
        if clicked_outside {
            state.workbench.drawer_open = false;
            ctx.data_mut(|d| d.insert_temp(was_open_id, false));
        }
    }
}

/// Renders the single deduplicated Quick Create menu shared by `toolbar.rs` (`Scene`),
/// `outliner.rs` (`+ Add`), and `viewport.rs` (3D Viewport RMB context menu).
///
/// Top 6 essentials + separator + **`Creation Workbench (Shift+A)...`** anchored to `anchor`.
pub fn draw_quick_create_menu(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ui.menu_button("Actor (Steve / Alex / Kai)", |ui| {
        for (label, skin) in [("Steve", "steve"), ("Alex", "alex"), ("Kai", "kai")] {
            if ui.button(label).clicked() {
                state.insert_animated_actor_at(skin, anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created(format!("Add Actor {label}"));
                outcome.request_close();
                ui.close();
            }
        }
    });

    if quick_menu_button(ui, "Warm Point Light (2800K)") {
        state.insert_warm_point_light_at(anchor);
        state.selection_set.set_only(state.selection);
        outcome.record_created("Add Warm Point Light");
        outcome.request_close();
        ui.close();
    }
    if quick_menu_button(ui, "Volumetric Spotlight") {
        state.insert_volumetric_spotlight_at(anchor);
        state.selection_set.set_only(state.selection);
        outcome.record_created("Add Volumetric Spotlight");
        outcome.request_close();
        ui.close();
    }
    if quick_menu_button(ui, "Particle Emitter (Magic)") {
        state.insert_particle_emitter_at(ParticleKind::Magic, anchor);
        state.selection_set.set_only(state.selection);
        outcome.record_created("Add Particle Emitter");
        outcome.request_close();
        ui.close();
    }
    if quick_menu_button(ui, "Doorway Trigger (2×3×1)") {
        insert_box_trigger(state, "Doorway Trigger", Vec3::new(2.0, 3.0, 1.0), anchor);
        state.selection_set.set_only(state.selection);
        outcome.record_created("Add Doorway Trigger");
        outcome.request_close();
        ui.close();
    }
    if quick_menu_button(ui, "[F] NPC Talk") {
        state.insert_npc_talk_interaction_at("Villager NPC", anchor);
        state.selection_set.set_only(state.selection);
        outcome.record_created("Add NPC Talk Interaction");
        outcome.request_close();
        ui.close();
    }

    ui.separator();

    let open_wb_btn = egui::Button::new(
        RichText::new("Creation Workbench (Shift+A)...")
            .strong()
            .size(11.5)
            .color(Color32::WHITE),
    )
    .fill(theme::ACCENT_BLUE)
    .stroke(Stroke::new(1.0, Color32::from_rgb(106, 148, 212)))
    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
    .min_size(Vec2::new(ui.available_width().max(180.0), 22.0));
    if ui
        .add(open_wb_btn)
        .on_hover_text(
            "Open the unified Creation Workbench (Blocks, Characters, Schematics, Props, Lights, Particles, Cameras, Audio, Triggers & Physics)",
        )
        .clicked()
    {
        state.open_workbench(None, Some(anchor));
        outcome.request_close();
        ui.close();
    }
}

fn quick_menu_button(ui: &mut egui::Ui, label: &str) -> bool {
    let btn = egui::Button::new(RichText::new(label).size(11.5).color(theme::TEXT_PRIMARY))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
        .min_size(Vec2::new(ui.available_width().max(160.0), 20.0));
    ui.add(btn).clicked()
}

// ============================================================================
// Core Split-Rail Workbench Renderer
// ============================================================================

fn draw_workbench_contents(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    outcome: &mut UiOutcome,
    is_drawer: bool,
) {
    let avail = ui.available_size();
    let total_w = avail.x.max(220.0);
    let total_h = avail.y.max(220.0);
    let content_w = (total_w - RAIL_WIDTH - 1.0).max(160.0);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        // 1. Left 38px vertical matte rail (#232323) with steel-blue #4772B3 active pill
        ui.allocate_ui_with_layout(
            Vec2::new(RAIL_WIDTH, total_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(RAIL_BG)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(4, 6))
                    .show(ui, |ui| {
                        ui.set_width((RAIL_WIDTH - 8.0).max(26.0));
                        ui.set_max_width((RAIL_WIDTH - 8.0).max(26.0));
                        ui.set_min_height((total_h - 12.0).max(180.0));
                        ui.set_max_height((total_h - 12.0).max(180.0));

                        ScrollArea::vertical()
                            .id_salt(("workbench_cat_rail", is_drawer))
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                let btn_w = (RAIL_WIDTH - 8.0).max(26.0);
                                let btn_h = if total_h < 340.0 { 24.0 } else { 28.0 };
                                for cat in WorkbenchCategory::ALL {
                                    let active = state.workbench.category == cat;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(btn_w, btn_h),
                                        Sense::click(),
                                    );
                                    if ui.is_rect_visible(rect) {
                                        let p = ui.painter();
                                        let (fill, border, icon_col) = if active {
                                            (
                                                theme::ACCENT_BLUE,
                                                Stroke::new(
                                                    1.0,
                                                    Color32::from_rgb(112, 156, 220),
                                                ),
                                                Color32::WHITE,
                                            )
                                        } else if resp.hovered() {
                                            (
                                                theme::BG_HOVER,
                                                Stroke::new(1.0, theme::BORDER_STRONG),
                                                Color32::WHITE,
                                            )
                                        } else {
                                            (
                                                Color32::TRANSPARENT,
                                                Stroke::NONE,
                                                theme::TEXT_SECONDARY,
                                            )
                                        };
                                        p.rect(
                                            rect,
                                            CornerRadius::same(theme::CORNER_RADIUS_U8),
                                            fill,
                                            border,
                                            StrokeKind::Inside,
                                        );
                                        // Crisp 2px active pill bar on the left edge
                                        if active {
                                            let pill = Rect::from_min_max(
                                                Pos2::new(rect.left() + 1.0, rect.top() + 5.0),
                                                Pos2::new(rect.left() + 3.0, rect.bottom() - 5.0),
                                            );
                                            p.rect_filled(
                                                pill,
                                                CornerRadius::same(1),
                                                Color32::WHITE,
                                            );
                                        }
                                        paint_category_icon(p, rect.shrink(6.0), cat, icon_col);
                                    }
                                    if resp.on_hover_text(cat.tooltip()).clicked() {
                                        state.workbench.category = cat;
                                        state.workbench.search.clear();
                                    }
                                }
                            });
                    });
            },
        );

        // 1px vertical hairline separating the 38px rail from the content body
        let (sep_rect, _) = ui.allocate_exact_size(Vec2::new(1.0, total_h), Sense::hover());
        ui.painter()
            .rect_filled(sep_rect, CornerRadius::ZERO, theme::BORDER_SUBTLE);

        // 2. Main content pane (compact header + search + active category body)
        ui.allocate_ui_with_layout(
            Vec2::new(content_w, total_h),
            Layout::top_down(Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(theme::BG_PANEL)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        let inner_w = (content_w - 16.0).max(140.0);
                        ui.set_width(inner_w);
                        ui.set_max_width(inner_w);
                        ui.set_min_height((total_h - 16.0).max(180.0));
                        ui.set_max_height((total_h - 16.0).max(180.0));
                        ui.spacing_mut().item_spacing.y = 6.0;

                        draw_workbench_header(ui, state, outcome, is_drawer);
                        ui.separator();

                        let anchor = effective_spawn_anchor(state);
                        let query = state.workbench.search.trim().to_string();
                        if !query.is_empty() {
                            draw_cross_category_search_results(
                                ui, state, &query, anchor, outcome,
                            );
                        } else {
                            draw_category_body(ui, state, anchor, outcome);
                        }
                    });
            },
        );
    });
}

fn draw_workbench_header(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    outcome: &mut UiOutcome,
    is_drawer: bool,
) {
    let cat = state.workbench.category;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
        paint_category_icon(ui.painter(), icon_r, cat, cat.accent());
        ui.label(
            RichText::new(cat.label())
                .strong()
                .size(12.5)
                .color(theme::TEXT_PRIMARY),
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if is_drawer {
                if theme::icon_button(
                    ui,
                    19.0,
                    false,
                    true,
                    "Close Creation Workbench (Esc)",
                    theme::paint_close_x,
                )
                .clicked()
                {
                    state.workbench.drawer_open = false;
                    outcome.request_close();
                }

                let pinned = state.workbench.drawer_pinned;
                let pin_btn = egui::Button::new(
                    RichText::new(if pinned { "Pinned" } else { "Pin" })
                        .size(10.0)
                        .color(if pinned {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        }),
                )
                .fill(if pinned {
                    theme::ACCENT_BLUE
                } else {
                    theme::BG_SURFACE
                })
                .stroke(Stroke::new(
                    1.0,
                    if pinned {
                        Color32::from_rgb(106, 148, 212)
                    } else {
                        theme::BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                if ui
                    .add(pin_btn)
                    .on_hover_text("Keep the Creation Workbench drawer open after placing items")
                    .clicked()
                {
                    state.workbench.drawer_pinned = !state.workbench.drawer_pinned;
                }
            } else {
                theme::status_pill(ui, cat.short_glyph(), theme::PillTone::Neutral);
            }
        });
    });

    if is_drawer && let Some(anchor) = state.workbench.drawer_anchor {
        ui.small(
            RichText::new(format!(
                "Spawn anchor: ({:.1}, {:.1}, {:.1})",
                anchor.x, anchor.y, anchor.z
            ))
            .monospace()
            .color(theme::TEXT_MUTED),
        );
    }

    // Cross-category instant search bar
    theme::search_filter_bar(
        ui,
        &mut state.workbench.search,
        "Search all categories (blocks, mobs, lights, triggers...)",
    );
}

// ============================================================================
// Active Category Views
// ============================================================================

fn draw_category_body(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    match state.workbench.category {
        WorkbenchCategory::Blocks => {
            block_palette::draw_block_palette(state, ui);
        }
        WorkbenchCategory::Characters => {
            if crate::entity_library::draw_characters_in_workbench(state, ui, anchor) {
                state.selection_set.set_only(state.selection);
                outcome.record_created("Spawn Character / Entity");
            }
        }
        WorkbenchCategory::Schematics => {
            schematics_panel::draw_schematics_panel(state, ui);
        }
        WorkbenchCategory::Props => {
            draw_props_category(ui, state, anchor, outcome);
        }
        WorkbenchCategory::Lights => {
            draw_lights_category(ui, state, anchor, outcome);
        }
        WorkbenchCategory::Particles => {
            draw_particles_category(ui, state, anchor, outcome);
        }
        WorkbenchCategory::Cameras => {
            draw_cameras_category(ui, state, anchor, outcome);
        }
        WorkbenchCategory::Audio => {
            audio_browser::draw_audio_browser(state, ui);
        }
        WorkbenchCategory::Triggers => {
            draw_triggers_category(ui, state, anchor, outcome);
        }
        WorkbenchCategory::Physics => {
            draw_physics_category(ui, state, anchor, outcome);
        }
    }
}

fn draw_props_category(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ScrollArea::vertical()
        .id_salt("workbench_props_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;

            // + Import .bbmodel trigger bar
            theme::card_frame().show(ui, |ui| {
                ui.set_width((ui.available_width() - 2.0).max(120.0));
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Blockbench .bbmodel")
                            .strong()
                            .size(11.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::styled_button(ui, "+ Import .bbmodel", theme::ButtonRole::Primary)
                            .on_hover_text(
                                "Load a Blockbench .bbmodel file from the path below (or focus Inspector I/O)",
                            )
                            .clicked()
                        {
                            import_bbmodel_from_input(state, anchor, outcome);
                        }
                    });
                });
                ui.add(
                    egui::TextEdit::singleline(&mut state.bbmodel_path_input)
                        .hint_text("Path to custom .bbmodel file...")
                        .desired_width(ui.available_width().max(100.0))
                        .font(FontId::monospace(10.5)),
                );
            });

            // Built-in multi-cube 3D props
            ui.label(
                RichText::new("Built-in 3D Props")
                    .strong()
                    .size(11.0)
                    .color(theme::TEXT_SECONDARY),
            );
            for kind in BuiltinPropKind::ALL {
                let (desc, swatch) = builtin_prop_meta(kind);
                if draw_spawn_card(ui, kind.label(), desc, swatch, "Spawn") {
                    state.insert_builtin_prop_at(kind, anchor);
                    state.selection_set.set_only(state.selection);
                    outcome.record_created(format!("Add Prop {}", kind.label()));
                }
            }

            // Project custom models
            if !state.custom_models.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Project Custom Models ({})", state.custom_models.len()))
                        .strong()
                        .size(11.0)
                        .color(theme::TEXT_SECONDARY),
                );
                let models_meta: Vec<(usize, String, usize, bool)> = state
                    .custom_models
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        (
                            i,
                            p.model.name.clone(),
                            p.model.cubes.len(),
                            p.model.embedded_texture.is_some(),
                        )
                    })
                    .collect();
                for (idx, name, cubes, has_tex) in models_meta {
                    let sub = if has_tex {
                        format!("{cubes} cubes · textured .bbmodel")
                    } else {
                        format!("{cubes} cubes · custom model")
                    };
                    if draw_spawn_card(ui, &name, &sub, theme::AMBER, "Clone") {
                        let _ = state.spawn_custom_model_clone_at(idx, anchor);
                        state.selection_set.set_only(state.selection);
                        outcome.record_created(format!("Clone Model {name}"));
                    }
                }
            }
        });
}

fn draw_lights_category(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ScrollArea::vertical()
        .id_salt("workbench_lights_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.small(
                RichText::new("1-click dynamic scene lighting (selects & enables Move gizmo)")
                    .color(theme::TEXT_MUTED),
            );

            if draw_spawn_card(
                ui,
                "Warm Key Point",
                "2800K warm lantern glow · r=14m · key illumination",
                Color32::from_rgb(252, 186, 86),
                "Add",
            ) {
                state.insert_warm_point_light_at(anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Warm Key Point Light");
            }

            if draw_spawn_card(
                ui,
                "Cyan Rim Point",
                "Neon cyan accent rim light · r=16m · dramatic edge separation",
                Color32::from_rgb(56, 224, 242),
                "Add",
            ) {
                state.insert_neon_cyan_point_light_at(anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Cyan Rim Point Light");
            }

            if draw_spawn_card(
                ui,
                "Volumetric Spotlight",
                "5400K Cinema 4D god-ray cone aimed at anchor · r=20m",
                Color32::from_rgb(240, 228, 192),
                "Add",
            ) {
                state.insert_volumetric_spotlight_at(anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Volumetric Spotlight");
            }

            if draw_spawn_card(
                ui,
                "Soft Fill Light",
                "5600K softbox area fill light · gentle shadow lift · r=18m",
                Color32::from_rgb(196, 218, 246),
                "Add",
            ) {
                insert_soft_fill_light(state, anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Soft Fill Light");
            }
        });
}

#[derive(Clone, Copy)]
struct ParticlePreset {
    title: &'static str,
    subtitle: &'static str,
    swatch: Color32,
    kind: ParticleKind,
    custom_name: Option<&'static str>,
    custom_rgb: Option<[f32; 3]>,
    rate: Option<f32>,
    spread: Option<f32>,
}

const PARTICLE_PRESETS: [ParticlePreset; 7] = [
    ParticlePreset {
        title: "Magic",
        subtitle: "Arcane floating violet sparks & enchant wisps",
        swatch: Color32::from_rgb(154, 96, 248),
        kind: ParticleKind::Magic,
        custom_name: None,
        custom_rgb: None,
        rate: None,
        spread: None,
    },
    ParticlePreset {
        title: "Fire",
        subtitle: "Warm rising flames for torches, hearths & campfires",
        swatch: Color32::from_rgb(248, 134, 42),
        kind: ParticleKind::Fire,
        custom_name: None,
        custom_rgb: None,
        rate: None,
        spread: None,
    },
    ParticlePreset {
        title: "Smoke",
        subtitle: "Soft billowing chimney & atmospheric haze plume",
        swatch: Color32::from_rgb(142, 148, 158),
        kind: ParticleKind::Smoke,
        custom_name: None,
        custom_rgb: None,
        rate: None,
        spread: None,
    },
    ParticlePreset {
        title: "Dust",
        subtitle: "Floating sunbeam motes for interiors & ruins",
        swatch: Color32::from_rgb(214, 198, 162),
        kind: ParticleKind::Dust,
        custom_name: None,
        custom_rgb: None,
        rate: None,
        spread: None,
    },
    ParticlePreset {
        title: "Snow",
        subtitle: "Gentle drifting winter snowfall volume",
        swatch: Color32::from_rgb(224, 238, 252),
        kind: ParticleKind::Snow,
        custom_name: None,
        custom_rgb: None,
        rate: None,
        spread: None,
    },
    ParticlePreset {
        title: "Hearts",
        subtitle: "Warm rose-pink celebration & friendship motes",
        swatch: Color32::from_rgb(244, 88, 138),
        kind: ParticleKind::Magic,
        custom_name: Some("Hearts"),
        custom_rgb: Some([1.0, 0.34, 0.56]),
        rate: Some(14.0),
        spread: Some(0.85),
    },
    ParticlePreset {
        title: "Portal",
        subtitle: "Dense swirling Nether-violet vortex particles",
        swatch: Color32::from_rgb(174, 58, 250),
        kind: ParticleKind::Magic,
        custom_name: Some("Portal"),
        custom_rgb: Some([0.68, 0.22, 1.0]),
        rate: Some(28.0),
        spread: Some(1.45),
    },
];

fn spawn_particle_preset(state: &mut StudioState, preset: ParticlePreset, anchor: Vec3) {
    let idx = state.insert_particle_emitter_at(preset.kind, anchor);
    if let Some(emitter) = state.cinematics.lighting.emitters.get_mut(idx) {
        if let Some(prefix) = preset.custom_name {
            emitter.name = format!("{prefix} {}", emitter.id);
        }
        if let Some(rgb) = preset.custom_rgb {
            emitter.color_rgb = rgb;
        }
        if let Some(rate) = preset.rate {
            emitter.rate = rate;
        }
        if let Some(spread) = preset.spread {
            emitter.spread = spread;
        }
        state.status_message = format!(
            "Inserted {} Emitter @ ({:.1}, {:.1}, {:.1})",
            preset.title, emitter.position.x, emitter.position.y, emitter.position.z
        );
    }
    state.sync_extensions_to_sequence();
}

fn draw_particles_category(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ScrollArea::vertical()
        .id_salt("workbench_particles_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.small(
                RichText::new("3D additive particle emitters (editable in Inspector)")
                    .color(theme::TEXT_MUTED),
            );
            for preset in PARTICLE_PRESETS {
                if draw_spawn_card(ui, preset.title, preset.subtitle, preset.swatch, "Add") {
                    spawn_particle_preset(state, preset, anchor);
                    state.selection_set.set_only(state.selection);
                    outcome.record_created(format!("Add {} Particle Emitter", preset.title));
                }
            }
        });
}

fn draw_cameras_category(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ScrollArea::vertical()
        .id_salt("workbench_cameras_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.small(
                RichText::new("Director Timeline camera framing & shot setup")
                    .color(theme::TEXT_MUTED),
            );

            if draw_spawn_card(
                ui,
                "Select / Frame Director Camera",
                "Select the Director Camera and frame its current keyframed pose",
                WorkbenchCategory::Cameras.accent(),
                "Frame",
            ) {
                let pose = state.sequence.camera.sample(state.sequence.current_time);
                state.selection = Selection::DirectorCamera;
                state.selection_set.set_only(Selection::DirectorCamera);
                state.voxel.enabled = false;
                state.active_camera_mut().target = pose.position;
                state.status_message = format!(
                    "Selected & framed Director Camera @ ({:.1}, {:.1}, {:.1})",
                    pose.position.x, pose.position.y, pose.position.z
                );
                outcome.focus = Some(pose.position);
                outcome.request_close();
            }

            if draw_spawn_card(
                ui,
                "Reset Camera to View",
                "Keyframe Director Camera to match your active 3D Editor viewport angle",
                Color32::from_rgb(96, 198, 224),
                "Snap",
            ) {
                let t = state.sequence.current_time;
                let eye = state.active_camera().eye_position();
                let target = state.active_camera().target;
                let fov = state.active_camera().fov_degrees;
                let interp = state.active_interpolation;
                state.sequence.camera.set_key(
                    t,
                    CameraPose {
                        position: eye,
                        target,
                        fov_degrees: fov,
                        roll_degrees: 0.0,
                    },
                    interp,
                );
                state.selection = Selection::DirectorCamera;
                state.selection_set.set_only(Selection::DirectorCamera);
                state.status_message = format!("Keyed Director Camera to current view @ {t:.2}s");
                outcome.record_created("Reset Director Camera to View");
            }

            if draw_spawn_card(
                ui,
                "Add Look-At Camera Preset",
                "Drop a 3/4 establishing Director Camera aimed straight at the spawn anchor",
                theme::ACCENT_BLUE,
                "Key",
            ) {
                state.set_director_camera_at(anchor);
                state.selection = Selection::DirectorCamera;
                state.selection_set.set_only(Selection::DirectorCamera);
                outcome.record_created("Add Look-At Camera Preset");
            }

            ui.separator();
            let dir_active = state.use_director_camera();
            if theme::styled_button(
                ui,
                if dir_active {
                    "Switch Viewport -> 3D Editor Cam"
                } else {
                    "Preview Through Director Camera"
                },
                theme::ButtonRole::Secondary,
            )
            .clicked()
            {
                state.set_active_camera_binding(if dir_active {
                    ViewportCameraBinding::EditorPerspective
                } else {
                    ViewportCameraBinding::DirectorTimeline
                });
            }
        });
}

fn draw_triggers_category(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ScrollArea::vertical()
        .id_salt("workbench_triggers_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.small(
                RichText::new("Interactive gameplay volumes, dialogue & pickup points")
                    .color(theme::TEXT_MUTED),
            );

            if draw_spawn_card(
                ui,
                "Doorway Box (2×3×1)",
                "Walk-in box volume sized for portals, gates & room thresholds",
                Color32::from_rgb(76, 166, 236),
                "Add",
            ) {
                insert_box_trigger(state, "Doorway Box", Vec3::new(2.0, 3.0, 1.0), anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Doorway Trigger Box");
            }

            if draw_spawn_card(
                ui,
                "Corridor Zone (4×3×2)",
                "Mid-sized hallway trigger for cutscenes, SFX & ambushes",
                Color32::from_rgb(84, 188, 224),
                "Add",
            ) {
                insert_box_trigger(state, "Corridor Zone", Vec3::new(4.0, 3.0, 2.0), anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Corridor Trigger Zone");
            }

            if draw_spawn_card(
                ui,
                "Room Zone (6×4×6)",
                "Large room volume for atmosphere, PostFX & arena events",
                Color32::from_rgb(98, 152, 240),
                "Add",
            ) {
                insert_box_trigger(state, "Room Zone", Vec3::new(6.0, 4.0, 6.0), anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Room Trigger Zone");
            }

            if draw_spawn_card(
                ui,
                "[F] NPC Talk",
                "Dialogue prompt trigger wired to NPC conversations & choices",
                theme::ACCENT_GREEN,
                "Add",
            ) {
                state.insert_npc_talk_interaction_at("Villager NPC", anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add [F] NPC Talk Trigger");
            }

            if draw_spawn_card(
                ui,
                "[E] Inspect Point",
                "Interactive examine marker for notes, clues, levers & signs",
                theme::AMBER,
                "Add",
            ) {
                state.insert_inspect_marker_at(anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add [E] Inspect Point");
            }

            if draw_spawn_card(
                ui,
                "Pickup Item",
                "Collectible [E] item pickup granting an emerald or quest item",
                Color32::from_rgb(84, 214, 138),
                "Add",
            ) {
                insert_pickup_item_trigger(state, anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Pickup Item Trigger");
            }
        });
}

fn draw_physics_category(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    ScrollArea::vertical()
        .id_salt("workbench_physics_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.small(
                RichText::new("Real-time rigid-body blocks & articulated ragdoll simulation")
                    .color(theme::TEXT_MUTED),
            );

            if draw_spawn_card(
                ui,
                "Physics Block",
                "Drop a dynamic rigid-body crate with gravity, friction & tumble",
                Color32::from_rgb(208, 152, 92),
                "Drop",
            ) {
                state.physics_world.config.enabled = true;
                let drop_pos = anchor + Vec3::new(0.0, 2.2, 0.0);
                state
                    .pending_commands
                    .push(StudioCommand::SpawnPhysicsBlock { pos: drop_pos });
                state.status_message = format!(
                    "Spawned Physics Block @ ({:.1}, {:.1}, {:.1})",
                    drop_pos.x, drop_pos.y, drop_pos.z
                );
                outcome.created = true;
            }

            if draw_spawn_card(
                ui,
                "Ragdoll Dummy",
                "Drop an articulated 6-limb Minecraft character ragdoll",
                Color32::from_rgb(112, 188, 224),
                "Drop",
            ) {
                state.physics_world.config.enabled = true;
                let drop_pos = anchor + Vec3::new(0.0, 2.6, 0.0);
                state
                    .pending_commands
                    .push(StudioCommand::DropRagdoll { pos: drop_pos });
                state.status_message = format!(
                    "Dropped Ragdoll Dummy @ ({:.1}, {:.1}, {:.1})",
                    drop_pos.x, drop_pos.y, drop_pos.z
                );
                outcome.created = true;
            }

            if draw_spawn_card(
                ui,
                "Bouncy Prop",
                "High-restitution slime physics block that rebounds across the stage",
                Color32::from_rgb(104, 212, 86),
                "Drop",
            ) {
                spawn_bouncy_prop(state, anchor);
                outcome.created = true;
            }

            ui.separator();
            ui.horizontal(|ui| {
                ui.checkbox(&mut state.physics_world.config.enabled, "Simulation Enabled");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.small(
                        RichText::new(format!("{} bodies", state.physics_world.body_count()))
                            .monospace()
                            .color(theme::TEXT_MUTED),
                    );
                });
            });
        });
}

// ============================================================================
// Cross-Category Instant Search
// ============================================================================

enum SearchHitAction {
    PickBlock(String),
    SpawnEntityIndex(usize),
    SelectSchematic(usize),
    SpawnProp(BuiltinPropKind),
    SpawnLight(u8),
    SpawnParticle(usize),
    CameraAction(u8),
    TriggerAction(u8),
    PhysicsAction(u8),
    OpenCategory(WorkbenchCategory),
}

struct SearchHit {
    category: WorkbenchCategory,
    title: String,
    subtitle: String,
    action: SearchHitAction,
}

fn draw_cross_category_search_results(
    ui: &mut egui::Ui,
    state: &mut StudioState,
    query: &str,
    anchor: Vec3,
    outcome: &mut UiOutcome,
) {
    let q = query.to_ascii_lowercase();
    let mut hits: Vec<SearchHit> = Vec::new();

    // 1. Lights
    for (idx, (title, sub, kw)) in [
        ("Warm Key Point", "2800K warm lantern light", "light warm key point lantern"),
        ("Cyan Rim Point", "Neon cyan rim point light", "light cyan rim neon point"),
        ("Volumetric Spotlight", "Cinema 4D cone spotlight", "light spot spotlight cone volumetric"),
        ("Soft Fill Light", "5600K softbox area fill light", "light fill soft area softbox"),
    ]
    .into_iter()
    .enumerate()
    {
        if matches_tokens(&q, title, kw) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Lights,
                title: title.to_string(),
                subtitle: sub.to_string(),
                action: SearchHitAction::SpawnLight(idx as u8),
            });
        }
    }

    // 2. Particles
    for (idx, preset) in PARTICLE_PRESETS.iter().enumerate() {
        if matches_tokens(&q, preset.title, &format!("particle emitter fx {}", preset.subtitle)) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Particles,
                title: format!("{} Emitter", preset.title),
                subtitle: preset.subtitle.to_string(),
                action: SearchHitAction::SpawnParticle(idx),
            });
        }
    }

    // 3. Triggers
    for (idx, (title, sub, kw)) in [
        ("Doorway Box (2×3×1)", "Walk-in box trigger", "trigger zone doorway box portal"),
        ("Corridor Zone (4×3×2)", "Walk-in hallway trigger", "trigger zone corridor hallway box"),
        ("Room Zone (6×4×6)", "Walk-in room volume", "trigger zone room arena box"),
        ("[F] NPC Talk", "Dialogue interaction trigger", "trigger npc talk dialogue interact f"),
        ("[E] Inspect Point", "Examine marker trigger", "trigger inspect examine marker e"),
        ("Pickup Item", "Collectible item pickup trigger", "trigger pickup item collectible"),
    ]
    .into_iter()
    .enumerate()
    {
        if matches_tokens(&q, title, kw) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Triggers,
                title: title.to_string(),
                subtitle: sub.to_string(),
                action: SearchHitAction::TriggerAction(idx as u8),
            });
        }
    }

    // 4. Physics
    for (idx, (title, sub, kw)) in [
        ("Physics Block", "Dynamic rigid-body block", "physics block crate rigidbody drop"),
        ("Ragdoll Dummy", "6-limb articulated ragdoll", "physics ragdoll dummy character drop"),
        ("Bouncy Prop", "High-bounce slime prop", "physics bouncy slime prop ball jump"),
    ]
    .into_iter()
    .enumerate()
    {
        if matches_tokens(&q, title, kw) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Physics,
                title: title.to_string(),
                subtitle: sub.to_string(),
                action: SearchHitAction::PhysicsAction(idx as u8),
            });
        }
    }

    // 5. Cameras
    for (idx, (title, sub, kw)) in [
        ("Select / Frame Director Camera", "Focus director camera", "camera director frame select"),
        ("Reset Camera to View", "Match current 3D view", "camera reset view snap keyframe"),
        ("Add Look-At Camera Preset", "Aim director cam at anchor", "camera look at preset shot"),
    ]
    .into_iter()
    .enumerate()
    {
        if matches_tokens(&q, title, kw) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Cameras,
                title: title.to_string(),
                subtitle: sub.to_string(),
                action: SearchHitAction::CameraAction(idx as u8),
            });
        }
    }

    // 6. Props
    for kind in BuiltinPropKind::ALL {
        let (desc, _) = builtin_prop_meta(kind);
        if matches_tokens(&q, kind.label(), &format!("prop 3d model bbmodel {desc}")) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Props,
                title: kind.label().to_string(),
                subtitle: desc.to_string(),
                action: SearchHitAction::SpawnProp(kind),
            });
        }
    }

    // 7. Schematics
    for (idx, schem) in state.schematics.items.iter().enumerate() {
        if matches_tokens(&q, &schem.name, &format!("schematic structure prefab {}", schem.id)) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Schematics,
                title: schem.name.clone(),
                subtitle: format!(
                    "{}×{}×{} · {} blocks (activate Paste)",
                    schem.size[0],
                    schem.size[1],
                    schem.size[2],
                    schem.block_count()
                ),
                action: SearchHitAction::SelectSchematic(idx),
            });
        }
    }

    // 8. Characters & Mobs (cap at 18 so search stays snappy)
    for entry in search_entity_library(query, EntityLibraryCategory::All)
        .into_iter()
        .filter(|e| e.category != EntityLibraryCategory::Models3D)
        .take(18)
    {
        if let Some(idx) = ENTITY_LIBRARY.iter().position(|e| e.id == entry.id) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Characters,
                title: entry.display_name.to_string(),
                subtitle: format!("{} · {}", entry.category.pill_label(), entry.id),
                action: SearchHitAction::SpawnEntityIndex(idx),
            });
        }
    }

    // 9. Blocks (cap at 18)
    let mut block_hits = 0usize;
    for entry in &state.block_catalog.entries {
        if block_hits >= 18 {
            break;
        }
        if matches_tokens(&q, &entry.display_name, &format!("block {}", entry.id)) {
            hits.push(SearchHit {
                category: WorkbenchCategory::Blocks,
                title: entry.display_name.clone(),
                subtitle: entry.id.clone(),
                action: SearchHitAction::PickBlock(entry.id.clone()),
            });
            block_hits += 1;
        }
    }

    // 10. Audio quick jump
    if matches_tokens(&q, "Audio & MC Sounds", "audio sound sfx music voice wav ogg mp3") {
        hits.push(SearchHit {
            category: WorkbenchCategory::Audio,
            title: "Open Audio & MC Sounds".to_string(),
            subtitle: "Browse legal Minecraft sounds, SFX overrides & custom clips".to_string(),
            action: SearchHitAction::OpenCategory(WorkbenchCategory::Audio),
        });
    }

    ui.horizontal(|ui| {
        ui.small(
            RichText::new(format!("{} quick-spawn match(es) across all categories", hits.len()))
                .color(theme::TEXT_MUTED),
        );
    });

    if hits.is_empty() {
        if theme::empty_state_card(
            ui,
            "No Matching Assets",
            "Try searching 'stone', 'steve', 'warden', 'archway', 'spot', 'fire', 'doorway', or 'ragdoll'.",
            Some("Clear Search"),
        ) {
            state.workbench.search.clear();
        }
        return;
    }

    let mut chosen: Option<SearchHitAction> = None;
    ScrollArea::vertical()
        .id_salt("workbench_cross_search_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for hit in hits {
                let row_w = ui.available_width().max(130.0);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 34.0), Sense::click());
                if ui.is_rect_visible(rect) {
                    let p = ui.painter();
                    let hovered = resp.hovered();
                    p.rect(
                        rect,
                        CornerRadius::same(theme::CORNER_RADIUS_U8),
                        if hovered {
                            theme::BG_HOVER
                        } else {
                            theme::BG_SURFACE
                        },
                        Stroke::new(
                            1.0,
                            if hovered {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ),
                        StrokeKind::Inside,
                    );

                    // Left icon / block swatch
                    let icon_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 6.0, rect.center().y - 9.0),
                        Vec2::splat(18.0),
                    );
                    if let SearchHitAction::PickBlock(ref block_id) = hit.action {
                        viewport_overlays::draw_block_icon(p, icon_rect, block_id, &state.block_icons);
                    } else {
                        paint_category_icon(p, icon_rect.shrink(1.0), hit.category, hit.category.accent());
                    }

                    // Right category badge
                    let badge_w = 34.0;
                    let badge_rect = Rect::from_min_size(
                        Pos2::new(rect.right() - badge_w - 6.0, rect.center().y - 8.0),
                        Vec2::new(badge_w, 16.0),
                    );
                    p.rect(
                        badge_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        Color32::from_rgb(36, 36, 36),
                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );
                    p.text(
                        badge_rect.center(),
                        Align2::CENTER_CENTER,
                        hit.category.short_glyph(),
                        FontId::monospace(8.5),
                        hit.category.accent(),
                    );

                    let text_left = icon_rect.right() + 7.0;
                    let text_right = (badge_rect.left() - 6.0).max(text_left + 20.0);
                    let clip = Rect::from_min_max(
                        Pos2::new(text_left, rect.top() + 2.0),
                        Pos2::new(text_right, rect.bottom() - 2.0),
                    );
                    let cp = p.with_clip_rect(clip);
                    cp.text(
                        Pos2::new(text_left, rect.top() + 11.0),
                        Align2::LEFT_CENTER,
                        &hit.title,
                        FontId::proportional(11.5),
                        if hovered {
                            Color32::WHITE
                        } else {
                            theme::TEXT_PRIMARY
                        },
                    );
                    cp.text(
                        Pos2::new(text_left, rect.bottom() - 8.5),
                        Align2::LEFT_CENTER,
                        &hit.subtitle,
                        FontId::proportional(9.5),
                        theme::TEXT_MUTED,
                    );
                }
                if resp.clicked() {
                    chosen = Some(hit.action);
                }
            }
        });

    if let Some(act) = chosen {
        match act {
            SearchHitAction::PickBlock(block_id) => {
                let spec = studio_world::BlockStateSpec::new(&block_id);
                state.set_active_block_spec(spec);
                state.voxel.enabled = true;
                state.voxel.tool = VoxelEditTool::Place;
                state.status_message = format!("Active Block: {block_id}");
                outcome.created = true;
            }
            SearchHitAction::SpawnEntityIndex(idx) => {
                if let Some(entry) = ENTITY_LIBRARY.get(idx) {
                    state.spawn_from_entity_library(entry, anchor);
                    state.selection_set.set_only(state.selection);
                    outcome.record_created(format!("Spawn {}", entry.display_name));
                }
            }
            SearchHitAction::SelectSchematic(idx) => {
                if idx < state.schematics.items.len() {
                    state.schematics.selected = Some(idx);
                    state.voxel.enabled = true;
                    state.voxel.tool = VoxelEditTool::SchematicPaste;
                    let name = state.schematics.items[idx].name.clone();
                    state.status_message = format!("Paste in 3D: '{name}' — click viewport to stamp");
                    outcome.created = true;
                }
            }
            SearchHitAction::SpawnProp(kind) => {
                state.insert_builtin_prop_at(kind, anchor);
                state.selection_set.set_only(state.selection);
                outcome.record_created(format!("Add Prop {}", kind.label()));
            }
            SearchHitAction::SpawnLight(idx) => {
                match idx {
                    0 => {
                        state.insert_warm_point_light_at(anchor);
                    }
                    1 => {
                        state.insert_neon_cyan_point_light_at(anchor);
                    }
                    2 => {
                        state.insert_volumetric_spotlight_at(anchor);
                    }
                    _ => {
                        insert_soft_fill_light(state, anchor);
                    }
                }
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Light");
            }
            SearchHitAction::SpawnParticle(idx) => {
                if let Some(&preset) = PARTICLE_PRESETS.get(idx) {
                    spawn_particle_preset(state, preset, anchor);
                    state.selection_set.set_only(state.selection);
                    outcome.record_created(format!("Add {} Emitter", preset.title));
                }
            }
            SearchHitAction::CameraAction(idx) => match idx {
                0 => {
                    let pose = state.sequence.camera.sample(state.sequence.current_time);
                    state.selection = Selection::DirectorCamera;
                    state.selection_set.set_only(Selection::DirectorCamera);
                    state.active_camera_mut().target = pose.position;
                    outcome.focus = Some(pose.position);
                    outcome.request_close();
                }
                1 => {
                    let t = state.sequence.current_time;
                    let eye = state.active_camera().eye_position();
                    let target = state.active_camera().target;
                    let fov = state.active_camera().fov_degrees;
                    let interp = state.active_interpolation;
                    state.sequence.camera.set_key(
                        t,
                        CameraPose {
                            position: eye,
                            target,
                            fov_degrees: fov,
                            roll_degrees: 0.0,
                        },
                        interp,
                    );
                    state.selection = Selection::DirectorCamera;
                    state.selection_set.set_only(Selection::DirectorCamera);
                    outcome.record_created("Reset Director Camera to View");
                }
                _ => {
                    state.set_director_camera_at(anchor);
                    state.selection = Selection::DirectorCamera;
                    state.selection_set.set_only(Selection::DirectorCamera);
                    outcome.record_created("Add Look-At Camera Preset");
                }
            },
            SearchHitAction::TriggerAction(idx) => {
                match idx {
                    0 => insert_box_trigger(state, "Doorway Box", Vec3::new(2.0, 3.0, 1.0), anchor),
                    1 => insert_box_trigger(state, "Corridor Zone", Vec3::new(4.0, 3.0, 2.0), anchor),
                    2 => insert_box_trigger(state, "Room Zone", Vec3::new(6.0, 4.0, 6.0), anchor),
                    3 => {
                        state.insert_npc_talk_interaction_at("Villager NPC", anchor);
                    }
                    4 => {
                        state.insert_inspect_marker_at(anchor);
                    }
                    _ => insert_pickup_item_trigger(state, anchor),
                }
                state.selection_set.set_only(state.selection);
                outcome.record_created("Add Trigger");
            }
            SearchHitAction::PhysicsAction(idx) => {
                match idx {
                    0 => {
                        state.physics_world.config.enabled = true;
                        state
                            .pending_commands
                            .push(StudioCommand::SpawnPhysicsBlock {
                                pos: anchor + Vec3::new(0.0, 2.2, 0.0),
                            });
                    }
                    1 => {
                        state.physics_world.config.enabled = true;
                        state.pending_commands.push(StudioCommand::DropRagdoll {
                            pos: anchor + Vec3::new(0.0, 2.6, 0.0),
                        });
                    }
                    _ => spawn_bouncy_prop(state, anchor),
                }
                outcome.created = true;
            }
            SearchHitAction::OpenCategory(cat) => {
                state.workbench.category = cat;
                state.workbench.search.clear();
            }
        }
    }
}

fn matches_tokens(query_lower: &str, title: &str, keywords: &str) -> bool {
    let hay_title = title.to_ascii_lowercase();
    let hay_kw = keywords.to_ascii_lowercase();
    query_lower
        .split_whitespace()
        .all(|tok| hay_title.contains(tok) || hay_kw.contains(tok))
}

// ============================================================================
// Spawn Helpers & Shared Card Widget
// ============================================================================

fn draw_spawn_card(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    swatch: Color32,
    action_label: &str,
) -> bool {
    let row_w = ui.available_width().max(130.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 42.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hovered = resp.hovered();
        p.rect(
            rect,
            CornerRadius::same(theme::CORNER_RADIUS_U8),
            if hovered {
                theme::BG_HOVER
            } else {
                theme::BG_SURFACE
            },
            Stroke::new(
                1.0,
                if hovered {
                    theme::ACCENT_BLUE
                } else {
                    theme::BORDER_SUBTLE
                },
            ),
            StrokeKind::Inside,
        );

        // Left matte swatch bar
        let bar = Rect::from_min_max(
            Pos2::new(rect.left() + 6.0, rect.top() + 8.0),
            Pos2::new(rect.left() + 10.0, rect.bottom() - 8.0),
        );
        p.rect_filled(bar, CornerRadius::same(2), swatch);

        // Right action chip
        let chip_w = 46.0;
        let chip_rect = Rect::from_min_size(
            Pos2::new(rect.right() - chip_w - 7.0, rect.center().y - 10.0),
            Vec2::new(chip_w, 20.0),
        );
        p.rect(
            chip_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            if hovered {
                theme::ACCENT_BLUE
            } else {
                theme::BG_ELEVATED
            },
            Stroke::new(
                1.0,
                if hovered {
                    Color32::from_rgb(112, 156, 220)
                } else {
                    theme::BORDER_SUBTLE
                },
            ),
            StrokeKind::Inside,
        );
        p.text(
            chip_rect.center(),
            Align2::CENTER_CENTER,
            action_label,
            FontId::proportional(10.5),
            if hovered {
                Color32::WHITE
            } else {
                theme::TEXT_SECONDARY
            },
        );

        // Clipped title + subtitle
        let text_left = bar.right() + 8.0;
        let text_right = (chip_rect.left() - 6.0).max(text_left + 20.0);
        let clip = Rect::from_min_max(
            Pos2::new(text_left, rect.top() + 3.0),
            Pos2::new(text_right, rect.bottom() - 3.0),
        );
        let cp = p.with_clip_rect(clip);
        cp.text(
            Pos2::new(text_left, rect.top() + 14.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(11.5),
            if hovered {
                Color32::WHITE
            } else {
                theme::TEXT_PRIMARY
            },
        );
        cp.text(
            Pos2::new(text_left, rect.bottom() - 11.0),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::proportional(9.5),
            theme::TEXT_MUTED,
        );
    }
    resp.clicked()
}

fn builtin_prop_meta(kind: BuiltinPropKind) -> (&'static str, Color32) {
    match kind {
        BuiltinPropKind::GoldenRelic => ("Glowing crystal artifact on stone plinth", Color32::from_rgb(248, 204, 64)),
        BuiltinPropKind::WoodenCrate => ("Braced oak supply crate for staging", Color32::from_rgb(176, 126, 74)),
        BuiltinPropKind::Pedestal => ("Stepped stone display column with gold cap", Color32::from_rgb(168, 174, 186)),
        BuiltinPropKind::SciFiCrate => ("Reinforced alloy container with cyan core", Color32::from_rgb(66, 214, 236)),
        BuiltinPropKind::AmmoBox => ("Tactical munitions case with brass clasp", Color32::from_rgb(132, 166, 78)),
        BuiltinPropKind::Medkit => ("First-aid health pack with red emblem", Color32::from_rgb(236, 74, 78)),
        BuiltinPropKind::HazardBarrier => ("Warning barricade with amber beacon", Color32::from_rgb(245, 190, 48)),
        BuiltinPropKind::SubwaySign => ("Illuminated transit station signpost", Color32::from_rgb(74, 142, 236)),
    }
}

fn import_bbmodel_from_input(state: &mut StudioState, anchor: Vec3, outcome: &mut UiOutcome) {
    let trimmed = state.bbmodel_path_input.trim().to_string();
    let path = PathBuf::from(&trimmed);
    if !trimmed.is_empty() && path.exists() {
        match CustomModel::load_bbmodel(&path) {
            Ok(model) => {
                let name = model.name.clone();
                let has_tex = model.embedded_texture.is_some();
                let idx = state.custom_models.len();
                state.custom_models.push(PlacedModel {
                    model,
                    position: anchor,
                    rotation_deg: Vec3::ZERO,
                    texture_slot: None,
                });
                if has_tex {
                    state
                        .pending_commands
                        .push(StudioCommand::UploadBbModelTexture(idx));
                }
                state.selection = Selection::CustomModel(idx);
                state.selection_set.set_only(state.selection);
                state.voxel.enabled = false;
                state.gizmo_mode = GizmoMode::Translate;
                state.status_message = if has_tex {
                    format!("Imported Blockbench '{name}' with embedded texture")
                } else {
                    format!("Imported Blockbench '{name}'")
                };
                outcome.record_created(format!("Import .bbmodel {name}"));
            }
            Err(err) => {
                state.status_message = format!(".bbmodel import error: {err}");
            }
        }
    } else {
        state.selection = Selection::WorldStage;
        state.status_message =
            "Enter an existing .bbmodel path above (or open Inspector -> Project I/O) to import"
                .to_string();
    }
}

fn insert_soft_fill_light(state: &mut StudioState, anchor: Vec3) -> usize {
    let light_pos = anchor + Vec3::Y * 2.5;
    let id = state.cinematics.lighting.next_id.max(1);
    state.cinematics.lighting.next_id = id.saturating_add(1);
    let light = SceneLight {
        id,
        name: format!("Soft Fill {id}"),
        enabled: true,
        kind: LightKind::default_area(),
        position: light_pos,
        color_rgb: kelvin_to_rgb(5600.0),
        kelvin: 5600.0,
        use_kelvin: true,
        intensity: 1.15,
        range: 18.0,
        volumetric_cone: false,
        volumetric_opacity: 0.18,
    };
    state.cinematics.lighting.lights.push(light);
    let idx = state.cinematics.lighting.lights.len() - 1;
    state.cinematics.lighting.selected_light = Some(idx);
    state.engine_overrides.cinematics_fx = true;
    state.selection = Selection::SceneLight(idx);
    state.voxel.enabled = false;
    state.gizmo_mode = GizmoMode::Translate;
    state.sync_extensions_to_sequence();
    state.status_message = format!(
        "Inserted Soft Fill Light (5600K) @ ({:.1}, {:.1}, {:.1})",
        light_pos.x, light_pos.y, light_pos.z
    );
    idx
}

fn insert_box_trigger(state: &mut StudioState, prefix: &str, size: Vec3, anchor: Vec3) {
    let idx = state.insert_trigger_zone_at(anchor);
    if let Some(inter) = state.npc_world.interactions.get_mut(idx) {
        inter.label = format!("{prefix} {}", idx + 1);
        inter.box_size = Some(size);
    }
    state.sync_extensions_to_sequence();
    state.status_message = format!(
        "Inserted {prefix} ({:.0}×{:.0}×{:.0}) @ ({:.1}, {:.1}, {:.1})",
        size.x, size.y, size.z, anchor.x, anchor.y, anchor.z
    );
}

fn insert_pickup_item_trigger(state: &mut StudioState, anchor: Vec3) {
    let n = state.npc_world.interactions.len() + 1;
    let id = format!("pickup_item_{n}");
    let interaction = WorldInteraction {
        id: id.clone(),
        label: format!("[E] Pickup Emerald {n}"),
        kind: InteractionKind::PickupItem {
            item_id: "minecraft:emerald".to_string(),
            count: 1,
        },
        position: anchor,
        radius: 2.2,
        event_name: id,
        one_shot: true,
        triggered: false,
        ..WorldInteraction::default()
    };
    state.npc_world.interactions.push(interaction);
    let idx = state.npc_world.interactions.len() - 1;
    state.selection = Selection::Interaction(idx);
    state.voxel.enabled = false;
    state.gizmo_mode = GizmoMode::Translate;
    state.sync_extensions_to_sequence();
    state.status_message = format!(
        "Inserted Pickup Item Trigger @ ({:.1}, {:.1}, {:.1})",
        anchor.x, anchor.y, anchor.z
    );
}

fn spawn_bouncy_prop(state: &mut StudioState, anchor: Vec3) {
    state.physics_world.config.enabled = true;
    let drop_pos = anchor + Vec3::new(0.0, 2.4, 0.0);
    let id = state.physics_world.spawn_block(
        drop_pos,
        "minecraft:slime_block",
        [0.44, 0.86, 0.36],
        Vec3::new(0.45, 2.8, -0.35),
    );
    if let Some(block) = state.physics_world.blocks.iter_mut().find(|b| b.id == id) {
        block.restitution = 0.88;
    }
    state.status_message = format!(
        "Spawned Bouncy Prop (slime_block, bounce 0.88) @ ({:.1}, {:.1}, {:.1})",
        drop_pos.x, drop_pos.y, drop_pos.z
    );
}

// ============================================================================
// Pure Vector Category Icons (Zero Tofu Unicode Glyphs)
// ============================================================================

fn paint_category_icon(
    painter: &egui::Painter,
    rect: Rect,
    cat: WorkbenchCategory,
    col: Color32,
) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    let stroke = Stroke::new(1.35, col);

    match cat {
        WorkbenchCategory::Blocks => {
            // Isometric block cube
            let dx = r * 0.88;
            let dy = r * 0.48;
            let top = Pos2::new(c.x, c.y - r);
            let right = Pos2::new(c.x + dx, c.y - r + dy);
            let mid = Pos2::new(c.x, c.y);
            let left = Pos2::new(c.x - dx, c.y - r + dy);
            let bot = Pos2::new(c.x, c.y + r);
            let bot_r = Pos2::new(c.x + dx, c.y + r - dy);
            let bot_l = Pos2::new(c.x - dx, c.y + r - dy);
            painter.line_segment([top, right], stroke);
            painter.line_segment([right, mid], stroke);
            painter.line_segment([mid, left], stroke);
            painter.line_segment([left, top], stroke);
            painter.line_segment([left, bot_l], stroke);
            painter.line_segment([bot_l, bot], stroke);
            painter.line_segment([bot, bot_r], stroke);
            painter.line_segment([bot_r, right], stroke);
            painter.line_segment([mid, bot], stroke);
        }
        WorkbenchCategory::Characters => {
            // Stylized Minecraft character head + torso silhouette
            let head = Rect::from_center_size(
                Pos2::new(c.x, c.y - r * 0.46),
                Vec2::splat(r * 0.78),
            );
            let torso = Rect::from_center_size(
                Pos2::new(c.x, c.y + r * 0.42),
                Vec2::new(r * 1.15, r * 0.82),
            );
            painter.rect_stroke(head, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.rect_stroke(torso, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        WorkbenchCategory::Schematics => {
            theme::paint_schematic(painter, rect, col);
        }
        WorkbenchCategory::Props => {
            // Pedestal / diamond prop silhouette
            let pts = [
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r * 0.85, c.y - r * 0.05),
                Pos2::new(c.x, c.y + r * 0.55),
                Pos2::new(c.x - r * 0.85, c.y - r * 0.05),
            ];
            for i in 0..4 {
                painter.line_segment([pts[i], pts[(i + 1) % 4]], stroke);
            }
            painter.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y + r * 0.9), Pos2::new(c.x + r * 0.7, c.y + r * 0.9)],
                stroke,
            );
        }
        WorkbenchCategory::Lights => {
            // Sun/bulb circle + 6 short rays
            painter.circle_stroke(c, r * 0.44, stroke);
            for i in 0..6 {
                let a = (i as f32) * std::f32::consts::TAU / 6.0;
                let dir = Vec2::new(a.cos(), a.sin());
                painter.line_segment([c + dir * (r * 0.68), c + dir * r], stroke);
            }
        }
        WorkbenchCategory::Particles => {
            // 4-point sparkle + 2 satellite motes
            painter.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], stroke);
            painter.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], stroke);
            painter.circle_filled(Pos2::new(c.x + r * 0.65, c.y - r * 0.65), 1.6, col);
            painter.circle_filled(Pos2::new(c.x - r * 0.62, c.y + r * 0.62), 1.4, col);
        }
        WorkbenchCategory::Cameras => {
            // Cinema camera body + lens cone
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.95, c.y - r * 0.52),
                Pos2::new(c.x + r * 0.30, c.y + r * 0.52),
            );
            painter.rect_stroke(body, CornerRadius::same(1), stroke, StrokeKind::Inside);
            let lens_a = Pos2::new(c.x + r * 0.30, c.y - r * 0.22);
            let lens_b = Pos2::new(c.x + r * 0.96, c.y - r * 0.52);
            let lens_c = Pos2::new(c.x + r * 0.96, c.y + r * 0.52);
            let lens_d = Pos2::new(c.x + r * 0.30, c.y + r * 0.22);
            painter.line_segment([lens_a, lens_b], stroke);
            painter.line_segment([lens_b, lens_c], stroke);
            painter.line_segment([lens_c, lens_d], stroke);
        }
        WorkbenchCategory::Audio => {
            // Speaker cone + 2 acoustic arcs/bars
            let cone = Rect::from_min_max(
                Pos2::new(c.x - r * 0.85, c.y - r * 0.35),
                Pos2::new(c.x - r * 0.25, c.y + r * 0.35),
            );
            painter.rect_stroke(cone, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.25, c.y - r * 0.35), Pos2::new(c.x + r * 0.25, c.y - r * 0.72)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.25, c.y - r * 0.72), Pos2::new(c.x + r * 0.25, c.y + r * 0.72)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.25, c.y + r * 0.72), Pos2::new(c.x - r * 0.25, c.y + r * 0.35)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.65, c.y - r * 0.42), Pos2::new(c.x + r * 0.65, c.y + r * 0.42)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + r * 0.96, c.y - r * 0.68), Pos2::new(c.x + r * 0.96, c.y + r * 0.68)],
                stroke,
            );
        }
        WorkbenchCategory::Triggers => {
            theme::paint_trigger_volume(painter, rect, col);
        }
        WorkbenchCategory::Physics => {
            // Falling cube with bounce arc below
            let cube = Rect::from_center_size(Pos2::new(c.x, c.y - r * 0.22), Vec2::splat(r * 0.95));
            painter.rect_stroke(cube, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - r * 0.85, c.y + r * 0.85), Pos2::new(c.x + r * 0.85, c.y + r * 0.85)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x, c.y + r * 0.28), Pos2::new(c.x, c.y + r * 0.78)],
                stroke,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workbench_state_defaults_open_and_switches_all_ten_categories() {
        let mut state = StudioState::default();
        assert_eq!(state.workbench.category, WorkbenchCategory::Blocks);
        assert!(!state.workbench.drawer_open);
        assert!(!state.workbench.drawer_pinned);
        assert!(state.workbench.drawer_anchor.is_none());
        assert_eq!(WorkbenchCategory::ALL.len(), 10);

        let anchor = Vec3::new(12.0, 64.0, -4.0);
        state.open_workbench(Some(WorkbenchCategory::Lights), Some(anchor));
        assert!(state.workbench.drawer_open);
        assert_eq!(state.workbench.category, WorkbenchCategory::Lights);
        assert_eq!(state.workbench.drawer_anchor, Some(anchor));

        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 760.0));
        let raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };

        // Render every single category inside both docked panel & floating drawer headlessly
        for cat in WorkbenchCategory::ALL {
            state.workbench.category = cat;
            state.workbench.search.clear();
            let mut outcome = UiOutcome::default();
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    draw_workbench_panel(ui, &mut state, &mut outcome);
                });
                draw_workbench_drawer(ui.ctx(), &mut state, &mut outcome, screen);
            });
            out.textures_delta.clear();
        }

        // Cross-category search renders matches cleanly
        state.workbench.search = "spot".to_string();
        let mut outcome = UiOutcome::default();
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_workbench_panel(ui, &mut state, &mut outcome);
            });
        });
        out.textures_delta.clear();
    }
}
