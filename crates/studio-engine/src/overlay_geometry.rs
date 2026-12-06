//! Pure 3D overlay geometry & skinned-actor vertex builders for `studio-engine`.
//!
//! Stateless helper functions that accept `glam` transforms, `studio-cinematics` lights/emitters,
//! `studio-timeline` evaluated bones/mesh parts, and `studio-rigging` skins / `.bbmodel` posed
//! cubes, writing directly into Horizon's [`Vertex`] entity buffers or `[f32; 8]` debug line
//! buffers with zero dependency on editor UI or gameplay state.

#![allow(dead_code)]

use glam::{Mat3, Mat4, Quat, Vec3};
use horizon_client_render::mesher::Vertex;
use studio_cinematics::{ActorVisualFx, LightKind, ParticleEmitter, ParticleKind, SceneLight};
use studio_rigging::{PosedCube, skin::SkinAtlas};
use studio_timeline::{BoneId, CameraPose, EvaluatedBone, EvaluatedMeshPart, Sequence};

/// Full bright lightmap value `(sky = 15, block = 15)` in Horizon's 16x fixed-point encoding.
pub const FULL_BRIGHT_LIGHT: u32 = (15 << 4) | ((15 << 4) << 8);

/// Packs normalized `0.0..=1.0` RGBA floats into little-endian `RGBA8` `u32`.
#[inline]
pub fn pack_rgba8(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    f(r) | (f(g) << 8) | (f(b) << 16) | (f(a) << 24)
}

/// Builds Horizon entity quad vertices (and optional emissive / selected-bone glow vertices)
/// for a skinned timeline actor evaluated at the current time.
#[allow(clippy::too_many_arguments)]
pub fn build_skinned_actor_vertices(
    out: &mut Vec<Vertex>,
    glowing_out: &mut Vec<Vertex>,
    parts: &[EvaluatedMeshPart],
    skin_name: &str,
    atlas: &SkinAtlas,
    selected_bone: Option<BoneId>,
    cam_pos: Vec3,
    fx: Option<&ActorVisualFx>,
    time_s: f32,
) {
    let white_uv = atlas.white_uv_rect();
    let gold_rgba = pack_rgba8(1.0, 0.85, 0.2, 1.0);

    let (tint, opacity, scale, jitter, emissive) = if let Some(f) = fx {
        (
            f.tint_rgb,
            f.opacity.clamp(0.05, 1.0),
            f.scale.clamp(0.2, 4.0),
            f.glitch_jitter.clamp(0.0, 1.0),
            f.emissive_boost.clamp(0.0, 2.0),
        )
    } else {
        ([1.0, 1.0, 1.0], 1.0, 1.0, 0.0, 0.0)
    };
    let anchor = parts
        .first()
        .map(|p| p.world_matrix.w_axis.truncate())
        .unwrap_or(Vec3::ZERO);

    for (idx, part) in parts.iter().enumerate() {
        let px_uvs = part.skin_part.face_uvs();
        let mut has_skin = true;
        let face_uvs = px_uvs.faces.map(|rect| {
            atlas.map_skin_uv(skin_name, rect).unwrap_or_else(|| {
                has_skin = false;
                white_uv
            })
        });
        let base_rgb = if has_skin {
            [1.0, 1.0, 1.0]
        } else {
            part.fallback_color
        };
        let boost = 1.0 + emissive * 0.35;
        let color = pack_rgba8(
            (base_rgb[0] * tint[0] * boost).min(1.0),
            (base_rgb[1] * tint[1] * boost).min(1.0),
            (base_rgb[2] * tint[2] * boost).min(1.0),
            opacity,
        );
        let mut mat = part.world_matrix;
        let mut size = part.size;
        if (scale - 1.0).abs() > 1e-3 {
            let offset = mat.w_axis.truncate() - anchor;
            let scaled_pos = anchor + offset * scale;
            mat.w_axis = scaled_pos.extend(1.0);
            size *= scale;
        }
        if jitter > 1e-3 {
            let phase = time_s * 37.0 + idx as f32 * 5.7;
            let j = Vec3::new(
                phase.sin(),
                (phase * 1.37).cos() * 0.4,
                (phase * 0.83).sin(),
            ) * (jitter * 0.14);
            mat.w_axis = (mat.w_axis.truncate() + j).extend(1.0);
        }

        push_entity_box_uv(
            out,
            mat,
            size,
            cam_pos,
            face_uvs,
            color,
            FULL_BRIGHT_LIGHT,
        );

        if emissive > 0.35 && !part.is_overlay {
            let em_col = pack_rgba8(tint[0], tint[1], tint[2], (emissive * 0.45).min(0.9));
            push_entity_box_uv(
                glowing_out,
                mat,
                size * 1.03,
                cam_pos,
                [white_uv; 6],
                em_col,
                FULL_BRIGHT_LIGHT,
            );
        }

        if selected_bone == Some(part.bone) && !part.is_overlay {
            push_entity_box_uv(
                glowing_out,
                mat,
                size,
                cam_pos,
                [white_uv; 6],
                gold_rgba,
                FULL_BRIGHT_LIGHT,
            );
        }
    }
}

