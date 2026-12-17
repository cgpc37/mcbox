//! Autonomous NPC behaviors (idle, look-at, follow, patrol waypoints, escort/lead)
//! and NarrativeCraft-style world interaction triggers.

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Key used inside `Sequence.extensions` when persisting [`NpcWorldState`].
pub const EXTENSION_KEY: &str = "npc_world";

fn default_follow_min_dist() -> f32 {
    2.4
}

fn default_npc_speed() -> f32 {
    3.6
}

fn default_lead_wait_dist() -> f32 {
    6.5
}

fn default_true() -> bool {
    true
}

fn default_one_u32() -> u32 {
    1
}

fn default_interact_radius() -> f32 {
    3.0
}

fn default_cutscene_duration() -> f32 {
    4.0
}

fn default_transition_duration() -> f32 {
    2.5
}

fn default_overlay_duration() -> f32 {
    3.0
}

fn default_impulse_radius() -> f32 {
    6.0
}

fn default_impulse_strength() -> f32 {
    12.0
}

/// Default gizmo wireframe color (RGB) for [`WorldInteraction`] spheres in the 3D Editor viewport.
pub const DEFAULT_INTERACTION_COLOR_RGB: [u8; 3] = [64, 224, 128];

fn default_interaction_color_rgb() -> [u8; 3] {
    DEFAULT_INTERACTION_COLOR_RGB
}

/// Autonomous locomotion & attention behavior for an NPC actor.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum NpcBehaviorKind {
    #[default]
    Idle,
    LookAtPlayer,
    FollowPlayer {
        #[serde(default = "default_follow_min_dist")]
        min_dist: f32,
        #[serde(default = "default_npc_speed")]
        speed: f32,
    },
    PatrolWaypoints {
        #[serde(default)]
        points: Vec<Vec3>,
        #[serde(default = "default_npc_speed")]
        speed: f32,
        #[serde(default = "default_true")]
        loop_path: bool,
    },
    LeadPlayerTo {
        #[serde(default)]
        points: Vec<Vec3>,
        #[serde(default = "default_lead_wait_dist")]
        wait_dist: f32,
        #[serde(default = "default_npc_speed")]
        speed: f32,
    },
}

impl NpcBehaviorKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::LookAtPlayer => "Look at Player",
            Self::FollowPlayer { .. } => "Follow Player",
            Self::PatrolWaypoints { .. } => "Patrol Waypoints",
            Self::LeadPlayerTo { .. } => "Lead Player To",
        }
    }
}

/// Live simulation state of a single autonomous NPC agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NpcAgentState {
    pub actor_name: String,
    #[serde(default)]
    pub behavior: NpcBehaviorKind,
    #[serde(default)]
    pub current_waypoint: usize,
    #[serde(default)]
    pub pos: Vec3,
    #[serde(default)]
    pub yaw_deg: f32,
    #[serde(default)]
    pub walk_phase: f32,
    #[serde(default)]
    pub moving: bool,
}

impl Default for NpcAgentState {
    fn default() -> Self {
        Self {
            actor_name: "Chloe".to_string(),
            behavior: NpcBehaviorKind::LookAtPlayer,
            current_waypoint: 0,
            pos: Vec3::ZERO,
            yaw_deg: 0.0,
            walk_phase: 0.0,
            moving: false,
        }
    }
}

impl NpcAgentState {
    pub fn new(actor_name: impl Into<String>, pos: Vec3, behavior: NpcBehaviorKind) -> Self {
        Self {
            actor_name: actor_name.into(),
            behavior,
            current_waypoint: 0,
            pos,
            yaw_deg: 0.0,
            walk_phase: 0.0,
            moving: false,
        }
    }

