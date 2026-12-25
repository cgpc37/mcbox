//! Hand-crafted **2-Story Classic American Suburban House** (`49 × 49` cave-free lot),
//! dynamic camera-aware Floor (`1F / 2F / Roof`) & Wall (`Walls Up / Cutaway / Walls Down`)
//! cutaway diffing, and collision-free interactive furniture placements for
//! **BlockSims — Suburban Life**.

use glam::{IVec3, Vec3};
use std::collections::BTreeMap;

use super::types::{
    HouseBlockRole, HouseBlueprintCell, SIMS_FLOOR1_Y_OFFSET, SIMS_FLOOR2_Y_OFFSET,
    SIMS_LOT_HALF_EXTENT, SimsFloorView, SimsObject, SimsPropKind, SimsWallMode, WallSide,
};

const HOUSE_MIN_X: i32 = -10;
const HOUSE_MAX_X: i32 = 10;
const HOUSE_MIN_Z: i32 = -8;
const HOUSE_MAX_Z: i32 = 6;

/// Maps Minecraft camera yaw (`cam_yaw_deg`, where the camera looks along `(-sin(yaw), cos(yaw))`
/// from offset `(+sin(yaw), -cos(yaw)) * dist`) into 4 camera-view quadrants (`0..=3`) indicating
/// which TWO adjacent exterior walls are closest to the camera:
/// - `0` = South (`+Z`) + East (`+X`)
/// - `1` = South (`+Z`) + West (`-X`) *(default `-135°` isometric view)*
/// - `2` = North (`-Z`) + West (`-X`)
/// - `3` = North (`-Z`) + East (`+X`)
pub fn cutaway_quadrant_for_yaw(cam_yaw_deg: f32) -> u8 {
    let yaw_r = cam_yaw_deg.to_radians();
    // Vector from target toward camera in XZ: `-forward_xz = (+sin(yaw), -cos(yaw))`.
    let to_cam_x = yaw_r.sin();
    let to_cam_z = -yaw_r.cos();
    match (to_cam_z >= 0.0, to_cam_x >= 0.0) {
        (true, true) => 0,   // South + East
        (true, false) => 1,  // South + West
        (false, false) => 2, // North + West
        (false, true) => 3,  // North + East
    }
}

#[inline]
fn cutaway_hidden_sides(quadrant: u8) -> (WallSide, WallSide) {
    match quadrant & 3 {
        0 => (WallSide::South, WallSide::East),
        1 => (WallSide::South, WallSide::West),
        2 => (WallSide::North, WallSide::West),
        _ => (WallSide::North, WallSide::East),
    }
}

#[inline]
fn is_cutaway_hidden_side(side: WallSide, quadrant: u8) -> bool {
    let (a, b) = cutaway_hidden_sides(quadrant);
    side == a || side == b
}

/// Resolves the desired Minecraft block ID (`&entry.block_id` or `"minecraft:air"`) for a single
/// blueprint cell given `(floor_view, wall_mode, cutaway_quadrant)`.
fn resolve_blueprint_block(
    entry: &HouseBlueprintCell,
    floor_view: SimsFloorView,
    wall_mode: SimsWallMode,
    quadrant: u8,
) -> &str {
    let visible = match entry.role {
        HouseBlockRole::Permanent | HouseBlockRole::Floor1Base => true,
        HouseBlockRole::Floor2Base => floor_view >= SimsFloorView::Floor2,
        HouseBlockRole::Roof => floor_view == SimsFloorView::Roof,
        HouseBlockRole::Floor1Wall {
            side,
            height_above_floor,
        } => match wall_mode {
            SimsWallMode::WallsUp => true,
            SimsWallMode::WallsDown => height_above_floor <= 1,
            SimsWallMode::Cutaway => {
                if floor_view >= SimsFloorView::Floor2 {
                    // Keep Floor 1 walls standing cleanly so Floor 2 never floats!
                    true
                } else if side == WallSide::Interior {
                    height_above_floor <= 2
                } else if is_cutaway_hidden_side(side, quadrant) {
                    height_above_floor <= 1
                } else {
                    true
                }
            }
        },
        HouseBlockRole::Floor2Wall {
            side,
            height_above_floor,
        } => {
            if floor_view == SimsFloorView::Floor1 {
                false
            } else {
                match wall_mode {
                    SimsWallMode::WallsUp => true,
                    SimsWallMode::WallsDown => height_above_floor <= 1,
                    SimsWallMode::Cutaway => {
                        if floor_view == SimsFloorView::Roof {
                            // Keep Floor 2 walls standing cleanly to support the pitched roof!
                            true
                        } else if side == WallSide::Interior {
                            height_above_floor <= 2
                        } else if is_cutaway_hidden_side(side, quadrant) {
                            height_above_floor <= 1
                        } else {
                            true
                        }
                    }
                }
            }
        }
    };

    if visible {
        entry.block_id.as_str()
    } else {
        "minecraft:air"
    }
}

/// Computes the minimal `(IVec3, String)` block patch required to transition `current` to the
/// desired `(floor_view, wall_mode, cam_yaw_deg)` state, updating `current` in place.
pub fn compute_cutaway_delta(
    blueprint: &[HouseBlueprintCell],
    current: &mut BTreeMap<[i32; 3], String>,
    floor_view: SimsFloorView,
    wall_mode: SimsWallMode,
    cam_yaw_deg: f32,
) -> Vec<(IVec3, String)> {
    let quad = cutaway_quadrant_for_yaw(cam_yaw_deg);
    let mut delta = Vec::new();
    for entry in blueprint {
        let desired = resolve_blueprint_block(entry, floor_view, wall_mode, quad);
        let key = entry.cell.to_array();
        let unchanged = current
            .get(&key)
            .is_some_and(|existing| existing == desired);
        if !unchanged {
            let owned = desired.to_owned();
            current.insert(key, owned.clone());
            delta.push((entry.cell, owned));
        }
    }
    delta
}

/// Builds the full initial world block list for stamping the cave-free suburban lot and 2-story
/// house at the specified initial `(floor_view, wall_mode, cam_yaw_deg)`.
pub fn build_sims_initial_world_blocks(
    origin: IVec3,
    floor_view: SimsFloorView,
    wall_mode: SimsWallMode,
    cam_yaw_deg: f32,
) -> Vec<(IVec3, String)> {
    let blueprint = build_sims_suburban_blueprint(origin);
    let quad = cutaway_quadrant_for_yaw(cam_yaw_deg);
    let mut out = Vec::with_capacity(blueprint.len());
    for entry in &blueprint {
        let block = resolve_blueprint_block(entry, floor_view, wall_mode, quad);
        if block != "minecraft:air" {
            out.push((entry.cell, block.to_owned()));
        }
    }
    out
}

struct BlueprintBuilder {
    origin: IVec3,
    cells: BTreeMap<[i32; 3], HouseBlueprintCell>,
}

impl BlueprintBuilder {
    fn new(origin: IVec3) -> Self {
        Self {
            origin,
            cells: BTreeMap::new(),
        }
    }

    #[inline]
    fn set(&mut self, rx: i32, ry: i32, rz: i32, block_id: &str, role: HouseBlockRole) {
        let cell = self.origin + IVec3::new(rx, ry, rz);
        self.cells.insert(
            cell.to_array(),
            HouseBlueprintCell {
                cell,
                block_id: block_id.to_owned(),
                role,
            },
        );
    }

    #[inline]
    fn clear(&mut self, rx: i32, ry: i32, rz: i32) {
        let cell = self.origin + IVec3::new(rx, ry, rz);
        self.cells.remove(&cell.to_array());
    }

    fn into_vec(self) -> Vec<HouseBlueprintCell> {
        self.cells.into_values().collect()
    }
}

/// Builds the complete **100% cave-free** 2-Story Classic American Suburban House blueprint
/// on a `49 × 49` suburban lot (`rel_x, rel_z in -24..=24`, surface at `origin.y = 64`).
pub fn build_sims_suburban_blueprint(origin: IVec3) -> Vec<HouseBlueprintCell> {
    let mut b = BlueprintBuilder::new(origin);

    // ── 1. Solid Cave-Free Subsurface & Suburban Lot Exterior (`Permanent`) ─────────────
    build_suburban_lot(&mut b);

    // ── 2. Front Covered Wooden Porch, Backyard Patio, Trees & Landscaping ──────────────
    build_porch_patio_and_yard(&mut b);

    // ── 3. Floor 1 Slab, Interior Staircase & Kitchen Counters (`Floor1Base`) ───────────
    build_floor1_base(&mut b);

    // ── 4. Floor 1 Exterior & Interior Walls + Windows + Shutters (`Floor1Wall`) ────────
    build_floor1_walls(&mut b);

    // ── 5. Floor 2 Slab, Stairwell Cutout, Railings & Porch Awning (`Floor2Base`) ───────
    build_floor2_base(&mut b);

    // ── 6. Floor 2 Exterior & Interior Walls + Windows + Shutters (`Floor2Wall`) ────────
    build_floor2_walls(&mut b);

    // ── 7. Pitched American Suburban Gable Roof, Front Dormer & Brick Chimney (`Roof`) ──
    build_pitched_gable_roof(&mut b);

    b.into_vec()
}

fn build_suburban_lot(b: &mut BlueprintBuilder) {
    let half = SIMS_LOT_HALF_EXTENT;
    for rx in -half..=half {
        for rz in -half..=half {
            // 100% cave-free solid foundation strata beneath the entire 49×49 suburban plot.
            b.set(rx, -4, rz, "minecraft:bedrock", HouseBlockRole::Permanent);
            b.set(rx, -3, rz, "minecraft:stone", HouseBlockRole::Permanent);
            b.set(rx, -2, rz, "minecraft:stone", HouseBlockRole::Permanent);
            b.set(rx, -1, rz, "minecraft:dirt", HouseBlockRole::Permanent);

            // Surface layer at ry = 0 (y = 64)
            let surface = if (18..=24).contains(&rz) {
                // Asphalt suburban street with dashed yellow center stripe at rz = 21.
                if rz == 21 && (rx + half).rem_euclid(5) < 3 {
                    "minecraft:yellow_concrete"
                } else {
                    "minecraft:gray_concrete"
                }
            } else if (16..=17).contains(&rz) {
                // Concrete sidewalk with smooth driveway apron on the right.
                if (6..=10).contains(&rx) {
                    "minecraft:light_gray_concrete"
                } else {
                    "minecraft:smooth_stone"
                }
            } else if (5..=11).contains(&rx) && (7..=15).contains(&rz) {
                // Concrete suburban driveway bordered by crisp stone bricks.
                if rx == 5 || rx == 11 {
                    "minecraft:stone_bricks"
                } else {
                    "minecraft:light_gray_concrete"
                }
            } else if (-2..=0).contains(&rx) && (10..=15).contains(&rz) {
                // Rustic stone front walkway from sidewalk to porch entry steps.
                if (rx + rz).rem_euclid(3) == 0 {
                    "minecraft:cobblestone"
                } else {
                    "minecraft:andesite"
                }
            } else {
                // Mowed striped American suburban lawn!
                let stripe = ((rx + half) / 2).rem_euclid(2) == 0;
                if stripe {
                    "minecraft:grass_block"
                } else {
                    "minecraft:moss_block"
                }
            };
            b.set(rx, 0, rz, surface, HouseBlockRole::Permanent);
        }
    }
}

