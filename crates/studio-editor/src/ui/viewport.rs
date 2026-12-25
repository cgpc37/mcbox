//! Interactive Multi-Viewport 3D Panel:
//! - Calm 24px Godot/UE5 per-viewport header bar (Camera Binding selector, Layout Switcher,
//!   contextual Transform strip, Gizmos & PostFX toggles, Camera Focus/Reset)
//! - Unmistakable Play-in-Editor emerald header tint & 2px glowing emerald frame border
//! - Zero-copy GPU offscreen texture compositing (`horizon-client` primary `Renderer` + `WorldViews`)
//! - Editor Perspective orbit/pan/zoom/fly + Orthographic Top/Front/Right pan/zoom
//! - Bird's-Eye voxel tools (`BulkVoxelApply`), 3D Transform Gizmos, and OBB picking
//! - In `PlayInHorizon`: ONLY Studio custom overlays (Main Menu, Custom HUD, Title Card,
//!   World-Space Speech Bubbles, Interaction Prompts, Narrative Dialogue Box) -- ZERO fake Minecraft HUD!

use super::theme;
use super::viewport_overlays::{OverlayInteraction, draw_viewport_overlays};
use super::workbench::{self, UiOutcome};
use super::workspace::{self, Workspace};
use super::{
    AnimateStageMode, AutoSnapPreview, PRIMARY_VIEWPORT_ID, Selection, StudioCommand, StudioState,
    StudioTab, ViewportCameraBinding, ViewportId, ViewportLayoutPreset, apply_auto_snap_drop,
    resolve_auto_snap_target,
};
use crate::acp_chat::AcpUiAction;
use crate::camera::{EditorCamera, ortho_basis};
use crate::gizmo::{
    GizmoDragEvent, GizmoMode, GizmoSpace, draw_and_interact_gizmos_with_helpers,
    project_world_to_screen, screen_to_world_ray,
};
use crate::runtime_bridge;
use egui::{
    Align, Align2, Area, Color32, CornerRadius, CursorIcon, FontId, Id, Key, Layout, Order,
    PointerButton, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use glam::{Mat4, Vec3};
use studio_cinematics::{AspectRatioGuide, PostFxPreset, PostFxStack};
use studio_gameplay::{
    DEFAULT_INTERACTION_COLOR_RGB, DoomEndAction, DoomMenuAction, DoomPhase, DungeonsPhase,
    DungeonsUiAction, FishingMenuAction, FishingPhase, HorrorPhase, HorrorUiAction, InteractionKind,
    MenuButtonAction, RpgCommand, SideScrollerPhase, SideScrollerUiAction, SimsUiAction,
    StyledDialogueAction, SurferBustedAction, SurferMenuAction, SurferPhase, SurvivorsPhase,
    SurvivorsUiAction, TextStylePreset, WheelieUiAction, WorldInteraction, draw_custom_hud_overlay,
    draw_doom_end_overlay, draw_doom_hud_and_weapon_overlay, draw_doom_menu_overlay,
    draw_dungeons_camp_shop_overlay, draw_dungeons_controls_overlay, draw_dungeons_end_overlay,
    draw_dungeons_floating_numbers, draw_dungeons_hero_select_overlay, draw_dungeons_hud_overlay,
    draw_dungeons_inventory_overlay, draw_dungeons_title_overlay, draw_dungeons_world_labels,
    draw_fishing_hud_overlay, draw_fishing_menu_overlay, draw_horror_ending_overlay,
    draw_horror_hud_overlay, draw_horror_title_overlay, draw_interaction_prompt,
    draw_inventory_overlay, draw_main_menu_overlay, draw_quest_tracker_hud, draw_shop_overlay,
    draw_sidescroller_end_overlay, draw_sidescroller_hud_overlay, draw_sidescroller_menu_overlay,
    draw_sims_hud_overlay, draw_sims_pie_menu_overlay, draw_sims_title_overlay,
    draw_sims_world_labels, draw_stat_bars_hud, draw_styled_typewriter_box,
    draw_surfer_busted_overlay, draw_surfer_hud_overlay, draw_surfer_menu_overlay,
    draw_survivors_chest_reward_overlay, draw_survivors_floating_numbers,
    draw_survivors_gameover_overlay, draw_survivors_hud_overlay, draw_survivors_levelup_overlay,
    draw_survivors_pause_overlay, draw_survivors_title_overlay, draw_survivors_world_labels,
    draw_title_card_overlay, draw_toasts, draw_wheelie_hud_overlay, draw_world_speech_bubble,
};
use studio_logic::{DialogueView, LogicEvent};
use studio_timeline::BoneId;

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

    // 1. Calm 24px per-viewport header bar (omitted only in fullscreen standalone mode)
    if !state.standalone_mode {
        draw_viewport_header(state, ui, vp_id);
    }

    // 1b. In `Animate` workspace sub-modes (`Clip Studio` or `Moveset`), swap the primary viewport
    //     canvas cleanly for the dedicated GPU Animation Stage while keeping Outliner, Dope Sheet,
    //     Inspector, and Pose Library around it!
    if vp_id == PRIMARY_VIEWPORT_ID
        && !state.standalone_mode
        && !state.is_playing_experience()
        && state.workspace == Workspace::Animate
        && state.anim_stage.mode != AnimateStageMode::Scene
    {
        let dt = ui.input(|i| i.stable_dt.clamp(0.0, 0.1));
        super::clip_studio::draw_anim_stage_workspace(ui, state, dt);
        return;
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

    // 4-9. Interactive overlays, gizmos, camera navigation, and experience/play HUDs
    draw_viewport_slot_body(
        state,
        ui,
        vp_id,
        rect,
        &response,
        camera_binding,
        show_gizmos,
    );

    // 10. Unmistakable Play-in-Editor glowing emerald frame border (omitted in Standalone Mode!)
    //     or subtle multi-viewport focus indicator in Editor Mode.
    let in_play = state.is_playing_experience();
    let is_playing_vp = is_playing_in_editor_viewport(state, vp_id, camera_binding);
    if is_playing_vp {
        draw_pie_frame_border(ui.painter(), rect);
    } else if !in_play && !state.standalone_mode && state.viewports.len() > 1 {
        let is_active = state.active_viewport_id == vp_id;
        let border = if is_active {
            Stroke::new(1.5, theme::ACCENT_BLUE)
        } else {
            Stroke::new(1.0, theme::BORDER_SUBTLE)
        };
        ui.painter()
            .rect_stroke(rect, 0.0, border, StrokeKind::Inside);
    }
}

/// Returns `true` when `vp_id` is actively displaying Play-in-Editor inside a docked viewport
/// (always `false` in borderless Standalone Mode).
fn is_playing_in_editor_viewport(
    state: &StudioState,
    vp_id: ViewportId,
    camera_binding: ViewportCameraBinding,
) -> bool {
    state.is_playing_experience()
        && !state.standalone_mode
        && (vp_id == PRIMARY_VIEWPORT_ID
            || camera_binding == ViewportCameraBinding::LiveMinecraftPlayer)
}

/// Paints the UE5/Unity-grade 2px glowing emerald frame border around a playing docked viewport.
fn draw_pie_frame_border(painter: &egui::Painter, rect: Rect) {
    let inner_glow = Color32::from_rgba_unmultiplied(88, 192, 62, 55);
    painter.rect_stroke(
        rect.shrink(2.0),
        0.0,
        Stroke::new(3.5, inner_glow),
        StrokeKind::Inside,
    );
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(2.0, theme::ACCENT_GREEN),
        StrokeKind::Inside,
    );
}