    /// Advances the NPC's locomotion, facing yaw, walk cycle phase, and terrain height snapping.
    ///
    /// `ground_y(x, current_y, z)` resolves terrain surface height beneath `(x, z)`.
    pub fn step(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        ground_y: &dyn Fn(f32, f32, f32) -> f32,
    ) {
        let dt = dt.clamp(0.0, 0.25);
        if dt <= 0.0 {
            return;
        }

        let turn_rate = 360.0 * dt;
        self.moving = false;

        match self.behavior.clone() {
            NpcBehaviorKind::Idle => {
                self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
            }
            NpcBehaviorKind::LookAtPlayer => {
                self.face_point(player_pos, turn_rate);
                self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
            }
            NpcBehaviorKind::FollowPlayer { min_dist, speed } => {
                let to_player = Vec2::new(player_pos.x - self.pos.x, player_pos.z - self.pos.z);
                let dist = to_player.length();
                self.face_point(player_pos, turn_rate);
                let stop_dist = min_dist.max(0.5);
                if dist > stop_dist && speed > 0.0 {
                    let step_len = (speed * dt).min(dist - stop_dist);
                    let dir = to_player / dist;
                    self.pos.x += dir.x * step_len;
                    self.pos.z += dir.y * step_len;
                    self.moving = true;
                    self.walk_phase += dt * speed * 2.2;
                }
                self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
            }
            NpcBehaviorKind::PatrolWaypoints {
                points,
                speed,
                loop_path,
            } => {
                if !points.is_empty() && speed > 0.0 {
                    if self.current_waypoint >= points.len() {
                        if loop_path {
                            self.current_waypoint = 0;
                        } else {
                            self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
                            return;
                        }
                    }
                    let target = points[self.current_waypoint];
                    let to_target = Vec2::new(target.x - self.pos.x, target.z - self.pos.z);
                    let dist = to_target.length();
                    if dist <= 0.22 {
                        let next = self.current_waypoint + 1;
                        if next < points.len() {
                            self.current_waypoint = next;
                        } else if loop_path {
                            self.current_waypoint = 0;
                        } else {
                            self.current_waypoint = points.len();
                        }
                    } else {
                        self.face_point(target, turn_rate);
                        let step_len = (speed * dt).min(dist);
                        let dir = to_target / dist;
                        self.pos.x += dir.x * step_len;
                        self.pos.z += dir.y * step_len;
                        self.moving = true;
                        self.walk_phase += dt * speed * 2.2;
                    }
                }
                self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
            }
            NpcBehaviorKind::LeadPlayerTo {
                points,
                wait_dist,
                speed,
            } => {
                if points.is_empty() || self.current_waypoint >= points.len() || speed <= 0.0 {
                    self.face_point(player_pos, turn_rate);
                    self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
                    return;
                }
                let player_dist =
                    Vec2::new(player_pos.x - self.pos.x, player_pos.z - self.pos.z).length();
                if player_dist > wait_dist.max(1.5) {
                    // Wait for the player to catch up, turning back to look at them.
                    self.face_point(player_pos, turn_rate);
                    self.moving = false;
                } else {
                    let target = points[self.current_waypoint];
                    let to_target = Vec2::new(target.x - self.pos.x, target.z - self.pos.z);
                    let dist = to_target.length();
                    if dist <= 0.30 {
                        self.current_waypoint += 1;
                    } else {
                        self.face_point(target, turn_rate);
                        let step_len = (speed * dt).min(dist);
                        let dir = to_target / dist;
                        self.pos.x += dir.x * step_len;
                        self.pos.z += dir.y * step_len;
                        self.moving = true;
                        self.walk_phase += dt * speed * 2.2;
                    }
                }
                self.pos.y = ground_y(self.pos.x, self.pos.y, self.pos.z);
            }
        }
    }

    fn face_point(&mut self, target: Vec3, max_delta_deg: f32) {
        let dx = target.x - self.pos.x;
        let dz = target.z - self.pos.z;
        if dx * dx + dz * dz < 1e-6 {
            return;
        }
        let target_yaw = dx.atan2(dz).to_degrees();
        let diff = wrap_angle_deg(target_yaw - self.yaw_deg);
        let step = diff.clamp(-max_delta_deg, max_delta_deg);
        self.yaw_deg = wrap_angle_deg(self.yaw_deg + step);
    }
}

fn wrap_angle_deg(mut deg: f32) -> f32 {
    while deg > 180.0 {
        deg -= 360.0;
    }
    while deg < -180.0 {
        deg += 360.0;
    }
    deg
}

