//! Deterministic finite-state-machine AI for RPG enemies and interactive NPCs.

use serde::{Deserialize, Serialize};

/// Discrete AI behavior state for an [`FsmAgent`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FsmState {
    #[default]
    Idle,
    Patrol,
    Chase,
    Attack,
    Flee,
    Interact,
    Dead,
    Custom(String),
}

/// Creator-authored AI parameters attached to a [`crate::rpg::prefab::PrefabDef`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsmConfig {
    pub aggro_radius: f32,
    pub leash_radius: f32,
    pub attack_range: f32,
    pub attack_cooldown_s: f32,
    pub attack_damage: f32,
    pub flee_below_hp_frac: f32,
    pub move_speed: f32,
    pub patrol: Vec<[f32; 3]>,
}

impl Default for FsmConfig {
    fn default() -> Self {
        Self {
            aggro_radius: 10.0,
            leash_radius: 20.0,
            attack_range: 2.2,
            attack_cooldown_s: 1.2,
            attack_damage: 6.0,
            flee_below_hp_frac: 0.2,
            move_speed: 3.5,
            patrol: Vec::new(),
        }
    }
}

/// World perception snapshot fed into [`FsmAgent::tick`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsmPerception {
    pub player_pos: [f32; 3],
    pub self_hp_frac: f32,
    pub player_alive: bool,
}

/// Actions and transitions emitted by [`FsmAgent::tick`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum FsmOutput {
    MoveTo([f32; 3]),
    AttackPlayer { damage: f32 },
    StateChanged { from: FsmState, to: FsmState },
    Died,
}

/// Live FSM runtime state for a single spawned NPC/enemy instance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FsmAgent {
    pub state: FsmState,
    pub pos: [f32; 3],
    pub home_pos: [f32; 3],
    pub target: Option<[f32; 3]>,
    pub cooldown: f32,
    pub waypoint: usize,
}

impl FsmAgent {
    pub fn new(pos: [f32; 3]) -> Self {
        Self {
            state: FsmState::Idle,
            pos,
            home_pos: pos,
            target: None,
            cooldown: 0.0,
            waypoint: 0,
        }
    }

