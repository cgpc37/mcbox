//! Moveset assets, fighting-game combo graph controller, and combat training dummy simulation.
//!
//! Provides data-driven [`MovesetAsset`]s, [`ActorAnimController`] (smooth quaternion crossfading,
//! `InputBufferWindow` -> `CancelWindow` combo chaining, hitstop freeze frames, and live rig/mob
//! evaluation), and [`CombatDummyState`] + [`hitbox_overlaps_aabb`] for instant interactive combat
//! prototyping in Clip Studio and runtime gameplay.

use crate::clips::{AnimNotify, AnimWindow, AnimWindowKind, AnimationClip, AnimationClipLibrary, slugify_id};
use crate::parenting::{euler_deg_to_quat, quat_to_euler_deg};
use crate::{BoneId, EvaluatedBone, EvaluatedMeshPart, RigTrack};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn default_true() -> bool {
    true
}

fn default_blend_in_s() -> f32 {
    0.08
}

/// Abstract player/AI combat input consumed by [`MovesetAsset`] combo edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CombatInput {
    LightAttack,
    HeavyAttack,
    Special,
    Dodge,
    Guard,
    Jump,
}

impl CombatInput {
    pub const ALL: [Self; 6] = [
        Self::LightAttack,
        Self::HeavyAttack,
        Self::Special,
        Self::Dodge,
        Self::Guard,
        Self::Jump,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::LightAttack => "Light Attack",
            Self::HeavyAttack => "Heavy Attack",
            Self::Special => "Special",
            Self::Dodge => "Dodge",
            Self::Guard => "Guard",
            Self::Jump => "Jump",
        }
    }

    pub const fn key_hint(self) -> &'static str {
        match self {
            Self::LightAttack => "J / LMB",
            Self::HeavyAttack => "K / RMB",
            Self::Special => "U / Q",
            Self::Dodge => "Shift / L",
            Self::Guard => "F / Block",
            Self::Jump => "Space",
        }
    }
}

/// Directed transition in a [`MovesetAsset`] combo graph.
///
/// An empty `from_action` (`""`) denotes a neutral starter transition; `"*"` matches any action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComboEdge {
    pub from_action: String,
    pub input: CombatInput,
    pub to_action: String,
    #[serde(default = "default_true")]
    pub require_cancel_window: bool,
    #[serde(default)]
    pub require_hit_confirm: bool,
}

/// A named playable action inside a [`MovesetAsset`] bound to a clip in [`AnimationClipLibrary`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MovesetAction {
    pub id: String,
    pub name: String,
    pub clip_id: String,
    #[serde(default = "default_blend_in_s")]
    pub blend_in_s: f32,
    #[serde(default)]
    pub priority: i32,
}

/// Data-driven locomotion + combat moveset asset (`.moveset.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MovesetAsset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub idle_clip: String,
    #[serde(default)]
    pub walk_clip: String,
    #[serde(default)]
    pub run_clip: String,
    #[serde(default)]
    pub jump_clip: String,
    #[serde(default)]
    pub guard_clip: String,
    #[serde(default)]
    pub actions: Vec<MovesetAction>,
    #[serde(default)]
    pub combo_edges: Vec<ComboEdge>,
}

impl MovesetAsset {
    /// Built-in brawler moveset showcasing a 3-hit combo (`light_1 -> light_2 -> heavy_launcher`),
    /// special uppercut cancels (`light_1/light_2 -> uppercut`), and dodge cancels from any hit.
    pub fn brawler_starter() -> Self {
        Self {
            id: "brawler_starter".to_string(),
            name: "Brawler Starter".to_string(),
            idle_clip: "idle_breathing".to_string(),
            walk_clip: "walk_cycle".to_string(),
            run_clip: "sprint_run".to_string(),
            jump_clip: "jump_and_land".to_string(),
            guard_clip: "guard_block".to_string(),
            actions: vec![
                MovesetAction {
                    id: "light_1".to_string(),
                    name: "Light Jab (Hit 1)".to_string(),
                    clip_id: "light_jab".to_string(),
                    blend_in_s: 0.06,
                    priority: 10,
                },
                MovesetAction {
                    id: "light_2".to_string(),
                    name: "Cross Slash (Hit 2)".to_string(),
                    clip_id: "cross_slash".to_string(),
                    blend_in_s: 0.06,
                    priority: 15,
                },
                MovesetAction {
                    id: "heavy_launcher".to_string(),
                    name: "Heavy Launcher (Hit 3)".to_string(),
                    clip_id: "heavy_launcher".to_string(),
                    blend_in_s: 0.08,
                    priority: 20,
                },
                MovesetAction {
                    id: "uppercut".to_string(),
                    name: "Uppercut Special".to_string(),
                    clip_id: "uppercut_special".to_string(),
                    blend_in_s: 0.07,
                    priority: 25,
                },
                MovesetAction {
                    id: "dodge".to_string(),
                    name: "Dodge Roll".to_string(),
                    clip_id: "dodge_roll".to_string(),
                    blend_in_s: 0.05,
                    priority: 30,
                },
                MovesetAction {
                    id: "guard".to_string(),
                    name: "Guard Block".to_string(),
                    clip_id: "guard_block".to_string(),
                    blend_in_s: 0.08,
                    priority: 5,
                },
                MovesetAction {
                    id: "jump".to_string(),
                    name: "Jump & Land".to_string(),
                    clip_id: "jump_and_land".to_string(),
                    blend_in_s: 0.06,
                    priority: 5,
                },
            ],
            combo_edges: vec![
                // Neutral starters
                ComboEdge {
                    from_action: String::new(),
                    input: CombatInput::LightAttack,
                    to_action: "light_1".to_string(),
                    require_cancel_window: false,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: String::new(),
                    input: CombatInput::HeavyAttack,
                    to_action: "heavy_launcher".to_string(),
                    require_cancel_window: false,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: String::new(),
                    input: CombatInput::Special,
                    to_action: "uppercut".to_string(),
                    require_cancel_window: false,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: String::new(),
                    input: CombatInput::Dodge,
                    to_action: "dodge".to_string(),
                    require_cancel_window: false,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: String::new(),
                    input: CombatInput::Guard,
                    to_action: "guard".to_string(),
                    require_cancel_window: false,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: String::new(),
                    input: CombatInput::Jump,
                    to_action: "jump".to_string(),
                    require_cancel_window: false,
                    require_hit_confirm: false,
                },
                // 3-hit combo chain: light_1 -> light_2 -> heavy_launcher
                ComboEdge {
                    from_action: "light_1".to_string(),
                    input: CombatInput::LightAttack,
                    to_action: "light_2".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "light_1".to_string(),
                    input: CombatInput::HeavyAttack,
                    to_action: "heavy_launcher".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "light_2".to_string(),
                    input: CombatInput::HeavyAttack,
                    to_action: "heavy_launcher".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "light_2".to_string(),
                    input: CombatInput::LightAttack,
                    to_action: "heavy_launcher".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                // Special cancels
                ComboEdge {
                    from_action: "light_1".to_string(),
                    input: CombatInput::Special,
                    to_action: "uppercut".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "light_2".to_string(),
                    input: CombatInput::Special,
                    to_action: "uppercut".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                // Dodge cancel from any hit
                ComboEdge {
                    from_action: "light_1".to_string(),
                    input: CombatInput::Dodge,
                    to_action: "dodge".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "light_2".to_string(),
                    input: CombatInput::Dodge,
                    to_action: "dodge".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "heavy_launcher".to_string(),
                    input: CombatInput::Dodge,
                    to_action: "dodge".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                ComboEdge {
                    from_action: "uppercut".to_string(),
                    input: CombatInput::Dodge,
                    to_action: "dodge".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
                // Roll-attack followup
                ComboEdge {
                    from_action: "dodge".to_string(),
                    input: CombatInput::LightAttack,
                    to_action: "light_1".to_string(),
                    require_cancel_window: true,
                    require_hit_confirm: false,
                },
            ],
        }
    }

    /// Looks up a [`MovesetAction`] by ID or name (exact match first, then case-insensitive).
    pub fn find_action(&self, id_or_name: &str) -> Option<&MovesetAction> {
        let q = id_or_name.trim();
        if q.is_empty() {
            return None;
        }
        self.actions
            .iter()
            .find(|a| a.id == q)
            .or_else(|| self.actions.iter().find(|a| a.name == q))
            .or_else(|| self.actions.iter().find(|a| a.id.eq_ignore_ascii_case(q)))
            .or_else(|| self.actions.iter().find(|a| a.name.eq_ignore_ascii_case(q)))
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize MovesetAsset '{}': {e}", self.id))
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        let cleaned = json.trim_start_matches('\u{feff}');
        serde_json::from_str(cleaned).map_err(|e| format!("Invalid MovesetAsset JSON: {e}"))
    }

    /// Loads all `.moveset.json` files from `dir`. Returns `Ok(Vec::new())` if `dir` does not exist.
    pub fn load_dir(dir: &Path) -> Result<Vec<Self>, String> {
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let entries = std::fs::read_dir(dir)
            .map_err(|e| format!("Failed to read moveset directory {}: {e}", dir.display()))?;
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".moveset.json"))
            })
            .collect();
        paths.sort();

        let mut loaded = Vec::new();
        for path in paths {
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Ok(ms) = Self::from_json(&text)
            {
                loaded.push(ms);
            }
        }
        Ok(loaded)
    }