fn draw_viewport_slot_body(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    vp_id: ViewportId,
    rect: Rect,
    response: &egui::Response,
    camera_binding: ViewportCameraBinding,
    show_gizmos: bool,
) {
    let is_active = state.active_viewport_id == vp_id;
    let in_play = state.is_playing_experience();
    let owns_story_overlays =
        vp_id == PRIMARY_VIEWPORT_ID || (is_active && !state.open_viewport_ids().contains(&PRIMARY_VIEWPORT_ID));
    let aspect = (rect.width() / rect.height().max(1.0)).max(0.01);
    let (mut view_proj, _) = state
        .viewport(vp_id)
        .unwrap_or_else(|| state.primary_viewport())
        .view_proj(&state.sequence, &state.telemetry, aspect);
    let mut dungeons_view_proj: Option<Mat4> = None;
    if state.dungeons_active && in_play && owns_story_overlays {
        let cam = state.dungeons_engine.camera_pose(
            state.engine_overrides.iso_yaw_deg,
            state.engine_overrides.iso_pitch_deg,
            state.engine_overrides.iso_distance,
            state.engine_overrides.iso_fov_deg,
            state.dungeons_engine.menu_time_s,
        );
        let view = Mat4::look_at_rh(cam.position, cam.target, Vec3::Y);
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect.max(0.01), 0.05, 512.0);
        view_proj = proj * view;
        dungeons_view_proj = Some(view_proj);
    }
    let mut survivors_view_proj: Option<Mat4> = None;
    if state.survivors_active && in_play && owns_story_overlays {
        let cam = state.survivors_engine.camera_pose(
            state.engine_overrides.iso_yaw_deg,
            state.engine_overrides.iso_pitch_deg,
            state.engine_overrides.iso_distance,
            state.engine_overrides.iso_fov_deg,
            state.survivors_engine.menu_time_s,
        );
        let view = Mat4::look_at_rh(cam.position, cam.target, Vec3::Y);
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect.max(0.01), 0.05, 512.0);
        view_proj = proj * view;
        survivors_view_proj = Some(view_proj);
    }
    let mut sims_view_proj: Option<Mat4> = None;
    if state.sims_active && in_play && owns_story_overlays {
        let cam = state.sims_engine.camera_pose();
        let view = Mat4::look_at_rh(cam.position, cam.target, Vec3::Y);
        let proj = Mat4::perspective_rh(cam.fov_deg.to_radians(), aspect.max(0.01), 0.05, 512.0);
        view_proj = proj * view;
        sims_view_proj = Some(view_proj);
    }

    // 3b. Cinematic 3D-projected volumetric spotlight god-ray beam for "The Sign in the Dark"
    //     Shot 4 (renders smoothly across Vanilla AND Iris/Complementary shader packs, clipped
    //     strictly inside the active cinema letterbox aperture!).
    if state.cave_fall_active
        && state.sequence.current_time >= state.cave_fall_break_time
        && state.sequence.current_time >= 6.79
    {
        draw_cave_fall_volumetric_spotlight(state, ui.painter(), rect, view_proj);
    }

    // 4. Floating Editor overlays (tool rail, hotbar, axis gizmo, status pill)
    let mut overlay = draw_viewport_overlays(state, ui, rect, vp_id);

    // 4b. Unity Spark-inspired AI Chat Workspace floating pills (bottom-left activity + bottom-center transport/snap)
    if state.workspace == Workspace::AiChat
        && !in_play
        && vp_id == PRIMARY_VIEWPORT_ID
        && !state.standalone_mode
        && !state.show_main_menu
    {
        let spark_overlay = draw_ai_chat_viewport_pills(state, ui.ctx(), rect);
        overlay.consumed_pointer |= spark_overlay.consumed_pointer;
        overlay.hovered_overlay |= spark_overlay.hovered_overlay;
    }

    // 5. Update hover focus & world ray for `studio-engine` input routing & raycasting
    let raw_pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
    let auto_snap_over_rect =
        state.auto_snap.is_active() && raw_pointer_pos.is_some_and(|p| rect.contains(p));
    if (response.hovered() || auto_snap_over_rect) && !overlay.hovered_overlay {
        state.active_viewport_hovered = true;
        if let Some(hover_pos) = response.hover_pos().or(raw_pointer_pos) {
            let (ro, rd) = screen_to_world_ray(view_proj, rect, hover_pos);
            state.viewport_hover_ray = Some((vp_id, ro, rd));
        }
    }

    let dialogue_open = state.has_open_dialogue();
    let menu_open = state.show_main_menu;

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

    // 5c. PINE HOLLOW (First-Person Horror Adventure Overlays — Minimalist Minecraft-Font UI)
    if state.horror_active && in_play && owns_story_overlays {
        let mc_font = Some(&state.mc_default_bitmap_font);
        match state.horror_engine.phase {
            HorrorPhase::TitleMenu => {
                if let Some(action) =
                    draw_horror_title_overlay(ui, rect, &mut state.horror_engine, mc_font)
                {
                    match action {
                        HorrorUiAction::StartGame | HorrorUiAction::RestartGame => {
                            state.show_main_menu = false;
                            state.pending_commands.push(StudioCommand::StartHorrorRun);
                        }
                        HorrorUiAction::ExploreInEditor | HorrorUiAction::ReturnToStudio => {
                            state.show_main_menu = false;
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
            HorrorPhase::Ending => {
                if let Some(action) =
                    draw_horror_ending_overlay(ui, rect, &state.horror_engine, mc_font)
                {
                    match action {
                        HorrorUiAction::StartGame | HorrorUiAction::RestartGame => {
                            state.pending_commands.push(StudioCommand::RestartHorrorRun);
                        }
                        HorrorUiAction::ExploreInEditor | HorrorUiAction::ReturnToStudio => {
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
            _ => {
                if rect.width() >= 260.0 && rect.height() >= 160.0 {
                    draw_horror_hud_overlay(ui, rect, &state.horror_engine, mc_font);
                }
                return;
            }
        }
    }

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

    // 5d. Riverfront Fishing (Stardew Valley-Style Overlays — Menu, Boat Intro, Cast/Reel Bar, Catch Card)
    if state.fishing_active && in_play && owns_story_overlays {
        match state.fishing_engine.phase {
            FishingPhase::TitleMenu => {
                if let Some(action) = draw_fishing_menu_overlay(ui, rect, &state.fishing_engine) {
                    match action {
                        FishingMenuAction::StartFishing => {
                            state.show_main_menu = false;
                            state.pending_commands.push(StudioCommand::StartFishingRun);
                        }
                        FishingMenuAction::ReturnToEditor => {
                            state.show_main_menu = false;
                            state.exit_play_mode();
                        }
                    }
                }
                return;
            }
            _ => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    draw_fishing_hud_overlay(ui, rect, &state.fishing_engine);
                }
                return;
            }
        }
    }

    // 5d-2. Emerald Kingdom 2D Orthographic Side-Scroller Overlays (Title Menu, Mario HUD & Course Clear)
    if state.sidescroller_active && in_play && owns_story_overlays {
        let retro_crt_on = state.cinematics.postfx.enabled
            && (state.cinematics.postfx.fisheye_curvature > 0.05
                || state.cinematics.postfx.crt_scanlines > 0.05
                || state.cinematics.postfx.preset == PostFxPreset::RetroCrt
                || state.cinematics.postfx.preset == PostFxPreset::FisheyeArcade);
        let ortho_on = state.engine_overrides.sidescroller_orthographic;
        let act = match state.sidescroller_engine.phase {
            SideScrollerPhase::TitleMenu => draw_sidescroller_menu_overlay(
                ui,
                rect,
                &state.sidescroller_engine,
                retro_crt_on,
                ortho_on,
            ),
            SideScrollerPhase::Playing | SideScrollerPhase::FlagpoleSlide => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    draw_sidescroller_hud_overlay(
                        ui,
                        rect,
                        &state.sidescroller_engine,
                        retro_crt_on,
                        ortho_on,
                    )
                } else {
                    SideScrollerUiAction::None
                }
            }
            SideScrollerPhase::CourseClear | SideScrollerPhase::GameOver => {
                let _ = draw_sidescroller_hud_overlay(
                    ui,
                    rect,
                    &state.sidescroller_engine,
                    retro_crt_on,
                    ortho_on,
                );
                draw_sidescroller_end_overlay(
                    ui,
                    rect,
                    &state.sidescroller_engine,
                    state.standalone_mode,
                )
            }
        };
        match act {
            SideScrollerUiAction::None => {}
            SideScrollerUiAction::StartGame => {
                state.show_main_menu = false;
                state.pending_commands.push(StudioCommand::StartSideScrollerRun);
            }
            SideScrollerUiAction::RestartLevel => {
                state.show_main_menu = false;
                state
                    .pending_commands
                    .push(StudioCommand::RestartSideScrollerRun);
            }
            SideScrollerUiAction::ToggleRetroCrt => {
                state.engine_overrides.cinematics_fx = true;
                if retro_crt_on {
                    state.cinematics.postfx = PostFxStack::from_preset(PostFxPreset::Clean);
                    state.status_message = "Visual Style: Clean (Retro CRT OFF)".to_string();
                } else {
                    state.cinematics.postfx = PostFxStack::from_preset(PostFxPreset::RetroCrt);
                    state.status_message =
                        "Visual Style: Retro CRT (Fisheye + Scanlines + Phosphor + Analog Noise)"
                            .to_string();
                }
            }
            SideScrollerUiAction::ToggleOrthoProjection => {
                state.engine_overrides.sidescroller_orthographic = !ortho_on;
                state.status_message = if state.engine_overrides.sidescroller_orthographic {
                    "Camera: True Orthographic 2D Side-Scroller".to_string()
                } else {
                    "Camera: 2.5D Perspective Side-Scroller (Shader Pack)".to_string()
                };
            }
            SideScrollerUiAction::BackToEditor => {
                state.exit_play_mode();
            }
        }
        return;
    }

    // 5d-3. Minecraft Dungeons — Creeper Woods (Isometric ARPG Overlays, Hero Selector & World Labels)
    if state.dungeons_active && in_play && owns_story_overlays {
        let prev_phase = state.dungeons_engine.phase;
        if prev_phase != DungeonsPhase::InventoryOpen {
            state.dungeons_hero_preview_request = None;
        }
        let dungeons_action = match prev_phase {
            DungeonsPhase::TitleMenu => {
                draw_dungeons_title_overlay(ui, rect, &state.dungeons_engine)
            }
            DungeonsPhase::HeroSelect => {
                // HeroSelect renders the live articulated 3D Hero directly in the Dark Forest Glade!
                draw_dungeons_hero_select_overlay(ui, rect, &state.dungeons_engine, None)
            }
            DungeonsPhase::Playing => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    if let Some(vp) = dungeons_view_proj {
                        draw_dungeons_world_labels(ui, rect, &state.dungeons_engine, vp);
                        draw_dungeons_floating_numbers(
                            ui.painter(),
                            rect,
                            &state.dungeons_engine,
                            |w| project_world_to_screen(vp, rect, w),
                        );
                    }
                    draw_dungeons_hud_overlay(ui, rect, &state.dungeons_engine)
                } else {
                    None
                }
            }
            DungeonsPhase::InventoryOpen => {
                state.dungeons_hero_preview_request = Some((
                    format!("actor:{}", state.dungeons_engine.config.hero_skin),
                    state.dungeons_engine.hero_preview_yaw,
                    0.14,
                ));
                draw_dungeons_inventory_overlay(
                    ui,
                    rect,
                    &state.dungeons_engine,
                    state.dungeons_hero_preview_texture,
                )
            }
            DungeonsPhase::CampShop { vendor } => {
                draw_dungeons_camp_shop_overlay(ui, rect, &state.dungeons_engine, vendor)
            }
            DungeonsPhase::ControlsModal => {
                draw_dungeons_controls_overlay(ui, rect, &state.dungeons_engine)
            }
            DungeonsPhase::Victory | DungeonsPhase::Defeat => {
                draw_dungeons_end_overlay(ui, rect, &state.dungeons_engine)
            }
        };
        if let Some(action) = dungeons_action {
            handle_dungeons_ui_action(state, action, prev_phase);
        }
        if state.standalone_mode && state.standalone_pause_open {
            draw_standalone_pause_overlay(state, ui, rect);
        }
        return;
    }

    // 5d-4. MCBOX Survivors — Overworld Horde (Isometric Wave Survival HUD, 3-Card Level-Up, Chests & World Labels)
    if state.survivors_active && in_play && owns_story_overlays {
        let phase = state.survivors_engine.phase;
        let action = match phase {
            SurvivorsPhase::TitleMenu => draw_survivors_title_overlay(
                ui,
                rect,
                &state.survivors_engine,
                &state.survivors_textures,
            ),
            SurvivorsPhase::Playing => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    if let Some(vp) = survivors_view_proj {
                        draw_survivors_world_labels(ui, rect, &state.survivors_engine, vp);
                        draw_survivors_floating_numbers(ui, rect, &state.survivors_engine, vp);
                    }
                    draw_survivors_hud_overlay(
                        ui,
                        rect,
                        &state.survivors_engine,
                        &state.survivors_textures,
                    )
                } else {
                    SurvivorsUiAction::None
                }
            }
            SurvivorsPhase::LevelUpChoice => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    let _ = draw_survivors_hud_overlay(
                        ui,
                        rect,
                        &state.survivors_engine,
                        &state.survivors_textures,
                    );
                }
                draw_survivors_levelup_overlay(
                    ui,
                    rect,
                    &state.survivors_engine,
                    &state.survivors_textures,
                )
            }
            SurvivorsPhase::ChestReward => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    let _ = draw_survivors_hud_overlay(
                        ui,
                        rect,
                        &state.survivors_engine,
                        &state.survivors_textures,
                    );
                }
                draw_survivors_chest_reward_overlay(
                    ui,
                    rect,
                    &state.survivors_engine,
                    &state.survivors_textures,
                )
            }
            SurvivorsPhase::Paused => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    let _ = draw_survivors_hud_overlay(
                        ui,
                        rect,
                        &state.survivors_engine,
                        &state.survivors_textures,
                    );
                }
                draw_survivors_pause_overlay(ui, rect, &state.survivors_engine)
            }
            SurvivorsPhase::GameOver => {
                if rect.width() >= 280.0 && rect.height() >= 180.0 {
                    let _ = draw_survivors_hud_overlay(
                        ui,
                        rect,
                        &state.survivors_engine,
                        &state.survivors_textures,
                    );
                }
                draw_survivors_gameover_overlay(
                    ui,
                    rect,
                    &state.survivors_engine,
                    &state.survivors_textures,
                )
            }
        };
        if action != SurvivorsUiAction::None {
            let ev = state.survivors_engine.apply_ui_action(action);
            state.pending_survivors_sounds.extend(ev.sounds);
            state.pending_survivors_block_edits.extend(ev.block_edits);
        }
        if state.standalone_mode && state.standalone_pause_open {
            draw_standalone_pause_overlay(state, ui, rect);
        }
        return;
    }

    // 5d-5. BlockSims — Suburban Life (Frosted Sims 4 HUD, World Labels & Reactive Radial Pie Menu)
    if state.sims_active && in_play && owns_story_overlays {
        if !state.sims_engine.started {
            let action = draw_sims_title_overlay(
                ui,
                rect,
                &state.sims_engine,
                &state.sims_textures,
            );
            if action != SimsUiAction::None {
                let ev = state.sims_engine.apply_ui_action(action);
                state.pending_sims_block_edits.extend(ev.block_edits);
                state.pending_sims_sounds.extend(ev.sounds);
            }
        } else {
            if rect.width() >= 280.0 && rect.height() >= 180.0 {
                if let Some(vp) = sims_view_proj {
                    draw_sims_world_labels(ui, rect, &state.sims_engine, vp);
                }
                let hud_action = draw_sims_hud_overlay(
                    ui,
                    rect,
                    &state.sims_engine,
                    &state.sims_textures,
                );
                let pie_action = draw_sims_pie_menu_overlay(
                    ui,
                    rect,
                    &state.sims_engine,
                    &state.sims_textures,
                );
                if pie_action != SimsUiAction::None {
                    let ev = state.sims_engine.apply_ui_action(pie_action);
                    state.pending_sims_block_edits.extend(ev.block_edits);
                    state.pending_sims_sounds.extend(ev.sounds);
                }
                if hud_action != SimsUiAction::None {
                    let ev = state.sims_engine.apply_ui_action(hud_action);
                    state.pending_sims_block_edits.extend(ev.block_edits);
                    state.pending_sims_sounds.extend(ev.sounds);
                }
            }
        }
        if state.standalone_mode && state.standalone_pause_open {
            draw_standalone_pause_overlay(state, ui, rect);
        }
        return;
    }

    // 5d-6. MCBOX Wheelie — Sky Balance (Curved Navy Balance Gauge, Checkpoint Toast & Reactive Victory Card)
    if state.wheelie_active && in_play && owns_story_overlays {
        if rect.width() >= 280.0 && rect.height() >= 180.0 {
            let action = draw_wheelie_hud_overlay(ui, rect, &state.wheelie_engine);
            if action != WheelieUiAction::None {
                let ev = state.wheelie_engine.apply_ui_action(action);
                state.pending_wheelie_sounds.extend(ev.sounds);
            }
        }
        if state.standalone_mode && state.standalone_pause_open {
            draw_standalone_pause_overlay(state, ui, rect);
        }
        return;
    }

    // 5e. Aspect Ratio Safe-Frame Guides in Editor Mode (16:9, 9:16 Vertical, 1:1, 4:3, 2.39:1)
    if !in_play && state.cinematics.lens.aspect_guide != AspectRatioGuide::Free {
        draw_aspect_ratio_guide_overlay(ui.painter(), rect, state.cinematics.lens.aspect_guide);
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
    let show_found_footage = state.custom_gameplay.found_footage_hud
        && owns_story_overlays
        && !state.horror_active
        && (in_play
            || state.sequence.playing
            || camera_binding == ViewportCameraBinding::DirectorTimeline)
        && rect.width() >= 320.0
        && rect.height() >= 180.0;
    if show_found_footage {
        draw_found_footage_hud_overlay(ui.painter(), rect, state);
    }
    if in_play {
        if owns_story_overlays {
            if !show_found_footage
                && state.engine_overrides.should_draw_custom_hud()
                && rect.width() >= 320.0
                && rect.height() >= 180.0
            {
                draw_custom_hud_overlay(ui.painter(), rect, &state.ui_config.hud);
            }

            if !dialogue_open
                && state.speech_bubble.is_none()
                && let Some(prompt) = state.active_interaction_prompt.clone()
            {
                if state.in_game_font_mode.uses_bitmap_font()
                    && !state.mc_default_bitmap_font.is_empty()
                {
                    super::mod_overlays::draw_native_interaction_prompt(
                        state,
                        ui.painter(),
                        rect,
                        &prompt,
                    );
                } else {
                    draw_interaction_prompt(ui, rect, &prompt);
                }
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
        let is_sculpting = state.voxel.is_sculpting();

        // Smart Context-Aware Auto-Snap (Workbench drag-and-drop OR click-to-equip/place)
        let auto_snap_consumed = if state.auto_snap.is_active()
            && !dialogue_open
            && !popup_blocking
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
        {
            handle_viewport_auto_snap(
                state,
                ui,
                rect,
                response,
                view_proj,
                raw_pointer_pos,
                shift_held,
            )
        } else {
            false
        };

        let allow_click_pick = (!is_sculpting || alt_held) && !auto_snap_consumed;

        // Floating 3D Trigger Labels (WorldInteractions + Narrative TriggerZone) — clickable to select in 3D
        let trigger_label_consumed = if state.overlays.show_trigger_zone {
            let can_interact = allow_click_pick
                && !overlay.consumed_pointer
                && !overlay.hovered_overlay
                && !dialogue_open
                && !popup_blocking
                && !auto_snap_consumed
                && state.gizmo.dragging.is_none()
                && state.gizmo.hovered_axis.is_none();
            draw_and_interact_trigger_labels(
                state,
                ui,
                rect,
                response,
                view_proj,
                can_interact,
                shift_held,
            )
        } else {
            false
        };

        // 3D Selection Picking & Active Transform Gizmo ALWAYS work in Editor Mode (even when
        // decorative world helper overlays `show_gizmos` are hidden, e.g. in clean AI Chat or
        // cinematic showcases!). `show_gizmos` only toggles unselected world helper markers.
        let gizmo_consumed = if !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !dialogue_open
            && !popup_blocking
            && !auto_snap_consumed
        {
            draw_and_interact_gizmos_with_helpers(
                state,
                ui,
                rect,
                response,
                vp_id,
                allow_click_pick && !trigger_label_consumed,
                show_gizmos,
            )
        } else {
            false
        };

        // Drain 3D gizmo drag events into universal EditHistory!
        for ev in state.gizmo.take_drag_events() {
            match ev {
                GizmoDragEvent::Began(label) => state.begin_doc_edit(label),
                GizmoDragEvent::Committed(_) => {
                    state.commit_doc_edit();
                }
            }
        }

        // Middle-click Eyedropper in Sculpting Mode (MMB click without drag samples hovered block)
        if is_sculpting
            && !dialogue_open
            && !popup_blocking
            && !auto_snap_consumed
            && !gizmo_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && response.middle_clicked()
            && let Some(hit) = state.voxel.hovered
        {
            state
                .pending_commands
                .push(StudioCommand::VoxelEyedrop(hit.block));
        }

        // Primary-click Voxel Sculpting — ONLY fires when actively sculpting (NEVER in Select mode!)
        if is_sculpting
            && !dialogue_open
            && !popup_blocking
            && !auto_snap_consumed
            && !gizmo_consumed
            && !trigger_label_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && response.clicked_by(PointerButton::Primary)
            && let Some(hit) = state.voxel.hovered
        {
            state.apply_voxel_tool_at_hit(hit, shift_held, alt_held);
        }

        // Blender-style Box Select (Marquee Selection) on LMB drag in Select mode
        let can_start_box_select = !is_sculpting
            && !state.first_person_camera
            && !auto_snap_consumed
            && !gizmo_consumed
            && !trigger_label_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !popup_blocking
            && !dialogue_open
            && !alt_held;
        let box_select_consumed = handle_box_select_interaction(
            state,
            ui,
            vp_id,
            rect,
            response,
            view_proj,
            can_start_box_select,
            !is_sculpting
                && !state.first_person_camera
                && !dialogue_open
                && !popup_blocking
                && !auto_snap_consumed
                && !gizmo_consumed,
            shift_held,
        );

        if !gizmo_consumed
            && !auto_snap_consumed
            && !overlay.consumed_pointer
            && !overlay.hovered_overlay
            && !dialogue_open
            && !popup_blocking
        {
            let allow_primary_camera_drag =
                !box_select_consumed && (is_sculpting || alt_held || state.first_person_camera);
            handle_viewport_camera_navigation(
                state,
                vp_id,
                ui,
                rect,
                response,
                allow_primary_camera_drag,
            );
        }

        if is_active && !dialogue_open {
            draw_viewport_context_menu(state, ui, opened_context_menu_this_frame);
            crate::entity_library::draw_entity_library_modal(state, ui);
        }

        // Start-Here Creator Checklist: suppressed by default so the 3D scene stays 100% clean
        // on every showcase and new project; shown neatly as a compact dismissible corner card
        // ONLY when the user explicitly requests it via Help -> Show Start-Here Checklist.
        if vp_id == PRIMARY_VIEWPORT_ID {
            let init_id = Id::unique("studio_start_here_auto_suppressed");
            let initialized = ui
                .ctx()
                .data(|d| d.get_temp::<bool>(init_id).unwrap_or(false));
            if !initialized {
                ui.ctx().data_mut(|d| d.insert_temp(init_id, true));
                state.start_here_dismissed = true;
            }
            if !state.start_here_dismissed
                && !state.surfer_active
                && !state.doom_active
                && !state.fishing_active
                && !state.sidescroller_active
                && !state.dungeons_active
                && !state.survivors_active
                && !state.sims_active
                && !state.wheelie_active
            {
                draw_start_here_checklist(state, ui, rect, camera_binding);
            }
        }
    }

    // 7b. V8 Data-Driven RPG Pixel-Art HUD, Interactive Inventory/Shop Overlays & Cutscene Letterbox
    if owns_story_overlays {
        if let Some(frame) = state.last_cutscene_frame.clone() {
            draw_cutscene_letterbox_overlay(ui.painter(), rect, frame.letterbox, frame.fade);
        }

        if in_play
            && !state.surfer_active
            && !state.doom_active
            && !state.fishing_active
            && !state.sidescroller_active
            && !state.dungeons_active
            && !state.survivors_active
            && !state.sims_active
            && !state.wheelie_active
        {
            let mut deferred_rpg_cmd: Option<RpgCommand> = None;
            if let Some(sess) = &state.rpg_session {
                let project = &state.rpg_project;
                if !state.cutscene.is_active() {
                    draw_stat_bars_hud(ui.painter(), rect, project, &sess.player);
                    let quest_lines = sess.quests.tracked_hud_lines(&project.quests);
                    draw_quest_tracker_hud(ui.painter(), rect, &quest_lines);
                }
                if !state.rpg_toasts.is_empty() {
                    draw_toasts(ui.painter(), rect, &state.rpg_toasts);
                }
                if state.rpg_inventory_open
                    && let Some(used_item) = draw_inventory_overlay(ui, rect, project, &sess.inventory)
                {
                    deferred_rpg_cmd = Some(RpgCommand::UseItem { item: used_item });
                }
                if let Some(shop_id) = state.rpg_active_shop.as_deref()
                    && let Some(live_shop) = sess.shop_with_live_stock(project, shop_id)
                    && let Some(offer_idx) = draw_shop_overlay(
                        ui,
                        rect,
                        &live_shop,
                        project,
                        &sess.inventory,
                        &sess.player,
                    )
                {
                    deferred_rpg_cmd = Some(RpgCommand::Buy {
                        shop: shop_id.to_string(),
                        offer: offer_idx,
                    });
                }
            }
            if let Some(cmd) = deferred_rpg_cmd {
                runtime_bridge::apply_rpg_command(state, cmd);
                runtime_bridge::drain_signal_bus(state);
            }
        } else if !in_play {
            let mut deferred_buy: Option<RpgCommand> = None;
            if let Some(shop_id) = state.rpg_active_shop.as_deref()
                && let Some(sess) = &state.rpg_session
                && let Some(live_shop) = sess.shop_with_live_stock(&state.rpg_project, shop_id)
                && let Some(offer_idx) = draw_shop_overlay(
                    ui,
                    rect,
                    &live_shop,
                    &state.rpg_project,
                    &sess.inventory,
                    &sess.player,
                )
            {
                deferred_buy = Some(RpgCommand::Buy {
                    shop: shop_id.to_string(),
                    offer: offer_idx,
                });
            }
            if let Some(cmd) = deferred_buy {
                runtime_bridge::apply_rpg_command(state, cmd);
            }
        }
    }

    // 8. NarrativeCraft Speech Bubble, Cinematic Title Card, Subtitles & Dialogue Box
    if owns_story_overlays {
        if !dialogue_open && let Some(bubble) = state.speech_bubble.clone() {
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

        if let Some(passage) = state
            .dialogue_tree_runtime
            .active_passage(&state.dialogue_tree)
            .cloned()
        {
            let choices: Vec<String> = state
                .dialogue_tree_runtime
                .available_choices(&state.dialogue_tree)
                .into_iter()
                .map(|c| c.label.clone())
                .collect();
            let mut style = state.ui_config.text_style.clone();
            if let Some(preset_name) = &passage.text_preset_override
                && let Some(p) = TextStylePreset::from_name(preset_name)
            {
                style.apply_preset(p);
            }
            let revealed = state.dialogue_tree_runtime.revealed_char_count();
            match draw_styled_typewriter_box(
                ui,
                rect,
                &passage.speaker,
                &passage.text,
                revealed,
                &choices,
                &style,
                state.dialogue_time_s,
            ) {
                StyledDialogueAction::AdvanceOrComplete => {
                    state
                        .dialogue_tree_runtime
                        .advance_or_finish(&state.dialogue_tree);
                    let acts = state.dialogue_tree_runtime.drain_actions();
                    state.execute_narrative_actions(acts);
                }
                StyledDialogueAction::Choose(idx) => {
                    let acts = state
                        .dialogue_tree_runtime
                        .choose(&state.dialogue_tree, idx);
                    state.execute_narrative_actions(acts);
                    let more = state.dialogue_tree_runtime.drain_actions();
                    state.execute_narrative_actions(more);
                }
                StyledDialogueAction::Dismiss => {
                    state.dialogue_tree_runtime.stop();
                }
                StyledDialogueAction::None => {}
            }
        } else if let Some(view) = state.active_logic_dialogue.clone() {
            draw_logic_dialogue_overlay(state, ui, rect, &view, in_play);
        } else if let Some(node_idx) = state.active_dialogue_node
            && let Some(node) = state.sequence.trigger.dialogue.get(node_idx).cloned()
        {
            draw_legacy_dialogue_overlay(state, ui, rect, &node, in_play);
        }
    }

    // 9. Standalone Game Window Esc Pause Menu (clean game-only menu, zero Studio Editor chrome)
    if state.standalone_mode && state.standalone_pause_open && owns_story_overlays {
        draw_standalone_pause_overlay(state, ui, rect);
    }
}

fn handle_dungeons_ui_action(
    state: &mut StudioState,
    action: DungeonsUiAction,
    prev_phase: DungeonsPhase,
) {
    match action {
        DungeonsUiAction::StartRun => {
            state.show_main_menu = false;
            state.dungeons_engine.start_run();
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "trigger_chime".to_string(),
                volume: 0.85,
            });
            state.status_message =
                "Minecraft Dungeons — Creeper Woods mission started!".to_string();
        }
        DungeonsUiAction::OpenInventory => {
            if matches!(prev_phase, DungeonsPhase::Victory | DungeonsPhase::Defeat) {
                state.dungeons_engine.return_to_camp();
            }
            state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::OpenInventory);
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.75,
            });
        }
        DungeonsUiAction::OpenHeroSelect => {
            state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::OpenHeroSelect);
            state.dungeons_hero_preview_texture = None;
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.75,
            });
        }
        DungeonsUiAction::CloseModal => {
            state.dungeons_hero_preview_request = None;
            if prev_phase == DungeonsPhase::HeroSelect {
                state.dungeons_engine.phase = if state.dungeons_engine.elapsed_s <= 0.01 {
                    DungeonsPhase::TitleMenu
                } else {
                    DungeonsPhase::Playing
                };
            } else {
                state
                    .dungeons_engine
                    .apply_ui_action(DungeonsUiAction::CloseModal);
            }
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.70,
            });
        }
        DungeonsUiAction::EquipItem(idx) => {
            if state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::EquipItem(idx))
            {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "dialogue_confirm".to_string(),
                    volume: 0.85,
                });
                state.status_message = format!(
                    "Equipped gear — Power Level {}",
                    state.dungeons_engine.power_level()
                );
            }
        }
        DungeonsUiAction::SalvageItem(idx) => {
            if state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::SalvageItem(idx))
            {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "coin_pickup".to_string(),
                    volume: 0.85,
                });
                state.status_message = format!(
                    "Salvaged gear — {} Emeralds",
                    state.dungeons_engine.emeralds
                );
            }
        }
        DungeonsUiAction::EnchantItem(item_idx, ench_idx) => {
            if state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::EnchantItem(item_idx, ench_idx))
            {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "trigger_chime".to_string(),
                    volume: 0.90,
                });
                state.status_message = format!(
                    "Enchantment upgraded! ({} Enchantment Pts remaining)",
                    state.dungeons_engine.enchantment_points
                );
            }
        }
        DungeonsUiAction::BuyShopItem(idx) => {
            if state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::BuyShopItem(idx))
            {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "coin_pickup".to_string(),
                    volume: 0.85,
                });
                state.status_message = format!(
                    "Purchased gear from Village Merchant ({} Emeralds left)",
                    state.dungeons_engine.emeralds
                );
            }
        }
        DungeonsUiAction::UpgradeEquippedGear(slot) => {
            if state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::UpgradeEquippedGear(slot))
            {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "trigger_chime".to_string(),
                    volume: 0.90,
                });
                state.status_message = format!(
                    "Blacksmith forged {} — Power Level {}",
                    slot.label(),
                    state.dungeons_engine.power_level()
                );
            }
        }
        DungeonsUiAction::ResetRun => {
            state.show_main_menu = false;
            state.dungeons_hero_preview_request = None;
            state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::ResetRun);
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "trigger_chime".to_string(),
                volume: 0.85,
            });
            state.status_message = "Minecraft Dungeons — Run reset to Hero's Camp".to_string();
        }
        DungeonsUiAction::BackToEditor => {
            state.show_main_menu = false;
            state.dungeons_hero_preview_request = None;
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.75,
            });
            state.exit_play_mode();
        }
        DungeonsUiAction::ToggleControls => {
            state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::ToggleControls);
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.70,
            });
        }
        DungeonsUiAction::ToggleMinimap => {
            state
                .dungeons_engine
                .apply_ui_action(DungeonsUiAction::ToggleMinimap);
            state.sync_ui_studio_from_dungeons();
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.65,
            });
        }
        DungeonsUiAction::CycleHero(_) | DungeonsUiAction::SelectHeroSkin(_) => {
            if state.dungeons_engine.apply_ui_action(action) {
                state.dungeons_hero_preview_texture = None;
                let (_, hero_name, hero_title) = state.dungeons_engine.active_hero_info();
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "ui_click".to_string(),
                    volume: 0.75,
                });
                state.status_message = format!("Hero Selected: {hero_name} — {hero_title}");
            }
        }
        DungeonsUiAction::CycleMinimapCorner => {
            if state.dungeons_engine.apply_ui_action(action) {
                state.sync_ui_studio_from_dungeons();
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "ui_click".to_string(),
                    volume: 0.65,
                });
                state.status_message = format!(
                    "Dungeons Minimap: {}",
                    state.dungeons_engine.minimap_corner.label()
                );
            }
        }
        DungeonsUiAction::OpenUiDesigner => {
            state.show_main_menu = false;
            state.standalone_mode = false;
            state.standalone_pause_open = false;
            state.dungeons_hero_preview_request = None;
            state.exit_play_mode();
            state.forced_workspace = None;
            state.set_workspace(Workspace::Ui);
            state.focus_tab(super::StudioTab::UiCanvas);
            state.pending_commands.push(StudioCommand::PlaySound {
                sound: "ui_click".to_string(),
                volume: 0.75,
            });
            state.status_message = "Opened Visual UI & Menu Designer".to_string();
        }
        DungeonsUiAction::CycleDifficulty(_) => {
            if state.dungeons_engine.apply_ui_action(action) {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "ui_click".to_string(),
                    volume: 0.75,
                });
                state.status_message = format!(
                    "Difficulty: {}",
                    state.dungeons_engine.config.difficulty.label()
                );
            }
        }
        DungeonsUiAction::SelectInventoryCategory(_) | DungeonsUiAction::SelectInventorySlot(_) => {
            if state.dungeons_engine.apply_ui_action(action) {
                state.pending_commands.push(StudioCommand::PlaySound {
                    sound: "ui_click".to_string(),
                    volume: 0.60,
                });
            }
        }
        DungeonsUiAction::RotateHeroPreview(_) => {
            let _ = state.dungeons_engine.apply_ui_action(action);
        }
    }
}