    /// Evaluates state transitions and movement/attack behavior over `dt` seconds.
    pub fn tick(
        &mut self,
        cfg: &FsmConfig,
        perception: &FsmPerception,
        dt: f32,
    ) -> Vec<FsmOutput> {
        let mut out = Vec::new();
        if self.state == FsmState::Dead {
            return out;
        }

        if perception.self_hp_frac <= 0.0 {
            let from = std::mem::replace(&mut self.state, FsmState::Dead);
            self.target = None;
            out.push(FsmOutput::StateChanged {
                from,
                to: FsmState::Dead,
            });
            out.push(FsmOutput::Died);
            return out;
        }

        let dt = dt.max(0.0);
        self.cooldown = (self.cooldown - dt).max(0.0);

        let dist_player = dist3(self.pos, perception.player_pos);
        let dist_home = dist3(self.pos, self.home_pos);
        let return_state = if cfg.patrol.is_empty() {
            FsmState::Idle
        } else {
            FsmState::Patrol
        };
        let flee_range = cfg.leash_radius.max(cfg.aggro_radius).max(4.0);
        let should_flee = cfg.flee_below_hp_frac > 0.0
            && perception.self_hp_frac < cfg.flee_below_hp_frac
            && perception.player_alive
            && dist_player <= flee_range;

        let next_state = if should_flee {
            FsmState::Flee
        } else {
            match &self.state {
                FsmState::Idle => {
                    if perception.player_alive
                        && cfg.aggro_radius > 0.0
                        && dist_player <= cfg.aggro_radius
                    {
                        if dist_player <= cfg.attack_range {
                            FsmState::Attack
                        } else {
                            FsmState::Chase
                        }
                    } else if !cfg.patrol.is_empty() {
                        FsmState::Patrol
                    } else {
                        FsmState::Idle
                    }
                }
                FsmState::Patrol => {
                    let within_leash = cfg.leash_radius <= 0.0 || dist_home <= cfg.leash_radius;
                    if perception.player_alive
                        && cfg.aggro_radius > 0.0
                        && dist_player <= cfg.aggro_radius
                        && within_leash
                    {
                        if dist_player <= cfg.attack_range {
                            FsmState::Attack
                        } else {
                            FsmState::Chase
                        }
                    } else if cfg.patrol.is_empty() {
                        FsmState::Idle
                    } else {
                        FsmState::Patrol
                    }
                }
                FsmState::Chase => {
                    let leashed = cfg.leash_radius > 0.0
                        && (dist_home > cfg.leash_radius || dist_player > cfg.leash_radius);
                    if !perception.player_alive || leashed {
                        return_state
                    } else if dist_player <= cfg.attack_range {
                        FsmState::Attack
                    } else {
                        FsmState::Chase
                    }
                }
                FsmState::Attack => {
                    let leashed = cfg.leash_radius > 0.0
                        && (dist_home > cfg.leash_radius || dist_player > cfg.leash_radius);
                    if !perception.player_alive || leashed {
                        return_state
                    } else if dist_player > cfg.attack_range * 1.1 {
                        FsmState::Chase
                    } else {
                        FsmState::Attack
                    }
                }
                FsmState::Flee => {
                    if !perception.player_alive
                        || perception.self_hp_frac >= cfg.flee_below_hp_frac
                        || dist_player > flee_range
                    {
                        return_state
                    } else {
                        FsmState::Flee
                    }
                }
                FsmState::Interact | FsmState::Dead | FsmState::Custom(_) => self.state.clone(),
            }
        };

        if next_state != self.state {
            let from = std::mem::replace(&mut self.state, next_state.clone());
            out.push(FsmOutput::StateChanged {
                from,
                to: next_state,
            });
        }

        let step = cfg.move_speed.max(0.0) * dt;
        match &self.state {
            FsmState::Idle | FsmState::Interact | FsmState::Dead | FsmState::Custom(_) => {
                self.target = None;
            }
            FsmState::Patrol => {
                if !cfg.patrol.is_empty() {
                    let idx = self.waypoint % cfg.patrol.len();
                    let wp = cfg.patrol[idx];
                    self.target = Some(wp);
                    if step > 0.0 {
                        let moved = move_toward(self.pos, wp, step);
                        if dist3(moved, self.pos) > 1e-5 {
                            self.pos = moved;
                            out.push(FsmOutput::MoveTo(self.pos));
                        }
                    }
                    if dist3(self.pos, wp) <= 0.15 {
                        self.waypoint = (idx + 1) % cfg.patrol.len();
                    }
                }
            }
            FsmState::Chase => {
                self.target = Some(perception.player_pos);
                let stop_dist = (cfg.attack_range * 0.85).max(0.1);
                if step > 0.0 && dist_player > stop_dist {
                    let max_move = (dist_player - stop_dist).min(step);
                    let moved = move_toward(self.pos, perception.player_pos, max_move);
                    if dist3(moved, self.pos) > 1e-5 {
                        self.pos = moved;
                        out.push(FsmOutput::MoveTo(self.pos));
                    }
                }
            }
            FsmState::Attack => {
                self.target = Some(perception.player_pos);
                if self.cooldown <= 0.0 {
                    out.push(FsmOutput::AttackPlayer {
                        damage: cfg.attack_damage,
                    });
                    self.cooldown = cfg.attack_cooldown_s.max(0.05);
                }
            }
            FsmState::Flee => {
                if step > 0.0 {
                    let dx = self.pos[0] - perception.player_pos[0];
                    let dz = self.pos[2] - perception.player_pos[2];
                    let len = (dx * dx + dz * dz).sqrt();
                    let (nx, nz) = if len > 1e-4 {
                        (dx / len, dz / len)
                    } else {
                        (1.0, 0.0)
                    };
                    self.pos[0] += nx * step;
                    self.pos[2] += nz * step;
                    self.target = Some(self.pos);
                    out.push(FsmOutput::MoveTo(self.pos));
                }
            }
        }

        out
    }
}

#[inline]
fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[inline]
fn move_toward(from: [f32; 3], to: [f32; 3], max_step: f32) -> [f32; 3] {
    let d = dist3(from, to);
    if d <= max_step || d <= 1e-6 {
        to
    } else {
        let t = max_step / d;
        [
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
            from[2] + (to[2] - from[2]) * t,
        ]
    }
}