fn build_porch_patio_and_yard(b: &mut BlueprintBuilder) {
    // ── Front Covered Wooden Porch (`rx in -9..=4, rz in 7..=9`) ────────────────────────
    for rx in -9..=4 {
        for rz in 7..=9 {
            b.set(rx, 0, rz, "minecraft:oak_planks", HouseBlockRole::Permanent);
        }
    }
    // Entry steps leading from stone walkway onto porch deck (`rx in -2..=0, rz = 10`)
    for rx in -2..=0 {
        b.set(
            rx,
            0,
            10,
            "minecraft:oak_stairs[facing=north,half=bottom]",
            HouseBlockRole::Permanent,
        );
    }
    // Porch front railings (`rz = 9`, leaving walkway entrance `rx in -2..=0` wide open!)
    for rx in -8..=-4 {
        b.set(
            rx,
            1,
            9,
            "minecraft:birch_fence[east=true,west=true]",
            HouseBlockRole::Permanent,
        );
    }
    for rx in 2..=3 {
        b.set(
            rx,
            1,
            9,
            "minecraft:birch_fence[east=true,west=true]",
            HouseBlockRole::Permanent,
        );
    }
    // Porch side railings (`rx = -9` and `rx = 4`, `rz = 7..=8`)
    for rz in 7..=8 {
        b.set(
            -9,
            1,
            rz,
            "minecraft:birch_fence[north=true,south=true]",
            HouseBlockRole::Permanent,
        );
        b.set(
            4,
            1,
            rz,
            "minecraft:birch_fence[north=true,south=true]",
            HouseBlockRole::Permanent,
        );
    }
    // Classic white suburban porch columns (`quartz_pillar`) at `rx in [-9, -3, 1, 4], rz = 9`:
    // Plinths (`ry = 1`) are permanent; upper shafts (`ry = 2..=4`) follow South wall cutaway so
    // `Floor1` Cutaway stays completely unobstructed while `Floor2`/`Roof`/`WallsUp` display full columns!
    for &cx in &[-9, -3, 1, 4] {
        b.set(
            cx,
            1,
            9,
            "minecraft:quartz_pillar",
            HouseBlockRole::Permanent,
        );
        for ry in 2..=4 {
            b.set(
                cx,
                ry,
                9,
                "minecraft:quartz_pillar",
                HouseBlockRole::Floor1Wall {
                    side: WallSide::South,
                    height_above_floor: ry as u8,
                },
            );
        }
    }
    // Warm porch lanterns flanking the front door (`rx = -2` & `rx = 1, rz = 7`)
    b.set(-2, 1, 7, "minecraft:lantern", HouseBlockRole::Permanent);
    b.set(1, 1, 7, "minecraft:lantern", HouseBlockRole::Permanent);

    // ── Backyard Wooden Patio Deck (`rx in 1..=9, rz in -13..=-9`) ──────────────────────
    for rx in 1..=9 {
        for rz in -13..=-9 {
            b.set(
                rx,
                0,
                rz,
                "minecraft:spruce_planks",
                HouseBlockRole::Permanent,
            );
        }
    }
    // Subtle corner deck lanterns framing the backyard BBQ patio
    b.set(1, 1, -13, "minecraft:lantern", HouseBlockRole::Permanent);
    b.set(9, 1, -13, "minecraft:lantern", HouseBlockRole::Permanent);

    // ── White Suburban Picket Fence Perimeter (`birch_fence` + `quartz_pillar` posts) ───
    // Backyard North fence (`rz = -21, rx in -21..=21`)
    for rx in -21i32..=21 {
        if rx == -21 || rx == 21 || (rx + 21).rem_euclid(6) == 0 {
            b.set(
                rx,
                1,
                -21,
                "minecraft:quartz_pillar",
                HouseBlockRole::Permanent,
            );
            b.set(
                rx,
                2,
                -21,
                "minecraft:quartz_slab[type=bottom]",
                HouseBlockRole::Permanent,
            );
        } else {
            b.set(
                rx,
                1,
                -21,
                "minecraft:birch_fence[east=true,west=true]",
                HouseBlockRole::Permanent,
            );
        }
    }
    // Left (`rx = -21`) and Right (`rx = 21`) side yard fences (`rz in -20..=14`)
    for &fx in &[-21i32, 21] {
        for rz in -20i32..=14 {
            if rz == 14 || (rz + 21).rem_euclid(7) == 0 {
                b.set(
                    fx,
                    1,
                    rz,
                    "minecraft:quartz_pillar",
                    HouseBlockRole::Permanent,
                );
                b.set(
                    fx,
                    2,
                    rz,
                    "minecraft:quartz_slab[type=bottom]",
                    HouseBlockRole::Permanent,
                );
            } else {
                b.set(
                    fx,
                    1,
                    rz,
                    "minecraft:birch_fence[north=true,south=true]",
                    HouseBlockRole::Permanent,
                );
            }
        }
    }
    // Short front-yard decorative picket return wings (`rz = 14`, leaving walkway & driveway open)
    for rx in -20..=-12 {
        if rx == -12 {
            b.set(
                rx,
                1,
                14,
                "minecraft:quartz_pillar",
                HouseBlockRole::Permanent,
            );
            b.set(
                rx,
                2,
                14,
                "minecraft:quartz_slab[type=bottom]",
                HouseBlockRole::Permanent,
            );
        } else {
            b.set(
                rx,
                1,
                14,
                "minecraft:birch_fence[east=true,west=true]",
                HouseBlockRole::Permanent,
            );
        }
    }
    for rx in 14..=20 {
        if rx == 14 {
            b.set(
                rx,
                1,
                14,
                "minecraft:quartz_pillar",
                HouseBlockRole::Permanent,
            );
            b.set(
                rx,
                2,
                14,
                "minecraft:quartz_slab[type=bottom]",
                HouseBlockRole::Permanent,
            );
        } else {
            b.set(
                rx,
                1,
                14,
                "minecraft:birch_fence[east=true,west=true]",
                HouseBlockRole::Permanent,
            );
        }
    }

    // ── Trimmed Front Porch & West Yard Hedges (`flowering_azalea_leaves` & `oak_leaves`) ──
    // Leave `rx = -4..-3` and `rx = 2..=3` at `rz = 10` clear for the 2 Cedar Flower Planters!
    for (idx, rx) in (-9..=-5).enumerate() {
        b.set(rx, 0, 10, "minecraft:grass_block", HouseBlockRole::Permanent);
        let hedge = if idx % 2 == 0 {
            "minecraft:flowering_azalea_leaves[persistent=true]"
        } else {
            "minecraft:oak_leaves[persistent=true]"
        };
        b.set(rx, 1, 10, hedge, HouseBlockRole::Permanent);
    }
    b.set(4, 0, 10, "minecraft:grass_block", HouseBlockRole::Permanent);
    b.set(
        4,
        1,
        10,
        "minecraft:flowering_azalea_leaves[persistent=true]",
        HouseBlockRole::Permanent,
    );

    // West porch & house foundation trimmed hedge (`rx = -11, rz in -7..=9`)
    for (idx, rz) in (-7..=9).enumerate() {
        b.set(-11, 0, rz, "minecraft:grass_block", HouseBlockRole::Permanent);
        let hedge = if idx % 3 == 0 {
            "minecraft:flowering_azalea_leaves[persistent=true]"
        } else {
            "minecraft:oak_leaves[persistent=true]"
        };
        b.set(-11, 1, rz, hedge, HouseBlockRole::Permanent);
    }

    // Subtle front/side wildflower border accents
    let accent_flowers: [(i32, i32, &str); 6] = [
        (-10, 10, "minecraft:poppy"),
        (-12, 6, "minecraft:cornflower"),
        (-12, 2, "minecraft:oxeye_daisy"),
        (-12, -5, "minecraft:dandelion"),
        (12, 8, "minecraft:poppy"),
        (12, 11, "minecraft:cornflower"),
    ];
    for (fx, fz, plant) in accent_flowers {
        b.set(fx, 0, fz, "minecraft:grass_block", HouseBlockRole::Permanent);
        b.set(fx, 1, fz, plant, HouseBlockRole::Permanent);
    }

    // ── Cozy Stone Birdbath in Front-Left Lawn (`rx = -14, rz = 8`) ─────────────────────
    b.set(-14, 0, 8, "minecraft:grass_block", HouseBlockRole::Permanent);
    b.set(
        -14,
        1,
        8,
        "minecraft:stone_brick_wall",
        HouseBlockRole::Permanent,
    );
    b.set(
        -14,
        2,
        8,
        "minecraft:water_cauldron[level=3]",
        HouseBlockRole::Permanent,
    );

    // ── Cute Wooden Doghouse in West Side Yard (`rx = -15..-13, rz = -4..-2`) ───────────
    for rx in -15..=-13 {
        for rz in -4..=-2 {
            b.set(rx, 0, rz, "minecraft:oak_planks", HouseBlockRole::Permanent);
        }
        // Back wall (`rz = -4`)
        b.set(
            rx,
            1,
            -4,
            "minecraft:spruce_planks",
            HouseBlockRole::Permanent,
        );
    }
    // Left & right doghouse side walls (`rz = -3..-2`)
    for rz in -3..=-2 {
        b.set(
            -15,
            1,
            rz,
            "minecraft:spruce_planks",
            HouseBlockRole::Permanent,
        );
        b.set(
            -13,
            1,
            rz,
            "minecraft:spruce_planks",
            HouseBlockRole::Permanent,
        );
    }
    // Cozy red pup bed inside doghouse (front opening at `rx = -14, rz = -2` stays clear!)
    b.set(-14, 1, -3, "minecraft:red_carpet", HouseBlockRole::Permanent);
    // Pitched dark-oak mini roof (`ry = 2..3`, cleanly below nearby birch canopy `ry >= 4`)
    for rz in -4..=-2 {
        b.set(
            -15,
            2,
            rz,
            "minecraft:dark_oak_stairs[facing=east,half=bottom]",
            HouseBlockRole::Permanent,
        );
        b.set(
            -14,
            2,
            rz,
            "minecraft:dark_oak_planks",
            HouseBlockRole::Permanent,
        );
        b.set(
            -13,
            2,
            rz,
            "minecraft:dark_oak_stairs[facing=west,half=bottom]",
            HouseBlockRole::Permanent,
        );
        b.set(
            -14,
            3,
            rz,
            "minecraft:dark_oak_slab[type=bottom]",
            HouseBlockRole::Permanent,
        );
    }

    let back_beds: [(i32, i32, &str); 10] = [
        (-9, -9, "minecraft:flowering_azalea"),
        (-7, -9, "minecraft:poppy"),
        (-5, -9, "minecraft:azalea"),
        (-3, -9, "minecraft:cornflower"),
        (-1, -9, "minecraft:flowering_azalea"),
        (-14, -18, "minecraft:oxeye_daisy"),
        (-12, -19, "minecraft:dandelion"),
        (13, -18, "minecraft:poppy"),
        (14, -17, "minecraft:cornflower"),
        (15, 11, "minecraft:flowering_azalea"),
    ];
    for (fx, fz, plant) in back_beds {
        b.set(fx, 0, fz, "minecraft:grass_block", HouseBlockRole::Permanent);
        b.set(fx, 1, fz, plant, HouseBlockRole::Permanent);
    }

    // ── 4 Lush Backyard & Sideyard Oak & Birch Trees (`|rx| >= 16`, clear of house) ─────
    place_suburban_tree(b, -16, -15, false, 5); // NW Backyard Oak
    place_suburban_tree(b, 16, -15, true, 5); // NE Backyard Birch
    place_suburban_tree(b, -17, -2, true, 5); // West Sideyard Birch
    place_suburban_tree(b, 17, 6, false, 5); // East Sideyard Oak
}

