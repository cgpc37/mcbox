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

/// Interactive point, pickup, NPC talk handle, or spatial trigger volume.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldInteraction {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub kind: InteractionKind,
    #[serde(default)]
    pub position: Vec3,
    #[serde(default = "default_interact_radius")]
    pub radius: f32,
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
}

impl Default for WorldInteraction {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            kind: InteractionKind::default(),
            position: Vec3::ZERO,
            radius: default_interact_radius(),
            event_name: String::new(),
            one_shot: false,
            triggered: false,
            mc_command: String::new(),
            rhai_snippet: String::new(),
            color_rgb: default_interaction_color_rgb(),
        }
    }
}

impl WorldInteraction {
    /// Returns true if `player_pos` lies inside this interaction's spherical radius and it can still trigger.
    pub fn is_in_range(&self, player_pos: Vec3) -> bool {
        if self.one_shot && self.triggered {
            return false;
        }
        self.position.distance(player_pos) <= self.radius.max(0.25)
    }

    /// Returns `true` when this interaction defines a non-empty Minecraft command to execute.
    pub fn has_mc_command(&self) -> bool {
        !self.mc_command.trim().is_empty()
    }

    /// Returns `true` when this interaction defines a non-empty inline Rhai snippet to execute.
    pub fn has_rhai_snippet(&self) -> bool {
        !self.rhai_snippet.trim().is_empty()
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
    /// and returns every trigger entered by `player_pos`, marking `one_shot` triggers as consumed.
    pub fn poll_zone_triggers(&mut self, player_pos: Vec3) -> Vec<WorldInteraction> {
        let mut fired = Vec::new();
        for inter in &mut self.interactions {
            if inter.kind.is_auto_trigger() && inter.is_in_range(player_pos) {
                if inter.one_shot {
                    inter.triggered = true;
                }
                fired.push(inter.clone());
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

    /// Resets `triggered = false` on all interactions (useful when restarting play mode).
    pub fn reset_triggers(&mut self) {
        for inter in &mut self.interactions {
            inter.triggered = false;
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