/// Builds Horizon entity quad vertices for posed Blockbench `.bbmodel` cubes.
pub fn push_posed_cubes(
    out: &mut Vec<Vertex>,
    cubes: &[PosedCube],
    texture_slot: Option<&str>,
    atlas: &SkinAtlas,
    cam_pos: Vec3,
) {
    let white_uv = atlas.white_uv_rect();
    let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);

    for cube in cubes {
        let (face_uvs, rgba) = if let (Some(slot), Some(uvs)) = (texture_slot, cube.face_uvs) {
            let mapped = uvs.map(|r| atlas.map_normalized_uv(slot, r).unwrap_or(white_uv));
            (mapped, white_rgba)
        } else {
            (
                [white_uv; 6],
                pack_rgba8(cube.color[0], cube.color[1], cube.color[2], 1.0),
            )
        };
        push_entity_box_uv(
            out,
            cube.world_matrix,
            cube.size,
            cam_pos,
            face_uvs,
            rgba,
            FULL_BRIGHT_LIGHT,
        );
    }
}

/// Appends a single UV-mapped oriented cuboid (6 faces = 24 vertices) in camera-relative coordinates.
#[allow(clippy::too_many_arguments)]
pub fn push_entity_box_uv(
    out: &mut Vec<Vertex>,
    transform: Mat4,
    size: Vec3,
    cam_pos: Vec3,
    face_uvs: [[f32; 4]; 6],
    color: u32,
    light: u32,
) {
    let h = size * 0.5;
    let faces: [([Vec3; 4], Vec3); 6] = [
        // 0: +Z Front
        (
            [
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
            ],
            Vec3::Z,
        ),
        // 1: -Z Back
        (
            [
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
            ],
            Vec3::NEG_Z,
        ),
        // 2: +X Left
        (
            [
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, h.z),
            ],
            Vec3::X,
        ),
        // 3: -X Right
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::NEG_X,
        ),
        // 4: +Y Top
        (
            [
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::Y,
        ),
        // 5: -Y Bottom
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(-h.x, -h.y, h.z),
            ],
            Vec3::NEG_Y,
        ),
    ];
    let normal_mat = Mat3::from_mat4(transform);

    for ((corners, local_n), [u0, v0, u1, v1]) in faces.into_iter().zip(face_uvs) {
        let wn = (normal_mat * local_n).normalize_or_zero();
        let norm_snorm = [
            (wn.x * 127.0).round() as i8,
            (wn.y * 127.0).round() as i8,
            (wn.z * 127.0).round() as i8,
            -127,
        ];
        // Bottom-left, bottom-right, top-right, top-left (V=0 is top in PNG/Minecraft)
        let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        for (c, uv) in corners.into_iter().zip(uvs) {
            let p = transform.transform_point3(c) - cam_pos;
            out.push(Vertex {
                pos: p.to_array(),
                uv,
                layer: 0,
                color,
                light,
                normal: norm_snorm,
                glint_uv: [0.0, 0.0],
            });
        }
    }
}

/// Appends a single additive billboard / volumetric quad (4 vertices) in camera-relative coordinates.
#[allow(clippy::too_many_arguments)]
pub fn push_additive_quad(
    out: &mut Vec<Vertex>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    cam_pos: Vec3,
    uv_rect: [f32; 4],
    color: u32,
) {
    let [u0, v0, u1, v1] = uv_rect;
    let pts = [p0, p1, p2, p3];
    let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
    for (p, uv) in pts.into_iter().zip(uvs) {
        out.push(Vertex {
            pos: (p - cam_pos).to_array(),
            uv,
            layer: 0,
            color,
            light: FULL_BRIGHT_LIGHT,
            normal: [0, 127, 0, -127],
            glint_uv: [0.0, 0.0],
        });
    }
}