    /// Persists this moveset as `<dir>/<sanitized_id>.moveset.json`.
    pub fn save_to_dir(&self, dir: &Path) -> Result<PathBuf, String> {
        let json = self.to_json_pretty()?;
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create moveset directory {}: {e}", dir.display()))?;
        let path = dir.join(format!("{}.moveset.json", slugify_id(&self.id, "moveset")));
        std::fs::write(&path, json)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        Ok(path)
    }
}

/// Library managing built-in and user-authored [`MovesetAsset`]s.
#[derive(Clone, Debug, Default)]
pub struct MovesetLibrary {
    pub movesets: Vec<MovesetAsset>,
}

impl MovesetLibrary {
    pub fn with_starters() -> Self {
        Self {
            movesets: vec![MovesetAsset::brawler_starter()],
        }
    }

    pub fn find(&self, id_or_name: &str) -> Option<&MovesetAsset> {
        let q = id_or_name.trim();
        if q.is_empty() {
            return None;
        }
        self.movesets
            .iter()
            .find(|m| m.id == q)
            .or_else(|| self.movesets.iter().find(|m| m.name == q))
            .or_else(|| self.movesets.iter().find(|m| m.id.eq_ignore_ascii_case(q)))
            .or_else(|| {
                self.movesets
                    .iter()
                    .find(|m| m.name.eq_ignore_ascii_case(q))
            })
    }

    pub fn find_mut(&mut self, id_or_name: &str) -> Option<&mut MovesetAsset> {
        let q = id_or_name.trim();
        if q.is_empty() {
            return None;
        }
        let idx = self
            .movesets
            .iter()
            .position(|m| m.id == q)
            .or_else(|| self.movesets.iter().position(|m| m.name == q))
            .or_else(|| self.movesets.iter().position(|m| m.id.eq_ignore_ascii_case(q)))
            .or_else(|| {
                self.movesets
                    .iter()
                    .position(|m| m.name.eq_ignore_ascii_case(q))
            })?;
        self.movesets.get_mut(idx)
    }

    pub fn add_or_replace(&mut self, moveset: MovesetAsset) -> usize {
        if let Some(idx) = self
            .movesets
            .iter()
            .position(|m| m.id.eq_ignore_ascii_case(&moveset.id))
        {
            self.movesets[idx] = moveset;
            idx
        } else {
            self.movesets.push(moveset);
            self.movesets.len() - 1
        }
    }

    pub fn load_dir(&mut self, dir: &Path) -> Result<usize, String> {
        let loaded = MovesetAsset::load_dir(dir)?;
        let count = loaded.len();
        for ms in loaded {
            self.add_or_replace(ms);
        }
        Ok(count)
    }

    pub fn save_to_dir(&self, dir: &Path) -> Result<usize, String> {
        for ms in &self.movesets {
            ms.save_to_dir(dir)?;
        }
        Ok(self.movesets.len())
    }
}

/// Per-frame gameplay outputs emitted by [`ActorAnimController::tick`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimTickOutput {
    pub notifies: Vec<AnimNotify>,
    pub active_hitboxes: Vec<AnimWindow>,
    pub invulnerable: bool,
    pub guarding: bool,
    pub parrying: bool,
    pub in_cancel_window: bool,
    pub root_impulse: Option<Vec3>,
    pub completed_clip: Option<String>,
}

