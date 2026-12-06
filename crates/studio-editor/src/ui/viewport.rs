//! Interactive Multi-Viewport 3D Panel:
//! - Compact 22px per-viewport header bar (Camera Binding selector, Gizmos toggle, PostFX toggle, focus)
//! - Zero-copy GPU offscreen texture compositing (`horizon-client` primary `Renderer` + `WorldViews`)
//! - Editor Perspective orbit/pan/zoom/fly + Orthographic Top/Front/Right pan/zoom
//! - Bird's-Eye voxel tools (`BulkVoxelApply`), 3D Transform Gizmos, and OBB picking
//! - In `PlayInHorizon`: ONLY Studio custom overlays (Main Menu, Custom HUD, Title Card,
//!   World-Space Speech Bubbles, Interaction Prompts, Narrative Dialogue Box) — ZERO fake Minecraft HUD!

use super::theme;
use super::viewport_overlays::draw_viewport_overlays;
use super::workspace::Workspace;
use super::{
    BuiltinPropKind, PRIMARY_VIEWPORT_ID, StudioCommand, StudioState, ViewportCameraBinding,
    ViewportId,
};
use crate::camera::ortho_basis;
use crate::gizmo::{draw_and_interact_gizmos_ex, screen_to_world_ray};
use egui::{
    Align, Align2, Area, Color32, CornerRadius, FontId, Id, Key, Layout, Order, PointerButton, Pos2,
    Rect, RichText, Sense, Stroke, Vec2,
};
use glam::{Mat4, Vec3};
use studio_cinematics::ParticleKind;
use studio_gameplay::{
    DoomEndAction, DoomMenuAction, DoomPhase, MenuButtonAction, SurferBustedAction,
    SurferMenuAction, SurferPhase, draw_custom_hud_overlay, draw_doom_end_overlay,
    draw_doom_hud_and_weapon_overlay, draw_doom_menu_overlay, draw_interaction_prompt,
    draw_main_menu_overlay, draw_surfer_busted_overlay, draw_surfer_hud_overlay,
    draw_surfer_menu_overlay, draw_title_card_overlay, draw_world_speech_bubble,
};
use studio_logic::{DialogueView, LogicEvent};