/// Appends a 12-segment additive volumetric spotlight light-beam cone mesh.
#[allow(clippy::too_many_arguments)]
pub fn push_volumetric_spot_cone(
    out: &mut Vec<Vertex>,
    apex: Vec3,
    dir: Vec3,
    length: f32,
    outer_angle_deg: f32,
    rgb: [f32; 3],
    opacity: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let fwd = dir.normalize_or_zero();
    let fwd = if fwd.length_squared() < 1e-6 {
        -Vec3::Y
    } else {
        fwd
    };
    let up_hint = if fwd.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
    let right = fwd.cross(up_hint).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();

    let cone_len = length.clamp(2.5, 18.0);
    let base_radius = cone_len * outer_angle_deg.to_radians().tan().clamp(0.12, 1.4);
    let apex_radius = 0.14;
    let base_center = apex + fwd * cone_len;
    let segments = 12usize;

    let top_col = pack_rgba8(rgb[0], rgb[1], rgb[2], (opacity * 0.55).clamp(0.02, 0.55));
    let bot_col = pack_rgba8(rgb[0], rgb[1], rgb[2], (opacity * 0.05).clamp(0.01, 0.12));
    let [u0, v0, u1, v1] = white_uv;

    for i in 0..segments {
        let a0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;
        let r0 = right * a0.cos() + up * a0.sin();
        let r1 = right * a1.cos() + up * a1.sin();
        let t0 = apex + r0 * apex_radius;
        let t1 = apex + r1 * apex_radius;
        let b0 = base_center + r0 * base_radius;
        let b1 = base_center + r1 * base_radius;

        let verts = [
            (b0, [u0, v1], bot_col),
            (b1, [u1, v1], bot_col),
            (t1, [u1, v0], top_col),
            (t0, [u0, v0], top_col),
        ];
        for (p, uv, color) in verts {
            out.push(Vertex {
                pos: (p - cam_pos).to_array(),
                uv,
                layer: 0,
                color,
                light: FULL_BRIGHT_LIGHT,
                normal: [0, 127, 0, -127],
                glint_uv: [0.0, 0.0],
            });
        }
    }
}

/// Appends deterministic camera-facing billboard quads for a [`ParticleEmitter`] at `time_s`.
#[allow(clippy::too_many_arguments)]
pub fn push_particle_emitter_quads(
    out: &mut Vec<Vertex>,
    emitter: &ParticleEmitter,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let count = (emitter.rate.round() as usize).clamp(4, 36);
    let life_s = match emitter.kind {
        ParticleKind::Fire => 1.15,
        ParticleKind::Embers => 1.85,
        ParticleKind::Smoke => 2.40,
        ParticleKind::Magic => 2.20,
        ParticleKind::Dust => 3.50,
        ParticleKind::Snow => 3.20,
    };

    for i in 0..count {
        let seed = emitter.id as f32 * 13.7 + i as f32 * 1.618_034;
        let h1 = (seed * 12.9898).sin().fract().abs();
        let h2 = (seed * 78.233).sin().fract().abs();
        let h3 = (seed * 37.719).sin().fract().abs();
        let age = ((time_s / life_s) + h1).fract();
        let angle = h2 * std::f32::consts::TAU;
        let rad = h3.sqrt() * emitter.spread.max(0.1);

        let sway_x = (time_s * 1.8 + seed).sin() * 0.22 * age;
        let sway_z = (time_s * 1.5 + seed * 1.3).cos() * 0.22 * age;
        let y_off = match emitter.kind {
            ParticleKind::Snow => 3.8 + emitter.rise_speed * age * life_s,
            ParticleKind::Dust => (h2 - 0.5) * 1.8 + (time_s * 0.7 + seed).sin() * 0.35,
            _ => emitter.rise_speed * age * life_s,
        };
        let pos = emitter.position
            + Vec3::new(
                angle.cos() * rad + sway_x,
                y_off,
                angle.sin() * rad + sway_z,
            );

        let fade = (1.0 - age).clamp(0.0, 1.0) * (age * 5.0).clamp(0.0, 1.0);
        let half = (emitter.size * (0.45 + 0.55 * (1.0 - age * 0.5))).clamp(0.04, 0.9) * 0.5;
        let alpha = match emitter.kind {
            ParticleKind::Fire => fade * 0.68,
            ParticleKind::Embers => fade * 0.85,
            ParticleKind::Magic => fade * 0.72,
            ParticleKind::Smoke => fade * 0.24,
            ParticleKind::Dust => fade * 0.35,
            ParticleKind::Snow => fade * 0.65,
        };
        let col = pack_rgba8(
            emitter.color_rgb[0],
            emitter.color_rgb[1],
            emitter.color_rgb[2],
            alpha,
        );
        push_additive_quad(
            out,
            pos - cam_right * half - cam_up * half,
            pos + cam_right * half - cam_up * half,
            pos + cam_right * half + cam_up * half,
            pos - cam_right * half + cam_up * half,
            cam_pos,
            white_uv,
            col,
        );
    }
}

/// Appends a single camera-relative debug line segment `[ax, ay, az, bx, by, bz, argb_bits, width]`.
#[inline]
pub fn push_line(
    out: &mut Vec<[f32; 8]>,
    a: Vec3,
    b: Vec3,
    cam_pos: Vec3,
    argb: u32,
    width: f32,
) {
    let ra = a - cam_pos;
    let rb = b - cam_pos;
    out.push([
        ra.x,
        ra.y,
        ra.z,
        rb.x,
        rb.y,
        rb.z,
        f32::from_bits(argb),
        width,
    ]);
}