/// Real-time animation state machine for a character or mob with quaternion crossfading,
/// combo graph execution, `InputBufferWindow` -> `CancelWindow` chaining, and hitstop freezes.
#[derive(Clone, Debug)]
pub struct ActorAnimController {
    pub current_clip_id: String,
    pub current_time_s: f32,
    pub current_looping: bool,
    pub current_action_id: Option<String>,
    pub prev_clip_id: Option<String>,
    pub prev_time_s: f32,
    pub blend_elapsed_s: f32,
    pub blend_duration_s: f32,
    pub playback_speed: f32,
    pub hitstop_remaining_s: f32,
    pub hit_confirmed: bool,
    pub buffered_input: Option<CombatInput>,
    pub buffer_timer_s: f32,
    pub moveset_id: Option<String>,
    pub locomotion_speed: f32,
    prev_sample_time_s: f32,
}

impl Default for ActorAnimController {
    fn default() -> Self {
        Self::new("idle_breathing")
    }
}

impl ActorAnimController {
    pub fn new(initial_clip_id: impl Into<String>) -> Self {
        Self {
            current_clip_id: initial_clip_id.into(),
            current_time_s: 0.0,
            current_looping: true,
            current_action_id: None,
            prev_clip_id: None,
            prev_time_s: 0.0,
            blend_elapsed_s: 0.0,
            blend_duration_s: 0.0,
            playback_speed: 1.0,
            hitstop_remaining_s: 0.0,
            hit_confirmed: false,
            buffered_input: None,
            buffer_timer_s: 0.0,
            moveset_id: None,
            locomotion_speed: 0.0,
            prev_sample_time_s: -1e-4,
        }
    }

    pub fn with_moveset(moveset: &MovesetAsset) -> Self {
        let mut ctrl = Self::new(&moveset.idle_clip);
        ctrl.moveset_id = Some(moveset.id.clone());
        ctrl
    }

    pub fn set_moveset(&mut self, moveset: &MovesetAsset) {
        self.moveset_id = Some(moveset.id.clone());
        if self.current_clip_id.is_empty() && !moveset.idle_clip.is_empty() {
            self.play_clip(&moveset.idle_clip, 0.12, true);
        }
    }

    /// Starts playing `clip_id`, smoothly crossfading from the previous clip over `blend_in_s`.
    pub fn play_clip(&mut self, clip_id: impl Into<String>, blend_in_s: f32, looping: bool) {
        let next_clip = clip_id.into();
        let blend_in_s = blend_in_s.max(0.0);
        if !self.current_clip_id.is_empty() && blend_in_s > 1e-4 {
            self.prev_clip_id = Some(self.current_clip_id.clone());
            self.prev_time_s = self.current_time_s;
            self.blend_elapsed_s = 0.0;
            self.blend_duration_s = blend_in_s;
        } else {
            self.prev_clip_id = None;
            self.blend_elapsed_s = 0.0;
            self.blend_duration_s = 0.0;
        }
        self.current_clip_id = next_clip;
        self.current_time_s = 0.0;
        self.prev_sample_time_s = -1e-4;
        self.current_looping = looping;
        self.hit_confirmed = false;
    }

    /// Directly triggers a named [`MovesetAction`] by ID or display name.
    pub fn trigger_action(
        &mut self,
        action_id: &str,
        moveset: &MovesetAsset,
        clips: &AnimationClipLibrary,
    ) -> bool {
        let Some(action) = moveset.find_action(action_id) else {
            return false;
        };
        let looping = clips
            .find(&action.clip_id)
            .map(|c| c.looping)
            .unwrap_or(false);
        self.play_clip(&action.clip_id, action.blend_in_s, looping);
        self.current_action_id = Some(action.id.clone());
        self.buffered_input = None;
        self.buffer_timer_s = 0.0;
        true
    }

    /// Updates neutral locomotion speed (`0.0` = idle, `> 0.1` = walk, `> 0.75` = run).
    /// Only switches clips when no combat action is currently active.
    pub fn set_locomotion(&mut self, speed: f32, moveset: &MovesetAsset) {
        self.locomotion_speed = speed.max(0.0);
        if self.current_action_id.is_none() {
            let target = self.desired_locomotion_clip(moveset);
            if !target.is_empty() && target != self.current_clip_id {
                self.play_clip(target, 0.15, true);
            }
        }
    }