/// Classification of an interactive point or trigger volume in the world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum InteractionKind {
    NpcTalk {
        #[serde(default)]
        npc_name: String,
    },
    #[default]
    InspectPoint,
    PickupItem {
        #[serde(default)]
        item_id: String,
        #[serde(default = "default_one_u32")]
        count: u32,
    },
    ZoneTrigger,
    /// Executes `mc_command` / `rhai_snippet` when the player presses `[E]` nearby,
    /// or automatically on enter when `auto_trigger` is `true`.
    CommandTrigger {
        #[serde(default)]
        auto_trigger: bool,
    },
}

impl InteractionKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::NpcTalk { .. } => "NPC Talk",
            Self::InspectPoint => "Inspect Point",
            Self::PickupItem { .. } => "Pickup Item",
            Self::ZoneTrigger => "Zone Trigger",
            Self::CommandTrigger { .. } => "Command Trigger",
        }
    }

    /// Returns `true` if this interaction fires automatically when the player enters its radius
    /// (i.e. `ZoneTrigger` or `CommandTrigger { auto_trigger: true }`).
    pub fn is_auto_trigger(&self) -> bool {
        matches!(
            self,
            Self::ZoneTrigger | Self::CommandTrigger { auto_trigger: true }
        )
    }
}

/// Declarative side-effecting action executed when a [`WorldInteraction`] trigger fires.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TriggerAction {
    RunMcCommand {
        #[serde(default)]
        command: String,
    },
    RunRhai {
        #[serde(default)]
        snippet: String,
    },
    StartDialogueTree {
        #[serde(default)]
        passage_title: String,
    },
    PlayCutscene {
        #[serde(default)]
        sequence_name: String,
        #[serde(default = "default_true")]
        lock_camera: bool,
        #[serde(default = "default_cutscene_duration")]
        duration_s: f32,
    },
    TransitionPostFx {
        #[serde(default)]
        preset: String,
        #[serde(default = "default_transition_duration")]
        duration_s: f32,
    },
    TransitionTimeOfDay {
        #[serde(default)]
        target_ticks: i64,
        #[serde(default = "default_transition_duration")]
        duration_s: f32,
    },
    ShowOverlayText {
        #[serde(default)]
        text: String,
        #[serde(default = "default_overlay_duration")]
        duration_s: f32,
    },
    TriggerPhysicsImpulse {
        #[serde(default = "default_impulse_radius")]
        radius: f32,
        #[serde(default = "default_impulse_strength")]
        strength: f32,
    },
    PasteSchematic {
        #[serde(default)]
        schematic_name: String,
        #[serde(default)]
        offset: [i32; 3],
        #[serde(default)]
        rotation: u8,
        #[serde(default)]
        flip_x: bool,
        #[serde(default)]
        flip_z: bool,
        #[serde(default = "default_true_flag")]
        skip_air: bool,
    },
    PlayAnimation {
        #[serde(default, alias = "clip")]
        sequence_name: String,
        #[serde(default)]
        actor: String,
        #[serde(default = "default_blend_in")]
        blend_in: f32,
        #[serde(default)]
        looping: bool,
    },
    TriggerMovesetAction {
        #[serde(default)]
        actor: String,
        #[serde(default)]
        action: String,
    },
    /// First-class modular audio playback (supports `minecraft:*` legal local events,
    /// custom `.wav`/`.ogg`/`.mp3`/`.flac` paths, `StudioSfx` keys, and project overrides).
    PlaySound {
        #[serde(default)]
        sound: String,
        #[serde(default = "default_sound_volume")]
        volume: f32,
        #[serde(default = "default_sound_pitch")]
        pitch: f32,
        #[serde(default)]
        spatial_pos: Option<[f32; 3]>,
    },
}

fn default_true_flag() -> bool {
    true
}

fn default_blend_in() -> f32 {
    0.15
}

fn default_sound_volume() -> f32 {
    1.0
}

fn default_sound_pitch() -> f32 {
    1.0
}