/// Appends 3D wireframe gizmos for all enabled [`SceneLight`] sources (diamonds + spotlight cones).
pub fn push_scene_light_gizmos(
    out: &mut Vec<[f32; 8]>,
    lights: &[SceneLight],
    selected: Option<usize>,
    cam_pos: Vec3,
) {
    for (idx, light) in lights.iter().enumerate() {
        if !light.enabled {
            continue;
        }
        let rgb = light.effective_rgb();
        let is_sel = selected == Some(idx);
        let alpha = if is_sel { 0xFFu32 } else { 0xB8u32 };
        let argb = (alpha << 24)
            | (((rgb[0] * 255.0) as u32) << 16)
            | (((rgb[1] * 255.0) as u32) << 8)
            | ((rgb[2] * 255.0) as u32);
        let width = if is_sel { 2.4 } else { 1.6 };
        let r = if is_sel { 0.42 } else { 0.32 };

        let p = light.position;
        for (a, b) in [
            (Vec3::X * r, Vec3::Y * r),
            (Vec3::Y * r, -Vec3::X * r),
            (-Vec3::X * r, -Vec3::Y * r),
            (-Vec3::Y * r, Vec3::X * r),
            (Vec3::Z * r, Vec3::Y * r),
            (Vec3::Y * r, -Vec3::Z * r),
            (-Vec3::Z * r, -Vec3::Y * r),
            (-Vec3::Y * r, Vec3::Z * r),
        ] {
            push_line(out, p + a, p + b, cam_pos, argb, width);
        }

        if let LightKind::Spot {
            direction,
            outer_angle_deg,
            ..
        } = light.kind
        {
            let fwd = direction.normalize_or_zero();
            let fwd = if fwd.length_squared() < 1e-4 {
                -Vec3::Y
            } else {
                fwd
            };
            let up_hint = if fwd.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
            let right = fwd.cross(up_hint).normalize_or_zero();
            let up = right.cross(fwd).normalize_or_zero();
            let len = light.range.min(6.0);
            let cr = len * outer_angle_deg.to_radians().tan().clamp(0.15, 1.2);
            let base = p + fwd * len;
            let pts: Vec<Vec3> = (0..8)
                .map(|k| {
                    let a = (k as f32 / 8.0) * std::f32::consts::TAU;
                    base + (right * a.cos() + up * a.sin()) * cr
                })
                .collect();
            for k in 0..8 {
                push_line(out, pts[k], pts[(k + 1) % 8], cam_pos, argb, 1.4);
                if k % 2 == 0 {
                    push_line(out, p, pts[k], cam_pos, argb, 1.4);
                }
            }
        }
    }
}

/// Appends a 1-block-spaced world reference grid centered at `origin` with `+X` (red) and `+Z` (blue) axes.
pub fn push_world_grid(out: &mut Vec<[f32; 8]>, cam_pos: Vec3, origin: Vec3, half: i32) {
    let y = origin.y;
    for i in -half..=half {
        let f = i as f32;
        let col = if i == 0 { 0xB0FF_FFFF } else { 0x6088_99AA };
        push_line(
            out,
            Vec3::new(origin.x + f, y, origin.z - half as f32),
            Vec3::new(origin.x + f, y, origin.z + half as f32),
            cam_pos,
            col,
            1.2,
        );
        push_line(
            out,
            Vec3::new(origin.x - half as f32, y, origin.z + f),
            Vec3::new(origin.x + half as f32, y, origin.z + f),
            cam_pos,
            col,
            1.2,
        );
    }
    push_line(
        out,
        Vec3::new(origin.x, y + 0.01, origin.z),
        Vec3::new(origin.x + 2.0, y + 0.01, origin.z),
        cam_pos,
        0xFFFF_3838,
        2.5,
    );
    push_line(
        out,
        Vec3::new(origin.x, y + 0.01, origin.z),
        Vec3::new(origin.x, y + 0.01, origin.z + 2.0),
        cam_pos,
        0xFF38_88FF,
        2.5,
    );
}

/// Appends a 64-segment spline preview of the Director Camera motion path across `sequence.duration`.
pub fn push_camera_path(out: &mut Vec<[f32; 8]>, sequence: &Sequence, cam_pos: Vec3) {
    let steps = 64;
    let mut prev = sequence.camera.sample(0.0).position;
    for i in 1..=steps {
        let t = (i as f64 / steps as f64) * sequence.duration;
        let curr = sequence.camera.sample(t).position;
        push_line(out, prev, curr, cam_pos, 0xFFFA_B832, 2.2);
        prev = curr;
    }
}