fn place_suburban_tree(
    b: &mut BlueprintBuilder,
    tx: i32,
    tz: i32,
    is_birch: bool,
    trunk_h: i32,
) {
    let log = if is_birch {
        "minecraft:birch_log"
    } else {
        "minecraft:oak_log"
    };
    let leaves = if is_birch {
        "minecraft:birch_leaves[persistent=true]"
    } else {
        "minecraft:oak_leaves[persistent=true]"
    };

    b.set(tx, 0, tz, "minecraft:dirt", HouseBlockRole::Permanent);
    for ry in 1..=trunk_h {
        b.set(tx, ry, tz, log, HouseBlockRole::Permanent);
    }

    // Lower & mid lush canopy layers
    for dy in (trunk_h - 1)..=trunk_h {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx == 0 && dz == 0 && dy <= trunk_h {
                    continue;
                }
                if dx.abs() == 2 && dz.abs() == 2 {
                    continue;
                }
                b.set(tx + dx, dy, tz + dz, leaves, HouseBlockRole::Permanent);
            }
        }
    }
    // Upper rounded crown
    for dx in -1..=1 {
        for dz in -1..=1 {
            b.set(
                tx + dx,
                trunk_h + 1,
                tz + dz,
                leaves,
                HouseBlockRole::Permanent,
            );
        }
    }
    b.set(tx, trunk_h + 2, tz, leaves, HouseBlockRole::Permanent);
    b.set(tx + 1, trunk_h + 2, tz, leaves, HouseBlockRole::Permanent);
    b.set(tx - 1, trunk_h + 2, tz, leaves, HouseBlockRole::Permanent);
    b.set(tx, trunk_h + 2, tz + 1, leaves, HouseBlockRole::Permanent);
    b.set(tx, trunk_h + 2, tz - 1, leaves, HouseBlockRole::Permanent);
}

fn build_floor1_base(b: &mut BlueprintBuilder) {
    // ── Floor 1 Foundation & Interior Floor Slabs (`ry = 0`, `y = 64`) ──────────────────
    for rx in HOUSE_MIN_X..=HOUSE_MAX_X {
        for rz in HOUSE_MIN_Z..=HOUSE_MAX_Z {
            let on_perimeter =
                rx == HOUSE_MIN_X || rx == HOUSE_MAX_X || rz == HOUSE_MIN_Z || rz == HOUSE_MAX_Z;
            let block = if on_perimeter {
                // Keep crisp oak threshold right under the front & backyard doorways
                if (rz == HOUSE_MAX_Z && (-1..=0).contains(&rx))
                    || (rz == HOUSE_MIN_Z && (5..=6).contains(&rx))
                {
                    "minecraft:oak_planks"
                } else {
                    "minecraft:stone_bricks"
                }
            } else if (-9..=-2).contains(&rx) {
                // Living Room warm hardwood floor
                "minecraft:oak_planks"
            } else if (-1..=2).contains(&rx) {
                // Central Foyer & Stair Hallway bright birch hardwood
                "minecraft:stripped_birch_wood"
            } else if rz >= 1 {
                // Downstairs Powder Room crisp white & light-blue checkered tile
                if (rx + rz).rem_euclid(2) == 0 {
                    "minecraft:quartz_block"
                } else {
                    "minecraft:light_blue_terracotta"
                }
            } else if rz <= -4 {
                // Kitchen sleek smooth quartz tile floor
                "minecraft:smooth_quartz"
            } else {
                // Open Dining Area warm birch planks
                "minecraft:birch_planks"
            };
            b.set(rx, 0, rz, block, HouseBlockRole::Floor1Base);
        }
    }

    // ── Cozy Living Room Area Rug (`light_gray_carpet` + `cyan_carpet` border) ──────────
    for rx in -7..=-5 {
        for rz in -4..=-1 {
            let carpet = if rx == -7 || rx == -5 || rz == -4 || rz == -1 {
                "minecraft:cyan_carpet"
            } else {
                "minecraft:light_gray_carpet"
            };
            b.set(rx, 1, rz, carpet, HouseBlockRole::Floor1Base);
        }
    }

    // ── Real Climbable Interior Oak Staircase (`rx in 0..=1`, rising North) ─────────────
    // 5 oak_stairs[facing=north] steps at z = 1, 0, -1, -2, -3 with y = 65, 66, 67, 68, 69
    // seamlessly reaching the Floor 2 landing at z = -4..-5, y = 70!
    for step in 0..5 {
        let rz = 1 - step;
        let ry = 1 + step;
        for rx in 0..=1 {
            b.set(
                rx,
                ry,
                rz,
                "minecraft:oak_stairs[facing=north,half=bottom]",
                HouseBlockRole::Floor1Base,
            );
            if step >= 1 {
                // Solid oak stringer backing underneath each rising tread
                b.set(rx, ry - 1, rz, "minecraft:oak_planks", HouseBlockRole::Floor1Base);
            }
        }
    }

    // ── Woven Entryway Welcome Mat inside Front Door (`rx in -1..=0, rz = 5`) ───────────
    b.set(-1, 1, 5, "minecraft:brown_carpet", HouseBlockRole::Floor1Base);
    b.set(0, 1, 5, "minecraft:brown_carpet", HouseBlockRole::Floor1Base);

    // ── Powder Room Soft Bath Mat in front of Vanity Sink (`rx = 8, rz = 2`) ────────────
    b.set(8, 1, 2, "minecraft:white_carpet", HouseBlockRole::Floor1Base);

    // ── NE Corner Quartz Counter Accent (`rx = 9, rz = -7`); East wall `rz = -6..-4` left
    // completely clear so our 3D Blockbench `KitchenCounterSink` sits flush with zero overlap! ──
    b.set(9, 1, -7, "minecraft:smooth_quartz", HouseBlockRole::Floor1Base);
    // Warm kitchen corner lantern accent
    b.set(9, 2, -7, "minecraft:lantern", HouseBlockRole::Floor1Base);
}

#[inline]
fn exterior_wall_side_for_cell(rx: i32, rz: i32) -> WallSide {
    // Cyclic corner assignment so every cutaway quadrant cleanly drops the front corner
    // while keeping both standing back walls crisply capped at their outer ends!
    if rz == HOUSE_MAX_Z && rx < HOUSE_MAX_X {
        WallSide::South
    } else if rx == HOUSE_MAX_X && rz > HOUSE_MIN_Z {
        WallSide::East
    } else if rz == HOUSE_MIN_Z && rx > HOUSE_MIN_X {
        WallSide::North
    } else {
        WallSide::West
    }
}

#[inline]
fn is_house_corner(rx: i32, rz: i32) -> bool {
    (rx == HOUSE_MIN_X || rx == HOUSE_MAX_X) && (rz == HOUSE_MIN_Z || rz == HOUSE_MAX_Z)
}

