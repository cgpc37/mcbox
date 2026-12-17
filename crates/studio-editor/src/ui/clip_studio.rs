//! Animation **Clip Studio** & Interactive **Fighting Moveset / Test Dummy** Stage
//! (`AnimateStageMode::ClipStudio` & `AnimateStageMode::Moveset` inside `Workspace::Animate`).
//!
//! Shares the exact 1:1 coordinate & orbit camera convention with `studio-engine`'s
//! `AnimationStagePass` (`compute_anim_stage_camera`):
//! - Fighter stands upright at `(0, 0, 0)` facing `+Z`, floor at `y = 0.0`.
//! - Test Dummy stands at `dummy.position` (default `[0.0, 0.0, 1.35]`) facing `-Z`.
//! - `eye = target + Vec3::new(dist * pitch.cos() * yaw.sin(), dist * pitch.sin(), dist * pitch.cos() * yaw.cos())`
//! - `view = Mat4::look_at_rh(eye, target, Vec3::Y)`
//! - `proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect.max(0.1), 0.05, (dist * 8.0).max(200.0))`

use super::theme::{self, ButtonRole, PillTone};
use super::{StudioCommand, StudioState, rig_palette_for_skin};
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Key, Layout, Margin,
    PointerButton, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use glam::{Mat4, Vec3, Vec4};
use std::collections::{BTreeMap, BTreeSet};
use studio_timeline::{
    ActorAnimController, AnimNotifyKind, AnimWindow, AnimWindowKind, AnimationClip,
    AnimationClipLibrary, BoneId, BoneMask, ClipScope, ClipTargetKind, CombatDummyState,
    CombatInput, ComboEdge, EvaluatedBone, EvaluatedMeshPart, Interpolation, MovesetAction,
    MovesetAsset, MovesetLibrary, NlaStrip, RigTrack, hitbox_overlaps_aabb,
};

/// Preset Minecraft 26.3 mobs available for direct Clip Studio mob previewing.
pub const PREVIEW_MOB_KINDS: [(&str, &str); 7] = [
    ("minecraft:warden", "Warden"),
    ("minecraft:zombie", "Zombie"),
    ("minecraft:skeleton", "Skeleton"),
    ("minecraft:iron_golem", "Iron Golem"),
    ("minecraft:creeper", "Creeper"),
    ("minecraft:enderman", "Enderman"),
    ("minecraft:villager", "Villager"),
];

/// Segmented sub-mode inside the `Animate` workspace viewport header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AnimateStageMode {
    #[default]
    Scene,
    ClipStudio,
    Moveset,
}

impl AnimateStageMode {
    pub const ALL: [Self; 3] = [Self::Scene, Self::ClipStudio, Self::Moveset];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Scene => "Scene",
            Self::ClipStudio => "Clip Studio",
            Self::Moveset => "Moveset",
        }
    }

    pub const fn short_hint(self) -> &'static str {
        match self {
            Self::Scene => "3D Horizon scene viewport with keyframe & NLA playback",
            Self::ClipStudio => {
                "Isolated 3D animation clip authoring with bone posing, combat windows & notifies"
            }
            Self::Moveset => {
                "Interactive fighting combo graph & live 3D Test Dummy combat arena"
            }
        }
    }
}

/// Scope filter for the Clip Studio left clip library sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClipScopeFilter {
    #[default]
    All,
    BuiltIn,
    Global,
    Project,
}

impl ClipScopeFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::BuiltIn, Self::Global, Self::Project];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::BuiltIn => "Built-In",
            Self::Global => "Global",
            Self::Project => "Project",
        }
    }

    pub const fn matches(self, scope: ClipScope) -> bool {
        matches!(
            (self, scope),
            (Self::All, _)
                | (Self::BuiltIn, ClipScope::BuiltIn)
                | (Self::Global, ClipScope::Global)
                | (Self::Project, ClipScope::Project)
        )
    }
}

/// Complete persistent state for the `Clip Studio` and `Moveset` stages inside `StudioState`.
#[derive(Clone, Debug)]
pub struct AnimStageState {
    pub mode: AnimateStageMode,
    pub texture_id: Option<egui::TextureId>,
    pub viewport_px: [u32; 2],
    pub needs_render: bool,
    pub is_visible_this_frame: bool,

    // Orbit camera (exact 1:1 convention with `studio-engine`'s `AnimationStagePass`)
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_deg: f32,

    // Clip Studio state
    pub selected_clip_id: String,
    pub clip_time_s: f32,
    pub playing: bool,
    pub playback_speed: f32,
    pub selected_bone: String,
    pub show_skeleton: bool,
    pub show_hitboxes: bool,
    pub show_hurtboxes: bool,
    pub show_cancel_ring: bool,
    pub preview_actor_skin: String,
    pub preview_mob_kind: String,
    pub preview_bbmodel_idx: Option<usize>,
    pub clip_scope_filter: ClipScopeFilter,
    pub clip_search: String,
    pub selected_window_id: Option<u64>,
    pub selected_notify_id: Option<u64>,
    pub bbmodel_import_status: Option<String>,

    // Moveset / Fighting Dummy arena state
    pub selected_moveset_id: String,
    pub selected_action_id: String,
    pub controller: ActorAnimController,
    pub dummy: CombatDummyState,
    pub dummy_hit_windows: BTreeSet<u64>,
    pub last_notifies: Vec<String>,
    pub arena_running: bool,
    pub sim_move_speed: f32,
    pub fighter_pos: Vec3,
    pub last_combo_label: String,

    // Live cached stage visual flags (consumed by both HUD overlays and `studio-engine`)
    pub pulse_time_s: f32,
    pub active_hitboxes: Vec<AnimWindow>,
    pub in_cancel_window: bool,
    pub invulnerable: bool,
    pub guarding: bool,
    pub parrying: bool,
    pub camera_shake_s: f32,
    pub camera_shake_intensity: f32,
}

impl Default for AnimStageState {
    fn default() -> Self {
        let starter_moveset = MovesetAsset::brawler_starter();
        let controller = ActorAnimController::with_moveset(&starter_moveset);
        Self {
            mode: AnimateStageMode::Scene,
            texture_id: None,
            viewport_px: [640, 480],
            needs_render: true,
            is_visible_this_frame: false,
            target: Vec3::new(0.0, 0.95, 0.25),
            yaw: 0.58,
            pitch: 0.22,
            distance: 4.6,
            fov_deg: 36.0,
            selected_clip_id: "light_jab".to_string(),
            clip_time_s: 0.18,
            playing: false,
            playback_speed: 1.0,
            selected_bone: "RightArm".to_string(),
            show_skeleton: true,
            show_hitboxes: true,
            show_hurtboxes: true,
            show_cancel_ring: true,
            preview_actor_skin: "steve".to_string(),
            preview_mob_kind: "minecraft:warden".to_string(),
            preview_bbmodel_idx: None,
            clip_scope_filter: ClipScopeFilter::All,
            clip_search: String::new(),
            selected_window_id: None,
            selected_notify_id: None,
            bbmodel_import_status: None,
            selected_moveset_id: "brawler_starter".to_string(),
            selected_action_id: "light_1".to_string(),
            controller,
            dummy: CombatDummyState::default(),
            dummy_hit_windows: BTreeSet::new(),
            last_notifies: Vec::new(),
            arena_running: true,
            sim_move_speed: 0.0,
            fighter_pos: Vec3::ZERO,
            last_combo_label: String::new(),
            pulse_time_s: 0.0,
            active_hitboxes: Vec::new(),
            in_cancel_window: false,
            invulnerable: false,
            guarding: false,
            parrying: false,
            camera_shake_s: 0.0,
            camera_shake_intensity: 0.0,
        }
    }
}

impl AnimStageState {
    /// Computes the exact 3D camera eye position matching `AnimationStagePass::compute_anim_stage_camera` 1:1.
    #[inline]
    pub fn camera_eye(&self) -> Vec3 {
        let dist = self.distance.clamp(1.2, 60.0);
        let pitch = self.pitch.clamp(-1.45, 1.45);
        self.target
            + Vec3::new(
                dist * pitch.cos() * self.yaw.sin(),
                dist * pitch.sin(),
                dist * pitch.cos() * self.yaw.cos(),
            )
    }

    /// Computes `(eye, view, proj * view)` matching `AnimationStagePass::compute_anim_stage_camera` 1:1.
    #[inline]
    pub fn camera_matrices(&self, aspect: f32) -> (Vec3, Mat4, Mat4) {
        let dist = self.distance.clamp(1.2, 60.0);
        let eye = self.camera_eye();
        let view = Mat4::look_at_rh(eye, self.target, Vec3::Y);
        let proj = Mat4::perspective_rh(
            self.fov_deg.to_radians(),
            aspect.max(0.1),
            0.05,
            (dist * 8.0).max(200.0),
        );
        (eye, view, proj * view)
    }

    /// Unprojects pointer position `pos` inside `rect` into an exact world-space ray
    /// `(origin, dir.normalize())` matching `AnimationStagePass` projection 1:1.
    pub fn screen_to_world_ray(&self, rect: Rect, pos: Pos2) -> (Vec3, Vec3) {
        let w = rect.width().max(1.0);
        let h = rect.height().max(1.0);
        let aspect = (w / h).max(0.1);
        let (eye, _view, vp) = self.camera_matrices(aspect);
        let inv = vp.inverse();

        let x_ndc = ((pos.x - rect.left()) / w) * 2.0 - 1.0;
        let y_ndc = 1.0 - ((pos.y - rect.top()) / h) * 2.0;

        let near_h = inv * Vec4::new(x_ndc, y_ndc, 0.0, 1.0);
        let far_h = inv * Vec4::new(x_ndc, y_ndc, 1.0, 1.0);
        let near = if near_h.w.abs() > 1e-6 {
            near_h.truncate() / near_h.w
        } else {
            eye
        };
        let far = if far_h.w.abs() > 1e-6 {
            far_h.truncate() / far_h.w
        } else {
            self.target
        };
        let delta = far - near;
        let dir = if delta.length_squared() > 1e-10 {
            delta.normalize()
        } else {
            (self.target - eye).normalize_or(Vec3::NEG_Z)
        };
        (near, dir)
    }

    /// Computes camera orthonormal `(right, up, forward)` vectors for smooth panning.
    fn camera_basis(&self) -> (Vec3, Vec3, Vec3) {
        let eye = self.camera_eye();
        let forward = (self.target - eye).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(forward).normalize_or(Vec3::Y);
        (right, up, forward)
    }

    /// Frames the stage camera ideally for the active `AnimateStageMode`:
    /// - `ClipStudio`: centers on the Fighter at `(0, 0, 0)`.
    /// - `Moveset`: side-3/4 fighting camera framing both Fighter `(0,0,0)` and Test Dummy `(0,0,1.35)`.
    pub fn frame_for_mode(&mut self) {
        match self.mode {
            AnimateStageMode::ClipStudio => {
                self.target = Vec3::new(0.0, 0.96, 0.0);
                self.yaw = 0.58;
                self.pitch = 0.22;
                self.distance = 4.6;
                self.fov_deg = 36.0;
                self.needs_render = true;
            }
            AnimateStageMode::Moveset => {
                let mid_z = (self.fighter_pos.z + self.dummy.position.z) * 0.5;
                self.target = Vec3::new(0.0, 0.95, mid_z.clamp(0.25, 1.6));
                self.yaw = 1.18;
                self.pitch = 0.20;
                self.distance = 4.6;
                self.fov_deg = 36.0;
                self.needs_render = true;
            }
            AnimateStageMode::Scene => {
                self.needs_render = false;
            }
        }
    }

    /// Switches into `ClipStudio` mode targeting `clip_id`, resetting the playhead & camera cleanly.
    pub fn open_clip_in_studio(&mut self, clip_id: &str) {
        self.mode = AnimateStageMode::ClipStudio;
        self.selected_clip_id = clip_id.to_string();
        self.clip_time_s = 0.0;
        self.playing = false;
        self.selected_window_id = None;
        self.selected_notify_id = None;
        self.frame_for_mode();
    }

