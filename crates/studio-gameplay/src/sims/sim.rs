//! Deterministic life simulation core for **BlockSims — Suburban Life**:
//! free-panning decoupled isometric camera, dynamic camera-aware wall cutaway emission,
//! multi-floor doorway & oak staircase pathfinding, radial Pie Menu dispatch, 6-slot Action Queue,
//! 2 playable household Sims (`Steve` & `Alex`), 6 Needs, dynamic Emotions, Moodlets, privacy
//! mosaic, subtle non-selected Sim autonomy, world particles, and authentic Minecraft 26.3 sounds.

use egui::Pos2;
use glam::{IVec3, Quat, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::OnceLock;

use crate::controller_modes::{ModeCameraOverride, compute_isometric_arpg_camera};
use crate::ui_anim::UiReactiveAnimator;

use super::house::{
    build_sims_suburban_blueprint, compute_cutaway_delta, cutaway_quadrant_for_yaw,
    default_sims_objects, forward_from_yaw,
};
use super::types::{
    HouseBlockRole, HouseBlueprintCell, SIMS_FLOOR1_Y_OFFSET, SIMS_FLOOR2_Y_OFFSET,
    SimActionPhase, SimCharacter, SimEmotion, SimMoodlet, SimNeedKind, SimNeeds, SimPoseKind,
    SimQueuedAction, SimsActionKind, SimsConfig, SimsEngine, SimsFloorView, SimsInput, SimsObject,
    SimsPieMenu, SimsPieOption, SimsPropKind, SimsSoundEvent, SimsStepEvents, SimsTimeSpeed,
    SimsUiAction, SimsWallMode, SimsWorldParticle,
};

const DEFAULT_CAM_YAW_DEG: f32 = -135.0;
const DEFAULT_CAM_PITCH_DEG: f32 = 40.0;
const DEFAULT_CAM_DISTANCE: f32 = 24.5;
const CAM_FOV_DEG: f32 = 42.0;
const CAM_PAN_LIMIT: f32 = 22.0;
const MAX_ACTION_QUEUE: usize = 6;
const SIM_WALK_SPEED: f32 = 3.2;
const SIM_JOG_SPEED: f32 = 5.4;

// ── 0.5-Block Resolution 2D A* Furniture & Wall Collision Grid ───────────────
const NAV_GRID_MIN: f32 = -22.0;
const NAV_GRID_STEP: f32 = 0.5;
const NAV_GRID_SIZE: usize = 89; // Covers rel_x, rel_z in -22.0..=+22.0 at 0.5-block pitch!
const NAV_GRID_CELLS: usize = NAV_GRID_SIZE * NAV_GRID_SIZE;
const SIM_COLLISION_RADIUS: f32 = 0.24;

const BED_ENTER_DURATION_S: f32 = 0.95;
const BED_EXIT_DURATION_S: f32 = 1.05;
const SEAT_TRANSITION_DURATION_S: f32 = 0.55;
const SOCIAL_TURN_PERIOD_S: f32 = 2.2;

#[inline]
fn is_non_blocking_floor1_block(block_id: &str) -> bool {
    block_id.ends_with("_carpet")
        || matches!(
            block_id,
            "minecraft:poppy"
                | "minecraft:cornflower"
                | "minecraft:oxeye_daisy"
                | "minecraft:dandelion"
                | "minecraft:azalea"
                | "minecraft:flowering_azalea"
        )
}

#[inline]
fn grid_idx(gx: usize, gz: usize) -> usize {
    gz * NAV_GRID_SIZE + gx
}

#[inline]
fn rel_coord_of(g: usize) -> f32 {
    NAV_GRID_MIN + g as f32 * NAV_GRID_STEP
}

fn mark_rect_blocked(grid: &mut [bool], min_x: f32, max_x: f32, min_z: f32, max_z: f32) {
    let gx0 = ((min_x - NAV_GRID_MIN) / NAV_GRID_STEP)
        .ceil()
        .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
    let gx1 = ((max_x - NAV_GRID_MIN) / NAV_GRID_STEP)
        .floor()
        .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
    let gz0 = ((min_z - NAV_GRID_MIN) / NAV_GRID_STEP)
        .ceil()
        .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
    let gz1 = ((max_z - NAV_GRID_MIN) / NAV_GRID_STEP)
        .floor()
        .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;

    if gx0 > gx1 || gz0 > gz1 {
        return;
    }
    for gz in gz0..=gz1 {
        let row = gz * NAV_GRID_SIZE;
        for gx in gx0..=gx1 {
            grid[row + gx] = true;
        }
    }
}

fn mark_voxel_blocked(grid: &mut [bool], rx: i32, rz: i32, margin: f32) {
    let min_x = rx as f32 - margin;
    let max_x = (rx + 1) as f32 + margin;
    let min_z = rz as f32 - margin;
    let max_z = (rz + 1) as f32 + margin;
    mark_rect_blocked(grid, min_x, max_x, min_z, max_z);
}

/// Static Floor 1 architectural obstacles (`Permanent` & `Floor1Base` blocks at `ry = 1`:
/// porch railings, columns, lanterns, picket fences, trimmed hedges, birdbath, doghouse,
/// trees, kitchen corner counter, and the rising staircase interior footprint).
fn static_floor1_arch_obstacles() -> &'static Vec<bool> {
    static CACHE: OnceLock<Vec<bool>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut blocked = vec![false; NAV_GRID_CELLS];
        let full_bp = build_sims_suburban_blueprint(IVec3::ZERO);

        for cell in &full_bp {
            if cell.cell.y != 1 {
                continue;
            }
            if !matches!(
                cell.role,
                HouseBlockRole::Permanent | HouseBlockRole::Floor1Base
            ) {
                continue;
            }
            if is_non_blocking_floor1_block(&cell.block_id) {
                continue;
            }
            // Skip step 0 of the oak staircase; we stamp the exact staircase footprint below
            // so the stair entry tile `(0.5, 2.0)` stays cleanly walkable!
            if (0..=1).contains(&cell.cell.x) && (-3..=1).contains(&cell.cell.z) {
                continue;
            }
            mark_voxel_blocked(&mut blocked, cell.cell.x, cell.cell.z, SIM_COLLISION_RADIUS);
        }

        // Solid staircase footprint on Floor 1 (`rx in 0..=1, rz in -3..=1`) EXCEPT leaving
        // the stair entry tile at `(0.5, 2.0)` (and `(1.0, 2.0)`) cleanly walkable!
        mark_rect_blocked(
            &mut blocked,
            0.0 - SIM_COLLISION_RADIUS,
            2.0 + SIM_COLLISION_RADIUS,
            -3.0 - SIM_COLLISION_RADIUS,
            1.70 + SIM_COLLISION_RADIUS,
        );

        // Keep Sims out of the tiny enclosed doghouse interior (`rx in -15..=-13, rz in -4..=-2`)
        mark_rect_blocked(
            &mut blocked,
            -15.0 - SIM_COLLISION_RADIUS,
            -12.0 + SIM_COLLISION_RADIUS,
            -4.0 - SIM_COLLISION_RADIUS,
            -1.0 + SIM_COLLISION_RADIUS,
        );

        blocked
    })
}