fn build_floor1_walls(b: &mut BlueprintBuilder) {
    // ── Floor 1 Exterior Perimeter Walls (`ry = 1..=4`, `height_above_floor = 1..=4`) ───
    for h in 1..=4u8 {
        let ry = h as i32;
        for rx in HOUSE_MIN_X..=HOUSE_MAX_X {
            for rz in HOUSE_MIN_Z..=HOUSE_MAX_Z {
                let on_edge = rx == HOUSE_MIN_X
                    || rx == HOUSE_MAX_X
                    || rz == HOUSE_MIN_Z
                    || rz == HOUSE_MAX_Z;
                if !on_edge {
                    continue;
                }

                // Open Front Entryway (`rz = 6, rx in -1..=0, h in 1..=3`)
                if rz == HOUSE_MAX_Z && (-1..=0).contains(&rx) && h <= 3 {
                    continue;
                }
                // Open Backyard Patio Doorway (`rz = -8, rx in 5..=6, h in 1..=3`)
                if rz == HOUSE_MIN_Z && (5..=6).contains(&rx) && h <= 3 {
                    continue;
                }

                let side = exterior_wall_side_for_cell(rx, rz);
                let role = HouseBlockRole::Floor1Wall {
                    side,
                    height_above_floor: h,
                };

                // Check framed glass pane windows (`h = 2..=3`)
                let is_ns_window = (rz == HOUSE_MAX_Z
                    && (h == 2 || h == 3)
                    && ((-7..=-4).contains(&rx) || (6..=7).contains(&rx)))
                    || (rz == HOUSE_MIN_Z
                        && (h == 2 || h == 3)
                        && ((-7..=-4).contains(&rx) || (0..=2).contains(&rx)));
                let is_ew_window = (rx == HOUSE_MIN_X
                    && (h == 2 || h == 3)
                    && ((-5..=-4).contains(&rz) || (2..=3).contains(&rz)))
                    || (rx == HOUSE_MAX_X
                        && (((h == 2 || h == 3) && (-3..=-2).contains(&rz))
                            || (h == 3 && rz == 3)));

                let block = if is_ns_window {
                    "minecraft:glass_pane[east=true,west=true]"
                } else if is_ew_window {
                    "minecraft:glass_pane[north=true,south=true]"
                } else if is_house_corner(rx, rz) {
                    if h == 1 {
                        "minecraft:bricks"
                    } else {
                        "minecraft:quartz_pillar"
                    }
                } else if h == 1 {
                    // Classic red brick American suburban foundation trim
                    "minecraft:bricks"
                } else if h == 3 {
                    // Subtle clapboard siding horizontal accent
                    "minecraft:smooth_quartz"
                } else {
                    "minecraft:white_concrete"
                };

                b.set(rx, ry, rz, block, role);
            }
        }
    }

    // ── Dark Spruce Exterior Window Shutters (attached to same Floor1Wall side!) ────────
    for h in 2..=3u8 {
        let ry = h as i32;
        for &sx in &[-8, -3, 5, 8] {
            b.set(
                sx,
                ry,
                HOUSE_MAX_Z + 1,
                "minecraft:spruce_trapdoor[facing=south,half=bottom,open=true]",
                HouseBlockRole::Floor1Wall {
                    side: WallSide::South,
                    height_above_floor: h,
                },
            );
        }
        for &nx in &[-8, -3, -1, 3] {
            b.set(
                nx,
                ry,
                HOUSE_MIN_Z - 1,
                "minecraft:spruce_trapdoor[facing=north,half=bottom,open=true]",
                HouseBlockRole::Floor1Wall {
                    side: WallSide::North,
                    height_above_floor: h,
                },
            );
        }
        for &wz in &[-6, -3, 1, 4] {
            b.set(
                HOUSE_MIN_X - 1,
                ry,
                wz,
                "minecraft:spruce_trapdoor[facing=west,half=bottom,open=true]",
                HouseBlockRole::Floor1Wall {
                    side: WallSide::West,
                    height_above_floor: h,
                },
            );
        }
        for &ez in &[-4, -1] {
            b.set(
                HOUSE_MAX_X + 1,
                ry,
                ez,
                "minecraft:spruce_trapdoor[facing=east,half=bottom,open=true]",
                HouseBlockRole::Floor1Wall {
                    side: WallSide::East,
                    height_above_floor: h,
                },
            );
        }
    }

    // ── Floor 1 Interior Partition Walls (Powder Room enclosed; Kitchen openly arched!) ──
    for h in 1..=4u8 {
        let ry = h as i32;
        let role = HouseBlockRole::Floor1Wall {
            side: WallSide::Interior,
            height_above_floor: h,
        };
        let wall_block = if h == 1 {
            "minecraft:smooth_quartz"
        } else {
            "minecraft:white_concrete"
        };

        // Powder Room West partition wall along `rx = 3, rz in 0..=5` (open doorway `rz in 3..=4`)
        for rz in 0..=5 {
            if (3..=4).contains(&rz) && h <= 3 {
                continue;
            }
            b.set(3, ry, rz, wall_block, role);
        }
        // Powder Room North partition wall along `rz = 0, rx in 4..=9`
        for rx in 4..=9 {
            b.set(rx, ry, 0, wall_block, role);
        }
        // Open Kitchen archway header along `rx = 3, rz in -4..=-1` (`h = 4` lintel only!)
        if h == 4 {
            for rz in -4..=-1 {
                b.set(3, ry, rz, "minecraft:stripped_oak_wood", role);
            }
        }
    }

    // Warm interior ceiling lanterns recessed along Floor 1 interior wall headers
    b.set(
        3,
        4,
        2,
        "minecraft:glowstone",
        HouseBlockRole::Floor1Wall {
            side: WallSide::Interior,
            height_above_floor: 4,
        },
    );
    b.set(
        6,
        4,
        0,
        "minecraft:glowstone",
        HouseBlockRole::Floor1Wall {
            side: WallSide::Interior,
            height_above_floor: 4,
        },
    );
}

fn build_floor2_base(b: &mut BlueprintBuilder) {
    // ── Floor 2 Structural Floor Slab (`ry = 5`, `y = 69`) ──────────────────────────────
    for rx in HOUSE_MIN_X..=HOUSE_MAX_X {
        for rz in HOUSE_MIN_Z..=HOUSE_MAX_Z {
            // Leave open stairwell cutout `rx in 0..=1, rz in -3..=1` (keep `rz = -4` solid landing
            // so Step 5 at `z = -3, y = 69` meets Floor 2 smoothly with zero gap!)
            if (0..=1).contains(&rx) && (-3..=1).contains(&rz) {
                continue;
            }

            let on_perimeter =
                rx == HOUSE_MIN_X || rx == HOUSE_MAX_X || rz == HOUSE_MIN_Z || rz == HOUSE_MAX_Z;
            let block = if on_perimeter {
                "minecraft:smooth_quartz"
            } else if rx >= 5 {
                // Upstairs Full Bathroom crisp white & light-blue tile floor
                if (rx + rz).rem_euclid(2) == 0 {
                    "minecraft:quartz_block"
                } else {
                    "minecraft:light_blue_terracotta"
                }
            } else {
                // Master Bedroom, Upstairs Landing & Home Study warm oak planks
                "minecraft:oak_planks"
            };
            b.set(rx, 5, rz, block, HouseBlockRole::Floor2Base);
        }
    }

    // ── Master Bedroom Soft Rug (`light_gray_carpet` / `cyan_carpet` at foot of Double Bed) ─
    for rx in -8..=-5 {
        for rz in -3..=1 {
            let carpet = if rx == -8 || rx == -5 || rz == -3 || rz == 1 {
                "minecraft:cyan_carpet"
            } else {
                "minecraft:light_gray_carpet"
            };
            b.set(rx, 6, rz, carpet, HouseBlockRole::Floor2Base);
        }
    }

    // ── Cozy Upstairs Landing Runner Rug (`rx in -2..=2, rz = -5`) ──────────────────────
    for rx in -2i32..=2 {
        let runner = if rx.rem_euclid(2) == 0 {
            "minecraft:white_carpet"
        } else {
            "minecraft:light_gray_carpet"
        };
        b.set(rx, 6, -5, runner, HouseBlockRole::Floor2Base);
    }

    // ── Upstairs Bathroom Soft Bath Mat in front of Steam Shower (`rx = 7, rz = -6`) ────
    b.set(7, 6, -6, "minecraft:white_carpet", HouseBlockRole::Floor2Base);

    // ── Upstairs Stairwell Safety Railings (`oak_fence` around cutout `rx 0..=1, rz -3..=1`) ─
    for rz in -3..=1 {
        b.set(
            -1,
            6,
            rz,
            "minecraft:oak_fence[north=true,south=true]",
            HouseBlockRole::Floor2Base,
        );
        b.set(
            2,
            6,
            rz,
            "minecraft:oak_fence[north=true,south=true]",
            HouseBlockRole::Floor2Base,
        );
    }
    b.set(
        -1,
        6,
        2,
        "minecraft:oak_fence[north=true,east=true]",
        HouseBlockRole::Floor2Base,
    );
    b.set(
        0,
        6,
        2,
        "minecraft:oak_fence[east=true,west=true]",
        HouseBlockRole::Floor2Base,
    );
    b.set(
        1,
        6,
        2,
        "minecraft:oak_fence[east=true,west=true]",
        HouseBlockRole::Floor2Base,
    );
    b.set(
        2,
        6,
        2,
        "minecraft:oak_fence[north=true,west=true]",
        HouseBlockRole::Floor2Base,
    );

    // ── Front Covered Porch Awning Overhang Roof (`ry = 5`, `rx in -10..=5, rz in 7..=10`) ──
    for rx in -10..=5 {
        for rz in 7..=9 {
            let block = if rz == 7 {
                "minecraft:deepslate_tiles"
            } else {
                "minecraft:deepslate_tile_slab[type=bottom]"
            };
            b.set(rx, 5, rz, block, HouseBlockRole::Floor2Base);
        }
        // Crisp white porch fascia overhang edge
        b.set(
            rx,
            5,
            10,
            "minecraft:quartz_slab[type=bottom]",
            HouseBlockRole::Floor2Base,
        );
    }
    // Hanging warm porch lantern beneath awning center
    b.set(
        -1,
        4,
        8,
        "minecraft:lantern[hanging=true]",
        HouseBlockRole::Floor2Base,
    );
}

fn build_floor2_walls(b: &mut BlueprintBuilder) {
    // ── Floor 2 Exterior Perimeter Walls (`ry = 6..=9`, `height_above_floor = 1..=4`) ───
    for h in 1..=4u8 {
        let ry = 5 + h as i32;
        for rx in HOUSE_MIN_X..=HOUSE_MAX_X {
            for rz in HOUSE_MIN_Z..=HOUSE_MAX_Z {
                let on_edge = rx == HOUSE_MIN_X
                    || rx == HOUSE_MAX_X
                    || rz == HOUSE_MIN_Z
                    || rz == HOUSE_MAX_Z;
                if !on_edge {
                    continue;
                }

                let side = exterior_wall_side_for_cell(rx, rz);
                let role = HouseBlockRole::Floor2Wall {
                    side,
                    height_above_floor: h,
                };

                let is_ns_window = (h == 2 || h == 3)
                    && ((rz == HOUSE_MAX_Z
                        && ((-7..=-5).contains(&rx)
                            || (-1..=2).contains(&rx)
                            || (6..=7).contains(&rx)))
                        || (rz == HOUSE_MIN_Z
                            && ((-7..=-5).contains(&rx)
                                || (0..=2).contains(&rx)
                                || (6..=7).contains(&rx))));
                let is_ew_window = (h == 2 || h == 3)
                    && ((rx == HOUSE_MIN_X
                        && ((-5..=-4).contains(&rz) || (2..=3).contains(&rz)))
                        || (rx == HOUSE_MAX_X
                            && ((-3..=-2).contains(&rz) || (2..=3).contains(&rz))));

                let block = if is_ns_window {
                    "minecraft:glass_pane[east=true,west=true]"
                } else if is_ew_window {
                    "minecraft:glass_pane[north=true,south=true]"
                } else if is_house_corner(rx, rz) {
                    "minecraft:quartz_pillar"
                } else if h == 3 {
                    "minecraft:smooth_quartz"
                } else {
                    "minecraft:white_concrete"
                };

                b.set(rx, ry, rz, block, role);
            }
        }
    }

    // ── Floor 2 Exterior Dark Spruce Shutters ───────────────────────────────────────────
    for h in 2..=3u8 {
        let ry = 5 + h as i32;
        for &sx in &[-8, -4, -2, 3, 5, 8] {
            b.set(
                sx,
                ry,
                HOUSE_MAX_Z + 1,
                "minecraft:spruce_trapdoor[facing=south,half=bottom,open=true]",
                HouseBlockRole::Floor2Wall {
                    side: WallSide::South,
                    height_above_floor: h,
                },
            );
        }
        for &nx in &[-8, -4, -1, 3, 5, 8] {
            b.set(
                nx,
                ry,
                HOUSE_MIN_Z - 1,
                "minecraft:spruce_trapdoor[facing=north,half=bottom,open=true]",
                HouseBlockRole::Floor2Wall {
                    side: WallSide::North,
                    height_above_floor: h,
                },
            );
        }
        for &wz in &[-6, -3, 1, 4] {
            b.set(
                HOUSE_MIN_X - 1,
                ry,
                wz,
                "minecraft:spruce_trapdoor[facing=west,half=bottom,open=true]",
                HouseBlockRole::Floor2Wall {
                    side: WallSide::West,
                    height_above_floor: h,
                },
            );
        }
        for &ez in &[-4, -1, 1, 4] {
            b.set(
                HOUSE_MAX_X + 1,
                ry,
                ez,
                "minecraft:spruce_trapdoor[facing=east,half=bottom,open=true]",
                HouseBlockRole::Floor2Wall {
                    side: WallSide::East,
                    height_above_floor: h,
                },
            );
        }
    }

    // ── Floor 2 Interior Partition Walls (`rx = -3` Master Bedroom, `rx = 4` Upstairs Bath) ──
    for h in 1..=4u8 {
        let ry = 5 + h as i32;
        let role = HouseBlockRole::Floor2Wall {
            side: WallSide::Interior,
            height_above_floor: h,
        };
        let wall_block = if h == 1 {
            "minecraft:smooth_quartz"
        } else {
            "minecraft:white_concrete"
        };

        // Master Bedroom East wall along `rx = -3, rz in -7..=5` (open doorway `rz in -5..=-4`)
        // Leaves `rx = -2` as an open West corridor into the Home Office (Bookshelf at x = -1.2!)
        for rz in -7..=5 {
            if (-5..=-4).contains(&rz) && h <= 3 {
                continue;
            }
            b.set(-3, ry, rz, wall_block, role);
        }

        // Upstairs Full Bathroom West wall along `rx = 4, rz in -7..=5` (open doorway `rz in -5..=-4`)
        for rz in -7..=5 {
            if (-5..=-4).contains(&rz) && h <= 3 {
                continue;
            }
            b.set(4, ry, rz, wall_block, role);
        }
    }

    // Warm recessed upstairs ceiling glow blocks on interior headers
    b.set(
        -3,
        9,
        0,
        "minecraft:glowstone",
        HouseBlockRole::Floor2Wall {
            side: WallSide::Interior,
            height_above_floor: 4,
        },
    );
    b.set(
        4,
        9,
        0,
        "minecraft:glowstone",
        HouseBlockRole::Floor2Wall {
            side: WallSide::Interior,
            height_above_floor: 4,
        },
    );
}