    /// Looks up the active clip in `lib` (falling back to the first clip if the selected ID is missing).
    pub fn active_clip<'a>(&self, lib: &'a AnimationClipLibrary) -> Option<&'a AnimationClip> {
        lib.find(&self.selected_clip_id)
            .or_else(|| lib.clips.first())
    }

    /// Looks up the active moveset in `lib` (falling back to the first moveset if missing).
    pub fn active_moveset<'a>(&self, lib: &'a MovesetLibrary) -> Option<&'a MovesetAsset> {
        lib.find(&self.selected_moveset_id)
            .or_else(|| lib.movesets.first())
    }

    /// Resets the Moveset Fighting Dummy, Fighter position, combo counter, and notify log.
    pub fn reset_arena(&mut self, moveset_lib: &MovesetLibrary) {
        self.dummy.reset();
        self.fighter_pos = Vec3::ZERO;
        self.dummy_hit_windows.clear();
        self.last_combo_label.clear();
        self.last_notifies.clear();
        self.active_hitboxes.clear();
        self.in_cancel_window = false;
        self.invulnerable = false;
        self.guarding = false;
        self.parrying = false;
        self.camera_shake_s = 0.0;
        if let Some(ms) = self.active_moveset(moveset_lib) {
            self.controller = ActorAnimController::with_moveset(ms);
            self.controller.set_locomotion(self.sim_move_speed, ms);
        } else {
            self.controller = ActorAnimController::default();
        }
        self.needs_render = true;
    }

    /// Feeds a [`CombatInput`] into the Moveset Arena [`ActorAnimController`].
    /// Returns `true` if the input executed a transition or was buffered for the next cancel window.
    pub fn trigger_arena_input(
        &mut self,
        input: CombatInput,
        moveset_lib: &MovesetLibrary,
        clip_lib: &AnimationClipLibrary,
    ) -> bool {
        let Some(ms) = self.active_moveset(moveset_lib) else {
            return false;
        };
        if self.controller.moveset_id.as_deref() != Some(ms.id.as_str()) {
            self.controller.set_moveset(ms);
        }
        let prev_action = self.controller.current_action_id.clone();
        let prev_clip = self.controller.current_clip_id.clone();
        let prev_time = self.controller.current_time_s;

        // If Guard is pressed while already guarding, release guard cleanly.
        if input == CombatInput::Guard
            && self
                .controller
                .current_action_id
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case("guard"))
        {
            self.controller.release_guard(ms);
            self.dummy_hit_windows.clear();
            self.needs_render = true;
            return true;
        }

        let accepted = self.controller.send_input(input, ms, clip_lib);
        if accepted {
            let switched = self.controller.current_action_id != prev_action
                || self.controller.current_clip_id != prev_clip
                || self.controller.current_time_s < prev_time;
            if switched {
                self.dummy_hit_windows.clear();
                if let Some(act_id) = self.controller.current_action_id.as_deref() {
                    self.selected_action_id = act_id.to_string();
                    if let Some(act) = ms.find_action(act_id) {
                        self.last_combo_label = act.name.clone();
                    }
                }
            }
            self.needs_render = true;
        }
        accepted
    }

    /// Evaluates the stage Fighter humanoid rig at the current `ClipStudio` or `Moveset` pose.
    /// Useful for 3D bone picking, OBB hitbox tests, and `studio-engine`'s `AnimationStagePass`.
    pub fn evaluate_stage_fighter_rig(
        &self,
        clip_lib: &AnimationClipLibrary,
    ) -> (Vec<EvaluatedBone>, Vec<EvaluatedMeshPart>) {
        let (_, palette) = rig_palette_for_skin(&self.preview_actor_skin);
        let mut rig = RigTrack {
            name: "StageFighter".to_string(),
            skin_name: self.preview_actor_skin.clone(),
            palette,
            bendable_limbs: true,
            ..Default::default()
        };

        match self.mode {
            AnimateStageMode::Moveset => {
                rig.root_position
                    .set_key(0.0, self.fighter_pos, Interpolation::Linear);
                self.controller.evaluate_rig_pose(&rig, clip_lib)
            }
            AnimateStageMode::ClipStudio | AnimateStageMode::Scene => {
                let mut rots = BTreeMap::new();
                let mut root_offset = Vec3::ZERO;
                if let Some(clip) = self.active_clip(clip_lib) {
                    root_offset = clip.sample_root_offset(self.clip_time_s);
                    for bone in BoneId::ALL {
                        rots.insert(bone, clip.sample_humanoid_bone_rot(bone, self.clip_time_s));
                    }
                }
                rig.evaluate_from_clip_pose(&rots, root_offset)
            }
        }
    }

    /// Ray-picks the nearest humanoid bone joint/segment under screen position `pos` inside `rect`.
    pub fn pick_stage_bone(
        &self,
        rect: Rect,
        pos: Pos2,
        clip_lib: &AnimationClipLibrary,
    ) -> Option<String> {
        let (ray_o, ray_d) = self.screen_to_world_ray(rect, pos);
        let (bones, _) = self.evaluate_stage_fighter_rig(clip_lib);

        let mut best: Option<(f32, BoneId)> = None;
        for b in &bones {
            let p0 = b.world_pivot;
            let p1 = b.end_effector.unwrap_or_else(|| {
                if b.id == BoneId::Head {
                    b.world_matrix.transform_point3(Vec3::new(0.0, 0.35, 0.0))
                } else if b.id == BoneId::Body {
                    b.world_matrix.transform_point3(Vec3::new(0.0, 0.65, 0.0))
                } else {
                    p0
                }
            });
            let dist = ray_to_segment_distance(ray_o, ray_d, p0, p1);
            let pick_radius = match b.id {
                BoneId::Head | BoneId::Body => 0.28,
                BoneId::Root => 0.22,
                _ => 0.19,
            };
            if dist <= pick_radius && best.is_none_or(|(bd, _)| dist < bd) {
                best = Some((dist, b.id));
            }
        }
        best.map(|(_, id)| AnimationClip::bone_canonical_name(id).to_string())
    }

    /// Advances either `ClipStudio` playback or `Moveset` arena simulation (controller crossfades,
    /// buffered combo edges, fighter lunge impulses, OBB-vs-AABB dummy hitbox collision, hitstop
    /// impact freeze, knockback physics, and notify log).
    pub fn tick_stage(
        &mut self,
        dt: f32,
        moveset_lib: &MovesetLibrary,
        clip_lib: &AnimationClipLibrary,
    ) {
        let total_dt = dt.max(0.0);
        self.pulse_time_s += total_dt;
        if self.camera_shake_s > 0.0 {
            self.camera_shake_s = (self.camera_shake_s - total_dt).max(0.0);
        }

        match self.mode {
            AnimateStageMode::Scene => {}
            AnimateStageMode::ClipStudio => {
                if let Some(clip) = self.active_clip(clip_lib) {
                    let dur = clip.duration_s.max(0.01);
                    if self.playing && total_dt > 0.0 {
                        let raw = self.clip_time_s + total_dt * self.playback_speed.clamp(0.05, 4.0);
                        if clip.looping {
                            self.clip_time_s = raw.rem_euclid(dur);
                        } else if raw >= dur {
                            self.clip_time_s = dur;
                            self.playing = false;
                        } else {
                            self.clip_time_s = raw;
                        }
                        self.needs_render = true;
                    } else {
                        self.clip_time_s = self.clip_time_s.clamp(0.0, dur);
                    }
                    self.active_hitboxes = clip
                        .active_hitboxes_at(self.clip_time_s)
                        .into_iter()
                        .cloned()
                        .collect();
                    let (inv, grd, par) = clip.hurtbox_flags_at(self.clip_time_s);
                    self.invulnerable = inv;
                    self.guarding = grd;
                    self.parrying = par;
                    self.in_cancel_window = clip.is_in_cancel_window(self.clip_time_s, None);
                } else {
                    self.active_hitboxes.clear();
                    self.invulnerable = false;
                    self.guarding = false;
                    self.parrying = false;
                    self.in_cancel_window = false;
                }
            }
            AnimateStageMode::Moveset => {
                let ms = self.active_moveset(moveset_lib);
                if let Some(m) = ms {
                    if self.controller.moveset_id.as_deref() != Some(m.id.as_str()) {
                        self.controller.set_moveset(m);
                    }
                    self.controller.set_locomotion(self.sim_move_speed, m);
                }
                if !self.arena_running {
                    return;
                }

                // Substep <= 1/60s so fast combat hitboxes & cancel windows never get skipped.
                const MAX_STEP: f32 = 1.0 / 60.0;
                let mut remaining = total_dt;
                let mut ran_once = false;
                while remaining > 0.0 || !ran_once {
                    ran_once = true;
                    let step = remaining.min(MAX_STEP);
                    remaining = (remaining - step).max(0.0);

                    let prev_action = self.controller.current_action_id.clone();
                    let prev_clip = self.controller.current_clip_id.clone();
                    let prev_time = self.controller.current_time_s;

                    let out = self.controller.tick(step, ms, clip_lib);

                    let switched = self.controller.current_action_id != prev_action
                        || self.controller.current_clip_id != prev_clip
                        || self.controller.current_time_s < prev_time;
                    if switched {
                        self.dummy_hit_windows.clear();
                        if let Some(act_id) = self.controller.current_action_id.as_deref()
                            && let Some(act) = ms.and_then(|m| m.find_action(act_id))
                        {
                            self.selected_action_id = act.id.clone();
                            self.last_combo_label = act.name.clone();
                        }
                    }

                    // Apply fighter root impulse surge while keeping clean strike spacing against the dummy
                    if let Some(imp) = out.root_impulse {
                        let max_z = (self.dummy.position.z - 0.85).max(0.0);
                        self.fighter_pos.x = (self.fighter_pos.x + imp.x * 3.5 * step).clamp(-1.5, 1.5);
                        self.fighter_pos.z =
                            (self.fighter_pos.z + imp.z * 5.0 * step).clamp(-1.5, max_z);
                    } else if self.controller.current_action_id.is_none()
                        && self.dummy.combo_hits == 0
                        && step > 0.0
                    {
                        let alpha = (4.5 * step).clamp(0.0, 1.0);
                        self.fighter_pos = self.fighter_pos.lerp(Vec3::ZERO, alpha);
                        if self.fighter_pos.length_squared() < 1e-4 {
                            self.fighter_pos = Vec3::ZERO;
                        }
                    }

                    // Log fired notifies
                    for notify in &out.notifies {
                        let msg = format_notify_summary(notify);
                        self.push_arena_log(msg);
                        if let AnimNotifyKind::CameraShake {
                            intensity,
                            duration_s,
                        } = notify.kind
                        {
                            self.camera_shake_s = self.camera_shake_s.max(duration_s.max(0.05));
                            self.camera_shake_intensity =
                                self.camera_shake_intensity.max(intensity.clamp(0.0, 1.5));
                        }
                    }

                    // Exact OBB-vs-AABB hitbox collision against Test Dummy
                    if !out.active_hitboxes.is_empty() {
                        let (bones, _) = self.evaluate_stage_fighter_rig(clip_lib);
                        let (d_min, d_max) = self.dummy.hurtbox_aabb();
                        for win in &out.active_hitboxes {
                            if self.dummy_hit_windows.contains(&win.id) {
                                continue;
                            }
                            if let AnimWindowKind::Hitbox {
                                bone,
                                offset,
                                half_extents,
                                damage,
                                knockback,
                                hitstop_s,
                            } = &win.kind
                            {
                                let bone_mat = resolve_bone_world_matrix(
                                    &bones,
                                    bone,
                                    self.fighter_pos,
                                );
                                if hitbox_overlaps_aabb(
                                    bone_mat,
                                    *offset,
                                    *half_extents,
                                    d_min,
                                    d_max,
                                ) {
                                    self.dummy_hit_windows.insert(win.id);
                                    self.controller.mark_hit_confirmed();
                                    self.controller.trigger_hitstop(*hitstop_s);
                                    let action_label = ms
                                        .and_then(|m| {
                                            self.controller
                                                .current_action_id
                                                .as_deref()
                                                .and_then(|id| m.find_action(id))
                                        })
                                        .map(|a| a.name.clone())
                                        .unwrap_or_else(|| win.name.clone());
                                    self.dummy.apply_hit(
                                        *damage,
                                        *knockback,
                                        *hitstop_s,
                                        &action_label,
                                    );
                                    self.last_combo_label = format!(
                                        "{action_label} ({} HIT · {:.1} DMG)",
                                        self.dummy.combo_hits, self.dummy.combo_damage
                                    );
                                    self.push_arena_log(format!(
                                        "HIT! {} -> -{:.1} HP ({} hit combo)",
                                        action_label, damage, self.dummy.combo_hits
                                    ));
                                }
                            }
                        }
                    }

                    // Advance dummy physics when not frozen in hitstop
                    if !self.controller.is_in_hitstop() && step > 0.0 {
                        self.dummy.tick(step);
                    }

                    self.active_hitboxes = out.active_hitboxes;
                    self.in_cancel_window = out.in_cancel_window;
                    self.invulnerable = out.invulnerable;
                    self.guarding = out.guarding;
                    self.parrying = out.parrying;
                }

                if total_dt > 0.0 {
                    self.needs_render = true;
                }
            }
        }
    }

    fn push_arena_log(&mut self, msg: String) {
        self.last_notifies.push(msg);
        if self.last_notifies.len() > 14 {
            let drain = self.last_notifies.len() - 14;
            self.last_notifies.drain(0..drain);
        }
    }
}