fn draw_standalone_pause_overlay(state: &mut StudioState, ui: &mut egui::Ui, rect: Rect) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(8, 10, 14, 178));

    let card_w = 368.0f32.min((rect.width() - 40.0).max(260.0));
    let card_h = 372.0;
    let card_rect = Rect::from_center_size(rect.center(), Vec2::new(card_w, card_h));

    // Crisp Minecraft pixel-art dark stone modal border
    painter.rect_filled(card_rect, CornerRadius::ZERO, Color32::from_rgb(36, 36, 42));
    painter.rect_stroke(
        card_rect,
        CornerRadius::ZERO,
        Stroke::new(2.0, Color32::from_rgb(16, 12, 10)),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        card_rect.shrink(2.0),
        CornerRadius::ZERO,
        Stroke::new(2.0, Color32::from_rgb(92, 92, 104)),
        egui::StrokeKind::Inside,
    );

    Area::new(ui.scope_id().with("standalone_pause_menu_area"))
        .order(Order::Foreground)
        .fixed_pos(card_rect.min)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(card_rect.size());
            ui.set_max_size(card_rect.size());
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("GAME PAUSED")
                        .monospace()
                        .strong()
                        .size(18.0)
                        .color(Color32::from_rgb(252, 212, 68)),
                );
                ui.add_space(4.0);
                let title = if state.active_experience_name.trim().is_empty() {
                    state.sequence.name.as_str()
                } else {
                    state.active_experience_name.as_str()
                };
                ui.label(
                    RichText::new(title)
                        .monospace()
                        .size(12.0)
                        .color(Color32::from_rgb(196, 202, 214)),
                );
                ui.add_space(12.0);

                // Standalone Live Audio & Music Controls (controls Horizon Minecraft sound engine directly!)
                let mut master_muted = state.audio_muted;
                let mut master_pct = (state.audio_volume * 100.0).round();
                let mut music_pct = (state.game_audio_music * 100.0).round();
                let mut blocks_pct = (state.game_audio_blocks * 100.0).round();
                let mut ambient_pct = (state.game_audio_ambient * 100.0).round();
                let entities_val = state.game_audio_entities;
                let mut master_changed = false;
                let mut game_changed = false;

                egui::Frame::new()
                    .fill(Color32::from_rgb(26, 26, 32))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(68, 70, 82)))
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(card_w - 68.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("AUDIO & MUSIC")
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(Color32::from_rgb(214, 218, 228)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let m_lbl = if master_muted { "Unmute" } else { "Mute" };
                                if ui.small_button(m_lbl).clicked() {
                                    master_muted = !master_muted;
                                    master_changed = true;
                                }
                            });
                        });
                        if ui
                            .add(
                                egui::Slider::new(&mut master_pct, 0.0..=100.0)
                                    .step_by(1.0)
                                    .suffix("%")
                                    .text("Master"),
                            )
                            .changed()
                        {
                            if master_pct > 0.0 && master_muted {
                                master_muted = false;
                            }
                            master_changed = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut music_pct, 0.0..=100.0)
                                    .step_by(1.0)
                                    .suffix("%")
                                    .text("Music"),
                            )
                            .changed()
                        {
                            game_changed = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut blocks_pct, 0.0..=100.0)
                                    .step_by(1.0)
                                    .suffix("%")
                                    .text("Blocks/SFX"),
                            )
                            .changed()
                        {
                            game_changed = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut ambient_pct, 0.0..=100.0)
                                    .step_by(1.0)
                                    .suffix("%")
                                    .text("Ambient"),
                            )
                            .changed()
                        {
                            game_changed = true;
                        }
                    });

                if master_changed {
                    state.set_audio_config(master_muted, master_pct / 100.0);
                }
                if game_changed {
                    state.set_game_audio_categories(
                        music_pct / 100.0,
                        blocks_pct / 100.0,
                        ambient_pct / 100.0,
                        entities_val,
                    );
                }

                ui.add_space(12.0);

                let btn_size = Vec2::new(card_w - 48.0, 34.0);
                if ui
                    .add_sized(
                        btn_size,
                        egui::Button::new(
                            RichText::new("Resume Game")
                                .monospace()
                                .strong()
                                .size(13.0)
                                .color(Color32::from_rgb(15, 24, 14)),
                        )
                        .fill(theme::ACCENT_GREEN)
                        .stroke(Stroke::new(2.0, theme::ACCENT_GREEN_BRIGHT))
                        .corner_radius(CornerRadius::ZERO),
                    )
                    .clicked()
                {
                    state.standalone_pause_open = false;
                }
                ui.add_space(8.0);
                if ui
                    .add_sized(
                        btn_size,
                        egui::Button::new(
                            RichText::new("Restart Experience")
                                .monospace()
                                .strong()
                                .size(13.0)
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(56, 58, 66))
                        .stroke(Stroke::new(2.0, Color32::from_rgb(112, 114, 126)))
                        .corner_radius(CornerRadius::ZERO),
                    )
                    .clicked()
                {
                    state.standalone_pause_open = false;
                    if state.sidescroller_active {
                        state
                            .pending_commands
                            .push(StudioCommand::RestartSideScrollerRun);
                    } else if state.horror_active {
                        state.pending_commands.push(StudioCommand::RestartHorrorRun);
                    } else if state.dungeons_active {
                        state.dungeons_engine.reset_run();
                    } else if let Some(kind) = state.active_showcase {
                        state.pending_commands.push(StudioCommand::LaunchShowcase(kind));
                    } else {
                        state.exit_play_mode();
                        state.enter_play_mode();
                    }
                }
                ui.add_space(8.0);
                if ui
                    .add_sized(
                        btn_size,
                        egui::Button::new(
                            RichText::new("Quit Game")
                                .monospace()
                                .strong()
                                .size(13.0)
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(148, 42, 42))
                        .stroke(Stroke::new(2.0, theme::DANGER_RED))
                        .corner_radius(CornerRadius::ZERO),
                    )
                    .clicked()
                {
                    state.pending_commands.push(StudioCommand::QuitApplication);
                }
            });
        });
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
    let est_h = 340.0f32;
    let anchor_x = menu
        .screen_pos
        .x
        .clamp(screen.left() + 8.0, (screen.right() - menu_w - 8.0).max(screen.left() + 8.0));
    let anchor_y = menu
        .screen_pos
        .y
        .clamp(screen.top() + 8.0, (screen.bottom() - est_h - 8.0).max(screen.top() + 8.0));

    let mut close_after = false;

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
                            if theme::icon_button(
                                ui,
                                18.0,
                                false,
                                true,
                                "Close menu (Esc)",
                                theme::paint_close_x,
                            )
                            .clicked()
                            {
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

                    let max_h = (screen.height() - 40.0).clamp(260.0, 520.0);
                    egui::ScrollArea::vertical()
                        .id_salt("viewport_ctx_menu_scroll")
                        .max_height(max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;

                            // 1. Unified Quick Create Menu (Top 6 essentials + Creation Workbench)
                            let mut quick_out = UiOutcome::default();
                            workbench::draw_quick_create_menu(ui, state, pos, &mut quick_out);
                            let should_close = quick_out.created || quick_out.close_menu;
                            state.apply_ui_outcome(quick_out);
                            if should_close {
                                close_after = true;
                            }

                            ui.separator();

                            // 2. Viewport, Camera & Selection Actions
                            ui.small(
                                RichText::new("Viewport & Selection")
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
                            let snap_label = if state.gizmo.surface_snap_enabled {
                                "Surface Snap: ON"
                            } else {
                                "Surface Snap: OFF"
                            };
                            if menu_item(ui, snap_label) {
                                state.gizmo.surface_snap_enabled = !state.gizmo.surface_snap_enabled;
                                close_after = true;
                            }
                            if !matches!(state.selection, Selection::WorldStage) {
                                if menu_item(ui, "Duplicate Selected (Shift+D)") {
                                    state.duplicate_selected();
                                    close_after = true;
                                }
                                if menu_item(ui, "Delete Selected (Delete)") {
                                    state.delete_selected();
                                    close_after = true;
                                }
                            }
                        });
                });
        });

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