/// Appends a 16:9 wireframe Director Camera frustum and look-target ray for `pose`.
pub fn push_camera_frustum(out: &mut Vec<[f32; 8]>, pose: CameraPose, cam_pos: Vec3) {
    let forward = (pose.target - pose.position).normalize_or_zero();
    let forward = if forward.length_squared() < 1e-6 {
        Vec3::NEG_Z
    } else {
        forward
    };
    let base_up = if forward.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let roll_q = Quat::from_axis_angle(forward, pose.roll_degrees.to_radians());
    let up = roll_q * base_up;
    let right = forward.cross(up).normalize_or_zero();
    let true_up = right.cross(forward).normalize_or_zero();

    let d = 1.1;
    let hh = d * (pose.fov_degrees.to_radians() * 0.5).tan();
    let hw = hh * (16.0 / 9.0);
    let c = pose.position + forward * d;
    let tl = c + true_up * hh - right * hw;
    let tr = c + true_up * hh + right * hw;
    let br = c - true_up * hh + right * hw;
    let bl = c - true_up * hh - right * hw;

    for corner in [tl, tr, br, bl] {
        push_line(out, pose.position, corner, cam_pos, 0xFFFF_D840, 2.0);
    }
    push_line(out, tl, tr, cam_pos, 0xFFFF_D840, 2.0);
    push_line(out, tr, br, cam_pos, 0xFFFF_D840, 2.0);
    push_line(out, br, bl, cam_pos, 0xFFFF_D840, 2.0);
    push_line(out, bl, tl, cam_pos, 0xFFFF_D840, 2.0);
    push_line(out, pose.position, pose.target, cam_pos, 0xCCDD_8822, 1.5);
}

/// Appends an axis-aligned wireframe bounding box centered at `center` with extents `size`.
pub fn push_wire_box(
    out: &mut Vec<[f32; 8]>,
    center: Vec3,
    size: Vec3,
    cam_pos: Vec3,
    argb: u32,
    width: f32,
) {
    let h = size * 0.5;
    let c = [
        center + Vec3::new(-h.x, -h.y, -h.z),
        center + Vec3::new(h.x, -h.y, -h.z),
        center + Vec3::new(h.x, -h.y, h.z),
        center + Vec3::new(-h.x, -h.y, h.z),
        center + Vec3::new(-h.x, h.y, -h.z),
        center + Vec3::new(h.x, h.y, -h.z),
        center + Vec3::new(h.x, h.y, h.z),
        center + Vec3::new(-h.x, h.y, h.z),
    ];
    for (a, b) in [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        push_line(out, c[a], c[b], cam_pos, argb, width);
    }
}

/// Appends an oriented wireframe bounding box transformed by `world` with local extents `size`.
pub fn push_oriented_wire_box(
    out: &mut Vec<[f32; 8]>,
    world: Mat4,
    size: Vec3,
    cam_pos: Vec3,
    argb: u32,
    width: f32,
) {
    let h = size * 0.5;
    let local = [
        Vec3::new(-h.x, -h.y, -h.z),
        Vec3::new(h.x, -h.y, -h.z),
        Vec3::new(h.x, -h.y, h.z),
        Vec3::new(-h.x, -h.y, h.z),
        Vec3::new(-h.x, h.y, -h.z),
        Vec3::new(h.x, h.y, -h.z),
        Vec3::new(h.x, h.y, h.z),
        Vec3::new(-h.x, h.y, h.z),
    ];
    let c = local.map(|p| world.transform_point3(p));
    for (a, b) in [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        push_line(out, c[a], c[b], cam_pos, argb, width);
    }
}

/// Appends wireframe onion-skin ghost silhouettes for non-overlay [`EvaluatedMeshPart`]s.
pub fn push_onion_skin_ghost(
    out: &mut Vec<[f32; 8]>,
    parts: &[EvaluatedMeshPart],
    cam_pos: Vec3,
    argb: u32,
) {
    for part in parts {
        if part.is_overlay {
            continue;
        }
        push_oriented_wire_box(out, part.world_matrix, part.size, cam_pos, argb, 1.6);
    }
}

/// Appends 3D skeleton bone hierarchy & bendable elbow/knee articulation gizmos.
pub fn push_skeleton_gizmos(
    out: &mut Vec<[f32; 8]>,
    bones: &[EvaluatedBone],
    selected_bone: Option<BoneId>,
    cam_pos: Vec3,
) {
    for bone in bones {
        let col = if selected_bone == Some(bone.id) {
            0xFFFF_E026
        } else {
            0xFF40_D8FF
        };
        if let Some(parent_pivot) = bone.parent_pivot {
            push_line(out, parent_pivot, bone.world_pivot, cam_pos, col, 2.2);
        }
        // Draw articulated 2-bone elbow/knee segments when limb is bendable.
        if let (Some(mid), Some(end)) = (bone.mid_joint, bone.end_effector) {
            push_line(out, bone.world_pivot, mid, cam_pos, col, 2.4);
            push_line(out, mid, end, cam_pos, col, 2.4);
        }
    }
}