fn format_notify_summary(notify: &studio_timeline::AnimNotify) -> String {
    match &notify.kind {
        AnimNotifyKind::PlaySfx { sound_id, .. } => format!("SFX: {sound_id}"),
        AnimNotifyKind::SpawnVfx { kind, bone } => format!("VFX: {kind} @ {bone}"),
        AnimNotifyKind::EmitLogicEvent { event_name } => format!("Event: {event_name}"),
        AnimNotifyKind::CameraShake { intensity, .. } => {
            format!("CamShake ({:.2})", intensity)
        }
        AnimNotifyKind::Footstep => format!("Footstep ({})", notify.label),
    }
}

fn resolve_bone_world_matrix(
    bones: &[EvaluatedBone],
    bone_name: &str,
    fighter_pos: Vec3,
) -> Mat4 {
    if let Some(bid) = AnimationClip::bone_from_name(bone_name)
        && let Some(found) = bones.iter().find(|b| b.id == bid)
    {
        return found.world_matrix;
    }
    bones
        .iter()
        .find(|b| b.id == BoneId::RightArm)
        .or_else(|| bones.iter().find(|b| b.id == BoneId::Body))
        .map(|b| b.world_matrix)
        .unwrap_or_else(|| Mat4::from_translation(fighter_pos + Vec3::new(0.0, 1.1, 0.0)))
}

fn ray_to_segment_distance(ray_o: Vec3, ray_d: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    if ab_len_sq < 1e-6 {
        let t = (a - ray_o).dot(ray_d).max(0.0);
        return (ray_o + ray_d * t).distance(a);
    }
    // Sample 5 points along segment for exact, branch-free distance approximation
    let mut best = f32::MAX;
    for i in 0..=4 {
        let p = a + ab * (i as f32 * 0.25);
        let t = (p - ray_o).dot(ray_d).max(0.0);
        best = best.min((ray_o + ray_d * t).distance(p));
    }
    best
}

fn window_kind_color(kind: &AnimWindowKind) -> Color32 {
    match kind {
        AnimWindowKind::Hitbox { .. } => Color32::from_rgb(232, 69, 69),
        AnimWindowKind::CancelWindow { .. } => Color32::from_rgb(50, 212, 232),
        AnimWindowKind::HurtboxState {
            parry: true, ..
        } => Color32::from_rgb(245, 200, 56),
        AnimWindowKind::HurtboxState { .. } => Color32::from_rgb(74, 216, 122),
        AnimWindowKind::InputBufferWindow => Color32::from_rgb(167, 139, 250),
        AnimWindowKind::RootImpulse { .. } => Color32::from_rgb(245, 158, 11),
    }
}

fn target_badge(target: &ClipTargetKind) -> (&'static str, Color32) {
    match target {
        ClipTargetKind::Humanoid7 => ("HUM", Color32::from_rgb(86, 178, 240)),
        ClipTargetKind::McMob { .. } => ("MOB", Color32::from_rgb(236, 146, 72)),
        ClipTargetKind::BbModel { .. } => ("BBM", Color32::from_rgb(176, 132, 246)),
        ClipTargetKind::GenericProp => ("PRP", Color32::from_rgb(142, 168, 146)),
    }
}

// ============================================================================
// Main Workspace Entry Point
// ============================================================================

/// Renders the **`Clip Studio`** or **`Moveset`** sub-workspace inside the primary Viewport pane.
pub fn draw_anim_stage_workspace(ui: &mut Ui, state: &mut StudioState, dt: f32) {
    state.anim_stage.is_visible_this_frame = true;
    state
        .anim_stage
        .tick_stage(dt, &state.moveset_library, &state.clip_library);

    // Keep continuous animation smooth at 60/120 FPS when Clip Studio is playing or Moveset Arena is active
    let wants_repaint = match state.anim_stage.mode {
        AnimateStageMode::ClipStudio => state.anim_stage.playing,
        AnimateStageMode::Moveset => {
            state.anim_stage.arena_running
                && (state.anim_stage.controller.current_action_id.is_some()
                    || state.anim_stage.controller.prev_clip_id.is_some()
                    || state.anim_stage.dummy.hitstun_s > 0.0
                    || state.anim_stage.dummy.hurt_flash_s > 0.0
                    || state.anim_stage.dummy.combo_hits > 0
                    || state.anim_stage.dummy.velocity.length_squared() > 1e-4
                    || state.anim_stage.sim_move_speed > 0.01
                    || state.anim_stage.controller.current_looping)
        }
        AnimateStageMode::Scene => false,
    };
    if wants_repaint {
        ui.ctx().request_repaint();
    }

    let area = ui.available_rect_before_wrap();
    let total_w = area.width().max(320.0);
    let total_h = area.height().max(220.0);

    ui.painter()
        .rect_filled(area, CornerRadius::ZERO, theme::BG_VOID);
    ui.spacing_mut().item_spacing = Vec2::ZERO;

    match state.anim_stage.mode {
        AnimateStageMode::ClipStudio => draw_clip_studio_layout(ui, state, total_w, total_h),
        AnimateStageMode::Moveset => draw_moveset_arena_layout(ui, state, total_w, total_h),
        AnimateStageMode::Scene => {}
    }
}

// ============================================================================
// Mode 1: Clip Studio (Left Library | Center GPU Stage + Scrubber | Right Pose/Windows/Notifies)
// ============================================================================

fn draw_clip_studio_layout(ui: &mut Ui, state: &mut StudioState, total_w: f32, total_h: f32) {
    let show_left = total_w >= 540.0;
    let show_right = total_w >= 760.0;
    let left_w = if show_left {
        210.0f32.min(total_w * 0.28)
    } else {
        0.0
    };
    let right_w = if show_right {
        240.0f32.min(total_w * 0.30)
    } else {
        0.0
    };
    let center_w = (total_w - left_w - right_w).max(200.0);

    ui.allocate_ui_with_layout(
        Vec2::new(total_w, total_h),
        Layout::left_to_right(Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            if show_left {
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, total_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        draw_clip_library_sidebar(ui, state, left_w, total_h);
                    },
                );
            }

            ui.allocate_ui_with_layout(
                Vec2::new(center_w, total_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    draw_clip_studio_center(ui, state, center_w, total_h);
                },
            );

            if show_right {
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, total_h),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        draw_clip_inspector_sidebar(ui, state, right_w, total_h);
                    },
                );
            }
        },
    );
}

fn draw_clip_library_sidebar(ui: &mut Ui, state: &mut StudioState, width: f32, height: f32) {
    Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            let inner_w = (width - 14.0).max(80.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.set_min_height((height - 14.0).max(80.0));
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Clip Library")
                        .strong()
                        .size(12.0)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{}", state.clip_library.clips.len()))
                            .monospace()
                            .size(10.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
            });

            // Scope filter pills: All | Built-In | Global | Project
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                for scope in ClipScopeFilter::ALL {
                    let active = state.anim_stage.clip_scope_filter == scope;
                    if ui
                        .selectable_label(
                            active,
                            RichText::new(scope.label()).size(10.0),
                        )
                        .clicked()
                    {
                        state.anim_stage.clip_scope_filter = scope;
                    }
                }
            });

            // Search bar
            let _ = theme::search_filter_bar(
                ui,
                &mut state.anim_stage.clip_search,
                "Search clips...",
            );

            // Primary CTA: + Add to Scene NLA
            let add_nla_btn = egui::Button::new(
                RichText::new("+ Add to Scene NLA")
                    .strong()
                    .size(11.0)
                    .color(Color32::from_rgb(14, 22, 14)),
            )
            .fill(theme::ACCENT_GREEN)
            .stroke(Stroke::new(1.0, theme::ACCENT_GREEN_BRIGHT))
            .min_size(Vec2::new(ui.available_width(), 24.0));
            if ui
                .add(add_nla_btn)
                .on_hover_text(
                    "Add the active clip as a non-destructive NLA strip onto the selected actor in Scene",
                )
                .clicked()
            {
                add_active_clip_to_scene_nla(state);
            }

            // Quick clip lifecycle buttons
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                if ui.small_button("+ New Clip").clicked() {
                    let n = state.clip_library.clips.len() + 1;
                    let clip = AnimationClip::empty(
                        format!("Custom Clip {n:02}"),
                        ClipTargetKind::Humanoid7,
                        1.0,
                        false,
                    );
                    let id = clip.id.clone();
                    state
                        .clip_library
                        .add_or_replace_with_scope(clip, ClipScope::Project);
                    state.anim_stage.selected_clip_id = id;
                    state.anim_stage.clip_time_s = 0.0;
                    state.anim_stage.needs_render = true;
                    state.status_message = format!("Created new animation clip #{n}");
                }
                if ui.small_button("Duplicate").clicked()
                    && let Some(curr) = state.anim_stage.active_clip(&state.clip_library).cloned()
                {
                    let mut copy = curr;
                    let suffix = state.clip_library.clips.len() + 1;
                    copy.id = format!("{}_copy_{suffix}", copy.id);
                    copy.name = format!("{} (Copy)", copy.name);
                    let new_id = copy.id.clone();
                    state
                        .clip_library
                        .add_or_replace_with_scope(copy, ClipScope::Project);
                    state.anim_stage.selected_clip_id = new_id;
                    state.anim_stage.needs_render = true;
                    state.status_message = "Duplicated clip into Project scope".to_string();
                }
                if ui
                    .small_button("Import .bbmodel/.mcanim")
                    .on_hover_text("Import animations from a Blockbench .bbmodel or .mcanim.json file")
                    .clicked()
                {
                    state
                        .pending_commands
                        .push(StudioCommand::ImportAnimationClipDialog);
                }
            });

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                if ui.small_button("Save Global").clicked()
                    && let Some(clip) = state.anim_stage.active_clip(&state.clip_library)
                {
                    let id = clip.id.clone();
                    state
                        .pending_commands
                        .push(StudioCommand::SaveAnimationClipToGlobal { clip_id: id });
                }
                if ui.small_button("Save Project").clicked()
                    && let Some(clip) = state.anim_stage.active_clip(&state.clip_library)
                {
                    let id = clip.id.clone();
                    state
                        .pending_commands
                        .push(StudioCommand::SaveAnimationClipToProject { clip_id: id });
                }
            });

            if let Some(status) = &state.anim_stage.bbmodel_import_status {
                ui.label(
                    RichText::new(status)
                        .size(10.0)
                        .color(theme::ACCENT_GREEN_BRIGHT),
                );
            }

            ui.separator();

            // Filtered scrollable list of clips
            let query = state.anim_stage.clip_search.trim().to_ascii_lowercase();
            let filter = state.anim_stage.clip_scope_filter;
            let selected_id = state.anim_stage.selected_clip_id.clone();
            let mut clicked_id: Option<String> = None;

            ScrollArea::vertical()
                .id_salt("clip_studio_library_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (idx, clip) in state.clip_library.clips.iter().enumerate() {
                        let scope = state.clip_library.scope_of(idx);
                        if !filter.matches(scope) {
                            continue;
                        }
                        if !query.is_empty()
                            && !clip.name.to_ascii_lowercase().contains(&query)
                            && !clip.id.to_ascii_lowercase().contains(&query)
                        {
                            continue;
                        }

                        let is_sel = clip.id.eq_ignore_ascii_case(&selected_id);
                        let (badge_txt, badge_col) = target_badge(&clip.target);
                        let hb_count = clip
                            .windows
                            .iter()
                            .filter(|w| matches!(w.kind, AnimWindowKind::Hitbox { .. }))
                            .count();
                        let n_count = clip.notifies.len();

                        let fill = if is_sel {
                            theme::ACCENT_BLUE_FILL
                        } else {
                            theme::BG_SURFACE
                        };
                        let stroke_col = if is_sel {
                            theme::ACCENT_BLUE
                        } else {
                            theme::BORDER_SUBTLE
                        };

                        let resp = Frame::new()
                            .fill(fill)
                            .stroke(Stroke::new(1.0, stroke_col))
                            .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                            .inner_margin(Margin::symmetric(6, 4))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(badge_txt)
                                            .monospace()
                                            .strong()
                                            .size(9.0)
                                            .color(badge_col),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&clip.name)
                                                .strong()
                                                .size(11.0)
                                                .color(if is_sel {
                                                    Color32::WHITE
                                                } else {
                                                    theme::TEXT_PRIMARY
                                                }),
                                        )
                                        .truncate(),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{:.2}s{}",
                                            clip.duration_s,
                                            if clip.looping { " · Loop" } else { "" }
                                        ))
                                        .monospace()
                                        .size(9.5)
                                        .color(theme::TEXT_MUTED),
                                    );
                                    if hb_count > 0 {
                                        ui.label(
                                            RichText::new(format!("{hb_count} HB"))
                                                .monospace()
                                                .size(9.0)
                                                .color(Color32::from_rgb(238, 108, 108)),
                                        );
                                    }
                                    if n_count > 0 {
                                        ui.label(
                                            RichText::new(format!("{n_count} N"))
                                                .monospace()
                                                .size(9.0)
                                                .color(theme::AMBER),
                                        );
                                    }
                                });
                            })
                            .response
                            .interact(Sense::click());

                        if resp.clicked() {
                            clicked_id = Some(clip.id.clone());
                        }
                    }
                });

            if let Some(id) = clicked_id {
                state.anim_stage.selected_clip_id = id;
                state.anim_stage.clip_time_s = 0.0;
                state.anim_stage.selected_window_id = None;
                state.anim_stage.selected_notify_id = None;
                state.anim_stage.needs_render = true;
            }
        });
}