/// Calm 24px Godot/UE5 per-viewport header bar:
/// - In Play-in-Editor (`in_play && !standalone_mode`): deep emerald `BG_PLAY_HEADER` bar with
///   `PLAYING IN EDITOR` status pill and `"Shift+F5 Stop · Esc unlocks cursor"` hint.
/// - In Editor Mode: focus dot, Camera Binding selector (with vector `paint_chevron_down`),
///   primary-viewport Layout Switcher (`1x | Dual | Top+3D | Quad`), responsive center-right
///   Transform strip (`Move | Rot | Scale`, `World/Local`, `Snap`), and right-aligned `Gizmos`,
///   `FX`, and Camera Focus/Reset vector icon button.
fn draw_viewport_header(state: &mut StudioState, ui: &mut egui::Ui, vp_id: ViewportId) {
    let is_active = state.active_viewport_id == vp_id;
    let Some(slot_snapshot) = state.viewport(vp_id).cloned() else {
        return;
    };

    let in_play = state.is_playing_experience();
    let is_playing_vp = is_playing_in_editor_viewport(state, vp_id, slot_snapshot.camera_binding);

    if is_playing_vp {
        egui::Frame::new()
            .fill(theme::BG_PLAY_HEADER)
            .stroke(Stroke::new(1.0, theme::ACCENT_GREEN))
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.set_height(20.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let _ = theme::status_pill(ui, "PLAYING IN EDITOR", theme::PillTone::Success);

                    let avail = ui.available_width();
                    if avail >= 190.0 {
                        ui.add(
                            egui::Label::new(
                                RichText::new("Shift+F5 Stop · Esc unlocks cursor")
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            )
                            .truncate(),
                        );
                    } else if avail >= 86.0 {
                        ui.add(
                            egui::Label::new(
                                RichText::new("Shift+F5 Stop")
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            )
                            .truncate(),
                        );
                    }

                    if ui.available_width() >= 66.0 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}x{}",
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
        return;
    }

    let mut new_binding = slot_snapshot.camera_binding;
    let mut show_gizmos = slot_snapshot.show_gizmos;
    let mut show_postfx = slot_snapshot.show_postfx;
    let mut clicked_focus = false;
    let mut reset_ortho = false;
    let mut focus_or_reset_camera: Option<bool> = None; // Some(force_reset_orbit)
    let mut requested_layout: Option<ViewportLayoutPreset> = None;
    let mut requested_transform_mode: Option<GizmoMode> = None;
    let mut toggle_gizmo_space = false;
    let mut toggle_surface_snap = false;
    let mut clear_axis_lock = false;
    let mut toggle_mirror_x = false;
    let mut toggle_mirror_z = false;
    let mut requested_open_tab: Option<StudioTab> = None;
    let mut requested_anim_stage_mode: Option<AnimateStageMode> = None;
    let is_animate_workspace = state.workspace == Workspace::Animate;
    let current_anim_stage_mode = state.anim_stage.mode;

    let open_tabs_snapshot: Vec<(StudioTab, bool)> = workspace::all_dockable_panels()
        .iter()
        .map(|&tab| (tab, state.dock_state.find_tab(&tab).is_some()))
        .collect();

    let current_layout = state.viewport_layout;
    let current_gizmo_mode = state.gizmo_mode;
    let is_sculpting = state.voxel.is_sculpting();
    let mirror_x_on = state.voxel.mirror_x;
    let mirror_z_on = state.voxel.mirror_z;
    let mirror_origin = state.voxel.mirror_origin;
    let active_axis_lock = state.gizmo.axis_lock;
    let current_space = state.gizmo.space;
    let surface_snap_on = state.gizmo.surface_snap_enabled;
    let aspect_guide = state.cinematics.lens.aspect_guide;
    let multi_vp = state.viewports.len() > 1;
    let shift_held = ui.input(|i| i.modifiers.shift);

    egui::Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(
            1.0,
            if is_active && multi_vp {
                theme::BORDER_STRONG
            } else {
                theme::BORDER_SUBTLE
            },
        ))
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.set_height(20.0);
            let header_w = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // Left 1: Active focus dot + optional viewport title
                let (dot_rect, dot_resp) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::click());
                ui.painter().circle_filled(
                    dot_rect.center(),
                    3.2,
                    if is_active {
                        theme::ACCENT_BLUE
                    } else {
                        theme::TEXT_MUTED
                    },
                );
                if dot_resp.clicked() {
                    clicked_focus = true;
                }

                if (multi_vp && header_w >= 260.0) || header_w >= 680.0 {
                    let title_resp = ui.add(
                        egui::Label::new(
                            RichText::new(&slot_snapshot.title)
                                .strong()
                                .size(11.0)
                                .color(if is_active {
                                    theme::TEXT_PRIMARY
                                } else {
                                    theme::TEXT_SECONDARY
                                }),
                        )
                        .sense(Sense::click()),
                    );
                    if title_resp.clicked() {
                        clicked_focus = true;
                    }
                }

                // Left 2: Camera binding dropdown pill with painted vector chevron (zero tofu)
                let cam_label = if header_w >= 280.0 {
                    new_binding.label()
                } else {
                    new_binding.short_label()
                };
                let cam_resp = draw_header_dropdown_chip(
                    ui,
                    ("vp_cam_btn", vp_id),
                    cam_label,
                    false,
                    "Switch camera source bound to this viewport",
                );
                egui::Popup::menu(&cam_resp).show(|ui| {
                    ui.set_min_width(126.0);
                    for binding in ViewportCameraBinding::ALL {
                        let selected = new_binding == binding;
                        if ui
                            .selectable_label(
                                selected,
                                RichText::new(binding.label()).size(11.5).color(if selected {
                                    Color32::WHITE
                                } else {
                                    theme::TEXT_PRIMARY
                                }),
                            )
                            .clicked()
                        {
                            new_binding = binding;
                            clicked_focus = true;
                            ui.close();
                        }
                    }
                });

                // Left 2b: Animate workspace segmented sub-mode switcher (`Scene | Clip Studio | Moveset`)
                if vp_id == PRIMARY_VIEWPORT_ID && !in_play && is_animate_workspace {
                    egui::Frame::new()
                        .fill(theme::BG_VOID)
                        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
                        .inner_margin(egui::Margin::symmetric(2, 1))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for mode in AnimateStageMode::ALL {
                                    let active = current_anim_stage_mode == mode;
                                    let accent = match mode {
                                        AnimateStageMode::Scene => HeaderPillAccent::Blue,
                                        AnimateStageMode::ClipStudio => HeaderPillAccent::Cyan,
                                        AnimateStageMode::Moveset => HeaderPillAccent::Amber,
                                    };
                                    if draw_header_pill_button(
                                        ui,
                                        mode.label(),
                                        16.0,
                                        active,
                                        accent,
                                        mode.short_hint(),
                                    )
                                    .clicked()
                                    {
                                        requested_anim_stage_mode = Some(mode);
                                        clicked_focus = true;
                                    }
                                }
                            });
                        });
                }

                // Left 3: Primary viewport compact Layout Switcher (1x | Dual | Top+3D | Quad)
                if vp_id == PRIMARY_VIEWPORT_ID && !in_play {
                    let use_inline_layout = header_w >= 540.0 && ui.available_width() >= 430.0;
                    if use_inline_layout {
                        egui::Frame::new()
                            .fill(theme::BG_VOID)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
                            .inner_margin(egui::Margin::symmetric(2, 1))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for preset in ViewportLayoutPreset::ALL {
                                        let active = current_layout == preset;
                                        if draw_header_pill_button(
                                            ui,
                                            layout_switcher_label(preset),
                                            16.0,
                                            active,
                                            HeaderPillAccent::Blue,
                                            preset.tooltip(),
                                        )
                                        .clicked()
                                        {
                                            requested_layout = Some(preset);
                                            clicked_focus = true;
                                        }
                                    }
                                });
                            });
                    } else if ui.available_width() >= 150.0 {
                        let lay_resp = draw_header_dropdown_chip(
                            ui,
                            ("vp_layout_btn", vp_id),
                            layout_switcher_label(current_layout),
                            current_layout != ViewportLayoutPreset::Single,
                            "Switch multi-viewport layout (1x / Dual / Top+3D / Quad)",
                        );
                        egui::Popup::menu(&lay_resp).show(|ui| {
                            ui.set_min_width(140.0);
                            for preset in ViewportLayoutPreset::ALL {
                                let selected = current_layout == preset;
                                if ui
                                    .selectable_label(
                                        selected,
                                        RichText::new(format!(
                                            "{}  -  {}",
                                            layout_switcher_label(preset),
                                            preset.label()
                                        ))
                                        .size(11.5),
                                    )
                                    .on_hover_text(preset.tooltip())
                                    .clicked()
                                {
                                    requested_layout = Some(preset);
                                    clicked_focus = true;
                                    ui.close();
                                }
                            }
                        });
                    }
                }

                // Ortho zoom quick-reset badge
                if new_binding.is_ortho()
                    && draw_header_pill_button(
                        ui,
                        &format!("{:.0}m", slot_snapshot.ortho_half_height),
                        18.0,
                        false,
                        HeaderPillAccent::Blue,
                        "Reset orthographic zoom to 16m",
                    )
                    .clicked()
                {
                    reset_ortho = true;
                    clicked_focus = true;
                }

                // Active axis-constraint badge (`Axis: X/Y/Z`) — clickable to clear
                if !in_play
                    && let Some(axis) = active_axis_lock
                    && ui.available_width() >= 110.0
                    && draw_axis_lock_header_badge(ui, axis).clicked()
                {
                    clear_axis_lock = true;
                    clicked_focus = true;
                }

                // Compact Mirror quick toggles (`M-X`, `M-Z`) while actively sculpting blocks
                if !in_play && is_sculpting && ui.available_width() >= 220.0 {
                    egui::Frame::new()
                        .fill(theme::BG_VOID)
                        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
                        .inner_margin(egui::Margin::symmetric(2, 1))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if draw_header_pill_button(
                                    ui,
                                    "M-X",
                                    16.0,
                                    mirror_x_on,
                                    HeaderPillAccent::Blue,
                                    &format!(
                                        "Mirror voxel edits across X (origin X={})",
                                        mirror_origin.x
                                    ),
                                )
                                .clicked()
                                {
                                    toggle_mirror_x = true;
                                    clicked_focus = true;
                                }
                                if draw_header_pill_button(
                                    ui,
                                    "M-Z",
                                    16.0,
                                    mirror_z_on,
                                    HeaderPillAccent::Blue,
                                    &format!(
                                        "Mirror voxel edits across Z (origin Z={})",
                                        mirror_origin.z
                                    ),
                                )
                                .clicked()
                                {
                                    toggle_mirror_z = true;
                                    clicked_focus = true;
                                }
                            });
                        });
                }

                // Compute remaining horizontal room so Center-Right & Right controls NEVER overflow
                let rem_w = ui.available_width();
                let is_persp_or_dir = matches!(
                    new_binding,
                    ViewportCameraBinding::EditorPerspective
                        | ViewportCameraBinding::DirectorTimeline
                );
                let show_transform_strip =
                    !in_play && is_persp_or_dir && header_w >= 580.0 && rem_w >= 368.0;
                let show_aspect_badge = !in_play
                    && aspect_guide != AspectRatioGuide::Free
                    && rem_w >= if show_transform_strip { 412.0 } else { 210.0 };

                // Right + Center-Right controls (right-to-left places rightmost controls first)
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    // Right 0: Unity Spark-inspired `+ Window` quick panel pop-open menu
                    if !in_play {
                        let win_label = if header_w >= 380.0 {
                            "+ Window"
                        } else {
                            "+ Win"
                        };
                        let win_resp = draw_header_dropdown_chip(
                            ui,
                            ("vp_add_window_btn", vp_id),
                            win_label,
                            false,
                            "Pop open any Studio panel in 1 click without leaving your flow",
                        );
                        egui::Popup::menu(&win_resp).show(|ui| {
                            ui.set_min_width(184.0);
                            let is_open = |t: StudioTab| -> bool {
                                open_tabs_snapshot
                                    .iter()
                                    .find_map(|&(tab, open)| (tab == t).then_some(open))
                                    .unwrap_or(false)
                            };
                            let sections: [(&str, &[StudioTab]); 6] = [
                                (
                                    "Creation & Assets",
                                    &[
                                        StudioTab::Workbench,
                                        StudioTab::BlockPalette,
                                        StudioTab::EntityLibrary,
                                        StudioTab::Schematics,
                                        StudioTab::SchematicStudio,
                                        StudioTab::AudioBrowser,
                                    ],
                                ),
                                (
                                    "Scene",
                                    &[StudioTab::Outliner, StudioTab::Inspector, StudioTab::AiChat],
                                ),
                                (
                                    "Animation & Cinematics",
                                    &[
                                        StudioTab::Timeline,
                                        StudioTab::GraphEditor,
                                        StudioTab::PoseLibrary,
                                        StudioTab::CameraInspector,
                                        StudioTab::CinematicsFx,
                                    ],
                                ),
                                (
                                    "Logic & Narrative",
                                    &[
                                        StudioTab::NodeGraph,
                                        StudioTab::DialogueTree,
                                        StudioTab::StoryScript,
                                        StudioTab::Scripting,
                                    ],
                                ),
                                (
                                    "Game & Playtest",
                                    &[
                                        StudioTab::GameData,
                                        StudioTab::Regions,
                                        StudioTab::GameRules,
                                        StudioTab::LiveVariables,
                                    ],
                                ),
                                (
                                    "UI Designer",
                                    &[
                                        StudioTab::UiMenuEditor,
                                        StudioTab::UiCanvas,
                                        StudioTab::UiInspector,
                                    ],
                                ),
                            ];
                            egui::ScrollArea::vertical()
                                .id_salt(("vp_add_window_scroll", vp_id))
                                .max_height(460.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (sec_idx, (heading, tabs)) in sections.into_iter().enumerate() {
                                        if sec_idx > 0 {
                                            ui.separator();
                                        }
                                        ui.label(
                                            RichText::new(heading)
                                                .size(10.0)
                                                .strong()
                                                .color(theme::TEXT_MUTED),
                                        );
                                        for &tab in tabs {
                                            let label = tab.panel_label();
                                            let open = is_open(tab);
                                            let row_txt = if open {
                                                RichText::new(format!("{label}  [open]"))
                                                    .size(11.5)
                                                    .color(Color32::from_rgb(142, 180, 232))
                                            } else {
                                                RichText::new(label)
                                                    .size(11.5)
                                                    .color(theme::TEXT_PRIMARY)
                                            };
                                            if ui.selectable_label(open, row_txt).clicked() {
                                                requested_open_tab = Some(tab);
                                                clicked_focus = true;
                                                ui.close();
                                            }
                                        }
                                    }
                                });
                        });
                    }

                    // Right 1: Camera Reset / Focus vector icon button
                    let focus_tip = if new_binding.is_ortho() {
                        "Focus selected object & reset orthographic zoom (16m)"
                    } else {
                        "Focus selected object (Shift+Click resets camera orbit & zoom)"
                    };
                    if theme::icon_button(
                        ui,
                        18.0,
                        false,
                        true,
                        focus_tip,
                        paint_camera_focus_icon,
                    )
                    .clicked()
                    {
                        focus_or_reset_camera = Some(shift_held);
                        clicked_focus = true;
                    }

                    // Right 2: PostFX toggle
                    if draw_header_pill_button(
                        ui,
                        "FX",
                        18.0,
                        show_postfx,
                        HeaderPillAccent::Blue,
                        "Toggle WGSL Cinema PostFX in this viewport",
                    )
                    .clicked()
                    {
                        show_postfx = !show_postfx;
                        clicked_focus = true;
                    }

                    // Right 3: Gizmos toggle
                    if draw_header_pill_button(
                        ui,
                        "Gizmos",
                        18.0,
                        show_gizmos,
                        HeaderPillAccent::Blue,
                        "Toggle 3D transform gizmos & overlays in this viewport",
                    )
                    .clicked()
                    {
                        show_gizmos = !show_gizmos;
                        clicked_focus = true;
                    }

                    // Optional Aspect Guide badge
                    if show_aspect_badge {
                        let _ = theme::status_pill(
                            ui,
                            aspect_guide.short_label(),
                            theme::PillTone::Warn,
                        );
                    }

                    // Center-Right: Compact Blender 4.2 Transform strip (Move | Rot | Scale, World/Local, Snap)
                    if show_transform_strip {
                        // Subtle 1px vertical separator
                        let (sep_rect, _) =
                            ui.allocate_exact_size(Vec2::new(4.0, 14.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(sep_rect.center().x, sep_rect.top() + 1.0),
                                Pos2::new(sep_rect.center().x, sep_rect.bottom() - 1.0),
                            ],
                            Stroke::new(1.0, theme::BORDER_SUBTLE),
                        );

                        // Surface Snap toggle
                        if draw_header_pill_button(
                            ui,
                            "Snap",
                            18.0,
                            surface_snap_on,
                            HeaderPillAccent::Blue,
                            "Toggle surface snap while dragging 3D objects",
                        )
                        .clicked()
                        {
                            toggle_surface_snap = true;
                            clicked_focus = true;
                        }

                        // World / Local coordinate space toggle
                        if draw_header_pill_button(
                            ui,
                            current_space.label(),
                            18.0,
                            current_space == GizmoSpace::Local,
                            HeaderPillAccent::Blue,
                            "Toggle gizmo coordinate space (World / Local)",
                        )
                        .clicked()
                        {
                            toggle_gizmo_space = true;
                            clicked_focus = true;
                        }

                        // Move | Rot | Scale segmented pill group (iterated in reverse inside
                        // right_to_left so visual left-to-right order is Move | Rot | Scale
                        // and the frame hugs tightly on the right without stretching across the gap)
                        egui::Frame::new()
                            .fill(theme::BG_VOID)
                            .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8))
                            .inner_margin(egui::Margin::symmetric(2, 1))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for (mode, short_lbl, tip) in [
                                    (GizmoMode::Scale, "Scale", "Scale gizmo (T / Alt+S)"),
                                    (GizmoMode::Rotate, "Rot", "Rotate gizmo (R)"),
                                    (GizmoMode::Translate, "Move", "Translate gizmo (G)"),
                                ] {
                                    let active = !is_sculpting && current_gizmo_mode == mode;
                                    if draw_header_pill_button(
                                        ui,
                                        short_lbl,
                                        16.0,
                                        active,
                                        HeaderPillAccent::Blue,
                                        tip,
                                    )
                                    .clicked()
                                    {
                                        requested_transform_mode = Some(mode);
                                        clicked_focus = true;
                                    }
                                }
                            });
                    }

                    // Muted resolution readout only when ample space remains
                    if ui.available_width() >= 76.0 {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{}x{}",
                                slot_snapshot.desired_size[0], slot_snapshot.desired_size[1]
                            ))
                            .monospace()
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                        );
                    }
                });
            });
        });

    if clicked_focus {
        state.active_viewport_id = vp_id;
    }
    if let Some(mode) = requested_transform_mode {
        state.set_transform_tool(mode);
    }
    if clear_axis_lock {
        state.gizmo.clear_axis_lock();
        state.status_message = "Axis constraint cleared".to_string();
    }
    if toggle_mirror_x {
        state.voxel.mirror_x = !state.voxel.mirror_x;
        state.status_message = format!(
            "Mirror X: {}",
            if state.voxel.mirror_x { "ON" } else { "OFF" }
        );
    }
    if toggle_mirror_z {
        state.voxel.mirror_z = !state.voxel.mirror_z;
        state.status_message = format!(
            "Mirror Z: {}",
            if state.voxel.mirror_z { "ON" } else { "OFF" }
        );
    }
    if toggle_gizmo_space {
        state.gizmo.space = state.gizmo.space.toggle();
        state.status_message = format!("Gizmo Space: {}", state.gizmo.space.label());
    }
    if toggle_surface_snap {
        state.gizmo.surface_snap_enabled = !state.gizmo.surface_snap_enabled;
        state.status_message = if state.gizmo.surface_snap_enabled {
            "Surface Snap: ON".to_string()
        } else {
            "Surface Snap: OFF".to_string()
        };
    }
    if let Some(mode) = requested_anim_stage_mode
        && state.anim_stage.mode != mode
    {
        state.anim_stage.mode = mode;
        state.anim_stage.frame_for_mode();
        state.status_message = format!("Animate stage -> {}", mode.label());
    }
    if let Some(preset) = requested_layout {
        state.apply_viewport_layout(preset);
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
    if let Some(force_reset) = focus_or_reset_camera {
        focus_or_reset_viewport_camera(state, vp_id, force_reset);
    }
    if let Some(tab) = requested_open_tab {
        super::toolbar::ensure_tab_open_and_focused(state, tab);
    }
}

/// Renders the Unity Spark-inspired bottom-left floating activity pill and bottom-center
/// transport/snapshot pill inside the primary 3D viewport while in `Workspace::AiChat`.
fn draw_ai_chat_viewport_pills(
    state: &mut StudioState,
    ctx: &egui::Context,
    rect: Rect,
) -> OverlayInteraction {
    let mut out = OverlayInteraction::default();
    if rect.width() < 260.0 || rect.height() < 120.0 {
        return out;
    }

    let pill_h = 28.0f32;
    let bottom_y = (rect.bottom() - pill_h - 10.0).max(rect.top() + 8.0);
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));

    // 1. Bottom-center compact floating transport & snapshot pill
    let dur = state.sequence.duration.max(0.1);
    let time_readout = format!("t = {:.1}s / {:.1}s", state.sequence.current_time, dur);
    let center_est_w = 236.0f32.min((rect.width() - 24.0).max(180.0));
    let center_pos = Pos2::new(
        (rect.center().x - center_est_w * 0.5).clamp(
            rect.left() + 8.0,
            (rect.right() - center_est_w - 8.0).max(rect.left() + 8.0),
        ),
        bottom_y,
    );

    let mut toggle_play = false;
    let mut scrub_delta_px = 0.0f32;
    let mut snap_clicked = false;
    let is_playing = state.sequence.playing;

    let center_area = Area::new(Id::unique("studio_ai_chat_vp_center_pill"))
        .order(Order::Foreground)
        .fixed_pos(center_pos)
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(20, 22, 28, 236))
                .stroke(Stroke::new(1.0, Color32::from_rgb(66, 72, 88)))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.set_height(pill_h - 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;

                        // Play / Pause vector icon button
                        let (play_rect, play_resp) =
                            ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::click());
                        if ui.is_rect_visible(play_rect) {
                            let hovered = play_resp.hovered();
                            let fill = if is_playing {
                                Color32::from_rgb(44, 72, 114)
                            } else if hovered {
                                Color32::from_rgb(48, 52, 64)
                            } else {
                                Color32::from_rgb(32, 35, 44)
                            };
                            let stroke = if is_playing {
                                Color32::from_rgb(106, 148, 212)
                            } else if hovered {
                                theme::BORDER_STRONG
                            } else {
                                Color32::from_rgb(56, 60, 74)
                            };
                            ui.painter().rect(
                                play_rect,
                                CornerRadius::same(10),
                                fill,
                                Stroke::new(1.0, stroke),
                                StrokeKind::Inside,
                            );
                            let icon_r = Rect::from_center_size(play_rect.center(), Vec2::splat(9.0));
                            if is_playing {
                                paint_pause_bars(ui.painter(), icon_r, Color32::WHITE);
                            } else {
                                theme::paint_play(
                                    ui.painter(),
                                    icon_r,
                                    if hovered {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_PRIMARY
                                    },
                                );
                            }
                        }
                        let play_tip = if is_playing {
                            "Pause timeline playback (Shift+Space)"
                        } else {
                            "Play timeline playback (Shift+Space)"
                        };
                        if play_resp.on_hover_text(play_tip).clicked() {
                            toggle_play = true;
                        }

                        // Monospace time / duration scrub readout (drag horizontally to scrub!)
                        let readout_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(&time_readout)
                                        .monospace()
                                        .size(11.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .sense(Sense::click_and_drag()),
                            )
                            .on_hover_text("Timeline playhead — drag horizontally to scrub");
                        if readout_resp.hovered() || readout_resp.dragged() {
                            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                        }
                        if readout_resp.dragged() {
                            scrub_delta_px += readout_resp.drag_delta().x;
                        }

                        // Subtle 1px divider
                        let (sep_r, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, 14.0), Sense::hover());
                        ui.painter().line_segment(
                            [sep_r.center_top(), sep_r.center_bottom()],
                            Stroke::new(1.0, Color32::from_rgb(54, 58, 70)),
                        );

                        // Snap camera icon button
                        let snap_font = FontId::proportional(11.0);
                        let snap_galley = ui.painter().layout_no_wrap(
                            "Snap".to_owned(),
                            snap_font,
                            Color32::PLACEHOLDER,
                        );
                        let (snap_rect, snap_resp) = ui.allocate_exact_size(
                            Vec2::new(snap_galley.size().x + 26.0, 20.0),
                            Sense::click(),
                        );
                        if ui.is_rect_visible(snap_rect) {
                            let hovered = snap_resp.hovered();
                            let fill = if hovered {
                                Color32::from_rgb(48, 52, 64)
                            } else {
                                Color32::from_rgb(32, 35, 44)
                            };
                            let stroke = if hovered {
                                Color32::from_rgb(106, 148, 212)
                            } else {
                                Color32::from_rgb(56, 60, 74)
                            };
                            let fg = if hovered {
                                Color32::WHITE
                            } else {
                                theme::TEXT_PRIMARY
                            };
                            ui.painter().rect(
                                snap_rect,
                                CornerRadius::same(10),
                                fill,
                                Stroke::new(1.0, stroke),
                                StrokeKind::Inside,
                            );
                            let cam_r = Rect::from_center_size(
                                Pos2::new(snap_rect.left() + 11.0, snap_rect.center().y),
                                Vec2::splat(11.0),
                            );
                            paint_snap_camera_icon(ui.painter(), cam_r, fg);
                            ui.painter().galley_with_override_text_color(
                                Pos2::new(
                                    snap_rect.left() + 20.0,
                                    snap_rect.center().y - snap_galley.size().y * 0.5,
                                ),
                                snap_galley,
                                fg,
                            );
                        }
                        if snap_resp
                            .on_hover_text("Capture 3D viewport snapshot into AI Chat")
                            .clicked()
                        {
                            snap_clicked = true;
                        }
                    });
                });
        });

    let center_rect = center_area.response.rect;
    if pointer_pos.is_some_and(|p| center_rect.contains(p)) {
        out.hovered_overlay = true;
        if ctx.input(|i| i.pointer.any_down() || i.pointer.any_pressed()) {
            out.consumed_pointer = true;
        }
    }

    if toggle_play {
        state.sequence.playing = !state.sequence.playing;
        out.consumed_pointer = true;
    }
    if scrub_delta_px.abs() > 0.0 {
        let dt_s = (scrub_delta_px as f64 / 180.0) * dur;
        state.sequence.current_time = (state.sequence.current_time + dt_s).clamp(0.0, dur);
        out.consumed_pointer = true;
    }
    if snap_clicked {
        state
            .acp_chat
            .pending_actions
            .push(AcpUiAction::CaptureViewportSnapshot);
        out.consumed_pointer = true;
    }

    // 2. Bottom-left subtle Unity Spark activity pill (only if enough room left of center pill)
    let left_avail_w = (center_rect.left() - 10.0) - (rect.left() + 12.0);
    if left_avail_w >= 110.0 {
        let activity_text = if !state.acp_chat.last_activity_pill.trim().is_empty() {
            state.acp_chat.last_activity_pill.trim().to_string()
        } else if state.acp_chat.bridge_listening {
            format!("ACP Bridge :{}  |  Ready", state.acp_chat.bridge_port)
        } else {
            format!("Local Director :{}  |  Ready", state.acp_chat.bridge_port)
        };
        let accent_border = if state.acp_chat.busy {
            theme::AMBER
        } else if state.acp_chat.bridge_listening {
            Color32::from_rgb(106, 148, 212)
        } else {
            Color32::from_rgb(168, 114, 72)
        };
        let spark_dot_col = if state.acp_chat.busy {
            theme::AMBER
        } else if state.acp_chat.bridge_listening {
            Color32::from_rgb(76, 184, 114)
        } else {
            Color32::from_rgb(232, 168, 92)
        };

        let left_pos = Pos2::new(rect.left() + 12.0, bottom_y);
        let max_pill_w = left_avail_w.min(280.0);
        let mut focus_chat = false;

        let left_area = Area::new(Id::unique("studio_ai_chat_vp_activity_pill"))
            .order(Order::Foreground)
            .fixed_pos(left_pos)
            .interactable(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(18, 20, 26, 232))
                    .stroke(Stroke::new(1.0, accent_border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::symmetric(9, 3))
                    .show(ui, |ui| {
                        ui.set_max_width((max_pill_w - 18.0).max(80.0));
                        ui.set_height(pill_h - 6.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (star_r, _) =
                                ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                            theme::paint_star_dot(ui.painter(), star_r, spark_dot_col);
                            let lbl_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(&activity_text)
                                        .size(11.0)
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .truncate()
                                .sense(Sense::click()),
                            );
                            if lbl_resp
                                .on_hover_text(format!(
                                    "{activity_text}\nClick to focus AI Chat panel"
                                ))
                                .clicked()
                            {
                                focus_chat = true;
                            }
                        });
                    });
            });

        if pointer_pos.is_some_and(|p| left_area.response.rect.contains(p)) {
            out.hovered_overlay = true;
            if ctx.input(|i| i.pointer.any_down() || i.pointer.any_pressed()) {
                out.consumed_pointer = true;
            }
        }
        if focus_chat {
            state.focus_tab(StudioTab::AiChat);
            out.consumed_pointer = true;
        }
    }

    out
}