    /// Releases a held guard action and blends back to locomotion.
    pub fn release_guard(&mut self, moveset: &MovesetAsset) {
        let is_guarding = self
            .current_action_id
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case("guard"))
            || (!moveset.guard_clip.is_empty() && self.current_clip_id == moveset.guard_clip);
        if is_guarding {
            self.current_action_id = None;
            let target = self.desired_locomotion_clip(moveset).to_string();
            if !target.is_empty() {
                self.play_clip(target, 0.12, true);
            }
        }
    }

    /// Processes a [`CombatInput`] against `moveset`:
    /// - Executes immediately when a matching [`ComboEdge`] is currently eligible;
    /// - Otherwise stores the input in the buffer when inside an `InputBufferWindow` so it
    ///   auto-chains the instant the next `CancelWindow` opens!
    pub fn send_input(
        &mut self,
        input: CombatInput,
        moveset: &MovesetAsset,
        clips: &AnimationClipLibrary,
    ) -> bool {
        if self.try_execute_edge(input, moveset, clips) {
            return true;
        }
        // Buffer only if a matching outgoing combo edge exists from the active action
        // and we are inside an InputBufferWindow (or fallback tail when no buffer window is authored).
        let Some(curr_action) = self.current_action_id.as_deref() else {
            return false;
        };
        let has_edge = self.find_matching_edge(curr_action, input, moveset).is_some();
        if !has_edge {
            return false;
        }
        let can_buffer = if let Some(clip) = clips.find(&self.current_clip_id) {
            if clip.has_input_buffer_windows() {
                clip.is_in_input_buffer(self.current_time_s)
            } else {
                clip.duration_s > 1e-4 && self.current_time_s >= clip.duration_s * 0.55
            }
        } else {
            false
        };
        if can_buffer {
            self.buffered_input = Some(input);
            self.buffer_timer_s = 0.45;
            true
        } else {
            false
        }
    }

    /// Triggers hitstop impact freeze frames for `seconds` (takes the max if already in hitstop).
    pub fn trigger_hitstop(&mut self, seconds: f32) {
        self.hitstop_remaining_s = self.hitstop_remaining_s.max(seconds.max(0.0));
    }

    pub fn is_in_hitstop(&self) -> bool {
        self.hitstop_remaining_s > 0.0
    }

    /// Records that the current attack action connected on a target (enables `require_hit_confirm` edges).
    pub fn mark_hit_confirmed(&mut self) {
        self.hit_confirmed = true;
    }

    /// Queries whether the currently playing clip is inside the named window type:
    /// `"cancel"`, `"hitbox"`, `"invulnerable"`, `"guard"`, `"parry"`, `"buffer"`, or `"impulse"`.
    pub fn is_in_window(&self, kind_query: &str, clips: &AnimationClipLibrary) -> bool {
        let Some(clip) = clips.find(&self.current_clip_id) else {
            return false;
        };
        let t = self.current_time_s;
        match kind_query.trim().to_ascii_lowercase().as_str() {
            "cancel" | "cancel_window" => clip.is_in_cancel_window(t, None),
            "hitbox" => !clip.active_hitboxes_at(t).is_empty(),
            "invulnerable" | "invuln" | "iframe" | "iframes" => clip.hurtbox_flags_at(t).0,
            "guard" | "block" => clip.hurtbox_flags_at(t).1,
            "parry" => clip.hurtbox_flags_at(t).2,
            "buffer" | "input_buffer" => clip.is_in_input_buffer(t),
            "impulse" | "root_impulse" => clip.root_impulse_at(t).is_some(),
            _ => false,
        }
    }

    /// Returns all canonical window names currently active (e.g. `["hitbox", "cancel"]`) for
    /// synchronizing with `studio-logic`'s `LogicRuntime::set_actor_anim_windows`.
    pub fn active_window_tags(&self, clips: &AnimationClipLibrary) -> Vec<String> {
        let mut tags = Vec::new();
        for name in ["cancel", "hitbox", "invulnerable", "guard", "parry"] {
            if self.is_in_window(name, clips) {
                tags.push(name.to_string());
            }
        }
        tags
    }

    /// Advances playback, crossfade, hitstop freeze frames, notify triggers, and buffered combo chains.
    pub fn tick(
        &mut self,
        dt: f32,
        moveset: Option<&MovesetAsset>,
        clips: &AnimationClipLibrary,
    ) -> AnimTickOutput {
        let dt = dt.max(0.0);

        // 1. Hitstop freeze: hold exact pose frame & suppress notifies/motion until hitstop expires.
        if self.hitstop_remaining_s > 0.0 {
            self.hitstop_remaining_s = (self.hitstop_remaining_s - dt).max(0.0);
            let mut out = AnimTickOutput::default();
            if let Some(clip) = clips.find(&self.current_clip_id) {
                let (invuln, guard, parry) = clip.hurtbox_flags_at(self.current_time_s);
                out.invulnerable = invuln;
                out.guarding = guard;
                out.parrying = parry;
                out.in_cancel_window = clip.is_in_cancel_window(self.current_time_s, None);
            }
            return out;
        }

        // 2. Advance crossfade blend & input buffer expiration timer.
        if self.prev_clip_id.is_some() {
            self.blend_elapsed_s += dt;
            self.prev_time_s += dt * self.playback_speed.max(0.0);
            if self.blend_elapsed_s >= self.blend_duration_s {
                self.prev_clip_id = None;
            }
        }
        if self.buffered_input.is_some() {
            self.buffer_timer_s -= dt;
            if self.buffer_timer_s <= 0.0 {
                self.buffered_input = None;
                self.buffer_timer_s = 0.0;
            }
        }

        // 3. Advance current clip time & collect crossed notifies.
        let mut out = AnimTickOutput::default();
        let mut clip_completed = false;
        if let Some(clip) = clips.find(&self.current_clip_id) {
            let prev_t = self.prev_sample_time_s;
            let raw_next = self.current_time_s + dt * self.playback_speed.max(0.0);
            let dur = clip.duration_s.max(1e-4);

            if self.current_looping {
                out.notifies = clip
                    .notifies_crossed(prev_t, raw_next)
                    .into_iter()
                    .cloned()
                    .collect();
                let wrapped = raw_next.rem_euclid(dur);
                self.current_time_s = wrapped;
                self.prev_sample_time_s = wrapped;
            } else {
                let clamped = raw_next.min(dur);
                out.notifies = clip
                    .notifies_crossed(prev_t, clamped)
                    .into_iter()
                    .cloned()
                    .collect();
                self.current_time_s = clamped;
                self.prev_sample_time_s = clamped;
                if raw_next >= dur {
                    clip_completed = true;
                    out.completed_clip = Some(self.current_clip_id.clone());
                }
            }
        }

        // 4. Consume buffered combo input if a cancel window opened (or clip just completed).
        if let Some(ms) = moveset {
            let mut transitioned = false;
            if let Some(buf_input) = self.buffered_input
                && self.try_execute_edge(buf_input, ms, clips)
            {
                transitioned = true;
            }
            if clip_completed && !transitioned {
                self.current_action_id = None;
                if let Some(buf_input) = self.buffered_input
                    && self.try_execute_edge(buf_input, ms, clips)
                {
                    transitioned = true;
                }
                if !transitioned {
                    let loco = self.desired_locomotion_clip(ms).to_string();
                    if !loco.is_empty() {
                        self.play_clip(loco, 0.12, true);
                    }
                }
            }
            if transitioned && let Some(new_clip) = clips.find(&self.current_clip_id) {
                // Fire any notifies authored right at t == 0.0 on the newly started clip.
                let start_notifies = new_clip.notifies_crossed(-1e-4, 0.0);
                out.notifies.extend(start_notifies.into_iter().cloned());
                self.prev_sample_time_s = 0.0;
            }
        }

        // 5. Populate active window outputs for the live clip at `self.current_time_s`.
        if let Some(clip) = clips.find(&self.current_clip_id) {
            let t = self.current_time_s;
            out.active_hitboxes = clip.active_hitboxes_at(t).into_iter().cloned().collect();
            let (invuln, guard, parry) = clip.hurtbox_flags_at(t);
            out.invulnerable = invuln;
            out.guarding = guard;
            out.parrying = parry;
            out.in_cancel_window = clip.is_in_cancel_window(t, None);
            out.root_impulse = clip.root_impulse_at(t);
        }

        out
    }

    /// Samples blended per-bone Euler rotations (degrees) and root offset (blocks), applying smooth
    /// `Quat::slerp` crossfading when transitioning from a previous clip.
    pub fn sample_blended_pose(&self, clips: &AnimationClipLibrary) -> (BTreeMap<BoneId, Vec3>, Vec3) {
        let mut rots = BTreeMap::new();
        let Some(curr_clip) = clips.find(&self.current_clip_id) else {
            return (rots, Vec3::ZERO);
        };
        let curr_root = curr_clip.sample_root_offset(self.current_time_s);

        let blend_alpha = if let Some(ref prev_id) = self.prev_clip_id
            && self.blend_duration_s > 1e-5
            && let Some(prev_clip) = clips.find(prev_id)
        {
            let raw = (self.blend_elapsed_s / self.blend_duration_s).clamp(0.0, 1.0);
            let smooth = raw * raw * (3.0 - 2.0 * raw);
            Some((prev_clip, smooth))
        } else {
            None
        };

        for bone in BoneId::ALL {
            let curr_deg = curr_clip.sample_humanoid_bone_rot(bone, self.current_time_s);
            let final_deg = if let Some((prev_clip, alpha)) = blend_alpha {
                let prev_deg = prev_clip.sample_humanoid_bone_rot(bone, self.prev_time_s);
                let q_prev = euler_deg_to_quat(prev_deg);
                let q_curr = euler_deg_to_quat(curr_deg);
                quat_to_euler_deg(q_prev.slerp(q_curr, alpha))
            } else {
                curr_deg
            };
            rots.insert(bone, final_deg);
        }

        let root_offset = if let Some((prev_clip, alpha)) = blend_alpha {
            let prev_root = prev_clip.sample_root_offset(self.prev_time_s);
            prev_root.lerp(curr_root, alpha)
        } else {
            curr_root
        };

        (rots, root_offset)
    }

    /// Evaluates a humanoid [`RigTrack`] using the controller's live quaternion-blended clip pose.
    pub fn evaluate_rig_pose(
        &self,
        rig: &RigTrack,
        clips: &AnimationClipLibrary,
    ) -> (Vec<EvaluatedBone>, Vec<EvaluatedMeshPart>) {
        let (rots, root_offset) = self.sample_blended_pose(clips);
        rig.evaluate_from_clip_pose(&rots, root_offset)
    }

    /// Projects the live blended clip pose into standard Minecraft 26.3 mob animation parameters:
    /// `(head_yaw, head_pitch, limb_pos, limb_speed, attack_progress)`.
    pub fn evaluate_mob_pose_params(
        &self,
        clips: &AnimationClipLibrary,
    ) -> (f32, f32, f32, f32, f32) {
        let (rots, _) = self.sample_blended_pose(clips);
        let head = rots.get(&BoneId::Head).copied().unwrap_or(Vec3::ZERO);
        let head_yaw = head.y;
        let head_pitch = head.x;

        let left_leg_x = rots.get(&BoneId::LeftLeg).map_or(0.0, |v| v.x.abs());
        let right_leg_x = rots.get(&BoneId::RightLeg).map_or(0.0, |v| v.x.abs());
        let leg_swing = left_leg_x.max(right_leg_x);
        let limb_speed = (leg_swing / 45.0).max(self.locomotion_speed).clamp(0.0, 1.0);
        let limb_pos = self.current_time_s * 6.0;

        let attack_progress = if let Some(clip) = clips.find(&self.current_clip_id) {
            let is_attack_clip = clip
                .windows
                .iter()
                .any(|w| matches!(w.kind, AnimWindowKind::Hitbox { .. }));
            if is_attack_clip && clip.duration_s > 1e-4 {
                (self.current_time_s / clip.duration_s).clamp(0.0, 1.0)
            } else {
                0.0
            }
        } else {
            0.0
        };

        (head_yaw, head_pitch, limb_pos, limb_speed, attack_progress)
    }

    fn desired_locomotion_clip<'a>(&self, moveset: &'a MovesetAsset) -> &'a str {
        if self.locomotion_speed > 0.75 && !moveset.run_clip.is_empty() {
            &moveset.run_clip
        } else if self.locomotion_speed > 0.1 && !moveset.walk_clip.is_empty() {
            &moveset.walk_clip
        } else {
            &moveset.idle_clip
        }
    }

    fn find_matching_edge<'a>(
        &self,
        from_action: &str,
        input: CombatInput,
        moveset: &'a MovesetAsset,
    ) -> Option<&'a ComboEdge> {
        moveset
            .combo_edges
            .iter()
            .find(|e| e.input == input && e.from_action.eq_ignore_ascii_case(from_action))
            .or_else(|| {
                if !from_action.is_empty() {
                    moveset
                        .combo_edges
                        .iter()
                        .find(|e| e.input == input && e.from_action == "*")
                } else {
                    None
                }
            })
    }

    fn try_execute_edge(
        &mut self,
        input: CombatInput,
        moveset: &MovesetAsset,
        clips: &AnimationClipLibrary,
    ) -> bool {
        let from_action = self.current_action_id.as_deref().unwrap_or("");
        let Some(edge) = self.find_matching_edge(from_action, input, moveset) else {
            return false;
        };
        if edge.require_hit_confirm && !self.hit_confirmed {
            return false;
        }
        if edge.require_cancel_window && !from_action.is_empty() {
            let Some(clip) = clips.find(&self.current_clip_id) else {
                return false;
            };
            if !clip_allows_cancel_for_input(clip, self.current_time_s, input) {
                return false;
            }
        }
        let target_action = edge.to_action.clone();
        self.trigger_action(&target_action, moveset, clips)
    }
}