fn add_active_clip_to_scene_nla(state: &mut StudioState) {
    let Some(clip) = state.anim_stage.active_clip(&state.clip_library).cloned() else {
        return;
    };
    let actor_idx = match state.selection {
        super::Selection::ActorBone { actor, .. } | super::Selection::IkTarget { actor, .. }
            if actor < state.sequence.actors.len() =>
        {
            actor
        }
        _ => 0,
    };
    if actor_idx >= state.sequence.actors.len() {
        state.status_message = "No actor in Scene to attach NLA clip".to_string();
        return;
    }

    let start_s = (state.sequence.current_time as f32).max(0.0);
    state.begin_doc_edit("Add Clip to Scene NLA");
    let strip = NlaStrip {
        id: 0,
        clip_id: clip.id.clone(),
        start_s,
        duration_s: clip.duration_s.max(0.1),
        trim_in_s: 0.0,
        speed: 1.0,
        repeat: clip.looping,
        blend_in_s: 0.12_f32.min(clip.duration_s * 0.25),
        blend_out_s: 0.12_f32.min(clip.duration_s * 0.25),
        weight: 1.0,
        mask: BoneMask::FullBody,
        muted: false,
    };
    let actor_name = state.sequence.actors[actor_idx].name.clone();
    let strip_id = state.sequence.actors[actor_idx].add_nla_strip(strip);
    state.dope_sheet.selected_nla_strip = Some((actor_idx, strip_id));
    state.commit_doc_edit();
    state.status_message = format!(
        "Added NLA strip '{}' onto {actor_name} @ {start_s:.2}s",
        clip.name
    );
}

fn draw_clip_studio_center(ui: &mut Ui, state: &mut StudioState, width: f32, height: f32) {
    let scrubber_h = 80.0f32.min((height * 0.32).max(66.0));
    let canvas_h = (height - scrubber_h).max(120.0);

    // 1. Center GPU 3D Animation Stage
    draw_stage_gpu_canvas(ui, state, Vec2::new(width, canvas_h), false);

    // 2. Bottom Clip Scrubber & Combat Window Strip
    draw_clip_scrubber_bar(ui, state, width, scrubber_h);
}

fn draw_clip_scrubber_bar(ui: &mut Ui, state: &mut StudioState, width: f32, height: f32) {
    Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_min_size(Vec2::new((width - 16.0).max(80.0), (height - 10.0).max(40.0)));
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);

            let clip_snap = state.anim_stage.active_clip(&state.clip_library).cloned();
            let dur = clip_snap
                .as_ref()
                .map_or(1.0, |c| c.duration_s.max(0.05));
            let mut looping = clip_snap.as_ref().is_some_and(|c| c.looping);

            // Row 1: Transport controls
            ui.horizontal(|ui| {
                let playing = state.anim_stage.playing;
                if theme::icon_button(
                    ui,
                    22.0,
                    playing,
                    true,
                    if playing { "Pause Clip (Space)" } else { "Play Clip (Space)" },
                    |painter, rect, col| {
                        if playing {
                            theme::paint_stop(painter, rect, col);
                        } else {
                            theme::paint_play(painter, rect, col);
                        }
                    },
                )
                .clicked()
                {
                    if !playing && !looping && state.anim_stage.clip_time_s >= dur - 1e-4 {
                        state.anim_stage.clip_time_s = 0.0;
                    }
                    state.anim_stage.playing = !playing;
                    state.anim_stage.needs_render = true;
                }

                if ui.small_button("|<").on_hover_text("Reset to 0.00s").clicked() {
                    state.anim_stage.clip_time_s = 0.0;
                    state.anim_stage.playing = false;
                    state.anim_stage.needs_render = true;
                }

                if ui.checkbox(&mut looping, "Loop").changed()
                    && let Some(c) = state.clip_library.find_mut(&state.anim_stage.selected_clip_id)
                {
                    c.looping = looping;
                }

                ui.separator();
                for (lbl, spd) in [("0.25x", 0.25f32), ("0.5x", 0.5), ("1.0x", 1.0)] {
                    let active = (state.anim_stage.playback_speed - spd).abs() < 0.02;
                    if ui.selectable_label(active, RichText::new(lbl).size(10.5)).clicked() {
                        state.anim_stage.playback_speed = spd;
                    }
                }

                ui.separator();
                if ui.small_button("Frame (F)").clicked() {
                    state.anim_stage.frame_for_mode();
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.2}s / {:.2}s", state.anim_stage.clip_time_s, dur))
                            .monospace()
                            .size(10.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                });
            });

            // Row 2: Visual Timeline Scrubber with Combat Window Bars & Diamond Notify Markers
            let track_w = ui.available_width().max(60.0);
            let track_h = 34.0f32;
            let (track_rect, resp) =
                ui.allocate_exact_size(Vec2::new(track_w, track_h), Sense::click_and_drag());
            let painter = ui.painter();
            painter.rect_filled(
                track_rect,
                CornerRadius::same(3),
                Color32::from_rgb(20, 22, 27),
            );
            painter.rect_stroke(
                track_rect,
                CornerRadius::same(3),
                Stroke::new(1.0, theme::BORDER_SUBTLE),
                StrokeKind::Inside,
            );

            let time_to_x = |t: f32| -> f32 {
                track_rect.left() + (t / dur).clamp(0.0, 1.0) * track_rect.width()
            };
            let x_to_time = |x: f32| -> f32 {
                ((x - track_rect.left()) / track_rect.width().max(1.0)).clamp(0.0, 1.0) * dur
            };

            // Subtle time ticks
            for i in 1..4 {
                let gx = track_rect.left() + track_rect.width() * (i as f32 * 0.25);
                painter.line_segment(
                    [Pos2::new(gx, track_rect.top()), Pos2::new(gx, track_rect.bottom())],
                    Stroke::new(1.0, Color32::from_rgb(34, 38, 46)),
                );
            }

            if let Some(clip) = &clip_snap {
                // Draw temporal combat windows in compact stacked lanes
                let lane_top = track_rect.top() + 3.0;
                let lane_h = 8.0;
                for (w_idx, win) in clip.windows.iter().enumerate() {
                    let lane = (w_idx % 3) as f32;
                    let y0 = lane_top + lane * (lane_h + 1.5);
                    let x0 = time_to_x(win.start_s);
                    let x1 = time_to_x(win.end_s).max(x0 + 4.0);
                    let w_rect =
                        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y0 + lane_h));
                    let col = window_kind_color(&win.kind);
                    let is_sel = state.anim_stage.selected_window_id == Some(win.id);
                    painter.rect_filled(
                        w_rect,
                        CornerRadius::same(2),
                        col.gamma_multiply(if is_sel { 0.95 } else { 0.65 }),
                    );
                    if is_sel {
                        painter.rect_stroke(
                            w_rect,
                            CornerRadius::same(2),
                            Stroke::new(1.2, Color32::WHITE),
                            StrokeKind::Inside,
                        );
                    }
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                        && w_rect.expand(2.0).contains(p)
                    {
                        state.anim_stage.selected_window_id = Some(win.id);
                    }
                }

                // Draw diamond Notify markers along bottom strip
                let ny = track_rect.bottom() - 6.0;
                for notify in &clip.notifies {
                    let nx = time_to_x(notify.time_s);
                    let is_sel = state.anim_stage.selected_notify_id == Some(notify.id);
                    let r = if is_sel { 5.5 } else { 4.5 };
                    let diamond = vec![
                        Pos2::new(nx, ny - r),
                        Pos2::new(nx + r, ny),
                        Pos2::new(nx, ny + r),
                        Pos2::new(nx - r, ny),
                    ];
                    painter.add(egui::Shape::convex_polygon(
                        diamond,
                        if is_sel { Color32::WHITE } else { theme::AMBER },
                        Stroke::new(1.0, Color32::BLACK),
                    ));
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                        && p.distance(Pos2::new(nx, ny)) <= 7.0
                    {
                        state.anim_stage.selected_notify_id = Some(notify.id);
                    }
                }
            }

            // Scrub interaction
            if (resp.clicked() || resp.dragged())
                && let Some(p) = resp.interact_pointer_pos()
            {
                state.anim_stage.clip_time_s = x_to_time(p.x);
                state.anim_stage.playing = false;
                state.anim_stage.needs_render = true;
            }

            // Playhead line
            let px = time_to_x(state.anim_stage.clip_time_s);
            painter.line_segment(
                [Pos2::new(px, track_rect.top()), Pos2::new(px, track_rect.bottom())],
                Stroke::new(2.0, theme::DANGER_RED),
            );
        });
}