/// Paints a crisp two-bar pure-vector pause icon inside `rect`.
fn paint_pause_bars(painter: &egui::Painter, rect: Rect, color: Color32) {
    let bar_w = (rect.width() * 0.28).max(2.0);
    let left_bar = Rect::from_min_max(
        Pos2::new(rect.left() + rect.width() * 0.14, rect.top() + 0.5),
        Pos2::new(rect.left() + rect.width() * 0.14 + bar_w, rect.bottom() - 0.5),
    );
    let right_bar = Rect::from_min_max(
        Pos2::new(rect.right() - rect.width() * 0.14 - bar_w, rect.top() + 0.5),
        Pos2::new(rect.right() - rect.width() * 0.14, rect.bottom() - 0.5),
    );
    painter.rect_filled(left_bar, CornerRadius::same(1), color);
    painter.rect_filled(right_bar, CornerRadius::same(1), color);
}

/// Paints a crisp pure-vector snapshot camera icon inside `rect`.
fn paint_snap_camera_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let st = Stroke::new(1.2, color);
    let body = Rect::from_min_max(
        Pos2::new(rect.left() + 0.5, rect.top() + rect.height() * 0.24),
        Pos2::new(rect.right() - 0.5, rect.bottom() - 0.5),
    );
    painter.rect_stroke(body, CornerRadius::same(2), st, StrokeKind::Inside);
    let hump = Rect::from_min_max(
        Pos2::new(rect.center().x - rect.width() * 0.20, rect.top() + 0.5),
        Pos2::new(rect.center().x + rect.width() * 0.20, body.top() + 1.0),
    );
    painter.rect_filled(hump, CornerRadius::same(1), color);
    painter.circle_stroke(body.center(), (body.height() * 0.27).max(1.8), st);
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
enum HeaderPillAccent {
    Green,
    Blue,
    Cyan,
    Amber,
}

fn layout_switcher_label(preset: ViewportLayoutPreset) -> &'static str {
    match preset {
        ViewportLayoutPreset::Single => "1x",
        ViewportLayoutPreset::DualEditorAndDirector => "Dual",
        ViewportLayoutPreset::DualEditorAndTopOrtho => "Top+3D",
        ViewportLayoutPreset::QuadView => "Quad",
    }
}

/// Clickable `Axis: X/Y/Z` indicator badge shown in the viewport header when an axis constraint is active.
fn draw_axis_lock_header_badge(
    ui: &mut egui::Ui,
    axis: crate::gizmo::GizmoAxis,
) -> egui::Response {
    let label = format!("Axis: {}", axis.label());
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label, font, Color32::PLACEHOLDER);
    let desired = Vec2::new((galley.size().x + 12.0).max(46.0), 18.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let axis_col = axis.color(false);
        let fill = if resp.hovered() {
            Color32::from_rgba_unmultiplied(axis_col.r(), axis_col.g(), axis_col.b(), 88)
        } else {
            Color32::from_rgba_unmultiplied(axis_col.r(), axis_col.g(), axis_col.b(), 54)
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, axis_col),
            StrokeKind::Inside,
        );
        let text_pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley_with_override_text_color(text_pos, galley, Color32::WHITE);
    }

    resp.on_hover_text("Active axis lock (press X/Y/Z again or click to clear)")
}

/// Compact pill toggle button calibrated for the 24px viewport header (zero overflow, crisp alignment).
fn draw_header_pill_button(
    ui: &mut egui::Ui,
    label: &str,
    height: f32,
    active: bool,
    accent: HeaderPillAccent,
    tooltip: &str,
) -> egui::Response {
    let font = FontId::proportional(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let pad_x = 5.5;
    let desired = Vec2::new((galley.size().x + pad_x * 2.0).max(20.0), height);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (fill, border, fg) = if active {
            match accent {
                HeaderPillAccent::Green => (
                    theme::ACCENT_GREEN_FILL,
                    theme::ACCENT_GREEN,
                    theme::ACCENT_GREEN_BRIGHT,
                ),
                HeaderPillAccent::Blue => (
                    theme::ACCENT_BLUE,
                    Color32::from_rgb(112, 156, 220),
                    Color32::WHITE,
                ),
                HeaderPillAccent::Cyan => (theme::CYAN_FILL, theme::CYAN, theme::CYAN),
                HeaderPillAccent::Amber => (theme::AMBER_FILL, theme::AMBER, theme::AMBER),
            }
        } else if hovered {
            (theme::BG_HOVER, theme::BORDER_STRONG, theme::TEXT_PRIMARY)
        } else {
            (theme::BG_SURFACE, theme::BORDER_SUBTLE, theme::TEXT_SECONDARY)
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let text_pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley_with_override_text_color(text_pos, galley, fg);
    }

    if !tooltip.is_empty() {
        resp = resp.on_hover_text(tooltip);
    }
    resp
}

/// Compact dropdown trigger pill with a pure-vector `paint_chevron_down` (zero Unicode tofu).
fn draw_header_dropdown_chip(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    accented: bool,
    tooltip: &str,
) -> egui::Response {
    ui.push_id(id_salt, |ui| {
        let font = FontId::proportional(10.5);
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
        let chevron_w = 10.0;
        let desired = Vec2::new((galley.size().x + chevron_w + 15.0).max(42.0), 18.0);
        let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());

        if ui.is_rect_visible(rect) {
            let hovered = resp.hovered();
            let (fill, border, text_col) = if accented {
                (theme::ACCENT_BLUE_FILL, theme::ACCENT_BLUE, Color32::WHITE)
            } else if hovered {
                (theme::BG_HOVER, theme::BORDER_STRONG, Color32::WHITE)
            } else {
                (theme::BG_SURFACE, theme::BORDER_SUBTLE, theme::TEXT_PRIMARY)
            };

            let painter = ui.painter();
            painter.rect(
                rect,
                CornerRadius::same(theme::CHIP_RADIUS_U8),
                fill,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
            let text_pos = Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5);
            painter.galley_with_override_text_color(text_pos, galley, text_col);

            let chev_rect = Rect::from_center_size(
                Pos2::new(rect.right() - 8.5, rect.center().y + 0.5),
                Vec2::splat(9.0),
            );
            theme::paint_chevron_down(
                painter,
                chev_rect,
                if hovered {
                    Color32::WHITE
                } else {
                    theme::TEXT_SECONDARY
                },
            );
        }

        if !tooltip.is_empty() {
            resp = resp.on_hover_text(tooltip);
        }
        resp
    })
    .inner
}

/// Paints a crisp pure-vector camera focus / target crosshair icon inside `rect`.
fn paint_camera_focus_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.30;
    let outer = rect.width().min(rect.height()) * 0.48;
    let st = Stroke::new(1.3, color);
    painter.circle_stroke(c, r, st);
    painter.circle_filled(c, (r * 0.34).max(1.2), color);
    painter.line_segment([Pos2::new(c.x, c.y - outer), Pos2::new(c.x, c.y - r)], st);
    painter.line_segment([Pos2::new(c.x, c.y + r), Pos2::new(c.x, c.y + outer)], st);
    painter.line_segment([Pos2::new(c.x - outer, c.y), Pos2::new(c.x - r, c.y)], st);
    painter.line_segment([Pos2::new(c.x + r, c.y), Pos2::new(c.x + outer, c.y)], st);
}

/// Resolves, paints the HUD Auto-Snap Pill & 3D target reticle, and executes drops for active
/// Workbench drags or click-armed placement inside a 3D Viewport pane.
fn handle_viewport_auto_snap(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    rect: Rect,
    response: &egui::Response,
    view_proj: Mat4,
    raw_pointer_pos: Option<Pos2>,
    shift_held: bool,
) -> bool {
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.auto_snap.cancel();
        state.status_message = "Cancelled Auto-Snap placement".to_string();
        return true;
    }

    let Some(pointer_pos) = raw_pointer_pos.filter(|p| rect.contains(*p)) else {
        return false;
    };
    let Some(payload) = state.auto_snap.active_payload.clone() else {
        return false;
    };

    let (ro, rd) = screen_to_world_ray(view_proj, rect, pointer_pos);
    let voxel_hit = state.voxel.hovered.or(state.hovered_world_block);
    let preview = resolve_auto_snap_target(state, &payload, ro, rd, voxel_hit);
    state.auto_snap.preview = preview.clone();

    if let Some(ref prev) = preview {
        draw_auto_snap_hud_pill(ui.painter(), rect, view_proj, pointer_pos, prev);
    }

    let released = ui.input(|i| i.pointer.primary_released());
    let should_drop = if state.auto_snap.click_armed {
        response.clicked_by(PointerButton::Primary)
    } else {
        released
    };

    if should_drop {
        if let Some(ref prev) = preview {
            let applied = apply_auto_snap_drop(state, &payload, prev);
            if !state.auto_snap.click_armed || (applied && !shift_held) {
                state.auto_snap.cancel();
            }
        } else if !state.auto_snap.click_armed {
            state.auto_snap.cancel();
        }
        return true;
    }

    ui.ctx().set_cursor_icon(if preview.as_ref().is_some_and(|p| p.is_valid) {
        CursorIcon::Copy
    } else {
        CursorIcon::NotAllowed
    });
    true
}

/// Paints the projected 3D snap reticle and floating cursor HUD Auto-Snap Pill inside `rect`.
fn draw_auto_snap_hud_pill(
    painter: &egui::Painter,
    rect: Rect,
    view_proj: Mat4,
    cursor_pos: Pos2,
    preview: &AutoSnapPreview,
) {
    let accent = if preview.is_valid {
        Color32::from_rgb(76, 224, 178)
    } else {
        Color32::from_rgb(245, 168, 64)
    };

    // Projected 3D target reticle at the exact snap world point
    if let Some(sp) = project_world_to_screen(view_proj, rect, preview.world_pos) {
        painter.circle_stroke(sp, 9.0, Stroke::new(1.8, accent));
        painter.circle_filled(sp, 3.0, accent);
    }

    let text_galley = painter.layout_no_wrap(
        preview.badge_text.clone(),
        FontId::proportional(11.0),
        Color32::WHITE,
    );
    let hint_galley = painter.layout_no_wrap(
        "Esc to cancel".to_string(),
        FontId::proportional(9.5),
        theme::TEXT_MUTED,
    );

    let pad_x = 9.0f32;
    let pad_y = 5.0f32;
    let dot_space = 14.0f32;
    let gap = 10.0f32;
    let pill_w = (pad_x * 2.0 + dot_space + text_galley.size().x + gap + hint_galley.size().x)
        .min((rect.width() - 16.0).max(120.0));
    let pill_h = text_galley.size().y.max(hint_galley.size().y) + pad_y * 2.0;

    let desired_x = cursor_pos.x + 16.0;
    let desired_y = cursor_pos.y - pill_h - 10.0;
    let clamped_x = desired_x.clamp(rect.left() + 8.0, (rect.right() - pill_w - 8.0).max(rect.left() + 8.0));
    let clamped_y = desired_y.clamp(rect.top() + 8.0, (rect.bottom() - pill_h - 8.0).max(rect.top() + 8.0));
    let pill_rect = Rect::from_min_size(Pos2::new(clamped_x, clamped_y), Vec2::new(pill_w, pill_h));

    painter.rect(
        pill_rect,
        CornerRadius::same(theme::CORNER_RADIUS_U8),
        Color32::from_rgba_unmultiplied(20, 24, 30, 236),
        Stroke::new(1.2, accent),
        StrokeKind::Inside,
    );

    // Hexagon-style snap indicator dot
    let dot_center = Pos2::new(pill_rect.left() + pad_x + 4.0, pill_rect.center().y);
    painter.circle_filled(dot_center, 4.0, accent);

    let text_x = pill_rect.left() + pad_x + dot_space;
    let hint_x = pill_rect.right() - pad_x - hint_galley.size().x;
    let text_clip = Rect::from_min_max(
        Pos2::new(text_x, pill_rect.top()),
        Pos2::new((hint_x - 6.0).max(text_x + 24.0), pill_rect.bottom()),
    );
    painter.with_clip_rect(text_clip).galley(
        Pos2::new(text_x, pill_rect.center().y - text_galley.size().y * 0.5),
        text_galley,
        Color32::WHITE,
    );
    if hint_x > text_x + 24.0 {
        painter.galley(
            Pos2::new(hint_x, pill_rect.center().y - hint_galley.size().y * 0.5),
            hint_galley,
            theme::TEXT_MUTED,
        );
    }
}

/// Resolves the world-space focus target for the current selection (if any).
fn selected_focus_world_pos(state: &StudioState) -> Option<Vec3> {
    let t = state.sequence.current_time;
    match state.selection {
        Selection::WorldStage => None,
        Selection::DirectorCamera => Some(state.sequence.camera.sample(t).target),
        Selection::ActorBone { actor, .. } | Selection::IkTarget { actor, .. } => state
            .sequence
            .actors
            .get(actor)
            .map(|a| a.root_position.sample(t, Vec3::ZERO) + Vec3::Y * 1.1),
        Selection::CustomModel(idx) => state
            .evaluate_custom_model_world_pose(idx, t as f32)
            .map(|(p, _)| p),
        Selection::ItemProp(idx) => state
            .evaluate_item_prop_world_pose(idx, t as f32)
            .map(|(p, _)| p),
        Selection::TriggerZone => Some(state.sequence.trigger.center),
        Selection::LiveEntity(id) => state
            .telemetry
            .entities
            .iter()
            .find(|e| e.id == id)
            .map(|e| e.pos + Vec3::Y * 1.0),
        Selection::SceneLight(idx) => state
            .evaluate_light_world_pose(idx, t as f32)
            .map(|(p, _)| p),
        Selection::ParticleEmitter(idx) => state
            .evaluate_particle_world_pose(idx, t as f32)
            .map(|(p, _)| p),
        Selection::Interaction(idx) => state
            .npc_world
            .interactions
            .get(idx)
            .map(|i| i.position),
        Selection::WorldBlock(pos) => Some(pos.as_vec3() + Vec3::splat(0.5)),
        Selection::AudioClip(id) => state
            .sequence
            .audio_clip_by_id(id)
            .and_then(|c| c.spatial_pos)
            .map(Vec3::from),
        Selection::AudioTrack(_) => None,
    }
}

/// Frames the currently selected object (or resets camera orbit & zoom to world spawn).
fn focus_or_reset_viewport_camera(
    state: &mut StudioState,
    vp_id: ViewportId,
    force_reset_orbit: bool,
) {
    let target_opt = if force_reset_orbit {
        None
    } else {
        selected_focus_world_pos(state)
    };
    let fallback_target = state.world_spawn + Vec3::Y * 1.2;
    let defaults = EditorCamera::default();

    if let Some(slot) = state.viewport_mut(vp_id) {
        if slot.camera_binding.is_ortho() {
            slot.ortho_half_height = 16.0;
            slot.editor_camera.target = target_opt.unwrap_or(fallback_target);
        } else if let Some(target) = target_opt {
            slot.editor_camera.target = target;
            slot.editor_camera.distance = slot.editor_camera.distance.clamp(4.0, 12.0);
        } else {
            slot.editor_camera.target = fallback_target;
            slot.editor_camera.yaw = defaults.yaw;
            slot.editor_camera.pitch = defaults.pitch;
            slot.editor_camera.distance = defaults.distance;
        }
    }

    state.status_message = if target_opt.is_some() {
        "Camera focused on selection".to_string()
    } else {
        "Camera reset to world spawn".to_string()
    };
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

fn draw_aspect_ratio_guide_overlay(
    painter: &egui::Painter,
    rect: Rect,
    guide: AspectRatioGuide,
) {
    let Some(target_ratio) = guide.ratio() else {
        return;
    };
    let cur_w = rect.width().max(1.0);
    let cur_h = rect.height().max(1.0);
    let cur_ratio = cur_w / cur_h;

    let (crop_w, crop_h) = if cur_ratio > target_ratio {
        (cur_h * target_ratio, cur_h)
    } else {
        (cur_w, cur_w / target_ratio)
    };
    let crop = Rect::from_center_size(rect.center(), Vec2::new(crop_w, crop_h));
    let mask_col = Color32::from_rgba_unmultiplied(8, 10, 14, 155);

    if crop.left() > rect.left() + 1.0 {
        painter.rect_filled(
            Rect::from_min_max(rect.min, Pos2::new(crop.left(), rect.bottom())),
            0.0,
            mask_col,
        );
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(crop.right(), rect.top()), rect.max),
            0.0,
            mask_col,
        );
    }
    if crop.top() > rect.top() + 1.0 {
        painter.rect_filled(
            Rect::from_min_max(rect.min, Pos2::new(rect.right(), crop.top())),
            0.0,
            mask_col,
        );
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left(), crop.bottom()), rect.max),
            0.0,
            mask_col,
        );
    }

    painter.rect_stroke(
        crop,
        0.0,
        Stroke::new(1.5, Color32::from_rgba_unmultiplied(245, 198, 72, 220)),
        egui::StrokeKind::Inside,
    );
    let [rw, rh] = guide.recommended_resolution();
    let badge_text = format!("FRAME GUIDE: {} ({rw}x{rh})", guide.short_label());
    let badge_pos = Pos2::new(crop.left() + 8.0, crop.top() + 8.0);
    let galley = painter.layout_no_wrap(
        badge_text,
        FontId::monospace(10.5),
        Color32::from_rgb(255, 224, 130),
    );
    let badge_rect = Rect::from_min_size(
        badge_pos - Vec2::new(5.0, 2.0),
        galley.size() + Vec2::new(10.0, 4.0),
    );
    painter.rect_filled(
        badge_rect,
        4.0,
        Color32::from_rgba_unmultiplied(12, 14, 18, 210),
    );
    painter.galley(badge_pos, galley, Color32::from_rgb(255, 224, 130));
}