/// Renders a single docked 3D Viewport pane (`vp_id`) with its compact header bar, GPU texture,
/// camera navigation, gizmos/voxel editing, and Studio custom overlays.
pub fn draw_viewport_slot(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    vp_id: ViewportId,
    viewport_tex: Option<egui::TextureId>,
) {
    // Ensure slot exists in state.viewports
    if state.viewport(vp_id).is_none() {
        let base_cam = state.primary_viewport().editor_camera;
        state.viewports.push(super::ViewportSlot::new(
            vp_id,
            format!("Viewport {}", vp_id + 1),
            ViewportCameraBinding::EditorPerspective,
            base_cam,
        ));
    }

    // 1. Compact 22px per-viewport header bar (omitted only in fullscreen standalone mode)
    if !state.standalone_mode {
        draw_viewport_header(state, ui, vp_id);
    }

    // 2. Remaining area is the GPU viewport canvas
    let avail = ui.available_size();
    let avail = Vec2::new(avail.x.max(1.0), avail.y.max(1.0));
    let ppp = ui.ctx().pixels_per_point();
    let px_w = (avail.x * ppp).round().max(64.0) as u32;
    let px_h = (avail.y * ppp).round().max(64.0) as u32;

    let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

    let (camera_binding, show_gizmos) = {
        let slot = state.viewport_mut(vp_id).expect("viewport slot exists");
        slot.desired_size = [px_w, px_h];
        slot.screen_rect = rect;
        (slot.camera_binding, slot.show_gizmos)
    };

    // Focus this viewport whenever the user clicks or drags inside it
    if response.clicked()
        || response.secondary_clicked()
        || response.dragged()
        || response.middle_clicked()
    {
        state.active_viewport_id = vp_id;
    }

    // 3. Paint zero-copy GPU texture (or sleek blueprint placeholder before Horizon binds it)
    if let Some(tex) = viewport_tex {
        ui.painter().image(
            tex,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        draw_pending_viewport_placeholder(ui.painter(), rect, camera_binding);
    }

    // Subtle green focus border when multiple viewports are visible
    let is_active = state.active_viewport_id == vp_id;
    if state.viewports.len() > 1 {
        let border = if is_active {
            Stroke::new(1.5, theme::ACCENT_GREEN)
        } else {
            Stroke::new(1.0, theme::BORDER_SUBTLE)
        };
        ui.painter()
            .rect_stroke(rect, 0.0, border, egui::StrokeKind::Inside);
    }

    let aspect = (rect.width() / rect.height().max(1.0)).max(0.01);
    let (view_proj, _) = state
        .viewport(vp_id)
        .unwrap_or_else(|| state.primary_viewport())
        .view_proj(&state.sequence, &state.telemetry, aspect);

    // 4. Floating Editor overlays (tool rail, hotbar, axis gizmo, status pill)
    let overlay = draw_viewport_overlays(state, ui, rect, vp_id);

    // 5. Update hover focus & world ray for `studio-engine` input routing & raycasting
    if response.hovered() && !overlay.hovered_overlay {
        state.active_viewport_hovered = true;
        if let Some(hover_pos) = response.hover_pos() {
            let (ro, rd) = screen_to_world_ray(view_proj, rect, hover_pos);
            state.viewport_hover_ray = Some((vp_id, ro, rd));
        }
    }

    let dialogue_open = state.has_open_dialogue();
    let in_play = state.is_playing_experience();
    let menu_open = state.show_main_menu;
    let owns_story_overlays =
        vp_id == PRIMARY_VIEWPORT_ID || (is_active && !state.open_viewport_ids().contains(&PRIMARY_VIEWPORT_ID));

    // 5b. Minecraft Surfer Infinite Runner Custom Arcade Overlays (Menu, Live HUD, Busted Screen)
    if state.surfer_active && in_play && owns_story_overlays {
        match state.surfer_engine.phase {
            SurferPhase::TitleMenu => {
                if let Some(action) =
                    draw_surfer_menu_overlay(ui, rect, state.surfer_engine.best_score)
                {
                    match action {
                        SurferMenuAction::StartRun => {
                            state.show_main_menu = false;
                            state.pending_commands.push(StudioCommand::StartSurferRun);
                        }
                        SurferMenuAction::OpenEditor => {
                            state.show_main_menu = false;
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
            SurferPhase::IntroCutscene | SurferPhase::Running => {
                if rect.width() >= 280.0 && rect.height() >= 160.0 {
                    draw_surfer_hud_overlay(ui.painter(), rect, &state.surfer_engine);
                }
                return;
            }
            SurferPhase::BustedByWarden => {
                if let Some(action) = draw_surfer_busted_overlay(ui, rect, &state.surfer_engine) {
                    match action {
                        SurferBustedAction::PlayAgain => {
                            state.pending_commands.push(StudioCommand::RestartSurferRun);
                        }
                        SurferBustedAction::ReturnToEditor => {
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
        }
    }

    // 5c. DOOMCRAFT: Deep Dark (Classic First-Person DOOM Overlays — Menu, Weapon+Status Bar, End)
    if state.doom_active && in_play && owns_story_overlays {
        match state.doom_engine.phase {
            DoomPhase::TitleMenu => {
                if let Some(action) = draw_doom_menu_overlay(ui, rect, &state.doom_engine) {
                    match action {
                        DoomMenuAction::PlayE1M1 => {
                            state.show_main_menu = false;
                            state.pending_commands.push(StudioCommand::StartDoomRun);
                        }
                        DoomMenuAction::ReturnToEditor => {
                            state.show_main_menu = false;
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
            DoomPhase::Playing => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    draw_doom_hud_and_weapon_overlay(ui, rect, &state.doom_engine);
                }
                return;
            }
            DoomPhase::Victory | DoomPhase::Dead => {
                if let Some(action) = draw_doom_end_overlay(ui, rect, &state.doom_engine) {
                    match action {
                        DoomEndAction::PlayAgain => {
                            state.pending_commands.push(StudioCommand::RestartDoomRun);
                        }
                        DoomEndAction::ReturnToEditor => {
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
        }
    }

    // 6. Custom Studio Main Menu overlay
    if menu_open && owns_story_overlays {
        if let Some(action) = draw_main_menu_overlay(ui, rect, &state.ui_config.main_menu) {
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.75,
            });
            match action {
                MenuButtonAction::StartExperience => {
                    state.show_main_menu = false;
                    if !state.is_playing_experience() {
                        state.enter_play_mode();
                    } else {
                        state.dispatch_live_mc_event(LogicEvent::Start);
                    }
                }
                MenuButtonAction::Resume => {
                    state.show_main_menu = false;
                    if !state.is_playing_experience() {
                        state.enter_play_mode();
                    }
                }
                MenuButtonAction::OpenOptions => {
                    if !state.standalone_mode {
                        state.show_main_menu = false;
                        state.set_workspace(Workspace::Playtest);
                        state.focus_tab(super::StudioTab::UiMenuEditor);
                    }
                    state.status_message =
                        "Controls: Real Horizon Minecraft 26.3 | Shift+F5 returns to Editor"
                            .to_string();
                }
                MenuButtonAction::FireLogicEvent(ev) => {
                    state.show_main_menu = false;
                    if !state.is_playing_experience() {
                        state.enter_play_mode();
                    }
                    state.dispatch_live_mc_event(LogicEvent::TriggerEnter {
                        zone: ev.clone(),
                        entity: "menu".to_string(),
                    });
                    if state.find_actor_index(&ev).is_some() {
                        state.interact_with_npc(&ev);
                    }
                }
                MenuButtonAction::QuitToEditor => {
                    state.show_main_menu = false;
                    state.standalone_mode = false;
                    state.exit_play_mode();
                }
            }
        }
        return;
    }

    // 7. PlayInHorizon: ONLY Studio custom overlays (real Horizon paints Minecraft world & vanilla HUD!)
    let mut opened_context_menu_this_frame = false;
    if in_play {
        if owns_story_overlays {
            if state.engine_overrides.should_draw_custom_hud()
                && rect.width() >= 320.0
                && rect.height() >= 180.0
            {
                draw_custom_hud_overlay(ui.painter(), rect, &state.ui_config.hud);
            }

            if !dialogue_open
                && state.speech_bubble.is_none()
                && let Some(prompt) = state.active_interaction_prompt.clone()
            {
                draw_interaction_prompt(ui, rect, &prompt);
            }

            if !overlay.consumed_pointer
                && !overlay.hovered_overlay
                && !dialogue_open
                && state.speech_bubble.is_some()
                && response.clicked_by(PointerButton::Primary)
            {
                state.advance_speech_bubble();
            }
        }
    } else {
        // Editor Mode: clean Right-Click WITHOUT drag opens "Insert at (X, Y, Z)" context menu!
        // (RMB drag continues to orbit/pan the camera cleanly because egui only fires `secondary_clicked` without drag.)
        if !dialogue_open
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && response.secondary_clicked()
            && let Some(screen_pos) = response.interact_pointer_pos()
        {
            let world_pos =
                resolve_context_menu_world_pos(state, vp_id, view_proj, rect, screen_pos);
            state.open_viewport_context_menu(world_pos, screen_pos);
            opened_context_menu_this_frame = true;
        }

        let context_menu_open = state.context_menu_world_pos.is_some();
        let entity_modal_open = state.entity_library.picker_open_at.is_some();
        let popup_blocking = context_menu_open || entity_modal_open;
        let (alt_held, shift_held) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));

        // 3D Gizmos & Scene Handles work seamlessly both when `voxel.enabled == false` (Animate/Logic/Select mode)
        // AND when `voxel.enabled == true` (dragging a GizmoAxis handle or Alt+clicking a 3D object).
        let gizmo_consumed = if show_gizmos
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !dialogue_open
            && !popup_blocking
        {
            let allow_click_pick = !state.voxel.enabled || alt_held;
            draw_and_interact_gizmos_ex(state, ui, rect, &response, vp_id, allow_click_pick)
        } else {
            false
        };

        if state.voxel.enabled
            && !dialogue_open
            && !popup_blocking
            && !gizmo_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && response.clicked_by(PointerButton::Primary)
            && let Some(hit) = state.voxel.hovered
        {
            state.apply_voxel_tool_at_hit(hit, shift_held, alt_held);
        }

        if !gizmo_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !dialogue_open
            && !popup_blocking
        {
            handle_viewport_camera_navigation(state, vp_id, ui, rect, &response);
        }

        if is_active && !dialogue_open {
            draw_viewport_context_menu(state, ui, opened_context_menu_this_frame);
            crate::entity_library::draw_entity_library_modal(state, ui);
        }
    }

    // 8. NarrativeCraft Speech Bubble, Cinematic Title Card, Subtitles & Dialogue Box
    if owns_story_overlays {
        if let Some(bubble) = state.speech_bubble.clone() {
            let anchor = state.speech_bubble_screen_pos.map(|norm| {
                Pos2::new(
                    rect.left() + norm.x * rect.width(),
                    rect.top() + norm.y * rect.height(),
                )
            });
            draw_world_speech_bubble(ui, rect, &bubble, anchor);
        }

        if let Some(card) = state.title_card.clone() {
            draw_title_card_overlay(ui, rect, &card);
        }

        if !dialogue_open
            && state.speech_bubble.is_none()
            && let Some((subtitle, _)) = &state.active_subtitle
        {
            draw_subtitle_banner(ui.painter(), rect, subtitle, in_play);
        }

        if let Some(view) = state.active_logic_dialogue.clone() {
            draw_logic_dialogue_overlay(state, ui, rect, &view, in_play);
        } else if let Some(node_idx) = state.active_dialogue_node
            && let Some(node) = state.sequence.trigger.dialogue.get(node_idx).cloned()
        {
            draw_legacy_dialogue_overlay(state, ui, rect, &node, in_play);
        }
    }
}

/// Resolves the exact 3D world placement position for a Viewport right-click context menu:
/// 1. Prefers `state.last_raycast_world_pos` (live Horizon `bridge.raycast_world` hit),
/// 2. Falls back to hovered voxel adjacent block center when available,
/// 3. Otherwise intersects `screen_to_world_ray` with the horizontal plane `y = state.world_spawn.y`
///    clamped within 48 blocks of the active camera target.
pub fn resolve_context_menu_world_pos(
    state: &StudioState,
    vp_id: ViewportId,
    view_proj: Mat4,
    rect: Rect,
    screen_pos: Pos2,
) -> Vec3 {
    if let Some(p) = state.last_raycast_world_pos
        && p.is_finite()
    {
        return p;
    }
    if let Some(hit) = state.voxel.hovered {
        return hit.adjacent.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    }

    let plane_y = state.world_spawn.y;
    let cam_target = state
        .viewport(vp_id)
        .map(|v| v.editor_camera.target)
        .unwrap_or(state.world_spawn);
    let (ro, rd) = screen_to_world_ray(view_proj, rect, screen_pos);
    ray_intersect_horizontal_plane(ro, rd, plane_y, cam_target, 48.0)
}

/// Intersects ray `(ro, rd)` with plane `y = plane_y`, clamping horizontal distance to `max_dist`
/// around `anchor`.
pub fn ray_intersect_horizontal_plane(
    ro: Vec3,
    rd: Vec3,
    plane_y: f32,
    anchor: Vec3,
    max_dist: f32,
) -> Vec3 {
    if rd.y.abs() > 1e-4 {
        let t = (plane_y - ro.y) / rd.y;
        if t > 0.0 && t.is_finite() {
            let hit = ro + rd * t;
            let dx = hit.x - anchor.x;
            let dz = hit.z - anchor.z;
            let horiz_len = (dx * dx + dz * dz).sqrt();
            if horiz_len > max_dist {
                let scale = max_dist / horiz_len;
                return Vec3::new(anchor.x + dx * scale, plane_y, anchor.z + dz * scale);
            }
            return Vec3::new(hit.x, plane_y, hit.z);
        }
    }
    Vec3::new(anchor.x, plane_y, anchor.z)
}

/// Renders the floating Blender/Unreal-style 3D Viewport right-click context menu ("Insert at X, Y, Z").
fn draw_viewport_context_menu(
    state: &mut StudioState,
    ui: &egui::Ui,
    opened_this_frame: bool,
) {
    let Some(menu) = state.viewport_context_menu() else {
        return;
    };
    let pos = menu.world_pos;
    let ctx = ui.ctx();

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.close_viewport_context_menu();
        return;
    }

    let screen = ctx.content_rect();
    let menu_w = 248.0f32;
    let est_h = 540.0f32;
    let anchor_x = menu
        .screen_pos
        .x
        .clamp(screen.left() + 8.0, (screen.right() - menu_w - 8.0).max(screen.left() + 8.0));
    let anchor_y = menu
        .screen_pos
        .y
        .clamp(screen.top() + 8.0, (screen.bottom() - est_h - 8.0).max(screen.top() + 8.0));

    let mut close_after = false;
    let mut open_library_picker = false;

    let area_resp = Area::new(Id::unique("studio_viewport_insert_context_menu"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(anchor_x, anchor_y))
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(20, 23, 30, 248))
                .stroke(Stroke::new(1.2, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(menu_w - 16.0);
                    ui.spacing_mut().item_spacing.y = 3.0;

                    // Header: Insert at (x.1, y.1, z.1)
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Insert at ({:.1}, {:.1}, {:.1})",
                                pos.x, pos.y, pos.z
                            ))
                            .strong()
                            .size(12.0)
                            .color(theme::ACCENT_GREEN_BRIGHT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                close_after = true;
                            }
                        });
                    });
                    ui.separator();

                    let menu_item = |ui: &mut egui::Ui, label: &str| -> bool {
                        let btn = egui::Button::new(
                            RichText::new(label)
                                .size(11.0)
                                .color(theme::TEXT_PRIMARY),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(4))
                        .min_size(Vec2::new(ui.available_width(), 17.5));
                        ui.add(btn).clicked()
                    };

                    let max_h = (screen.height() - 40.0).clamp(320.0, 660.0);
                    egui::ScrollArea::vertical()
                        .id_salt("viewport_ctx_menu_scroll")
                        .max_height(max_h)
                        .min_scrolled_height(max_h.min(540.0))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.5;

                            // 1. Dynamic Lights & FX
                            ui.small(
                                RichText::new("Dynamic Lights & FX")
                                    .strong()
                                    .color(theme::AMBER),
                            );
                            if menu_item(ui, "Warm Point Light (2800K)") {
                                state.insert_warm_point_light_at(pos);
                                close_after = true;
                            }
                            if menu_item(ui, "Neon Cyan Point Light") {
                                state.insert_neon_cyan_point_light_at(pos);
                                close_after = true;
                            }
                            if menu_item(ui, "Volumetric Spotlight") {
                                state.insert_volumetric_spotlight_at(pos);
                                close_after = true;
                            }
                            ui.horizontal(|ui| {
                                ui.small(
                                    RichText::new("Particle Emitter:").color(theme::TEXT_SECONDARY),
                                );
                                if ui.small_button("Magic").clicked() {
                                    state.insert_particle_emitter_at(ParticleKind::Magic, pos);
                                    close_after = true;
                                }
                                if ui.small_button("Fire").clicked() {
                                    state.insert_particle_emitter_at(ParticleKind::Fire, pos);
                                    close_after = true;
                                }
                            });

                            ui.separator();

                            // 2. Actors & 3D Models (Animatable)
                            ui.small(
                                RichText::new("Actors & 3D Models (Animatable)")
                                    .strong()
                                    .color(theme::CYAN),
                            );
                            let browse_btn = egui::Button::new(
                                RichText::new("Browse Entity & Model Library (75+)...")
                                    .strong()
                                    .size(11.0)
                                    .color(Color32::WHITE),
                            )
                            .fill(theme::ACCENT_GREEN_SOLID_BG)
                            .stroke(Stroke::new(1.0, theme::ACCENT_GREEN))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(Vec2::new(ui.available_width(), 22.0));
                            if ui
                                .add(browse_btn)
                                .on_hover_text(
                                    "Open full searchable library of 85+ Minecraft 26.3 mobs, NPCs, animals, animated actors, and 3D models at this exact coordinate",
                                )
                                .clicked()
                            {
                                open_library_picker = true;
                            }
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.small(
                                    RichText::new("Animated Actor:").color(theme::TEXT_SECONDARY),
                                );
                                for (label, skin) in
                                    [("Steve", "steve"), ("Alex", "alex"), ("Kai", "kai")]
                                {
                                    if ui.small_button(label).clicked() {
                                        state.insert_animated_actor_at(skin, pos);
                                        close_after = true;
                                    }
                                }
                            });
                            if menu_item(ui, "3D Prop: Golden Relic") {
                                state.insert_builtin_prop_at(BuiltinPropKind::GoldenRelic, pos);
                                close_after = true;
                            }
                            if menu_item(ui, "3D Prop: Wooden Crate") {
                                state.insert_builtin_prop_at(BuiltinPropKind::WoodenCrate, pos);
                                close_after = true;
                            }
                            if menu_item(ui, "3D Prop: Pedestal") {
                                state.insert_builtin_prop_at(BuiltinPropKind::Pedestal, pos);
                                close_after = true;
                            }

                            ui.separator();

                            // 3. Real Minecraft 26.3 Entities (Horizon)
                            ui.small(
                                RichText::new("Real Minecraft 26.3 Entities (Horizon)")
                                    .strong()
                                    .color(theme::ACCENT_GREEN_BRIGHT),
                            );
                            if menu_item(ui, "Villager (Narrative NPC + [E] Talk)") {
                                state.insert_villager_npc_at(pos);
                                close_after = true;
                            }
                            if menu_item(ui, "Warden (Chaser / Boss)") {
                                state.summon_mc_entity_at(
                                    "minecraft:warden",
                                    "Officer Warden",
                                    pos,
                                );
                                close_after = true;
                            }
                            ui.horizontal_wrapped(|ui| {
                                for (label, kind, name) in [
                                    ("Iron Golem", "minecraft:iron_golem", "Iron Golem"),
                                    ("Allay", "minecraft:allay", "Allay"),
                                    ("Skeleton", "minecraft:skeleton", "Skeleton"),
                                    ("Zombie", "minecraft:zombie", "Zombie"),
                                ] {
                                    if ui.small_button(label).clicked() {
                                        state.summon_mc_entity_at(kind, name, pos);
                                        close_after = true;
                                    }
                                }
                            });

                            ui.separator();

                            // 4. Triggers & Interactions
                            ui.small(
                                RichText::new("Triggers & Interactions")
                                    .strong()
                                    .color(theme::CYAN),
                            );
                            if menu_item(ui, "Walk-In Trigger Zone") {
                                state.insert_trigger_zone_at(pos);
                                close_after = true;
                            }
                            if menu_item(ui, "Interactive Marker ([E] Trigger)") {
                                state.insert_inspect_marker_at(pos);
                                close_after = true;
                            }

                            ui.separator();

                            // 5. Camera & Stage
                            ui.small(
                                RichText::new("Camera & Stage")
                                    .strong()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            if menu_item(ui, "Set Director Camera Here") {
                                state.set_director_camera_at(pos);
                                close_after = true;
                            }
                            if menu_item(ui, "Teleport Player Here") {
                                state.teleport_player_to(pos);
                                close_after = true;
                            }
                        });
                });
        });

    if open_library_picker {
        state.open_entity_library_picker(pos, menu.screen_pos);
        return;
    }

    if close_after {
        state.close_viewport_context_menu();
        return;
    }

    // Close if user clicks outside the floating menu (ignoring the frame it was opened)
    if !opened_this_frame {
        let menu_rect = area_resp.response.rect;
        let clicked_outside = ctx.input(|i| {
            let pressed = i.pointer.any_pressed();
            let pos = i.pointer.interact_pos();
            pressed && pos.is_some_and(|p| !menu_rect.contains(p))
        });
        if clicked_outside {
            state.close_viewport_context_menu();
        }
    }
}