fn draw_clip_inspector_sidebar(ui: &mut Ui, state: &mut StudioState, width: f32, height: f32) {
    Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            let inner_w = (width - 14.0).max(80.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.set_min_height((height - 14.0).max(80.0));
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);

            let clip_id = state
                .anim_stage
                .active_clip(&state.clip_library)
                .map(|c| c.id.clone());
            let Some(clip_id) = clip_id else {
                ui.label("No animation clip selected");
                return;
            };

            let clip_time = state.anim_stage.clip_time_s;
            let interp = state.active_interpolation;

            ScrollArea::vertical()
                .id_salt("clip_studio_inspector_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let Some(clip) = state.clip_library.find_mut(&clip_id) else {
                        return;
                    };

                    // 1. Clip Metadata
                    theme::collapsible_section(
                        ui,
                        "clip_studio_meta",
                        "Clip Properties",
                        None,
                        true,
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Name").size(10.5).color(theme::TEXT_MUTED));
                                ui.add(
                                    egui::TextEdit::singleline(&mut clip.name)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Duration").size(10.5).color(theme::TEXT_MUTED));
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut clip.duration_s)
                                            .range(0.05..=30.0)
                                            .speed(0.02)
                                            .suffix("s"),
                                    )
                                    .changed()
                                {
                                    state.anim_stage.clip_time_s =
                                        state.anim_stage.clip_time_s.clamp(0.0, clip.duration_s);
                                    state.anim_stage.needs_render = true;
                                }
                                ui.checkbox(&mut clip.looping, "Loop");
                            });
                        },
                    );

                    // 2. Bone Pose Authoring Card
                    let mut bone_choices: Vec<String> = BoneId::ALL
                        .iter()
                        .map(|b| AnimationClip::bone_canonical_name(*b).to_string())
                        .collect();
                    for k in clip.tracks.keys() {
                        if !bone_choices.iter().any(|b| b.eq_ignore_ascii_case(k)) {
                            bone_choices.push(k.clone());
                        }
                    }

                    theme::collapsible_section(
                        ui,
                        "clip_studio_bone_pose",
                        "Bone Pose",
                        Some((&state.anim_stage.selected_bone.clone(), PillTone::Info)),
                        true,
                        |ui| {
                            egui::ComboBox::from_id_salt("clip_studio_bone_select")
                                .width(ui.available_width())
                                .selected_text(&state.anim_stage.selected_bone)
                                .show_ui(ui, |ui| {
                                    for b in &bone_choices {
                                        if ui
                                            .selectable_label(
                                                state.anim_stage.selected_bone.eq_ignore_ascii_case(b),
                                                b,
                                            )
                                            .clicked()
                                        {
                                            state.anim_stage.selected_bone = b.clone();
                                            state.anim_stage.needs_render = true;
                                        }
                                    }
                                });

                            let sel_bone = state.anim_stage.selected_bone.clone();
                            let (mut pos, mut rot, _scale) = clip.sample_bone(&sel_bone, clip_time);
                            let mut changed = false;

                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Pitch X").size(10.5).color(theme::AXIS_X));
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut rot.x)
                                            .range(-360.0..=360.0)
                                            .speed(1.0)
                                            .suffix("°"),
                                    )
                                    .changed();
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Yaw   Y").size(10.5).color(theme::AXIS_Y));
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut rot.y)
                                            .range(-360.0..=360.0)
                                            .speed(1.0)
                                            .suffix("°"),
                                    )
                                    .changed();
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Roll  Z").size(10.5).color(theme::AXIS_Z));
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut rot.z)
                                            .range(-360.0..=360.0)
                                            .speed(1.0)
                                            .suffix("°"),
                                    )
                                    .changed();
                            });

                            let mut pos_changed = false;
                            if sel_bone.eq_ignore_ascii_case("Root") {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Pos").size(10.5).color(theme::TEXT_MUTED));
                                    pos_changed |= ui
                                        .add(egui::DragValue::new(&mut pos.x).speed(0.02).prefix("X "))
                                        .changed();
                                    pos_changed |= ui
                                        .add(egui::DragValue::new(&mut pos.y).speed(0.02).prefix("Y "))
                                        .changed();
                                    pos_changed |= ui
                                        .add(egui::DragValue::new(&mut pos.z).speed(0.02).prefix("Z "))
                                        .changed();
                                });
                            }

                            if changed {
                                clip.set_bone_rot_key(&sel_bone, clip_time, rot, interp);
                                state.anim_stage.needs_render = true;
                            }
                            if pos_changed {
                                clip.set_bone_pos_key(&sel_bone, clip_time, pos, interp);
                                state.anim_stage.needs_render = true;
                            }

                            ui.horizontal(|ui| {
                                if theme::styled_button(ui, "Key Bone", ButtonRole::Primary)
                                    .on_hover_text(format!(
                                        "Insert rotation keyframe for {sel_bone} @ {clip_time:.2}s"
                                    ))
                                    .clicked()
                                {
                                    clip.set_bone_rot_key(&sel_bone, clip_time, rot, interp);
                                    if sel_bone.eq_ignore_ascii_case("Root") {
                                        clip.set_bone_pos_key(&sel_bone, clip_time, pos, interp);
                                    }
                                    state.anim_stage.needs_render = true;
                                }
                                if ui.small_button("Zero").clicked() {
                                    clip.set_bone_rot_key(&sel_bone, clip_time, Vec3::ZERO, interp);
                                    if sel_bone.eq_ignore_ascii_case("Root") {
                                        clip.set_bone_pos_key(&sel_bone, clip_time, Vec3::ZERO, interp);
                                    }
                                    state.anim_stage.needs_render = true;
                                }
                            });
                        },
                    );

                    // 3. Combat Windows Card
                    let win_badge = format!("{}", clip.windows.len());
                    theme::collapsible_section(
                        ui,
                        "clip_studio_windows",
                        "Combat Windows",
                        Some((&win_badge, PillTone::Danger)),
                        true,
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                                let end_s = (clip_time + 0.16).min(clip.duration_s);
                                if ui.small_button("+ Hitbox").clicked() {
                                    let id = clip.add_window(
                                        "Hitbox",
                                        clip_time,
                                        end_s,
                                        AnimWindowKind::Hitbox {
                                            bone: state.anim_stage.selected_bone.clone(),
                                            offset: [0.0, -0.70, 0.0],
                                            half_extents: [0.42, 0.42, 0.55],
                                            damage: 5.0,
                                            knockback: [0.0, 0.15, 0.25],
                                            hitstop_s: 0.05,
                                        },
                                    );
                                    state.anim_stage.selected_window_id = Some(id);
                                    state.anim_stage.needs_render = true;
                                }
                                if ui.small_button("+ Cancel").clicked() {
                                    let id = clip.add_window(
                                        "Combo Cancel",
                                        clip_time,
                                        end_s,
                                        AnimWindowKind::CancelWindow {
                                            group: "combo".to_string(),
                                        },
                                    );
                                    state.anim_stage.selected_window_id = Some(id);
                                    state.anim_stage.needs_render = true;
                                }
                                if ui.small_button("+ i-Frames").clicked() {
                                    let id = clip.add_window(
                                        "Dodge i-Frames",
                                        clip_time,
                                        end_s,
                                        AnimWindowKind::HurtboxState {
                                            invulnerable: true,
                                            guard: false,
                                            parry: false,
                                        },
                                    );
                                    state.anim_stage.selected_window_id = Some(id);
                                    state.anim_stage.needs_render = true;
                                }
                                if ui.small_button("+ Impulse").clicked() {
                                    let id = clip.add_window(
                                        "Forward Lunge",
                                        clip_time,
                                        end_s,
                                        AnimWindowKind::RootImpulse {
                                            velocity: [0.0, 0.0, 0.25],
                                        },
                                    );
                                    state.anim_stage.selected_window_id = Some(id);
                                    state.anim_stage.needs_render = true;
                                }
                            });

                            let mut delete_win_id: Option<u64> = None;
                            for w in &clip.windows {
                                let is_sel = state.anim_stage.selected_window_id == Some(w.id);
                                let col = window_kind_color(&w.kind);
                                ui.horizontal(|ui| {
                                    let label = format!(
                                        "{} ({:.2}-{:.2}s)",
                                        w.name, w.start_s, w.end_s
                                    );
                                    if ui
                                        .selectable_label(
                                            is_sel,
                                            RichText::new(label).size(10.5).color(col),
                                        )
                                        .clicked()
                                    {
                                        state.anim_stage.selected_window_id = Some(w.id);
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("×").clicked() {
                                            delete_win_id = Some(w.id);
                                        }
                                    });
                                });
                            }
                            if let Some(id) = delete_win_id {
                                clip.windows.retain(|w| w.id != id);
                                if state.anim_stage.selected_window_id == Some(id) {
                                    state.anim_stage.selected_window_id = None;
                                }
                                state.anim_stage.needs_render = true;
                            }

                            // Inline editor for selected window
                            let clip_dur = clip.duration_s;
                            if let Some(sel_id) = state.anim_stage.selected_window_id
                                && let Some(win) = clip.windows.iter_mut().find(|w| w.id == sel_id)
                            {
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut win.start_s)
                                            .range(0.0..=clip_dur)
                                            .speed(0.01)
                                            .prefix("In ")
                                            .suffix("s"),
                                    );
                                    ui.add(
                                        egui::DragValue::new(&mut win.end_s)
                                            .range(win.start_s..=clip_dur)
                                            .speed(0.01)
                                            .prefix("Out ")
                                            .suffix("s"),
                                    );
                                });
                                match &mut win.kind {
                                    AnimWindowKind::Hitbox {
                                        bone,
                                        offset,
                                        half_extents,
                                        damage,
                                        knockback,
                                        hitstop_s,
                                    } => {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Bone").size(10.0).color(theme::TEXT_MUTED));
                                            ui.add(
                                                egui::TextEdit::singleline(bone)
                                                    .desired_width(f32::INFINITY),
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::DragValue::new(damage)
                                                    .range(0.0..=200.0)
                                                    .speed(0.5)
                                                    .prefix("Dmg "),
                                            );
                                            ui.add(
                                                egui::DragValue::new(hitstop_s)
                                                    .range(0.0..=0.5)
                                                    .speed(0.005)
                                                    .prefix("Hitstop ")
                                                    .suffix("s"),
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("KB").size(10.0).color(theme::TEXT_MUTED));
                                            ui.add(egui::DragValue::new(&mut knockback[0]).speed(0.02));
                                            ui.add(egui::DragValue::new(&mut knockback[1]).speed(0.02));
                                            ui.add(egui::DragValue::new(&mut knockback[2]).speed(0.02));
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Off").size(10.0).color(theme::TEXT_MUTED));
                                            ui.add(egui::DragValue::new(&mut offset[0]).speed(0.02));
                                            ui.add(egui::DragValue::new(&mut offset[1]).speed(0.02));
                                            ui.add(egui::DragValue::new(&mut offset[2]).speed(0.02));
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Size").size(10.0).color(theme::TEXT_MUTED));
                                            ui.add(
                                                egui::DragValue::new(&mut half_extents[0])
                                                    .range(0.05..=4.0)
                                                    .speed(0.02),
                                            );
                                            ui.add(
                                                egui::DragValue::new(&mut half_extents[1])
                                                    .range(0.05..=4.0)
                                                    .speed(0.02),
                                            );
                                            ui.add(
                                                egui::DragValue::new(&mut half_extents[2])
                                                    .range(0.05..=4.0)
                                                    .speed(0.02),
                                            );
                                        });
                                        state.anim_stage.needs_render = true;
                                    }
                                    AnimWindowKind::HurtboxState {
                                        invulnerable,
                                        guard,
                                        parry,
                                    } => {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.checkbox(invulnerable, "i-Frames");
                                            ui.checkbox(guard, "Guard");
                                            ui.checkbox(parry, "Parry");
                                        });
                                    }
                                    AnimWindowKind::CancelWindow { group } => {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Group").size(10.0).color(theme::TEXT_MUTED));
                                            ui.add(
                                                egui::TextEdit::singleline(group)
                                                    .desired_width(f32::INFINITY),
                                            );
                                        });
                                    }
                                    AnimWindowKind::InputBufferWindow => {
                                        ui.label(
                                            RichText::new("Accepts queued combo inputs")
                                                .size(10.0)
                                                .color(theme::TEXT_MUTED),
                                        );
                                    }
                                    AnimWindowKind::RootImpulse { velocity } => {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Vel").size(10.0).color(theme::TEXT_MUTED));
                                            ui.add(egui::DragValue::new(&mut velocity[0]).speed(0.02));
                                            ui.add(egui::DragValue::new(&mut velocity[1]).speed(0.02));
                                            ui.add(egui::DragValue::new(&mut velocity[2]).speed(0.02));
                                        });
                                    }
                                }
                            }
                        },
                    );

                    // 4. Notifies Card
                    let notify_badge = format!("{}", clip.notifies.len());
                    theme::collapsible_section(
                        ui,
                        "clip_studio_notifies",
                        "Notifies",
                        Some((&notify_badge, PillTone::Warn)),
                        true,
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                                if ui.small_button("+ PlaySfx").clicked() {
                                    let id = clip.add_notify(
                                        clip_time,
                                        "Swing SFX",
                                        AnimNotifyKind::PlaySfx {
                                            sound_id: "combat.whoosh_light".to_string(),
                                            volume: 0.9,
                                            pitch: 1.0,
                                        },
                                    );
                                    state.anim_stage.selected_notify_id = Some(id);
                                }
                                if ui.small_button("+ LogicEvent").clicked() {
                                    let id = clip.add_notify(
                                        clip_time,
                                        "Logic Event",
                                        AnimNotifyKind::EmitLogicEvent {
                                            event_name: "attack_peak".to_string(),
                                        },
                                    );
                                    state.anim_stage.selected_notify_id = Some(id);
                                }
                                if ui.small_button("+ CamShake").clicked() {
                                    let id = clip.add_notify(
                                        clip_time,
                                        "Impact Shake",
                                        AnimNotifyKind::CameraShake {
                                            intensity: 0.28,
                                            duration_s: 0.18,
                                        },
                                    );
                                    state.anim_stage.selected_notify_id = Some(id);
                                }
                                if ui.small_button("+ Footstep").clicked() {
                                    let id = clip.add_notify(
                                        clip_time,
                                        "Footstep",
                                        AnimNotifyKind::Footstep,
                                    );
                                    state.anim_stage.selected_notify_id = Some(id);
                                }
                            });

                            let mut delete_notify_id: Option<u64> = None;
                            for n in &clip.notifies {
                                let is_sel = state.anim_stage.selected_notify_id == Some(n.id);
                                ui.horizontal(|ui| {
                                    let lbl = format!("{:.2}s · {}", n.time_s, n.label);
                                    if ui
                                        .selectable_label(
                                            is_sel,
                                            RichText::new(lbl).size(10.5).color(theme::AMBER),
                                        )
                                        .clicked()
                                    {
                                        state.anim_stage.selected_notify_id = Some(n.id);
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("×").clicked() {
                                            delete_notify_id = Some(n.id);
                                        }
                                    });
                                });
                            }
                            if let Some(id) = delete_notify_id {
                                clip.notifies.retain(|n| n.id != id);
                                if state.anim_stage.selected_notify_id == Some(id) {
                                    state.anim_stage.selected_notify_id = None;
                                }
                            }

                            let clip_dur = clip.duration_s;
                            if let Some(sel_id) = state.anim_stage.selected_notify_id
                                && let Some(n) = clip.notifies.iter_mut().find(|n| n.id == sel_id)
                            {
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::DragValue::new(&mut n.time_s)
                                            .range(0.0..=clip_dur)
                                            .speed(0.01)
                                            .prefix("@ ")
                                            .suffix("s"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut n.label)
                                            .desired_width(f32::INFINITY),
                                    );
                                });
                                match &mut n.kind {
                                    AnimNotifyKind::PlaySfx {
                                        sound_id,
                                        volume,
                                        pitch,
                                    } => {
                                        ui.add(
                                            egui::TextEdit::singleline(sound_id)
                                                .hint_text("sound_id")
                                                .desired_width(f32::INFINITY),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::DragValue::new(volume)
                                                    .range(0.0..=2.0)
                                                    .speed(0.05)
                                                    .prefix("Vol "),
                                            );
                                            ui.add(
                                                egui::DragValue::new(pitch)
                                                    .range(0.25..=2.5)
                                                    .speed(0.05)
                                                    .prefix("Pitch "),
                                            );
                                        });
                                    }
                                    AnimNotifyKind::SpawnVfx { kind, bone } => {
                                        ui.add(
                                            egui::TextEdit::singleline(kind)
                                                .hint_text("vfx kind")
                                                .desired_width(f32::INFINITY),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(bone)
                                                .hint_text("bone")
                                                .desired_width(f32::INFINITY),
                                        );
                                    }
                                    AnimNotifyKind::EmitLogicEvent { event_name } => {
                                        ui.add(
                                            egui::TextEdit::singleline(event_name)
                                                .hint_text("event_name")
                                                .desired_width(f32::INFINITY),
                                        );
                                    }
                                    AnimNotifyKind::CameraShake {
                                        intensity,
                                        duration_s,
                                    } => {
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::DragValue::new(intensity)
                                                    .range(0.01..=2.0)
                                                    .speed(0.02)
                                                    .prefix("Int "),
                                            );
                                            ui.add(
                                                egui::DragValue::new(duration_s)
                                                    .range(0.02..=2.0)
                                                    .speed(0.02)
                                                    .prefix("Dur ")
                                                    .suffix("s"),
                                            );
                                        });
                                    }
                                    AnimNotifyKind::Footstep => {}
                                }
                            }
                        },
                    );
                });
        });
}