/// Appends solid shaded 3D Minecraft character meshes for an evaluated timeline actor directly
/// into Horizon's live `extra_entity_verts` buffer using Horizon's atlas `white_uv` and per-part
/// palette colors (plus facial eye/hair accents and optional selected-bone highlight).
#[allow(clippy::too_many_arguments)]
pub fn push_stylized_timeline_actor(
    out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    parts: &[EvaluatedMeshPart],
    white_uv: [f32; 4],
    selected_bone: Option<BoneId>,
    cam_pos: Vec3,
    fx: Option<&ActorVisualFx>,
    time_s: f32,
) {
    let (tint, opacity, scale, jitter, emissive) = if let Some(f) = fx {
        (
            f.tint_rgb,
            f.opacity.clamp(0.05, 1.0),
            f.scale.clamp(0.2, 4.0),
            f.glitch_jitter.clamp(0.0, 1.0),
            f.emissive_boost.clamp(0.0, 2.0),
        )
    } else {
        ([1.0, 1.0, 1.0], 1.0, 1.0, 0.0, 0.0)
    };
    let anchor = parts
        .first()
        .map(|p| p.world_matrix.w_axis.truncate())
        .unwrap_or(Vec3::ZERO);

    for (idx, part) in parts.iter().enumerate() {
        // Skip outer overlay shell boxes when untextured so the solid base body stays crisp
        if part.is_overlay {
            continue;
        }
        let mut mat = part.world_matrix;
        let mut size = part.size;
        if (scale - 1.0).abs() > 1e-3 {
            let offset = mat.w_axis.truncate() - anchor;
            let scaled_pos = anchor + offset * scale;
            mat.w_axis = scaled_pos.extend(1.0);
            size *= scale;
        }
        if jitter > 1e-3 {
            let phase = time_s * 37.0 + idx as f32 * 5.7;
            let j = Vec3::new(
                phase.sin(),
                (phase * 1.37).cos() * 0.4,
                (phase * 0.83).sin(),
            ) * (jitter * 0.14);
            mat.w_axis = (mat.w_axis.truncate() + j).extend(1.0);
        }

        let boost = 1.0 + emissive * 0.35;
        let rgb = part.fallback_color;
        let color = pack_rgba8(
            (rgb[0] * tint[0] * boost).min(1.0),
            (rgb[1] * tint[1] * boost).min(1.0),
            (rgb[2] * tint[2] * boost).min(1.0),
            opacity,
        );

        push_entity_box_uv(
            out,
            mat,
            size,
            cam_pos,
            [white_uv; 6],
            color,
            FULL_BRIGHT_LIGHT,
        );

        // Add subtle Minecraft-style hair cap & eyes on the Head so orientation is immediately readable
        if part.bone == BoneId::Head {
            let hair_mat = mat * Mat4::from_translation(Vec3::new(0.0, size.y * 0.36, 0.0));
            let hair_size = Vec3::new(size.x * 1.03, size.y * 0.32, size.z * 1.03);
            let hair_col = pack_rgba8(
                (rgb[0] * 0.34).min(1.0),
                (rgb[1] * 0.26).min(1.0),
                (rgb[2] * 0.22).min(1.0),
                opacity,
            );
            push_entity_box_uv(
                out,
                hair_mat,
                hair_size,
                cam_pos,
                [white_uv; 6],
                hair_col,
                FULL_BRIGHT_LIGHT,
            );

            // Two crisp eyes on +Z front face of the head
            for side in [-1.0f32, 1.0f32] {
                let eye_mat = mat
                    * Mat4::from_translation(Vec3::new(
                        side * size.x * 0.22,
                        size.y * 0.02,
                        size.z * 0.51,
                    ));
                let eye_size = Vec3::new(size.x * 0.18, size.y * 0.12, 0.02);
                push_entity_box_uv(
                    out,
                    eye_mat,
                    eye_size,
                    cam_pos,
                    [white_uv; 6],
                    pack_rgba8(0.18, 0.32, 0.72, opacity),
                    FULL_BRIGHT_LIGHT,
                );
            }
        }

        if selected_bone == Some(part.bone) {
            let glow = pack_rgba8(1.0, 0.85, 0.2, 0.32);
            push_entity_box_uv(
                additive_out,
                mat,
                size * 1.06,
                cam_pos,
                [white_uv; 6],
                glow,
                FULL_BRIGHT_LIGHT,
            );
        }
    }
}

/// Appends a gleaming, rotating 3D golden coin medallion (`extra_entity_verts`) plus a soft
/// additive golden halo (`additive_verts`) for Minecraft Surfer and RPG collectibles.
#[allow(clippy::too_many_arguments)]
pub fn push_spinning_golden_coin(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    world_pos: Vec3,
    time_s: f32,
    phase: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let bob = (time_s * 3.4 + phase).sin() * 0.16;
    let center = world_pos + Vec3::new(0.0, bob, 0.0);
    let spin = time_s * 3.1 + phase;
    let mat = Mat4::from_translation(center) * Mat4::from_rotation_y(spin);

    // Outer rich gold disc (beveled twin cross-plates for a crisp blocky-coin silhouette)
    let outer_col = pack_rgba8(1.0, 0.82, 0.14, 1.0);
    let inner_col = pack_rgba8(1.0, 0.96, 0.45, 1.0);
    push_entity_box_uv(
        entity_out,
        mat,
        Vec3::new(0.56, 0.56, 0.14),
        cam_pos,
        [white_uv; 6],
        outer_col,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        mat,
        Vec3::new(0.32, 0.32, 0.19),
        cam_pos,
        [white_uv; 6],
        inner_col,
        FULL_BRIGHT_LIGHT,
    );

    // Soft golden additive halo billboard
    let half = 0.52;
    let halo_col = pack_rgba8(1.0, 0.84, 0.22, 0.30);
    push_additive_quad(
        additive_out,
        center - cam_right * half - cam_up * half,
        center + cam_right * half - cam_up * half,
        center + cam_right * half + cam_up * half,
        center - cam_right * half + cam_up * half,
        cam_pos,
        white_uv,
        halo_col,
    );
}

