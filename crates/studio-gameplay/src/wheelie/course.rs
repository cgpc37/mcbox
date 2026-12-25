//! Sky-high obstacle course layout, analytic collision sampling, and authentic Minecraft 26.3
//! world block builder for **MCBOX Wheelie — Sky Balance**.

use super::types::{
    WHEELIE_WHEEL_HALF_WIDTH, WheelieCheckpoint, WheelieCourse, WheelieCurvedBridge,
    WheeliePendulumDef, WheelieRectPlatform, WheelieRopeSpan, WheelieRotatingDisc,
    WheelieSurfaceKind, WheelieSurfaceSample,
};
use glam::{IVec3, Vec3};
use std::f32::consts::{FRAC_PI_2, PI};

/// Builds the complete 10-segment sky course anchored at `origin` (`Y = 208` default),
/// faithfully recreating the video progression:
/// Start Dock -> 4 Floating Platforms -> Narrow Oak Beam -> 90° Metallic Grate Curve ->
/// Checkpoint Deck #1 -> 3 Staggered Platforms -> 90° Oak Bridge Curve -> Metallic Launch Pad ->
/// 2 Counter-Rotating Circular Discs -> Checkpoint Deck #2 -> 3 Swinging Pendulum Barrel-Logs ->
/// Final Jump Stretch -> Festive Pennant Finish Deck.
pub fn build_wheelie_course(origin: IVec3) -> WheelieCourse {
    let ox = origin.x as f32;
    let oy = origin.y as f32;
    let oz = origin.z as f32;

    let rect = |min_x: f32, max_x: f32, min_z: f32, max_z: f32, material: WheelieSurfaceKind| {
        WheelieRectPlatform {
            min_x: ox + min_x,
            max_x: ox + max_x,
            min_z: oz + min_z,
            max_z: oz + max_z,
            surface_y: oy,
            material,
        }
    };

    let platforms = vec![
        // 1. Start Dock (bx in -3..=3 -> x: -3..4, center 0.5; bz in -11..=1 -> z: -11..2)
        rect(-3.0, 4.0, -11.0, 2.0, WheelieSurfaceKind::Wood),
        // 2. Floating Jump Platforms #1 (4 platforms with crisp 2.5–3.0 block gaps)
        rect(-2.0, 3.0, -19.0, -14.0, WheelieSurfaceKind::Wood),
        rect(-2.0, 3.0, -27.0, -22.0, WheelieSurfaceKind::Metal),
        rect(-2.0, 3.0, -35.0, -30.0, WheelieSurfaceKind::Wood),
        rect(-2.0, 3.0, -42.0, -38.0, WheelieSurfaceKind::Wood),
        // 3. Narrow Balance Beam (bx = 0 -> x: 0..1, center 0.5; bz in -53..=-43 -> z: -53..-42)
        rect(-0.15, 1.15, -53.0, -42.0, WheelieSurfaceKind::Wood),
        // 5. Checkpoint Deck #1 (bx in 7..=15 -> x: 7..16; bz in -63..=-57 -> z: -63..-56, center -59.5)
        rect(7.0, 16.0, -63.0, -56.0, WheelieSurfaceKind::Wood),
        // 6. Staggered Floating Jump Platforms #2 (heading +X)
        rect(19.0, 24.0, -61.0, -56.0, WheelieSurfaceKind::Metal),
        rect(27.0, 32.0, -63.0, -58.0, WheelieSurfaceKind::Wood),
        rect(35.0, 40.0, -62.0, -57.0, WheelieSurfaceKind::Wood),
        // 7B. Metallic Launch Pad exiting Curve #2 (bx in 45..=48 -> x: 45..49, center 47.0; bz in -72..=-67)
        rect(45.0, 49.0, -72.0, -66.0, WheelieSurfaceKind::Metal),
        // 8C. Checkpoint Deck #2 after Rotating Discs (bx in 44..=49 -> x: 44..50, center 47.0; bz in -93..=-88)
        rect(44.0, 50.0, -93.0, -88.0, WheelieSurfaceKind::Wood),
        // 9. Narrow Metallic Pendulum Gauntlet Runway (bx in 46..=47 -> x: 46..48, center 47.0; bz in -118..=-94)
        rect(45.85, 48.15, -118.0, -93.0, WheelieSurfaceKind::Metal),
        // 10A. Final Stretch Wooden Platform (gap = 2.0 from runway)
        rect(45.0, 49.0, -125.0, -120.0, WheelieSurfaceKind::Wood),
        // 10B. Final Stretch Narrow Metallic Bridge (flush with 10A)
        rect(45.85, 48.15, -135.0, -125.0, WheelieSurfaceKind::Metal),
        // 10C. Finish Archway Deck (bx in 43..=50 -> x: 43..51, center 47.0; bz in -147..=-138)
        rect(43.0, 51.0, -147.0, -137.5, WheelieSurfaceKind::Wood),
    ];

    let curves = vec![
        // 4. First 90° Right Curved Metallic Grate Bridge:
        //    entry at (0.5, -52.5) heading -Z -> exit at (7.5, -59.5) heading +X
        WheelieCurvedBridge {
            center_xz: [ox + 7.5, oz - 52.5],
            radius: 7.0,
            half_width: 1.45,
            start_angle: PI,
            end_angle: 1.5 * PI,
            surface_y: oy,
            material: WheelieSurfaceKind::Metal,
        },
        // 7A. Second 90° Left Curved Oak Wood Bridge:
        //     entry at (40.0, -59.5) heading +X -> exit at (47.0, -66.5) heading -Z
        WheelieCurvedBridge {
            center_xz: [ox + 40.0, oz - 66.5],
            radius: 7.0,
            half_width: 1.45,
            start_angle: FRAC_PI_2,
            end_angle: 0.0,
            surface_y: oy,
            material: WheelieSurfaceKind::Wood,
        },
    ];

    let discs = vec![
        // 8A. Metallic Steel Turntable Disc #1 (CW spin)
        WheelieRotatingDisc {
            center_xz: [ox + 47.0, oz - 76.2],
            radius: 3.55,
            surface_y: oy,
            angular_speed: 0.56,
            initial_angle: 0.2,
            material: WheelieSurfaceKind::Metal,
        },
        // 8B. Oak & Iron Turntable Disc #2 (CCW spin, subtly offset +X)
        WheelieRotatingDisc {
            center_xz: [ox + 48.0, oz - 83.9],
            radius: 3.55,
            surface_y: oy,
            angular_speed: -0.62,
            initial_angle: 1.1,
            material: WheelieSurfaceKind::Wood,
        },
    ];

    // 9. Three Giant Swinging Oak Barrel-Log Pendulums over the narrow metallic runway
    let pendulums = vec![
        WheeliePendulumDef {
            pivot: Vec3::new(ox + 47.0, oy + 9.2, oz - 99.5),
            chain_length: 7.75,
            max_angle_rad: 0.58,
            freq_rad_s: 1.62,
            phase_rad: 0.0,
            log_radius: 0.54,
            log_half_len_z: 0.85,
        },
        WheeliePendulumDef {
            pivot: Vec3::new(ox + 47.0, oy + 9.2, oz - 106.0),
            chain_length: 7.75,
            max_angle_rad: 0.58,
            freq_rad_s: 1.62,
            phase_rad: 2.15,
            log_radius: 0.54,
            log_half_len_z: 0.85,
        },
        WheeliePendulumDef {
            pivot: Vec3::new(ox + 47.0, oy + 9.2, oz - 112.5),
            chain_length: 7.75,
            max_angle_rad: 0.58,
            freq_rad_s: 1.62,
            phase_rad: 4.30,
            log_radius: 0.54,
            log_half_len_z: 0.85,
        },
    ];

    // Catenary dock ropes matching the fence posts along Start Dock, Checkpoint #1, and Finish Deck!
    let rope = |x0: f32, z0: f32, x1: f32, z1: f32, sag: f32| WheelieRopeSpan {
        start: Vec3::new(ox + x0, oy + 0.92, oz + z0),
        end: Vec3::new(ox + x1, oy + 0.92, oz + z1),
        sag,
    };
    let ropes = vec![
        // Start Dock left & right rope railings (x = -2.5 and +3.5)
        rope(-2.5, 1.5, -2.5, -2.5, 0.24),
        rope(-2.5, -2.5, -2.5, -6.5, 0.24),
        rope(-2.5, -6.5, -2.5, -10.5, 0.24),
        rope(3.5, 1.5, 3.5, -2.5, 0.24),
        rope(3.5, -2.5, 3.5, -6.5, 0.24),
        rope(3.5, -6.5, 3.5, -10.5, 0.24),
        // Checkpoint Deck #1 side rope railings (z = -62.5 and -56.5)
        rope(7.5, -62.5, 11.5, -62.5, 0.22),
        rope(11.5, -62.5, 15.5, -62.5, 0.22),
        rope(7.5, -56.5, 11.5, -56.5, 0.22),
        rope(11.5, -56.5, 15.5, -56.5, 0.22),
        // Finish Deck perimeter rope railings (left x=43.5, right x=50.5, back z=-146.5)
        rope(43.5, -138.5, 43.5, -142.5, 0.24),
        rope(43.5, -142.5, 43.5, -146.5, 0.24),
        rope(50.5, -138.5, 50.5, -142.5, 0.24),
        rope(50.5, -142.5, 50.5, -146.5, 0.24),
        rope(43.5, -146.5, 47.0, -146.5, 0.22),
        rope(47.0, -146.5, 50.5, -146.5, 0.22),
    ];

    let checkpoints = vec![
        WheelieCheckpoint {
            index: 0,
            label: "Start Dock",
            trigger_min: [ox - 3.0, oz - 11.0],
            trigger_max: [ox + 4.0, oz + 2.0],
            respawn_pos: Vec3::new(ox + 0.5, oy, oz - 1.5),
            respawn_heading_rad: 0.0,
        },
        WheelieCheckpoint {
            index: 1,
            label: "Sky Checkpoint 1",
            trigger_min: [ox + 8.0, oz - 63.0],
            trigger_max: [ox + 16.0, oz - 56.0],
            respawn_pos: Vec3::new(ox + 10.5, oy, oz - 59.5),
            respawn_heading_rad: FRAC_PI_2,
        },
        WheelieCheckpoint {
            index: 2,
            label: "Sky Checkpoint 2",
            trigger_min: [ox + 44.0, oz - 93.0],
            trigger_max: [ox + 50.0, oz - 88.0],
            respawn_pos: Vec3::new(ox + 47.0, oy, oz - 90.5),
            respawn_heading_rad: 0.0,
        },
    ];

    // Finish archway pillars flanking the finish line at z = -140.5
    let finish_posts = [
        Vec3::new(ox + 44.5, oy + 3.45, oz - 140.5),
        Vec3::new(ox + 49.5, oy + 3.45, oz - 140.5),
    ];

    // Clean centerline guide waypoints for camera framing & showcase verification autopilot
    let guide_waypoints = vec![
        Vec3::new(ox + 0.5, oy, oz - 1.5),
        Vec3::new(ox + 0.5, oy, oz - 11.0),
        Vec3::new(ox + 0.5, oy, oz - 42.0),
        Vec3::new(ox + 0.5, oy, oz - 52.5),
        Vec3::new(ox + 2.55, oy, oz - 57.45),
        Vec3::new(ox + 7.5, oy, oz - 59.5),
        Vec3::new(ox + 15.5, oy, oz - 59.5),
        Vec3::new(ox + 21.5, oy, oz - 58.5),
        Vec3::new(ox + 29.5, oy, oz - 60.5),
        Vec3::new(ox + 40.0, oy, oz - 59.5),
        Vec3::new(ox + 44.95, oy, oz - 61.55),
        Vec3::new(ox + 47.0, oy, oz - 66.5),
        Vec3::new(ox + 47.0, oy, oz - 76.2),
        Vec3::new(ox + 47.8, oy, oz - 83.9),
        Vec3::new(ox + 47.0, oy, oz - 90.5),
        Vec3::new(ox + 47.0, oy, oz - 118.0),
        Vec3::new(ox + 47.0, oy, oz - 134.5),
        Vec3::new(ox + 47.0, oy, oz - 142.8),
    ];

    WheelieCourse {
        origin,
        platforms,
        curves,
        discs,
        pendulums,
        ropes,
        checkpoints,
        finish_posts,
        finish_z: oz - 140.5,
        finish_min_x: ox + 43.0,
        finish_max_x: ox + 51.0,
        finish_stop_pos: Vec3::new(ox + 47.0, oy, oz - 143.0),
        guide_waypoints,
    }
}