fn clip_allows_cancel_for_input(clip: &AnimationClip, time_s: f32, input: CombatInput) -> bool {
    match input {
        CombatInput::Dodge => {
            clip.is_in_cancel_window(time_s, Some("dodge"))
                || clip.is_in_cancel_window(time_s, Some("combo"))
        }
        CombatInput::Guard => {
            clip.is_in_cancel_window(time_s, Some("guard"))
                || clip.is_in_cancel_window(time_s, Some("dodge"))
                || clip.is_in_cancel_window(time_s, Some("combo"))
        }
        CombatInput::LightAttack | CombatInput::HeavyAttack | CombatInput::Special => {
            clip.is_in_cancel_window(time_s, Some("combo"))
        }
        CombatInput::Jump => {
            clip.is_in_cancel_window(time_s, Some("jump"))
                || clip.is_in_cancel_window(time_s, Some("combo"))
        }
    }
}

/// Interactive training dummy state for testing hitboxes, knockback, hitstop, and combos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CombatDummyState {
    pub spawn_position: Vec3,
    pub position: Vec3,
    pub velocity: Vec3,
    pub hp: f32,
    pub max_hp: f32,
    pub hitstun_s: f32,
    pub hurt_flash_s: f32,
    pub combo_hits: u32,
    pub combo_damage: f32,
    pub last_hit_action: String,
    #[serde(default)]
    idle_recovery_timer_s: f32,
}