/// Compact 22px per-viewport header bar: focus indicator, camera binding switcher, Gizmos & PostFX toggles.
fn draw_viewport_header(state: &mut StudioState, ui: &mut egui::Ui, vp_id: ViewportId) {
    let is_active = state.active_viewport_id == vp_id;
    let Some(slot_snapshot) = state.viewport(vp_id).cloned() else {
        return;
    };

    let mut new_binding = slot_snapshot.camera_binding;
    let mut show_gizmos = slot_snapshot.show_gizmos;
    let mut show_postfx = slot_snapshot.show_postfx;
    let mut clicked_focus = false;
    let mut reset_ortho = false;

    egui::Frame::new()
        .fill(theme::BG_VOID)
        .stroke(Stroke::new(
            1.0,
            if is_active {
                theme::BORDER_STRONG
            } else {
                theme::BORDER_SUBTLE
            },
        ))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.set_height(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // Focus indicator dot + title
                let (dot_rect, dot_resp) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::click());
                ui.painter().circle_filled(
                    dot_rect.center(),
                    3.5,
                    if is_active {
                        theme::ACCENT_GREEN_BRIGHT
                    } else {
                        theme::TEXT_MUTED
                    },
                );
                let title_resp = ui.add(
                    egui::Label::new(
                        RichText::new(&slot_snapshot.title)
                            .strong()
                            .size(11.0)
                            .color(if is_active {
                                Color32::WHITE
                            } else {
                                theme::TEXT_SECONDARY
                            }),
                    )
                    .sense(Sense::click()),
                );
                if dot_resp.clicked() || title_resp.clicked() {
                    clicked_focus = true;
                }

                // 1-click Camera Binding selector
                egui::ComboBox::from_id_salt(("vp_camera_binding_combo", vp_id))
                    .width(96.0)
                    .selected_text(RichText::new(new_binding.label()).size(11.0))
                    .show_ui(ui, |ui| {
                        for binding in ViewportCameraBinding::ALL {
                            if ui
                                .selectable_value(&mut new_binding, binding, binding.label())
                                .changed()
                            {
                                clicked_focus = true;
                            }
                        }
                    });

                // Compact Gizmos toggle
                let gizmo_btn = egui::Button::new(
                    RichText::new("Gizmos").size(10.5).color(if show_gizmos {
                        theme::ACCENT_GREEN_BRIGHT
                    } else {
                        theme::TEXT_MUTED
                    }),
                )
                .fill(if show_gizmos {
                    theme::ACCENT_GREEN_FILL
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::new(
                    1.0,
                    if show_gizmos {
                        theme::ACCENT_GREEN
                    } else {
                        theme::BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(4));
                if ui
                    .add(gizmo_btn)
                    .on_hover_text("Toggle 3D transform gizmos & overlays in this viewport")
                    .clicked()
                {
                    show_gizmos = !show_gizmos;
                    clicked_focus = true;
                }

                // Compact PostFX toggle
                let fx_btn = egui::Button::new(
                    RichText::new("FX").size(10.5).color(if show_postfx {
                        theme::CYAN
                    } else {
                        theme::TEXT_MUTED
                    }),
                )
                .fill(if show_postfx {
                    Color32::from_rgba_unmultiplied(30, 62, 72, 160)
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::new(
                    1.0,
                    if show_postfx {
                        theme::CYAN
                    } else {
                        theme::BORDER_SUBTLE
                    },
                ))
                .corner_radius(CornerRadius::same(4));
                if ui
                    .add(fx_btn)
                    .on_hover_text("Toggle WGSL Cinema PostFX in this viewport")
                    .clicked()
                {
                    show_postfx = !show_postfx;
                    clicked_focus = true;
                }

                if new_binding.is_ortho()
                    && ui
                        .small_button(format!("±{:.0}m", slot_snapshot.ortho_half_height))
                        .on_hover_text("Reset orthographic zoom to ±16m")
                        .clicked()
                {
                    reset_ortho = true;
                    clicked_focus = true;
                }

                // Right-aligned resolution badge when wide enough
                if ui.available_width() >= 76.0 {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}×{}",
                                slot_snapshot.desired_size[0], slot_snapshot.desired_size[1]
                            ))
                            .monospace()
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                        );
                    });
                }
            });
        });

    if clicked_focus {
        state.active_viewport_id = vp_id;
    }
    if let Some(slot) = state.viewport_mut(vp_id) {
        if new_binding != slot.camera_binding {
            slot.camera_binding = new_binding;
            if new_binding.is_ortho() {
                slot.show_postfx = false;
            }
        } else {
            slot.show_postfx = show_postfx;
        }
        slot.show_gizmos = show_gizmos;
        if reset_ortho {
            slot.ortho_half_height = 16.0;
        }
    }
}