// ============================================================================
// Mode 2: Moveset / Fighting Kit + Live Interactive Test Dummy Arena
// ============================================================================

fn draw_moveset_arena_layout(ui: &mut Ui, state: &mut StudioState, total_w: f32, total_h: f32) {
    let show_left = total_w >= 540.0;
    let left_w = if show_left {
        235.0f32.min(total_w * 0.34)
    } else {
        0.0
    };
    let center_w = (total_w - left_w).max(200.0);

    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());

    if show_left {
        let left_rect = Rect::from_min_size(outer_rect.min, Vec2::new(left_w, total_h));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(Layout::top_down(Align::LEFT)),
            |ui| {
                ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
                draw_moveset_combo_panel(ui, state, left_w, total_h);
            },
        );
    }

    let center_rect = Rect::from_min_size(
        Pos2::new(outer_rect.min.x + left_w, outer_rect.min.y),
        Vec2::new(center_w, total_h),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(center_rect)
            .layout(Layout::top_down(Align::LEFT)),
        |ui| {
            ui.set_clip_rect(center_rect.intersect(ui.clip_rect()));
            draw_moveset_arena_center(ui, state, center_w, total_h);
        },
    );
}

fn draw_moveset_combo_panel(ui: &mut Ui, state: &mut StudioState, width: f32, height: f32) {
    Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            let inner_w = (width - 14.0).max(80.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.set_min_height((height - 14.0).max(80.0));
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);

            // Moveset selector + New / Save buttons
            let active_ms_name = state
                .anim_stage
                .active_moveset(&state.moveset_library)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| "Brawler Starter".to_string());

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Moveset")
                        .strong()
                        .size(12.0)
                        .color(theme::TEXT_PRIMARY),
                );
                egui::ComboBox::from_id_salt("moveset_selector_combo")
                    .width((ui.available_width() - 4.0).max(90.0))
                    .selected_text(&active_ms_name)
                    .show_ui(ui, |ui| {
                        for ms in &state.moveset_library.movesets {
                            let sel = state
                                .anim_stage
                                .selected_moveset_id
                                .eq_ignore_ascii_case(&ms.id);
                            if ui.selectable_label(sel, &ms.name).clicked() {
                                state.anim_stage.selected_moveset_id = ms.id.clone();
                                state.anim_stage.controller.set_moveset(ms);
                                state.anim_stage.needs_render = true;
                            }
                        }
                    });
            });

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                if ui.small_button("+ New Moveset").clicked() {
                    let n = state.moveset_library.movesets.len() + 1;
                    let mut ms = MovesetAsset::brawler_starter();
                    ms.id = format!("custom_moveset_{n}");
                    ms.name = format!("Custom Moveset {n}");
                    let id = ms.id.clone();
                    state.moveset_library.add_or_replace(ms);
                    state.anim_stage.selected_moveset_id = id;
                    state.status_message = format!("Created Custom Moveset {n}");
                }
                if ui.small_button("Save Global").clicked() {
                    let id = state.anim_stage.selected_moveset_id.clone();
                    state
                        .pending_commands
                        .push(StudioCommand::SaveMovesetToGlobal { moveset_id: id });
                }
                if ui.small_button("Save Project").clicked() {
                    let id = state.anim_stage.selected_moveset_id.clone();
                    state
                        .pending_commands
                        .push(StudioCommand::SaveMovesetToProject { moveset_id: id });
                }
            });

            ui.separator();

            let clip_choices: Vec<(String, String)> = state
                .clip_library
                .clips
                .iter()
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect();
            let ms_id = state.anim_stage.selected_moveset_id.clone();

            ScrollArea::vertical()
                .id_salt("moveset_combo_panel_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let Some(ms) = state.moveset_library.find_mut(&ms_id) else {
                        return;
                    };

                    // 1. Locomotion Slots
                    theme::collapsible_section(
                        ui,
                        "moveset_locomotion_slots",
                        "Locomotion Slots",
                        None,
                        true,
                        |ui| {
                            draw_clip_slot_picker(ui, "loco_idle", "Idle", &mut ms.idle_clip, &clip_choices);
                            draw_clip_slot_picker(ui, "loco_walk", "Walk", &mut ms.walk_clip, &clip_choices);
                            draw_clip_slot_picker(ui, "loco_run", "Run", &mut ms.run_clip, &clip_choices);
                            draw_clip_slot_picker(ui, "loco_jump", "Jump", &mut ms.jump_clip, &clip_choices);
                            draw_clip_slot_picker(ui, "loco_guard", "Guard", &mut ms.guard_clip, &clip_choices);
                        },
                    );

                    // 2. Actions
                    let act_badge = format!("{}", ms.actions.len());
                    let mut trigger_action_id: Option<String> = None;
                    theme::collapsible_section(
                        ui,
                        "moveset_actions_list",
                        "Actions",
                        Some((&act_badge, PillTone::Info)),
                        true,
                        |ui| {
                            for act in &mut ms.actions {
                                let is_sel =
                                    state.anim_stage.selected_action_id == act.id;
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            is_sel,
                                            RichText::new(&act.name).size(10.5),
                                        )
                                        .clicked()
                                    {
                                        state.anim_stage.selected_action_id = act.id.clone();
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .small_button("▶")
                                            .on_hover_text("Trigger this action immediately in Arena")
                                            .clicked()
                                        {
                                            trigger_action_id = Some(act.id.clone());
                                        }
                                    });
                                });
                                if is_sel {
                                    draw_clip_slot_picker(
                                        ui,
                                        ("act_clip", &act.id),
                                        "Clip",
                                        &mut act.clip_id,
                                        &clip_choices,
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::DragValue::new(&mut act.blend_in_s)
                                                .range(0.0..=1.0)
                                                .speed(0.01)
                                                .prefix("Blend ")
                                                .suffix("s"),
                                        );
                                        ui.add(
                                            egui::DragValue::new(&mut act.priority)
                                                .range(-50..=100)
                                                .prefix("Pri "),
                                        );
                                    });
                                }
                            }
                            if ui.small_button("+ Add Action").clicked() {
                                let n = ms.actions.len() + 1;
                                let id = format!("action_{n}");
                                ms.actions.push(MovesetAction {
                                    id: id.clone(),
                                    name: format!("Custom Action {n}"),
                                    clip_id: clip_choices
                                        .first()
                                        .map(|(cid, _)| cid.clone())
                                        .unwrap_or_default(),
                                    blend_in_s: 0.08,
                                    priority: 10,
                                });
                                state.anim_stage.selected_action_id = id;
                            }
                        },
                    );

                    // 3. Combo Edges
                    let edge_badge = format!("{}", ms.combo_edges.len());
                    let action_ids: Vec<String> =
                        ms.actions.iter().map(|a| a.id.clone()).collect();
                    theme::collapsible_section(
                        ui,
                        "moveset_combo_edges",
                        "Combo Edges",
                        Some((&edge_badge, PillTone::Warn)),
                        true,
                        |ui| {
                            let mut remove_edge: Option<usize> = None;
                            for (e_idx, edge) in ms.combo_edges.iter_mut().enumerate() {
                                Frame::new()
                                    .fill(theme::BG_SURFACE)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(5, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            let from_lbl = if edge.from_action.is_empty() {
                                                "Neutral"
                                            } else {
                                                edge.from_action.as_str()
                                            };
                                            egui::ComboBox::from_id_salt(("edge_from", e_idx))
                                                .width(62.0)
                                                .selected_text(from_lbl)
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(
                                                        &mut edge.from_action,
                                                        String::new(),
                                                        "Neutral",
                                                    );
                                                    ui.selectable_value(
                                                        &mut edge.from_action,
                                                        "*".to_string(),
                                                        "* (Any)",
                                                    );
                                                    for aid in &action_ids {
                                                        ui.selectable_value(
                                                            &mut edge.from_action,
                                                            aid.clone(),
                                                            aid,
                                                        );
                                                    }
                                                });

                                            egui::ComboBox::from_id_salt(("edge_in", e_idx))
                                                .width(56.0)
                                                .selected_text(edge.input.label())
                                                .show_ui(ui, |ui| {
                                                    for inp in CombatInput::ALL {
                                                        ui.selectable_value(
                                                            &mut edge.input,
                                                            inp,
                                                            inp.label(),
                                                        );
                                                    }
                                                });

                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if ui.small_button("×").clicked() {
                                                    remove_edge = Some(e_idx);
                                                }
                                            });
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("->").size(10.0).color(theme::TEXT_MUTED));
                                            egui::ComboBox::from_id_salt(("edge_to", e_idx))
                                                .width(78.0)
                                                .selected_text(&edge.to_action)
                                                .show_ui(ui, |ui| {
                                                    for aid in &action_ids {
                                                        ui.selectable_value(
                                                            &mut edge.to_action,
                                                            aid.clone(),
                                                            aid,
                                                        );
                                                    }
                                                });
                                            ui.checkbox(&mut edge.require_cancel_window, "Cancel");
                                            ui.checkbox(&mut edge.require_hit_confirm, "Hit");
                                        });
                                    });
                            }
                            if let Some(rm) = remove_edge {
                                ms.combo_edges.remove(rm);
                            }
                            if ui.small_button("+ Add Edge").clicked() {
                                ms.combo_edges.push(ComboEdge {
                                    from_action: state.anim_stage.selected_action_id.clone(),
                                    input: CombatInput::LightAttack,
                                    to_action: action_ids
                                        .first()
                                        .cloned()
                                        .unwrap_or_else(|| "light_1".to_string()),
                                    require_cancel_window: true,
                                    require_hit_confirm: false,
                                });
                            }
                        },
                    );

                    if let Some(act_id) = trigger_action_id {
                        let ms_clone = ms.clone();
                        state.anim_stage.dummy_hit_windows.clear();
                        state.anim_stage.controller.trigger_action(
                            &act_id,
                            &ms_clone,
                            &state.clip_library,
                        );
                        state.anim_stage.needs_render = true;
                    }
                });
        });
}

fn draw_clip_slot_picker(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    label: &str,
    slot: &mut String,
    clips: &[(String, String)],
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(10.5).color(theme::TEXT_MUTED));
        let display = clips
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(slot))
            .map(|(_, name)| name.as_str())
            .unwrap_or(if slot.is_empty() { "(None)" } else { slot.as_str() });
        egui::ComboBox::from_id_salt(id_salt)
            .width((ui.available_width() - 4.0).max(80.0))
            .selected_text(display)
            .show_ui(ui, |ui| {
                for (cid, cname) in clips {
                    ui.selectable_value(slot, cid.clone(), cname);
                }
            });
    });
}

