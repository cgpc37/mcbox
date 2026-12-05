//! Deterministic voxel AABB [`PlayerController`] and Amanatides-Woo 3D DDA [`voxel_raycast`].
//!
//! Decoupled from Horizon/wgpu through [`VoxelQuery`].

use crate::behavior::GameEvent;
use crate::rules::GameRules;
use glam::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Fluid occupancy of a voxel cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Fluid {
    #[default]
    None,
    Water,
    Lava,
}

/// Renderer-agnostic voxel world collision & fluid query interface.
pub trait VoxelQuery {
    /// Returns true if the unit voxel `[cell, cell + 1]` blocks player AABB movement.
    fn solid(&self, cell: IVec3) -> bool;
    /// Returns the fluid present inside `cell` (default [`Fluid::None`]).
    fn fluid(&self, cell: IVec3) -> Fluid;
    /// Optional vertical height `(0.0..=1.0]` of a solid block (e.g. `0.5` for slabs/steps).
    /// Defaults to `1.0` when `solid(cell)` is true and `0.0` otherwise.
    fn block_height(&self, cell: IVec3) -> f32 {
        if self.solid(cell) { 1.0 } else { 0.0 }
    }
}

/// Per-frame player control inputs passed into [`PlayerController::step`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ControllerInput {
    /// Local movement intent: `x` = strafe (`-1` left, `+1` right), `y` = forward (`-1` back, `+1` forward).
    pub move_dir: Vec2,
    /// Facing yaw in **radians** (`0.0` faces `+Z`, `+PI/2` faces `+X`, matching `studio-editor`).
    pub yaw: f32,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
    pub fly_toggle: bool,
}

/// Minecraft-scale humanoid AABB physics controller (`0.6 × 1.8` hitbox, `1.62` eye height).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerController {
    /// World-space position of the bottom-center of the player's feet.
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub flying: bool,
    pub in_fluid: Fluid,
    pub head_in_fluid: Fluid,
    pub fall_distance: f32,
    pub sneaking: bool,
    pub sprinting: bool,
    /// Maximum vertical step-up clearance when encountering a low obstruction (default `0.6`).
    pub step_height: f32,
    #[serde(skip)]
    prev_fly_toggle: bool,
}

impl Default for PlayerController {
    fn default() -> Self {
        Self::new(Vec3::ZERO)
    }
}

impl PlayerController {
    pub const WIDTH: f32 = 0.6;
    pub const HALF_WIDTH: f32 = 0.3;
    pub const HEIGHT: f32 = 1.8;
    pub const EYE_HEIGHT: f32 = 1.62;
    pub const SNEAK_EYE_HEIGHT: f32 = 1.27;
    pub const DEFAULT_STEP_HEIGHT: f32 = 0.6;

    const MAX_SUBSTEP: f32 = 1.0 / 60.0;
    const MAX_TOTAL_DT: f32 = 0.5;
    const SKIN: f32 = 1e-4;

    pub fn new(spawn_feet: Vec3) -> Self {
        Self {
            position: spawn_feet,
            velocity: Vec3::ZERO,
            on_ground: false,
            flying: false,
            in_fluid: Fluid::None,
            head_in_fluid: Fluid::None,
            fall_distance: 0.0,
            sneaking: false,
            sprinting: false,
            step_height: Self::DEFAULT_STEP_HEIGHT,
            prev_fly_toggle: false,
        }
    }

    /// World-space camera eye position (lowers slightly while sneaking).
    pub fn eye_position(&self) -> Vec3 {
        let eye_y = if self.sneaking {
            Self::SNEAK_EYE_HEIGHT
        } else {
            Self::EYE_HEIGHT
        };
        self.position + Vec3::new(0.0, eye_y, 0.0)
    }

    /// Axis-aligned bounding box `(min, max)` of the player collider.
    pub fn aabb(&self) -> (Vec3, Vec3) {
        aabb_at(self.position)
    }