impl Default for CombatDummyState {
    fn default() -> Self {
        Self::new(Vec3::new(0.0, 0.0, 1.35))
    }
}

impl CombatDummyState {
    pub fn new(spawn_position: Vec3) -> Self {
        Self {
            spawn_position,
            position: spawn_position,
            velocity: Vec3::ZERO,
            hp: 100.0,
            max_hp: 100.0,
            hitstun_s: 0.0,
            hurt_flash_s: 0.0,
            combo_hits: 0,
            combo_damage: 0.0,
            last_hit_action: String::new(),
            idle_recovery_timer_s: 0.0,
        }
    }

    /// Applies an incoming combat hit: reduces HP, launches knockback velocity, triggers hitstun
    /// and hurt flash, and increments combo counters.
    pub fn apply_hit(
        &mut self,
        damage: f32,
        knockback: [f32; 3],
        hitstop_s: f32,
        action_name: &str,
    ) {
        const KNOCKBACK_TO_VEL: f32 = 10.0;
        let dmg = damage.max(0.0);
        self.hp = (self.hp - dmg).max(0.0);
        self.velocity = Vec3::from_array(knockback) * KNOCKBACK_TO_VEL;
        self.hitstun_s = (0.35 + hitstop_s.max(0.0) * 3.0).clamp(0.25, 1.25);
        self.hurt_flash_s = 0.18;
        self.combo_hits = self.combo_hits.saturating_add(1);
        self.combo_damage += dmg;
        self.last_hit_action = action_name.to_string();
        self.idle_recovery_timer_s = 0.0;
    }

    /// Advances dummy physics (velocity, gravity, ground bounce at `y = 0`, friction) and smoothly
    /// recovers back toward [`Self::spawn_position`] once the combo finishes.
    pub fn tick(&mut self, dt: f32) {
        const GRAVITY: f32 = 16.0;
        const MAX_SUBSTEP: f32 = 1.0 / 30.0;

        let mut remaining = dt.max(0.0);
        if remaining <= 0.0 {
            return;
        }
        while remaining > 0.0 {
            let step = remaining.min(MAX_SUBSTEP);
            remaining -= step;

            self.hitstun_s = (self.hitstun_s - step).max(0.0);
            self.hurt_flash_s = (self.hurt_flash_s - step).max(0.0);

            if self.position.y > 0.0 || self.velocity.y > 0.0 {
                self.velocity.y -= GRAVITY * step;
            }
            self.position += self.velocity * step;

            if self.position.y <= 0.0 {
                self.position.y = 0.0;
                if self.velocity.y < -1.2 {
                    self.velocity.y = -self.velocity.y * 0.28;
                } else {
                    self.velocity.y = 0.0;
                }
                let friction = (-8.0 * step).exp();
                self.velocity.x *= friction;
                self.velocity.z *= friction;
            } else {
                let drag = (-1.5 * step).exp();
                self.velocity.x *= drag;
                self.velocity.z *= drag;
            }

            if self.position.y <= 0.0 && self.velocity.length_squared() < 1e-4 {
                self.velocity = Vec3::ZERO;
            }

            if self.hitstun_s <= 0.0 && self.position.y <= 0.0 {
                self.idle_recovery_timer_s += step;
                if self.idle_recovery_timer_s >= 1.2 {
                    self.combo_hits = 0;
                    self.combo_damage = 0.0;
                    let alpha = (4.0 * step).clamp(0.0, 1.0);
                    self.position = self.position.lerp(self.spawn_position, alpha);
                    if self.position.distance(self.spawn_position) < 0.01 {
                        self.position = self.spawn_position;
                    }
                    self.hp = (self.hp + 40.0 * step).min(self.max_hp);
                }
            }
        }
    }

    /// Immediately restores the dummy to spawn with full HP and zeroed combo stats.
    pub fn reset(&mut self) {
        self.position = self.spawn_position;
        self.velocity = Vec3::ZERO;
        self.hp = self.max_hp;
        self.hitstun_s = 0.0;
        self.hurt_flash_s = 0.0;
        self.combo_hits = 0;
        self.combo_damage = 0.0;
        self.last_hit_action.clear();
        self.idle_recovery_timer_s = 0.0;
    }

    /// Returns the dummy's world-space hurtbox `(min, max)` AABB (standard humanoid proportions).
    pub fn hurtbox_aabb(&self) -> (Vec3, Vec3) {
        let min = Vec3::new(
            self.position.x - 0.35,
            self.position.y,
            self.position.z - 0.35,
        );
        let max = Vec3::new(
            self.position.x + 0.35,
            self.position.y + 1.85,
            self.position.z + 0.35,
        );
        (min, max)
    }
}