impl TriggerAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::RunMcCommand { .. } => "MC Command",
            Self::RunRhai { .. } => "Rhai Script",
            Self::StartDialogueTree { .. } => "Start Dialogue Tree",
            Self::PlayCutscene {
                lock_camera: true, ..
            } => "Cutscene (Locked Cam)",
            Self::PlayCutscene {
                lock_camera: false, ..
            } => "Cutscene (Free Cam)",
            Self::TransitionPostFx { .. } => "PostFX Transition",
            Self::TransitionTimeOfDay { .. } => "Time of Day Transition",
            Self::ShowOverlayText { .. } => "Show Overlay Text",
            Self::TriggerPhysicsImpulse { .. } => "Physics Impulse",
            Self::PasteSchematic { .. } => "Paste Schematic",
            Self::PlayAnimation { .. } => "Play Animation",
            Self::TriggerMovesetAction { .. } => "Trigger Moveset Action",
            Self::PlaySound { .. } => "Play Sound",
        }
    }
}

/// Interactive point, pickup, NPC talk handle, or spatial trigger volume.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldInteraction {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub kind: InteractionKind,
    #[serde(default)]
    pub position: Vec3,
    #[serde(default = "default_interact_radius")]
    pub radius: f32,
    /// Optional rectangular AABB volume extents `(width_x, height_y, depth_z)` centered at `position`.
    /// When `Some`, `contains_point` and trigger polling test the box volume instead of a sphere `radius`.
    #[serde(default)]
    pub box_size: Option<Vec3>,
    #[serde(default)]
    pub event_name: String,
    #[serde(default)]
    pub one_shot: bool,
    #[serde(default)]
    pub triggered: bool,
    /// Optional Minecraft 26.3 command (e.g. `"/time set midnight"` or `"/give @p minecraft:lantern 1"`)
    /// executed directly when this interaction triggers.
    #[serde(default)]
    pub mc_command: String,
    /// Optional inline Rhai script executed when this interaction triggers.
    #[serde(default)]
    pub rhai_snippet: String,
    /// Custom gizmo wireframe RGB color in the 3D Editor viewport (default `[64, 224, 128]`).
    #[serde(default = "default_interaction_color_rgb")]
    pub color_rgb: [u8; 3],
    /// When `true` (default), this trigger's wireframe/gizmo is hidden during live Play mode.
    #[serde(default = "default_true")]
    pub invisible_in_play: bool,
    /// When `true` and `!one_shot`, re-arms after the player exits `radius + 1.5` blocks.
    #[serde(default)]
    pub repeatable: bool,
    /// Transient edge-detection state preventing repeated firing every frame while standing inside.
    #[serde(skip)]
    pub inside_last_frame: bool,
    /// Ordered list of declarative actions dispatched when this trigger activates.
    #[serde(default)]
    pub actions: Vec<TriggerAction>,
}

impl PartialEq for WorldInteraction {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.label == other.label
            && self.kind == other.kind
            && self.position == other.position
            && self.radius == other.radius
            && self.box_size == other.box_size
            && self.event_name == other.event_name
            && self.one_shot == other.one_shot
            && self.triggered == other.triggered
            && self.mc_command == other.mc_command
            && self.rhai_snippet == other.rhai_snippet
            && self.color_rgb == other.color_rgb
            && self.invisible_in_play == other.invisible_in_play
            && self.repeatable == other.repeatable
            && self.actions == other.actions
    }
}

impl Default for WorldInteraction {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            kind: InteractionKind::default(),
            position: Vec3::ZERO,
            radius: default_interact_radius(),
            box_size: None,
            event_name: String::new(),
            one_shot: false,
            triggered: false,
            mc_command: String::new(),
            rhai_snippet: String::new(),
            color_rgb: default_interaction_color_rgb(),
            invisible_in_play: true,
            repeatable: false,
            inside_last_frame: false,
            actions: Vec::new(),
        }
    }
}