impl WheelieCourse {
    /// Queries the analytic walkable/rollable sky-course surface at world `(x, z)`.
    /// Returns the most supportive surface hit (preferring largest positive `edge_margin`)
    /// including tangential velocity from rotating discs!
    pub fn sample_surface(&self, x: f32, z: f32) -> Option<WheelieSurfaceSample> {
        let mut best: Option<WheelieSurfaceSample> = None;
        let tol = WHEELIE_WHEEL_HALF_WIDTH * 0.72;

        // 1. Axis-aligned platforms & narrow beams
        for p in &self.platforms {
            let dx_lo = x - (p.min_x - tol);
            let dx_hi = (p.max_x + tol) - x;
            let dz_lo = z - (p.min_z - tol);
            let dz_hi = (p.max_z + tol) - z;
            let margin = dx_lo.min(dx_hi).min(dz_lo).min(dz_hi);
            if margin >= 0.0 {
                let candidate = WheelieSurfaceSample {
                    surface_y: p.surface_y,
                    material: p.material,
                    surface_vel_xz: [0.0, 0.0],
                    surface_omega: 0.0,
                    edge_margin: margin,
                };
                if best.is_none_or(|b| candidate.edge_margin > b.edge_margin) {
                    best = Some(candidate);
                }
            }
        }

        // 2. Smooth 90° curved bridges
        for c in &self.curves {
            let rx = x - c.center_xz[0];
            let rz = z - c.center_xz[1];
            let dist = (rx * rx + rz * rz).sqrt();
            let radial_margin = (c.half_width + tol) - (dist - c.radius).abs();
            if radial_margin >= 0.0 {
                // Normalize atan2 into [0, TAU) so PI..1.5*PI and 0..0.5*PI both compare cleanly!
                let mut ang = rz.atan2(rx);
                if ang < 0.0 {
                    ang += std::f32::consts::TAU;
                }
                let lo = c.start_angle.min(c.end_angle) - 0.09;
                let hi = c.start_angle.max(c.end_angle) + 0.09;
                // Handle angles near 0 / TAU smoothly
                let ang_alt = if ang > PI + FRAC_PI_2 {
                    ang - std::f32::consts::TAU
                } else {
                    ang
                };
                let inside = (ang >= lo && ang <= hi) || (ang_alt >= lo && ang_alt <= hi);
                if inside {
                    let candidate = WheelieSurfaceSample {
                        surface_y: c.surface_y,
                        material: c.material,
                        surface_vel_xz: [0.0, 0.0],
                        surface_omega: 0.0,
                        edge_margin: radial_margin,
                    };
                    if best.is_none_or(|b| candidate.edge_margin > b.edge_margin) {
                        best = Some(candidate);
                    }
                }
            }
        }

        // 3. Rotating circular turntable discs (with tangential carry velocity!)
        for d in &self.discs {
            let rx = x - d.center_xz[0];
            let rz = z - d.center_xz[1];
            let dist = (rx * rx + rz * rz).sqrt();
            let margin = (d.radius + tol) - dist;
            if margin >= 0.0 {
                // CW rotation in XZ: x' = x cos(w t) - z sin(w t), z' = x sin(w t) + z cos(w t)
                // => vx = -w * rz, vz = +w * rx
                let vx = -d.angular_speed * rz;
                let vz = d.angular_speed * rx;
                let candidate = WheelieSurfaceSample {
                    surface_y: d.surface_y,
                    material: d.material,
                    surface_vel_xz: [vx, vz],
                    surface_omega: d.angular_speed,
                    edge_margin: margin,
                };
                if best.is_none_or(|b| candidate.edge_margin > b.edge_margin) {
                    best = Some(candidate);
                }
            }
        }

        best
    }
}