/// Tests whether an oriented hitbox attached to `bone_world_mat` at local `offset` with
/// `half_extents` overlaps the world-space axis-aligned box `[target_min, target_max]`.
///
/// Uses an exact 15-axis Separating Axis Theorem (OBB vs AABB) test, falling back to a world-space
/// bounding-box test if the bone matrix contains degenerate scale.
pub fn hitbox_overlaps_aabb(
    bone_world_mat: Mat4,
    offset: [f32; 3],
    half_extents: [f32; 3],
    target_min: Vec3,
    target_max: Vec3,
) -> bool {
    if !bone_world_mat.is_finite()
        || !target_min.is_finite()
        || !target_max.is_finite()
        || half_extents.iter().any(|&h| !h.is_finite() || h < 0.0)
    {
        return false;
    }
    let t_half = (target_max - target_min) * 0.5;
    if t_half.x < 0.0 || t_half.y < 0.0 || t_half.z < 0.0 {
        return false;
    }
    let t_center = (target_min + target_max) * 0.5;

    let obb_center = bone_world_mat.transform_point3(Vec3::from_array(offset));
    let col_x = bone_world_mat.x_axis.truncate();
    let col_y = bone_world_mat.y_axis.truncate();
    let col_z = bone_world_mat.z_axis.truncate();

    let len_x = col_x.length();
    let len_y = col_y.length();
    let len_z = col_z.length();
    if len_x < 1e-6 || len_y < 1e-6 || len_z < 1e-6 {
        let world_half =
            col_x.abs() * half_extents[0] + col_y.abs() * half_extents[1] + col_z.abs() * half_extents[2];
        let delta = (obb_center - t_center).abs();
        return delta.x <= world_half.x + t_half.x + 1e-6
            && delta.y <= world_half.y + t_half.y + 1e-6
            && delta.z <= world_half.z + t_half.z + 1e-6;
    }

    let u = [col_x / len_x, col_y / len_y, col_z / len_z];
    let h = [
        half_extents[0] * len_x,
        half_extents[1] * len_y,
        half_extents[2] * len_z,
    ];
    let e = [Vec3::X, Vec3::Y, Vec3::Z];
    let d = obb_center - t_center;

    let separated = |axis: Vec3| -> bool {
        if axis.length_squared() < 1e-8 {
            return false;
        }
        let dist = d.dot(axis).abs();
        let r_obb = h[0] * u[0].dot(axis).abs()
            + h[1] * u[1].dot(axis).abs()
            + h[2] * u[2].dot(axis).abs();
        let r_aabb = t_half.x * axis.x.abs() + t_half.y * axis.y.abs() + t_half.z * axis.z.abs();
        dist > r_obb + r_aabb + 1e-6
    };

    for world_axis in e {
        if separated(world_axis) {
            return false;
        }
    }
    for obb_axis in u {
        if separated(obb_axis) {
            return false;
        }
    }
    for world_axis in e {
        for obb_axis in u {
            if separated(world_axis.cross(obb_axis)) {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::AnimNotifyKind;

    #[test]
    fn moveset_json_and_library_dir_roundtrip() {
        let lib = MovesetLibrary::with_starters();
        let starter = lib.find("brawler_starter").expect("brawler starter").clone();
        let json = starter.to_json_pretty().expect("serialize moveset");
        let parsed = MovesetAsset::from_json(&json).expect("deserialize moveset");
        assert_eq!(parsed, starter);

        let tmp_dir = std::env::temp_dir().join("studio_timeline_test_movesets_io");
        let _ = std::fs::remove_dir_all(&tmp_dir);
        let saved = lib.save_to_dir(&tmp_dir).expect("save movesets");
        assert_eq!(saved, 1);

        let mut loaded = MovesetLibrary::default();
        let n = loaded.load_dir(&tmp_dir).expect("load movesets");
        assert_eq!(n, 1);
        assert_eq!(loaded.find("brawler_starter"), Some(&starter));
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn full_three_hit_combo_input_buffer_cancel_hitbox_hitstop_and_dummy_physics() {
        let clips = AnimationClipLibrary::with_starters();
        let moveset = MovesetAsset::brawler_starter();
        let rig = RigTrack {
            name: "Fighter".to_string(),
            ..Default::default()
        };
        let mut ctrl = ActorAnimController::with_moveset(&moveset);
        let mut dummy = CombatDummyState::default();
        assert!((dummy.position - Vec3::new(0.0, 0.0, 1.35)).length() < 1e-5);
        assert!((dummy.hp - 100.0).abs() < 1e-5);

        // 1. Neutral LightAttack -> starts light_1 (light_jab)
        assert!(ctrl.send_input(CombatInput::LightAttack, &moveset, &clips));
        assert_eq!(ctrl.current_action_id.as_deref(), Some("light_1"));
        assert_eq!(ctrl.current_clip_id, "light_jab");

        // Advance to t = 0.14s: inside InputBufferWindow [0.10..0.38] & Hitbox [0.12..0.24],
        // BEFORE CancelWindow [0.18..0.38] opens!
        let tick1 = ctrl.tick(0.14, Some(&moveset), &clips);
        assert!(
            !tick1.notifies.is_empty(),
            "PlaySfx notify at 0.10s should fire"
        );
        assert_eq!(tick1.active_hitboxes.len(), 1);
        assert!(ctrl.is_in_window("hitbox", &clips));
        assert!(!ctrl.is_in_window("cancel", &clips));

        // Verify Hit 1 hitbox overlaps dummy in front of fighter!
        let (bones1, meshes1) = ctrl.evaluate_rig_pose(&rig, &clips);
        assert_eq!(bones1.len(), BoneId::ALL.len());
        assert!(!meshes1.is_empty());
        let (dummy_min, dummy_max) = dummy.hurtbox_aabb();
        let hb1 = &tick1.active_hitboxes[0];
        if let AnimWindowKind::Hitbox {
            ref bone,
            offset,
            half_extents,
            damage,
            knockback,
            hitstop_s,
        } = hb1.kind
        {
            let bone_id = AnimationClip::bone_from_name(bone).expect("valid bone");
            let eval_bone = bones1.iter().find(|b| b.id == bone_id).expect("bone mat");
            assert!(
                hitbox_overlaps_aabb(
                    eval_bone.world_matrix,
                    offset,
                    half_extents,
                    dummy_min,
                    dummy_max
                ),
                "light_jab hitbox should overlap dummy at z=1.35"
            );
            dummy.apply_hit(damage, knockback, hitstop_s, "light_1");
            ctrl.trigger_hitstop(hitstop_s);
            ctrl.mark_hit_confirmed();
        } else {
            panic!("expected Hitbox window");
        }
        assert!(ctrl.hit_confirmed);
        assert!(ctrl.is_in_hitstop());
        assert_eq!(dummy.combo_hits, 1);
        assert!((dummy.hp - 96.0).abs() < 1e-4);

        // Verify hitstop freezes `current_time_s`!
        let frozen_t = ctrl.current_time_s;
        let _ = ctrl.tick(0.02, Some(&moveset), &clips);
        assert!((ctrl.current_time_s - frozen_t).abs() < 1e-6);
        assert!(ctrl.is_in_hitstop());
        let _ = ctrl.tick(0.02, Some(&moveset), &clips);
        assert!((ctrl.current_time_s - frozen_t).abs() < 1e-6);
        assert!(!ctrl.is_in_hitstop());

        // Buffer second LightAttack during InputBufferWindow (still before CancelWindow @ 0.18s)
        assert!(ctrl.send_input(CombatInput::LightAttack, &moveset, &clips));
        assert_eq!(ctrl.current_action_id.as_deref(), Some("light_1"));
        assert_eq!(ctrl.buffered_input, Some(CombatInput::LightAttack));

        // 2. Advance 0.05s -> enters CancelWindow [0.18..0.38] -> auto-chains into light_2 (cross_slash)!
        let _ = ctrl.tick(0.05, Some(&moveset), &clips);
        assert_eq!(ctrl.current_action_id.as_deref(), Some("light_2"));
        assert_eq!(ctrl.current_clip_id, "cross_slash");
        assert_eq!(ctrl.buffered_input, None);
        assert_eq!(ctrl.prev_clip_id.as_deref(), Some("light_jab"));

        // Verify crossfade produces smooth intermediate pose
        let (blended_rots, _) = ctrl.sample_blended_pose(&clips);
        assert!(blended_rots.contains_key(&BoneId::RightArm));

        // Advance light_2 to t = 0.16s (inside InputBufferWindow [0.12..0.42], before CancelWindow [0.22..0.42])
        let tick2 = ctrl.tick(0.16, Some(&moveset), &clips);
        assert_eq!(tick2.active_hitboxes.len(), 1);
        // Buffer HeavyAttack during InputBufferWindow
        assert!(ctrl.send_input(CombatInput::HeavyAttack, &moveset, &clips));
        assert_eq!(ctrl.current_action_id.as_deref(), Some("light_2"));
        assert_eq!(ctrl.buffered_input, Some(CombatInput::HeavyAttack));

        // 3. Advance 0.08s -> crosses CancelWindow @ 0.22s -> auto-chains into heavy_launcher!
        let _ = ctrl.tick(0.08, Some(&moveset), &clips);
        assert_eq!(ctrl.current_action_id.as_deref(), Some("heavy_launcher"));
        assert_eq!(ctrl.current_clip_id, "heavy_launcher");
        assert_eq!(ctrl.buffered_input, None);

        // Advance heavy_launcher to t = 0.25s -> emits CameraShake + EmitLogicEvent("heavy_finisher")
        // and activates Heavy Launcher Hitbox [0.20..0.36]!
        let tick3 = ctrl.tick(0.25, Some(&moveset), &clips);
        assert!(tick3.notifies.iter().any(|n| matches!(
            &n.kind,
            AnimNotifyKind::EmitLogicEvent { event_name } if event_name == "heavy_finisher"
        )));
        assert!(
            tick3
                .notifies
                .iter()
                .any(|n| matches!(n.kind, AnimNotifyKind::CameraShake { .. }))
        );
        assert_eq!(tick3.active_hitboxes.len(), 1);

        // Reset dummy position briefly to test clean heavy launcher collision + knockback
        let prev_hp = dummy.hp;
        dummy.position = dummy.spawn_position;
        let (bones3, _) = ctrl.evaluate_rig_pose(&rig, &clips);
        let (dmin, dmax) = dummy.hurtbox_aabb();
        if let AnimWindowKind::Hitbox {
            ref bone,
            offset,
            half_extents,
            damage,
            knockback,
            hitstop_s,
        } = tick3.active_hitboxes[0].kind
        {
            let bone_id = AnimationClip::bone_from_name(bone).unwrap();
            let eval_bone = bones3.iter().find(|b| b.id == bone_id).unwrap();
            assert!(hitbox_overlaps_aabb(
                eval_bone.world_matrix,
                offset,
                half_extents,
                dmin,
                dmax
            ));
            dummy.apply_hit(damage, knockback, hitstop_s, "heavy_launcher");
        }
        assert_eq!(dummy.combo_hits, 2);
        assert!((dummy.hp - (prev_hp - 9.0)).abs() < 1e-4);
        assert!(dummy.velocity.y > 0.0);
        assert!(dummy.velocity.z > 0.0);

        // Tick dummy physics: launches upward & backward, lands back at y == 0, then auto-recovers
        dummy.tick(0.15);
        assert!(dummy.position.y > 0.1, "dummy should launch airborne");
        assert!(dummy.position.z > 1.35, "dummy should be knocked backward");

        dummy.tick(1.2);
        assert!(dummy.position.y.abs() < 1e-5, "dummy should land at y = 0");

        // Reset restores initial spawn & full HP
        dummy.reset();
        assert!((dummy.position - dummy.spawn_position).length() < 1e-5);
        assert!((dummy.hp - dummy.max_hp).abs() < 1e-5);
        assert_eq!(dummy.combo_hits, 0);
        assert!((dummy.combo_damage).abs() < 1e-5);

        // Verify mob pose parameters return non-zero attack progress during heavy_launcher
        let (_, _, _, _, attack_progress) = ctrl.evaluate_mob_pose_params(&clips);
        assert!(attack_progress > 0.1 && attack_progress < 1.0);
    }

    #[test]
    fn dodge_cancel_invulnerability_and_guard_parry_windows() {
        let clips = AnimationClipLibrary::with_starters();
        let moveset = MovesetAsset::brawler_starter();
        let mut ctrl = ActorAnimController::with_moveset(&moveset);

        // Start heavy_launcher and advance into its dodge-only CancelWindow [0.38..0.60]
        assert!(ctrl.trigger_action("heavy_launcher", &moveset, &clips));
        let _ = ctrl.tick(0.45, Some(&moveset), &clips);
        assert!(ctrl.is_in_window("cancel", &clips));

        // LightAttack must NOT cancel out of heavy_launcher's dodge-only window
        assert!(!ctrl.send_input(CombatInput::LightAttack, &moveset, &clips));
        assert_eq!(ctrl.current_action_id.as_deref(), Some("heavy_launcher"));

        // Dodge cancels cleanly out of heavy_launcher!
        assert!(ctrl.send_input(CombatInput::Dodge, &moveset, &clips));
        assert_eq!(ctrl.current_action_id.as_deref(), Some("dodge"));
        let dodge_tick = ctrl.tick(0.15, Some(&moveset), &clips);
        assert!(dodge_tick.invulnerable);
        assert!(ctrl.is_in_window("invulnerable", &clips));
        assert!(dodge_tick.root_impulse.is_some());

        // Guard parry window [0.0..0.18] vs active guard [0.18..1.0]
        assert!(ctrl.trigger_action("guard", &moveset, &clips));
        let parry_tick = ctrl.tick(0.08, Some(&moveset), &clips);
        assert!(parry_tick.guarding);
        assert!(parry_tick.parrying);
        assert!(ctrl.is_in_window("parry", &clips));

        let guard_tick = ctrl.tick(0.25, Some(&moveset), &clips);
        assert!(guard_tick.guarding);
        assert!(!guard_tick.parrying);
        assert!(ctrl.is_in_window("guard", &clips));
        assert!(!ctrl.is_in_window("parry", &clips));
    }
}