fn draw_pending_viewport_placeholder(
    painter: &egui::Painter,
    rect: Rect,
    binding: ViewportCameraBinding,
) {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(18, 21, 27));
    let step = 32.0;
    let grid_col = Color32::from_rgba_unmultiplied(54, 62, 76, 65);
    let mut x = rect.left();
    while x <= rect.right() {
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, grid_col),
        );
        x += step;
    }
    let mut y = rect.top();
    while y <= rect.bottom() {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, grid_col),
        );
        y += step;
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("Horizon WorldView ({})", binding.label()),
        FontId::monospace(12.0),
        theme::TEXT_MUTED,
    );
}

fn draw_subtitle_banner(painter: &egui::Painter, rect: Rect, text: &str, in_play: bool) {
    let max_w = (rect.width() - 48.0).clamp(180.0, 620.0);
    let font = FontId::proportional(13.0);
    let galley = painter.layout(text.to_string(), font, Color32::WHITE, max_w - 24.0);
    let size = Vec2::new(galley.size().x + 24.0, galley.size().y + 12.0);
    let bottom_y = if in_play {
        (rect.bottom() - 122.0).max(rect.top() + 56.0)
    } else {
        (rect.bottom() - 78.0).max(rect.top() + 56.0)
    };
    let pill = Rect::from_center_size(Pos2::new(rect.center().x, bottom_y - size.y * 0.5), size);
    painter.rect_filled(pill, 6.0, Color32::from_rgba_unmultiplied(16, 18, 24, 220));
    painter.rect_stroke(
        pill,
        6.0,
        Stroke::new(1.0, theme::BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(pill.left() + 12.0, pill.top() + 6.0),
        galley,
        Color32::WHITE,
    );
}

fn draw_logic_dialogue_overlay(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    view: &DialogueView,
    in_play: bool,
) {
    let box_w = (rect.width() - 48.0).clamp(280.0, 580.0);
    let choice_rows = view.choices.len().max(1);
    let est_h = 104.0 + choice_rows as f32 * 30.0;
    let bottom_margin = if in_play { 122.0 } else { 18.0 };
    let y = (rect.bottom() - est_h - bottom_margin).clamp(
        rect.top() + 12.0,
        (rect.bottom() - 120.0).max(rect.top() + 12.0),
    );
    let box_pos = Pos2::new(rect.center().x - box_w * 0.5, y);

    let mut chosen_idx: Option<usize> = None;
    let mut dismissed = false;

    Area::new(Id::unique("studio_logic_dialogue_overlay"))
        .order(Order::Foreground)
        .fixed_pos(box_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(18, 21, 27, 244))
                .stroke(Stroke::new(1.5, theme::ACCENT_GREEN))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(box_w - 24.0);

                    ui.horizontal_top(|ui| {
                        let (portrait_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                        draw_skin_face_portrait(
                            ui.painter(),
                            portrait_rect,
                            &view.portrait_skin,
                            &view.speaker,
                        );
                        ui.add_space(6.0);

                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let speaker_title = if view.speaker.trim().is_empty() {
                                    "Narrator"
                                } else {
                                    view.speaker.as_str()
                                };
                                ui.label(
                                    RichText::new(speaker_title)
                                        .strong()
                                        .size(14.0)
                                        .color(theme::ACCENT_GREEN_BRIGHT),
                                );
                                if !view.portrait_skin.is_empty() {
                                    ui.label(
                                        RichText::new(format!("({})", view.portrait_skin))
                                            .small()
                                            .color(theme::TEXT_MUTED),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("x")
                                            .on_hover_text("Dismiss dialogue")
                                            .clicked()
                                        {
                                            dismissed = true;
                                        }
                                    },
                                );
                            });
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(&view.text)
                                    .size(13.0)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });
                    });

                    ui.add_space(10.0);

                    if view.choices.is_empty() {
                        let btn = egui::Button::new(
                            RichText::new("[1] Continue").color(Color32::WHITE).size(12.5),
                        )
                        .fill(theme::ACCENT_GREEN_SOLID_BG)
                        .stroke(Stroke::new(1.0, theme::ACCENT_GREEN))
                        .min_size(Vec2::new(ui.available_width(), 26.0));
                        if ui.add(btn).clicked() {
                            chosen_idx = Some(0);
                        }
                    } else {
                        for (idx, choice_text) in view.choices.iter().enumerate() {
                            let label = format!("[{}]  {}", idx + 1, choice_text);
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .size(12.5)
                                    .color(theme::TEXT_PRIMARY),
                            )
                            .fill(theme::BG_SURFACE)
                            .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(Vec2::new(ui.available_width(), 26.0));
                            if ui.add(btn).clicked() {
                                chosen_idx = Some(idx);
                            }
                            ui.add_space(2.0);
                        }
                        ui.small(
                            RichText::new(format!(
                                "Press 1-{} or click a response",
                                view.choices.len().min(9)
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                    }
                });
        });

    if let Some(idx) = chosen_idx {
        state.choose_logic_dialogue(idx);
    } else if dismissed {
        state.active_logic_dialogue = None;
    }
}