fn draw_logic_dialogue_overlay(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    rect: Rect,
    view: &DialogueView,
    in_play: bool,
) {
    if state.ui_config.text_style.typewriter_enabled
        || state.ui_config.text_style.preset != TextStylePreset::ClassicRpgBox
    {
        let revealed = state.dialogue_typewriter_chars.floor().max(0.0) as usize;
        match draw_styled_typewriter_box(
            ui,
            rect,
            &view.speaker,
            &view.text,
            revealed,
            &view.choices,
            &state.ui_config.text_style,
            state.dialogue_time_s,
        ) {
            StyledDialogueAction::AdvanceOrComplete => {
                let total_chars = view.text.chars().count();
                if revealed < total_chars {
                    state.dialogue_typewriter_chars = total_chars as f32;
                } else if view.choices.is_empty() {
                    state.choose_logic_dialogue(0);
                }
            }
            StyledDialogueAction::Choose(idx) => {
                state.choose_logic_dialogue(idx);
            }
            StyledDialogueAction::Dismiss => {
                state.active_logic_dialogue = None;
            }
            StyledDialogueAction::None => {}
        }
        return;
    }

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

/// Handles Blender-style Box Select (marquee rectangle drag) in empty viewport space.
/// Returns `true` when Box Select is active or just finalized this frame (consuming primary drag).
#[allow(clippy::too_many_arguments)]
fn handle_box_select_interaction(
    state: &mut StudioState,
    ui: &egui::Ui,
    vp_id: ViewportId,
    rect: Rect,
    response: &egui::Response,
    view_proj: Mat4,
    can_start: bool,
    can_continue: bool,
    shift_extend: bool,
) -> bool {
    let vp_data_id = Id::unique("studio_box_select_owner_vp");
    let owner_vp: Option<ViewportId> = ui.ctx().data(|d| d.get_temp(vp_data_id));
    let (primary_down, other_btn_down, esc_or_rmb, press_origin, pointer_pos) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.secondary_down() || i.pointer.middle_down(),
            i.key_pressed(Key::Escape) || i.pointer.secondary_pressed(),
            i.pointer.press_origin(),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
        )
    });

    // Begin marquee drag on LMB drag start in Select mode
    if state.box_select_start.is_none()
        && can_start
        && !other_btn_down
        && response.drag_started_by(PointerButton::Primary)
    {
        let start = press_origin
            .or(pointer_pos)
            .unwrap_or_else(|| rect.center())
            .clamp(rect.min, rect.max);
        let cur = pointer_pos.unwrap_or(start).clamp(rect.min, rect.max);
        state.box_select_start = Some(start);
        state.box_select_current = Some(cur);
        ui.ctx().data_mut(|d| d.insert_temp(vp_data_id, vp_id));
    }

    let Some(start) = state.box_select_start else {
        return false;
    };

    // Only the viewport that started this marquee paints and commits it
    if let Some(owner) = owner_vp
        && owner != vp_id
    {
        return false;
    }

    // Cancel cleanly on Esc, RMB, sculpting switch, or modal popup
    if !can_continue || esc_or_rmb || other_btn_down {
        state.box_select_start = None;
        state.box_select_current = None;
        ui.ctx().data_mut(|d| d.remove::<ViewportId>(vp_data_id));
        return false;
    }

    if let Some(pos) = pointer_pos {
        state.box_select_current = Some(pos.clamp(rect.min, rect.max));
    }
    let cur = state.box_select_current.unwrap_or(start);
    let marquee = Rect::from_two_pos(start, cur);

    if primary_down && !response.drag_stopped_by(PointerButton::Primary) {
        if marquee.width() >= 2.0 || marquee.height() >= 2.0 {
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(marquee, CornerRadius::same(1), theme::ACCENT_BLUE_FILL);
            painter.rect_stroke(
                marquee,
                CornerRadius::same(1),
                Stroke::new(1.25, theme::ACCENT_BLUE),
                StrokeKind::Inside,
            );
        }
        return true;
    }

    // Released: finalize marquee selection if >= 8x8 px
    state.box_select_start = None;
    state.box_select_current = None;
    ui.ctx().data_mut(|d| d.remove::<ViewportId>(vp_data_id));

    if marquee.width() >= 8.0 && marquee.height() >= 8.0 {
        let _ = apply_box_select(state, view_proj, rect, marquee, shift_extend);
    }
    true
}

/// Projects all visible 3D scene objects (`Actor` roots, `SceneLight`s, `ParticleEmitter`s,
/// `Interaction`s, `CustomModel`s, `LiveEntity`s) into `rect` and selects every hit inside
/// `marquee` into `state.selection_set` (setting `state.selection` to the first hit;
/// `shift_extend` preserves existing selections). Returns the count of objects hit.
pub fn apply_box_select(
    state: &mut StudioState,
    view_proj: Mat4,
    rect: Rect,
    marquee: Rect,
    shift_extend: bool,
) -> usize {
    if marquee.width() < 8.0 || marquee.height() < 8.0 {
        return 0;
    }

    let t = state.sequence.current_time;
    let in_marquee = |world_pos: Vec3| -> bool {
        project_world_to_screen(view_proj, rect, world_pos).is_some_and(|sp| marquee.contains(sp))
    };

    let mut hits: Vec<Selection> = Vec::new();

    // 1. Visible Actor roots
    for (idx, rig) in state.sequence.actors.iter().enumerate() {
        let visible = state
            .cinematics
            .actor_fx
            .get(&rig.name)
            .is_none_or(|fx| fx.opacity >= 0.05);
        if !visible {
            continue;
        }
        let root_pos = rig.root_position.sample(t, Vec3::ZERO);
        if in_marquee(root_pos) || in_marquee(root_pos + Vec3::new(0.0, 0.9, 0.0)) {
            hits.push(Selection::ActorBone {
                actor: idx,
                bone: BoneId::Root,
            });
        }
    }

    // 2. Visible SceneLights
    for (idx, light) in state.cinematics.lighting.lights.iter().enumerate() {
        if light.enabled && in_marquee(light.position) {
            hits.push(Selection::SceneLight(idx));
        }
    }

    // 3. Visible ParticleEmitters
    for (idx, emitter) in state.cinematics.lighting.emitters.iter().enumerate() {
        if emitter.enabled && in_marquee(emitter.position) {
            hits.push(Selection::ParticleEmitter(idx));
        }
    }

    // 4. Visible WorldInteractions
    if state.overlays.show_trigger_zone {
        for (idx, inter) in state.npc_world.interactions.iter().enumerate() {
            if in_marquee(inter.position) {
                hits.push(Selection::Interaction(idx));
            }
        }
    }

    // 5. CustomModels
    for idx in 0..state.custom_models.len() {
        if let Some((pos, _)) = state.evaluate_custom_model_world_pose(idx, t as f32)
            && in_marquee(pos)
        {
            hits.push(Selection::CustomModel(idx));
        }
    }

    // 5b. 3D Item Props
    for idx in 0..state.item_props.len() {
        if let Some((pos, _)) = state.evaluate_item_prop_world_pose(idx, t as f32)
            && in_marquee(pos)
        {
            hits.push(Selection::ItemProp(idx));
        }
    }

    // 6. Live Minecraft Entities
    for ent in &state.telemetry.entities {
        if in_marquee(ent.pos) || in_marquee(ent.pos + Vec3::new(0.0, 0.9, 0.0)) {
            hits.push(Selection::LiveEntity(ent.id));
        }
    }

    if hits.is_empty() {
        if !shift_extend {
            state.selection_set.clear();
            state.selection = Selection::WorldStage;
            state.status_message = "Box Select: 0 objects".to_string();
        }
        return 0;
    }

    let first = hits[0];
    if shift_extend {
        if state.selection_set.is_empty() && state.selection != Selection::WorldStage {
            state.selection_set.sync_from_single(state.selection);
        }
        state.selection_set.extend(hits.iter().copied());
    } else {
        state.selection_set.clear();
        state.selection_set.extend(hits.iter().copied());
    }
    state.selection_set.primary = Some(first);
    state.selection = first;

    match first {
        Selection::LiveEntity(id) => state.telemetry.selected_entity_id = Some(id),
        Selection::SceneLight(idx) => state.cinematics.lighting.selected_light = Some(idx),
        _ => {}
    }

    let total = state.selection_set.len();
    state.status_message = if total == 1 {
        format!("Box Selected 1 object ({})", state.selection_summary_label())
    } else {
        format!("Box Selected {total} objects")
    };
    hits.len()
}

/// Formats a concise floating 3D viewport tag for a [`WorldInteraction`].
pub fn format_interaction_trigger_tag(inter: &WorldInteraction, interact_badge: &str) -> String {
    let action_count = inter.actions.len()
        + usize::from(inter.has_mc_command())
        + usize::from(inter.has_rhai_snippet());
    let actions_suffix = match action_count {
        0 => String::new(),
        1 => " -> 1 action".to_string(),
        n => format!(" -> {n} actions"),
    };
    let raw_label = inter.label.trim();
    let fallback = if raw_label.is_empty() {
        inter.id.trim()
    } else {
        raw_label
    };

    match &inter.kind {
        InteractionKind::ZoneTrigger => {
            let clean = fallback
                .strip_prefix("Zone:")
                .or_else(|| fallback.strip_prefix("zone:"))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback);
            format!("Zone: {clean}{actions_suffix}")
        }
        InteractionKind::NpcTalk { npc_name } => {
            let base = if raw_label.starts_with('[') {
                raw_label.to_string()
            } else {
                let target = if !npc_name.trim().is_empty() {
                    npc_name.trim()
                } else {
                    fallback
                };
                format!("{interact_badge} {target}")
            };
            format!("{base}{actions_suffix}")
        }
        InteractionKind::InspectPoint => {
            let base = if raw_label.starts_with('[') {
                raw_label.to_string()
            } else {
                format!("{interact_badge} {fallback}")
            };
            format!("{base}{actions_suffix}")
        }
        InteractionKind::PickupItem { item_id, count } => {
            let base = if !raw_label.is_empty() {
                raw_label.to_string()
            } else {
                let short = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
                format!("Pickup: {short} x{count}")
            };
            format!("{base}{actions_suffix}")
        }
        InteractionKind::CommandTrigger { auto_trigger } => {
            let base = if *auto_trigger {
                format!("Zone: {fallback}")
            } else if raw_label.starts_with('[') {
                raw_label.to_string()
            } else {
                format!("{interact_badge} {fallback}")
            };
            format!("{base}{actions_suffix}")
        }
    }
}

fn interaction_tag_color(inter: &WorldInteraction) -> Color32 {
    if inter.color_rgb != DEFAULT_INTERACTION_COLOR_RGB {
        return Color32::from_rgb(inter.color_rgb[0], inter.color_rgb[1], inter.color_rgb[2]);
    }
    match inter.kind {
        InteractionKind::ZoneTrigger => Color32::from_rgb(72, 210, 245),
        InteractionKind::NpcTalk { .. } => Color32::from_rgb(98, 224, 112),
        InteractionKind::InspectPoint | InteractionKind::PickupItem { .. } => {
            Color32::from_rgb(245, 188, 72)
        }
        InteractionKind::CommandTrigger { .. } => {
            Color32::from_rgb(inter.color_rgb[0], inter.color_rgb[1], inter.color_rgb[2])
        }
    }
}

/// Projects and renders Blender-style floating 3D trigger tags above every `WorldInteraction`
/// and `sequence.trigger`, allowing direct 1-click selection in the 3D viewport.
fn draw_and_interact_trigger_labels(
    state: &mut StudioState,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
    view_proj: Mat4,
    can_interact: bool,
    shift_held: bool,
) -> bool {
    struct TagEntry {
        sel: Selection,
        text: String,
        accent: Color32,
        pill_rect: Rect,
        selected: bool,
    }

    let painter = ui.painter().with_clip_rect(rect);
    let interact_badge = state.active_interact_key().prompt_badge();
    let font = FontId::proportional(10.0);
    let mut entries: Vec<TagEntry> = Vec::with_capacity(state.npc_world.interactions.len() + 1);

    // 1. WorldInteraction trigger tags
    for (idx, inter) in state.npc_world.interactions.iter().enumerate() {
        let top_y = inter.box_size.map(|sz| sz.y * 0.5 + 0.35).unwrap_or(0.6);
        let anchor_world = inter.position + Vec3::new(0.0, top_y, 0.0);
        let Some(sp) = project_world_to_screen(view_proj, rect, anchor_world) else {
            continue;
        };
        if !rect.expand(48.0).contains(sp) {
            continue;
        }
        let sel = Selection::Interaction(idx);
        let text = format_interaction_trigger_tag(inter, interact_badge);
        let galley = painter.layout_no_wrap(text.clone(), font.clone(), Color32::WHITE);
        let size = Vec2::new(galley.size().x + 18.0, galley.size().y + 5.0);
        let pill_rect = Rect::from_center_size(Pos2::new(sp.x, sp.y - size.y * 0.5 - 6.0), size);
        let selected = state.selection == sel || state.selection_set.contains(sel);
        entries.push(TagEntry {
            sel,
            text,
            accent: interaction_tag_color(inter),
            pill_rect,
            selected,
        });
    }

    // 2. Legacy narrative `sequence.trigger` zone tag
    let trig = &state.sequence.trigger;
    if !trig.name.trim().is_empty() && trig.size.length_squared() > 1e-4 {
        let anchor_world = trig.center + Vec3::new(0.0, trig.size.y * 0.5 + 0.35, 0.0);
        if let Some(sp) = project_world_to_screen(view_proj, rect, anchor_world)
            && rect.expand(48.0).contains(sp)
        {
            let sel = Selection::TriggerZone;
            let text = match trig.dialogue.len() {
                0 => format!("Zone: {}", trig.name),
                1 => format!("Zone: {} -> 1 node", trig.name),
                n => format!("Zone: {} -> {n} nodes", trig.name),
            };
            let galley = painter.layout_no_wrap(text.clone(), font.clone(), Color32::WHITE);
            let size = Vec2::new(galley.size().x + 18.0, galley.size().y + 5.0);
            let pill_rect =
                Rect::from_center_size(Pos2::new(sp.x, sp.y - size.y * 0.5 - 6.0), size);
            let selected = state.selection == sel || state.selection_set.contains(sel);
            entries.push(TagEntry {
                sel,
                text,
                accent: theme::CYAN,
                pill_rect,
                selected,
            });
        }
    }

    if entries.is_empty() {
        return false;
    }

    let hover_pos = if can_interact {
        response.hover_pos()
    } else {
        None
    };
    let mut hovered_idx: Option<usize> = None;
    if let Some(hp) = hover_pos {
        for (i, entry) in entries.iter().enumerate().rev() {
            if entry.pill_rect.contains(hp) {
                hovered_idx = Some(i);
                break;
            }
        }
    }

    // Paint all floating pills (matte #1E1E1E alpha 200, 1px border in trigger color or ACCENT_BLUE when selected)
    for (i, entry) in entries.iter().enumerate() {
        let is_hovered = hovered_idx == Some(i);
        let fill = if is_hovered {
            Color32::from_rgba_unmultiplied(44, 44, 44, 224)
        } else {
            Color32::from_rgba_unmultiplied(30, 30, 30, 200)
        };
        let border_col = if entry.selected {
            theme::ACCENT_BLUE
        } else if is_hovered {
            Color32::WHITE
        } else {
            entry.accent
        };
        painter.rect(
            entry.pill_rect,
            CornerRadius::same(theme::CHIP_RADIUS_U8),
            fill,
            Stroke::new(1.0, border_col),
            StrokeKind::Inside,
        );

        let dot_center = Pos2::new(entry.pill_rect.left() + 6.5, entry.pill_rect.center().y);
        painter.circle_filled(dot_center, 2.3, entry.accent);

        let fg = if entry.selected || is_hovered {
            Color32::WHITE
        } else {
            theme::TEXT_PRIMARY
        };
        painter.text(
            Pos2::new(entry.pill_rect.left() + 12.0, entry.pill_rect.center().y),
            Align2::LEFT_CENTER,
            &entry.text,
            font.clone(),
            fg,
        );
    }

    if let Some(idx) = hovered_idx {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if response.clicked_by(PointerButton::Primary) {
            let sel = entries[idx].sel;
            let tag = entries[idx].text.clone();
            state.selection = sel;
            if shift_held {
                if state.selection_set.is_empty() {
                    state.selection_set.set_only(sel);
                } else {
                    state.selection_set.toggle(sel);
                }
            } else {
                state.selection_set.set_only(sel);
            }
            state.status_message = format!("Selected trigger: {tag}");
            return true;
        }
    }

    false
}