fn draw_moveset_arena_center(ui: &mut Ui, state: &mut StudioState, width: f32, height: f32) {
    let pad_h = 84.0f32.min((height * 0.34).max(72.0));
    let canvas_h = (height - pad_h).max(120.0);

    // 1. Live Interactive Fighting Arena 3D GPU Stage
    let canvas_hovered = draw_stage_gpu_canvas(ui, state, Vec2::new(width, canvas_h), true);

    // Live keyboard combat triggers when arena is hovered/active and not typing in a text box
    if !ui.ctx().egui_wants_keyboard_input() && (canvas_hovered || state.anim_stage.arena_running) {
        let (j, k, l, u_key, g, r, space) = ui.input(|i| {
            let no_mod = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
            (
                no_mod && i.key_pressed(Key::J),
                no_mod && i.key_pressed(Key::K),
                no_mod && i.key_pressed(Key::L),
                no_mod && i.key_pressed(Key::U),
                no_mod && i.key_pressed(Key::G),
                no_mod && i.key_pressed(Key::R),
                no_mod && canvas_hovered && i.key_pressed(Key::Space),
            )
        });
        if j {
            state.anim_stage.trigger_arena_input(
                CombatInput::LightAttack,
                &state.moveset_library,
                &state.clip_library,
            );
        } else if k {
            state.anim_stage.trigger_arena_input(
                CombatInput::HeavyAttack,
                &state.moveset_library,
                &state.clip_library,
            );
        } else if l {
            state.anim_stage.trigger_arena_input(
                CombatInput::Special,
                &state.moveset_library,
                &state.clip_library,
            );
        } else if u_key {
            state.anim_stage.trigger_arena_input(
                CombatInput::Dodge,
                &state.moveset_library,
                &state.clip_library,
            );
        } else if g {
            state.anim_stage.trigger_arena_input(
                CombatInput::Guard,
                &state.moveset_library,
                &state.clip_library,
            );
        } else if space {
            state.anim_stage.trigger_arena_input(
                CombatInput::Jump,
                &state.moveset_library,
                &state.clip_library,
            );
        } else if r {
            state.anim_stage.reset_arena(&state.moveset_library);
        }
    }

    // 2. Bottom Interactive Fight Pad & Fired Notifies Feed
    Frame::new()
        .fill(theme::BG_PANEL)
        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            let inner_w = (width - 18.0).max(80.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.set_min_height((pad_h - 12.0).max(46.0));
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);

            // Row 1: Fight Input Pad buttons
            ui.horizontal_wrapped(|ui| {
                if theme::styled_button(ui, "[J] Light", ButtonRole::Primary).clicked() {
                    state.anim_stage.trigger_arena_input(
                        CombatInput::LightAttack,
                        &state.moveset_library,
                        &state.clip_library,
                    );
                }
                if theme::styled_button(ui, "[K] Heavy", ButtonRole::Danger).clicked() {
                    state.anim_stage.trigger_arena_input(
                        CombatInput::HeavyAttack,
                        &state.moveset_library,
                        &state.clip_library,
                    );
                }
                if theme::styled_button(ui, "[L] Special", ButtonRole::Secondary).clicked() {
                    state.anim_stage.trigger_arena_input(
                        CombatInput::Special,
                        &state.moveset_library,
                        &state.clip_library,
                    );
                }
                if theme::styled_button(ui, "[U] Dodge", ButtonRole::Secondary).clicked() {
                    state.anim_stage.trigger_arena_input(
                        CombatInput::Dodge,
                        &state.moveset_library,
                        &state.clip_library,
                    );
                }
                if theme::styled_button(ui, "[G] Guard", ButtonRole::Secondary).clicked() {
                    state.anim_stage.trigger_arena_input(
                        CombatInput::Guard,
                        &state.moveset_library,
                        &state.clip_library,
                    );
                }
                if ui.small_button("[R] Reset Dummy").clicked() {
                    state.anim_stage.reset_arena(&state.moveset_library);
                }
                ui.separator();
                ui.checkbox(&mut state.anim_stage.arena_running, "Live Sim");
                if ui.small_button("Frame").clicked() {
                    state.anim_stage.frame_for_mode();
                }
            });

            // Row 2: Locomotion speed slider + Fired Notifies Feed
            ui.horizontal(|ui| {
                ui.label(RichText::new("Move").size(10.5).color(theme::TEXT_MUTED));
                let speed_lbl = if state.anim_stage.sim_move_speed > 0.75 {
                    "Run"
                } else if state.anim_stage.sim_move_speed > 0.1 {
                    "Walk"
                } else {
                    "Idle"
                };
                if ui
                    .add(
                        egui::Slider::new(&mut state.anim_stage.sim_move_speed, 0.0..=1.0)
                            .show_value(false),
                    )
                    .changed()
                {
                    state.anim_stage.needs_render = true;
                }
                ui.label(
                    RichText::new(speed_lbl)
                        .monospace()
                        .size(10.0)
                        .color(theme::CYAN),
                );
                ui.separator();
                let recent = state
                    .anim_stage
                    .last_notifies
                    .iter()
                    .rev()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("  |  ");
                ui.add(
                    egui::Label::new(
                        RichText::new(if recent.is_empty() {
                            "Press J -> J -> K for 3-Hit Combo · Notifies appear here"
                        } else {
                            recent.as_str()
                        })
                        .size(10.0)
                        .color(if recent.is_empty() {
                            theme::TEXT_MUTED
                        } else {
                            theme::AMBER
                        }),
                    )
                    .truncate(),
                );
            });
        });
}

// ============================================================================
// Shared Interactive 3D GPU Animation Stage Canvas + Mode HUD Overlays
// ============================================================================

fn draw_stage_gpu_canvas(
    ui: &mut Ui,
    state: &mut StudioState,
    size: Vec2,
    is_moveset_arena: bool,
) -> bool {
    let ppp = ui.ctx().pixels_per_point();
    let px_w = (size.x * ppp).round().clamp(64.0, 1920.0) as u32;
    let px_h = (size.y * ppp).round().clamp(64.0, 1200.0) as u32;
    if state.anim_stage.viewport_px != [px_w, px_h] {
        state.anim_stage.viewport_px = [px_w, px_h];
        state.anim_stage.needs_render = true;
    }

    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());

    // 1. Paint live GPU texture from `AnimationStagePass` (or sleek matte studio placeholder)
    if let Some(tex) = state.anim_stage.texture_id {
        ui.painter().image(
            tex,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        draw_stage_fallback_preview(ui.painter(), rect, state, is_moveset_arena);
    }

    // 2. Orbit / Pan / Zoom & LMB 3D Bone Picking
    let hovered = resp.hovered();
    if hovered {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = (1.0 - scroll * 0.0025).clamp(0.75, 1.35);
            state.anim_stage.distance = (state.anim_stage.distance * factor).clamp(1.2, 60.0);
            state.anim_stage.needs_render = true;
        }
        if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::F)) {
            state.anim_stage.frame_for_mode();
        }
        if !is_moveset_arena
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.key_pressed(Key::Space))
        {
            state.anim_stage.playing = !state.anim_stage.playing;
            state.anim_stage.needs_render = true;
        }
    }

    let alt_down = ui.input(|i| i.modifiers.alt);
    let shift_down = ui.input(|i| i.modifiers.shift);
    let orbiting =
        resp.dragged_by(PointerButton::Middle) && !shift_down
            || (resp.dragged_by(PointerButton::Primary) && alt_down);
    let panning =
        resp.dragged_by(PointerButton::Secondary)
            || (resp.dragged_by(PointerButton::Middle) && shift_down);

    if orbiting {
        let d = resp.drag_delta();
        state.anim_stage.yaw -= d.x * 0.008;
        state.anim_stage.pitch = (state.anim_stage.pitch + d.y * 0.008).clamp(-1.45, 1.45);
        state.anim_stage.needs_render = true;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if panning {
        let d = resp.drag_delta();
        let (right, up, _) = state.anim_stage.camera_basis();
        let scale = (state.anim_stage.distance * 0.0022).max(0.002);
        state.anim_stage.target -= right * (d.x * scale);
        state.anim_stage.target += up * (d.y * scale);
        state.anim_stage.needs_render = true;
        ui.ctx().set_cursor_icon(CursorIcon::Move);
    } else if !is_moveset_arena
        && resp.clicked_by(PointerButton::Primary)
        && !alt_down
        && let Some(pos) = resp.interact_pointer_pos()
        && let Some(picked) = state
            .anim_stage
            .pick_stage_bone(rect, pos, &state.clip_library)
    {
        state.anim_stage.selected_bone = picked;
        state.anim_stage.needs_render = true;
    }

    // 3. Top-left HUD overlays clipped cleanly inside stage rect
    let overlay_rect = rect.shrink(8.0);
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(overlay_rect)
            .layout(Layout::top_down(Align::LEFT)),
    );
    child_ui.set_clip_rect(overlay_rect);
    if is_moveset_arena {
        draw_moveset_hud_overlay(&mut child_ui, state);
    } else {
        draw_clip_stage_hud_overlay(&mut child_ui, state);
    }

    hovered
}

fn draw_clip_stage_hud_overlay(ui: &mut Ui, state: &mut StudioState) {
    let clip_name = state
        .anim_stage
        .active_clip(&state.clip_library)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "No Clip".to_string());
    let clip_target = state
        .anim_stage
        .active_clip(&state.clip_library)
        .map(|c| c.target.clone())
        .unwrap_or_default();

    theme::overlay_pill_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 2.0);
            ui.label(
                RichText::new(&clip_name)
                    .strong()
                    .size(11.5)
                    .color(Color32::WHITE),
            );
            ui.separator();

            // Target selector: Humanoid | MC 26.3 Mob | .bbmodel Prop
            let target_lbl = match &clip_target {
                ClipTargetKind::Humanoid7 => format!("Humanoid ({})", state.anim_stage.preview_actor_skin),
                ClipTargetKind::McMob { kind } => format!("Mob ({kind})"),
                ClipTargetKind::BbModel { model_name } => format!("BBModel ({model_name})"),
                ClipTargetKind::GenericProp => "Prop".to_string(),
            };
            egui::ComboBox::from_id_salt("clip_stage_target_combo")
                .width(126.0)
                .selected_text(target_lbl)
                .show_ui(ui, |ui| {
                    ui.label(RichText::new("Humanoid Skins").size(10.0).color(theme::TEXT_MUTED));
                    let skins = state.available_skins.clone();
                    for skin in &skins {
                        if ui
                            .selectable_label(
                                matches!(clip_target, ClipTargetKind::Humanoid7)
                                    && state.anim_stage.preview_actor_skin.eq_ignore_ascii_case(skin),
                                format!("Humanoid · {skin}"),
                            )
                            .clicked()
                        {
                            state.anim_stage.preview_actor_skin = skin.clone();
                            state.anim_stage.preview_bbmodel_idx = None;
                            if let Some(c) =
                                state.clip_library.find_mut(&state.anim_stage.selected_clip_id)
                            {
                                c.target = ClipTargetKind::Humanoid7;
                            }
                            state.anim_stage.needs_render = true;
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("MC 26.3 Mobs").size(10.0).color(theme::TEXT_MUTED));
                    for &(mob_id, mob_label) in &PREVIEW_MOB_KINDS {
                        if ui
                            .selectable_label(
                                matches!(&clip_target, ClipTargetKind::McMob { kind } if kind == mob_id),
                                format!("Mob · {mob_label}"),
                            )
                            .clicked()
                        {
                            state.anim_stage.preview_mob_kind = mob_id.to_string();
                            state.anim_stage.preview_bbmodel_idx = None;
                            if let Some(c) =
                                state.clip_library.find_mut(&state.anim_stage.selected_clip_id)
                            {
                                c.target = ClipTargetKind::McMob {
                                    kind: mob_id.to_string(),
                                };
                            }
                            state.anim_stage.needs_render = true;
                        }
                    }
                    if !state.custom_models.is_empty() {
                        ui.separator();
                        ui.label(RichText::new(".bbmodel Props").size(10.0).color(theme::TEXT_MUTED));
                        let models: Vec<(usize, String)> = state
                            .custom_models
                            .iter()
                            .enumerate()
                            .map(|(i, m)| (i, m.model.name.clone()))
                            .collect();
                        for (idx, m_name) in models {
                            if ui
                                .selectable_label(
                                    state.anim_stage.preview_bbmodel_idx == Some(idx),
                                    format!("BBModel · {m_name}"),
                                )
                                .clicked()
                            {
                                state.anim_stage.preview_bbmodel_idx = Some(idx);
                                if let Some(c) = state
                                    .clip_library
                                    .find_mut(&state.anim_stage.selected_clip_id)
                                {
                                    c.target = ClipTargetKind::BbModel { model_name: m_name };
                                }
                                state.anim_stage.needs_render = true;
                            }
                        }
                    }
                });

            ui.separator();
            if ui
                .selectable_label(state.anim_stage.show_skeleton, RichText::new("Skeleton").size(10.5))
                .clicked()
            {
                state.anim_stage.show_skeleton = !state.anim_stage.show_skeleton;
                state.anim_stage.needs_render = true;
            }
            if ui
                .selectable_label(state.anim_stage.show_hitboxes, RichText::new("Hitboxes").size(10.5))
                .clicked()
            {
                state.anim_stage.show_hitboxes = !state.anim_stage.show_hitboxes;
                state.anim_stage.needs_render = true;
            }
            if ui
                .selectable_label(state.anim_stage.show_hurtboxes, RichText::new("Hurtboxes").size(10.5))
                .clicked()
            {
                state.anim_stage.show_hurtboxes = !state.anim_stage.show_hurtboxes;
                state.anim_stage.needs_render = true;
            }
            if ui
                .selectable_label(
                    state.anim_stage.show_cancel_ring,
                    RichText::new("Cancel Ring").size(10.5),
                )
                .clicked()
            {
                state.anim_stage.show_cancel_ring = !state.anim_stage.show_cancel_ring;
                state.anim_stage.needs_render = true;
            }
        });
    });
}