fn draw_legacy_dialogue_overlay(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    node: &studio_timeline::DialogueNode,
    in_play: bool,
) {
    let box_w = (rect.width() - 48.0).clamp(260.0, 580.0);
    let bottom_margin = if in_play { 124.0 } else { 20.0 };
    let box_pos = Pos2::new(
        rect.center().x - box_w * 0.5,
        (rect.bottom() - 175.0 - bottom_margin).max(rect.top() + 48.0),
    );
    Area::new(Id::unique("narrative_dialogue_overlay"))
        .order(Order::Foreground)
        .fixed_pos(box_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::window(ui.style())
                .fill(Color32::from_rgba_unmultiplied(18, 21, 26, 242))
                .stroke(Stroke::new(1.5, theme::ACCENT_GREEN))
                .corner_radius(theme::CORNER_RADIUS_U8)
                .show(ui, |ui| {
                    ui.set_width(box_w);
                    ui.colored_label(theme::ACCENT_GREEN_BRIGHT, &node.speaker);
                    ui.add_space(4.0);
                    ui.label(&node.text);
                    ui.add_space(8.0);
                    for (idx, choice) in node.choices.iter().enumerate() {
                        if ui
                            .button(format!("[{}] {}", idx + 1, choice.text))
                            .clicked()
                        {
                            if let Some(act) = &choice.action {
                                state.apply_dialogue_action(act);
                            }
                            state.active_dialogue_node = choice.next_node;
                        }
                    }
                });
        });
}