impl WorldInteraction {
    /// Returns `true` if `pos` lies inside this interaction's AABB volume (`box_size`, when `Some`)
    /// or its spherical `radius` (when `box_size` is `None`).
    pub fn contains_point(&self, pos: Vec3) -> bool {
        if let Some(size) = self.box_size {
            let half = size.max(Vec3::splat(0.25)) * 0.5;
            let delta = (pos - self.position).abs();
            delta.x <= half.x && delta.y <= half.y && delta.z <= half.z
        } else {
            self.position.distance(pos) <= self.radius.max(0.25)
        }
    }

    /// Returns true if `player_pos` lies inside this interaction's volume and it can still trigger.
    pub fn is_in_range(&self, player_pos: Vec3) -> bool {
        if self.one_shot && self.triggered {
            return false;
        }
        self.contains_point(player_pos)
    }

    /// Returns `true` when this interaction defines a non-empty Minecraft command to execute.
    pub fn has_mc_command(&self) -> bool {
        !self.mc_command.trim().is_empty()
    }

    /// Returns `true` when this interaction defines a non-empty inline Rhai snippet to execute.
    pub fn has_rhai_snippet(&self) -> bool {
        !self.rhai_snippet.trim().is_empty()
    }

    /// Returns `true` when this interaction carries one or more [`TriggerAction`] entries.
    pub fn has_actions(&self) -> bool {
        !self.actions.is_empty()
    }
}

/// Serializable collection of all NPC AI agents and interactive world triggers for an experience.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NpcWorldState {
    #[serde(default)]
    pub agents: Vec<NpcAgentState>,
    #[serde(default)]
    pub interactions: Vec<WorldInteraction>,
}

impl NpcWorldState {
    /// Steps every autonomous NPC agent in the scene.
    pub fn step_all(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        ground_y: &dyn Fn(f32, f32, f32) -> f32,
    ) {
        for agent in &mut self.agents {
            agent.step(dt, player_pos, ground_y);
        }
    }

    /// Finds the closest promptable (non-auto-trigger) interaction within reach of `player_pos`.
    pub fn nearest_prompt_interaction(&self, player_pos: Vec3) -> Option<(usize, &WorldInteraction)> {
        self.interactions
            .iter()
            .enumerate()
            .filter(|(_, inter)| !inter.kind.is_auto_trigger())
            .filter(|(_, inter)| inter.is_in_range(player_pos))
            .min_by(|(_, a), (_, b)| {
                let da = a.position.distance_squared(player_pos);
                let db = b.position.distance_squared(player_pos);
                da.total_cmp(&db)
            })
    }

    /// Evaluates all auto-trigger interactions (`ZoneTrigger` and `CommandTrigger { auto_trigger: true }`)
    /// and returns every trigger freshly entered by `player_pos`.
    ///
    /// - `one_shot` triggers fire once and remain consumed until [`Self::reset_triggers`].
    /// - `repeatable` (non-`one_shot`) triggers are enter-edge-triggered (no per-frame spam while
    ///   standing inside) and automatically re-arm once the player moves beyond `radius + 1.5`.
    pub fn poll_zone_triggers(&mut self, player_pos: Vec3) -> Vec<WorldInteraction> {
        let mut fired = Vec::new();
        for inter in &mut self.interactions {
            if !inter.kind.is_auto_trigger() {
                continue;
            }
            let inside = inter.contains_point(player_pos);
            let outside_hysteresis = if let Some(size) = inter.box_size {
                let half = size.max(Vec3::splat(0.25)) * 0.5 + Vec3::splat(1.5);
                let delta = (player_pos - inter.position).abs();
                delta.x > half.x || delta.y > half.y || delta.z > half.z
            } else {
                inter.position.distance(player_pos) > inter.radius.max(0.25) + 1.5
            };

            if inter.one_shot {
                if inside && !inter.triggered {
                    inter.triggered = true;
                    inter.inside_last_frame = true;
                    fired.push(inter.clone());
                } else if outside_hysteresis {
                    inter.inside_last_frame = false;
                }
            } else if inter.repeatable {
                if inside {
                    if !inter.inside_last_frame {
                        inter.inside_last_frame = true;
                        inter.triggered = true;
                        fired.push(inter.clone());
                    }
                } else if outside_hysteresis {
                    inter.inside_last_frame = false;
                    inter.triggered = false;
                }
            } else if inside {
                if !inter.inside_last_frame {
                    inter.inside_last_frame = true;
                    inter.triggered = true;
                    fired.push(inter.clone());
                }
            } else if outside_hysteresis {
                inter.inside_last_frame = false;
            }
        }
        fired
    }