fn handle_viewport_camera_navigation(
    state: &mut StudioState,
    vp_id: ViewportId,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
    allow_primary_drag: bool,
) {
    let binding = state
        .viewport(vp_id)
        .map(|v| v.camera_binding)
        .unwrap_or_default();

    // LiveMinecraftPlayer is owned by Horizon; DirectorTimeline smoothly detaches into
    // EditorPerspective whenever the user intentionally orbits/pans/zooms in Editor Mode so
    // the camera never feels locked when editing pre-made animations!
    if binding == ViewportCameraBinding::LiveMinecraftPlayer {
        return;
    }
    if binding == ViewportCameraBinding::DirectorTimeline {
        let user_nav = response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (allow_primary_drag && response.dragged_by(egui::PointerButton::Primary))
            || (response.hovered() && wheel_notches_y(ui).abs() > 0.001);
        if !user_nav {
            return;
        }
        let pose = state
            .sequence
            .camera
            .sample(state.sequence.current_time);
        if let Some(slot) = state.viewport_mut(vp_id) {
            slot.editor_camera
                .sync_from_look_at(pose.position, pose.target, pose.fov_degrees);
            slot.camera_binding = ViewportCameraBinding::EditorPerspective;
        }
        state.sequence.playing = false;
        state.status_message =
            "Free Editor Camera (detached from Director Cam — re-select Director Cam anytime)"
                .to_string();
    }

    // Orthographic Top / Front / Right: drag pans on plane, wheel adjusts ortho_half_height
    if let Some((yaw, pitch)) = binding.ortho_yaw_pitch() {
        if (allow_primary_drag && response.dragged_by(egui::PointerButton::Primary))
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
    // - LMB drag (when sculpting or Alt held): Orbit | Shift + LMB drag: Pan (bare LMB in Select mode = Box Select)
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
    } else if allow_primary_drag && response.dragged_by(egui::PointerButton::Primary) {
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

/// Renders a 3D-projected, soft-feathered volumetric golden spotlight god-ray cone for
/// *"The Sign in the Dark"* Shot 4, clipped strictly inside the active cinema letterbox frame
/// so it looks equally cinematic under both Vanilla and Iris/Complementary shader packs.
fn draw_cave_fall_volumetric_spotlight(
    state: &StudioState,
    painter: &egui::Painter,
    rect: Rect,
    view_proj: Mat4,
) {
    let t = state.sequence.current_time as f32;
    let break_t = state.cave_fall_break_time as f32;
    let fade = ((t - break_t) / 0.45).clamp(0.0, 1.0);
    if fade <= 1e-3 || rect.width() < 16.0 || rect.height() < 16.0 {
        return;
    }

    // Clip strictly to the active cinema letterbox aperture so top/bottom matte bars stay pure black
    let clip_rect = if state.cinematics.postfx.enabled
        && state.cinematics.postfx.letterbox_aspect > 0.1
    {
        let target_aspect = state.cinematics.postfx.letterbox_aspect;
        let cur_aspect = rect.width() / rect.height().max(1.0);
        if target_aspect > cur_aspect + 0.01 {
            let inner_h = (rect.width() / target_aspect).clamp(2.0, rect.height());
            let pad = ((rect.height() - inner_h) * 0.5).max(0.0);
            Rect::from_min_max(
                Pos2::new(rect.left(), rect.top() + pad),
                Pos2::new(rect.right(), rect.bottom() - pad),
            )
        } else {
            rect
        }
    } else {
        rect
    };

    let p = painter.with_clip_rect(clip_rect);
    let orig = state.cave_fall_origin.as_vec3();
    let shaft_x = orig.x + 0.5;
    let shaft_z = orig.z + 0.5;

    // Camera right vector in XZ plane derived directly from the active Director camera pose
    let cam_pose = state.sequence.camera.sample(state.sequence.current_time);
    let cam_fwd = (cam_pose.target - cam_pose.position).normalize_or(Vec3::Z);
    let cam_right = cam_fwd.cross(Vec3::Y).normalize_or(Vec3::X);

    // Project a world-space point into viewport screen coordinates without culling off-screen
    // heights (only requiring the point to be in front of the near plane, clip.w > 0.05).
    let proj_unclamped = |world: Vec3| -> Option<Pos2> {
        let clip = view_proj * world.extend(1.0);
        if clip.w <= 0.05 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(Pos2::new(
            rect.left() + (ndc.x * 0.5 + 0.5) * rect.width(),
            rect.top() + (0.5 - ndc.y * 0.5) * rect.height(),
        ))
    };

    // Helper: emit a smooth 3-column feathered beam strip (left alpha=0 -> spine peak -> right alpha=0)
    let emit_feathered_beam = |stops: &[(f32, f32, f32)], rgb: [u8; 3], peak_scale: f32| {
        let mut rows: Vec<(Pos2, Pos2, Pos2, Color32, Color32)> = Vec::with_capacity(stops.len());
        for &(depth, half_w, alpha_norm) in stops {
            let wy = orig.y - depth;
            let c_w = Vec3::new(shaft_x, wy, shaft_z);
            let l_w = c_w - cam_right * half_w;
            let r_w = c_w + cam_right * half_w;
            if let (Some(lp), Some(cp), Some(rp)) =
                (proj_unclamped(l_w), proj_unclamped(c_w), proj_unclamped(r_w))
            {
                let a = (alpha_norm * peak_scale * fade * 255.0).clamp(0.0, 220.0) as u8;
                let center_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a);
                let edge_col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], 0);
                rows.push((lp, cp, rp, edge_col, center_col));
            }
        }
        if rows.len() < 2 {
            return;
        }
        let mut mesh = egui::Mesh::default();
        for (lp, cp, rp, edge_col, center_col) in &rows {
            mesh.colored_vertex(*lp, *edge_col);
            mesh.colored_vertex(*cp, *center_col);
            mesh.colored_vertex(*rp, *edge_col);
        }
        for r in 0..(rows.len() - 1) {
            let a = (r * 3) as u32;
            let b = ((r + 1) * 3) as u32;
            // Left half: (a0, a1, b1) & (a0, b1, b0)
            mesh.add_triangle(a, a + 1, b + 1);
            mesh.add_triangle(a, b + 1, b);
            // Right half: (a1, a2, b2) & (a1, b2, b1)
            mesh.add_triangle(a + 1, a + 2, b + 2);
            mesh.add_triangle(a + 1, b + 2, b + 1);
        }
        p.add(egui::Shape::mesh(mesh));
    };

    // 1. Wide atmospheric outer golden spotlight cone pouring down from the ceiling hole (y = 64 -> 30)
    let outer_stops: [(f32, f32, f32); 6] = [
        (0.0, 0.90, 0.34),
        (6.0, 1.85, 0.25),
        (12.0, 2.75, 0.20),
        (16.0, 3.35, 0.17),
        (22.0, 4.20, 0.11),
        (32.0, 5.40, 0.03),
    ];
    emit_feathered_beam(&outer_stops, [255, 224, 152], 0.92);

    // 2. Crisp inner warm-white spotlight core shaft illuminating Steve directly from above
    let inner_stops: [(f32, f32, f32); 6] = [
        (0.0, 0.45, 0.56),
        (6.0, 0.95, 0.40),
        (12.0, 1.45, 0.30),
        (16.0, 1.78, 0.24),
        (22.0, 2.25, 0.14),
        (32.0, 2.95, 0.04),
    ];
    emit_feathered_beam(&inner_stops, [255, 246, 212], 0.90);

    // 3. Three subtle crepuscular light shafts fanning slightly off-axis from the broken ceiling hole
    for (ray_idx, lateral_slope) in [-0.055f32, 0.015f32, 0.062f32].iter().enumerate() {
        let mut ray_rows: Vec<(Pos2, Pos2, Pos2, Color32, Color32)> = Vec::with_capacity(5);
        let shimmer = 0.85 + 0.15 * (t * (1.2 + ray_idx as f32 * 0.4) + ray_idx as f32).sin();
        for &(depth, base_w, alpha_norm) in &[
            (0.0f32, 0.24f32, 0.22f32),
            (8.0, 0.44, 0.16),
            (15.0, 0.62, 0.12),
            (22.0, 0.84, 0.06),
            (30.0, 1.05, 0.01),
        ] {
            let wy = orig.y - depth;
            let offset = cam_right * (lateral_slope * depth);
            let c_w = Vec3::new(shaft_x, wy, shaft_z) + offset;
            if let (Some(lp), Some(cp), Some(rp)) = (
                proj_unclamped(c_w - cam_right * base_w),
                proj_unclamped(c_w),
                proj_unclamped(c_w + cam_right * base_w),
            ) {
                let a = (alpha_norm * shimmer * fade * 255.0).clamp(0.0, 140.0) as u8;
                ray_rows.push((
                    lp,
                    cp,
                    rp,
                    Color32::from_rgba_unmultiplied(255, 244, 206, 0),
                    Color32::from_rgba_unmultiplied(255, 244, 206, a),
                ));
            }
        }
        if ray_rows.len() >= 2 {
            let mut mesh = egui::Mesh::default();
            for (lp, cp, rp, ec, cc) in &ray_rows {
                mesh.colored_vertex(*lp, *ec);
                mesh.colored_vertex(*cp, *cc);
                mesh.colored_vertex(*rp, *ec);
            }
            for r in 0..(ray_rows.len() - 1) {
                let a = (r * 3) as u32;
                let b = ((r + 1) * 3) as u32;
                mesh.add_triangle(a, a + 1, b + 1);
                mesh.add_triangle(a, b + 1, b);
                mesh.add_triangle(a + 1, a + 2, b + 2);
                mesh.add_triangle(a + 1, b + 2, b + 1);
            }
            p.add(egui::Shape::mesh(mesh));
        }
    }

    // 4. Smooth radial gradient skylight bloom at the top aperture entry (zero stepped circle bands)
    if let Some(top_axis) = proj_unclamped(Vec3::new(shaft_x, orig.y - 11.5, shaft_z)) {
        let glow_center = Pos2::new(
            top_axis.x.clamp(clip_rect.left() + 40.0, clip_rect.right() - 40.0),
            clip_rect.top() - 8.0,
        );
        let mut fan = egui::Mesh::default();
        let center_a = (95.0 * fade).clamp(0.0, 140.0) as u8;
        fan.colored_vertex(
            glow_center,
            Color32::from_rgba_unmultiplied(255, 244, 206, center_a),
        );
        let segs = 28u32;
        let rx = 220.0f32;
        let ry = 165.0f32;
        for i in 0..segs {
            let ang = (i as f32 / segs as f32) * std::f32::consts::TAU;
            fan.colored_vertex(
                Pos2::new(glow_center.x + ang.cos() * rx, glow_center.y + ang.sin() * ry),
                Color32::from_rgba_unmultiplied(255, 232, 168, 0),
            );
        }
        for i in 0..segs {
            let next = (i + 1) % segs;
            fan.add_triangle(0, 1 + i, 1 + next);
        }
        p.add(egui::Shape::mesh(fan));
    }
}

/// Renders an authentic found-footage VHS camcorder viewfinder HUD (`● REC`, tape label,
/// live `02:14:XX` timecode, flashlight status, and active mission/objective) cleanly on top
/// of the 3D viewport when `state.custom_gameplay.found_footage_hud` is active.
fn draw_found_footage_hud_overlay(painter: &egui::Painter, rect: Rect, state: &StudioState) {
    let margin = 18.0_f32;
    let arm = 24.0_f32;
    let inner = rect.shrink(margin);
    let bracket_stroke = Stroke::new(2.0, Color32::from_rgba_unmultiplied(235, 240, 238, 165));

    // Four crisp L-shaped camcorder viewfinder corner brackets
    let corners = [
        (inner.left_top(), Vec2::new(arm, 0.0), Vec2::new(0.0, arm)),
        (inner.right_top(), Vec2::new(-arm, 0.0), Vec2::new(0.0, arm)),
        (inner.left_bottom(), Vec2::new(arm, 0.0), Vec2::new(0.0, -arm)),
        (inner.right_bottom(), Vec2::new(-arm, 0.0), Vec2::new(0.0, -arm)),
    ];
    for (origin, dx, dy) in corners {
        painter.line_segment([origin, origin + dx], bracket_stroke);
        painter.line_segment([origin, origin + dy], bracket_stroke);
    }

    // Subtle center camcorder crosshair reticle
    let center = rect.center();
    let cross_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 235, 230, 75));
    painter.line_segment(
        [Pos2::new(center.x - 10.0, center.y), Pos2::new(center.x - 3.0, center.y)],
        cross_stroke,
    );
    painter.line_segment(
        [Pos2::new(center.x + 3.0, center.y), Pos2::new(center.x + 10.0, center.y)],
        cross_stroke,
    );
    painter.line_segment(
        [Pos2::new(center.x, center.y - 10.0), Pos2::new(center.x, center.y - 3.0)],
        cross_stroke,
    );
    painter.line_segment(
        [Pos2::new(center.x, center.y + 3.0), Pos2::new(center.x, center.y + 10.0)],
        cross_stroke,
    );

    // Top-left blinking red REC indicator + tape label
    let t = state.sequence.current_time.max(0.0) + (state.play_frame_counter as f64 / 60.0);
    let blink_on = ((t * 1.6) as u64).is_multiple_of(2);
    let rec_dot_pos = Pos2::new(inner.left() + 18.0, inner.top() + 18.0);
    painter.circle_filled(
        rec_dot_pos,
        5.5,
        if blink_on {
            Color32::from_rgb(235, 38, 38)
        } else {
            Color32::from_rgba_unmultiplied(150, 24, 24, 110)
        },
    );
    let label = if state.custom_gameplay.found_footage_label.trim().is_empty() {
        "REC  VHS-C  CAM #04".to_string()
    } else {
        state.custom_gameplay.found_footage_label.clone()
    };
    let shadow_col = Color32::from_rgba_unmultiplied(0, 0, 0, 200);
    let text_col = Color32::from_rgba_unmultiplied(238, 242, 236, 232);
    let mono_14 = FontId::monospace(14.0);
    let mono_12 = FontId::monospace(12.0);
    let label_pos = Pos2::new(rec_dot_pos.x + 14.0, inner.top() + 10.0);
    painter.text(label_pos + Vec2::splat(1.0), Align2::LEFT_TOP, &label, mono_14.clone(), shadow_col);
    painter.text(label_pos, Align2::LEFT_TOP, &label, mono_14.clone(), text_col);

    // Top-right live timecode `02:14:XX` + flashlight pill (shifted left in Editor so it never overlaps the XYZ compass!)
    let right_pad = if state.runtime_mode == super::StudioRuntimeMode::PlayInHorizon {
        12.0
    } else {
        76.0
    };
    let secs = (t as u64) % 60;
    let mins = 14 + ((t as u64) / 60) % 45;
    let frames = ((t.fract() * 30.0) as u64) % 30;
    let tc = format!("SP  02:{mins:02}:{secs:02}:{frames:02}");
    let tc_pos = Pos2::new(inner.right() - right_pad, inner.top() + 10.0);
    painter.text(tc_pos + Vec2::splat(1.0), Align2::RIGHT_TOP, &tc, mono_14.clone(), shadow_col);
    painter.text(tc_pos, Align2::RIGHT_TOP, &tc, mono_14, text_col);

    if state.custom_gameplay.flashlight_enabled {
        let fl_text = if state.custom_gameplay.flashlight_on {
            "[T] LINTERNA: ON"
        } else {
            "[T] LINTERNA: OFF"
        };
        let fl_col = if state.custom_gameplay.flashlight_on {
            Color32::from_rgb(245, 224, 152)
        } else {
            Color32::from_rgb(165, 170, 175)
        };
        let fl_pos = Pos2::new(inner.right() - right_pad, inner.top() + 30.0);
        painter.text(fl_pos + Vec2::splat(1.0), Align2::RIGHT_TOP, fl_text, mono_12.clone(), shadow_col);
        painter.text(fl_pos, Align2::RIGHT_TOP, fl_text, mono_12.clone(), fl_col);
    }

    // Bottom-left VHS date stamp
    let date_pos = Pos2::new(inner.left() + 12.0, inner.bottom() - 10.0);
    let date_str = "OCT 31 1998   02:14 AM   KM 14";
    painter.text(date_pos + Vec2::splat(1.0), Align2::LEFT_BOTTOM, date_str, mono_12.clone(), shadow_col);
    painter.text(
        date_pos,
        Align2::LEFT_BOTTOM,
        date_str,
        mono_12.clone(),
        Color32::from_rgba_unmultiplied(215, 222, 214, 195),
    );

    // Top-center active horror mission / objective banner
    if state.pov_horror_runtime.phase != super::PovHorrorPhase::Ended
        && state.ui_config.hud.show_objective
        && !state.ui_config.hud.objective_text.trim().is_empty()
    {
        let obj = state.ui_config.hud.objective_text.trim();
        let is_urgent = obj.contains("Sal del túnel")
            || obj.contains("CORRE")
            || obj.contains("ESCAPA")
            || obj.contains("RUN");
        let accent = if is_urgent {
            Color32::from_rgb(235, 58, 52)
        } else {
            Color32::from_rgb(222, 206, 150)
        };
        let max_w = (rect.width() * 0.56).clamp(220.0, 560.0);
        let galley = painter.layout(obj.to_string(), FontId::monospace(13.5), Color32::WHITE, max_w - 28.0);
        let box_w = (galley.size().x + 28.0).max(160.0);
        let box_h = galley.size().y + 18.0;
        let box_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, inner.top() + 44.0 + box_h * 0.5),
            Vec2::new(box_w, box_h),
        );
        painter.rect_filled(
            box_rect,
            CornerRadius::same(3),
            Color32::from_rgba_unmultiplied(6, 8, 10, 195),
        );
        painter.rect_stroke(
            box_rect,
            CornerRadius::same(3),
            Stroke::new(1.2, accent),
            StrokeKind::Inside,
        );
        painter.galley(
            Pos2::new(box_rect.left() + 14.0, box_rect.top() + 9.0),
            galley,
            if is_urgent { Color32::from_rgb(255, 210, 205) } else { Color32::WHITE },
        );
    }

    // Minimal natural found-footage lower-third spoken caption (zero intrusive RPG boxes!)
    if state.pov_horror_runtime.phase != super::PovHorrorPhase::Ended
        && state.pov_horror_runtime.caption_remaining_s > 0.01
        && !state.pov_horror_runtime.caption_text.trim().is_empty()
    {
        let fade = (state.pov_horror_runtime.caption_remaining_s / 0.45).clamp(0.0, 1.0);
        let alpha = (fade * 240.0) as u8;
        let max_w = (rect.width() * 0.70).clamp(240.0, 680.0);
        let galley = painter.layout(
            state.pov_horror_runtime.caption_text.clone(),
            FontId::proportional(16.0),
            Color32::from_rgba_unmultiplied(245, 245, 240, alpha),
            max_w - 28.0,
        );
        let box_w = galley.size().x + 28.0;
        let box_h = galley.size().y + 16.0;
        let box_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, inner.bottom() - 44.0 - box_h * 0.5),
            Vec2::new(box_w, box_h),
        );
        painter.rect_filled(
            box_rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(4, 5, 7, ((fade * 175.0) as u8).min(200)),
        );
        painter.galley(
            Pos2::new(box_rect.left() + 14.0, box_rect.top() + 8.0),
            galley,
            Color32::from_rgba_unmultiplied(246, 246, 242, alpha),
        );
    }

    // Procedural full-screen VHS static snow & horizontal tracking tear storm!
    let static_lvl = state.pov_horror_runtime.static_intensity.clamp(0.0, 1.0);
    if static_lvl > 0.01 {
        let clip_painter = painter.with_clip_rect(rect);
        let base_alpha = (static_lvl * 228.0) as u8;
        clip_painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(16, 17, 20, base_alpha),
        );
        let mut seed = state
            .play_frame_counter
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407)
            ^ ((state.pov_horror_runtime.phase_time_s * 1000.0) as u64);
        let mut next_u32 = || -> u32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as u32
        };

        // Flickering snowy horizontal VHS noise blocks & static streaks
        let stripe_count = (190.0 * static_lvl).round() as usize;
        for _ in 0..stripe_count {
            let rx = (next_u32() % 1000) as f32 / 1000.0;
            let ry = (next_u32() % 1000) as f32 / 1000.0;
            let rw = 0.04 + ((next_u32() % 420) as f32 / 1000.0);
            let rh = 1.5 + ((next_u32() % 8) as f32);
            let shade = 95 + (next_u32() % 155) as u8;
            let a = ((80.0 + (next_u32() % 165) as f32) * static_lvl).min(245.0) as u8;
            let bar = Rect::from_min_size(
                Pos2::new(rect.left() + rx * rect.width(), rect.top() + ry * rect.height()),
                Vec2::new(rw * rect.width(), rh),
            );
            clip_painter.rect_filled(
                bar,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(shade, shade, shade.saturating_add(4), a),
            );
        }

        // Thick rolling VHS tracking tear bands (chromatic RGB offset bars)
        for band_idx in 0..4 {
            let speed = 1.4 + band_idx as f32 * 0.55;
            let y_norm = ((t as f32 * speed + band_idx as f32 * 0.27).fract()).clamp(0.0, 1.0);
            let bh = (10.0 + (next_u32() % 22) as f32) * static_lvl;
            let by = rect.top() + y_norm * rect.height();
            let band_rect = Rect::from_min_size(Pos2::new(rect.left(), by), Vec2::new(rect.width(), bh));
            clip_painter.rect_filled(
                band_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(220, 226, 232, (145.0 * static_lvl) as u8),
            );
            let chroma_rect = Rect::from_min_size(
                Pos2::new(rect.left(), by + bh * 0.65),
                Vec2::new(rect.width(), (bh * 0.35).max(2.0)),
            );
            clip_painter.rect_filled(
                chroma_rect,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(210, 42, 60, (115.0 * static_lvl) as u8),
            );
        }
    }

    // Found-footage tape-end blackout screen (`PovHorrorPhase::Ended`)
    if state.pov_horror_runtime.phase == super::PovHorrorPhase::Ended {
        let clip_painter = painter.with_clip_rect(rect);
        clip_painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(3, 3, 5));
        // Subtle VHS scanlines
        let mut sy = rect.top();
        while sy < rect.bottom() {
            clip_painter.line_segment(
                [Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 10)),
            );
            sy += 4.0;
        }
        let title = if state.pov_horror.end_title.trim().is_empty() {
            "FIN DE LA CINTA #04"
        } else {
            state.pov_horror.end_title.trim()
        };
        let sub = if state.pov_horror.end_subtitle.trim().is_empty() {
            "SEÑAL PERDIDA"
        } else {
            state.pov_horror.end_subtitle.trim()
        };
        let c = rect.center();
        clip_painter.text(
            Pos2::new(c.x, c.y - 24.0),
            Align2::CENTER_CENTER,
            title,
            FontId::monospace(28.0),
            Color32::from_rgb(236, 236, 232),
        );
        clip_painter.text(
            Pos2::new(c.x, c.y + 12.0),
            Align2::CENTER_CENTER,
            sub,
            FontId::monospace(14.0),
            Color32::from_rgb(196, 62, 58),
        );
        clip_painter.text(
            Pos2::new(c.x, c.y + 56.0),
            Align2::CENTER_CENTER,
            "[R] Reiniciar cinta    |    [Shift+F5] Volver al Editor",
            FontId::monospace(13.0),
            Color32::from_rgb(150, 155, 160),
        );
    }
}