/// Appends a glowing 3D emissive bulb (`entity_out`) + soft halo billboard (`additive_out`)
/// for a Cinema 4D [`SceneLight`], visible in both vanilla Vulkan and shader packs.
#[allow(clippy::too_many_arguments)]
pub fn push_dynamic_light_bulb(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    light: &SceneLight,
    selected: bool,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    if !light.enabled {
        return;
    }
    let rgb = light.effective_rgb();
    let core_size = if selected { 0.36 } else { 0.26 };
    let core_col = pack_rgba8(
        (rgb[0] * 1.15).min(1.0),
        (rgb[1] * 1.15).min(1.0),
        (rgb[2] * 1.15).min(1.0),
        1.0,
    );
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(light.position),
        Vec3::splat(core_size),
        cam_pos,
        [white_uv; 6],
        core_col,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        additive_out,
        Mat4::from_translation(light.position),
        Vec3::splat(core_size * 1.18),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(rgb[0], rgb[1], rgb[2], 0.65),
        FULL_BRIGHT_LIGHT,
    );

    let halo = (0.45 + light.intensity * 0.22).clamp(0.45, 1.25);
    let halo_col = pack_rgba8(rgb[0], rgb[1], rgb[2], if selected { 0.42 } else { 0.26 });
    push_additive_quad(
        additive_out,
        light.position - cam_right * halo - cam_up * halo,
        light.position + cam_right * halo - cam_up * halo,
        light.position + cam_right * halo + cam_up * halo,
        light.position - cam_right * halo + cam_up * halo,
        cam_pos,
        white_uv,
        halo_col,
    );
}

/// Appends a 3D wireframe ring + vertical beacon box for a Trigger Zone or `[E]` Interaction marker.
#[allow(clippy::too_many_arguments)]
pub fn push_trigger_zone_gizmo(
    out: &mut Vec<[f32; 8]>,
    center: Vec3,
    radius: f32,
    rgb: [u8; 3],
    selected: bool,
    cam_pos: Vec3,
) {
    let r = radius.clamp(0.5, 24.0);
    let alpha = if selected { 0xFFu32 } else { 0xC8u32 };
    let argb = (alpha << 24)
        | (u32::from(rgb[0]) << 16)
        | (u32::from(rgb[1]) << 8)
        | u32::from(rgb[2]);
    let width = if selected { 2.6 } else { 1.7 };

    // Ground ring (16 segments) + upper ring at y + 2.2
    let segs = 16usize;
    let h = 2.2f32;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let p0 = center + Vec3::new(a0.cos() * r, 0.08, a0.sin() * r);
        let p1 = center + Vec3::new(a1.cos() * r, 0.08, a1.sin() * r);
        push_line(out, p0, p1, cam_pos, argb, width);
        push_line(out, p0 + Vec3::Y * h, p1 + Vec3::Y * h, cam_pos, argb, width * 0.85);
        if i % 4 == 0 {
            push_line(out, p0, p0 + Vec3::Y * h, cam_pos, argb, width * 0.9);
        }
    }

    // Central floating diamond beacon at center + Y * 1.1
    let c = center + Vec3::Y * 1.1;
    let d = if selected { 0.42 } else { 0.30 };
    for (a, b) in [
        (Vec3::X * d, Vec3::Y * d),
        (Vec3::Y * d, -Vec3::X * d),
        (-Vec3::X * d, -Vec3::Y * d),
        (-Vec3::Y * d, Vec3::X * d),
        (Vec3::Z * d, Vec3::Y * d),
        (Vec3::Y * d, -Vec3::Z * d),
        (-Vec3::Z * d, -Vec3::Y * d),
        (-Vec3::Y * d, Vec3::Z * d),
    ] {
        push_line(out, c + a, c + b, cam_pos, argb, width);
    }
}