fn build_pitched_gable_roof(b: &mut BlueprintBuilder) {
    // ── Attic Ceiling Deck (`ry = 10`, `y = 74`, keeps Roof interior light-tight) ───────
    for rx in (HOUSE_MIN_X + 1)..HOUSE_MAX_X {
        for rz in (HOUSE_MIN_Z + 1)..HOUSE_MAX_Z {
            b.set(rx, 10, rz, "minecraft:white_concrete", HouseBlockRole::Roof);
        }
    }

    // ── Classic Pitched American Suburban Gable Roof (`ry = 10..=17`, `y = 74..=81`) ────
    // 1-block eaves overhang (`rx in -11..=11`, South eave `rz = 7`, North eave `rz = -9`,
    // sloping evenly up to ridge at `rz = -1`!).
    for step in 0..=7 {
        let ry = 10 + step;
        let south_z = (HOUSE_MAX_Z + 1) - step; // 7 down to 0
        let north_z = (HOUSE_MIN_Z - 1) + step; // -9 up to -2

        for rx in (HOUSE_MIN_X - 1)..=(HOUSE_MAX_X + 1) {
            b.set(
                rx,
                ry,
                south_z,
                "minecraft:deepslate_tile_stairs[facing=north,half=bottom]",
                HouseBlockRole::Roof,
            );
            b.set(
                rx,
                ry,
                north_z,
                "minecraft:deepslate_tile_stairs[facing=south,half=bottom]",
                HouseBlockRole::Roof,
            );
            // Solid backing on the wall-line eaves so zero sky peeks under the first slope
            if step == 0 && (HOUSE_MIN_X..=HOUSE_MAX_X).contains(&rx) {
                b.set(rx, ry, HOUSE_MAX_Z, "minecraft:quartz_block", HouseBlockRole::Roof);
                b.set(rx, ry, HOUSE_MIN_Z, "minecraft:quartz_block", HouseBlockRole::Roof);
            }
        }

        // Crisp white East & West gable end triangles (`rx = -10` and `rx = 10`)
        let inner_z_min = north_z + 1;
        let inner_z_max = south_z - 1;
        if inner_z_min <= inner_z_max {
            for rz in inner_z_min..=inner_z_max {
                for &gx in &[HOUSE_MIN_X, HOUSE_MAX_X] {
                    let is_gable_window = rz == -1 && (12..=13).contains(&ry);
                    let block = if is_gable_window {
                        "minecraft:glass_pane[north=true,south=true]"
                    } else {
                        "minecraft:quartz_block"
                    };
                    b.set(gx, ry, rz, block, HouseBlockRole::Roof);
                }
            }
        }
    }

    // Ridge beam along `rz = -1` (`ry = 17` solid tiles + `ry = 18` sleek slab cap)
    for rx in (HOUSE_MIN_X - 1)..=(HOUSE_MAX_X + 1) {
        b.set(rx, 17, -1, "minecraft:deepslate_tiles", HouseBlockRole::Roof);
        b.set(
            rx,
            18,
            -1,
            "minecraft:deepslate_tile_slab[type=bottom]",
            HouseBlockRole::Roof,
        );
    }

    // ── Charming Front Dormer Window facing South (`+Z`, `rx in -2..=1, rz in 2..=5`) ───
    for rz in 2..=5 {
        for ry in 12..=14 {
            // Clear sloping roof inside the dormer alcove so the window looks crisp & recessed
            for rx in -1..=0 {
                b.clear(rx, ry, rz);
            }
            // White clapboard dormer cheek walls
            b.set(-2, ry, rz, "minecraft:quartz_block", HouseBlockRole::Roof);
            b.set(1, ry, rz, "minecraft:quartz_block", HouseBlockRole::Roof);
        }
    }
    // Front dormer face & recessed window panes at `rz = 5`
    for rx in -1..=0 {
        b.set(rx, 11, 5, "minecraft:quartz_block", HouseBlockRole::Roof);
        b.set(
            rx,
            12,
            5,
            "minecraft:glass_pane[east=true,west=true]",
            HouseBlockRole::Roof,
        );
        b.set(
            rx,
            13,
            5,
            "minecraft:glass_pane[east=true,west=true]",
            HouseBlockRole::Roof,
        );
        b.set(rx, 14, 5, "minecraft:quartz_block", HouseBlockRole::Roof);
    }
    // Mini pitched dormer roof & eave cap
    for rz in 2..=6 {
        b.set(
            -2,
            15,
            rz,
            "minecraft:deepslate_tile_stairs[facing=east,half=bottom]",
            HouseBlockRole::Roof,
        );
        b.set(
            1,
            15,
            rz,
            "minecraft:deepslate_tile_stairs[facing=west,half=bottom]",
            HouseBlockRole::Roof,
        );
        b.set(-1, 15, rz, "minecraft:deepslate_tiles", HouseBlockRole::Roof);
        b.set(0, 15, rz, "minecraft:deepslate_tiles", HouseBlockRole::Roof);
        b.set(
            -1,
            16,
            rz,
            "minecraft:deepslate_tile_slab[type=bottom]",
            HouseBlockRole::Roof,
        );
        b.set(
            0,
            16,
            rz,
            "minecraft:deepslate_tile_slab[type=bottom]",
            HouseBlockRole::Roof,
        );
    }

    // ── Classic Red Brick Chimney rising cleanly on the West slope (`rx -8..=-7, rz -4..=-3`) ─
    for ry in 11..=18 {
        for rx in -8..=-7 {
            for rz in -4..=-3 {
                b.set(rx, ry, rz, "minecraft:bricks", HouseBlockRole::Roof);
            }
        }
    }
    // Chimney crown trim
    for rx in -8..=-7 {
        for rz in -4..=-3 {
            b.set(
                rx,
                19,
                rz,
                "minecraft:stone_brick_slab[type=bottom]",
                HouseBlockRole::Roof,
            );
        }
    }
}

/// Unit horizontal forward direction vector in Minecraft yaw convention
/// (`0° = +Z South`, `90° = -X West`, `180° = -Z North`, `270° = +X East`).
#[inline]
pub fn forward_from_yaw(yaw_deg: f32) -> Vec3 {
    let rad = yaw_deg.to_radians();
    Vec3::new(-rad.sin(), 0.0, rad.cos())
}