/// Renders crisp cinematic letterbox bars and fade-to-black curtain driven by `CutscenePlayer`.
fn draw_cutscene_letterbox_overlay(painter: &egui::Painter, rect: Rect, letterbox: f32, fade: f32) {
    let painter = painter.with_clip_rect(rect);
    let lb = letterbox.clamp(0.0, 1.0);
    if lb > 0.005 {
        let bar_h = (rect.height() * 0.135 * lb).floor().max(2.0);
        let top_bar = Rect::from_min_size(rect.min, Vec2::new(rect.width(), bar_h));
        let bot_bar = Rect::from_min_size(
            Pos2::new(rect.left(), rect.bottom() - bar_h),
            Vec2::new(rect.width(), bar_h),
        );
        painter.rect_filled(top_bar, CornerRadius::ZERO, Color32::BLACK);
        painter.rect_filled(bot_bar, CornerRadius::ZERO, Color32::BLACK);
        if bar_h >= 24.0 {
            painter.text(
                Pos2::new(rect.right() - 14.0, rect.bottom() - bar_h * 0.5),
                Align2::RIGHT_CENTER,
                "[Space / Esc] Skip Cutscene",
                FontId::monospace(10.5),
                Color32::from_gray(170),
            );
        }
    }
    let f = fade.clamp(0.0, 1.0);
    if f > 0.01 {
        painter.rect_filled(
            rect,
            CornerRadius::ZERO,
            Color32::from_black_alpha((f * 255.0).round() as u8),
        );
    }
}

/// Compact, non-intrusive Start-Here checklist card shown ONLY when explicitly requested via
/// `Help -> Show Start-Here Checklist`. Docked neatly in the top-right below the axis gizmo
/// so it never covers the viewport center or collides with the tool rail or hotbar.
fn draw_start_here_checklist(
    state: &mut StudioState,
    ui: &mut egui::Ui,
    rect: Rect,
    camera_binding: ViewportCameraBinding,
) {
    if rect.width() < 460.0 || rect.height() < 300.0 {
        return;
    }
    let has_spawn = !state.scene_registry.scenes.is_empty();
    let has_npc = !state.sequence.actors.is_empty() || !state.rpg_project.prefabs.is_empty();
    let has_dialogue = !state.dialogue_tree.passages.is_empty();
    let has_quest = !state.rpg_project.quests.is_empty();

    let has_axis_gizmo = matches!(
        camera_binding,
        ViewportCameraBinding::EditorPerspective | ViewportCameraBinding::DirectorTimeline
    );
    let card_w = 228.0f32;
    let top_offset = if has_axis_gizmo { 92.0 } else { 12.0 };
    let card_pos = Pos2::new(
        (rect.right() - card_w - 12.0).max(rect.left() + 12.0),
        (rect.top() + top_offset).min((rect.bottom() - 180.0).max(rect.top() + 12.0)),
    );

    let mut launch_rpg = false;
    let mut dismiss = false;
    Area::new(Id::unique("studio_start_here_checklist"))
        .fixed_pos(card_pos)
        .order(Order::Foreground)
        .show(ui.ctx(), |ui| {
            theme::overlay_pill_frame().show(ui, |ui| {
                ui.set_width(card_w - 14.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Start Here Checklist")
                            .strong()
                            .size(11.5)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::icon_button(
                            ui,
                            18.0,
                            false,
                            true,
                            "Dismiss checklist",
                            theme::paint_close_x,
                        )
                        .clicked()
                        {
                            dismiss = true;
                        }
                    });
                });
                ui.separator();
                for (done, label) in [
                    (has_spawn, "1. Scene Spawn / Region"),
                    (has_npc, "2. Add NPC or Prefab"),
                    (has_dialogue, "3. Author Dialogue Tree"),
                    (has_quest, "4. Add RPG Quest & Loot"),
                ] {
                    let mark = if done { "[x]" } else { "[ ]" };
                    let col = if done {
                        theme::ACCENT_GREEN_BRIGHT
                    } else {
                        theme::TEXT_SECONDARY
                    };
                    ui.label(
                        RichText::new(format!("{mark} {label}"))
                            .monospace()
                            .size(10.5)
                            .color(col),
                    );
                }
                ui.add_space(2.0);
                if theme::styled_button(
                    ui,
                    "Open RPG: Emerald Vale",
                    theme::ButtonRole::Secondary,
                )
                .clicked()
                {
                    launch_rpg = true;
                }
            });
        });
    if dismiss {
        state.start_here_dismissed = true;
    }
    if launch_rpg {
        state.start_here_dismissed = true;
        state.pending_commands.push(StudioCommand::LaunchShowcase(
            super::StudioShowcaseKind::EmeraldValeRpg,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::super::BuiltinPropKind;
    use super::*;
    use studio_cinematics::ParticleKind;

    #[test]
    fn viewport_pie_detection_excludes_standalone_mode() {
        let mut state = StudioState::default();
        assert!(!is_playing_in_editor_viewport(
            &state,
            PRIMARY_VIEWPORT_ID,
            ViewportCameraBinding::EditorPerspective,
        ));

        state.enter_play_mode();
        assert!(is_playing_in_editor_viewport(
            &state,
            PRIMARY_VIEWPORT_ID,
            ViewportCameraBinding::LiveMinecraftPlayer,
        ));

        state.standalone_mode = true;
        assert!(!is_playing_in_editor_viewport(
            &state,
            PRIMARY_VIEWPORT_ID,
            ViewportCameraBinding::LiveMinecraftPlayer,
        ));
    }

    #[test]
    fn viewport_camera_focus_and_reset_targets_selection_or_world_spawn() {
        let mut state = StudioState {
            world_spawn: Vec3::new(10.0, 64.0, -8.0),
            ..Default::default()
        };
        let light_pos = Vec3::new(24.0, 70.0, 12.0);
        let light_idx = state.insert_warm_point_light_at(light_pos);
        state.selection = Selection::SceneLight(light_idx);

        focus_or_reset_viewport_camera(&mut state, PRIMARY_VIEWPORT_ID, false);
        let expected_light = state.cinematics.lighting.lights[light_idx].position;
        assert!((state.primary_viewport().editor_camera.target - expected_light).length() < 1e-4);

        focus_or_reset_viewport_camera(&mut state, PRIMARY_VIEWPORT_ID, true);
        let expected_spawn = state.world_spawn + Vec3::Y * 1.2;
        assert!((state.primary_viewport().editor_camera.target - expected_spawn).length() < 1e-4);
    }

    #[test]
    fn viewport_header_and_slot_render_across_widths_pie_standalone_and_start_here() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();

        // Render narrow (320px), medium (560px), and wide (960px) editor viewports
        for width in [320.0f32, 560.0, 960.0] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 480.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
                });
            });
            out.textures_delta.clear();
        }

        // First frame auto-suppressed the blocking Start-Here card
        assert!(state.start_here_dismissed);

        // Explicitly opting in via Help -> Show Start-Here Checklist renders cleanly
        state.start_here_dismissed = false;
        let raw_wide = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw_wide.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
            });
        });
        out.textures_delta.clear();
        assert!(!state.start_here_dismissed);

        // Play-in-Editor (with emerald header & border) and Standalone Mode (zero editor chrome)
        state.enter_play_mode();
        let mut out = ctx.run_ui(raw_wide.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
            });
        });
        out.textures_delta.clear();

        state.standalone_mode = true;
        let mut out = ctx.run_ui(raw_wide.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
            });
        });
        out.textures_delta.clear();

        // AI Chat Workspace Unity Spark floating pills (activity + play/time/snap) render cleanly
        state.standalone_mode = false;
        state.exit_play_mode();
        state.set_workspace(Workspace::AiChat);
        state.acp_chat.bridge_listening = true;
        state.acp_chat.last_activity_pill = "Built 4-shot Cave Fall sequence".to_string();
        let mut out = ctx.run_ui(raw_wide, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn viewport_box_select_projects_visible_objects_and_supports_shift_extend() {
        let mut state = StudioState::default();
        // Frame camera clearly looking at origin (0, 1.2, 0)
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let aspect = rect.width() / rect.height();
        let (view_proj, _) = state
            .primary_viewport()
            .view_proj(&state.sequence, &state.telemetry, aspect);

        // Place a visible light, a disabled light, an emitter, an interaction, a prop, and a live entity near center
        let light_vis = state.insert_warm_point_light_at(Vec3::new(0.0, 1.2, 0.0));
        let light_hidden = state.insert_warm_point_light_at(Vec3::new(0.1, 1.2, 0.0));
        state.cinematics.lighting.lights[light_hidden].enabled = false;
        let emitter_idx =
            state.insert_particle_emitter_at(ParticleKind::Magic, Vec3::new(0.2, 1.2, 0.0));
        let inter_idx = state.insert_trigger_zone_at(Vec3::new(-0.2, 1.2, 0.0));
        let prop_idx =
            state.insert_builtin_prop_at(BuiltinPropKind::WoodenCrate, Vec3::new(0.3, 1.0, 0.0));
        state.telemetry.entities.push(super::super::LiveEntityEntry {
            id: 42,
            kind: "minecraft:villager".to_string(),
            custom_name: Some("Elder Rowan".to_string()),
            pos: Vec3::new(-0.3, 0.8, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            is_mob: true,
        });

        // Tiny marquee (< 8x8 px) is ignored
        let tiny = Rect::from_min_size(Pos2::new(398.0, 298.0), Vec2::new(5.0, 5.0));
        assert_eq!(apply_box_select(&mut state, view_proj, rect, tiny, false), 0);

        // Full viewport marquee selects all visible objects and skips hidden light
        let count = apply_box_select(&mut state, view_proj, rect, rect.shrink(10.0), false);
        assert!(count >= 5, "expected at least 5 visible objects, got {count}");
        assert!(state.selection_set.contains(Selection::SceneLight(light_vis)));
        assert!(!state.selection_set.contains(Selection::SceneLight(light_hidden)));
        assert!(
            state
                .selection_set
                .contains(Selection::ParticleEmitter(emitter_idx))
        );
        assert!(state.selection_set.contains(Selection::Interaction(inter_idx)));
        assert!(state.selection_set.contains(Selection::CustomModel(prop_idx)));
        assert!(state.selection_set.contains(Selection::LiveEntity(42)));
        assert_eq!(state.selection_set.primary, Some(state.selection));

        // Shift+Box Select extends an existing selection instead of replacing it
        let extra = Selection::DirectorCamera;
        state.selection_set.set_only(extra);
        state.selection = extra;
        let _ = apply_box_select(&mut state, view_proj, rect, rect.shrink(10.0), true);
        assert!(state.selection_set.contains(extra));
        assert!(state.selection_set.contains(Selection::SceneLight(light_vis)));

        // Non-shift empty marquee clears selection cleanly
        let empty_corner = Rect::from_min_size(Pos2::new(2.0, 2.0), Vec2::new(14.0, 14.0));
        assert_eq!(
            apply_box_select(&mut state, view_proj, rect, empty_corner, false),
            0
        );
        assert!(state.selection_set.is_empty());
        assert_eq!(state.selection, Selection::WorldStage);
    }

    #[test]
    fn viewport_trigger_tags_axis_lock_and_mirror_header_render_cleanly() {
        use studio_gameplay::TriggerAction;

        let zone = WorldInteraction {
            id: "shrine_gate".to_string(),
            label: "Shrine Gate".to_string(),
            kind: InteractionKind::ZoneTrigger,
            position: Vec3::new(0.0, 1.5, 0.0),
            actions: vec![
                TriggerAction::ShowOverlayText {
                    text: "Welcome".to_string(),
                    duration_s: 3.0,
                },
                TriggerAction::PlayAnimation {
                    sequence_name: "intro".to_string(),
                    actor: String::new(),
                    blend_in: 0.15,
                    looping: false,
                },
            ],
            ..WorldInteraction::default()
        };
        assert_eq!(
            format_interaction_trigger_tag(&zone, "[F]"),
            "Zone: Shrine Gate -> 2 actions"
        );

        let npc = WorldInteraction {
            id: "elder_rowan".to_string(),
            label: String::new(),
            kind: InteractionKind::NpcTalk {
                npc_name: "Elder Rowan".to_string(),
            },
            position: Vec3::new(1.5, 1.0, 0.0),
            ..WorldInteraction::default()
        };
        assert_eq!(format_interaction_trigger_tag(&npc, "[F]"), "[F] Elder Rowan");

        // Render viewport with active trigger tags, axis lock badge, and sculpting mirror toggles
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        state.npc_world.interactions.push(zone);
        state.npc_world.interactions.push(npc);
        state.gizmo.axis_lock = Some(crate::gizmo::GizmoAxis::X);
        state.voxel.enabled = true;
        state.voxel.tool = crate::voxel_edit::VoxelEditTool::Extrude;
        state.voxel.mirror_x = true;

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 580.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn viewport_dungeons_overlays_hero_preview_request_and_all_ui_actions_work() {
        use studio_gameplay::{
            DungeonsFloatingNumber, DungeonsInventoryCategory, DungeonsMinimapCorner,
            DungeonsSelectedSlot, DungeonsVendorKind, FloatingNumberKind, GearSlot,
            UiMinimapCorner,
        };

        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState {
            dungeons_active: true,
            ..Default::default()
        };
        state.enter_play_mode();
        state.dungeons_engine.floating_numbers.push(DungeonsFloatingNumber {
            world_pos: state.dungeons_engine.player_pos + Vec3::Y * 2.0,
            text: "92!".to_string(),
            kind: FloatingNumberKind::Crit,
            age_s: 0.1,
            duration_s: 1.0,
        });

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0))),
            ..Default::default()
        };

        // Render every DungeonsPhase cleanly inside draw_viewport_slot (including PIE border)
        for phase in [
            DungeonsPhase::TitleMenu,
            DungeonsPhase::HeroSelect,
            DungeonsPhase::Playing,
            DungeonsPhase::InventoryOpen,
            DungeonsPhase::CampShop {
                vendor: DungeonsVendorKind::Blacksmith,
            },
            DungeonsPhase::CampShop {
                vendor: DungeonsVendorKind::VillageMerchant,
            },
            DungeonsPhase::CampShop {
                vendor: DungeonsVendorKind::CampElder,
            },
            DungeonsPhase::ControlsModal,
            DungeonsPhase::Victory,
            DungeonsPhase::Defeat,
        ] {
            state.dungeons_engine.phase = phase;
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
                });
            });
            out.textures_delta.clear();

            if phase == DungeonsPhase::InventoryOpen {
                let req = state
                    .dungeons_hero_preview_request
                    .as_ref()
                    .expect("InventoryOpen must request live 3D GPU hero preview");
                assert_eq!(req.0, format!("actor:{}", state.dungeons_engine.config.hero_skin));
                assert!((req.1 - state.dungeons_engine.hero_preview_yaw).abs() < 1e-4);
                assert!((req.2 - 0.14).abs() < 1e-4);
            } else {
                // HeroSelect renders the live articulated 3D Hero directly in the Dark Forest Glade!
                assert!(state.dungeons_hero_preview_request.is_none());
            }
        }

        // Verify every DungeonsUiAction emits audio feedback and updates state cleanly
        let _ = state.take_commands();
        state.dungeons_engine.phase = DungeonsPhase::TitleMenu;
        state.dungeons_engine.elapsed_s = 0.0;
        state.dungeons_hero_preview_texture = Some(egui::TextureId::Managed(7));
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::OpenHeroSelect,
            DungeonsPhase::TitleMenu,
        );
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::HeroSelect);
        assert!(state.dungeons_hero_preview_texture.is_none());

        state.dungeons_hero_preview_texture = Some(egui::TextureId::Managed(8));
        let skin_before = state.dungeons_engine.config.hero_skin.clone();
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::CycleHero(1),
            DungeonsPhase::HeroSelect,
        );
        assert_ne!(state.dungeons_engine.config.hero_skin, skin_before);
        assert!(state.dungeons_hero_preview_texture.is_none());

        state.dungeons_hero_preview_texture = Some(egui::TextureId::Managed(9));
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::SelectHeroSkin(2),
            DungeonsPhase::HeroSelect,
        );
        assert!(state.dungeons_hero_preview_texture.is_none());

        let yaw_before = state.dungeons_engine.hero_preview_yaw;
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::RotateHeroPreview(250),
            DungeonsPhase::HeroSelect,
        );
        assert!((state.dungeons_engine.hero_preview_yaw - yaw_before).abs() > 0.1);

        // CloseModal from HeroSelect returns to TitleMenu when elapsed_s <= 0.01
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::CloseModal,
            DungeonsPhase::HeroSelect,
        );
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::TitleMenu);

        let diff_before = state.dungeons_engine.config.difficulty;
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::CycleDifficulty(1),
            DungeonsPhase::TitleMenu,
        );
        assert_ne!(state.dungeons_engine.config.difficulty, diff_before);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::StartRun, DungeonsPhase::TitleMenu);
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::Playing);

        // CloseModal from HeroSelect returns to Playing when elapsed_s > 0.01
        state.dungeons_engine.elapsed_s = 1.5;
        state.dungeons_engine.phase = DungeonsPhase::HeroSelect;
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::CloseModal,
            DungeonsPhase::HeroSelect,
        );
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::Playing);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::ToggleMinimap, DungeonsPhase::Playing);
        assert!(!state.dungeons_engine.show_minimap);
        assert_eq!(state.ui_studio.minimap_corner, UiMinimapCorner::Hidden);

        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::CycleMinimapCorner,
            DungeonsPhase::Playing,
        );
        assert_eq!(
            state.dungeons_engine.minimap_corner,
            DungeonsMinimapCorner::BottomLeft
        );
        assert_eq!(state.ui_studio.minimap_corner, UiMinimapCorner::BottomLeft);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::ToggleControls, DungeonsPhase::Playing);
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::ControlsModal);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::CloseModal, DungeonsPhase::ControlsModal);
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::Playing);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::OpenInventory, DungeonsPhase::Playing);
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::InventoryOpen);

        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::SelectInventoryCategory(DungeonsInventoryCategory::Melee),
            DungeonsPhase::InventoryOpen,
        );
        assert_eq!(
            state.dungeons_engine.inventory_category,
            DungeonsInventoryCategory::Melee
        );
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::SelectInventorySlot(DungeonsSelectedSlot::EquippedArmor),
            DungeonsPhase::InventoryOpen,
        );
        assert_eq!(
            state.dungeons_engine.selected_slot,
            DungeonsSelectedSlot::EquippedArmor
        );

        state.dungeons_engine.emeralds = 250;
        state.dungeons_engine.enchantment_points = 3;
        handle_dungeons_ui_action(&mut state, DungeonsUiAction::EnchantItem(0, 0), DungeonsPhase::InventoryOpen);
        assert_eq!(state.dungeons_engine.enchantment_points, 2);

        let power_before = state.dungeons_engine.power_level();
        handle_dungeons_ui_action(&mut state, DungeonsUiAction::EquipItem(0), DungeonsPhase::InventoryOpen);
        assert!(state.dungeons_engine.power_level() >= power_before);

        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::UpgradeEquippedGear(GearSlot::Melee),
            DungeonsPhase::CampShop {
                vendor: DungeonsVendorKind::Blacksmith,
            },
        );
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::BuyShopItem(0),
            DungeonsPhase::CampShop {
                vendor: DungeonsVendorKind::VillageMerchant,
            },
        );
        let bp_len = state.dungeons_engine.backpack.len();
        handle_dungeons_ui_action(
            &mut state,
            DungeonsUiAction::SalvageItem(0),
            DungeonsPhase::InventoryOpen,
        );
        assert_eq!(state.dungeons_engine.backpack.len(), bp_len - 1);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::ResetRun, DungeonsPhase::Victory);
        assert_eq!(state.dungeons_engine.phase, DungeonsPhase::Playing);

        handle_dungeons_ui_action(&mut state, DungeonsUiAction::OpenUiDesigner, DungeonsPhase::Playing);
        assert!(!state.is_playing_experience());
        assert_eq!(state.workspace, Workspace::Ui);
        assert_eq!(state.status_message, "Opened Visual UI & Menu Designer");

        state.enter_play_mode();
        handle_dungeons_ui_action(&mut state, DungeonsUiAction::BackToEditor, DungeonsPhase::Playing);
        assert!(!state.is_playing_experience());

        let cmds = state.take_commands();
        let sound_count = cmds
            .iter()
            .filter(|c| matches!(c, StudioCommand::PlaySound { .. }))
            .count();
        assert!(
            sound_count >= 18,
            "expected audio feedback for every DungeonsUiAction, got {sound_count}"
        );
    }
}