    /// Advances player physics deterministically by `dt` seconds with automatic substepping.
    ///
    /// Emits [`GameEvent::FallDamage`] on hard landings when `rules.fall_damage` is enabled.
    pub fn step(
        &mut self,
        input: &ControllerInput,
        rules: &GameRules,
        world: &dyn VoxelQuery,
        dt: f32,
    ) -> Vec<GameEvent> {
        let mut events = Vec::new();

        // Edge-triggered flight toggle
        if !rules.fly_allowed {
            self.flying = false;
        } else if input.fly_toggle && !self.prev_fly_toggle {
            self.flying = !self.flying;
            if self.flying {
                self.velocity.y = 0.0;
                self.fall_distance = 0.0;
            }
        }
        self.prev_fly_toggle = input.fly_toggle;

        let total_dt = dt.clamp(0.0, Self::MAX_TOTAL_DT);
        if total_dt <= 0.0 {
            return events;
        }

        let steps = ((total_dt / Self::MAX_SUBSTEP).ceil() as usize).max(1);
        let sub_dt = total_dt / steps as f32;
        for _ in 0..steps {
            self.substep(input, rules, world, sub_dt, &mut events);
        }
        events
    }

    fn substep(
        &mut self,
        input: &ControllerInput,
        rules: &GameRules,
        world: &dyn VoxelQuery,
        dt: f32,
        events: &mut Vec<GameEvent>,
    ) {
        self.in_fluid = sample_body_fluid(self.position, world);
        self.head_in_fluid = world.fluid(self.eye_position().floor().as_ivec3());
        self.sneaking = input.sneak && !self.flying;

        // Forward matches Minecraft / studio-editor yaw (+Z at yaw=0, +X at yaw=+PI/2)
        let forward = Vec3::new(input.yaw.sin(), 0.0, input.yaw.cos());
        let right = Vec3::new(-input.yaw.cos(), 0.0, input.yaw.sin());
        let mut wish = forward * input.move_dir.y + right * input.move_dir.x;
        let wish_len = wish.length();
        if wish_len > 1.0 {
            wish /= wish_len;
        }

        self.sprinting =
            input.sprint && !self.sneaking && input.move_dir.y > 0.1 && self.in_fluid == Fluid::None;

        let g = rules.gravity.max(0.0);

        let vert_disp = if self.flying && rules.fly_allowed {
            let speed = rules.fly_speed * if input.sprint { 1.5 } else { 1.0 };
            let target_h = wish * speed;
            let blend = (dt * 14.0).min(1.0);
            self.velocity.x += (target_h.x - self.velocity.x) * blend;
            self.velocity.z += (target_h.z - self.velocity.z) * blend;

            let target_y = if input.jump && !input.sneak {
                speed * 0.7
            } else if input.sneak && !input.jump {
                -speed * 0.7
            } else {
                0.0
            };
            self.velocity.y += (target_y - self.velocity.y) * blend;
            self.fall_distance = 0.0;
            self.velocity.y * dt
        } else if self.in_fluid != Fluid::None {
            // Swimming / lava buoyancy & strong hydrodynamic drag
            let (speed_mult, drag, grav_mult, swim_up) = match self.in_fluid {
                Fluid::Water => (0.52, 6.5, 0.22, 3.4),
                Fluid::Lava => (0.28, 10.0, 0.14, 1.9),
                Fluid::None => unreachable!(),
            };
            let target_h = wish * (rules.walk_speed * speed_mult);
            let accel = (dt * drag).min(1.0);
            self.velocity.x += (target_h.x - self.velocity.x) * accel;
            self.velocity.z += (target_h.z - self.velocity.z) * accel;

            if input.jump {
                self.velocity.y += (swim_up - self.velocity.y) * (dt * 8.0).min(1.0);
            } else if input.sneak {
                self.velocity.y += (-swim_up * 0.85 - self.velocity.y) * (dt * 8.0).min(1.0);
            } else {
                self.velocity.y -= g * grav_mult * dt;
                self.velocity.y *= (-drag * 0.5 * dt).exp();
            }
            if self.in_fluid == Fluid::Water {
                self.fall_distance = 0.0;
            }
            self.velocity.y * dt
        } else {
            // Standard ground / air movement
            let move_speed = if self.sneaking {
                rules.sneak_speed
            } else if self.sprinting {
                rules.sprint_speed
            } else {
                rules.walk_speed
            };
            let target_h = wish * move_speed;
            let accel = if self.on_ground { 24.0 } else { 8.0 };
            let blend = (dt * accel).min(1.0);
            self.velocity.x += (target_h.x - self.velocity.x) * blend;
            self.velocity.z += (target_h.z - self.velocity.z) * blend;

            if input.jump && self.on_ground && rules.jump_height > 0.0 {
                // Exact impulse so apex matches `rules.jump_height` under trapezoid integration.
                self.velocity.y = (2.0 * g * rules.jump_height).sqrt();
                self.on_ground = false;
                self.fall_distance = 0.0;
            }

            // Trapezoid vertical integration matches exact kinematics v^2 = 2gh
            let disp = self.velocity.y * dt - 0.5 * g * dt * dt;
            self.velocity.y -= g * dt;
            // Terminal velocity clamp (~78 blocks/s in vanilla MC)
            self.velocity.y = self.velocity.y.max(-78.0);
            disp
        };

        let prev_y = self.position.y;
        let was_on_ground = self.on_ground;

        // 1. Horizontal swept collision (X then Z) with optional step-up when obstructed on ground
        let desired_dx = self.velocity.x * dt;
        let desired_dz = self.velocity.z * dt;
        let orig_pos = self.position;

        let (dx, hit_x) = sweep_x(self.position, desired_dx, world);
        self.position.x += dx;
        let (dz, hit_z) = sweep_z(self.position, desired_dz, world);
        self.position.z += dz;

        let mut stepped_up = false;
        if (hit_x || hit_z) && was_on_ground && !self.flying && self.step_height > 1e-3 {
            let flat_dist_sq = dx * dx + dz * dz;
            if let Some(step_pos) =
                try_step_up(orig_pos, desired_dx, desired_dz, self.step_height, world)
            {
                let step_dx = step_pos.x - orig_pos.x;
                let step_dz = step_pos.z - orig_pos.z;
                let step_dist_sq = step_dx * step_dx + step_dz * step_dz;
                if step_dist_sq > flat_dist_sq + 1e-5 {
                    self.position = step_pos;
                    stepped_up = true;
                }
            }
        }

        if !stepped_up {
            if hit_x {
                self.velocity.x = 0.0;
            }
            if hit_z {
                self.velocity.z = 0.0;
            }
        }

        // 2. Vertical swept collision (ceiling bonk & ground landing)
        let (dy, hit_y) = sweep_y(self.position, vert_disp, world);
        self.position.y += dy;

        if hit_y {
            if vert_disp < 0.0 {
                self.on_ground = true;
                if self.flying && rules.fly_allowed && input.sneak {
                    // Touching ground while descending in flight exits flight (vanilla feel)
                    self.flying = false;
                }
            } else {
                // Ceiling bonk
                self.on_ground = false;
            }
            self.velocity.y = 0.0;
        } else {
            self.on_ground = false;
        }

        // 3. Fall-distance tracking & FallDamage emission on landing
        if !was_on_ground && self.on_ground {
            if !self.flying && self.in_fluid != Fluid::Water {
                let extra_drop = (prev_y - self.position.y).max(0.0);
                self.fall_distance += extra_drop;
                if rules.fall_damage && self.fall_distance > rules.fall_damage_threshold {
                    let damage = (self.fall_distance - rules.fall_damage_threshold).max(0.5);
                    events.push(GameEvent::FallDamage {
                        distance: self.fall_distance,
                        damage,
                    });
                }
            }
            self.fall_distance = 0.0;
        } else if self.on_ground || self.flying || self.in_fluid == Fluid::Water {
            self.fall_distance = 0.0;
        } else if self.position.y < prev_y {
            self.fall_distance += prev_y - self.position.y;
        } else if self.velocity.y > 0.0 {
            self.fall_distance = 0.0;
        }
    }
}