/// Places all **70** hand-tuned, collision-free Blockbench `.bbmodel` furniture, appliance,
/// decor, and suburban exterior prop instances (covering all **48** `SimsPropKind` variants)
/// across Floor 1, Floor 2, and the fenced suburban lot, each with an explicit collision-free
/// `approach_pos` for 0.5-block A* pathfinding and smooth `Entering`/`Exiting` transitions.
///
/// Uses unified Minecraft yaw convention (`0° = +Z South`, `90° = -X West`, `180° = -Z North`,
/// `270° = +X East`) so default `-135°` cutaway showcases front faces across every room.
pub fn default_sims_objects(origin: IVec3) -> Vec<SimsObject> {
    let base_x = origin.x as f32;
    let base_z = origin.z as f32;
    let y1 = (origin.y + SIMS_FLOOR1_Y_OFFSET) as f32;
    let y2 = (origin.y + SIMS_FLOOR2_Y_OFFSET) as f32;

    let p1 = |rx: f32, rz: f32| Vec3::new(base_x + rx, y1, base_z + rz);
    let p2 = |rx: f32, rz: f32| Vec3::new(base_x + rx, y2, base_z + rz);

    // Precompute key anchor positions so cross-object seat & approach alignment stays exact!
    let sofa_pos = p1(-3.1, -2.0);
    let sofa_yaw = 90.0_f32;
    let sofa_seat = sofa_pos + forward_from_yaw(sofa_yaw) * 0.14;
    let sofa_approach = p1(-4.40, -2.0);

    let living_armchair_pos = p1(-5.7, 0.95);
    let living_armchair_yaw = 160.0_f32;
    let living_armchair_seat = living_armchair_pos + forward_from_yaw(living_armchair_yaw) * 0.10;
    let living_armchair_approach = p1(-6.10, -0.35);

    let piano_pos = p1(-8.30, 3.60);
    let piano_yaw = 270.0_f32;
    let piano_seat = piano_pos + forward_from_yaw(piano_yaw) * 0.41;
    let piano_sit_yaw = (piano_yaw + 180.0) % 360.0; // Faces West (90°) toward keyboard
    let piano_approach = p1(-7.05, 3.60);

    let coat_bench_pos = p1(-2.3, 5.50);
    let coat_bench_yaw = 180.0_f32;
    // `sims_coat_rack_bench` has the standing coat tree at local `-X` and the shoe bench seat
    // centered at local `x = +0.21, z = +0.06`; at `yaw = 180°` that maps to `(-0.21, 0, -0.06)`!
    let coat_bench_seat = coat_bench_pos + Vec3::new(-0.21, 0.0, -0.06);
    let coat_bench_approach = p1(-2.51, 4.45);

    let dining_table_pos = p1(6.2, -2.0);
    // Align squarely onto `chair_bl_seat_cushion` of `sims_dining_table.bbmodel` (`x=-0.51, z=-0.57`)
    // facing South (`+Z`, `0°`) across the table & toward the default camera!
    let dining_seat = dining_table_pos + Vec3::new(-0.51, 0.0, -0.56);
    let dining_approach = p1(5.69, -3.45);

    let f1_toilet_pos = p1(9.45, 4.30);
    let f1_toilet_yaw = 90.0_f32;
    let f1_toilet_seat = f1_toilet_pos + forward_from_yaw(f1_toilet_yaw) * 0.08;
    let f1_toilet_approach = p1(8.45, 4.30);

    let bed_pos = p2(-6.0, -5.62);
    let bed_approach = p2(-4.05, -4.65); // Standing cleanly beside right side of mattress!
    let bedroom_bench_pos = p2(-6.0, -3.65);
    let bedroom_bench_yaw = 0.0_f32;
    let bedroom_bench_seat = bedroom_bench_pos + forward_from_yaw(bedroom_bench_yaw) * 0.10;
    let bedroom_bench_approach = p2(-6.0, -2.55);

    let study_armchair_pos = p2(1.50, -6.35);
    let study_armchair_yaw = 0.0_f32;
    let study_armchair_seat = study_armchair_pos + forward_from_yaw(study_armchair_yaw) * 0.10;
    let study_armchair_approach = p2(1.50, -5.20);

    let chess_pos = p2(0.35, 4.75);
    let chess_seat = chess_pos + Vec3::new(0.0, 0.0, -0.55); // North chair facing South (+Z)
    let chess_approach = p2(0.35, 3.55);

    let pc_desk_pos = p2(3.35, 4.85);
    let pc_desk_yaw = 90.0_f32;
    // Align squarely on `chair_seat` (`local Z = +0.24..0.28`) facing the PC monitor (`(yaw + 180) % 360`)!
    let pc_desk_seat = pc_desk_pos + forward_from_yaw(pc_desk_yaw) * 0.28;
    let pc_desk_sit_yaw = (pc_desk_yaw + 180.0) % 360.0;
    let pc_desk_approach = p2(2.10, 4.85);

    let f2_toilet_pos = p2(9.45, 0.20);
    let f2_toilet_yaw = 90.0_f32;
    let f2_toilet_seat = f2_toilet_pos + forward_from_yaw(f2_toilet_yaw) * 0.08;
    let f2_toilet_approach = p2(8.45, 0.20);

    let porch_rocker_pos = p1(-5.8, 7.72);
    let porch_rocker_yaw = 0.0_f32;
    // `sims_porch_rocker` pairs the iced-tea table on `-X` with the rocking seat cushion centered
    // at local `x = +0.09, z = +0.06`!
    let porch_rocker_seat = porch_rocker_pos + Vec3::new(0.09, 0.0, 0.06);
    let porch_rocker_approach = p1(-5.71, 8.55);

    let patio_set_pos = p1(7.4, -10.8);
    let patio_chair_seat = patio_set_pos + Vec3::new(-0.65, 0.0, 0.0);
    let patio_chair_approach = p1(5.85, -10.8);

    vec![
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 1 — LIVING ROOM & CENTRAL FOYER (18 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 1,
            kind: SimsPropKind::TvStand,
            label: SimsPropKind::TvStand.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-6.0, -6.52),
            yaw_deg: 0.0, // Against North wall under window; HDTV faces South (+Z)
            approach_pos: sofa_approach,
            interact_pos: sofa_seat, // Sits comfortably on the Living Room Sofa watching TV!
            interact_yaw_deg: sofa_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 2,
            kind: SimsPropKind::Sofa,
            label: SimsPropKind::Sofa.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: sofa_pos,
            yaw_deg: sofa_yaw, // Faces West (-X) across cyan rug, Coffee Table & Fireplace
            approach_pos: sofa_approach,
            interact_pos: sofa_seat,
            interact_yaw_deg: sofa_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 3,
            kind: SimsPropKind::CoffeeTable,
            label: SimsPropKind::CoffeeTable.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-5.7, -2.0), // Dead center on the Living Room cyan-bordered area rug!
            yaw_deg: 0.0,
            approach_pos: p1(-5.7, -0.95),
            interact_pos: p1(-5.7, -0.95),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 4,
            kind: SimsPropKind::Armchair,
            label: "Living Room Armchair".to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: living_armchair_pos,
            yaw_deg: living_armchair_yaw, // Angled cozily toward Coffee Table & TV
            approach_pos: living_armchair_approach,
            interact_pos: living_armchair_seat,
            interact_yaw_deg: living_armchair_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 5,
            kind: SimsPropKind::FloorLamp,
            label: "Living Room Floor Lamp".to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-8.55, -6.55),
            yaw_deg: 0.0,
            approach_pos: p1(-7.85, -5.85),
            interact_pos: p1(-7.85, -5.85),
            interact_yaw_deg: 135.0,
            active_visual: true, // Warm cozy living room glow!
            active_timer: 0.0,
        },
        SimsObject {
            id: 6,
            kind: SimsPropKind::PottedPlant,
            label: "Living Room Monstera".to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-8.52, -4.85), // Lush greenery along West Living Room wall
            yaw_deg: 0.0,
            approach_pos: p1(-7.55, -4.85),
            interact_pos: p1(-7.55, -4.85),
            interact_yaw_deg: 90.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 7,
            kind: SimsPropKind::WallPainting,
            label: "Valley Landscape Art".to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-8.0, -6.86), // Solid North wall segment west of Living Room window
            yaw_deg: 0.0,
            approach_pos: p1(-7.80, -5.50),
            interact_pos: p1(-7.80, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 8,
            kind: SimsPropKind::WallPainting,
            label: "Sunlit Meadow Art".to_owned(),
            floor: 1,
            room: "Powder Room".to_owned(),
            pos: p1(8.40, 1.14), // Powder Room North wall accent facing South (+Z)
            yaw_deg: 0.0,
            approach_pos: p1(8.40, 2.25),
            interact_pos: p1(8.40, 2.25),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 9,
            kind: SimsPropKind::WallShelf,
            label: "Foyer Decor Shelf".to_owned(),
            floor: 1,
            room: "Foyer & Hallway".to_owned(),
            pos: p1(2.76, 1.50), // Solid Powder Room West wall facing West into Foyer
            yaw_deg: 90.0,
            approach_pos: p1(2.50, 1.50),
            interact_pos: p1(2.50, 1.50),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 10,
            kind: SimsPropKind::CoatRackBench,
            label: SimsPropKind::CoatRackBench.display_name().to_owned(),
            floor: 1,
            room: "Foyer & Hallway".to_owned(),
            pos: coat_bench_pos, // Inside front entryway left of front door & welcome mat
            yaw_deg: coat_bench_yaw,
            approach_pos: coat_bench_approach,
            interact_pos: coat_bench_seat,
            interact_yaw_deg: coat_bench_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 52,
            kind: SimsPropKind::BrickFireplace,
            label: SimsPropKind::BrickFireplace.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-8.48, -1.80), // Against West wall directly across from Coffee Table & Sofa!
            yaw_deg: 270.0,
            approach_pos: p1(-7.35, -1.80),
            interact_pos: p1(-7.35, -1.80),
            interact_yaw_deg: 90.0,
            active_visual: true, // Warm crackling hearth lit!
            active_timer: 0.0,
        },
        SimsObject {
            id: 53,
            kind: SimsPropKind::UprightPiano,
            label: SimsPropKind::UprightPiano.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: piano_pos, // SW Living Room music corner facing East (+X)
            yaw_deg: piano_yaw,
            approach_pos: piano_approach,
            interact_pos: piano_seat,
            interact_yaw_deg: piano_sit_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 54,
            kind: SimsPropKind::SideEndTable,
            label: "Living Room End Table".to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-3.10, -3.98), // Right beside Sofa north armrest with cobalt floral vase!
            yaw_deg: 90.0,
            approach_pos: p1(-3.10, -4.90),
            interact_pos: p1(-3.10, -4.90),
            interact_yaw_deg: 0.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 55,
            kind: SimsPropKind::HiFiStereo,
            label: SimsPropKind::HiFiStereo.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-4.15, -6.58), // Beside Flatscreen TV Stand on North wall
            yaw_deg: 0.0,
            approach_pos: p1(-4.15, -5.45),
            interact_pos: p1(-4.15, -5.45),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 56,
            kind: SimsPropKind::FishAquarium,
            label: SimsPropKind::FishAquarium.display_name().to_owned(),
            floor: 1,
            room: "Foyer & Hallway".to_owned(),
            pos: p1(1.65, -6.58), // Gleaming reef aquarium on North Foyer/Kitchen archway wall
            yaw_deg: 0.0,
            approach_pos: p1(1.65, -5.50),
            interact_pos: p1(1.65, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: true, // Aqua tropical reef glow!
            active_timer: 0.0,
        },
        SimsObject {
            id: 57,
            kind: SimsPropKind::GrandfatherClock,
            label: SimsPropKind::GrandfatherClock.display_name().to_owned(),
            floor: 1,
            room: "Foyer & Hallway".to_owned(),
            pos: p1(-0.70, -6.62), // Tall heirloom clock anchoring North Foyer
            yaw_deg: 0.0,
            approach_pos: p1(-0.70, -5.55),
            interact_pos: p1(-0.70, -5.55),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 58,
            kind: SimsPropKind::CatTreePetBed,
            label: SimsPropKind::CatTreePetBed.display_name().to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-5.80, 5.45), // Cozy pet corner against South Living Room wall
            yaw_deg: 180.0,
            approach_pos: p1(-5.80, 4.35),
            interact_pos: p1(-5.80, 4.35),
            interact_yaw_deg: 0.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 59,
            kind: SimsPropKind::WindowCurtains,
            label: "Living Room Curtains".to_owned(),
            floor: 1,
            room: "Living Room".to_owned(),
            pos: p1(-5.00, -6.84), // Framing Living Room North picture window
            yaw_deg: 0.0,
            approach_pos: p1(-5.50, -5.45),
            interact_pos: p1(-5.50, -5.45),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 61,
            kind: SimsPropKind::WallPhotoCollage,
            label: "Foyer Family Photos".to_owned(),
            floor: 1,
            room: "Foyer & Hallway".to_owned(),
            pos: p1(-2.15, -6.86), // Solid North Foyer wall beside Grandfather Clock
            yaw_deg: 0.0,
            approach_pos: p1(-2.15, -5.55),
            interact_pos: p1(-2.15, -5.55),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 1 — OPEN KITCHEN & DINING ROOM (8 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 11,
            kind: SimsPropKind::Fridge,
            label: SimsPropKind::Fridge.display_name().to_owned(),
            floor: 1,
            room: "Kitchen".to_owned(),
            pos: p1(4.10, -6.42), // Against North wall west of back patio door
            yaw_deg: 0.0,
            approach_pos: p1(4.10, -5.25),
            interact_pos: p1(4.10, -5.25),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 12,
            kind: SimsPropKind::StoveOven,
            label: SimsPropKind::StoveOven.display_name().to_owned(),
            floor: 1,
            room: "Kitchen".to_owned(),
            pos: p1(7.75, -6.42), // Against North wall cleanly east of back patio door
            yaw_deg: 0.0,
            approach_pos: p1(7.75, -5.25),
            interact_pos: p1(7.75, -5.25),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 13,
            kind: SimsPropKind::KitchenCounterSink,
            label: SimsPropKind::KitchenCounterSink.display_name().to_owned(),
            floor: 1,
            room: "Kitchen".to_owned(),
            pos: p1(9.48, -4.65), // Flush against East kitchen wall, front facing West (-X)
            yaw_deg: 90.0,
            approach_pos: p1(8.35, -4.65),
            interact_pos: p1(8.35, -4.65),
            interact_yaw_deg: 270.0, // Sim faces East (+X) brewing espresso / washing up
            active_visual: true,     // Espresso ready LED warmly lit!
            active_timer: 0.0,
        },
        SimsObject {
            id: 14,
            kind: SimsPropKind::WallCabinets,
            label: "North Kitchen Cabinets".to_owned(),
            floor: 1,
            room: "Kitchen".to_owned(),
            pos: p1(8.10, -6.73), // Upper oak cabinets + wall clock above Stove & corner
            yaw_deg: 0.0,
            approach_pos: p1(8.10, -5.35),
            interact_pos: p1(8.10, -5.35),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 15,
            kind: SimsPropKind::WallCabinets,
            label: "East Kitchen Cabinets".to_owned(),
            floor: 1,
            room: "Kitchen".to_owned(),
            pos: p1(9.73, -4.85), // Upper oak cabinets above KitchenCounterSink (clear of East window!)
            yaw_deg: 90.0,
            approach_pos: p1(8.35, -4.85),
            interact_pos: p1(8.35, -4.85),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 16,
            kind: SimsPropKind::DiningTable,
            label: SimsPropKind::DiningTable.display_name().to_owned(),
            floor: 1,
            room: "Dining Room".to_owned(),
            pos: dining_table_pos,
            yaw_deg: 0.0,
            approach_pos: dining_approach,
            interact_pos: dining_seat,
            interact_yaw_deg: 0.0, // Seated on chair facing South (+Z) across table toward camera!
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 60,
            kind: SimsPropKind::WindowCurtains,
            label: "Dining Room Curtains".to_owned(),
            floor: 1,
            room: "Dining Room".to_owned(),
            pos: p1(9.84, -2.00), // Framing Dining Room East window
            yaw_deg: 90.0,
            approach_pos: p1(8.55, -2.00),
            interact_pos: p1(8.55, -2.00),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 62,
            kind: SimsPropKind::PantryCart,
            label: SimsPropKind::PantryCart.display_name().to_owned(),
            floor: 1,
            room: "Dining Room".to_owned(),
            pos: p1(9.55, -1.80), // Tucked neatly by East dining wall, clear of Dining Table!
            yaw_deg: 90.0,
            approach_pos: p1(8.55, -1.80),
            interact_pos: p1(8.55, -1.80),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 1 — DOWNSTAIRS POWDER ROOM & UTILITY ALCOVE (5 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 17,
            kind: SimsPropKind::Toilet,
            label: "Downstairs Toilet".to_owned(),
            floor: 1,
            room: "Powder Room".to_owned(),
            pos: f1_toilet_pos,
            yaw_deg: f1_toilet_yaw,
            approach_pos: f1_toilet_approach,
            interact_pos: f1_toilet_seat,
            interact_yaw_deg: f1_toilet_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 18,
            kind: SimsPropKind::VanitySink,
            label: "Powder Room Sink".to_owned(),
            floor: 1,
            room: "Powder Room".to_owned(),
            pos: p1(9.52, 2.20),
            yaw_deg: 90.0,
            approach_pos: p1(8.45, 2.20),
            interact_pos: p1(8.45, 2.20), // Stands squarely on the white bath mat!
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 19,
            kind: SimsPropKind::BathTowelHamper,
            label: "Powder Room Towel Hamper".to_owned(),
            floor: 1,
            room: "Powder Room".to_owned(),
            pos: p1(7.20, 1.40), // Shifted east beside Washer & Dryer Set
            yaw_deg: 0.0,
            approach_pos: p1(7.20, 2.40),
            interact_pos: p1(7.20, 2.40),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 20,
            kind: SimsPropKind::WallShelf,
            label: "Powder Room Shelf".to_owned(),
            floor: 1,
            room: "Powder Room".to_owned(),
            pos: p1(9.78, 5.30), // Flush on East wall south of Toilet (clear of window `rz=3`)
            yaw_deg: 90.0,
            approach_pos: p1(8.55, 5.20),
            interact_pos: p1(8.55, 5.20),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 63,
            kind: SimsPropKind::LaundrySet,
            label: SimsPropKind::LaundrySet.display_name().to_owned(),
            floor: 1,
            room: "Powder Room".to_owned(),
            pos: p1(5.35, 1.50), // Flush against Powder Room North utility wall
            yaw_deg: 0.0,
            approach_pos: p1(5.35, 2.55),
            interact_pos: p1(5.35, 2.55),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 2 — MASTER BEDROOM (11 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 21,
            kind: SimsPropKind::DoubleBed,
            label: SimsPropKind::DoubleBed.display_name().to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: bed_pos,
            yaw_deg: 0.0, // Headboard flush against North wall, foot facing South (+Z)
            approach_pos: bed_approach,
            interact_pos: bed_pos,
            interact_yaw_deg: 0.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 22,
            kind: SimsPropKind::NightstandLamp,
            label: "Left Bedside Lamp".to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-7.85, -6.58), // Flanking West side of Double Bed
            yaw_deg: 0.0,
            approach_pos: p2(-7.95, -5.50),
            interact_pos: p2(-7.95, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: true, // Warm bedside glow!
            active_timer: 0.0,
        },
        SimsObject {
            id: 23,
            kind: SimsPropKind::NightstandLamp,
            label: "Right Bedside Lamp".to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-4.15, -6.58), // Flanking East side of Double Bed
            yaw_deg: 0.0,
            approach_pos: p2(-4.05, -5.50),
            interact_pos: p2(-4.05, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: true, // Warm bedside glow!
            active_timer: 0.0,
        },
        SimsObject {
            id: 24,
            kind: SimsPropKind::BedroomBench,
            label: SimsPropKind::BedroomBench.display_name().to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: bedroom_bench_pos, // Cleanly tucked at foot of Master Double Bed
            yaw_deg: bedroom_bench_yaw,
            approach_pos: bedroom_bench_approach,
            interact_pos: bedroom_bench_seat,
            interact_yaw_deg: bedroom_bench_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 25,
            kind: SimsPropKind::DresserMirror,
            label: SimsPropKind::DresserMirror.display_name().to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-3.45, 2.50), // Flush against Bedroom East partition, mirror faces West (-X)!
            yaw_deg: 90.0,
            approach_pos: p2(-4.50, 2.50),
            interact_pos: p2(-4.50, 2.50),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 26,
            kind: SimsPropKind::StandingMirror,
            label: SimsPropKind::StandingMirror.display_name().to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-3.40, -0.80), // Flush against Bedroom East partition facing West (-X)!
            yaw_deg: 90.0,
            approach_pos: p2(-4.40, -0.80),
            interact_pos: p2(-4.40, -0.80),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 27,
            kind: SimsPropKind::PottedPlant,
            label: "Bedroom Monstera".to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-8.45, -2.20),
            yaw_deg: 0.0,
            approach_pos: p2(-7.50, -2.20),
            interact_pos: p2(-7.50, -2.20),
            interact_yaw_deg: 90.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 28,
            kind: SimsPropKind::WallPainting,
            label: "Master Bedroom Canvas".to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-8.00, -6.86), // Solid North wall segment west of Bedroom North window
            yaw_deg: 0.0,
            approach_pos: p2(-7.95, -5.50),
            interact_pos: p2(-7.95, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 64,
            kind: SimsPropKind::PaintingEasel,
            label: SimsPropKind::PaintingEasel.display_name().to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-8.35, 1.65), // Sunny West Master Bedroom artist corner!
            yaw_deg: 270.0,
            approach_pos: p2(-7.30, 1.65),
            interact_pos: p2(-7.30, 1.65),
            interact_yaw_deg: 90.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 65,
            kind: SimsPropKind::TreadmillGym,
            label: SimsPropKind::TreadmillGym.display_name().to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-7.90, 4.55), // Open SW Master Bedroom home fitness corner!
            yaw_deg: 270.0,
            approach_pos: p2(-6.35, 4.55),
            interact_pos: p2(-7.75, 4.55),
            interact_yaw_deg: 90.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 66,
            kind: SimsPropKind::WindowCurtains,
            label: "Master Bedroom Curtains".to_owned(),
            floor: 2,
            room: "Master Bedroom".to_owned(),
            pos: p2(-5.50, -6.84), // Framing Master Bedroom North window
            yaw_deg: 0.0,
            approach_pos: bed_approach,
            interact_pos: bed_approach,
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 2 — UPSTAIRS LANDING & HOME OFFICE (12 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 29,
            kind: SimsPropKind::Bookshelf,
            label: SimsPropKind::Bookshelf.display_name().to_owned(),
            floor: 2,
            room: "Upstairs Landing".to_owned(),
            pos: p2(-1.15, -6.58), // Against North wall beside Upstairs Reading Nook
            yaw_deg: 0.0,
            approach_pos: p2(-1.15, -5.45),
            interact_pos: p2(-1.15, -5.45),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 67,
            kind: SimsPropKind::SideEndTable,
            label: "Reading Nook End Table".to_owned(),
            floor: 2,
            room: "Upstairs Landing".to_owned(),
            pos: p2(0.25, -6.52), // Right beside Reading Nook Armchair!
            yaw_deg: 0.0,
            approach_pos: p2(0.25, -5.45),
            interact_pos: p2(0.25, -5.45),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 30,
            kind: SimsPropKind::Armchair,
            label: "Reading Nook Armchair".to_owned(),
            floor: 2,
            room: "Upstairs Landing".to_owned(),
            pos: study_armchair_pos, // Cozy upstairs reading chair right beside Bookshelf & End Table!
            yaw_deg: study_armchair_yaw,
            approach_pos: study_armchair_approach,
            interact_pos: study_armchair_seat,
            interact_yaw_deg: study_armchair_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 31,
            kind: SimsPropKind::FloorLamp,
            label: "Reading Nook Lamp".to_owned(),
            floor: 2,
            room: "Upstairs Landing".to_owned(),
            pos: p2(3.55, -6.55),
            yaw_deg: 0.0,
            approach_pos: p2(3.05, -5.65),
            interact_pos: p2(3.05, -5.65),
            interact_yaw_deg: 225.0,
            active_visual: true, // Warm reading lamp glow!
            active_timer: 0.0,
        },
        SimsObject {
            id: 32,
            kind: SimsPropKind::PottedPlant,
            label: "Landing Plant".to_owned(),
            floor: 2,
            room: "Upstairs Landing".to_owned(),
            pos: p2(2.65, -6.50), // Nestled between Reading Armchair & Floor Lamp
            yaw_deg: 0.0,
            approach_pos: p2(2.55, -5.50),
            interact_pos: p2(2.55, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 68,
            kind: SimsPropKind::WindowCurtains,
            label: "Upstairs Landing Curtains".to_owned(),
            floor: 2,
            room: "Upstairs Landing".to_owned(),
            pos: p2(1.50, -6.84), // Framing Upstairs Landing North window
            yaw_deg: 0.0,
            approach_pos: study_armchair_approach,
            interact_pos: study_armchair_approach,
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 33,
            kind: SimsPropKind::PcDesk,
            label: SimsPropKind::PcDesk.display_name().to_owned(),
            floor: 2,
            room: "Home Office".to_owned(),
            pos: pc_desk_pos, // Flush against Upstairs Bath partition wall facing West (-X)
            yaw_deg: pc_desk_yaw,
            approach_pos: pc_desk_approach,
            interact_pos: pc_desk_seat,
            interact_yaw_deg: pc_desk_sit_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 34,
            kind: SimsPropKind::OfficeCabinet,
            label: SimsPropKind::OfficeCabinet.display_name().to_owned(),
            floor: 2,
            room: "Home Office".to_owned(),
            pos: p2(3.52, 1.45), // Facing West toward camera so printer & corkboard shine!
            yaw_deg: 90.0,
            approach_pos: p2(3.48, 2.75),
            interact_pos: p2(3.48, 2.75),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 35,
            kind: SimsPropKind::PottedPlant,
            label: "Home Office Plant".to_owned(),
            floor: 2,
            room: "Home Office".to_owned(),
            pos: p2(-1.50, 5.45), // Lush accent in SW Home Office corner
            yaw_deg: 0.0,
            approach_pos: p2(-1.45, 4.45),
            interact_pos: p2(-1.45, 4.45),
            interact_yaw_deg: 0.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 36,
            kind: SimsPropKind::WallPainting,
            label: "Home Office Wall Art".to_owned(),
            floor: 2,
            room: "Home Office".to_owned(),
            pos: p2(3.88, 4.85), // Framed art above PC Desk facing West (-X) toward camera
            yaw_deg: 90.0,
            approach_pos: pc_desk_approach,
            interact_pos: pc_desk_approach,
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 69,
            kind: SimsPropKind::ChessTable,
            label: SimsPropKind::ChessTable.display_name().to_owned(),
            floor: 2,
            room: "Home Office".to_owned(),
            pos: chess_pos, // Inlaid Chess Table in Floor 2 Study/Lounge!
            yaw_deg: 0.0,
            approach_pos: chess_approach,
            interact_pos: chess_seat,
            interact_yaw_deg: 0.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 70,
            kind: SimsPropKind::WallPhotoCollage,
            label: "Home Office Photo Gallery".to_owned(),
            floor: 2,
            room: "Home Office".to_owned(),
            pos: p2(3.88, 2.95), // Family gallery facing West (-X) in Home Office
            yaw_deg: 90.0,
            approach_pos: p2(3.48, 3.35),
            interact_pos: p2(3.48, 3.35),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 2 — UPSTAIRS FULL BATHROOM (6 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 37,
            kind: SimsPropKind::ShowerTub,
            label: SimsPropKind::ShowerTub.display_name().to_owned(),
            floor: 2,
            room: "Upstairs Bathroom".to_owned(),
            pos: p2(9.05, -6.05), // Tucked cleanly into NE corner facing West (-X)
            yaw_deg: 90.0,
            approach_pos: p2(7.50, -5.65),
            interact_pos: p2(9.05, -6.05),
            interact_yaw_deg: 90.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 38,
            kind: SimsPropKind::Toilet,
            label: "Upstairs Toilet".to_owned(),
            floor: 2,
            room: "Upstairs Bathroom".to_owned(),
            pos: f2_toilet_pos,
            yaw_deg: f2_toilet_yaw,
            approach_pos: f2_toilet_approach,
            interact_pos: f2_toilet_seat,
            interact_yaw_deg: f2_toilet_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 39,
            kind: SimsPropKind::VanitySink,
            label: "Upstairs Vanity Sink".to_owned(),
            floor: 2,
            room: "Upstairs Bathroom".to_owned(),
            pos: p2(9.52, 3.00),
            yaw_deg: 90.0,
            approach_pos: p2(8.45, 3.00),
            interact_pos: p2(8.45, 3.00),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 40,
            kind: SimsPropKind::BathTowelHamper,
            label: "Upstairs Towel Shelf".to_owned(),
            floor: 2,
            room: "Upstairs Bathroom".to_owned(),
            pos: p2(5.65, -6.58), // Solid North wall beside Steam Shower
            yaw_deg: 0.0,
            approach_pos: p2(5.65, -5.50),
            interact_pos: p2(5.65, -5.50),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 41,
            kind: SimsPropKind::BathTowelHamper,
            label: "Upstairs Laundry Hamper".to_owned(),
            floor: 2,
            room: "Upstairs Bathroom".to_owned(),
            pos: p2(9.55, 4.95), // SE corner beside Upstairs Vanity Sink
            yaw_deg: 90.0,
            approach_pos: p2(8.50, 4.95),
            interact_pos: p2(8.50, 4.95),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 42,
            kind: SimsPropKind::WallShelf,
            label: "Upstairs Bath Shelf".to_owned(),
            floor: 2,
            room: "Upstairs Bathroom".to_owned(),
            pos: p2(9.78, 1.35), // Solid East wall between Toilet & Vanity (clear of windows!)
            yaw_deg: 90.0,
            approach_pos: p2(8.50, 1.35),
            interact_pos: p2(8.50, 1.35),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        // ═══════════════════════════════════════════════════════════════════════════════
        // FLOOR 1 — SUBURBAN EXTERIOR LOT, PORCH, DRIVEWAY & BACKYARD PATIO (9 Props)
        // ═══════════════════════════════════════════════════════════════════════════════
        SimsObject {
            id: 43,
            kind: SimsPropKind::SuburbanCar,
            label: SimsPropKind::SuburbanCar.display_name().to_owned(),
            floor: 1,
            room: "Driveway".to_owned(),
            pos: p1(8.5, 11.6), // Parked squarely centered on concrete driveway facing street (+Z)!
            yaw_deg: 0.0,
            approach_pos: p1(6.80, 11.6),
            interact_pos: p1(6.80, 11.6),
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 44,
            kind: SimsPropKind::CurbBins,
            label: SimsPropKind::CurbBins.display_name().to_owned(),
            floor: 1,
            room: "Front Yard".to_owned(),
            pos: p1(4.2, 14.8), // Beside concrete driveway & sidewalk
            yaw_deg: 0.0,
            approach_pos: p1(4.2, 13.7),
            interact_pos: p1(4.2, 13.7),
            interact_yaw_deg: 0.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 45,
            kind: SimsPropKind::Mailbox,
            label: SimsPropKind::Mailbox.display_name().to_owned(),
            floor: 1,
            room: "Front Yard".to_owned(),
            pos: p1(-2.6, 15.1), // Curbside left of stone front walkway
            yaw_deg: 0.0,
            approach_pos: p1(-1.65, 15.1),
            interact_pos: p1(-1.65, 15.1),
            interact_yaw_deg: 90.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 46,
            kind: SimsPropKind::GardenLampPost,
            label: SimsPropKind::GardenLampPost.display_name().to_owned(),
            floor: 1,
            room: "Front Yard".to_owned(),
            pos: p1(-2.6, 12.6), // Warm wrought-iron lantern beside front walkway
            yaw_deg: 0.0,
            approach_pos: p1(-1.65, 12.6),
            interact_pos: p1(-1.65, 12.6),
            interact_yaw_deg: 90.0,
            active_visual: true, // Warm garden lantern glow!
            active_timer: 0.0,
        },
        SimsObject {
            id: 47,
            kind: SimsPropKind::PorchRocker,
            label: SimsPropKind::PorchRocker.display_name().to_owned(),
            floor: 1,
            room: "Front Porch".to_owned(),
            pos: porch_rocker_pos, // Cozy rocking chair & iced tea table on covered front porch!
            yaw_deg: porch_rocker_yaw,
            approach_pos: porch_rocker_approach,
            interact_pos: porch_rocker_seat,
            interact_yaw_deg: porch_rocker_yaw,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 48,
            kind: SimsPropKind::FlowerPlanter,
            label: "West Porch Planter".to_owned(),
            floor: 1,
            room: "Front Yard".to_owned(),
            pos: p1(-3.4, 10.50), // Flanking left of front porch entry steps!
            yaw_deg: 0.0,
            approach_pos: p1(-3.4, 11.45),
            interact_pos: p1(-3.4, 11.45),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 49,
            kind: SimsPropKind::FlowerPlanter,
            label: "East Porch Planter".to_owned(),
            floor: 1,
            room: "Front Yard".to_owned(),
            pos: p1(2.5, 10.50), // Flanking right of front porch entry steps!
            yaw_deg: 0.0,
            approach_pos: p1(2.5, 11.45),
            interact_pos: p1(2.5, 11.45),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 50,
            kind: SimsPropKind::BbqGrill,
            label: SimsPropKind::BbqGrill.display_name().to_owned(),
            floor: 1,
            room: "Backyard Patio".to_owned(),
            pos: p1(3.8, -11.3), // Backyard wooden patio deck west side
            yaw_deg: 0.0,
            approach_pos: p1(3.8, -10.2),
            interact_pos: p1(3.8, -10.2),
            interact_yaw_deg: 180.0,
            active_visual: false,
            active_timer: 0.0,
        },
        SimsObject {
            id: 51,
            kind: SimsPropKind::PatioUmbrellaSet,
            label: SimsPropKind::PatioUmbrellaSet.display_name().to_owned(),
            floor: 1,
            room: "Backyard Patio".to_owned(),
            pos: patio_set_pos, // Shaded outdoor dining table & umbrella on backyard deck!
            yaw_deg: 0.0,
            approach_pos: patio_chair_approach,
            interact_pos: patio_chair_seat,
            interact_yaw_deg: 270.0,
            active_visual: false,
            active_timer: 0.0,
        },
    ]
}