/// Appends a glowing 3D DOOMCRAFT projectile (Sculk Plasma bolt, BFG-9000 orb, Skeleton bone bolt,
/// or Cyber-Warden cyan sonic wave) to Horizon's entity & additive buffers.
#[allow(clippy::too_many_arguments)]
pub fn push_doom_projectile(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    pos: Vec3,
    kind: studio_gameplay::DoomProjectileKind,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::DoomProjectileKind;
    let spin = time_s * 7.5;
    let (core_size, core_rgb, halo_size, halo_rgb) = match kind {
        DoomProjectileKind::PlayerPlasma => (
            Vec3::splat(0.26),
            [0.25, 0.95, 1.0],
            0.48,
            [0.10, 0.85, 1.0],
        ),
        DoomProjectileKind::PlayerBfgOrb => (
            Vec3::splat(0.62 + (time_s * 14.0).sin() * 0.08),
            [0.25, 1.0, 0.55],
            1.15,
            [0.15, 1.0, 0.45],
        ),
        DoomProjectileKind::SkeletonBolt => (
            Vec3::new(0.14, 0.14, 0.52),
            [0.98, 0.92, 0.72],
            0.30,
            [1.0, 0.85, 0.45],
        ),
        DoomProjectileKind::WardenSonicWave => (
            Vec3::new(0.75, 0.75, 0.24),
            [0.18, 0.92, 1.0],
            1.10,
            [0.12, 0.88, 1.0],
        ),
    };

    let mat = Mat4::from_translation(pos) * Mat4::from_rotation_y(spin) * Mat4::from_rotation_x(spin * 0.6);
    push_entity_box_uv(
        entity_out,
        mat,
        core_size,
        cam_pos,
        [white_uv; 6],
        pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], 1.0),
        FULL_BRIGHT_LIGHT,
    );
    push_additive_quad(
        additive_out,
        pos - cam_right * halo_size - cam_up * halo_size,
        pos + cam_right * halo_size - cam_up * halo_size,
        pos + cam_right * halo_size + cam_up * halo_size,
        pos - cam_right * halo_size + cam_up * halo_size,
        cam_pos,
        white_uv,
        pack_rgba8(halo_rgb[0], halo_rgb[1], halo_rgb[2], 0.45),
    );
}

/// Appends a spinning 3D DOOMCRAFT pickup (Medkit, Armor Vest, Shells, Plasma Cells, Weapons, Red Keycard).
#[allow(clippy::too_many_arguments)]
pub fn push_doom_pickup(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    pos: Vec3,
    kind: studio_gameplay::DoomPickupKind,
    time_s: f32,
    phase: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::DoomPickupKind;
    let bob = (time_s * 3.0 + phase).sin() * 0.14;
    let center = pos + Vec3::new(0.0, 0.55 + bob, 0.0);
    let mat = Mat4::from_translation(center) * Mat4::from_rotation_y(time_s * 2.2 + phase);

    let (body_size, body_rgb, accent_size, accent_rgb) = match kind {
        DoomPickupKind::HealthPack => (
            Vec3::new(0.56, 0.38, 0.42),
            [0.95, 0.96, 0.98],
            Vec3::new(0.32, 0.14, 0.46),
            [0.92, 0.15, 0.18],
        ),
        DoomPickupKind::ArmorVest => (
            Vec3::new(0.54, 0.58, 0.28),
            [0.20, 0.62, 0.98],
            Vec3::new(0.36, 0.22, 0.34),
            [0.52, 0.90, 1.0],
        ),
        DoomPickupKind::ShotgunShells => (
            Vec3::new(0.48, 0.30, 0.38),
            [0.86, 0.22, 0.16],
            Vec3::new(0.50, 0.10, 0.40),
            [0.98, 0.80, 0.22],
        ),
        DoomPickupKind::PlasmaCells => (
            Vec3::new(0.42, 0.52, 0.42),
            [0.18, 0.24, 0.34],
            Vec3::new(0.28, 0.42, 0.46),
            [0.15, 0.95, 1.0],
        ),
        DoomPickupKind::UnlockPlasma => (
            Vec3::new(0.88, 0.28, 0.24),
            [0.22, 0.28, 0.38],
            Vec3::new(0.60, 0.18, 0.30),
            [0.15, 0.95, 1.0],
        ),
        DoomPickupKind::UnlockBfg => (
            Vec3::new(0.98, 0.40, 0.36),
            [0.16, 0.16, 0.22],
            Vec3::new(0.54, 0.28, 0.42),
            [0.22, 1.0, 0.45],
        ),
        DoomPickupKind::RedKeycard => (
            Vec3::new(0.46, 0.30, 0.08),
            [0.98, 0.16, 0.18],
            Vec3::new(0.18, 0.16, 0.12),
            [1.0, 0.85, 0.24],
        ),
    };

    push_entity_box_uv(
        entity_out,
        mat,
        body_size,
        cam_pos,
        [white_uv; 6],
        pack_rgba8(body_rgb[0], body_rgb[1], body_rgb[2], 1.0),
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        mat,
        accent_size,
        cam_pos,
        [white_uv; 6],
        pack_rgba8(accent_rgb[0], accent_rgb[1], accent_rgb[2], 1.0),
        FULL_BRIGHT_LIGHT,
    );
    let halo = 0.54;
    push_additive_quad(
        additive_out,
        center - cam_right * halo - cam_up * halo,
        center + cam_right * halo - cam_up * halo,
        center + cam_right * halo + cam_up * halo,
        center - cam_right * halo + cam_up * halo,
        cam_pos,
        white_uv,
        pack_rgba8(accent_rgb[0], accent_rgb[1], accent_rgb[2], 0.28),
    );
}