fn aabb_at(feet: Vec3) -> (Vec3, Vec3) {
    (
        Vec3::new(
            feet.x - PlayerController::HALF_WIDTH,
            feet.y,
            feet.z - PlayerController::HALF_WIDTH,
        ),
        Vec3::new(
            feet.x + PlayerController::HALF_WIDTH,
            feet.y + PlayerController::HEIGHT,
            feet.z + PlayerController::HALF_WIDTH,
        ),
    )
}

fn sample_body_fluid(feet: Vec3, world: &dyn VoxelQuery) -> Fluid {
    let (min, max) = aabb_at(feet);
    let min_c = (min + Vec3::splat(0.05)).floor().as_ivec3();
    let max_c = (max - Vec3::splat(0.05)).floor().as_ivec3();
    let mut found = Fluid::None;
    for y in min_c.y..=max_c.y {
        for z in min_c.z..=max_c.z {
            for x in min_c.x..=max_c.x {
                match world.fluid(IVec3::new(x, y, z)) {
                    Fluid::Lava => return Fluid::Lava,
                    Fluid::Water => found = Fluid::Water,
                    Fluid::None => {}
                }
            }
        }
    }
    found
}

fn try_step_up(
    orig_pos: Vec3,
    desired_dx: f32,
    desired_dz: f32,
    step_height: f32,
    world: &dyn VoxelQuery,
) -> Option<Vec3> {
    let (up_dy, _) = sweep_y(orig_pos, step_height, world);
    if up_dy <= 1e-3 {
        return None;
    }
    let mut candidate = orig_pos;
    candidate.y += up_dy;

    let (sx, _) = sweep_x(candidate, desired_dx, world);
    candidate.x += sx;
    let (sz, _) = sweep_z(candidate, desired_dz, world);
    candidate.z += sz;

    // Settle back down onto the stepped surface
    let (down_dy, landed) = sweep_y(candidate, -up_dy, world);
    candidate.y += down_dy;
    if landed && candidate.y <= orig_pos.y + step_height + 1e-3 {
        Some(candidate)
    } else {
        None
    }
}