fn draw_moveset_hud_overlay(ui: &mut Ui, state: &StudioState) {
    let dummy = &state.anim_stage.dummy;
    let action_label = state
        .anim_stage
        .active_moveset(&state.moveset_library)
        .and_then(|ms| {
            state
                .anim_stage
                .controller
                .current_action_id
                .as_deref()
                .and_then(|id| ms.find_action(id))
        })
        .map(|a| a.name.as_str())
        .unwrap_or("Neutral / Idle");

    theme::overlay_pill_frame().show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
        ui.horizontal_wrapped(|ui| {
            // Live Combo Counter
            if dummy.combo_hits > 0 {
                let _ = theme::status_pill(
                    ui,
                    &format!("{} HIT COMBO · {:.1} DMG", dummy.combo_hits, dummy.combo_damage),
                    PillTone::Warn,
                );
            }
            // Active action pill
            let _ = theme::status_pill(ui, action_label, PillTone::Info);

            // Live combat window status pills
            if !state.anim_stage.active_hitboxes.is_empty() {
                let _ = theme::status_pill(ui, "HITBOX ACTIVE", PillTone::Danger);
            }
            if state.anim_stage.in_cancel_window {
                let _ = theme::status_pill(ui, "CANCEL WINDOW", PillTone::Info);
            }
            if state.anim_stage.invulnerable {
                let _ = theme::status_pill(ui, "I-FRAMES", PillTone::Success);
            }
            if state.anim_stage.parrying {
                let _ = theme::status_pill(ui, "PARRY", PillTone::Warn);
            } else if state.anim_stage.guarding {
                let _ = theme::status_pill(ui, "GUARD", PillTone::Warn);
            }
            if state.anim_stage.controller.is_in_hitstop() {
                let _ = theme::status_pill(ui, "HITSTOP", PillTone::Warn);
            }
        });

        // Dummy HP Bar
        let hp_frac = (dummy.hp / dummy.max_hp.max(1.0)).clamp(0.0, 1.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Dummy HP {:.1} / {:.0}", dummy.hp, dummy.max_hp))
                    .monospace()
                    .size(10.5)
                    .color(theme::TEXT_PRIMARY),
            );
            let bar_w = 132.0;
            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 10.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(bar_rect, CornerRadius::same(2), Color32::from_rgb(30, 32, 38));
            let fill_rect = Rect::from_min_size(
                bar_rect.min,
                Vec2::new(bar_rect.width() * hp_frac, bar_rect.height()),
            );
            let hp_col = if dummy.hurt_flash_s > 0.0 {
                Color32::from_rgb(255, 118, 92)
            } else {
                Color32::from_rgb(220, 66, 66)
            };
            p.rect_filled(fill_rect, CornerRadius::same(2), hp_col);
            p.rect_stroke(
                bar_rect,
                CornerRadius::same(2),
                Stroke::new(1.0, theme::BORDER_STRONG),
                StrokeKind::Inside,
            );
        });
    });
}

fn draw_stage_fallback_preview(
    painter: &egui::Painter,
    rect: Rect,
    state: &StudioState,
    is_moveset_arena: bool,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_rgb(24, 27, 34));
    let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
    let (_, _, vp) = state.anim_stage.camera_matrices(aspect);
    let project = |p: Vec3| -> Option<Pos2> {
        let clip = vp * Vec4::new(p.x, p.y, p.z, 1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        Some(Pos2::new(
            rect.left() + (ndc.x * 0.5 + 0.5) * rect.width(),
            rect.top() + (0.5 - ndc.y * 0.5) * rect.height(),
        ))
    };

    // Subtle floor grid
    let grid_col = Color32::from_rgb(42, 46, 56);
    for i in -3..=3 {
        let f = i as f32;
        if let (Some(a), Some(b)) = (project(Vec3::new(f, 0.0, -3.0)), project(Vec3::new(f, 0.0, 3.0))) {
            painter.line_segment([a, b], Stroke::new(1.0, grid_col));
        }
        if let (Some(a), Some(b)) = (project(Vec3::new(-3.0, 0.0, f)), project(Vec3::new(3.0, 0.0, f))) {
            painter.line_segment([a, b], Stroke::new(1.0, grid_col));
        }
    }

    // Draw projected Fighter skeleton preview so headless / pre-GPU frames still look vivid
    let (bones, _) = state.anim_stage.evaluate_stage_fighter_rig(&state.clip_library);
    for b in &bones {
        let is_sel = AnimationClip::bone_canonical_name(b.id)
            .eq_ignore_ascii_case(&state.anim_stage.selected_bone);
        let col = if is_sel { theme::AMBER } else { theme::CYAN };
        if let (Some(p0), Some(p1)) = (
            b.parent_pivot.and_then(project),
            project(b.world_pivot),
        ) {
            painter.line_segment([p0, p1], Stroke::new(2.0, col));
        }
        if let (Some(p0), Some(p1)) = (
            project(b.world_pivot),
            b.end_effector.and_then(project),
        ) {
            painter.line_segment([p0, p1], Stroke::new(2.0, col));
        }
        if let Some(pt) = project(b.world_pivot) {
            painter.circle_filled(pt, if is_sel { 4.0 } else { 2.5 }, col);
        }
    }

    if is_moveset_arena {
        let d_base = state.anim_stage.dummy.position;
        if let (Some(a), Some(b)) = (project(d_base), project(d_base + Vec3::new(0.0, 1.8, 0.0))) {
            let d_col = if state.anim_stage.dummy.hurt_flash_s > 0.0 {
                Color32::from_rgb(255, 84, 84)
            } else {
                Color32::from_rgb(84, 214, 134)
            };
            painter.line_segment([a, b], Stroke::new(4.0, d_col));
            painter.circle_filled(b, 6.0, d_col);
        }
    }

    painter.text(
        Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0),
        Align2::RIGHT_BOTTOM,
        "MMB/Alt+LMB Orbit · RMB Pan · Scroll Zoom",
        FontId::proportional(10.0),
        theme::TEXT_MUTED,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::dope_sheet::draw_dope_sheet;
    use crate::ui::viewport::draw_viewport_slot;
    use crate::ui::{PRIMARY_VIEWPORT_ID, Workspace};

    #[test]
    fn anim_stage_camera_ray_unprojection_hits_target() {
        let stage = AnimStageState::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let (origin, dir) = stage.screen_to_world_ray(rect, rect.center());
        assert!(origin.is_finite() && dir.is_finite());
        assert!((dir.length() - 1.0).abs() < 1e-4);

        // Ray through the exact viewport center must pass directly through `stage.target`
        let to_target = stage.target - origin;
        let proj = to_target.dot(dir);
        assert!(proj > 0.0, "target should be in front of camera");
        let closest = origin + dir * proj;
        assert!(
            closest.distance(stage.target) < 1e-3,
            "center ray missed target by {}",
            closest.distance(stage.target)
        );
    }

    #[test]
    fn moveset_arena_3_hit_combo_connects_on_combat_dummy() {
        let clips = AnimationClipLibrary::with_starters();
        let movesets = MovesetLibrary::with_starters();
        let mut stage = AnimStageState {
            mode: AnimateStageMode::Moveset,
            ..Default::default()
        };
        stage.frame_for_mode();

        // Hit 1: Light Attack (`light_1` -> `light_jab`, damage 4.0)
        assert!(stage.trigger_arena_input(CombatInput::LightAttack, &movesets, &clips));
        assert_eq!(stage.controller.current_action_id.as_deref(), Some("light_1"));

        // Step until Hit 1 lands and cancel window opens
        for _ in 0..25 {
            stage.tick_stage(1.0 / 60.0, &movesets, &clips);
            if stage.dummy.combo_hits >= 1 && stage.in_cancel_window {
                break;
            }
        }
        assert_eq!(stage.dummy.combo_hits, 1, "Hit 1 (light_jab) should connect");
        assert!((stage.dummy.combo_damage - 4.0).abs() < 0.05);

        // Hit 2: Chain Light Attack (`light_2` -> `cross_slash`, damage 5.5)
        assert!(stage.trigger_arena_input(CombatInput::LightAttack, &movesets, &clips));
        assert_eq!(stage.controller.current_action_id.as_deref(), Some("light_2"));

        for _ in 0..30 {
            stage.tick_stage(1.0 / 60.0, &movesets, &clips);
            if stage.dummy.combo_hits >= 2 && stage.in_cancel_window {
                break;
            }
        }
        assert_eq!(stage.dummy.combo_hits, 2, "Hit 2 (cross_slash) should connect");
        assert!((stage.dummy.combo_damage - 9.5).abs() < 0.05);

        // Hit 3: Chain Heavy Attack (`heavy_launcher`, damage 9.0)
        assert!(stage.trigger_arena_input(CombatInput::HeavyAttack, &movesets, &clips));
        assert_eq!(
            stage.controller.current_action_id.as_deref(),
            Some("heavy_launcher")
        );

        for _ in 0..35 {
            stage.tick_stage(1.0 / 60.0, &movesets, &clips);
            if stage.dummy.combo_hits >= 3 {
                break;
            }
        }
        assert_eq!(stage.dummy.combo_hits, 3, "Hit 3 (heavy_launcher) should connect");
        assert!(
            (stage.dummy.combo_damage - 18.5).abs() < 0.05,
            "Expected 18.5 total combo damage (4.0 + 5.5 + 9.0), got {}",
            stage.dummy.combo_damage
        );
        assert!(stage.dummy.hp < stage.dummy.max_hp);
        assert!(!stage.last_notifies.is_empty());
    }

    #[test]
    fn headless_animate_workspace_renders_all_three_submodes_cleanly() {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let mut state = StudioState::default();
        state.set_workspace(Workspace::Animate);

        // Populate an NLA strip on Actor 0 so Scene Dope Sheet renders it cleanly
        let strip_id = state.sequence.actors[0].add_nla_strip(NlaStrip {
            id: 0,
            clip_id: "walk_cycle".to_string(),
            start_s: 0.25,
            duration_s: 2.0,
            trim_in_s: 0.0,
            speed: 1.0,
            repeat: true,
            blend_in_s: 0.15,
            blend_out_s: 0.15,
            weight: 1.0,
            mask: BoneMask::FullBody,
            muted: false,
        });
        state.dope_sheet.selected_nla_strip = Some((0, strip_id));

        for mode in AnimateStageMode::ALL {
            state.anim_stage.mode = mode;
            state.anim_stage.frame_for_mode();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 760.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                egui::Panel::bottom("test_dope_sheet")
                    .default_size(240.0)
                    .show(ui, |ui| {
                        draw_dope_sheet(&mut state, ui);
                    });
                egui::CentralPanel::default().show(ui, |ui| {
                    draw_viewport_slot(&mut state, ui, PRIMARY_VIEWPORT_ID, None);
                });
            });
            assert!(!out.shapes.is_empty(), "mode {mode:?} emitted zero shapes");
            out.textures_delta.clear();
        }
    }
}