/// True **0.5-block 2D A\* Navigation & Furniture Collision Grid** (`89 × 89` cells per floor)
/// dynamically built from `house_blueprint` walls/railings/stairwell + every non-wall-mounted
/// `SimsObject`'s oriented 2D rectangle (inflated by Sim radius `0.24` blocks).
#[derive(Clone, Debug)]
pub struct SimsNavGrid {
    pub origin: IVec3,
    floor1_blocked: Vec<bool>,
    floor2_blocked: Vec<bool>,
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct AStarNode {
    f_cost: i32,
    g_cost: i32,
    idx: usize,
}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_cost
            .cmp(&self.f_cost)
            .then_with(|| other.g_cost.cmp(&self.g_cost))
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl SimsNavGrid {
    /// Dynamically builds the 2-floor 0.5-block collision grid from `house_blueprint` + `objects`.
    pub fn build(origin: IVec3, house_blueprint: &[HouseBlueprintCell], objects: &[SimsObject]) -> Self {
        let mut f1_arch = static_floor1_arch_obstacles().clone();
        // Floor 2 starts fully blocked outside the second-floor interior slab `[-9, 10] × [-7, 6]`
        let mut f2_arch = vec![true; NAV_GRID_CELLS];
        for gz in 0..NAV_GRID_SIZE {
            let rz = rel_coord_of(gz);
            if !(-7.0..=6.0).contains(&rz) {
                continue;
            }
            for gx in 0..NAV_GRID_SIZE {
                let rx = rel_coord_of(gx);
                if (-9.0..=10.0).contains(&rx) {
                    f2_arch[grid_idx(gx, gz)] = false;
                }
            }
        }

        // Block Floor 2 stairwell cutout (`rx in 0..=1, rz in -3..=1`)
        mark_rect_blocked(
            &mut f2_arch,
            0.0 - SIM_COLLISION_RADIUS,
            2.0 + SIM_COLLISION_RADIUS,
            -3.0 - SIM_COLLISION_RADIUS,
            2.0 + SIM_COLLISION_RADIUS,
        );

        // Stamp walls & Floor 2 railings directly from `house_blueprint`
        for entry in house_blueprint {
            let rx = entry.cell.x - origin.x;
            let ry = entry.cell.y - origin.y;
            let rz = entry.cell.z - origin.z;
            match entry.role {
                HouseBlockRole::Floor1Wall {
                    height_above_floor: 1,
                    ..
                } => {
                    mark_voxel_blocked(&mut f1_arch, rx, rz, SIM_COLLISION_RADIUS);
                }
                HouseBlockRole::Floor2Wall {
                    height_above_floor: 1,
                    ..
                } => {
                    mark_voxel_blocked(&mut f2_arch, rx, rz, SIM_COLLISION_RADIUS);
                }
                HouseBlockRole::Floor2Base if ry == 6 && !entry.block_id.ends_with("_carpet") => {
                    // Upstairs stairwell safety railings (`oak_fence`)
                    mark_voxel_blocked(&mut f2_arch, rx, rz, SIM_COLLISION_RADIUS);
                }
                _ => {}
            }
        }

        let mut f1_blocked = f1_arch.clone();
        let mut f2_blocked = f2_arch.clone();

        // Stamp EVERY non-wall-mounted `SimsObject`'s oriented 2D rectangle (inflated by 0.24)
        for obj in objects {
            if obj.kind.is_wall_mounted() {
                continue;
            }
            let target_grid = if obj.floor >= 2 {
                &mut f2_blocked
            } else {
                &mut f1_blocked
            };
            Self::stamp_object_footprint(origin, target_grid, obj, SIM_COLLISION_RADIUS);
        }

        // Guarantee every object's explicit `approach_pos` cell stays walkable (as long as it is
        // not inside solid wall/stairwell architecture)
        for obj in objects {
            let (gx, gz) = Self::world_to_cell_static(origin, obj.approach_pos);
            let idx = grid_idx(gx, gz);
            if obj.floor >= 2 {
                if !f2_arch[idx] {
                    f2_blocked[idx] = false;
                }
            } else if !f1_arch[idx] {
                f1_blocked[idx] = false;
            }
        }

        // Guarantee stair anchor tiles on Floor 1 `(0.5, 2.0)` and Floor 2 `(0.5, -4.5)` stay clear
        let (s1x, s1z) = Self::world_to_cell_static(
            origin,
            Vec3::new(origin.x as f32 + 0.5, 0.0, origin.z as f32 + 2.0),
        );
        if !f1_arch[grid_idx(s1x, s1z)] {
            f1_blocked[grid_idx(s1x, s1z)] = false;
        }
        let (s2x, s2z) = Self::world_to_cell_static(
            origin,
            Vec3::new(origin.x as f32 + 0.5, 0.0, origin.z as f32 - 4.5),
        );
        if !f2_arch[grid_idx(s2x, s2z)] {
            f2_blocked[grid_idx(s2x, s2z)] = false;
        }

        Self {
            origin,
            floor1_blocked: f1_blocked,
            floor2_blocked: f2_blocked,
        }
    }

    fn stamp_object_footprint(origin: IVec3, grid: &mut [bool], obj: &SimsObject, inflate: f32) {
        let half = obj.kind.pick_half_extents();
        let ihx = half.x + inflate;
        let ihz = half.z + inflate;
        let yaw_r = obj.yaw_deg.to_radians();
        let cos_y = yaw_r.cos();
        let sin_y = yaw_r.sin();

        let cx = obj.pos.x - origin.x as f32;
        let cz = obj.pos.z - origin.z as f32;
        let bound_r = (ihx * ihx + ihz * ihz).sqrt();

        let gx0 = ((cx - bound_r - NAV_GRID_MIN) / NAV_GRID_STEP)
            .floor()
            .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
        let gx1 = ((cx + bound_r - NAV_GRID_MIN) / NAV_GRID_STEP)
            .ceil()
            .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
        let gz0 = ((cz - bound_r - NAV_GRID_MIN) / NAV_GRID_STEP)
            .floor()
            .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
        let gz1 = ((cz + bound_r - NAV_GRID_MIN) / NAV_GRID_STEP)
            .ceil()
            .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;

        for gz in gz0..=gz1 {
            let dz = rel_coord_of(gz) - cz;
            let row = gz * NAV_GRID_SIZE;
            for gx in gx0..=gx1 {
                let dx = rel_coord_of(gx) - cx;
                // Inverse rotation by +yaw into object-local XZ frame
                let lx = dx * cos_y + dz * sin_y;
                let lz = -dx * sin_y + dz * cos_y;
                if lx.abs() <= ihx && lz.abs() <= ihz {
                    grid[row + gx] = true;
                }
            }
        }
    }

    #[inline]
    fn world_to_cell_static(origin: IVec3, world: Vec3) -> (usize, usize) {
        let rx = world.x - origin.x as f32;
        let rz = world.z - origin.z as f32;
        let gx = ((rx - NAV_GRID_MIN) / NAV_GRID_STEP)
            .round()
            .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
        let gz = ((rz - NAV_GRID_MIN) / NAV_GRID_STEP)
            .round()
            .clamp(0.0, (NAV_GRID_SIZE - 1) as f32) as usize;
        (gx, gz)
    }

    #[inline]
    pub fn world_to_cell(&self, world: Vec3) -> (usize, usize) {
        Self::world_to_cell_static(self.origin, world)
    }

    #[inline]
    pub fn cell_to_world(&self, gx: usize, gz: usize, floor: u8) -> Vec3 {
        let y = if floor >= 2 {
            (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32
        } else {
            (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32
        };
        Vec3::new(
            self.origin.x as f32 + rel_coord_of(gx),
            y,
            self.origin.z as f32 + rel_coord_of(gz),
        )
    }

    #[inline]
    fn floor_grid(&self, floor: u8) -> &[bool] {
        if floor >= 2 {
            &self.floor2_blocked
        } else {
            &self.floor1_blocked
        }
    }

    #[inline]
    pub fn is_cell_walkable(&self, gx: usize, gz: usize, floor: u8) -> bool {
        if gx >= NAV_GRID_SIZE || gz >= NAV_GRID_SIZE {
            return false;
        }
        !self.floor_grid(floor)[grid_idx(gx, gz)]
    }

    #[inline]
    pub fn is_point_walkable(&self, world: Vec3, floor: u8) -> bool {
        let (gx, gz) = self.world_to_cell(world);
        self.is_cell_walkable(gx, gz, floor)
    }

    /// Snaps any world coordinate to the nearest walkable 0.5-block cell on `floor`.
    pub fn find_nearest_walkable(&self, world: Vec3, floor: u8) -> Vec3 {
        let y = if floor >= 2 {
            (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32
        } else {
            (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32
        };
        let clamped = Vec3::new(
            world
                .x
                .clamp(self.origin.x as f32 + NAV_GRID_MIN, self.origin.x as f32 - NAV_GRID_MIN),
            y,
            world
                .z
                .clamp(self.origin.z as f32 + NAV_GRID_MIN, self.origin.z as f32 - NAV_GRID_MIN),
        );
        let (cx, cz) = self.world_to_cell(clamped);
        if self.is_cell_walkable(cx, cz, floor) {
            return clamped;
        }

        let mut best: Option<(usize, usize, f32)> = None;
        for radius in 1..=20i32 {
            for dz in -radius..=radius {
                for dx in -radius..=radius {
                    if dx.abs() != radius && dz.abs() != radius {
                        continue;
                    }
                    let nx = cx as i32 + dx;
                    let nz = cz as i32 + dz;
                    if nx < 0
                        || nz < 0
                        || nx >= NAV_GRID_SIZE as i32
                        || nz >= NAV_GRID_SIZE as i32
                    {
                        continue;
                    }
                    let ux = nx as usize;
                    let uz = nz as usize;
                    if self.is_cell_walkable(ux, uz, floor) {
                        let wp = self.cell_to_world(ux, uz, floor);
                        let d2 = (wp.x - clamped.x).powi(2) + (wp.z - clamped.z).powi(2);
                        if best.is_none_or(|(_, _, bd)| d2 < bd) {
                            best = Some((ux, uz, d2));
                        }
                    }
                }
            }
            if let Some((bx, bz, _)) = best {
                return self.cell_to_world(bx, bz, floor);
            }
        }
        clamped
    }

    /// Collision-checked line-of-sight query sampling every `0.20` blocks along `a -> b`
    /// (plus a gentle `±0.12`-block lateral safety buffer so corners are never grazed!).
    pub fn has_line_of_sight(&self, a: Vec3, b: Vec3, floor: u8) -> bool {
        let dx = b.x - a.x;
        let dz = b.z - a.z;
        let dist = (dx * dx + dz * dz).sqrt();
        if dist < 1e-4 {
            return self.is_point_walkable(a, floor);
        }
        let steps = (dist / 0.20).ceil().max(1.0) as usize;
        let perp_x = -dz / dist * 0.12;
        let perp_z = dx / dist * 0.12;

        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = Vec3::new(a.x + dx * t, a.y, a.z + dz * t);
            if !self.is_point_walkable(p, floor) {
                return false;
            }
            if i > 0 && i < steps {
                let p_l = Vec3::new(p.x + perp_x, p.y, p.z + perp_z);
                let p_r = Vec3::new(p.x - perp_x, p.y, p.z - perp_z);
                if !self.is_point_walkable(p_l, floor) || !self.is_point_walkable(p_r, floor) {
                    return false;
                }
            }
        }
        true
    }

    /// 8-connected 2D A* search (no diagonal corner-cutting!) + collision-checked string pulling.
    pub fn find_path_2d(&self, start_world: Vec3, goal_world: Vec3, floor: u8) -> Option<Vec<Vec3>> {
        let snapped_start = self.find_nearest_walkable(start_world, floor);
        let snapped_goal = self.find_nearest_walkable(goal_world, floor);

        let (sx, sz) = self.world_to_cell(snapped_start);
        let (gx, gz) = self.world_to_cell(snapped_goal);

        if sx == gx && sz == gz {
            return if snapped_start.distance_squared(snapped_goal) > 0.01 {
                Some(vec![snapped_goal])
            } else {
                Some(Vec::new())
            };
        }

        // Fast-path: direct unobstructed line-of-sight!
        if self.has_line_of_sight(snapped_start, snapped_goal, floor) {
            return Some(vec![snapped_goal]);
        }

        let start_idx = grid_idx(sx, sz);
        let goal_idx = grid_idx(gx, gz);

        let mut g_score = vec![i32::MAX; NAV_GRID_CELLS];
        let mut came_from = vec![usize::MAX; NAV_GRID_CELLS];
        let mut closed = vec![false; NAV_GRID_CELLS];
        let mut open = BinaryHeap::with_capacity(256);

        let heuristic = |x: usize, z: usize| -> i32 {
            let dx = x.abs_diff(gx) as i32;
            let dz = z.abs_diff(gz) as i32;
            let (min_d, max_d) = if dx < dz { (dx, dz) } else { (dz, dx) };
            max_d * 100 + min_d * 41
        };

        g_score[start_idx] = 0;
        open.push(AStarNode {
            f_cost: heuristic(sx, sz),
            g_cost: 0,
            idx: start_idx,
        });

        const DIRS: [(i32, i32, i32); 8] = [
            (1, 0, 100),
            (-1, 0, 100),
            (0, 1, 100),
            (0, -1, 100),
            (1, 1, 141),
            (1, -1, 141),
            (-1, 1, 141),
            (-1, -1, 141),
        ];

        let mut found = false;
        while let Some(cur) = open.pop() {
            if cur.idx == goal_idx {
                found = true;
                break;
            }
            if closed[cur.idx] {
                continue;
            }
            closed[cur.idx] = true;

            let cx = cur.idx % NAV_GRID_SIZE;
            let cz = cur.idx / NAV_GRID_SIZE;

            for &(dx, dz, step_cost) in &DIRS {
                let nx = cx as i32 + dx;
                let nz = cz as i32 + dz;
                if nx < 0
                    || nz < 0
                    || nx >= NAV_GRID_SIZE as i32
                    || nz >= NAV_GRID_SIZE as i32
                {
                    continue;
                }
                let ux = nx as usize;
                let uz = nz as usize;
                if !self.is_cell_walkable(ux, uz, floor) {
                    continue;
                }
                // Prevent diagonal corner-cutting through adjacent blocked cells!
                if dx != 0 && dz != 0 {
                    let adj_x = (cx as i32 + dx) as usize;
                    let adj_z = (cz as i32 + dz) as usize;
                    if !self.is_cell_walkable(adj_x, cz, floor)
                        || !self.is_cell_walkable(cx, adj_z, floor)
                    {
                        continue;
                    }
                }

                let n_idx = grid_idx(ux, uz);
                if closed[n_idx] {
                    continue;
                }
                let tentative_g = cur.g_cost + step_cost;
                if tentative_g < g_score[n_idx] {
                    g_score[n_idx] = tentative_g;
                    came_from[n_idx] = cur.idx;
                    open.push(AStarNode {
                        f_cost: tentative_g + heuristic(ux, uz),
                        g_cost: tentative_g,
                        idx: n_idx,
                    });
                }
            }
        }

        if !found {
            return None;
        }

        // Reconstruct raw cell path
        let mut raw_pts = Vec::new();
        let mut cur = goal_idx;
        while cur != usize::MAX {
            let x = cur % NAV_GRID_SIZE;
            let z = cur / NAV_GRID_SIZE;
            raw_pts.push(self.cell_to_world(x, z, floor));
            if cur == start_idx {
                break;
            }
            cur = came_from[cur];
        }
        raw_pts.reverse();
        if let Some(first) = raw_pts.first_mut() {
            *first = snapped_start;
        }
        if let Some(last) = raw_pts.last_mut() {
            *last = snapped_goal;
        }

        // Collision-checked greedy line-of-sight string-pulling!
        let mut smooth = Vec::new();
        let mut anchor = 0usize;
        while anchor + 1 < raw_pts.len() {
            let mut farthest = anchor + 1;
            for j in ((anchor + 2)..raw_pts.len()).rev() {
                if self.has_line_of_sight(raw_pts[anchor], raw_pts[j], floor) {
                    farthest = j;
                    break;
                }
            }
            push_waypoint_dedup(&mut smooth, raw_pts[farthest]);
            anchor = farthest;
        }
        if smooth.is_empty() && snapped_start.distance_squared(snapped_goal) > 0.01 {
            smooth.push(snapped_goal);
        }
        Some(smooth)
    }

    /// Multi-floor A* path routing cleanly through the real interior Oak Staircase
    /// (`(0.5, y1, 2.2)` <-> `(0.5, y2, -4.6)`).
    pub fn find_multi_floor_path(
        &self,
        start_pos: Vec3,
        start_floor: u8,
        goal_pos: Vec3,
        goal_floor: u8,
    ) -> Vec<Vec3> {
        let sf = start_floor.clamp(1, 2);
        let gf = goal_floor.clamp(1, 2);
        if sf == gf {
            return self
                .find_path_2d(start_pos, goal_pos, sf)
                .unwrap_or_else(|| vec![self.find_nearest_walkable(goal_pos, gf)]);
        }

        let ox = self.origin.x as f32;
        let oy = self.origin.y as f32;
        let oz = self.origin.z as f32;
        let y1 = (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32;
        let y2 = (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32;
        let stair_f1 = Vec3::new(ox + 0.5, y1, oz + 2.2);
        let stair_f2 = Vec3::new(ox + 0.5, y2, oz - 4.6);

        let mut waypoints = Vec::new();
        if sf == 1 && gf == 2 {
            if let Some(leg1) = self.find_path_2d(start_pos, stair_f1, 1) {
                for p in leg1 {
                    push_waypoint_dedup(&mut waypoints, p);
                }
            }
            push_waypoint_dedup(&mut waypoints, stair_f1);
            // Ascending the real interior oak staircase step-by-step!
            push_waypoint_dedup(&mut waypoints, Vec3::new(ox + 0.5, oy + 2.0, oz + 1.0));
            push_waypoint_dedup(&mut waypoints, Vec3::new(ox + 0.5, oy + 3.5, oz - 0.5));
            push_waypoint_dedup(&mut waypoints, Vec3::new(ox + 0.5, oy + 5.0, oz - 2.5));
            push_waypoint_dedup(&mut waypoints, stair_f2);
            if let Some(leg2) = self.find_path_2d(stair_f2, goal_pos, 2) {
                for p in leg2 {
                    push_waypoint_dedup(&mut waypoints, p);
                }
            } else {
                push_waypoint_dedup(&mut waypoints, self.find_nearest_walkable(goal_pos, 2));
            }
        } else {
            if let Some(leg1) = self.find_path_2d(start_pos, stair_f2, 2) {
                for p in leg1 {
                    push_waypoint_dedup(&mut waypoints, p);
                }
            }
            push_waypoint_dedup(&mut waypoints, stair_f2);
            // Descending the real interior oak staircase step-by-step!
            push_waypoint_dedup(&mut waypoints, Vec3::new(ox + 0.5, oy + 5.0, oz - 2.5));
            push_waypoint_dedup(&mut waypoints, Vec3::new(ox + 0.5, oy + 3.5, oz - 0.5));
            push_waypoint_dedup(&mut waypoints, Vec3::new(ox + 0.5, oy + 2.0, oz + 1.0));
            push_waypoint_dedup(&mut waypoints, stair_f1);
            if let Some(leg2) = self.find_path_2d(stair_f1, goal_pos, 1) {
                for p in leg2 {
                    push_waypoint_dedup(&mut waypoints, p);
                }
            } else {
                push_waypoint_dedup(&mut waypoints, self.find_nearest_walkable(goal_pos, 1));
            }
        }

        // Trim leading waypoint if Sim is already standing right on it
        while let Some(&first) = waypoints.first() {
            if first.distance_squared(start_pos) < 0.04 && waypoints.len() > 1 {
                waypoints.remove(0);
            } else {
                break;
            }
        }
        waypoints
    }
}

impl Default for SimsEngine {
    fn default() -> Self {
        Self::new(IVec3::new(0, 64, 0))
    }
}

impl SimsEngine {
    /// Creates a new **BlockSims — Suburban Life** engine anchored at `origin`.
    pub fn new(origin: IVec3) -> Self {
        Self::with_config(origin, SimsConfig::default())
    }

    /// Creates a new **BlockSims — Suburban Life** engine with explicit [`SimsConfig`].
    pub fn with_config(origin: IVec3, config: SimsConfig) -> Self {
        let floor_view = SimsFloorView::Floor1;
        let wall_mode = SimsWallMode::Cutaway;
        let init_quad = cutaway_quadrant_for_yaw(DEFAULT_CAM_YAW_DEG);

        // Keep only toggleable cells (walls, Floor 2, roof) in the runtime cutaway blueprint so
        // dynamic camera-rotation cutaway diffs run in sub-millisecond time!
        let house_blueprint: Vec<_> = build_sims_suburban_blueprint(origin)
            .into_iter()
            .filter(|c| !matches!(c.role, HouseBlockRole::Permanent | HouseBlockRole::Floor1Base))
            .collect();

        let mut active_visible_blocks = BTreeMap::new();
        let _ = compute_cutaway_delta(
            &house_blueprint,
            &mut active_visible_blocks,
            floor_view,
            wall_mode,
            DEFAULT_CAM_YAW_DEG,
        );

        let y1 = (origin.y + SIMS_FLOOR1_Y_OFFSET) as f32;
        let focus = Vec3::new(origin.x as f32, y1 + 0.8, origin.z as f32 - 0.5);

        let steve = SimCharacter {
            id: 1,
            name: "Steve".to_owned(),
            skin_name: "steve".to_owned(),
            bio: "Suburban Master Builder · Loves backyard grilling & voxel gaming.".to_owned(),
            pos: Vec3::new(origin.x as f32 - 2.2, y1, origin.z as f32 + 1.5),
            yaw_deg: 160.0,
            floor: 1,
            walk_cycle: 0.0,
            pose: SimPoseKind::Idle,
            transition_blend: 0.0,
            transition_exiting: false,
            social_partner_idx: None,
            social_speaking: false,
            privacy_mosaic: false,
            needs: SimNeeds {
                bladder: 74.0,
                hunger: 58.0,
                energy: 82.0,
                fun: 66.0,
                social: 74.0,
                hygiene: 78.0,
            },
            emotion: SimEmotion::Happy,
            moodlets: vec![SimMoodlet {
                title: "Sunny Morning".to_owned(),
                emotion: SimEmotion::Happy,
                strength: 1,
                remaining_s: 160.0,
            }],
            path: Vec::new(),
            queue: Vec::new(),
            speech_bubble: None,
            autonomy_cooldown: 6.5,
        };

        let alex = SimCharacter {
            id: 2,
            name: "Alex".to_owned(),
            skin_name: "alex".to_owned(),
            bio: "Creative Interior Architect · Loves reading & fresh steam showers.".to_owned(),
            pos: Vec3::new(origin.x as f32 + 4.5, y1, origin.z as f32 - 4.2),
            yaw_deg: 25.0,
            floor: 1,
            walk_cycle: 0.0,
            pose: SimPoseKind::Idle,
            transition_blend: 0.0,
            transition_exiting: false,
            social_partner_idx: None,
            social_speaking: false,
            privacy_mosaic: false,
            needs: SimNeeds {
                bladder: 78.0,
                hunger: 72.0,
                energy: 76.0,
                fun: 62.0,
                social: 70.0,
                hygiene: 64.0,
            },
            emotion: SimEmotion::Inspired,
            moodlets: vec![SimMoodlet {
                title: "Cozy Home".to_owned(),
                emotion: SimEmotion::Inspired,
                strength: 1,
                remaining_s: 160.0,
            }],
            path: Vec::new(),
            queue: Vec::new(),
            speech_bubble: None,
            autonomy_cooldown: 4.5,
        };

        let start_simoleons = config.start_simoleons;
        Self {
            origin,
            config,
            started: false,
            next_id: 100,

            cam_focus: focus,
            cam_target_focus: focus,
            cam_yaw_deg: DEFAULT_CAM_YAW_DEG,
            cam_yaw_smooth: DEFAULT_CAM_YAW_DEG,
            cam_pitch_deg: DEFAULT_CAM_PITCH_DEG,
            cam_pitch_smooth: DEFAULT_CAM_PITCH_DEG,
            cam_distance: DEFAULT_CAM_DISTANCE,
            cam_distance_smooth: DEFAULT_CAM_DISTANCE,

            floor_view,
            wall_mode,
            applied_cutaway_key: (floor_view, wall_mode, init_quad),
            house_blueprint,
            active_visible_blocks,

            sim_time_minutes: 555.0, // Monday 9:15 AM
            sim_day_index: 0,
            speed: SimsTimeSpeed::Normal1x,
            simoleons: start_simoleons,
            selected_sim_idx: 0,
            sims: vec![steve, alex],
            objects: default_sims_objects(origin),

            hovered_object_id: None,
            hovered_sim_idx: None,
            pie_menu: None,
            walk_marker: None,
            particles: Vec::new(),
            toast_banner: None,
            needs_panel_open: true,
            controls_help_open: false,
            elapsed_real_s: 0.0,
            ui_animator: UiReactiveAnimator::default(),
        }
    }

    /// Starts the playable suburban household session from the welcome overlay.
    pub fn start_demo(&mut self) {
        self.started = true;
        if self.speed == SimsTimeSpeed::Paused {
            self.speed = SimsTimeSpeed::Normal1x;
        }
        self.toast_banner = Some((
            "Welcome home! Click any floor, furniture, or Sim to open the Pie Menu.".to_owned(),
            4.5,
        ));
    }

    /// Returns a reference to the currently selected household Sim (`Steve` or `Alex`).
    pub fn active_sim(&self) -> &SimCharacter {
        let idx = self
            .selected_sim_idx
            .min(self.sims.len().saturating_sub(1));
        &self.sims[idx]
    }

    /// Computes the free-panning decoupled isometric camera pose (`fov = 42°`) for Horizon.
    pub fn camera_pose(&self) -> ModeCameraOverride {
        compute_isometric_arpg_camera(
            self.cam_focus,
            self.cam_yaw_smooth,
            self.cam_pitch_smooth,
            self.cam_distance_smooth,
            CAM_FOV_DEG,
            Vec3::ZERO,
            0.0,
        )
    }

    /// Returns the world Y elevation of the active walkable floor plane (`65.0` on 1F, `70.0` on 2F/Roof).
    pub fn visible_floor_plane_y(&self) -> f32 {
        match self.floor_view {
            SimsFloorView::Floor1 => (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32,
            SimsFloorView::Floor2 | SimsFloorView::Roof => {
                (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32
            }
        }
    }

    /// Raycasts a world-space cursor ray against visible Sims, visible interactive `.bbmodel`
    /// furniture AABBs (expanded by `0.15` for effortless clicking), and the active walkable
    /// floor plane (automatically falling through to the outdoor yard plane when clicking outside
    /// the house footprint while viewing Floor 2 or Roof).
    pub fn raycast_pick(
        &self,
        ray_o: Vec3,
        ray_d: Vec3,
    ) -> (Option<u32>, Option<usize>, Option<(Vec3, u8)>) {
        let dir = ray_d.normalize_or_zero();
        if dir.length_squared() < 1e-6 {
            return (None, None, None);
        }

        let max_floor = self.floor_view.max_visible_floor();

        // 1. Intersect visible Sims
        let mut best_sim: Option<(usize, f32)> = None;
        for (idx, sim) in self.sims.iter().enumerate() {
            if sim.floor > max_floor {
                continue;
            }
            let min = sim.pos + Vec3::new(-0.44, 0.0, -0.44);
            let max = sim.pos + Vec3::new(0.44, 1.92, 0.44);
            if let Some(t) = intersect_ray_aabb(ray_o, dir, min, max)
                && best_sim.is_none_or(|(_, bt)| t < bt)
            {
                best_sim = Some((idx, t));
            }
        }

        // 2. Intersect visible interactive objects (in object-local yaw frame!)
        let mut best_obj: Option<(u32, f32)> = None;
        for obj in &self.objects {
            if obj.floor > max_floor {
                continue;
            }
            if self.wall_mode == SimsWallMode::WallsDown && obj.kind.is_wall_mounted() {
                continue;
            }
            // Object world transform uses `from_rotation_y(-yaw)`, so inverse is `+yaw`.
            let inv_rot = Quat::from_rotation_y(obj.yaw_deg.to_radians());
            let local_o = inv_rot * (ray_o - obj.pos);
            let local_d = inv_rot * dir;
            let half = obj.kind.pick_half_extents() + Vec3::splat(0.15);
            let (min_y, max_y) = match obj.kind {
                SimsPropKind::WallPainting => (1.15, 2.25),
                SimsPropKind::WallShelf => (1.05, 2.25),
                SimsPropKind::WallCabinets => (1.55, 2.60),
                SimsPropKind::WindowCurtains => (0.85, 2.60),
                SimsPropKind::WallPhotoCollage => (1.05, 2.25),
                _ => (-0.05, half.y * 2.0 + 0.15),
            };
            let min = Vec3::new(-half.x, min_y, -half.z);
            let max = Vec3::new(half.x, max_y, half.z);
            if let Some(t) = intersect_ray_aabb(local_o, local_d, min, max)
                && best_obj.is_none_or(|(_, bt)| t < bt)
            {
                best_obj = Some((obj.id, t));
            }
        }

        // 3. Intersect active walkable floor plane (falling through to outdoor ground when
        // clicking outside the 2nd-floor footprint!)
        let y1 = (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32;
        let y2 = (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32;
        let floor_hit = if self.floor_view == SimsFloorView::Floor1 {
            self.intersect_clamped_floor_plane(ray_o, dir, y1)
                .map(|p| (p, 1u8))
        } else {
            let hit2 = self.intersect_clamped_floor_plane(ray_o, dir, y2);
            if let Some(p2) = hit2
                && self.is_inside_house_interior(p2)
            {
                Some((p2, 2u8))
            } else {
                self.intersect_clamped_floor_plane(ray_o, dir, y1)
                    .map(|p1| (p1, 1u8))
                    .or_else(|| hit2.map(|p2| (p2, 2u8)))
            }
        };

        // Pick the closest entity hit (giving Sims a gentle tiebreak so seated Sims are easy to click)
        let (hit_obj_id, hit_sim_idx) = match (best_obj, best_sim) {
            (Some((oid, ot)), Some((si, st))) => {
                if st <= ot + 0.30 {
                    (None, Some(si))
                } else {
                    (Some(oid), None)
                }
            }
            (Some((oid, _)), None) => (Some(oid), None),
            (None, Some((si, _))) => (None, Some(si)),
            (None, None) => (None, None),
        };

        (hit_obj_id, hit_sim_idx, floor_hit)
    }

    fn intersect_clamped_floor_plane(&self, ray_o: Vec3, dir: Vec3, plane_y: f32) -> Option<Vec3> {
        if dir.y.abs() < 1e-5 {
            return None;
        }
        let t = (plane_y - ray_o.y) / dir.y;
        if t <= 0.0 || t > 240.0 {
            return None;
        }
        let p = ray_o + dir * t;
        let ox = self.origin.x as f32;
        let oz = self.origin.z as f32;
        if (p.x - ox).abs() > 26.0 || (p.z - oz).abs() > 26.0 {
            return None;
        }
        Some(Vec3::new(
            p.x.clamp(ox - CAM_PAN_LIMIT, ox + CAM_PAN_LIMIT),
            plane_y,
            p.z.clamp(oz - CAM_PAN_LIMIT, oz + CAM_PAN_LIMIT),
        ))
    }

    #[inline]
    fn is_inside_house_interior(&self, world_pos: Vec3) -> bool {
        let rx = world_pos.x - self.origin.x as f32;
        let rz = world_pos.z - self.origin.z as f32;
        (-9.6..=9.6).contains(&rx) && (-7.6..=5.6).contains(&rz)
    }

    /// Opens the Sims radial Pie Menu anchored at `screen_pos` for an object, Sim, or floor spot.
    pub fn open_pie_menu_at(
        &mut self,
        screen_pos: Pos2,
        world_pos: Vec3,
        floor: u8,
        obj_id: Option<u32>,
        sim_idx: Option<usize>,
    ) {
        let (title, subtitle, center_icon_key, target_pos, target_floor, options) =
            if let Some(oid) = obj_id
                && let Some(obj) = self.objects.iter().find(|o| o.id == oid)
            {
                let opts = pie_options_for_prop(obj.kind);
                (
                    obj.label.clone(),
                    obj.room.clone(),
                    obj.kind.icon_key().to_owned(),
                    obj.interact_pos,
                    obj.floor,
                    opts,
                )
            } else if let Some(sidx) = sim_idx
                && let Some(target_sim) = self.sims.get(sidx)
            {
                if sidx != self.selected_sim_idx {
                    (
                        target_sim.name.clone(),
                        format!("Household · {}", target_sim.emotion.label()),
                        "sims:icon_need_social".to_owned(),
                        target_sim.pos,
                        target_sim.floor,
                        vec![
                            make_pie_opt(SimsActionKind::ChatWithSim, Some(SimNeedKind::Social)),
                            make_pie_opt(SimsActionKind::TellJoke, Some(SimNeedKind::Fun)),
                            make_pie_opt(SimsActionKind::WalkHere, None),
                        ],
                    )
                } else {
                    (
                        target_sim.name.clone(),
                        format!("Active Sim · {}", target_sim.emotion.label()),
                        "sims:icon_sims_plumbob".to_owned(),
                        target_sim.pos,
                        target_sim.floor,
                        vec![
                            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
                            make_pie_opt(SimsActionKind::WalkHere, None),
                            make_pie_opt(SimsActionKind::JogHere, None),
                        ],
                    )
                }
            } else {
                let room = self.room_name_at(world_pos, floor).to_owned();
                let sub = if floor >= 2 {
                    "Floor 2 · Go Here".to_owned()
                } else {
                    "Floor 1 · Go Here".to_owned()
                };
                (
                    room,
                    sub,
                    "sims:icon_sims_plumbob".to_owned(),
                    world_pos,
                    floor.clamp(1, 2),
                    vec![
                        make_pie_opt(SimsActionKind::WalkHere, None),
                        make_pie_opt(SimsActionKind::JogHere, None),
                    ],
                )
            };

        self.pie_menu = Some(SimsPieMenu {
            screen_anchor: screen_pos,
            world_pos: target_pos,
            target_floor,
            title,
            subtitle,
            center_icon_key,
            target_object_id: obj_id,
            target_sim_idx: sim_idx,
            options,
            open_anim_t: 0.0,
        });
    }

    /// Dynamically builds the 0.5-block 2D A* collision grid from `house_blueprint` + `self.objects`.
    pub fn build_nav_grid(&self) -> SimsNavGrid {
        SimsNavGrid::build(self.origin, &self.house_blueprint, &self.objects)
    }

    fn compute_social_approach_pos(
        &self,
        nav_grid: &SimsNavGrid,
        sim_idx: usize,
        partner_idx: usize,
    ) -> (Vec3, u8) {
        let partner = &self.sims[partner_idx];
        let floor = partner.floor.clamp(1, 2);
        let y = if floor >= 2 {
            (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32
        } else {
            (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32
        };
        let p_pos = Vec3::new(partner.pos.x, y, partner.pos.z);
        let my_pos = self.sims[sim_idx].pos;
        let to_me = Vec3::new(my_pos.x - p_pos.x, 0.0, my_pos.z - p_pos.z).normalize_or_zero();
        let in_front = forward_from_yaw(partner.yaw_deg).normalize_or(Vec3::Z);

        // Prefer ~1.45 blocks directly in front of partner, then toward initiator, then 8 compass angles
        let mut dirs = Vec::with_capacity(10);
        dirs.push(in_front);
        if to_me.length_squared() > 0.25 {
            dirs.push(to_me);
        }
        for i in 0..8 {
            let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
            dirs.push(Vec3::new(ang.cos(), 0.0, ang.sin()));
        }

        for dir in dirs {
            let cand = Vec3::new(p_pos.x + dir.x * 1.45, y, p_pos.z + dir.z * 1.45);
            if nav_grid.is_point_walkable(cand, floor)
                && nav_grid.has_line_of_sight(p_pos, cand, floor)
            {
                return (cand, floor);
            }
        }
        for radius in [1.45_f32, 1.25, 1.75] {
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let cand = Vec3::new(p_pos.x + ang.cos() * radius, y, p_pos.z + ang.sin() * radius);
                if nav_grid.is_point_walkable(cand, floor) {
                    return (cand, floor);
                }
            }
        }
        let fallback = Vec3::new(p_pos.x + in_front.x * 1.45, y, p_pos.z + in_front.z * 1.45);
        (nav_grid.find_nearest_walkable(fallback, floor), floor)
    }

    fn alert_social_partner(&mut self, initiator_idx: usize, partner_idx: usize) {
        if initiator_idx == partner_idx || partner_idx >= self.sims.len() {
            return;
        }
        let init_pos = self.sims[initiator_idx].pos;
        self.sims[initiator_idx].social_partner_idx = Some(partner_idx);
        self.sims[initiator_idx].social_speaking = false;

        let partner = &mut self.sims[partner_idx];
        partner.social_partner_idx = Some(initiator_idx);
        partner.social_speaking = false;
        let casually_available = partner.queue.is_empty()
            || (partner.queue.len() == 1
                && matches!(
                    partner.queue[0].kind,
                    SimsActionKind::WalkHere | SimsActionKind::JogHere
                ));
        if casually_available {
            partner.queue.clear();
            partner.path.clear();
            let dx = init_pos.x - partner.pos.x;
            let dz = init_pos.z - partner.pos.z;
            if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
                partner.yaw_deg = minecraft_yaw_from_dir(dx, dz);
            }
            partner.pose = SimPoseKind::Idle;
            partner.speech_bubble = Some(("Oh, hey!".to_owned(), 2.4));
            partner.autonomy_cooldown = partner.autonomy_cooldown.max(12.0);
        }
    }

    fn release_social_partner(&mut self, sim_idx: usize) {
        let Some(partner_idx) = self.sims.get(sim_idx).and_then(|s| s.social_partner_idx) else {
            return;
        };
        if let Some(sim) = self.sims.get_mut(sim_idx) {
            sim.social_partner_idx = None;
            sim.social_speaking = false;
        }
        if let Some(partner) = self.sims.get_mut(partner_idx)
            && partner.social_partner_idx == Some(sim_idx)
        {
            partner.social_partner_idx = None;
            partner.social_speaking = false;
            if partner.queue.is_empty() {
                partner.pose = SimPoseKind::Idle;
            }
        }
    }

    /// Returns `Some(phase)` if `initiator_idx` currently has an active social action targeting `partner_idx`.
    fn active_social_phase_with(
        &self,
        initiator_idx: usize,
        partner_idx: usize,
    ) -> Option<SimActionPhase> {
        let front = self.sims.get(initiator_idx)?.queue.first()?;
        if front.kind.is_social() && front.target_sim_idx == Some(partner_idx) {
            Some(front.phase)
        } else {
            None
        }
    }

    /// Appends an interaction or movement task to `sim_idx`'s vertical Action Queue (max 6).
    pub fn enqueue_action(
        &mut self,
        sim_idx: usize,
        action: SimsActionKind,
        world_pos: Vec3,
        target_floor: u8,
        obj_id: Option<u32>,
        target_sim_idx: Option<usize>,
    ) -> bool {
        if sim_idx >= self.sims.len() || self.sims[sim_idx].queue.len() >= MAX_ACTION_QUEUE {
            return false;
        }

        let nav_grid = self.build_nav_grid();

        // Resolve exact approach_pos + interact target_pos & floor from the object/target Sim/floor,
        // applying smart seated routing for reading books, eating meals, cooking, espresso, and PC!
        let (resolved_approach, resolved_target, resolved_floor, resolved_obj_id) =
            if let Some(oid) = obj_id
                && let Some(obj) = self.objects.iter().find(|o| o.id == oid)
            {
                let routed_target = if action == SimsActionKind::ReadBook
                    && !is_seat_prop(obj.kind)
                {
                    // Smart Seated Book Reading: route from Bookshelf / WallShelf / CoffeeTable
                    // to the closest Armchair or Sofa on the SAME floor so the Sim sits down
                    // comfortably holding the 3D open book!
                    self.objects
                        .iter()
                        .filter(|o| {
                            o.floor == obj.floor
                                && matches!(o.kind, SimsPropKind::Armchair | SimsPropKind::Sofa)
                        })
                        .min_by(|a, b| {
                            a.pos
                                .distance_squared(obj.pos)
                                .total_cmp(&b.pos.distance_squared(obj.pos))
                        })
                } else if action == SimsActionKind::GrabQuickMeal
                    && matches!(
                        obj.kind,
                        SimsPropKind::Fridge
                            | SimsPropKind::WallCabinets
                            | SimsPropKind::KitchenCounterSink
                            | SimsPropKind::StoveOven
                            | SimsPropKind::PantryCart
                    )
                {
                    // Walk cleanly to the nearest DiningTable seat on the same floor to eat seated!
                    self.objects
                        .iter()
                        .filter(|o| o.floor == obj.floor && o.kind == SimsPropKind::DiningTable)
                        .min_by(|a, b| {
                            a.pos
                                .distance_squared(obj.pos)
                                .total_cmp(&b.pos.distance_squared(obj.pos))
                        })
                } else if action == SimsActionKind::CookGourmetDinner
                    && obj.kind == SimsPropKind::Fridge
                {
                    self.objects
                        .iter()
                        .find(|o| o.floor == obj.floor && o.kind == SimsPropKind::StoveOven)
                } else if action == SimsActionKind::UseComputer
                    && obj.kind == SimsPropKind::OfficeCabinet
                {
                    self.objects
                        .iter()
                        .find(|o| o.floor == obj.floor && o.kind == SimsPropKind::PcDesk)
                } else if action == SimsActionKind::BrewEspresso
                    && obj.kind == SimsPropKind::PantryCart
                {
                    self.objects
                        .iter()
                        .find(|o| o.floor == obj.floor && o.kind == SimsPropKind::KitchenCounterSink)
                } else {
                    None
                };

                let dst = routed_target.unwrap_or(obj);
                let approach = nav_grid.find_nearest_walkable(dst.approach_pos, dst.floor);
                let target = if matches!(action, SimsActionKind::WalkHere | SimsActionKind::JogHere)
                {
                    approach
                } else {
                    dst.interact_pos
                };
                (approach, target, dst.floor, Some(dst.id))
            } else if let Some(tidx) = target_sim_idx
                && tidx < self.sims.len()
                && tidx != sim_idx
            {
                let (spot, floor) = self.compute_social_approach_pos(&nav_grid, sim_idx, tidx);
                (spot, spot, floor, None)
            } else {
                let f = target_floor.clamp(1, 2);
                let py = if f >= 2 {
                    (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32
                } else {
                    (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32
                };
                let snapped = nav_grid.find_nearest_walkable(Vec3::new(world_pos.x, py, world_pos.z), f);
                (snapped, snapped, f, None)
            };

        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let duration_s = action_duration_s(action);
        let jog = action == SimsActionKind::JogHere;

        let queued = SimQueuedAction {
            id,
            kind: action,
            label: action.label().to_owned(),
            approach_pos: resolved_approach,
            target_pos: resolved_target,
            target_floor: resolved_floor,
            target_object_id: resolved_obj_id,
            target_sim_idx,
            duration_s,
            elapsed_s: 0.0,
            phase: SimActionPhase::Approaching,
            phase_t: 0.0,
            phase_duration_s: 0.0,
            arrived: false,
            jog,
        };

        let was_empty = self.sims[sim_idx].queue.is_empty();
        self.sims[sim_idx].queue.push(queued);

        if action.is_social()
            && let Some(tidx) = target_sim_idx
            && tidx != sim_idx
        {
            self.alert_social_partner(sim_idx, tidx);
        }

        if was_empty {
            self.begin_front_queued_action(sim_idx);
        }
        if sim_idx == self.selected_sim_idx {
            self.walk_marker = Some((resolved_approach, 0.0));
        }
        true
    }

    /// Cancels a queued or active action by `action_id` from `sim_idx`'s queue.
    /// When canceling an active seated or sleeping action, smoothly runs `SimActionPhase::Exiting`
    /// (getting out of bed & stretching / standing up from seat) instead of popping abruptly!
    pub fn cancel_queued_action(&mut self, sim_idx: usize, action_id: u32) -> bool {
        let Some(pos) = self
            .sims
            .get(sim_idx)
            .and_then(|s| s.queue.iter().position(|a| a.id == action_id))
        else {
            return false;
        };

        if pos > 0 {
            self.sims[sim_idx].queue.remove(pos);
            return true;
        }

        let (kind, phase, prev_phase_t, obj_id, approach_pos) = {
            let front = &self.sims[sim_idx].queue[0];
            (
                front.kind,
                front.phase,
                front.phase_t,
                front.target_object_id,
                front.approach_pos,
            )
        };

        // Turn off non-persistent object visuals immediately on cancel
        if let Some(oid) = obj_id
            && let Some(obj) = self.objects.iter_mut().find(|o| o.id == oid)
            && !is_persistent_visual_prop(obj.kind)
        {
            obj.active_visual = false;
        }
        if matches!(
            kind,
            SimsActionKind::WatchTv | SimsActionKind::PlayConsoleGames
        ) && let Some(tv) = self
            .objects
            .iter_mut()
            .find(|o| o.kind == SimsPropKind::TvStand)
        {
            tv.active_visual = false;
        }

        if kind.is_social() {
            self.release_social_partner(sim_idx);
        }

        // Smooth Exit transition for active seated or lying interactions!
        let needs_smooth_exit = kind.is_lying_pose() || kind.is_seated_pose();
        if needs_smooth_exit && phase == SimActionPhase::Exiting {
            // Already smoothly exiting; let it finish!
            return true;
        }
        if needs_smooth_exit
            && (phase == SimActionPhase::Performing
                || (phase == SimActionPhase::Entering && prev_phase_t > 0.12))
        {
            let start_t = if phase == SimActionPhase::Entering {
                (1.0 - prev_phase_t).clamp(0.0, 0.95)
            } else {
                0.0
            };
            let exit_dur = if kind.is_lying_pose() {
                BED_EXIT_DURATION_S
            } else {
                SEAT_TRANSITION_DURATION_S
            };
            let exit_pose = if kind.is_lying_pose() {
                SimPoseKind::TransitionBed
            } else {
                SimPoseKind::TransitionSeat
            };
            let front = &mut self.sims[sim_idx].queue[0];
            front.phase = SimActionPhase::Exiting;
            front.phase_t = start_t;
            front.phase_duration_s = exit_dur;
            front.arrived = true;

            let sim = &mut self.sims[sim_idx];
            sim.path.clear();
            sim.privacy_mosaic = false;
            sim.pose = exit_pose;
            sim.transition_blend = (1.0 - start_t).clamp(0.0, 1.0);
            sim.transition_exiting = true;
            return true;
        }

        // Otherwise pop immediately (Approaching, or standing action)
        self.sims[sim_idx].queue.remove(0);
        let sim = &mut self.sims[sim_idx];
        sim.path.clear();
        sim.privacy_mosaic = false;
        sim.pose = SimPoseKind::Idle;
        sim.transition_blend = 0.0;
        sim.transition_exiting = false;
        if phase == SimActionPhase::Performing {
            sim.pos = approach_pos;
        }
        if !self.sims[sim_idx].queue.is_empty() {
            self.begin_front_queued_action(sim_idx);
        }
        true
    }

    /// Smoothly glides the free isometric camera to center on `sim_idx` and ensures their floor
    /// is visible so the player immediately sees them!
    pub fn center_camera_on_sim(&mut self, sim_idx: usize, events: &mut SimsStepEvents) {
        let Some(sim) = self.sims.get(sim_idx) else {
            return;
        };
        let target_floor = if sim.floor >= 2 {
            SimsFloorView::Floor2
        } else {
            SimsFloorView::Floor1
        };
        let sim_x = sim.pos.x;
        let sim_z = sim.pos.z;
        let sim_y = sim.pos.y + 0.8;

        if self.floor_view != target_floor {
            self.set_floor_view(target_floor, events);
        }
        self.cam_target_focus = Vec3::new(sim_x, sim_y, sim_z);
        events.sounds.push(ui_click_sound(1.15));
    }

    /// Switches visible house floor level (`1F / 2F / Roof`) and emits minimal Horizon block diffs.
    pub fn set_floor_view(&mut self, floor: SimsFloorView, events: &mut SimsStepEvents) {
        if self.floor_view == floor {
            return;
        }
        self.floor_view = floor;
        self.cam_target_focus.y = self.focus_y_for_floor(floor);
        self.pie_menu = None;
        self.sync_cutaway_blocks(events);
        events.sounds.push(ui_click_sound(match floor {
            SimsFloorView::Floor1 => 0.92,
            SimsFloorView::Floor2 => 1.08,
            SimsFloorView::Roof => 1.24,
        }));
    }

    /// Switches house wall visibility mode (`Walls Up / Cutaway / Walls Down`) and emits minimal block diffs.
    pub fn set_wall_mode(&mut self, mode: SimsWallMode, events: &mut SimsStepEvents) {
        if self.wall_mode == mode {
            return;
        }
        self.wall_mode = mode;
        self.sync_cutaway_blocks(events);
        events.sounds.push(ui_click_sound(1.04));
    }

    /// Dispatches an interactive [`SimsUiAction`] emitted by `sims/ui.rs` overlays.
    pub fn apply_ui_action(&mut self, action: SimsUiAction) -> SimsStepEvents {
        let mut events = SimsStepEvents::default();
        match action {
            SimsUiAction::None => {}
            SimsUiAction::StartDemo => {
                self.start_demo();
                events.sounds.push(SimsSoundEvent {
                    sound_id: "minecraft:entity.experience_orb.pickup".to_owned(),
                    pos: None,
                    volume: 0.75,
                    pitch: 1.1,
                });
            }
            SimsUiAction::SelectSim(idx) => {
                if idx < self.sims.len() {
                    self.selected_sim_idx = idx;
                    self.pie_menu = None;
                    events.sounds.push(ui_click_sound(1.05));
                }
            }
            SimsUiAction::CenterCameraOnSim(idx) => {
                if idx < self.sims.len() {
                    self.selected_sim_idx = idx;
                    self.center_camera_on_sim(idx, &mut events);
                }
            }
            SimsUiAction::SetFloorView(floor) => {
                self.set_floor_view(floor, &mut events);
            }
            SimsUiAction::FloorUp => {
                let next = self.floor_view.up();
                self.set_floor_view(next, &mut events);
            }
            SimsUiAction::FloorDown => {
                let next = self.floor_view.down();
                self.set_floor_view(next, &mut events);
            }
            SimsUiAction::SetWallMode(mode) => {
                self.set_wall_mode(mode, &mut events);
            }
            SimsUiAction::RotateCameraStep(dir) => {
                if dir != 0 {
                    self.cam_yaw_deg = wrap_angle_deg(self.cam_yaw_deg + dir as f32 * 45.0);
                    events.sounds.push(ui_click_sound(0.98));
                }
            }
            SimsUiAction::SetSpeed(spd) => {
                self.speed = spd;
                events.sounds.push(ui_click_sound(match spd {
                    SimsTimeSpeed::Paused => 0.75,
                    SimsTimeSpeed::Normal1x => 1.0,
                    SimsTimeSpeed::Fast2x => 1.15,
                    SimsTimeSpeed::Ultra3x => 1.32,
                }));
            }
            SimsUiAction::PickPieOption(opt_idx) => {
                if let Some(pie) = self.pie_menu.take()
                    && let Some(opt) = pie.options.get(opt_idx)
                {
                    let sim_idx = self.selected_sim_idx;
                    let ok = self.enqueue_action(
                        sim_idx,
                        opt.action,
                        pie.world_pos,
                        pie.target_floor,
                        pie.target_object_id,
                        pie.target_sim_idx,
                    );
                    if ok {
                        events.sounds.push(ui_click_sound(1.18));
                    }
                }
            }
            SimsUiAction::ClosePieMenu => {
                if self.pie_menu.take().is_some() {
                    events.sounds.push(ui_click_sound(0.85));
                }
            }
            SimsUiAction::CancelQueuedAction(action_id) => {
                let sim_idx = self.selected_sim_idx;
                if self.cancel_queued_action(sim_idx, action_id) {
                    events.sounds.push(ui_click_sound(0.82));
                }
            }
            SimsUiAction::ToggleNeedsPanel => {
                self.needs_panel_open = !self.needs_panel_open;
                events.sounds.push(ui_click_sound(1.0));
            }
            SimsUiAction::ToggleControlsHelp => {
                self.controls_help_open = !self.controls_help_open;
                events.sounds.push(ui_click_sound(1.0));
            }
        }
        events
    }

    /// Advances the free isometric camera, live cutaway diffs, Sims clock, Needs, Emotions,
    /// multi-floor pathfinding, interactions, gentle autonomy, and world particles.
    pub fn tick(&mut self, dt: f32, input: SimsInput) -> SimsStepEvents {
        let dt = dt.clamp(0.0, 0.1);
        self.elapsed_real_s += dt;
        let mut events = SimsStepEvents::default();

        // ── 1. Input Shortcuts & Hover State (Always Responsive Even When Paused!) ──────
        self.hovered_object_id = input.hovered_object_id;
        self.hovered_sim_idx = input.hovered_sim_idx;

        if input.escape_pressed && self.pie_menu.take().is_some() {
            events.sounds.push(ui_click_sound(0.85));
        }
        if let Some(spd) = input.speed_hotkey {
            self.speed = spd;
            events.sounds.push(ui_click_sound(1.05));
        }
        if input.floor_delta > 0 {
            let next = self.floor_view.up();
            self.set_floor_view(next, &mut events);
        } else if input.floor_delta < 0 {
            let next = self.floor_view.down();
            self.set_floor_view(next, &mut events);
        }
        if input.wall_mode_delta > 0 {
            let next = self.wall_mode.next();
            self.set_wall_mode(next, &mut events);
        } else if input.wall_mode_delta < 0 {
            let prev = self.wall_mode.prev();
            self.set_wall_mode(prev, &mut events);
        }
        if input.switch_sim_pressed && self.sims.len() > 1 {
            self.selected_sim_idx = (self.selected_sim_idx + 1) % self.sims.len();
            self.pie_menu = None;
            events.sounds.push(ui_click_sound(1.1));
        }
        if input.center_on_sim_pressed {
            let idx = self.selected_sim_idx;
            self.center_camera_on_sim(idx, &mut events);
        }
        if let Some((screen_pos, world_pos, floor, hit_obj, hit_sim)) = input.world_click {
            if !self.started {
                self.start_demo();
            }
            self.open_pie_menu_at(screen_pos, world_pos, floor, hit_obj, hit_sim);
            events.sounds.push(ui_click_sound(1.12));
        }

        // ── 2. Free Decoupled Isometric Camera Pan / Orbit / Zoom ───────────────────────
        let pan_len = input.cam_pan.length();
        if pan_len > 1e-4 {
            let pan_norm = if pan_len > 1.0 {
                input.cam_pan / pan_len
            } else {
                input.cam_pan
            };
            let yaw_r = self.cam_yaw_smooth.to_radians();
            let fwd_xz = Vec2::new(-yaw_r.sin(), yaw_r.cos());
            let right_xz = Vec2::new(-yaw_r.cos(), -yaw_r.sin());
            let pan_speed = (self.cam_distance_smooth * 0.72).clamp(9.0, 26.0);
            let move_xz = (right_xz * pan_norm.x + fwd_xz * pan_norm.y) * pan_speed * dt;

            let ox = self.origin.x as f32;
            let oz = self.origin.z as f32;
            self.cam_target_focus.x =
                (self.cam_target_focus.x + move_xz.x).clamp(ox - CAM_PAN_LIMIT, ox + CAM_PAN_LIMIT);
            self.cam_target_focus.z =
                (self.cam_target_focus.z + move_xz.y).clamp(oz - CAM_PAN_LIMIT, oz + CAM_PAN_LIMIT);
        }
        self.cam_target_focus.y = self.focus_y_for_floor(self.floor_view);

        if input.cam_orbit_delta.x.abs() > 1e-5 {
            self.cam_yaw_deg = wrap_angle_deg(self.cam_yaw_deg + input.cam_orbit_delta.x);
        }
        if input.cam_orbit_delta.y.abs() > 1e-5 {
            self.cam_pitch_deg = (self.cam_pitch_deg + input.cam_orbit_delta.y).clamp(24.0, 64.0);
        }
        if input.zoom_delta.abs() > 1e-5 {
            self.cam_distance = (self.cam_distance - input.zoom_delta * 1.8).clamp(10.0, 48.0);
        }

        let cam_alpha = 1.0 - (-12.0 * dt).exp();
        self.cam_focus = self.cam_focus.lerp(self.cam_target_focus, cam_alpha);
        self.cam_yaw_smooth = lerp_angle_deg(self.cam_yaw_smooth, self.cam_yaw_deg, cam_alpha);
        self.cam_pitch_smooth += (self.cam_pitch_deg - self.cam_pitch_smooth) * cam_alpha;
        self.cam_distance_smooth += (self.cam_distance - self.cam_distance_smooth) * cam_alpha;

        // Automatically emit incremental Horizon block edits whenever camera orbit crosses a
        // cutaway quadrant boundary in `Cutaway` mode!
        self.sync_cutaway_blocks(&mut events);

        // Animate Pie Menu spring pop, walk destination ring, toast banner, and world particles
        if let Some(pie) = &mut self.pie_menu {
            pie.open_anim_t = (pie.open_anim_t + dt * 5.5).min(1.0);
        }
        if let Some((_, age)) = &mut self.walk_marker {
            *age += dt;
            if *age > 2.2 {
                self.walk_marker = None;
            }
        }
        if let Some((_, rem)) = &mut self.toast_banner {
            *rem -= dt;
            if *rem <= 0.0 {
                self.toast_banner = None;
            }
        }
        self.tick_particles(dt);

        // ── 3. Life Simulation Clock, Needs, Movement, Interactions & Autonomy ──────────
        let sim_dt = if self.started {
            dt * self.speed.multiplier()
        } else {
            0.0
        };

        if sim_dt > 0.0 {
            // Advance Sims clock (~1.0 sim-minute per real second at 1x)
            self.sim_time_minutes += sim_dt;
            while self.sim_time_minutes >= 1440.0 {
                self.sim_time_minutes -= 1440.0;
                self.sim_day_index = (self.sim_day_index + 1) % 7;
            }

            // Advance active visual timers on interactive appliances
            for obj in &mut self.objects {
                if obj.active_visual {
                    obj.active_timer += sim_dt;
                }
            }

            let sim_count = self.sims.len();
            for idx in 0..sim_count {
                self.step_sim(idx, sim_dt, &mut events);
            }
        }

        events
    }

    /// Formats the in-game suburban household clock (e.g. `"MON 9:15 AM"`).
    pub fn format_sim_clock(&self) -> String {
        const DAYS: [&str; 7] = ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"];
        let day = DAYS[(self.sim_day_index as usize) % 7];
        let total_mins = (self.sim_time_minutes.max(0.0).floor() as u32) % 1440;
        let hour24 = total_mins / 60;
        let min = total_mins % 60;
        let suffix = if hour24 < 12 { "AM" } else { "PM" };
        let hour12 = match hour24 % 12 {
            0 => 12,
            h => h,
        };
        format!("{day} {hour12}:{min:02} {suffix}")
    }

    fn focus_y_for_floor(&self, floor: SimsFloorView) -> f32 {
        let base = self.origin.y as f32;
        match floor {
            SimsFloorView::Floor1 => base + 1.8,
            SimsFloorView::Floor2 => base + 6.8,
            SimsFloorView::Roof => base + 7.8,
        }
    }

    fn sync_cutaway_blocks(&mut self, events: &mut SimsStepEvents) {
        let quad = cutaway_quadrant_for_yaw(self.cam_yaw_smooth);
        let desired_key = (self.floor_view, self.wall_mode, quad);
        let floor_or_mode_changed = desired_key.0 != self.applied_cutaway_key.0
            || desired_key.1 != self.applied_cutaway_key.1;
        let cutaway_quad_changed =
            self.wall_mode == SimsWallMode::Cutaway && desired_key.2 != self.applied_cutaway_key.2;

        if floor_or_mode_changed || cutaway_quad_changed {
            let delta = compute_cutaway_delta(
                &self.house_blueprint,
                &mut self.active_visible_blocks,
                self.floor_view,
                self.wall_mode,
                self.cam_yaw_smooth,
            );
            events.block_edits.extend(delta);
            self.applied_cutaway_key = desired_key;
        }
    }

    fn step_sim(&mut self, idx: usize, sim_dt: f32, events: &mut SimsStepEvents) {
        // 1. Gentle Need decay & Moodlet expiry
        let decay_scale = self.config.need_decay_scale.clamp(0.0, 4.0);
        {
            let sim = &mut self.sims[idx];
            sim.needs.add(SimNeedKind::Bladder, -0.42 * decay_scale * sim_dt);
            sim.needs.add(SimNeedKind::Hunger, -0.35 * decay_scale * sim_dt);
            sim.needs.add(SimNeedKind::Energy, -0.24 * decay_scale * sim_dt);
            sim.needs.add(SimNeedKind::Fun, -0.30 * decay_scale * sim_dt);
            sim.needs.add(SimNeedKind::Social, -0.22 * decay_scale * sim_dt);
            sim.needs.add(SimNeedKind::Hygiene, -0.26 * decay_scale * sim_dt);

            for m in &mut sim.moodlets {
                m.remaining_s -= sim_dt;
            }
            sim.moodlets.retain(|m| m.remaining_s > 0.0);

            if let Some((_, rem)) = &mut sim.speech_bubble {
                *rem -= sim_dt;
                if *rem <= 0.0 {
                    sim.speech_bubble = None;
                }
            }
        }

        // 2. Active Queue Execution (Approaching -> Entering -> Performing -> Exiting)
        if !self.sims[idx].queue.is_empty() {
            let phase = self.sims[idx].queue[0].phase;
            match phase {
                SimActionPhase::Approaching => {
                    let is_jog = self.sims[idx].queue[0].jog;
                    let reached = self.advance_sim_path(idx, sim_dt, is_jog);
                    if reached {
                        self.on_sim_arrived_at_approach(idx, events);
                    }
                }
                SimActionPhase::Entering => {
                    self.advance_sim_entering(idx, sim_dt, events);
                }
                SimActionPhase::Performing => {
                    self.advance_sim_active_interaction(idx, sim_dt, events);
                }
                SimActionPhase::Exiting => {
                    self.advance_sim_exiting(idx, sim_dt);
                }
            }
        } else if let Some(partner_idx) = self.sims[idx].social_partner_idx {
            // Synchronized social partner: wait politely facing the initiator and preserve
            // the partner's Chatting/Listening pose while conversation is active!
            match self.active_social_phase_with(partner_idx, idx) {
                Some(SimActionPhase::Performing) => {
                    let other_pos = self.sims[partner_idx].pos;
                    let my_pos = self.sims[idx].pos;
                    let dx = other_pos.x - my_pos.x;
                    let dz = other_pos.z - my_pos.z;
                    if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
                        self.sims[idx].yaw_deg = minecraft_yaw_from_dir(dx, dz);
                    }
                    self.sims[idx].privacy_mosaic = false;
                }
                Some(_) => {
                    let other_pos = self.sims[partner_idx].pos;
                    let my_pos = self.sims[idx].pos;
                    let dx = other_pos.x - my_pos.x;
                    let dz = other_pos.z - my_pos.z;
                    if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
                        let desired_yaw = minecraft_yaw_from_dir(dx, dz);
                        let turn_alpha = (sim_dt * 10.0).clamp(0.0, 1.0);
                        self.sims[idx].yaw_deg =
                            lerp_angle_deg(self.sims[idx].yaw_deg, desired_yaw, turn_alpha);
                    }
                    self.sims[idx].pose = SimPoseKind::Idle;
                    self.sims[idx].privacy_mosaic = false;
                    self.sims[idx].social_speaking = false;
                }
                None => {
                    // Partner is no longer socially engaged with us — release cleanly!
                    self.sims[idx].social_partner_idx = None;
                    self.sims[idx].social_speaking = false;
                    self.sims[idx].pose = SimPoseKind::Idle;
                    self.sims[idx].privacy_mosaic = false;
                }
            }
        } else {
            // Idle breathing & subtle non-selected Sim household autonomy
            self.sims[idx].pose = SimPoseKind::Idle;
            self.sims[idx].transition_blend = 0.0;
            self.sims[idx].transition_exiting = false;
            self.sims[idx].social_speaking = false;
            self.sims[idx].privacy_mosaic = false;
            if self.config.autonomy_enabled && idx != self.selected_sim_idx {
                self.sims[idx].autonomy_cooldown -= sim_dt;
                if self.sims[idx].autonomy_cooldown <= 0.0 {
                    self.sims[idx].autonomy_cooldown = 7.5;
                    self.schedule_autonomous_action(idx);
                }
            }
        }

        // 3. Recompute dynamic Sim emotion from Needs + Moodlets
        recompute_sim_emotion(&mut self.sims[idx]);
    }

    fn begin_front_queued_action(&mut self, sim_idx: usize) {
        let Some((kind, target_sim_idx, mut approach_pos, mut target_floor)) = self.sims[sim_idx]
            .queue
            .first()
            .map(|f| (f.kind, f.target_sim_idx, f.approach_pos, f.target_floor))
        else {
            return;
        };

        let nav_grid = self.build_nav_grid();
        if kind.is_social()
            && let Some(partner_idx) = target_sim_idx
            && partner_idx < self.sims.len()
            && partner_idx != sim_idx
        {
            self.alert_social_partner(sim_idx, partner_idx);
            // Recompute fresh collision-free approach spot in front of partner's current position
            let (spot, floor) = self.compute_social_approach_pos(&nav_grid, sim_idx, partner_idx);
            approach_pos = spot;
            target_floor = floor;
            if let Some(front) = self.sims[sim_idx].queue.first_mut() {
                front.approach_pos = spot;
                front.target_pos = spot;
                front.target_floor = floor;
            }
        }

        let start_pos = self.sims[sim_idx].pos;
        let start_floor = self.sims[sim_idx].floor;

        let path = nav_grid.find_multi_floor_path(start_pos, start_floor, approach_pos, target_floor);
        let sim = &mut self.sims[sim_idx];
        sim.path = path;
        sim.privacy_mosaic = false;
        sim.transition_blend = 0.0;
        sim.transition_exiting = false;
        if let Some(front) = sim.queue.first_mut() {
            front.phase = SimActionPhase::Approaching;
            front.phase_t = 0.0;
            front.arrived = false;
        }
        if sim.path.is_empty() {
            sim.pose = SimPoseKind::Idle;
        }
    }

    fn advance_sim_path(&mut self, sim_idx: usize, sim_dt: f32, jog: bool) -> bool {
        let speed = if jog { SIM_JOG_SPEED } else { SIM_WALK_SPEED };
        let mut step_dist = speed * sim_dt;
        let y1 = (self.origin.y + SIMS_FLOOR1_Y_OFFSET) as f32;
        let y2 = (self.origin.y + SIMS_FLOOR2_Y_OFFSET) as f32;
        let floor2_threshold = y1 + 2.6;

        let partner_idx = self.sims[sim_idx].social_partner_idx;
        let other_sims: Vec<(usize, Vec3, u8)> = self
            .sims
            .iter()
            .enumerate()
            .filter(|&(j, _)| j != sim_idx)
            .map(|(j, s)| (j, s.pos, s.floor))
            .collect();

        let (reached, cur_pos, cur_floor, is_flat) = {
            let sim = &mut self.sims[sim_idx];
            while step_dist > 1e-4 {
                let Some(&next_wp) = sim.path.first() else {
                    break;
                };
                let to_wp = next_wp - sim.pos;
                let dist = to_wp.length();
                if dist <= step_dist.max(0.06) {
                    sim.pos = next_wp;
                    sim.path.remove(0);
                    step_dist = (step_dist - dist).max(0.0);
                    if to_wp.x.abs() > 1e-4 || to_wp.z.abs() > 1e-4 {
                        sim.yaw_deg = minecraft_yaw_from_dir(to_wp.x, to_wp.z);
                    }
                } else {
                    let dir = to_wp / dist;
                    sim.pos += dir * step_dist;
                    if dir.x.abs() > 1e-4 || dir.z.abs() > 1e-4 {
                        let target_yaw = minecraft_yaw_from_dir(dir.x, dir.z);
                        let turn_alpha = (sim_dt * 12.0).clamp(0.0, 1.0);
                        sim.yaw_deg = lerp_angle_deg(sim.yaw_deg, target_yaw, turn_alpha);
                    }
                    step_dist = 0.0;
                }
            }

            sim.floor = if sim.pos.y >= floor2_threshold { 2 } else { 1 };
            sim.walk_cycle += sim_dt * if jog { 11.5 } else { 7.5 };
            sim.pose = if jog {
                SimPoseKind::Jogging
            } else {
                SimPoseKind::Walking
            };
            let flat = (sim.pos.y - y1).abs() < 0.25 || (sim.pos.y - y2).abs() < 0.25;
            (sim.path.is_empty(), sim.pos, sim.floor, flat)
        };

        // Gentle live Sim-vs-Sim collision avoidance while walking on flat floors (never pushing
        // into walls or furniture!)
        if !reached && is_flat {
            let mut push = Vec3::ZERO;
            for (j, other_pos, other_floor) in other_sims {
                if other_floor != cur_floor || (other_pos.y - cur_pos.y).abs() > 0.5 {
                    continue;
                }
                if Some(j) == partner_idx {
                    continue;
                }
                let diff = Vec3::new(cur_pos.x - other_pos.x, 0.0, cur_pos.z - other_pos.z);
                let dist = diff.length();
                if dist > 1e-4 && dist < 0.85 {
                    let strength = (0.85 - dist) / 0.85;
                    push += (diff / dist) * (strength * 1.45 * sim_dt);
                }
            }
            if push.length_squared() > 1e-6 {
                let candidate = cur_pos + push;
                let nav_grid = self.build_nav_grid();
                if nav_grid.is_point_walkable(candidate, cur_floor) {
                    self.sims[sim_idx].pos = candidate;
                }
            }
        }

        reached
    }

    fn resolve_target_yaw(&self, sim_idx: usize) -> f32 {
        let Some(front) = self.sims[sim_idx].queue.first() else {
            return self.sims[sim_idx].yaw_deg;
        };
        if let Some(oid) = front.target_object_id
            && let Some(obj) = self.objects.iter().find(|o| o.id == oid)
        {
            return obj.interact_yaw_deg;
        }
        if let Some(tidx) = front.target_sim_idx
            && let Some(other) = self.sims.get(tidx)
        {
            let p = self.sims[sim_idx].pos;
            let dx = other.pos.x - p.x;
            let dz = other.pos.z - p.z;
            if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
                return minecraft_yaw_from_dir(dx, dz);
            }
        }
        self.sims[sim_idx].yaw_deg
    }

    fn on_sim_arrived_at_approach(&mut self, sim_idx: usize, events: &mut SimsStepEvents) {
        let Some((kind, duration, target_floor)) = self.sims[sim_idx]
            .queue
            .first()
            .map(|f| (f.kind, f.duration_s, f.target_floor))
        else {
            return;
        };

        // Movement-only actions complete immediately upon reaching destination!
        if duration <= 0.01 {
            self.sims[sim_idx].queue.remove(0);
            self.sims[sim_idx].pose = SimPoseKind::Idle;
            self.sims[sim_idx].transition_blend = 0.0;
            self.sims[sim_idx].transition_exiting = false;
            if !self.sims[sim_idx].queue.is_empty() {
                self.begin_front_queued_action(sim_idx);
            }
            return;
        }

        self.sims[sim_idx].floor = target_floor;

        if kind.is_lying_pose() {
            let front = &mut self.sims[sim_idx].queue[0];
            front.phase = SimActionPhase::Entering;
            front.phase_t = 0.0;
            front.phase_duration_s = BED_ENTER_DURATION_S;
            front.arrived = false;

            let sim = &mut self.sims[sim_idx];
            sim.pose = SimPoseKind::TransitionBed;
            sim.transition_blend = 0.0;
            sim.transition_exiting = false;
            sim.privacy_mosaic = false;
        } else if kind.is_seated_pose() {
            let front = &mut self.sims[sim_idx].queue[0];
            front.phase = SimActionPhase::Entering;
            front.phase_t = 0.0;
            front.phase_duration_s = SEAT_TRANSITION_DURATION_S;
            front.arrived = false;

            let sim = &mut self.sims[sim_idx];
            sim.pose = SimPoseKind::TransitionSeat;
            sim.transition_blend = 0.0;
            sim.transition_exiting = false;
            sim.privacy_mosaic = false;
        } else {
            self.on_sim_enter_performing(sim_idx, events);
        }
    }

    fn advance_sim_entering(&mut self, sim_idx: usize, sim_dt: f32, events: &mut SimsStepEvents) {
        let target_yaw = self.resolve_target_yaw(sim_idx);
        let (kind, approach_pos, target_pos, phase_t) = {
            let front = &mut self.sims[sim_idx].queue[0];
            let dur = front.phase_duration_s.max(0.05);
            front.phase_t = (front.phase_t + sim_dt / dur).min(1.0);
            (front.kind, front.approach_pos, front.target_pos, front.phase_t)
        };

        let s = smoothstep01(phase_t);
        {
            let sim = &mut self.sims[sim_idx];
            sim.pos = approach_pos.lerp(target_pos, s);
            sim.yaw_deg = lerp_angle_deg(sim.yaw_deg, target_yaw, (sim_dt * 11.0).clamp(0.0, 1.0));
            sim.transition_blend = phase_t;
            sim.transition_exiting = false;
            sim.privacy_mosaic = false;
            sim.pose = if kind.is_lying_pose() {
                SimPoseKind::TransitionBed
            } else {
                SimPoseKind::TransitionSeat
            };
        }

        if phase_t >= 1.0 {
            self.sims[sim_idx].pos = target_pos;
            self.sims[sim_idx].yaw_deg = target_yaw;
            self.sims[sim_idx].transition_blend = 1.0;
            self.on_sim_enter_performing(sim_idx, events);
        }
    }

    fn advance_sim_exiting(&mut self, sim_idx: usize, sim_dt: f32) {
        let (kind, approach_pos, target_pos, phase_t) = {
            let front = &mut self.sims[sim_idx].queue[0];
            let dur = front.phase_duration_s.max(0.05);
            front.phase_t = (front.phase_t + sim_dt / dur).min(1.0);
            (front.kind, front.approach_pos, front.target_pos, front.phase_t)
        };

        let blend = (1.0 - phase_t).clamp(0.0, 1.0);
        // For Bed exit, reach `approach_pos` by `phase_t = 0.78` (`blend = 0.22`) so the classic
        // Sims overhead morning stretch plays cleanly while standing upright beside the bed!
        let pos_frac = if kind.is_lying_pose() {
            smoothstep01((phase_t / 0.78).clamp(0.0, 1.0))
        } else {
            smoothstep01(phase_t)
        };

        {
            let sim = &mut self.sims[sim_idx];
            sim.pos = target_pos.lerp(approach_pos, pos_frac);
            sim.transition_blend = blend;
            sim.transition_exiting = true;
            sim.privacy_mosaic = false;
            sim.pose = if kind.is_lying_pose() {
                SimPoseKind::TransitionBed
            } else {
                SimPoseKind::TransitionSeat
            };
        }

        if phase_t >= 1.0 {
            self.sims[sim_idx].queue.remove(0);
            let sim = &mut self.sims[sim_idx];
            sim.pos = approach_pos;
            sim.transition_blend = 0.0;
            sim.transition_exiting = false;
            sim.pose = SimPoseKind::Idle;
            sim.privacy_mosaic = false;
            if !self.sims[sim_idx].queue.is_empty() {
                self.begin_front_queued_action(sim_idx);
            }
        }
    }

    fn on_sim_enter_performing(&mut self, sim_idx: usize, events: &mut SimsStepEvents) {
        let Some((kind, obj_id, target_sim_idx, target_pos, target_floor)) = self.sims[sim_idx]
            .queue
            .first_mut()
            .map(|front| {
                front.phase = SimActionPhase::Performing;
                front.phase_t = 1.0;
                front.arrived = true;
                (
                    front.kind,
                    front.target_object_id,
                    front.target_sim_idx,
                    front.target_pos,
                    front.target_floor,
                )
            })
        else {
            return;
        };

        self.sims[sim_idx].pos = target_pos;
        self.sims[sim_idx].floor = target_floor;
        self.sims[sim_idx].transition_exiting = false;
        self.sims[sim_idx].transition_blend = if kind.is_lying_pose() || kind.is_seated_pose() {
            1.0
        } else {
            0.0
        };

        // Snap Sim facing & activate visual state on target furniture
        let sim_pos = self.sims[sim_idx].pos;
        let mut toggled_lamp_state: Option<bool> = None;
        if let Some(oid) = obj_id
            && let Some(obj) = self.objects.iter_mut().find(|o| o.id == oid)
        {
            self.sims[sim_idx].yaw_deg = obj.interact_yaw_deg;
            self.sims[sim_idx].floor = obj.floor;
            if kind == SimsActionKind::ToggleLight {
                obj.active_visual = !obj.active_visual;
                obj.active_timer = 0.0;
                toggled_lamp_state = Some(obj.active_visual);
            } else if matches!(
                kind,
                SimsActionKind::WatchTv
                    | SimsActionKind::PlayConsoleGames
                    | SimsActionKind::UseComputer
                    | SimsActionKind::TakeShower
                    | SimsActionKind::GrabQuickMeal
                    | SimsActionKind::CookGourmetDinner
                    | SimsActionKind::GrillBurgers
                    | SimsActionKind::BrewEspresso
                    | SimsActionKind::AdmireCar
                    | SimsActionKind::WarmByFire
                    | SimsActionKind::WatchFish
                    | SimsActionKind::DanceToMusic
                    | SimsActionKind::DoLaundry
                    | SimsActionKind::WorkOut
            ) {
                obj.active_visual = true;
                obj.active_timer = 0.0;
            }
        } else if let Some(tidx) = target_sim_idx
            && tidx < self.sims.len()
            && tidx != sim_idx
        {
            let other_pos = self.sims[tidx].pos;
            let dx = other_pos.x - sim_pos.x;
            let dz = other_pos.z - sim_pos.z;
            self.sims[sim_idx].yaw_deg = minecraft_yaw_from_dir(dx, dz);
            if kind.is_social() {
                self.sims[sim_idx].social_partner_idx = Some(tidx);
                self.sims[sim_idx].social_speaking = true;
                let partner = &mut self.sims[tidx];
                partner.social_partner_idx = Some(sim_idx);
                partner.social_speaking = false;
                partner.yaw_deg = minecraft_yaw_from_dir(-dx, -dz);
                partner.pose = SimPoseKind::Listening;
            }
        }

        // If watching TV from the Sofa, also switch on the Living Room TV Stand!
        if matches!(
            kind,
            SimsActionKind::WatchTv | SimsActionKind::PlayConsoleGames
        ) && let Some(tv) = self
            .objects
            .iter_mut()
            .find(|o| o.kind == SimsPropKind::TvStand)
        {
            tv.active_visual = true;
            tv.active_timer = 0.0;
        }

        // Pose, Privacy Mosaic, Speech Bubble & Start Sound
        let sim = &mut self.sims[sim_idx];
        sim.privacy_mosaic = kind.requires_privacy_mosaic();
        sim.pose = pose_for_action(kind, 0.0);

        match kind {
            SimsActionKind::GrabQuickMeal => {
                sim.speech_bubble = Some(("Yum, time to eat!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.iron_door.open",
                    sim_pos,
                    0.55,
                    1.15,
                ));
            }
            SimsActionKind::CookGourmetDinner => {
                sim.speech_bubble = Some(("Sizzling grilled cheese!".to_owned(), 3.0));
                if self.simoleons >= 15 {
                    self.simoleons -= 15;
                }
                events.sounds.push(world_sound(
                    "minecraft:block.iron_door.open",
                    sim_pos,
                    0.45,
                    1.0,
                ));
            }
            SimsActionKind::BrewEspresso => {
                sim.speech_bubble = Some(("Mmm, fresh espresso!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.water.ambient",
                    sim_pos,
                    0.55,
                    1.32,
                ));
            }
            SimsActionKind::ReadBook => {
                sim.speech_bubble = Some(("Time for a great chapter!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:item.book.page_turn",
                    sim_pos,
                    0.65,
                    1.05,
                ));
            }
            SimsActionKind::AdmireMirror => {
                sim.speech_bubble = Some(("Looking sharp today!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:entity.villager.ambient",
                    sim_pos,
                    0.55,
                    1.18,
                ));
            }
            SimsActionKind::ViewArt => {
                sim.speech_bubble = Some(("Such lovely brushwork!".to_owned(), 2.8));
                events.sounds.push(ui_click_sound(1.14));
            }
            SimsActionKind::WaterPlant => {
                sim.speech_bubble = Some(("Grow big and leafy!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.water.ambient",
                    sim_pos,
                    0.55,
                    1.22,
                ));
            }
            SimsActionKind::ToggleLight => {
                let now_on = toggled_lamp_state.unwrap_or(true);
                sim.speech_bubble = Some((
                    if now_on {
                        "Cozy warm glow!".to_owned()
                    } else {
                        "Lights out!".to_owned()
                    },
                    2.0,
                ));
                events.sounds.push(world_sound(
                    "minecraft:block.lever.click",
                    sim_pos,
                    0.65,
                    if now_on { 1.18 } else { 0.85 },
                ));
                self.spawn_callout(
                    sim_pos + Vec3::Y * 2.1,
                    if now_on { "Light ON" } else { "Light OFF" },
                    if now_on {
                        [255, 224, 118, 255]
                    } else {
                        [180, 194, 214, 255]
                    },
                );
            }
            SimsActionKind::AdmireCar => {
                sim.speech_bubble = Some(("Beep beep! Clean ride!".to_owned(), 3.0));
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.pling",
                    sim_pos,
                    0.72,
                    0.85,
                ));
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.pling",
                    sim_pos,
                    0.68,
                    1.06,
                ));
            }
            SimsActionKind::TakeOutTrash => {
                sim.speech_bubble = Some(("Keeping the yard spotless!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.wooden_trapdoor.open",
                    sim_pos,
                    0.60,
                    0.95,
                ));
            }
            SimsActionKind::TakeShower | SimsActionKind::WashHands => {
                events.sounds.push(world_sound(
                    "minecraft:block.water.ambient",
                    sim_pos,
                    0.65,
                    1.08,
                ));
            }
            SimsActionKind::ChatWithSim => {
                sim.speech_bubble = Some(("Sul sul! How's the house?".to_owned(), 2.2));
                events.sounds.push(world_sound(
                    "minecraft:entity.villager.ambient",
                    sim_pos,
                    0.65,
                    1.08,
                ));
            }
            SimsActionKind::TellJoke => {
                sim.speech_bubble = Some(("Why did the Creeper cross the lawn?".to_owned(), 2.2));
                events.sounds.push(world_sound(
                    "minecraft:entity.villager.ambient",
                    sim_pos,
                    0.68,
                    1.24,
                ));
            }
            SimsActionKind::UseComputer => {
                sim.speech_bubble = Some(("Building in BlockCraft!".to_owned(), 2.8));
                events.sounds.push(ui_click_sound(1.2));
            }
            SimsActionKind::WatchTv | SimsActionKind::PlayConsoleGames => {
                sim.speech_bubble = Some(("This show is hilarious!".to_owned(), 2.8));
                events.sounds.push(ui_click_sound(1.16));
            }
            SimsActionKind::GrillBurgers => {
                sim.speech_bubble = Some(("Smells amazing out here!".to_owned(), 3.0));
                events.sounds.push(world_sound(
                    "minecraft:entity.generic.eat",
                    sim_pos,
                    0.50,
                    0.92,
                ));
            }
            SimsActionKind::SleepInBed | SimsActionKind::TakeNap => {
                sim.speech_bubble = Some(("Zzz...".to_owned(), 2.6));
            }
            // ── V3 Iconic The Sims Interactions ─────────────────────────────────────
            SimsActionKind::WarmByFire => {
                sim.speech_bubble = Some(("Ahhh, so cozy by the hearth!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.campfire.crackle",
                    sim_pos,
                    0.68,
                    1.0,
                ));
            }
            SimsActionKind::PlayPiano => {
                sim.speech_bubble = Some(("Time for a little melody!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.harp",
                    sim_pos,
                    0.70,
                    1.0,
                ));
            }
            SimsActionKind::PlayChess => {
                sim.speech_bubble = Some(("Checkmate in three moves...".to_owned(), 2.8));
                events.sounds.push(ui_click_sound(1.22));
            }
            SimsActionKind::PaintCanvas => {
                sim.speech_bubble = Some(("Happy little suburban trees!".to_owned(), 3.0));
                events.sounds.push(ui_click_sound(1.14));
            }
            SimsActionKind::WatchFish => {
                sim.speech_bubble = Some(("Such vibrant reef fish!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.water.ambient",
                    sim_pos,
                    0.55,
                    1.26,
                ));
            }
            SimsActionKind::WindClock => {
                sim.speech_bubble = Some(("Right on suburban time!".to_owned(), 2.6));
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.bell",
                    sim_pos,
                    0.68,
                    0.85,
                ));
            }
            SimsActionKind::DanceToMusic => {
                sim.speech_bubble = Some(("Ooh, this is my jam!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.bass",
                    sim_pos,
                    0.68,
                    1.0,
                ));
            }
            SimsActionKind::DoLaundry => {
                sim.speech_bubble = Some(("Fresh meadow-scent linens!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:block.water.ambient",
                    sim_pos,
                    0.58,
                    1.12,
                ));
            }
            SimsActionKind::WorkOut => {
                sim.speech_bubble = Some(("Feel the burn! Go, go, go!".to_owned(), 2.8));
                events.sounds.push(ui_click_sound(1.26));
            }
            SimsActionKind::AdmirePetCorner => {
                sim.speech_bubble = Some(("Coziest little cat tower ever!".to_owned(), 2.8));
                events.sounds.push(world_sound(
                    "minecraft:entity.cat.ambient",
                    sim_pos,
                    0.62,
                    1.08,
                ));
            }
            _ => {}
        }
    }

    fn advance_sim_active_interaction(
        &mut self,
        sim_idx: usize,
        sim_dt: f32,
        events: &mut SimsStepEvents,
    ) {
        let (kind, prev_elapsed, new_elapsed, duration, obj_id, target_sim_idx, approach_pos) = {
            let front = &mut self.sims[sim_idx].queue[0];
            let prev = front.elapsed_s;
            front.elapsed_s += sim_dt;
            (
                front.kind,
                prev,
                front.elapsed_s,
                front.duration_s.max(0.1),
                front.target_object_id,
                front.target_sim_idx,
                front.approach_pos,
            )
        };

        let frac = (sim_dt / duration).min(1.0);
        let progress = (new_elapsed / duration).clamp(0.0, 1.0);
        let sim_pos = self.sims[sim_idx].pos;
        self.sims[sim_idx].privacy_mosaic = kind.requires_privacy_mosaic();

        // Gradual Need replenishment throughout the interaction
        apply_action_need_delta(&mut self.sims[sim_idx].needs, kind, frac);

        // Synchronized Two-Sim Social Interactions (`ChatWithSim` & `TellJoke`)
        if kind.is_social()
            && let Some(tidx) = target_sim_idx
            && tidx < self.sims.len()
            && tidx != sim_idx
        {
            let partner_pos = self.sims[tidx].pos;
            let dx = partner_pos.x - sim_pos.x;
            let dz = partner_pos.z - sim_pos.z;
            if dx.abs() > 1e-4 || dz.abs() > 1e-4 {
                self.sims[sim_idx].yaw_deg = minecraft_yaw_from_dir(dx, dz);
                self.sims[tidx].yaw_deg = minecraft_yaw_from_dir(-dx, -dz);
            }

            let prev_turn = (prev_elapsed / SOCIAL_TURN_PERIOD_S) as u32;
            let curr_turn = (new_elapsed / SOCIAL_TURN_PERIOD_S) as u32;
            let turn_parity = curr_turn % 2;

            self.sims[sim_idx].social_partner_idx = Some(tidx);
            self.sims[tidx].social_partner_idx = Some(sim_idx);

            if turn_parity == 0 {
                self.sims[sim_idx].pose = SimPoseKind::Chatting;
                self.sims[sim_idx].social_speaking = true;
                self.sims[tidx].pose = SimPoseKind::Listening;
                self.sims[tidx].social_speaking = false;
            } else {
                self.sims[sim_idx].pose = SimPoseKind::Listening;
                self.sims[sim_idx].social_speaking = false;
                self.sims[tidx].pose = SimPoseKind::Chatting;
                self.sims[tidx].social_speaking = true;
            }

            // Trigger lively conversational reply/follow-up bubble on turn switches!
            if curr_turn != prev_turn {
                if turn_parity == 1 {
                    let reply = if kind == SimsActionKind::TellJoke {
                        "Haha, good one!"
                    } else {
                        "Love the new fireplace!"
                    };
                    self.sims[tidx].speech_bubble = Some((reply.to_owned(), 2.2));
                    events.sounds.push(world_sound(
                        "minecraft:entity.villager.ambient",
                        partner_pos,
                        0.62,
                        1.18,
                    ));
                } else {
                    let followup = if kind == SimsActionKind::TellJoke {
                        "Hehe, gets me every time!"
                    } else {
                        "Let's play chess upstairs later!"
                    };
                    self.sims[sim_idx].speech_bubble = Some((followup.to_owned(), 2.2));
                    events.sounds.push(world_sound(
                        "minecraft:entity.villager.ambient",
                        sim_pos,
                        0.60,
                        1.06,
                    ));
                }
            }

            // BOTH Sims gain +Social & +Fun!
            let (partner_soc, partner_fun) = if kind == SimsActionKind::TellJoke {
                (44.0, 42.0)
            } else {
                (50.0, 18.0)
            };
            self.sims[tidx].needs.add(SimNeedKind::Social, partner_soc * frac);
            self.sims[tidx].needs.add(SimNeedKind::Fun, partner_fun * frac);
        } else {
            self.sims[sim_idx].pose = pose_for_action(kind, progress);
        }

        // Periodic thematic world-space particles (`Zzz`, `++`, musical notes, steam, embers, etc.)
        let prev_beat = (prev_elapsed / 1.1).floor() as i32;
        let curr_beat = (new_elapsed / 1.1).floor() as i32;
        if curr_beat > prev_beat {
            if kind.is_social()
                && let Some(tidx) = target_sim_idx
                && tidx < self.sims.len()
                && tidx != sim_idx
            {
                let midpoint = (sim_pos + self.sims[tidx].pos) * 0.5 + Vec3::Y * 2.15;
                self.spawn_callout(midpoint, "++", [56, 238, 114, 255]);
            } else {
                self.spawn_interaction_particles(kind, sim_pos);
            }

            if matches!(
                kind,
                SimsActionKind::GrabQuickMeal
                    | SimsActionKind::CookGourmetDinner
                    | SimsActionKind::GrillBurgers
            ) && progress > 0.45
            {
                events.sounds.push(world_sound(
                    "minecraft:entity.generic.eat",
                    sim_pos,
                    0.55,
                    1.05,
                ));
            } else if kind == SimsActionKind::BrewEspresso && progress > 0.35 {
                events.sounds.push(world_sound(
                    "minecraft:entity.generic.drink",
                    sim_pos,
                    0.52,
                    1.08,
                ));
            } else if kind == SimsActionKind::ReadBook {
                events.sounds.push(world_sound(
                    "minecraft:item.book.page_turn",
                    sim_pos,
                    0.45,
                    1.02,
                ));
            } else if kind == SimsActionKind::PlayPiano {
                const HARP_SCALE: [f32; 6] = [0.79, 0.89, 1.0, 1.19, 1.33, 1.50];
                let pitch = HARP_SCALE[(curr_beat.unsigned_abs() as usize) % HARP_SCALE.len()];
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.harp",
                    sim_pos,
                    0.66,
                    pitch,
                ));
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.harp",
                    sim_pos,
                    0.50,
                    (pitch * 1.25).min(2.0),
                ));
            } else if kind == SimsActionKind::DanceToMusic {
                let pitch = if curr_beat % 2 == 0 { 1.0 } else { 1.26 };
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.pling",
                    sim_pos,
                    0.58,
                    pitch,
                ));
            } else if kind == SimsActionKind::PlayChess {
                events.sounds.push(ui_click_sound(1.24));
            } else if kind == SimsActionKind::WarmByFire {
                events.sounds.push(world_sound(
                    "minecraft:block.campfire.crackle",
                    sim_pos,
                    0.55,
                    1.02,
                ));
            }
        }

        // Completion!
        if new_elapsed >= duration {
            if let Some(oid) = obj_id
                && let Some(obj) = self.objects.iter_mut().find(|o| o.id == oid)
                && !is_persistent_visual_prop(obj.kind)
            {
                obj.active_visual = false;
            }
            if matches!(
                kind,
                SimsActionKind::WatchTv | SimsActionKind::PlayConsoleGames
            ) && let Some(tv) = self
                .objects
                .iter_mut()
                .find(|o| o.kind == SimsPropKind::TvStand)
            {
                tv.active_visual = false;
            }

            if kind.is_social()
                && let Some(tidx) = target_sim_idx
                && tidx < self.sims.len()
                && tidx != sim_idx
            {
                let (title, emo) = if kind == SimsActionKind::TellJoke {
                    ("Hilarious Joke", SimEmotion::Playful)
                } else {
                    ("Great Conversation", SimEmotion::Happy)
                };
                upsert_moodlet(&mut self.sims[tidx].moodlets, title, emo, 2, 180.0);
                self.release_social_partner(sim_idx);
            }

            self.on_action_completed(sim_idx, kind, sim_pos, events);

            // Smooth `Exiting` transition for lying (Bed) & seated (Sofa, Chair, Piano, Chess, etc.)!
            if kind.is_lying_pose() {
                let front = &mut self.sims[sim_idx].queue[0];
                front.phase = SimActionPhase::Exiting;
                front.phase_t = 0.0;
                front.phase_duration_s = BED_EXIT_DURATION_S;
                let sim = &mut self.sims[sim_idx];
                sim.pose = SimPoseKind::TransitionBed;
                sim.transition_blend = 1.0;
                sim.transition_exiting = true;
                sim.privacy_mosaic = false;
            } else if kind.is_seated_pose() {
                let front = &mut self.sims[sim_idx].queue[0];
                front.phase = SimActionPhase::Exiting;
                front.phase_t = 0.0;
                front.phase_duration_s = SEAT_TRANSITION_DURATION_S;
                let sim = &mut self.sims[sim_idx];
                sim.pose = SimPoseKind::TransitionSeat;
                sim.transition_blend = 1.0;
                sim.transition_exiting = true;
                sim.privacy_mosaic = false;
            } else {
                self.sims[sim_idx].queue.remove(0);
                let sim = &mut self.sims[sim_idx];
                sim.pos = approach_pos;
                sim.privacy_mosaic = false;
                sim.pose = SimPoseKind::Idle;
                sim.transition_blend = 0.0;
                sim.transition_exiting = false;
                if !self.sims[sim_idx].queue.is_empty() {
                    self.begin_front_queued_action(sim_idx);
                }
            }
        }
    }

    fn on_action_completed(
        &mut self,
        sim_idx: usize,
        kind: SimsActionKind,
        pos: Vec3,
        events: &mut SimsStepEvents,
    ) {
        match kind {
            SimsActionKind::UseToilet => {
                events.sounds.push(world_sound(
                    "minecraft:item.bucket.empty",
                    pos,
                    0.65,
                    1.2,
                ));
                self.sims[sim_idx].speech_bubble = Some(("Much better!".to_owned(), 2.2));
            }
            SimsActionKind::TakeShower => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Fresh Shower",
                    SimEmotion::Energized,
                    2,
                    180.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.55,
                    1.15,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Hygiene", [72, 206, 255, 255]);
            }
            SimsActionKind::WashHands => {
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Hygiene", [96, 218, 255, 255]);
            }
            SimsActionKind::CookGourmetDinner => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Home-Cooked Meal",
                    SimEmotion::Happy,
                    2,
                    210.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.6,
                    1.08,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Hunger", [86, 224, 114, 255]);
            }
            SimsActionKind::GrillBurgers => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Backyard Grillmaster",
                    SimEmotion::Happy,
                    3,
                    220.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.65,
                    1.12,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+BBQ!", [255, 168, 64, 255]);
            }
            SimsActionKind::SleepInBed => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Well Rested",
                    SimEmotion::Energized,
                    2,
                    240.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.6,
                    1.0,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "Well Rested!", [138, 232, 74, 255]);
            }
            SimsActionKind::TakeNap => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Power Nap",
                    SimEmotion::Happy,
                    1,
                    140.0,
                );
            }
            SimsActionKind::BrewEspresso => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Caffeinated",
                    SimEmotion::Energized,
                    2,
                    200.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.6,
                    1.24,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+28 Energy!", [152, 232, 68, 255]);
            }
            SimsActionKind::ReadBook => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Great Read",
                    SimEmotion::Inspired,
                    2,
                    200.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.58,
                    1.22,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Inspired", [64, 212, 240, 255]);
            }
            SimsActionKind::AdmireMirror => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Looking Sharp",
                    SimEmotion::Playful,
                    2,
                    180.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.55,
                    1.18,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "Looking Sharp!", [218, 134, 255, 255]);
            }
            SimsActionKind::ViewArt => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Art Admirer",
                    SimEmotion::Inspired,
                    1,
                    150.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.5,
                    1.14,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Inspired", [72, 214, 245, 255]);
            }
            SimsActionKind::WaterPlant => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Green Thumb",
                    SimEmotion::Happy,
                    1,
                    160.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.52,
                    1.16,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Tended!", [78, 228, 122, 255]);
            }
            SimsActionKind::AdmireCar => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Suburban Pride",
                    SimEmotion::Happy,
                    2,
                    180.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.pling",
                    pos,
                    0.65,
                    1.12,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "Beep Beep!", [72, 228, 232, 255]);
            }
            SimsActionKind::TakeOutTrash => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Tidy Home",
                    SimEmotion::Happy,
                    1,
                    160.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:block.wooden_trapdoor.close",
                    pos,
                    0.6,
                    1.05,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Tidy Home", [112, 230, 152, 255]);
            }
            SimsActionKind::UseComputer => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Inspired Coder",
                    SimEmotion::Inspired,
                    2,
                    180.0,
                );
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Fun", [178, 128, 255, 255]);
            }
            SimsActionKind::WatchTv | SimsActionKind::PlayConsoleGames => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Fun Break",
                    SimEmotion::Playful,
                    2,
                    160.0,
                );
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Fun", [204, 118, 255, 255]);
            }
            SimsActionKind::CheckMail => {
                self.simoleons = self.simoleons.saturating_add(125);
                self.toast_banner = Some((
                    "Mailbox: Collected §125 Suburban Architecture Royalty Check!".to_owned(),
                    4.2,
                ));
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.7,
                    1.25,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+§125", [64, 224, 108, 255]);
            }
            SimsActionKind::ChatWithSim | SimsActionKind::TellJoke => {
                let (title, emo) = if kind == SimsActionKind::TellJoke {
                    ("Hilarious Joke", SimEmotion::Playful)
                } else {
                    ("Great Conversation", SimEmotion::Happy)
                };
                upsert_moodlet(&mut self.sims[sim_idx].moodlets, title, emo, 2, 180.0);
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.55,
                    1.18,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.2, "++ Social", [72, 232, 124, 255]);
            }
            // ── V3 Iconic The Sims Interactions Completion ──────────────────────────
            SimsActionKind::WarmByFire => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Cozy Hearth",
                    SimEmotion::Happy,
                    2,
                    180.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.55,
                    1.1,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Cozy!", [255, 174, 68, 255]);
            }
            SimsActionKind::PlayPiano => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Virtuoso Melody",
                    SimEmotion::Inspired,
                    2,
                    200.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.62,
                    1.22,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "♪ Virtuoso!", [112, 214, 255, 255]);
            }
            SimsActionKind::PlayChess => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Grandmaster Focus",
                    SimEmotion::Inspired,
                    2,
                    200.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.58,
                    1.18,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Logic!", [78, 214, 246, 255]);
            }
            SimsActionKind::PaintCanvas => {
                self.simoleons = self.simoleons.saturating_add(120);
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Masterpiece",
                    SimEmotion::Inspired,
                    2,
                    220.0,
                );
                self.toast_banner = Some((
                    "Artist Easel: Sold Framed Canvas Painting for +§120 Simoleons!".to_owned(),
                    4.2,
                ));
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.72,
                    1.28,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.15, "+§120 Masterpiece!", [68, 232, 118, 255]);
            }
            SimsActionKind::WatchFish => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Tranquil Reef",
                    SimEmotion::Happy,
                    1,
                    160.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.52,
                    1.14,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Tranquil", [74, 224, 255, 255]);
            }
            SimsActionKind::WindClock => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Right on Time",
                    SimEmotion::Happy,
                    1,
                    150.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:block.note_block.bell",
                    pos,
                    0.68,
                    1.0,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "Ding-Dong!", [255, 220, 102, 255]);
            }
            SimsActionKind::DanceToMusic => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Groovy Moves",
                    SimEmotion::Playful,
                    2,
                    190.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.62,
                    1.24,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.15, "♫ Groovy!", [224, 128, 255, 255]);
            }
            SimsActionKind::DoLaundry => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Fresh Linens",
                    SimEmotion::Happy,
                    2,
                    180.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.56,
                    1.16,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "+Fresh!", [124, 226, 255, 255]);
            }
            SimsActionKind::WorkOut => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Runner's High",
                    SimEmotion::Energized,
                    2,
                    220.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.experience_orb.pickup",
                    pos,
                    0.62,
                    1.22,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.15, "+Energized!", [154, 236, 68, 255]);
            }
            SimsActionKind::AdmirePetCorner => {
                upsert_moodlet(
                    &mut self.sims[sim_idx].moodlets,
                    "Cozy Critters",
                    SimEmotion::Happy,
                    2,
                    170.0,
                );
                events.sounds.push(world_sound(
                    "minecraft:entity.cat.ambient",
                    pos,
                    0.58,
                    1.18,
                ));
                self.spawn_callout(pos + Vec3::Y * 2.1, "♥ Cozy!", [255, 146, 186, 255]);
            }
            _ => {}
        }
    }

    fn spawn_interaction_particles(&mut self, kind: SimsActionKind, pos: Vec3) {
        if self.particles.len() > 64 {
            return;
        }
        match kind {
            SimsActionKind::SleepInBed | SimsActionKind::TakeNap => {
                self.spawn_callout(pos + Vec3::new(0.15, 1.35, 0.0), "Zzz", [170, 212, 255, 255]);
            }
            SimsActionKind::TakeShower => {
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(0.0, 1.7, 0.0),
                    vel: Vec3::new(0.08, 0.75, -0.05),
                    text: None,
                    color: [228, 244, 255, 190],
                    size: 0.28,
                    age: 0.0,
                    duration: 1.5,
                });
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(-0.18, 1.35, 0.12),
                    vel: Vec3::new(-0.04, -0.45, 0.05),
                    text: None,
                    color: [72, 186, 255, 220],
                    size: 0.14,
                    age: 0.0,
                    duration: 1.0,
                });
            }
            SimsActionKind::WashHands | SimsActionKind::DoLaundry => {
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(0.0, 1.15, 0.0),
                    vel: Vec3::new(0.05, 0.48, 0.05),
                    text: None,
                    color: [116, 222, 255, 225],
                    size: 0.16,
                    age: 0.0,
                    duration: 1.0,
                });
            }
            SimsActionKind::CookGourmetDinner | SimsActionKind::GrillBurgers => {
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(0.0, 1.35, 0.0),
                    vel: Vec3::new(0.06, 0.85, 0.04),
                    text: None,
                    color: [248, 232, 210, 185],
                    size: 0.24,
                    age: 0.0,
                    duration: 1.5,
                });
            }
            SimsActionKind::BrewEspresso => {
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(0.0, 1.42, 0.0),
                    vel: Vec3::new(0.04, 0.78, -0.03),
                    text: None,
                    color: [246, 236, 220, 195],
                    size: 0.20,
                    age: 0.0,
                    duration: 1.4,
                });
            }
            SimsActionKind::WaterPlant | SimsActionKind::WatchFish => {
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(0.0, 1.15, 0.0),
                    vel: Vec3::new(0.04, 0.52, 0.04),
                    text: None,
                    color: [72, 218, 255, 225],
                    size: 0.15,
                    age: 0.0,
                    duration: 1.1,
                });
            }
            SimsActionKind::WarmByFire => {
                self.particles.push(SimsWorldParticle {
                    pos: pos + Vec3::new(0.0, 1.25, 0.0),
                    vel: Vec3::new(0.04, 0.72, -0.03),
                    text: None,
                    color: [255, 162, 54, 230],
                    size: 0.18,
                    age: 0.0,
                    duration: 1.2,
                });
            }
            SimsActionKind::PlayPiano | SimsActionKind::DanceToMusic => {
                let note = if (self.elapsed_real_s as u32).is_multiple_of(2) {
                    "♪"
                } else {
                    "♫"
                };
                self.spawn_callout(pos + Vec3::Y * 2.1, note, [196, 134, 255, 255]);
            }
            SimsActionKind::WindClock => {
                self.spawn_callout(pos + Vec3::Y * 2.1, "♪", [255, 222, 108, 255]);
            }
            SimsActionKind::PlayChess | SimsActionKind::PaintCanvas => {
                self.spawn_callout(pos + Vec3::Y * 2.08, "✦", [76, 224, 248, 255]);
            }
            SimsActionKind::WorkOut => {
                self.spawn_callout(pos + Vec3::Y * 2.1, "+⚡", [156, 238, 68, 255]);
            }
            SimsActionKind::AdmirePetCorner => {
                self.spawn_callout(pos + Vec3::Y * 2.05, "♥", [255, 138, 182, 255]);
            }
            SimsActionKind::ReadBook | SimsActionKind::ViewArt => {
                self.spawn_callout(pos + Vec3::Y * 2.05, "✦", [76, 216, 248, 255]);
            }
            SimsActionKind::AdmireMirror => {
                self.spawn_callout(pos + Vec3::Y * 2.05, "★", [228, 148, 255, 255]);
            }
            SimsActionKind::AdmireCar => {
                self.spawn_callout(pos + Vec3::Y * 2.05, "✦", [86, 236, 236, 255]);
            }
            SimsActionKind::ChatWithSim | SimsActionKind::TellJoke => {
                self.spawn_callout(pos + Vec3::Y * 2.15, "++", [64, 238, 118, 255]);
            }
            SimsActionKind::WatchTv
            | SimsActionKind::PlayConsoleGames
            | SimsActionKind::UseComputer => {
                self.spawn_callout(pos + Vec3::Y * 2.05, "★", [214, 152, 255, 255]);
            }
            _ => {}
        }
    }

    fn spawn_callout(&mut self, pos: Vec3, text: &str, color: [u8; 4]) {
        self.particles.push(SimsWorldParticle {
            pos,
            vel: Vec3::new(0.0, 0.65, 0.0),
            text: Some(text.to_owned()),
            color,
            size: 0.24,
            age: 0.0,
            duration: 1.8,
        });
    }

    fn tick_particles(&mut self, dt: f32) {
        for p in &mut self.particles {
            p.age += dt;
            p.pos += p.vel * dt;
        }
        self.particles.retain(|p| p.age < p.duration);
    }

    fn schedule_autonomous_action(&mut self, sim_idx: usize) {
        let (lowest_need, lowest_val) = self.sims[sim_idx].needs.lowest();
        let (desired_prop, action) = if lowest_val < 65.0 {
            match lowest_need {
                SimNeedKind::Bladder => (SimsPropKind::Toilet, SimsActionKind::UseToilet),
                SimNeedKind::Hunger => (SimsPropKind::Fridge, SimsActionKind::GrabQuickMeal),
                SimNeedKind::Hygiene => (SimsPropKind::ShowerTub, SimsActionKind::TakeShower),
                SimNeedKind::Energy => (SimsPropKind::KitchenCounterSink, SimsActionKind::BrewEspresso),
                SimNeedKind::Fun => (SimsPropKind::UprightPiano, SimsActionKind::PlayPiano),
                SimNeedKind::Social => (SimsPropKind::DresserMirror, SimsActionKind::AdmireMirror),
            }
        } else {
            // Deterministic cozy rotation among lived-in suburban household activities
            let pick = ((self.sim_time_minutes as usize) + sim_idx) % 8;
            match pick {
                0 => (SimsPropKind::Bookshelf, SimsActionKind::ReadBook),
                1 => (SimsPropKind::KitchenCounterSink, SimsActionKind::BrewEspresso),
                2 => (SimsPropKind::BrickFireplace, SimsActionKind::WarmByFire),
                3 => (SimsPropKind::UprightPiano, SimsActionKind::PlayPiano),
                4 => (SimsPropKind::PaintingEasel, SimsActionKind::PaintCanvas),
                5 => (SimsPropKind::ChessTable, SimsActionKind::PlayChess),
                6 => (SimsPropKind::FishAquarium, SimsActionKind::WatchFish),
                _ => (SimsPropKind::PorchRocker, SimsActionKind::SitAndRelax),
            }
        };

        let sim_pos = self.sims[sim_idx].pos;
        if let Some(obj) = self
            .objects
            .iter()
            .filter(|o| o.kind == desired_prop)
            .min_by(|a, b| {
                a.pos
                    .distance_squared(sim_pos)
                    .total_cmp(&b.pos.distance_squared(sim_pos))
            })
            .cloned()
        {
            self.enqueue_action(
                sim_idx,
                action,
                obj.interact_pos,
                obj.floor,
                Some(obj.id),
                None,
            );
        }
    }

    // ── Room Classification ─────────────────────────────────────────────────────────────

    fn room_name_at(&self, pos: Vec3, floor: u8) -> &'static str {
        let rx = pos.x - self.origin.x as f32;
        let rz = pos.z - self.origin.z as f32;
        if floor >= 2 {
            if rx < -2.6 {
                "Master Bedroom"
            } else if rx > 4.0 {
                "Upstairs Bathroom"
            } else if rz >= 2.0 {
                "Home Office"
            } else {
                "Upstairs Landing"
            }
        } else if !self.is_inside_house_interior(pos) {
            if rz <= -8.0 && (0.5..=9.5).contains(&rx) && rz >= -13.5 {
                "Backyard Patio"
            } else if rz <= -8.0 {
                "Backyard Lawn"
            } else if (6.5..=10.0).contains(&rz) && (-9.5..=4.5).contains(&rx) {
                "Front Porch"
            } else if rz >= 17.5 {
                "Maple Street"
            } else {
                "Front Yard"
            }
        } else if rx < -1.5 {
            "Living Room"
        } else if rx < 3.0 {
            "Foyer & Hallway"
        } else if rz >= 0.2 {
            "Powder Room"
        } else if rz <= -4.0 {
            "Kitchen"
        } else {
            "Dining Room"
        }
    }
}