fn cell_overlaps_y(cell: IVec3, min_y: f32, max_y: f32, world: &dyn VoxelQuery) -> bool {
    let h = world.block_height(cell).clamp(0.0, 1.0);
    if h <= 0.0 {
        return false;
    }
    let cell_min_y = cell.y as f32;
    let cell_max_y = cell_min_y + h;
    min_y < cell_max_y && max_y > cell_min_y
}

fn sweep_x(pos: Vec3, delta: f32, world: &dyn VoxelQuery) -> (f32, bool) {
    if delta.abs() < 1e-7 {
        return (0.0, false);
    }
    let (min, max) = aabb_at(pos);
    let skin = PlayerController::SKIN;
    let y0 = (min.y + skin).floor() as i32;
    let y1 = (max.y - skin).floor() as i32;
    let z0 = (min.z + skin).floor() as i32;
    let z1 = (max.z - skin).floor() as i32;

    let mut allowed = delta;
    let mut hit = false;

    if delta > 0.0 {
        let x0 = (max.x - skin).floor() as i32;
        let x1 = (max.x + delta + skin).floor() as i32;
        for vx in x0..=x1 {
            let cell_min = vx as f32;
            if cell_min < max.x - skin {
                continue;
            }
            for vy in y0..=y1 {
                for vz in z0..=z1 {
                    if cell_overlaps_y(IVec3::new(vx, vy, vz), min.y + skin, max.y - skin, world) {
                        let gap = (cell_min - max.x).max(0.0);
                        if gap <= allowed {
                            allowed = gap;
                            hit = true;
                        }
                    }
                }
            }
        }
    } else {
        let x0 = (min.x + delta - skin).floor() as i32;
        let x1 = (min.x + skin).floor() as i32;
        for vx in x0..=x1 {
            let cell_max = (vx + 1) as f32;
            if cell_max > min.x + skin {
                continue;
            }
            for vy in y0..=y1 {
                for vz in z0..=z1 {
                    if cell_overlaps_y(IVec3::new(vx, vy, vz), min.y + skin, max.y - skin, world) {
                        let gap = (cell_max - min.x).min(0.0);
                        if gap >= allowed {
                            allowed = gap;
                            hit = true;
                        }
                    }
                }
            }
        }
    }

    (allowed, hit)
}