fn draw_skin_face_portrait(painter: &egui::Painter, rect: Rect, skin: &str, speaker: &str) {
    let s = skin.trim().to_ascii_lowercase();
    let (skin_col, hair_col, eye_col, accent_col) = match s.as_str() {
        "kai" | "guardian" => (
            Color32::from_rgb(232, 192, 148),
            Color32::from_rgb(218, 178, 92),
            Color32::from_rgb(48, 86, 128),
            Color32::from_rgb(174, 58, 62),
        ),
        "steve" => (
            Color32::from_rgb(198, 150, 114),
            Color32::from_rgb(62, 42, 26),
            Color32::from_rgb(64, 58, 134),
            Color32::from_rgb(38, 154, 174),
        ),
        "alex" => (
            Color32::from_rgb(236, 192, 156),
            Color32::from_rgb(196, 104, 42),
            Color32::from_rgb(76, 134, 54),
            Color32::from_rgb(92, 144, 62),
        ),
        _ => (
            Color32::from_rgb(212, 170, 132),
            Color32::from_rgb(72, 62, 54),
            Color32::from_rgb(56, 112, 164),
            theme::ACCENT_GREEN,
        ),
    };

    painter.rect_filled(rect, CornerRadius::same(6), Color32::from_rgb(28, 32, 40));

    let inner = rect.shrink(4.0);
    let px = inner.width() / 8.0;
    let py = inner.height() / 8.0;
    let cell = |x: i32, y: i32, w: i32, h: i32| {
        Rect::from_min_size(
            Pos2::new(inner.left() + x as f32 * px, inner.top() + y as f32 * py),
            Vec2::new(w as f32 * px, h as f32 * py),
        )
    };

    painter.rect_filled(cell(0, 0, 8, 8), CornerRadius::ZERO, skin_col);
    painter.rect_filled(cell(0, 0, 8, 2), CornerRadius::ZERO, hair_col);
    painter.rect_filled(cell(0, 2, 1, 2), CornerRadius::ZERO, hair_col);
    painter.rect_filled(cell(7, 2, 1, 2), CornerRadius::ZERO, hair_col);
    painter.rect_filled(cell(1, 4, 2, 1), CornerRadius::ZERO, Color32::WHITE);
    painter.rect_filled(cell(2, 4, 1, 1), CornerRadius::ZERO, eye_col);
    painter.rect_filled(cell(5, 4, 2, 1), CornerRadius::ZERO, Color32::WHITE);
    painter.rect_filled(cell(5, 4, 1, 1), CornerRadius::ZERO, eye_col);
    painter.rect_filled(
        cell(3, 5, 2, 1),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(120, 74, 52, 110),
    );
    painter.rect_filled(
        cell(3, 6, 2, 1),
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(100, 56, 42, 175),
    );

    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.5, accent_col),
        egui::StrokeKind::Inside,
    );

    if s.is_empty() && !speaker.is_empty() {
        let initial: String = speaker.chars().take(1).collect::<String>().to_uppercase();
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(18.0),
            Color32::WHITE,
        );
    }
}