fn put_blk(blocks: &mut Vec<(IVec3, String)>, origin: IVec3, dx: i32, dy: i32, dz: i32, id: &str) {
    blocks.push((
        IVec3::new(origin.x + dx, origin.y + dy, origin.z + dz),
        id.to_string(),
    ));
}

fn build_wood_deck(
    blocks: &mut Vec<(IVec3, String)>,
    origin: IVec3,
    x0: i32,
    x1: i32,
    z0: i32,
    z1: i32,
) {
    for x in x0..=x1 {
        for z in z0..=z1 {
            let border = x == x0 || x == x1 || z == z0 || z == z1;
            let top_blk = if border {
                "minecraft:spruce_planks"
            } else {
                "minecraft:oak_planks"
            };
            put_blk(blocks, origin, x, -1, z, top_blk);
            if border {
                put_blk(blocks, origin, x, -2, z, "minecraft:stripped_spruce_log");
            }
        }
    }
}

fn build_metal_deck(
    blocks: &mut Vec<(IVec3, String)>,
    origin: IVec3,
    x0: i32,
    x1: i32,
    z0: i32,
    z1: i32,
) {
    for x in x0..=x1 {
        for z in z0..=z1 {
            let border = x == x0 || x == x1 || z == z0 || z == z1;
            let top_blk = if border {
                "minecraft:polished_andesite"
            } else if (x + z).rem_euclid(2) == 0 {
                "minecraft:iron_block"
            } else {
                "minecraft:smooth_quartz"
            };
            put_blk(blocks, origin, x, -1, z, top_blk);
            if border {
                put_blk(blocks, origin, x, -2, z, "minecraft:polished_deepslate");
            }
        }
    }
}