fn sweep_z(pos: Vec3, delta: f32, world: &dyn VoxelQuery) -> (f32, bool) {
    if delta.abs() < 1e-7 {
        return (0.0, false);
    }
    let (min, max) = aabb_at(pos);
    let skin = PlayerController::SKIN;
    let x0 = (min.x + skin).floor() as i32;
    let x1 = (max.x - skin).floor() as i32;
    let y0 = (min.y + skin).floor() as i32;
    let y1 = (max.y - skin).floor() as i32;

    let mut allowed = delta;
    let mut hit = false;

    if delta > 0.0 {
        let z0 = (max.z - skin).floor() as i32;
        let z1 = (max.z + delta + skin).floor() as i32;
        for vz in z0..=z1 {
            let cell_min = vz as f32;
            if cell_min < max.z - skin {
                continue;
            }
            for vy in y0..=y1 {
                for vx in x0..=x1 {
                    if cell_overlaps_y(IVec3::new(vx, vy, vz), min.y + skin, max.y - skin, world) {
                        let gap = (cell_min - max.z).max(0.0);
                        if gap <= allowed {
                            allowed = gap;
                            hit = true;
                        }
                    }
                }
            }
        }
    } else {
        let z0 = (min.z + delta - skin).floor() as i32;
        let z1 = (min.z + skin).floor() as i32;
        for vz in z0..=z1 {
            let cell_max = (vz + 1) as f32;
            if cell_max > min.z + skin {
                continue;
            }
            for vy in y0..=y1 {
                for vx in x0..=x1 {
                    if cell_overlaps_y(IVec3::new(vx, vy, vz), min.y + skin, max.y - skin, world) {
                        let gap = (cell_max - min.z).min(0.0);
                        if gap >= allowed {
                            allowed = gap;
                            hit = true;
                        }
                    }
                }
            }
        }
    }

    (allowed, hit)
}

fn sweep_y(pos: Vec3, delta: f32, world: &dyn VoxelQuery) -> (f32, bool) {
    if delta.abs() < 1e-7 {
        return (0.0, false);
    }
    let (min, max) = aabb_at(pos);
    let skin = PlayerController::SKIN;
    let x0 = (min.x + skin).floor() as i32;
    let x1 = (max.x - skin).floor() as i32;
    let z0 = (min.z + skin).floor() as i32;
    let z1 = (max.z - skin).floor() as i32;

    let mut allowed = delta;
    let mut hit = false;

    if delta > 0.0 {
        let y0 = (max.y - skin).floor() as i32;
        let y1 = (max.y + delta + skin).floor() as i32;
        for vy in y0..=y1 {
            let cell_min = vy as f32;
            if cell_min < max.y - skin {
                continue;
            }
            for vx in x0..=x1 {
                for vz in z0..=z1 {
                    if world.block_height(IVec3::new(vx, vy, vz)) > 0.0 {
                        let gap = (cell_min - max.y).max(0.0);
                        if gap <= allowed {
                            allowed = gap;
                            hit = true;
                        }
                    }
                }
            }
        }
    } else {
        let y0 = (min.y + delta - skin).floor() as i32;
        let y1 = (min.y + skin).floor() as i32;
        for vy in y0..=y1 {
            for vx in x0..=x1 {
                for vz in z0..=z1 {
                    let h = world.block_height(IVec3::new(vx, vy, vz)).clamp(0.0, 1.0);
                    if h <= 0.0 {
                        continue;
                    }
                    let cell_max = vy as f32 + h;
                    if cell_max > min.y + skin {
                        continue;
                    }
                    let gap = (cell_max - min.y).min(0.0);
                    if gap >= allowed {
                        allowed = gap;
                        hit = true;
                    }
                }
            }
        }
    }

    (allowed, hit)
}