fn handle_viewport_camera_navigation(
    state: &mut StudioState,
    vp_id: ViewportId,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
) {
    let binding = state
        .viewport(vp_id)
        .map(|v| v.camera_binding)
        .unwrap_or_default();

    // DirectorTimeline and LiveMinecraftPlayer are externally controlled
    if matches!(
        binding,
        ViewportCameraBinding::DirectorTimeline | ViewportCameraBinding::LiveMinecraftPlayer
    ) {
        return;
    }

    // Orthographic Top / Front / Right: drag pans on plane, wheel adjusts ortho_half_height
    if let Some((yaw, pitch)) = binding.ortho_yaw_pitch() {
        if response.dragged_by(egui::PointerButton::Primary)
            || response.dragged_by(egui::PointerButton::Middle)
            || response.dragged_by(egui::PointerButton::Secondary)
        {
            let delta = response.drag_delta();
            let (right, up, _) = ortho_basis(yaw, pitch);
            if let Some(slot) = state.viewport_mut(vp_id) {
                let world_per_px = (slot.ortho_half_height * 2.0) / rect.height().max(1.0);
                slot.editor_camera.target -= right * (delta.x * world_per_px);
                slot.editor_camera.target += up * (delta.y * world_per_px);
            }
        }
        if response.hovered() {
            let notches = wheel_notches_y(ui);
            if notches.abs() > 0.001
                && let Some(slot) = state.viewport_mut(vp_id)
            {
                slot.ortho_half_height = (slot.ortho_half_height
                    * 0.78_f32.powf(notches.clamp(-6.0, 6.0)))
                    .clamp(2.0, 256.0);
            }
        }
        return;
    }

    // Perspective Editor Camera: First-Person fly OR unified Free-Look + Orbit / Pan / Fast Zoom
    if state.first_person_camera && state.active_viewport_id == vp_id {
        if !state.fps_cursor_locked && response.clicked_by(egui::PointerButton::Primary) {
            state.fps_cursor_locked = true;
        } else if !state.fps_cursor_locked
            && (response.dragged_by(egui::PointerButton::Primary)
                || response.dragged_by(egui::PointerButton::Secondary))
        {
            let d = response.drag_delta();
            if let Some(slot) = state.viewport_mut(vp_id) {
                slot.editor_camera.first_person_look(d.x, d.y);
            }
        }
        if response.hovered() || state.fps_cursor_locked {
            let notches = wheel_notches_y(ui);
            if notches.abs() > 0.001 {
                if ui.input(|i| i.modifiers.alt || i.modifiers.ctrl)
                    && state.workspace == Workspace::Build
                {
                    state.scroll_accumulator += notches;
                    while state.scroll_accumulator >= 0.85 {
                        state.scroll_accumulator -= 1.0;
                        state.cycle_hotbar_slot(-1);
                    }
                    while state.scroll_accumulator <= -0.85 {
                        state.scroll_accumulator += 1.0;
                        state.cycle_hotbar_slot(1);
                    }
                } else if let Some(slot) = state.viewport_mut(vp_id) {
                    slot.editor_camera.dolly_zoom(notches);
                }
            }
        }
        return;
    }

    // Mouse controls in 3D Editor Mode:
    // - RMB drag: Free-Look around eye (Unreal/Unity style!) | Shift + RMB drag: Pan
    // - MMB drag: Pan | Shift + MMB drag: Orbit
    // - LMB drag (when not sculpting/gizmo): Orbit | Shift + LMB drag: Pan
    if response.dragged_by(egui::PointerButton::Secondary) {
        let delta = response.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        if let Some(slot) = state.viewport_mut(vp_id) {
            if shift {
                slot.editor_camera.pan(delta.x, delta.y);
            } else {
                slot.editor_camera.first_person_look(delta.x, delta.y);
            }
        }
    } else if response.dragged_by(egui::PointerButton::Middle) {
        let delta = response.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        if let Some(slot) = state.viewport_mut(vp_id) {
            if shift {
                slot.editor_camera.orbit(delta.x, delta.y);
            } else {
                slot.editor_camera.pan(delta.x, delta.y);
            }
        }
    } else if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        if let Some(slot) = state.viewport_mut(vp_id) {
            if shift {
                slot.editor_camera.pan(delta.x, delta.y);
            } else {
                slot.editor_camera.orbit(delta.x, delta.y);
            }
        }
    }

    // Fast, responsive exponential mouse-wheel zoom (Alt/Ctrl + wheel cycles Build hotbar)
    if response.hovered() {
        let notches = wheel_notches_y(ui);
        let alt_or_ctrl = ui.input(|i| i.modifiers.alt || i.modifiers.ctrl);
        if notches.abs() > 0.001 {
            if alt_or_ctrl && state.workspace == Workspace::Build {
                state.scroll_accumulator += notches;
                while state.scroll_accumulator >= 0.85 {
                    state.scroll_accumulator -= 1.0;
                    state.cycle_hotbar_slot(-1);
                }
                while state.scroll_accumulator <= -0.85 {
                    state.scroll_accumulator += 1.0;
                    state.cycle_hotbar_slot(1);
                }
            } else if let Some(slot) = state.viewport_mut(vp_id) {
                slot.editor_camera.dolly_zoom(notches);
            }
        }
    }
}

/// Reads physical mouse wheel deltas in discrete notch units (`~1.0` per wheel click).
fn wheel_notches_y(ui: &egui::Ui) -> f32 {
    ui.input(|i| {
        let mut total = 0.0f32;
        for ev in &i.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                total += match unit {
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Point => delta.y / 40.0,
                    egui::MouseWheelUnit::Page => delta.y * 3.0,
                };
            }
        }
        total
    })
}