fn build_lantern_post(
    blocks: &mut Vec<(IVec3, String)>,
    origin: IVec3,
    px: i32,
    pz: i32,
    inward_dx: i32,
    inward_dz: i32,
) {
    put_blk(blocks, origin, px, 0, pz, "minecraft:oak_fence");
    put_blk(blocks, origin, px, 1, pz, "minecraft:oak_fence");
    put_blk(blocks, origin, px, 2, pz, "minecraft:oak_fence");
    put_blk(blocks, origin, px, 3, pz, "minecraft:spruce_slab[type=bottom]");
    put_blk(
        blocks,
        origin,
        px + inward_dx,
        3,
        pz + inward_dz,
        "minecraft:spruce_slab[type=bottom]",
    );
    put_blk(
        blocks,
        origin,
        px + inward_dx,
        2,
        pz + inward_dz,
        "minecraft:lantern[hanging=true]",
    );
}

/// Emits authentic Minecraft 26.3 world blocks for all static docks, floating platforms,
/// narrow balance beam, checkpoint lantern posts, pendulum timber gantry towers, finish archway,
/// and a scenic sunlit cloud-sea layer beneath the sky course!
pub fn build_wheelie_world_blocks(origin: IVec3) -> Vec<(IVec3, String)> {
    let mut blocks: Vec<(IVec3, String)> = Vec::with_capacity(6500);

    // ── 1. START DOCK (x: -3..=3, z: -11..=1) ──
    build_wood_deck(&mut blocks, origin, -3, 3, -11, 1);
    for &z in &[1, -3, -7] {
        put_blk(&mut blocks, origin, -3, 0, z, "minecraft:oak_fence");
        put_blk(&mut blocks, origin, 3, 0, z, "minecraft:oak_fence");
    }
    build_lantern_post(&mut blocks, origin, -3, -11, 1, 0);
    build_lantern_post(&mut blocks, origin, 3, -11, -1, 0);

    // ── 2. FLOATING JUMP PLATFORMS #1 ──
    build_wood_deck(&mut blocks, origin, -2, 2, -19, -15);
    build_metal_deck(&mut blocks, origin, -2, 2, -27, -23);
    build_wood_deck(&mut blocks, origin, -2, 2, -35, -31);
    build_wood_deck(&mut blocks, origin, -2, 2, -42, -39);

    // ── 3. NARROW BALANCE BEAM (x = 0, z: -53..=-43) ──
    for z in -53..=-43 {
        put_blk(&mut blocks, origin, 0, -1, z, "minecraft:oak_planks");
        put_blk(&mut blocks, origin, 0, -2, z, "minecraft:stripped_spruce_log");
    }

    // ── 5. CHECKPOINT DECK #1 (x: 7..=15, z: -63..=-57) ──
    build_wood_deck(&mut blocks, origin, 7, 15, -63, -57);
    for &x in &[7, 11] {
        put_blk(&mut blocks, origin, x, 0, -63, "minecraft:oak_fence");
        put_blk(&mut blocks, origin, x, 0, -57, "minecraft:oak_fence");
    }
    build_lantern_post(&mut blocks, origin, 15, -63, 0, 1);
    build_lantern_post(&mut blocks, origin, 15, -57, 0, -1);

    // ── 6. STAGGERED FLOATING PLATFORMS #2 (heading +X) ──
    build_metal_deck(&mut blocks, origin, 19, 23, -61, -57);
    build_wood_deck(&mut blocks, origin, 27, 31, -63, -59);
    build_wood_deck(&mut blocks, origin, 35, 39, -62, -58);

    // ── 7B. METALLIC LAUNCH PAD EXITING CURVE #2 (x: 45..=48, z: -72..=-67) ──
    build_metal_deck(&mut blocks, origin, 45, 48, -72, -67);

    // ── 8C. CHECKPOINT DECK #2 AFTER ROTATING DISCS (x: 44..=49, z: -93..=-89) ──
    build_wood_deck(&mut blocks, origin, 44, 49, -93, -89);
    build_lantern_post(&mut blocks, origin, 44, -93, 1, 0);
    build_lantern_post(&mut blocks, origin, 49, -93, -1, 0);

    // ── 9. PENDULUM GAUNTLET RUNWAY (x: 46..=47, z: -118..=-94) + 3 TIMBER GANTRY TOWERS ──
    for z in -118i32..=-94 {
        let blk = if z.rem_euclid(2) == 0 {
            "minecraft:iron_block"
        } else {
            "minecraft:smooth_quartz"
        };
        put_blk(&mut blocks, origin, 46, -1, z, blk);
        put_blk(&mut blocks, origin, 47, -1, z, blk);
        put_blk(&mut blocks, origin, 46, -2, z, "minecraft:polished_deepslate");
        put_blk(&mut blocks, origin, 47, -2, z, "minecraft:polished_deepslate");
    }
    for &gz in &[-100, -106, -113] {
        for x in 42..=51 {
            put_blk(&mut blocks, origin, x, -2, gz, "minecraft:polished_andesite");
        }
        for y in -1..=9 {
            let blk = if y == -1 || y == 9 {
                "minecraft:polished_deepslate"
            } else {
                "minecraft:stripped_oak_log"
            };
            put_blk(&mut blocks, origin, 42, y, gz, blk);
            put_blk(&mut blocks, origin, 51, y, gz, blk);
        }
        for x in 43..=50 {
            put_blk(&mut blocks, origin, x, 9, gz, "minecraft:spruce_planks");
        }
        put_blk(&mut blocks, origin, 46, 9, gz, "minecraft:iron_block");
        put_blk(&mut blocks, origin, 47, 9, gz, "minecraft:iron_block");
    }

    // ── 10A. FINAL STRETCH OAK PLATFORM (x: 45..=48, z: -125..=-121) ──
    build_wood_deck(&mut blocks, origin, 45, 48, -125, -121);

    // ── 10B. FINAL STRETCH NARROW METALLIC BRIDGE (x: 46..=47, z: -135..=-126) ──
    for z in -135i32..=-126 {
        let blk = if z.rem_euclid(2) == 0 {
            "minecraft:iron_block"
        } else {
            "minecraft:smooth_quartz"
        };
        put_blk(&mut blocks, origin, 46, -1, z, blk);
        put_blk(&mut blocks, origin, 47, -1, z, blk);
        put_blk(&mut blocks, origin, 46, -2, z, "minecraft:polished_deepslate");
        put_blk(&mut blocks, origin, 47, -2, z, "minecraft:polished_deepslate");
    }

    // ── 10C. FINISH ARCHWAY DECK (x: 43..=50, z: -147..=-138) ──
    build_wood_deck(&mut blocks, origin, 43, 50, -147, -138);
    for &z in &[-139, -143] {
        put_blk(&mut blocks, origin, 43, 0, z, "minecraft:oak_fence");
        put_blk(&mut blocks, origin, 50, 0, z, "minecraft:oak_fence");
    }
    put_blk(&mut blocks, origin, 43, 0, -147, "minecraft:oak_fence");
    put_blk(&mut blocks, origin, 47, 0, -147, "minecraft:oak_fence");
    put_blk(&mut blocks, origin, 50, 0, -147, "minecraft:oak_fence");
    build_lantern_post(&mut blocks, origin, 43, -138, 1, 0);
    build_lantern_post(&mut blocks, origin, 50, -138, -1, 0);
    build_lantern_post(&mut blocks, origin, 43, -147, 1, 0);
    build_lantern_post(&mut blocks, origin, 50, -147, -1, 0);
    for &px in &[44, 49] {
        put_blk(&mut blocks, origin, px, 0, -141, "minecraft:quartz_pillar");
        put_blk(&mut blocks, origin, px, 1, -141, "minecraft:stripped_oak_log");
        put_blk(&mut blocks, origin, px, 2, -141, "minecraft:stripped_oak_log");
        put_blk(&mut blocks, origin, px, 3, -141, "minecraft:quartz_pillar");
        put_blk(&mut blocks, origin, px, 4, -141, "minecraft:spruce_slab[type=bottom]");
    }
    put_blk(&mut blocks, origin, 43, 4, -141, "minecraft:spruce_slab[type=bottom]");
    put_blk(&mut blocks, origin, 43, 3, -141, "minecraft:lantern[hanging=true]");
    put_blk(&mut blocks, origin, 50, 4, -141, "minecraft:spruce_slab[type=bottom]");
    put_blk(&mut blocks, origin, 50, 3, -141, "minecraft:lantern[hanging=true]");

    blocks
}