/// Result of a reach-limited 3D DDA voxel raycast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaycastHit {
    /// Coordinates of the struck solid voxel cell.
    pub cell: IVec3,
    /// Outward integer unit normal of the struck block face (`±X`, `±Y`, `±Z`, or `ZERO` if started inside).
    pub normal: IVec3,
    /// Distance along the normalized ray from `origin` to the hit surface.
    pub distance: f32,
    /// World-space surface intersection point.
    pub point: Vec3,
}

impl RaycastHit {
    /// Adjacent cell where a newly placed block should go (`cell + normal`).
    pub fn place_cell(&self) -> IVec3 {
        self.cell + self.normal
    }
}

/// Reach-limited 3D DDA voxel raycast (Amanatides & Woo).
///
/// Returns the closest solid voxel along `origin + t * direction.normalize()` with `t <= max_distance`.
pub fn voxel_raycast(
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    world: &dyn VoxelQuery,
) -> Option<RaycastHit> {
    let len = direction.length();
    if len < 1e-7 || max_distance <= 0.0 {
        return None;
    }
    let dir = direction / len;

    let mut cell = origin.floor().as_ivec3();
    if world.solid(cell) {
        return Some(RaycastHit {
            cell,
            normal: IVec3::ZERO,
            distance: 0.0,
            point: origin,
        });
    }

    let step_x = if dir.x > 0.0 {
        1
    } else if dir.x < 0.0 {
        -1
    } else {
        0
    };
    let step_y = if dir.y > 0.0 {
        1
    } else if dir.y < 0.0 {
        -1
    } else {
        0
    };
    let step_z = if dir.z > 0.0 {
        1
    } else if dir.z < 0.0 {
        -1
    } else {
        0
    };

    let init_t = |orig: f32, d: f32, c: i32| -> (f32, f32) {
        if d > 0.0 {
            (((c + 1) as f32 - orig) / d, 1.0 / d)
        } else if d < 0.0 {
            ((c as f32 - orig) / d, -1.0 / d)
        } else {
            (f32::INFINITY, f32::INFINITY)
        }
    };

    let (mut t_max_x, t_delta_x) = init_t(origin.x, dir.x, cell.x);
    let (mut t_max_y, t_delta_y) = init_t(origin.y, dir.y, cell.y);
    let (mut t_max_z, t_delta_z) = init_t(origin.z, dir.z, cell.z);

    let max_iters = ((max_distance * 3.5).ceil() as usize).max(16);
    for _ in 0..max_iters {
        let (t, normal) = if t_max_x <= t_max_y && t_max_x <= t_max_z {
            let t = t_max_x;
            t_max_x += t_delta_x;
            cell.x += step_x;
            (t, IVec3::new(-step_x, 0, 0))
        } else if t_max_y <= t_max_z {
            let t = t_max_y;
            t_max_y += t_delta_y;
            cell.y += step_y;
            (t, IVec3::new(0, -step_y, 0))
        } else {
            let t = t_max_z;
            t_max_z += t_delta_z;
            cell.z += step_z;
            (t, IVec3::new(0, 0, -step_z))
        };

        if t > max_distance {
            return None;
        }
        if world.solid(cell) {
            return Some(RaycastHit {
                cell,
                normal,
                distance: t,
                point: origin + dir * t,
            });
        }
    }

    None
}