#[inline]
fn smoothstep01(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn push_waypoint_dedup(out: &mut Vec<Vec3>, pt: Vec3) {
    if out.last().is_none_or(|p| p.distance_squared(pt) > 0.04) {
        out.push(pt);
    }
}

fn make_pie_opt(action: SimsActionKind, need_hint: Option<SimNeedKind>) -> SimsPieOption {
    SimsPieOption {
        label: action.label().to_owned(),
        icon_key: action.icon_key().to_owned(),
        action,
        need_hint,
    }
}

#[inline]
fn is_seat_prop(kind: SimsPropKind) -> bool {
    matches!(
        kind,
        SimsPropKind::Sofa
            | SimsPropKind::Armchair
            | SimsPropKind::PorchRocker
            | SimsPropKind::BedroomBench
            | SimsPropKind::PatioUmbrellaSet
            | SimsPropKind::DiningTable
            | SimsPropKind::CoatRackBench
            | SimsPropKind::UprightPiano
            | SimsPropKind::ChessTable
    )
}

#[inline]
fn is_persistent_visual_prop(kind: SimsPropKind) -> bool {
    matches!(
        kind,
        SimsPropKind::FloorLamp
            | SimsPropKind::NightstandLamp
            | SimsPropKind::GardenLampPost
            | SimsPropKind::KitchenCounterSink
            | SimsPropKind::BrickFireplace
            | SimsPropKind::FishAquarium
    )
}

fn pie_options_for_prop(kind: SimsPropKind) -> Vec<SimsPieOption> {
    match kind {
        SimsPropKind::Toilet => vec![
            make_pie_opt(SimsActionKind::UseToilet, Some(SimNeedKind::Bladder)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::VanitySink => vec![
            make_pie_opt(SimsActionKind::WashHands, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::AdmireMirror, Some(SimNeedKind::Social)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::ShowerTub => vec![
            make_pie_opt(SimsActionKind::TakeShower, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::Fridge => vec![
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::CookGourmetDinner, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::StoveOven => vec![
            make_pie_opt(SimsActionKind::CookGourmetDinner, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::KitchenCounterSink => vec![
            make_pie_opt(SimsActionKind::BrewEspresso, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::WashHands, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
        ],
        SimsPropKind::WallCabinets => vec![
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::DiningTable => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
        ],
        SimsPropKind::Sofa => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WatchTv, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::TakeNap, Some(SimNeedKind::Energy)),
        ],
        SimsPropKind::Armchair => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::CoffeeTable => vec![
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::TvStand => vec![
            make_pie_opt(SimsActionKind::WatchTv, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::PlayConsoleGames, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
        ],
        SimsPropKind::FloorLamp | SimsPropKind::NightstandLamp | SimsPropKind::GardenLampPost => {
            vec![
                make_pie_opt(SimsActionKind::ToggleLight, Some(SimNeedKind::Fun)),
                make_pie_opt(SimsActionKind::WalkHere, None),
            ]
        }
        SimsPropKind::PottedPlant | SimsPropKind::FlowerPlanter => vec![
            make_pie_opt(SimsActionKind::WaterPlant, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::CoatRackBench => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::AdmireMirror, Some(SimNeedKind::Social)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::WallPainting | SimsPropKind::WallPhotoCollage => vec![
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::WallShelf => vec![
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::DoubleBed => vec![
            make_pie_opt(SimsActionKind::SleepInBed, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::TakeNap, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::BedroomBench => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::DresserMirror | SimsPropKind::StandingMirror => vec![
            make_pie_opt(SimsActionKind::AdmireMirror, Some(SimNeedKind::Social)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::PcDesk => vec![
            make_pie_opt(SimsActionKind::UseComputer, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::Bookshelf => vec![
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::OfficeCabinet => vec![
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::UseComputer, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::BathTowelHamper => vec![
            make_pie_opt(SimsActionKind::WashHands, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::TakeOutTrash, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::SuburbanCar => vec![
            make_pie_opt(SimsActionKind::AdmireCar, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::CurbBins => vec![
            make_pie_opt(SimsActionKind::TakeOutTrash, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::Mailbox => vec![
            make_pie_opt(SimsActionKind::CheckMail, Some(SimNeedKind::Social)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::PorchRocker => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::BbqGrill => vec![
            make_pie_opt(SimsActionKind::GrillBurgers, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::PatioUmbrellaSet => vec![
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::ReadBook, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
        ],
        // ── V3 Iconic The Sims Props (14 Assets) ───────────────────────────────
        SimsPropKind::BrickFireplace => vec![
            make_pie_opt(SimsActionKind::WarmByFire, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::ToggleLight, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::UprightPiano => vec![
            make_pie_opt(SimsActionKind::PlayPiano, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::ChessTable => vec![
            make_pie_opt(SimsActionKind::PlayChess, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::SitAndRelax, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::PaintingEasel => vec![
            make_pie_opt(SimsActionKind::PaintCanvas, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::FishAquarium => vec![
            make_pie_opt(SimsActionKind::WatchFish, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ToggleLight, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::GrandfatherClock => vec![
            make_pie_opt(SimsActionKind::WindClock, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::HiFiStereo => vec![
            make_pie_opt(SimsActionKind::DanceToMusic, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ToggleLight, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::LaundrySet => vec![
            make_pie_opt(SimsActionKind::DoLaundry, Some(SimNeedKind::Hygiene)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::WindowCurtains => vec![
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::SideEndTable => vec![
            make_pie_opt(SimsActionKind::WaterPlant, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::ViewArt, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::PantryCart => vec![
            make_pie_opt(SimsActionKind::GrabQuickMeal, Some(SimNeedKind::Hunger)),
            make_pie_opt(SimsActionKind::BrewEspresso, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::CatTreePetBed => vec![
            make_pie_opt(SimsActionKind::AdmirePetCorner, Some(SimNeedKind::Fun)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
        SimsPropKind::TreadmillGym => vec![
            make_pie_opt(SimsActionKind::WorkOut, Some(SimNeedKind::Energy)),
            make_pie_opt(SimsActionKind::WalkHere, None),
        ],
    }
}

fn action_duration_s(kind: SimsActionKind) -> f32 {
    match kind {
        SimsActionKind::WalkHere | SimsActionKind::JogHere => 0.0,
        SimsActionKind::ToggleLight => 1.2,
        SimsActionKind::WashHands => 3.0,
        SimsActionKind::CheckMail
        | SimsActionKind::WaterPlant
        | SimsActionKind::TakeOutTrash
        | SimsActionKind::WindClock => 3.6,
        SimsActionKind::ViewArt => 3.8,
        SimsActionKind::UseToilet | SimsActionKind::AdmireMirror => 4.0,
        SimsActionKind::AdmireCar | SimsActionKind::AdmirePetCorner => 4.2,
        SimsActionKind::GrabQuickMeal | SimsActionKind::BrewEspresso => 4.5,
        SimsActionKind::WatchFish => 4.8,
        SimsActionKind::SitAndRelax | SimsActionKind::TakeNap | SimsActionKind::WarmByFire => 5.0,
        SimsActionKind::DoLaundry => 5.2,
        SimsActionKind::TellJoke => 5.6,
        SimsActionKind::ReadBook
        | SimsActionKind::TakeShower
        | SimsActionKind::UseComputer
        | SimsActionKind::DanceToMusic => 6.0,
        SimsActionKind::ChatWithSim | SimsActionKind::WorkOut => 6.2,
        SimsActionKind::CookGourmetDinner
        | SimsActionKind::WatchTv
        | SimsActionKind::PlayConsoleGames
        | SimsActionKind::GrillBurgers
        | SimsActionKind::PlayPiano
        | SimsActionKind::PlayChess => 6.5,
        SimsActionKind::PaintCanvas => 7.0,
        SimsActionKind::SleepInBed => 8.5,
    }
}

fn pose_for_action(kind: SimsActionKind, _progress: f32) -> SimPoseKind {
    match kind {
        SimsActionKind::WalkHere => SimPoseKind::Walking,
        SimsActionKind::JogHere => SimPoseKind::Jogging,
        SimsActionKind::UseToilet => SimPoseKind::SittingToilet,
        SimsActionKind::WashHands | SimsActionKind::TakeShower => SimPoseKind::WashingHands,
        SimsActionKind::GrabQuickMeal => SimPoseKind::Eating,
        SimsActionKind::CookGourmetDinner | SimsActionKind::GrillBurgers => SimPoseKind::Cooking,
        SimsActionKind::BrewEspresso => SimPoseKind::DrinkingCoffee,
        SimsActionKind::SitAndRelax => SimPoseKind::Sitting,
        SimsActionKind::WatchTv | SimsActionKind::PlayConsoleGames => SimPoseKind::WatchingTv,
        SimsActionKind::ReadBook => SimPoseKind::ReadingBook,
        SimsActionKind::UseComputer => SimPoseKind::UsingPc,
        SimsActionKind::SleepInBed | SimsActionKind::TakeNap => SimPoseKind::Sleeping,
        SimsActionKind::AdmireMirror => SimPoseKind::AdmiringMirror,
        SimsActionKind::ViewArt
        | SimsActionKind::WaterPlant
        | SimsActionKind::ToggleLight
        | SimsActionKind::AdmireCar
        | SimsActionKind::TakeOutTrash
        | SimsActionKind::CheckMail
        | SimsActionKind::WarmByFire
        | SimsActionKind::WatchFish
        | SimsActionKind::WindClock
        | SimsActionKind::DoLaundry
        | SimsActionKind::AdmirePetCorner => SimPoseKind::UsingStanding,
        SimsActionKind::ChatWithSim | SimsActionKind::TellJoke => SimPoseKind::Chatting,
        SimsActionKind::PlayPiano => SimPoseKind::PlayingPiano,
        SimsActionKind::PlayChess => SimPoseKind::PlayingChess,
        SimsActionKind::PaintCanvas => SimPoseKind::PaintingEasel,
        SimsActionKind::DanceToMusic => SimPoseKind::Dancing,
        SimsActionKind::WorkOut => SimPoseKind::WorkingOut,
    }
}

fn apply_action_need_delta(needs: &mut SimNeeds, kind: SimsActionKind, frac: f32) {
    match kind {
        SimsActionKind::UseToilet => {
            needs.add(SimNeedKind::Bladder, 72.0 * frac);
        }
        SimsActionKind::WashHands => {
            needs.add(SimNeedKind::Hygiene, 35.0 * frac);
        }
        SimsActionKind::TakeShower => {
            needs.add(SimNeedKind::Hygiene, 84.0 * frac);
            needs.add(SimNeedKind::Energy, 14.0 * frac);
        }
        SimsActionKind::GrabQuickMeal => {
            needs.add(SimNeedKind::Hunger, 52.0 * frac);
            needs.add(SimNeedKind::Fun, 6.0 * frac);
        }
        SimsActionKind::CookGourmetDinner => {
            needs.add(SimNeedKind::Hunger, 80.0 * frac);
            needs.add(SimNeedKind::Fun, 14.0 * frac);
        }
        SimsActionKind::BrewEspresso => {
            needs.add(SimNeedKind::Energy, 28.0 * frac);
            needs.add(SimNeedKind::Fun, 8.0 * frac);
        }
        SimsActionKind::GrillBurgers => {
            needs.add(SimNeedKind::Hunger, 85.0 * frac);
            needs.add(SimNeedKind::Fun, 22.0 * frac);
            needs.add(SimNeedKind::Social, 12.0 * frac);
        }
        SimsActionKind::SitAndRelax => {
            needs.add(SimNeedKind::Energy, 28.0 * frac);
            needs.add(SimNeedKind::Fun, 14.0 * frac);
        }
        SimsActionKind::WatchTv => {
            needs.add(SimNeedKind::Fun, 58.0 * frac);
            needs.add(SimNeedKind::Energy, 10.0 * frac);
        }
        SimsActionKind::PlayConsoleGames => {
            needs.add(SimNeedKind::Fun, 72.0 * frac);
            needs.add(SimNeedKind::Social, 10.0 * frac);
        }
        SimsActionKind::SleepInBed => {
            needs.add(SimNeedKind::Energy, 90.0 * frac);
        }
        SimsActionKind::TakeNap => {
            needs.add(SimNeedKind::Energy, 46.0 * frac);
        }
        SimsActionKind::UseComputer => {
            needs.add(SimNeedKind::Fun, 62.0 * frac);
            needs.add(SimNeedKind::Social, 18.0 * frac);
        }
        SimsActionKind::ReadBook => {
            needs.add(SimNeedKind::Fun, 30.0 * frac);
            needs.add(SimNeedKind::Energy, 10.0 * frac);
        }
        SimsActionKind::AdmireMirror => {
            needs.add(SimNeedKind::Social, 22.0 * frac);
            needs.add(SimNeedKind::Fun, 16.0 * frac);
        }
        SimsActionKind::ViewArt => {
            needs.add(SimNeedKind::Fun, 24.0 * frac);
            needs.add(SimNeedKind::Social, 6.0 * frac);
        }
        SimsActionKind::WaterPlant => {
            needs.add(SimNeedKind::Fun, 18.0 * frac);
            needs.add(SimNeedKind::Social, 8.0 * frac);
        }
        SimsActionKind::ToggleLight => {
            needs.add(SimNeedKind::Fun, 5.0 * frac);
        }
        SimsActionKind::AdmireCar => {
            needs.add(SimNeedKind::Fun, 28.0 * frac);
            needs.add(SimNeedKind::Social, 10.0 * frac);
        }
        SimsActionKind::TakeOutTrash => {
            needs.add(SimNeedKind::Hygiene, 22.0 * frac);
            needs.add(SimNeedKind::Fun, 8.0 * frac);
        }
        SimsActionKind::CheckMail => {
            needs.add(SimNeedKind::Social, 28.0 * frac);
            needs.add(SimNeedKind::Fun, 12.0 * frac);
        }
        SimsActionKind::ChatWithSim => {
            needs.add(SimNeedKind::Social, 54.0 * frac);
            needs.add(SimNeedKind::Fun, 18.0 * frac);
        }
        SimsActionKind::TellJoke => {
            needs.add(SimNeedKind::Social, 44.0 * frac);
            needs.add(SimNeedKind::Fun, 46.0 * frac);
        }
        SimsActionKind::WarmByFire => {
            needs.add(SimNeedKind::Energy, 30.0 * frac);
            needs.add(SimNeedKind::Fun, 18.0 * frac);
        }
        SimsActionKind::PlayPiano => {
            needs.add(SimNeedKind::Fun, 68.0 * frac);
            needs.add(SimNeedKind::Social, 14.0 * frac);
        }
        SimsActionKind::PlayChess => {
            needs.add(SimNeedKind::Fun, 56.0 * frac);
            needs.add(SimNeedKind::Social, 16.0 * frac);
        }
        SimsActionKind::PaintCanvas => {
            needs.add(SimNeedKind::Fun, 64.0 * frac);
            needs.add(SimNeedKind::Social, 8.0 * frac);
        }
        SimsActionKind::WatchFish => {
            needs.add(SimNeedKind::Fun, 36.0 * frac);
            needs.add(SimNeedKind::Energy, 14.0 * frac);
        }
        SimsActionKind::WindClock => {
            needs.add(SimNeedKind::Fun, 22.0 * frac);
            needs.add(SimNeedKind::Social, 8.0 * frac);
        }
        SimsActionKind::DanceToMusic => {
            needs.add(SimNeedKind::Fun, 72.0 * frac);
            needs.add(SimNeedKind::Energy, 12.0 * frac);
            needs.add(SimNeedKind::Social, 14.0 * frac);
        }
        SimsActionKind::DoLaundry => {
            needs.add(SimNeedKind::Hygiene, 44.0 * frac);
            needs.add(SimNeedKind::Fun, 12.0 * frac);
        }
        SimsActionKind::WorkOut => {
            needs.add(SimNeedKind::Fun, 48.0 * frac);
            needs.add(SimNeedKind::Energy, 24.0 * frac);
            needs.add(SimNeedKind::Hygiene, -6.0 * frac);
        }
        SimsActionKind::AdmirePetCorner => {
            needs.add(SimNeedKind::Fun, 34.0 * frac);
            needs.add(SimNeedKind::Social, 22.0 * frac);
        }
        SimsActionKind::WalkHere | SimsActionKind::JogHere => {}
    }
}

fn upsert_moodlet(
    moodlets: &mut Vec<SimMoodlet>,
    title: &str,
    emotion: SimEmotion,
    strength: u8,
    duration_s: f32,
) {
    if let Some(existing) = moodlets.iter_mut().find(|m| m.title == title) {
        existing.emotion = emotion;
        existing.strength = strength;
        existing.remaining_s = duration_s;
        return;
    }
    if moodlets.len() >= 4 {
        moodlets.remove(0);
    }
    moodlets.push(SimMoodlet {
        title: title.to_owned(),
        emotion,
        strength,
        remaining_s: duration_s,
    });
}

fn recompute_sim_emotion(sim: &mut SimCharacter) {
    if sim.needs.energy < 22.0 {
        sim.emotion = SimEmotion::Sleepy;
    } else if sim.needs.lowest().1 < 25.0 {
        sim.emotion = SimEmotion::Uncomfortable;
    } else if let Some(top) = sim.moodlets.iter().max_by_key(|m| m.strength) {
        sim.emotion = top.emotion;
    } else if sim.needs.average() >= 68.0 {
        sim.emotion = SimEmotion::Happy;
    } else {
        sim.emotion = SimEmotion::Fine;
    }
}

#[inline]
fn ui_click_sound(pitch: f32) -> SimsSoundEvent {
    SimsSoundEvent {
        sound_id: "minecraft:ui.button.click".to_owned(),
        pos: None,
        volume: 0.45,
        pitch,
    }
}

#[inline]
fn world_sound(sound_id: &str, pos: Vec3, volume: f32, pitch: f32) -> SimsSoundEvent {
    SimsSoundEvent {
        sound_id: sound_id.to_owned(),
        pos: Some(pos),
        volume,
        pitch,
    }
}

#[inline]
fn minecraft_yaw_from_dir(dx: f32, dz: f32) -> f32 {
    (-dx).atan2(dz).to_degrees()
}

#[inline]
fn wrap_angle_deg(mut deg: f32) -> f32 {
    while deg > 180.0 {
        deg -= 360.0;
    }
    while deg <= -180.0 {
        deg += 360.0;
    }
    deg
}

#[inline]
fn lerp_angle_deg(a: f32, b: f32, t: f32) -> f32 {
    let diff = wrap_angle_deg(b - a);
    wrap_angle_deg(a + diff * t.clamp(0.0, 1.0))
}

fn intersect_ray_aabb(ray_o: Vec3, ray_d: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let mut tmin = 0.0_f32;
    let mut tmax = 240.0_f32;
    for axis in 0..3 {
        let o = ray_o[axis];
        let d = ray_d[axis];
        let bmin = min[axis];
        let bmax = max[axis];
        if d.abs() < 1e-6 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (bmin - o) * inv;
            let mut t2 = (bmax - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sims::house::{
        build_sims_initial_world_blocks, build_sims_suburban_blueprint, compute_cutaway_delta,
        cutaway_quadrant_for_yaw, default_sims_objects,
    };
    use crate::sims::types::{SIMS_LOT_HALF_EXTENT, WallSide};
    use std::collections::BTreeSet;

    #[test]
    fn suburban_house_blueprint_is_cave_free_and_places_all_34_prop_kinds() {
        let origin = IVec3::new(0, 64, 0);
        let bp = build_sims_suburban_blueprint(origin);
        assert!(!bp.is_empty());

        // Every cell in the blueprint must be unique!
        let mut unique_cells = BTreeSet::new();
        for c in &bp {
            assert!(
                unique_cells.insert(c.cell.to_array()),
                "duplicate blueprint cell at {:?}",
                c.cell
            );
        }

        // Verify 100% cave-free subsurface strata across the entire 49×49 suburban lot
        let by_cell: BTreeMap<[i32; 3], &str> = bp
            .iter()
            .map(|c| (c.cell.to_array(), c.block_id.as_str()))
            .collect();
        for rx in -SIMS_LOT_HALF_EXTENT..=SIMS_LOT_HALF_EXTENT {
            for rz in -SIMS_LOT_HALF_EXTENT..=SIMS_LOT_HALF_EXTENT {
                assert_eq!(
                    by_cell
                        .get(&(origin + IVec3::new(rx, -4, rz)).to_array())
                        .copied(),
                    Some("minecraft:bedrock")
                );
                assert_eq!(
                    by_cell
                        .get(&(origin + IVec3::new(rx, -3, rz)).to_array())
                        .copied(),
                    Some("minecraft:stone")
                );
                assert_eq!(
                    by_cell
                        .get(&(origin + IVec3::new(rx, -2, rz)).to_array())
                        .copied(),
                    Some("minecraft:stone")
                );
                assert_eq!(
                    by_cell
                        .get(&(origin + IVec3::new(rx, -1, rz)).to_array())
                        .copied(),
                    Some("minecraft:dirt")
                );
                assert!(
                    by_cell.contains_key(&(origin + IVec3::new(rx, 0, rz)).to_array()),
                    "missing surface block at ({rx}, 0, {rz})"
                );
            }
        }

        // Verify climbable 5-step interior oak staircase exists
        for step in 0..5 {
            let cell = origin + IVec3::new(0, 1 + step, 1 - step);
            assert_eq!(
                by_cell.get(&cell.to_array()).copied(),
                Some("minecraft:oak_stairs[facing=north,half=bottom]")
            );
        }

        // Verify V2 cozy architectural block polish (birdbath, doghouse, mats, runner, cleared counter)
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(-14, 1, 8)).to_array()).copied(),
            Some("minecraft:stone_brick_wall")
        );
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(-14, 2, 8)).to_array()).copied(),
            Some("minecraft:water_cauldron[level=3]")
        );
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(-14, 1, -3)).to_array()).copied(),
            Some("minecraft:red_carpet")
        );
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(-1, 1, 5)).to_array()).copied(),
            Some("minecraft:brown_carpet")
        );
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(8, 1, 2)).to_array()).copied(),
            Some("minecraft:white_carpet")
        );
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(7, 6, -6)).to_array()).copied(),
            Some("minecraft:white_carpet")
        );
        assert_eq!(
            by_cell.get(&(origin + IVec3::new(0, 6, -5)).to_array()).copied(),
            Some("minecraft:white_carpet")
        );
        for rz in -6..=-4 {
            assert!(
                !by_cell.contains_key(&(origin + IVec3::new(9, 1, rz)).to_array()),
                "East kitchen wall at (9, 1, {rz}) must be clear for 3D KitchenCounterSink!"
            );
        }

        // Verify dense lived-in suburban placement: 65..=75 objects covering ALL 48 SimsPropKind variants!
        let objs = default_sims_objects(origin);
        assert!(
            (65..=75).contains(&objs.len()),
            "expected 65..=75 placed suburban objects, got {}",
            objs.len()
        );
        let mut unique_ids = BTreeSet::new();
        for o in &objs {
            assert!(unique_ids.insert(o.id), "duplicate SimsObject id {}", o.id);
        }
        for kind in SimsPropKind::ALL {
            assert!(
                objs.iter().any(|o| o.kind == kind),
                "missing placed SimsPropKind::{kind:?}"
            );
            assert!(
                !pie_options_for_prop(kind).is_empty(),
                "missing Pie Menu options for SimsPropKind::{kind:?}"
            );
        }
        // Verify warm ambient lamps, espresso counter, fireplace & aquarium start illuminated
        assert!(
            objs.iter()
                .filter(|o| matches!(
                    o.kind,
                    SimsPropKind::FloorLamp
                        | SimsPropKind::NightstandLamp
                        | SimsPropKind::GardenLampPost
                        | SimsPropKind::KitchenCounterSink
                        | SimsPropKind::BrickFireplace
                        | SimsPropKind::FishAquarium
                ))
                .all(|o| o.active_visual),
            "all decorative lamps, espresso counter, fireplace & aquarium should start warmly glowing!"
        );

        // Verify initial world builder omits air and contains roof only in Roof view
        let f1_blocks = build_sims_initial_world_blocks(
            origin,
            SimsFloorView::Floor1,
            SimsWallMode::Cutaway,
            -135.0,
        );
        let roof_blocks = build_sims_initial_world_blocks(
            origin,
            SimsFloorView::Roof,
            SimsWallMode::WallsUp,
            -135.0,
        );
        assert!(f1_blocks.iter().all(|(_, b)| b != "minecraft:air"));
        assert!(roof_blocks.len() > f1_blocks.len() + 400);
    }

    #[test]
    fn cutaway_quadrants_and_lossless_floor_wall_delta_roundtrip() {
        // Verify all 4 camera yaw quadrants map cleanly to South+East, South+West, North+West, North+East
        assert_eq!(cutaway_quadrant_for_yaw(135.0), 0); // South + East
        assert_eq!(cutaway_quadrant_for_yaw(-135.0), 1); // South + West (default!)
        assert_eq!(cutaway_quadrant_for_yaw(-45.0), 2); // North + West
        assert_eq!(cutaway_quadrant_for_yaw(45.0), 3); // North + East

        let origin = IVec3::new(0, 64, 0);
        let bp = build_sims_suburban_blueprint(origin);
        let mut current = BTreeMap::new();

        // Start in Full House (Roof + WallsUp)
        let init_delta = compute_cutaway_delta(
            &bp,
            &mut current,
            SimsFloorView::Roof,
            SimsWallMode::WallsUp,
            -135.0,
        );
        assert!(!init_delta.is_empty());
        let snapshot_full = current.clone();

        // No-op call must emit ZERO edits!
        let noop = compute_cutaway_delta(
            &bp,
            &mut current,
            SimsFloorView::Roof,
            SimsWallMode::WallsUp,
            -135.0,
        );
        assert!(noop.is_empty());

        // Cycle through Floor1 Cutaway across all 4 camera quadrants, WallsDown, Floor2 Cutaway
        for &yaw in &[135.0_f32, -135.0, -45.0, 45.0] {
            let d = compute_cutaway_delta(
                &bp,
                &mut current,
                SimsFloorView::Floor1,
                SimsWallMode::Cutaway,
                yaw,
            );
            assert!(!d.is_empty(), "quadrant change for yaw {yaw} should emit edits");
            // Check Floor 1 South wall at height=2 is air when South faces camera (yaw 135 & -135)
            // and solid when North faces camera (yaw -45 & 45)!
            let south_wall_h2 = bp
                .iter()
                .find(|c| {
                    matches!(
                        c.role,
                        HouseBlockRole::Floor1Wall {
                            side: WallSide::South,
                            height_above_floor: 2
                        }
                    )
                })
                .expect("south wall h=2 cell");
            let val = current.get(&south_wall_h2.cell.to_array()).map(String::as_str);
            if yaw == 135.0 || yaw == -135.0 {
                assert_eq!(val, Some("minecraft:air"));
            } else {
                assert_eq!(val, Some(south_wall_h2.block_id.as_str()));
            }
        }

        let _ = compute_cutaway_delta(
            &bp,
            &mut current,
            SimsFloorView::Floor1,
            SimsWallMode::WallsDown,
            -135.0,
        );
        let _ = compute_cutaway_delta(
            &bp,
            &mut current,
            SimsFloorView::Floor2,
            SimsWallMode::Cutaway,
            -135.0,
        );

        // Returning to Roof + WallsUp must restore the EXACT lossless original state!
        let _ = compute_cutaway_delta(
            &bp,
            &mut current,
            SimsFloorView::Roof,
            SimsWallMode::WallsUp,
            -135.0,
        );
        assert_eq!(current, snapshot_full);
    }

    #[test]
    fn multi_floor_staircase_pathfinding_climbs_to_master_bed_and_returns_to_fridge() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;

        let bed = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::DoubleBed)
            .expect("DoubleBed")
            .clone();
        let fridge = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Fridge)
            .expect("Fridge")
            .clone();

        // Queue Steve (Floor 1) -> Sleep in Floor 2 Master Double Bed
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::SleepInBed,
            bed.interact_pos,
            bed.floor,
            Some(bed.id),
            None
        ));
        assert!(
            eng.sims[0].path.len() >= 5,
            "multi-floor staircase path should include stair & doorway waypoints"
        );

        // Simulate Steve walking up the oak staircase into the Master Bedroom
        let mut climbed_intermediate_y = false;
        for _ in 0..220 {
            let _ = eng.tick(0.05, SimsInput::default());
            let y = eng.sims[0].pos.y;
            if y > 65.5 && y < 69.5 {
                climbed_intermediate_y = true;
            }
            if eng.sims[0].pose == SimPoseKind::Sleeping {
                break;
            }
        }
        assert!(
            climbed_intermediate_y,
            "Sim should smoothly step up intermediate staircase heights!"
        );
        assert_eq!(eng.sims[0].floor, 2);
        assert_eq!(eng.sims[0].pose, SimPoseKind::Sleeping);
        assert!(eng.sims[0].pos.distance(bed.interact_pos) < 0.3);

        // Cancel sleep & send Steve back downstairs via Kitchen Fridge -> seats cleanly at Dining Table!
        let dining = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::DiningTable)
            .expect("DiningTable")
            .clone();
        let sleep_id = eng.sims[0].queue[0].id;
        assert!(eng.cancel_queued_action(0, sleep_id));
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::GrabQuickMeal,
            fridge.interact_pos,
            fridge.floor,
            Some(fridge.id),
            None
        ));

        for _ in 0..320 {
            let _ = eng.tick(0.05, SimsInput::default());
            if eng.sims[0].pose == SimPoseKind::Eating {
                break;
            }
        }
        assert_eq!(eng.sims[0].floor, 1);
        assert_eq!(eng.sims[0].pose, SimPoseKind::Eating);
        assert!(eng.sims[0].pos.distance(dining.interact_pos) < 0.35);
    }

    #[test]
    fn pie_menu_needs_replenishment_privacy_mosaic_moodlets_and_sim_switching() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;
        assert_eq!(eng.format_sim_clock(), "MON 9:15 AM");

        // Drop Steve's Bladder & Hygiene and switch to Upstairs Shower/Toilet
        eng.sims[0].needs.bladder = 20.0;
        eng.sims[0].needs.hygiene = 25.0;

        let toilet = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Toilet && o.floor == 1)
            .expect("1F Toilet")
            .clone();

        // Open Pie Menu on the 1F Toilet and pick option 0 ("Use Toilet")
        eng.open_pie_menu_at(
            Pos2::new(400.0, 300.0),
            toilet.interact_pos,
            1,
            Some(toilet.id),
            None,
        );
        assert!(eng.pie_menu.is_some());
        assert_eq!(
            eng.pie_menu.as_ref().unwrap().options[0].action,
            SimsActionKind::UseToilet
        );

        let ev = eng.apply_ui_action(SimsUiAction::PickPieOption(0));
        assert!(eng.pie_menu.is_none());
        assert!(!ev.sounds.is_empty());

        let mut saw_privacy_mosaic = false;
        let mut saw_flush_sound = false;
        for _ in 0..300 {
            let step = eng.tick(0.05, SimsInput::default());
            if eng.sims[0].privacy_mosaic {
                saw_privacy_mosaic = true;
            }
            if step
                .sounds
                .iter()
                .any(|s| s.sound_id == "minecraft:item.bucket.empty")
            {
                saw_flush_sound = true;
            }
            if eng.sims[0].queue.is_empty() {
                break;
            }
        }
        assert!(saw_privacy_mosaic, "Toilet must activate Sims privacy mosaic!");
        assert!(saw_flush_sound, "Toilet must play Minecraft flush sound!");
        assert!(!eng.sims[0].privacy_mosaic);
        assert!(eng.sims[0].needs.bladder > 70.0);

        // Now test switching active Sim (`Steve <-> Alex`) via Tab & UI
        assert_eq!(eng.active_sim().name, "Steve");
        let _ = eng.tick(
            0.016,
            SimsInput {
                switch_sim_pressed: true,
                ..SimsInput::default()
            },
        );
        assert_eq!(eng.active_sim().name, "Alex");

        // Test Shower grants "Fresh Shower" moodlet + replenishes Hygiene
        let shower = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::ShowerTub)
            .expect("ShowerTub")
            .clone();
        eng.sims[1].needs.hygiene = 22.0;
        assert!(eng.enqueue_action(
            1,
            SimsActionKind::TakeShower,
            shower.interact_pos,
            shower.floor,
            Some(shower.id),
            None
        ));
        for _ in 0..450 {
            let _ = eng.tick(0.05, SimsInput::default());
            if eng.sims[1].queue.is_empty() {
                break;
            }
        }
        assert!(eng.sims[1].needs.hygiene > 85.0);
        assert!(
            eng.sims[1]
                .moodlets
                .iter()
                .any(|m| m.title == "Fresh Shower"),
            "Shower should grant Fresh Shower moodlet"
        );
    }

    #[test]
    fn free_camera_pan_orbit_cutaway_and_raycast_decoupled_from_sim() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();

        let sim_start = eng.sims[0].pos;
        let cam_start = eng.cam_focus;

        // Pan camera freely with WASD -> camera moves, Sim stays completely still!
        for _ in 0..20 {
            let _ = eng.tick(
                0.05,
                SimsInput {
                    cam_pan: Vec2::new(1.0, 0.5),
                    ..SimsInput::default()
                },
            );
        }
        assert!(eng.cam_focus.distance(cam_start) > 2.5);
        assert_eq!(eng.sims[0].pos, sim_start);

        // Orbit camera 90° clockwise in Cutaway mode -> automatically emits cutaway block_edits!
        let mut emitted_cutaway_edits = 0usize;
        for _ in 0..30 {
            let ev = eng.tick(
                0.05,
                SimsInput {
                    cam_orbit_delta: Vec2::new(4.0, 0.0),
                    ..SimsInput::default()
                },
            );
            emitted_cutaway_edits += ev.block_edits.len();
        }
        assert!(
            emitted_cutaway_edits > 20,
            "orbiting across a quadrant boundary in Cutaway mode must emit live block_edits!"
        );

        // Raycast directly downward onto the Kitchen Fridge on Floor 1
        let fridge = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Fridge)
            .expect("Fridge");
        let (hit_obj, hit_sim, hit_floor) = eng.raycast_pick(
            fridge.pos + Vec3::new(0.0, 8.0, 0.0),
            Vec3::NEG_Y,
        );
        assert_eq!(hit_obj, Some(fridge.id));
        assert_eq!(hit_sim, None);
        assert!(hit_floor.is_some());

        // Switching to Floor 2 updates visible_floor_plane_y and emits Floor 2 blocks!
        let mut ev = SimsStepEvents::default();
        eng.set_floor_view(SimsFloorView::Floor2, &mut ev);
        assert!((eng.visible_floor_plane_y() - 70.0).abs() < 1e-4);
        assert!(!ev.block_edits.is_empty());
    }

    #[test]
    fn seated_book_reading_from_bookshelf_routes_to_armchair_and_grants_great_read() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;
        eng.sims[0].needs.fun = 40.0;

        let bookshelf = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Bookshelf)
            .expect("Bookshelf")
            .clone();
        let study_armchair = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Armchair && o.floor == 2)
            .expect("Floor 2 Reading Armchair")
            .clone();

        // Verify clicking ANY Armchair offers BOTH "Sit & Relax" and "Read a Book"
        let chair_opts = pie_options_for_prop(SimsPropKind::Armchair);
        assert!(chair_opts.iter().any(|o| o.action == SimsActionKind::SitAndRelax));
        assert!(chair_opts.iter().any(|o| o.action == SimsActionKind::ReadBook));

        // Pick "Read a Book" on the Floor 2 Bookshelf -> routes smartly to the Reading Nook Armchair!
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::ReadBook,
            bookshelf.interact_pos,
            bookshelf.floor,
            Some(bookshelf.id),
            None
        ));
        assert_eq!(
            eng.sims[0].queue[0].target_object_id,
            Some(study_armchair.id),
            "ReadBook on Bookshelf should route to the closest same-floor Armchair!"
        );

        let mut saw_reading_pose = false;
        for _ in 0..420 {
            let _ = eng.tick(0.05, SimsInput::default());
            if eng.sims[0].pose == SimPoseKind::ReadingBook {
                saw_reading_pose = true;
                assert!(
                    eng.sims[0].pos.distance(study_armchair.interact_pos) < 0.2,
                    "Sim must sit cleanly ON the Reading Armchair cushion while reading!"
                );
            }
            if eng.sims[0].queue.is_empty() {
                break;
            }
        }
        assert!(saw_reading_pose, "must enter SimPoseKind::ReadingBook!");
        assert!(eng.sims[0].needs.fun > 62.0, "reading must replenish Fun!");
        assert!(
            eng.sims[0]
                .moodlets
                .iter()
                .any(|m| m.title == "Great Read" && m.emotion == SimEmotion::Inspired && m.strength == 2),
            "finishing a book must grant the Great Read (+2 Inspired) moodlet!"
        );
    }

    #[test]
    fn brew_espresso_lamp_toggle_car_horn_and_all_16_poses_verified() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;

        // 1. Brew Fresh Espresso on KitchenCounterSink -> DrinkingCoffee pose, steam, Caffeinated +2
        let counter = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::KitchenCounterSink)
            .expect("KitchenCounterSink")
            .clone();
        eng.sims[1].needs.energy = 45.0;
        eng.sims[1].needs.fun = 50.0;
        assert!(eng.enqueue_action(
            1,
            SimsActionKind::BrewEspresso,
            counter.interact_pos,
            counter.floor,
            Some(counter.id),
            None
        ));
        let mut saw_coffee_pose = false;
        let mut saw_steam_particles = false;
        for _ in 0..320 {
            let _ = eng.tick(0.05, SimsInput::default());
            if eng.sims[1].pose == SimPoseKind::DrinkingCoffee {
                saw_coffee_pose = true;
            }
            if !eng.particles.is_empty() {
                saw_steam_particles = true;
            }
            if eng.sims[1].queue.is_empty() {
                break;
            }
        }
        assert!(saw_coffee_pose, "BrewEspresso must use SimPoseKind::DrinkingCoffee!");
        assert!(saw_steam_particles, "BrewEspresso must emit rising steam particles!");
        assert!(eng.sims[1].needs.energy > 68.0);
        assert!(
            eng.sims[1]
                .moodlets
                .iter()
                .any(|m| m.title == "Caffeinated" && m.emotion == SimEmotion::Energized && m.strength == 2),
            "BrewEspresso must grant Caffeinated (+2 Energized) moodlet!"
        );
        // Persistent espresso ready LED stays illuminated after completion!
        assert!(
            eng.objects
                .iter()
                .find(|o| o.id == counter.id)
                .unwrap()
                .active_visual
        );

        // 2. Toggle FloorLamp -> flips active_visual from true -> false & plays lever click!
        let lamp = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::FloorLamp && o.floor == 1)
            .expect("Floor 1 FloorLamp")
            .clone();
        assert!(lamp.active_visual);
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::ToggleLight,
            lamp.interact_pos,
            lamp.floor,
            Some(lamp.id),
            None
        ));
        let mut saw_switch_sound = false;
        for _ in 0..300 {
            let step = eng.tick(0.05, SimsInput::default());
            if step
                .sounds
                .iter()
                .any(|s| s.sound_id == "minecraft:block.lever.click")
            {
                saw_switch_sound = true;
            }
            if eng.sims[0].queue.is_empty() {
                break;
            }
        }
        assert!(saw_switch_sound, "ToggleLight must emit lever click sound!");
        assert!(
            !eng.objects.iter().find(|o| o.id == lamp.id).unwrap().active_visual,
            "ToggleLight must flip FloorLamp active_visual!"
        );

        // 3. Admire SuburbanCar -> flashes headlights + plays note block horn!
        let car = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::SuburbanCar)
            .expect("SuburbanCar")
            .clone();
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::AdmireCar,
            car.interact_pos,
            car.floor,
            Some(car.id),
            None
        ));
        let mut saw_car_horn = false;
        let mut saw_headlights = false;
        for _ in 0..500 {
            let step = eng.tick(0.05, SimsInput::default());
            if step
                .sounds
                .iter()
                .any(|s| s.sound_id == "minecraft:block.note_block.pling")
            {
                saw_car_horn = true;
            }
            if eng.objects.iter().find(|o| o.id == car.id).unwrap().active_visual {
                saw_headlights = true;
            }
            if eng.sims[0].queue.is_empty() {
                break;
            }
        }
        assert!(saw_car_horn, "AdmireCar must play car horn note block sound!");
        assert!(saw_headlights, "AdmireCar must flash SuburbanCar headlights!");

        // 4. Verify pose_for_action covers ALL action poses including V3 poses!
        assert_eq!(pose_for_action(SimsActionKind::WalkHere, 0.5), SimPoseKind::Walking);
        assert_eq!(pose_for_action(SimsActionKind::JogHere, 0.5), SimPoseKind::Jogging);
        assert_eq!(pose_for_action(SimsActionKind::SitAndRelax, 0.5), SimPoseKind::Sitting);
        assert_eq!(pose_for_action(SimsActionKind::WatchTv, 0.5), SimPoseKind::WatchingTv);
        assert_eq!(pose_for_action(SimsActionKind::ReadBook, 0.5), SimPoseKind::ReadingBook);
        assert_eq!(pose_for_action(SimsActionKind::UseComputer, 0.5), SimPoseKind::UsingPc);
        assert_eq!(pose_for_action(SimsActionKind::UseToilet, 0.5), SimPoseKind::SittingToilet);
        assert_eq!(pose_for_action(SimsActionKind::SleepInBed, 0.5), SimPoseKind::Sleeping);
        assert_eq!(pose_for_action(SimsActionKind::CookGourmetDinner, 0.5), SimPoseKind::Cooking);
        assert_eq!(pose_for_action(SimsActionKind::BrewEspresso, 0.5), SimPoseKind::DrinkingCoffee);
        assert_eq!(pose_for_action(SimsActionKind::WashHands, 0.5), SimPoseKind::WashingHands);
        assert_eq!(pose_for_action(SimsActionKind::AdmireMirror, 0.5), SimPoseKind::AdmiringMirror);
        assert_eq!(pose_for_action(SimsActionKind::CheckMail, 0.5), SimPoseKind::UsingStanding);
        assert_eq!(pose_for_action(SimsActionKind::GrabQuickMeal, 0.5), SimPoseKind::Eating);
        assert_eq!(pose_for_action(SimsActionKind::ChatWithSim, 0.5), SimPoseKind::Chatting);
        assert_eq!(pose_for_action(SimsActionKind::PlayPiano, 0.5), SimPoseKind::PlayingPiano);
        assert_eq!(pose_for_action(SimsActionKind::PlayChess, 0.5), SimPoseKind::PlayingChess);
        assert_eq!(pose_for_action(SimsActionKind::PaintCanvas, 0.5), SimPoseKind::PaintingEasel);
        assert_eq!(pose_for_action(SimsActionKind::DanceToMusic, 0.5), SimPoseKind::Dancing);
        assert_eq!(pose_for_action(SimsActionKind::WorkOut, 0.5), SimPoseKind::WorkingOut);
    }

    fn world_aabb_xz(obj: &SimsObject) -> (f32, f32, f32, f32) {
        let half = obj.kind.pick_half_extents();
        let rad = obj.yaw_deg.to_radians();
        let c = rad.cos().abs();
        let s = rad.sin().abs();
        let hx = half.x * c + half.z * s;
        let hz = half.x * s + half.z * c;
        (obj.pos.x - hx, obj.pos.x + hx, obj.pos.z - hz, obj.pos.z + hz)
    }

    #[test]
    fn all_48_prop_kinds_placed_with_walkable_approach_positions() {
        let origin = IVec3::new(0, 64, 0);
        let eng = SimsEngine::new(origin);
        let nav_grid = eng.build_nav_grid();

        assert!(
            eng.objects.len() >= 65,
            "expected at least 65 placed suburban props, got {}",
            eng.objects.len()
        );

        // 1. Every single one of the 48 SimsPropKinds is present with Pie Menu options
        for kind in SimsPropKind::ALL {
            assert!(
                eng.objects.iter().any(|o| o.kind == kind),
                "missing placed SimsPropKind::{kind:?}"
            );
            assert!(
                !pie_options_for_prop(kind).is_empty(),
                "missing pie options for SimsPropKind::{kind:?}"
            );
        }

        // 2. ZERO 3D XZ bounding-box overlaps among non-wall-mounted objects on the same floor!
        let floor_objs: Vec<&SimsObject> = eng
            .objects
            .iter()
            .filter(|o| !o.kind.is_wall_mounted())
            .collect();
        for i in 0..floor_objs.len() {
            for j in (i + 1)..floor_objs.len() {
                let a = floor_objs[i];
                let b = floor_objs[j];
                if a.floor != b.floor {
                    continue;
                }
                let (ax0, ax1, az0, az1) = world_aabb_xz(a);
                let (bx0, bx1, bz0, bz1) = world_aabb_xz(b);
                let overlap_x = ax1.min(bx1) - ax0.max(bx0);
                let overlap_z = az1.min(bz1) - az0.max(bz0);
                assert!(
                    overlap_x <= 0.02 || overlap_z <= 0.02,
                    "overlap between {:?} (id {}) and {:?} (id {}) on floor {}: ox={overlap_x:.2}, oz={overlap_z:.2}",
                    a.kind,
                    a.id,
                    b.kind,
                    b.id,
                    a.floor
                );
            }
        }

        // 3. EVERY single object's approach_pos is walkable on SimsNavGrid AND reachable from Steve!
        let start_pos = eng.sims[0].pos;
        let start_floor = eng.sims[0].floor;
        assert!(nav_grid.is_point_walkable(start_pos, start_floor));
        assert!(nav_grid.is_point_walkable(eng.sims[1].pos, eng.sims[1].floor));

        let stair_f2 = Vec3::new(
            origin.x as f32 + 0.5,
            (origin.y + SIMS_FLOOR2_Y_OFFSET) as f32,
            origin.z as f32 - 4.6,
        );
        for obj in &eng.objects {
            assert!(
                nav_grid.is_point_walkable(obj.approach_pos, obj.floor),
                "approach_pos {:?} for {:?} (id {}, '{}') is NOT walkable!",
                obj.approach_pos,
                obj.kind,
                obj.id,
                obj.label
            );
            // Verify actual 2D A* connectivity on the object's floor from Steve (F1) or Stair Top (F2)!
            let anchor = if obj.floor >= 2 { stair_f2 } else { start_pos };
            let path = nav_grid.find_path_2d(anchor, obj.approach_pos, obj.floor);
            assert!(
                path.is_some(),
                "A* failed to reach {:?} (id {}, '{}') at approach_pos {:?}",
                obj.kind,
                obj.id,
                obj.label,
                obj.approach_pos
            );
        }
    }

    #[test]
    fn astar_nav_grid_routes_cleanly_around_coffee_table_sofa_and_walls_without_clipping() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;

        let nav_grid = eng.build_nav_grid();
        let coffee = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::CoffeeTable)
            .expect("CoffeeTable")
            .clone();
        let sofa = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Sofa)
            .expect("Sofa")
            .clone();
        let fireplace = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::BrickFireplace)
            .expect("BrickFireplace")
            .clone();

        // CoffeeTable & Sofa interiors MUST be blocked on the 0.5-block grid!
        assert!(!nav_grid.is_point_walkable(coffee.pos, 1));
        assert!(!nav_grid.is_point_walkable(sofa.pos, 1));

        // Route directly across the Living Room from in front of Fireplace (-7.35, -1.8)
        // straight through where CoffeeTable (-5.7, -2.0) & Sofa (-3.1, -2.0) block the line
        // to the Kitchen open floor (4.5, -4.2)!
        let start = fireplace.approach_pos;
        let goal = Vec3::new(origin.x as f32 + 4.5, start.y, origin.z as f32 - 4.2);
        let path = nav_grid
            .find_path_2d(start, goal, 1)
            .expect("must find collision-free A* path around CoffeeTable & Sofa");
        assert!(
            path.len() >= 2,
            "path across CoffeeTable & Sofa must curve around obstacles, got {path:?}"
        );

        // Sample EVERY 0.15 blocks along every segment of the path: ZERO points inside CoffeeTable,
        // Sofa, or any blocked nav cell!
        let mut full_chain = Vec::with_capacity(path.len() + 1);
        full_chain.push(start);
        full_chain.extend_from_slice(&path);

        let (cx0, cx1, cz0, cz1) = world_aabb_xz(&coffee);
        let (sx0, sx1, sz0, sz1) = world_aabb_xz(&sofa);
        for seg in full_chain.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let dist = a.distance(b);
            let steps = (dist / 0.15).ceil().max(1.0) as usize;
            for i in 0..=steps {
                let p = a.lerp(b, i as f32 / steps as f32);
                assert!(
                    nav_grid.is_point_walkable(p, 1),
                    "path sample {p:?} between {a:?} and {b:?} hit a blocked nav cell!"
                );
                let in_coffee = p.x > cx0 && p.x < cx1 && p.z > cz0 && p.z < cz1;
                let in_sofa = p.x > sx0 && p.x < sx1 && p.z > sz0 && p.z < sz1;
                assert!(!in_coffee, "path clipped inside CoffeeTable at {p:?}!");
                assert!(!in_sofa, "path clipped inside Sofa at {p:?}!");
            }
        }

        // Clicking `WalkHere` directly INSIDE the CoffeeTable snaps to the nearest walkable cell!
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::WalkHere,
            coffee.pos,
            1,
            None,
            None
        ));
        let snapped_goal = eng.sims[0].queue[0].target_pos;
        assert!(
            nav_grid.is_point_walkable(snapped_goal, 1),
            "WalkHere inside blocked furniture must snap to a walkable cell!"
        );
        assert!(
            snapped_goal.distance(coffee.pos) >= 0.5,
            "snapped WalkHere destination must lie cleanly outside CoffeeTable!"
        );
    }

    #[test]
    fn bed_and_sofa_run_full_entering_performing_exiting_transitions_even_on_cancel() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;

        // ── 1. Master Double Bed: Approaching -> Entering -> Performing -> Cancel -> Exiting -> Idle ──
        let bed = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::DoubleBed)
            .expect("DoubleBed")
            .clone();
        // Place Steve upstairs right near the Master Bedroom doorway for fast deterministic check
        eng.sims[0].pos = Vec3::new(origin.x as f32 - 3.6, bed.pos.y, origin.z as f32 - 4.5);
        eng.sims[0].floor = 2;

        assert!(eng.enqueue_action(
            0,
            SimsActionKind::SleepInBed,
            bed.interact_pos,
            bed.floor,
            Some(bed.id),
            None
        ));

        let mut saw_bed_entering = false;
        let mut saw_bed_performing = false;
        let mut canceled_bed = false;
        let mut saw_bed_exiting = false;
        let mut saw_bed_stretch_zone = false;

        for _ in 0..200 {
            let _ = eng.tick(0.05, SimsInput::default());
            let sim = &eng.sims[0];
            if let Some(front) = sim.queue.first() {
                match front.phase {
                    SimActionPhase::Entering => {
                        saw_bed_entering = true;
                        assert_eq!(sim.pose, SimPoseKind::TransitionBed);
                        assert!(!sim.transition_exiting);
                        assert!((0.0..=1.0).contains(&sim.transition_blend));
                    }
                    SimActionPhase::Performing => {
                        saw_bed_performing = true;
                        assert_eq!(sim.pose, SimPoseKind::Sleeping);
                        assert!(sim.pos.distance(bed.interact_pos) < 0.05);
                        if !canceled_bed && front.elapsed_s >= 0.4 {
                            let id = front.id;
                            assert!(eng.cancel_queued_action(0, id));
                            canceled_bed = true;
                            // Cancel MUST enter Exiting, NOT pop immediately!
                            assert_eq!(eng.sims[0].queue.len(), 1);
                            assert_eq!(eng.sims[0].queue[0].phase, SimActionPhase::Exiting);
                        }
                    }
                    SimActionPhase::Exiting => {
                        saw_bed_exiting = true;
                        assert_eq!(sim.pose, SimPoseKind::TransitionBed);
                        assert!(sim.transition_exiting);
                        if sim.transition_blend < 0.22 && sim.transition_blend > 0.0 {
                            saw_bed_stretch_zone = true;
                        }
                    }
                    SimActionPhase::Approaching => {}
                }
            } else if canceled_bed {
                break;
            }
        }

        assert!(saw_bed_entering, "Bed must run SimActionPhase::Entering!");
        assert!(saw_bed_performing, "Bed must reach SimActionPhase::Performing!");
        assert!(canceled_bed, "Bed sleep must be canceled mid-Performing!");
        assert!(saw_bed_exiting, "Canceling Bed sleep must run smooth SimActionPhase::Exiting!");
        assert!(
            saw_bed_stretch_zone,
            "Bed Exiting must pass through morning stretch blend (< 0.22)!"
        );
        assert!(eng.sims[0].queue.is_empty());
        assert_eq!(eng.sims[0].pose, SimPoseKind::Idle);
        assert!(!eng.sims[0].transition_exiting);
        assert!(eng.sims[0].transition_blend.abs() < 1e-4);
        assert!(
            eng.sims[0].pos.distance(bed.approach_pos) < 0.15,
            "Sim must finish Bed exit standing cleanly at bed.approach_pos!"
        );

        // ── 2. Living Room Sofa: Approaching -> Entering -> Performing -> Natural Exiting -> Idle ──
        let sofa = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::Sofa)
            .expect("Sofa")
            .clone();
        eng.sims[1].pos = Vec3::new(origin.x as f32 - 4.4, sofa.pos.y, origin.z as f32 - 0.5);
        eng.sims[1].floor = 1;

        assert!(eng.enqueue_action(
            1,
            SimsActionKind::SitAndRelax,
            sofa.interact_pos,
            sofa.floor,
            Some(sofa.id),
            None
        ));

        let mut saw_sofa_entering = false;
        let mut saw_sofa_performing = false;
        let mut saw_sofa_exiting = false;
        for _ in 0..240 {
            let _ = eng.tick(0.05, SimsInput::default());
            let sim = &eng.sims[1];
            if let Some(front) = sim.queue.first() {
                match front.phase {
                    SimActionPhase::Entering => {
                        saw_sofa_entering = true;
                        assert_eq!(sim.pose, SimPoseKind::TransitionSeat);
                        assert!(!sim.transition_exiting);
                    }
                    SimActionPhase::Performing => {
                        saw_sofa_performing = true;
                        assert_eq!(sim.pose, SimPoseKind::Sitting);
                        assert!(sim.pos.distance(sofa.interact_pos) < 0.05);
                    }
                    SimActionPhase::Exiting => {
                        saw_sofa_exiting = true;
                        assert_eq!(sim.pose, SimPoseKind::TransitionSeat);
                        assert!(sim.transition_exiting);
                    }
                    SimActionPhase::Approaching => {}
                }
            } else if saw_sofa_performing {
                break;
            }
        }
        assert!(saw_sofa_entering, "Sofa must run Entering!");
        assert!(saw_sofa_performing, "Sofa must run Performing!");
        assert!(saw_sofa_exiting, "Sofa must run Exiting!");
        assert!(eng.sims[1].queue.is_empty());
        assert_eq!(eng.sims[1].pose, SimPoseKind::Idle);
        assert!(
            eng.sims[1].pos.distance(sofa.approach_pos) < 0.15,
            "Sim must step cleanly back to sofa.approach_pos after standing up!"
        );

        // ── 3. Verify V3 PaintCanvas earns +§120 & Masterpiece (+2) + PlayPiano plays harp chords ──
        let easel = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::PaintingEasel)
            .expect("PaintingEasel")
            .clone();
        let before_money = eng.simoleons;
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::PaintCanvas,
            easel.interact_pos,
            easel.floor,
            Some(easel.id),
            None
        ));
        let mut saw_painting_pose = false;
        for _ in 0..300 {
            let _ = eng.tick(0.05, SimsInput::default());
            if eng.sims[0].pose == SimPoseKind::PaintingEasel {
                saw_painting_pose = true;
            }
            if eng.sims[0].queue.is_empty() {
                break;
            }
        }
        assert!(saw_painting_pose, "PaintCanvas must use SimPoseKind::PaintingEasel!");
        assert_eq!(eng.simoleons, before_money + 120, "PaintCanvas must earn +§120!");
        assert!(
            eng.sims[0]
                .moodlets
                .iter()
                .any(|m| m.title == "Masterpiece" && m.strength == 2),
            "PaintCanvas must grant Masterpiece (+2) moodlet!"
        );

        let piano = eng
            .objects
            .iter()
            .find(|o| o.kind == SimsPropKind::UprightPiano)
            .expect("UprightPiano")
            .clone();
        assert!(eng.enqueue_action(
            1,
            SimsActionKind::PlayPiano,
            piano.interact_pos,
            piano.floor,
            Some(piano.id),
            None
        ));
        let mut saw_piano_pose = false;
        let mut saw_harp_chord = false;
        for _ in 0..320 {
            let step = eng.tick(0.05, SimsInput::default());
            if eng.sims[1].pose == SimPoseKind::PlayingPiano {
                saw_piano_pose = true;
            }
            if step
                .sounds
                .iter()
                .any(|s| s.sound_id == "minecraft:block.note_block.harp")
            {
                saw_harp_chord = true;
            }
            if eng.sims[1].queue.is_empty() {
                break;
            }
        }
        assert!(saw_piano_pose, "PlayPiano must use SimPoseKind::PlayingPiano!");
        assert!(saw_harp_chord, "PlayPiano must play harp chords!");
    }

    #[test]
    fn two_sim_social_chat_synchronizes_both_sims_facing_and_alternating_speaking_listening() {
        let origin = IVec3::new(0, 64, 0);
        let mut eng = SimsEngine::new(origin);
        eng.start_demo();
        eng.config.autonomy_enabled = false;

        // Place Steve & Alex in the Living Room / Foyer with clear space
        let y1 = (origin.y + SIMS_FLOOR1_Y_OFFSET) as f32;
        eng.sims[0].pos = Vec3::new(origin.x as f32 - 4.0, y1, origin.z as f32 + 2.5);
        eng.sims[1].pos = Vec3::new(origin.x as f32 - 1.0, y1, origin.z as f32 + 3.0);
        eng.sims[0].needs.social = 30.0;
        eng.sims[0].needs.fun = 40.0;
        eng.sims[1].needs.social = 35.0;
        eng.sims[1].needs.fun = 45.0;

        // Steve queues TellJoke targeting Alex
        let alex_pos = eng.sims[1].pos;
        assert!(eng.enqueue_action(
            0,
            SimsActionKind::TellJoke,
            alex_pos,
            1,
            None,
            Some(1)
        ));

        // Alex MUST immediately recognize Steve as social partner & show greeting bubble!
        assert_eq!(eng.sims[1].social_partner_idx, Some(0));
        assert!(
            eng.sims[1]
                .speech_bubble
                .as_ref()
                .is_some_and(|(txt, _)| txt.contains("Oh, hey")),
            "partner Sim should immediately display friendly greeting bubble!"
        );

        let mut saw_turn0_steve_speaks_alex_listens = false;
        let mut saw_turn1_alex_speaks_steve_listens = false;
        let mut saw_plus_plus_particles = false;
        let mut checked_facing_alignment = false;

        for _ in 0..260 {
            let _ = eng.tick(0.05, SimsInput::default());
            if eng.sims[0]
                .queue
                .first()
                .is_some_and(|q| q.phase == SimActionPhase::Performing)
            {
                let a = &eng.sims[0];
                let b = &eng.sims[1];

                // Both Sims must face each other directly (`dot > 0.98`)!
                let dir_ab = Vec3::new(b.pos.x - a.pos.x, 0.0, b.pos.z - a.pos.z).normalize();
                let fwd_a = forward_from_yaw(a.yaw_deg).normalize();
                let fwd_b = forward_from_yaw(b.yaw_deg).normalize();
                assert!(
                    fwd_a.dot(dir_ab) > 0.98,
                    "Steve must face Alex directly during chat! dot={}",
                    fwd_a.dot(dir_ab)
                );
                assert!(
                    fwd_b.dot(-dir_ab) > 0.98,
                    "Alex must face Steve directly during chat! dot={}",
                    fwd_b.dot(-dir_ab)
                );
                checked_facing_alignment = true;

                if a.pose == SimPoseKind::Chatting
                    && a.social_speaking
                    && b.pose == SimPoseKind::Listening
                    && !b.social_speaking
                {
                    saw_turn0_steve_speaks_alex_listens = true;
                }
                if b.pose == SimPoseKind::Chatting
                    && b.social_speaking
                    && a.pose == SimPoseKind::Listening
                    && !a.social_speaking
                {
                    saw_turn1_alex_speaks_steve_listens = true;
                }
            }
            if eng
                .particles
                .iter()
                .any(|p| p.text.as_deref() == Some("++"))
            {
                saw_plus_plus_particles = true;
            }
            if eng.sims[0].queue.is_empty() {
                break;
            }
        }

        assert!(checked_facing_alignment, "both Sims must enter synchronized Performing chat!");
        assert!(
            saw_turn0_steve_speaks_alex_listens,
            "Turn 0 must have Steve Chatting (speaking) and Alex Listening!"
        );
        assert!(
            saw_turn1_alex_speaks_steve_listens,
            "Turn 1 must alternate to Alex Chatting (speaking) and Steve Listening!"
        );
        assert!(
            saw_plus_plus_particles,
            "Synchronized social chat must emit floating green ++ particles!"
        );
        assert!(eng.sims[0].needs.social > 65.0 && eng.sims[0].needs.fun > 75.0);
        assert!(eng.sims[1].needs.social > 70.0 && eng.sims[1].needs.fun > 75.0);
        assert_eq!(eng.sims[0].social_partner_idx, None);
        assert_eq!(eng.sims[1].social_partner_idx, None);
        assert!(!eng.sims[0].social_speaking);
        assert!(!eng.sims[1].social_speaking);
    }
}