    /// Switches a named NPC between `FollowPlayer` and `LookAtPlayer` (helper for `LogicEffect::NpcFollow`).
    pub fn set_npc_follow(&mut self, actor_name: &str, follow_player: bool, speed: f32) {
        if let Some(agent) = self
            .agents
            .iter_mut()
            .find(|a| a.actor_name.eq_ignore_ascii_case(actor_name))
        {
            agent.behavior = if follow_player {
                NpcBehaviorKind::FollowPlayer {
                    min_dist: default_follow_min_dist(),
                    speed: speed.max(0.5),
                }
            } else {
                NpcBehaviorKind::LookAtPlayer
            };
        }
    }

    /// Resets `triggered = false` and edge-detection state on all interactions (useful when restarting play mode).
    pub fn reset_triggers(&mut self) {
        for inter in &mut self.interactions {
            inter.triggered = false;
            inter.inside_last_frame = false;
        }
    }

    /// Serializes to `serde_json::Value` for `Sequence.extensions["npc_world"]`.
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Deserializes from `Sequence.extensions["npc_world"]`.
    pub fn from_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeatable_zone_trigger_edge_fires_and_rearms_with_hysteresis() {
        let mut world = NpcWorldState {
            agents: Vec::new(),
            interactions: vec![
                WorldInteraction {
                    id: "repeatable_noir_gate".into(),
                    label: "Noir Mood Gate".into(),
                    kind: InteractionKind::ZoneTrigger,
                    position: Vec3::new(0.0, 64.0, 0.0),
                    radius: 2.0,
                    event_name: "noir_gate".into(),
                    one_shot: false,
                    repeatable: true,
                    invisible_in_play: true,
                    actions: vec![
                        TriggerAction::TransitionPostFx {
                            preset: "noir".into(),
                            duration_s: 1.5,
                        },
                        TriggerAction::TransitionTimeOfDay {
                            target_ticks: 18000,
                            duration_s: 3.5,
                        },
                    ],
                    ..WorldInteraction::default()
                },
                WorldInteraction {
                    id: "oneshot_cutscene".into(),
                    label: "Cave Reveal".into(),
                    kind: InteractionKind::ZoneTrigger,
                    position: Vec3::new(0.0, 64.0, 0.0),
                    radius: 2.0,
                    event_name: "cave_reveal".into(),
                    one_shot: true,
                    repeatable: false,
                    actions: vec![TriggerAction::PlayCutscene {
                        sequence_name: "Cave_Intro".into(),
                        lock_camera: true,
                        duration_s: 4.0,
                    }],
                    ..WorldInteraction::default()
                },
            ],
        };

        // 1. Entering fires both triggers once
        let first = world.poll_zone_triggers(Vec3::new(0.5, 64.0, 0.0));
        assert_eq!(first.len(), 2);
        assert!(world.interactions[0].inside_last_frame);
        assert!(world.interactions[1].triggered);

        // 2. Staying inside must NOT spam either trigger
        assert!(world.poll_zone_triggers(Vec3::new(0.6, 64.0, 0.0)).is_empty());
        assert!(world.poll_zone_triggers(Vec3::new(1.5, 64.0, 0.0)).is_empty());

        // 3. Stepping slightly outside radius (within hysteresis radius + 1.5 = 3.5) does NOT re-arm
        assert!(world.poll_zone_triggers(Vec3::new(3.0, 64.0, 0.0)).is_empty());
        assert!(world.interactions[0].inside_last_frame);
        assert!(world.poll_zone_triggers(Vec3::new(1.0, 64.0, 0.0)).is_empty());

        // 4. Exiting beyond radius + 1.5 (> 3.5) re-arms ONLY the repeatable trigger
        assert!(world.poll_zone_triggers(Vec3::new(4.0, 64.0, 0.0)).is_empty());
        assert!(!world.interactions[0].inside_last_frame);
        assert!(!world.interactions[0].triggered);
        assert!(world.interactions[1].triggered);

        // 5. Re-entering fires ONLY the repeatable trigger again
        let second = world.poll_zone_triggers(Vec3::new(0.2, 64.0, 0.0));
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].id, "repeatable_noir_gate");
        assert!(world.poll_zone_triggers(Vec3::new(0.2, 64.0, 0.0)).is_empty());

        // 6. reset_triggers re-arms both
        world.reset_triggers();
        let after_reset = world.poll_zone_triggers(Vec3::new(0.2, 64.0, 0.0));
        assert_eq!(after_reset.len(), 2);
    }

    #[test]
    fn trigger_actions_serde_roundtrip_and_legacy_backwards_compat() {
        let all_actions = vec![
            TriggerAction::RunMcCommand {
                command: "/time set night".into(),
            },
            TriggerAction::RunRhai {
                snippet: "log(\"entered\");".into(),
            },
            TriggerAction::StartDialogueTree {
                passage_title: "Ridge Arrival".into(),
            },
            TriggerAction::PlayCutscene {
                sequence_name: "Intro_Locked".into(),
                lock_camera: true,
                duration_s: 4.5,
            },
            TriggerAction::TransitionPostFx {
                preset: "noir".into(),
                duration_s: 1.8,
            },
            TriggerAction::TransitionTimeOfDay {
                target_ticks: 18000,
                duration_s: 3.5,
            },
            TriggerAction::ShowOverlayText {
                text: "Midnight approaches".into(),
                duration_s: 2.5,
            },
            TriggerAction::TriggerPhysicsImpulse {
                radius: 8.0,
                strength: 18.0,
            },
            TriggerAction::PasteSchematic {
                schematic_name: "Stone Archway".into(),
                offset: [0, 0, -4],
                rotation: 1,
                flip_x: false,
                flip_z: true,
                skip_air: true,
            },
            TriggerAction::PlayAnimation {
                sequence_name: "Hero_Wave".into(),
                actor: "Steve".into(),
                blend_in: 0.2,
                looping: true,
            },
            TriggerAction::TriggerMovesetAction {
                actor: "Steve".into(),
                action: "heavy_slash".into(),
            },
        ];

        for act in &all_actions {
            assert!(!act.label().is_empty());
        }

        let interaction = WorldInteraction {
            id: "full_zone".into(),
            label: "Full Action Zone".into(),
            kind: InteractionKind::ZoneTrigger,
            position: Vec3::new(4.0, 64.0, -3.0),
            radius: 3.0,
            event_name: "full_zone".into(),
            one_shot: false,
            repeatable: true,
            invisible_in_play: true,
            actions: all_actions,
            ..WorldInteraction::default()
        };
        assert!(interaction.has_actions());

        let state = NpcWorldState {
            agents: Vec::new(),
            interactions: vec![interaction],
        };
        let val = state.to_value();
        let back = NpcWorldState::from_value(&val).expect("roundtrip NpcWorldState");
        assert_eq!(back, state);

        // Legacy JSON missing new fields deserializes cleanly with expected defaults
        let legacy = serde_json::json!({
            "agents": [],
            "interactions": [{
                "id": "legacy_zone",
                "label": "Old Zone",
                "kind": { "type": "ZoneTrigger" },
                "position": [0.0, 64.0, 0.0],
                "radius": 2.5,
                "event_name": "old",
                "one_shot": true,
                "triggered": false
            }]
        });
        let loaded = NpcWorldState::from_value(&legacy).expect("legacy json loads");
        let z = &loaded.interactions[0];
        assert!(z.invisible_in_play);
        assert!(!z.repeatable);
        assert!(!z.inside_last_frame);
        assert!(z.box_size.is_none());
        assert!(z.actions.is_empty());

        // Legacy PasteSchematic JSON without transform/skip_air fields deserializes with defaults
        let legacy_paste: TriggerAction = serde_json::from_value(serde_json::json!({
            "type": "PasteSchematic",
            "schematic_name": "Stone Archway",
            "offset": [1, 0, -2]
        }))
        .expect("legacy PasteSchematic deserializes");
        assert_eq!(
            legacy_paste,
            TriggerAction::PasteSchematic {
                schematic_name: "Stone Archway".into(),
                offset: [1, 0, -2],
                rotation: 0,
                flip_x: false,
                flip_z: false,
                skip_air: true,
            }
        );
    }

    #[test]
    fn box_volume_contains_point_and_triggers_cleanly() {
        let mut world = NpcWorldState {
            agents: Vec::new(),
            interactions: vec![WorldInteraction {
                id: "bridge_box".into(),
                label: "Bridge Trigger Box".into(),
                kind: InteractionKind::ZoneTrigger,
                position: Vec3::new(10.0, 65.0, 0.0),
                radius: 1.0,
                box_size: Some(Vec3::new(6.0, 4.0, 2.0)),
                repeatable: true,
                ..WorldInteraction::default()
            }],
        };

        // Inside box along X (+2.5 <= 3.0), outside sphere radius (1.0)
        assert!(world.interactions[0].contains_point(Vec3::new(12.5, 65.0, 0.5)));
        // Outside box along Z (1.2 > 1.0)
        assert!(!world.interactions[0].contains_point(Vec3::new(10.0, 65.0, 1.2)));

        let fired = world.poll_zone_triggers(Vec3::new(12.5, 65.0, 0.5));
        assert_eq!(fired.len(), 1);
        // Staying inside doesn't spam
        assert!(world.poll_zone_triggers(Vec3::new(10.0, 65.0, 0.0)).is_empty());
        // Exiting beyond box half-extent + 1.5 (Z > 2.5) re-arms
        assert!(world.poll_zone_triggers(Vec3::new(10.0, 65.0, 3.0)).is_empty());
        assert!(!world.interactions[0].inside_last_frame);
        // Re-entering fires again
        assert_eq!(world.poll_zone_triggers(Vec3::new(7.5, 66.5, -0.5)).len(), 1);
    }

    #[test]
    fn play_animation_legacy_compat_and_trigger_moveset_action_roundtrip() {
        // Legacy PlayAnimation JSON with only sequence_name deserializes cleanly with defaults
        let legacy_play: TriggerAction = serde_json::from_value(serde_json::json!({
            "type": "PlayAnimation",
            "sequence_name": "Hero_Wave"
        }))
        .expect("legacy PlayAnimation deserializes");
        assert_eq!(
            legacy_play,
            TriggerAction::PlayAnimation {
                sequence_name: "Hero_Wave".into(),
                actor: String::new(),
                blend_in: 0.15,
                looping: false,
            }
        );

        // Clip alias is also accepted seamlessly
        let clip_alias: TriggerAction = serde_json::from_value(serde_json::json!({
            "type": "PlayAnimation",
            "actor": "Steve",
            "clip": "slash_01",
            "blend_in": 0.25,
            "looping": true
        }))
        .expect("PlayAnimation with clip alias deserializes");
        assert_eq!(
            clip_alias,
            TriggerAction::PlayAnimation {
                sequence_name: "slash_01".into(),
                actor: "Steve".into(),
                blend_in: 0.25,
                looping: true,
            }
        );

        // TriggerMovesetAction label, roundtrip, and minimal default payload
        let moveset_act = TriggerAction::TriggerMovesetAction {
            actor: "player".into(),
            action: "parry_counter".into(),
        };
        assert_eq!(moveset_act.label(), "Trigger Moveset Action");
        let serialized = serde_json::to_value(&moveset_act).expect("serialize TriggerMovesetAction");
        let back: TriggerAction =
            serde_json::from_value(serialized).expect("deserialize TriggerMovesetAction");
        assert_eq!(back, moveset_act);

        let minimal_moveset: TriggerAction = serde_json::from_value(serde_json::json!({
            "type": "TriggerMovesetAction"
        }))
        .expect("minimal TriggerMovesetAction deserializes");
        assert_eq!(
            minimal_moveset,
            TriggerAction::TriggerMovesetAction {
                actor: String::new(),
                action: String::new(),
            }
        );
    }
}
