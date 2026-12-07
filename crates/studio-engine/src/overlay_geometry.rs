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

/// Appends a camera-relative dashed 3D line segment between `a` and `b` using dash/gap length `dash_len`.
pub fn push_dashed_line(
    out: &mut Vec<[f32; 8]>,
    a: Vec3,
    b: Vec3,
    cam_pos: Vec3,
    argb: u32,
    width: f32,
    dash_len: f32,
) {
    let delta = b - a;
    let dist = delta.length();
    if dist < 1e-4 {
        return;
    }
    let dir = delta / dist;
    let step = dash_len.max(0.15);
    let stride = step * 1.8;
    let max_dashes = 48usize;
    let mut t = 0.0f32;
    let mut count = 0usize;
    while t < dist && count < max_dashes {
        let t_end = (t + step).min(dist);
        push_line(out, a + dir * t, a + dir * t_end, cam_pos, argb, width);
        t += stride;
        count += 1;
    }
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
/// Helper that pushes a directionally-shaded untextured Minecraft voxel box (bright top, crisp
/// side contrast, soft underside) so stylized actors & props never look flat or washed out.
fn push_shaded_voxel_box(
    out: &mut Vec<Vertex>,
    transform: Mat4,
    size: Vec3,
    cam_pos: Vec3,
    white_uv: [f32; 4],
    rgb: [f32; 3],
    opacity: f32,
) {
    let h = size * 0.5;
    let faces: [([Vec3; 4], Vec3, f32); 6] = [
        (
            [
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
            ],
            Vec3::Z,
            0.94,
        ),
        (
            [
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
            ],
            Vec3::NEG_Z,
            0.78,
        ),
        (
            [
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, h.z),
            ],
            Vec3::X,
            0.84,
        ),
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::NEG_X,
            0.72,
        ),
        (
            [
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::Y,
            1.04,
        ),
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(-h.x, -h.y, h.z),
            ],
            Vec3::NEG_Y,
            0.58,
        ),
    ];
    let normal_mat = Mat3::from_mat4(transform);
    let [u0, v0, u1, v1] = white_uv;
    let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];

    for (corners, local_n, shade) in faces {
        let wn = (normal_mat * local_n).normalize_or_zero();
        let norm_snorm = [
            (wn.x * 127.0).round() as i8,
            (wn.y * 127.0).round() as i8,
            (wn.z * 127.0).round() as i8,
            -127,
        ];
        let col = pack_rgba8(
            (rgb[0] * shade).min(1.0),
            (rgb[1] * shade).min(1.0),
            (rgb[2] * shade).min(1.0),
            opacity,
        );
        for (c, uv) in corners.into_iter().zip(uvs) {
            let p = transform.transform_point3(c) - cam_pos;
            out.push(Vertex {
                pos: p.to_array(),
                uv,
                layer: 0,
                color: col,
                light: FULL_BRIGHT_LIGHT,
                normal: norm_snorm,
                glint_uv: [0.0, 0.0],
            });
        }
    }
}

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
        // Skip outer overlay shell boxes when untextured so the layered crafted details stay crisp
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
        let rgb = [
            (part.fallback_color[0] * tint[0] * boost).min(1.0),
            (part.fallback_color[1] * tint[1] * boost).min(1.0),
            (part.fallback_color[2] * tint[2] * boost).min(1.0),
        ];

        push_shaded_voxel_box(out, mat, size, cam_pos, white_uv, rgb, opacity);

        // Rich Minecraft-style layered clothing, armor trim, boots, hair, and expressive facial details
        match part.bone {
            BoneId::Head => {
                let hair_rgb = [
                    (rgb[0] * 0.32).min(1.0),
                    (rgb[1] * 0.24).min(1.0),
                    (rgb[2] * 0.19).min(1.0),
                ];
                // Crown + back hair + sideburns
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, size.y * 0.36, 0.0)),
                    Vec3::new(size.x * 1.06, size.y * 0.34, size.z * 1.06),
                    cam_pos,
                    white_uv,
                    hair_rgb,
                    opacity,
                );
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, size.y * 0.04, -size.z * 0.42)),
                    Vec3::new(size.x * 1.05, size.y * 0.72, size.z * 0.24),
                    cam_pos,
                    white_uv,
                    hair_rgb,
                    opacity,
                );
                // Sclera, irises & eyebrows on +Z face
                for side in [-1.0f32, 1.0f32] {
                    push_shaded_voxel_box(
                        out,
                        mat * Mat4::from_translation(Vec3::new(
                            side * size.x * 0.24,
                            size.y * 0.03,
                            size.z * 0.505,
                        )),
                        Vec3::new(size.x * 0.22, size.y * 0.13, 0.018),
                        cam_pos,
                        white_uv,
                        [0.95, 0.96, 0.98],
                        opacity,
                    );
                    push_shaded_voxel_box(
                        out,
                        mat * Mat4::from_translation(Vec3::new(
                            side * size.x * 0.20,
                            size.y * 0.02,
                            size.z * 0.518,
                        )),
                        Vec3::new(size.x * 0.12, size.y * 0.11, 0.018),
                        cam_pos,
                        white_uv,
                        [0.16, 0.38, 0.74],
                        opacity,
                    );
                    push_shaded_voxel_box(
                        out,
                        mat * Mat4::from_translation(Vec3::new(
                            side * size.x * 0.22,
                            size.y * 0.13,
                            size.z * 0.512,
                        )),
                        Vec3::new(size.x * 0.22, size.y * 0.055, 0.018),
                        cam_pos,
                        white_uv,
                        hair_rgb,
                        opacity,
                    );
                }
                // Subtle nose & mouth line
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, -size.y * 0.12, size.z * 0.51)),
                    Vec3::new(size.x * 0.16, size.y * 0.07, 0.02),
                    cam_pos,
                    white_uv,
                    [(rgb[0] * 0.74).min(1.0), (rgb[1] * 0.66).min(1.0), (rgb[2] * 0.60).min(1.0)],
                    opacity,
                );
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, -size.y * 0.26, size.z * 0.508)),
                    Vec3::new(size.x * 0.24, size.y * 0.055, 0.016),
                    cam_pos,
                    white_uv,
                    [0.44, 0.26, 0.22],
                    opacity,
                );
            }
            BoneId::Body => {
                // Collar trim, leather belt, and golden belt buckle
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, size.y * 0.42, 0.0)),
                    Vec3::new(size.x * 1.04, size.y * 0.14, size.z * 1.06),
                    cam_pos,
                    white_uv,
                    [(rgb[0] * 0.68).min(1.0), (rgb[1] * 0.68).min(1.0), (rgb[2] * 0.72).min(1.0)],
                    opacity,
                );
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, -size.y * 0.36, 0.0)),
                    Vec3::new(size.x * 1.05, size.y * 0.14, size.z * 1.08),
                    cam_pos,
                    white_uv,
                    [0.24, 0.16, 0.11],
                    opacity,
                );
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, -size.y * 0.36, size.z * 0.55)),
                    Vec3::new(size.x * 0.24, size.y * 0.12, 0.024),
                    cam_pos,
                    white_uv,
                    [0.94, 0.78, 0.24],
                    opacity,
                );
            }
            BoneId::LeftArm | BoneId::RightArm => {
                // Layered tunic shoulder sleeve over lower forearm
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, size.y * 0.24, 0.0)),
                    Vec3::new(size.x * 1.07, size.y * 0.44, size.z * 1.07),
                    cam_pos,
                    white_uv,
                    [(rgb[0] * 0.80).min(1.0), (rgb[1] * 0.84).min(1.0), (rgb[2] * 0.88).min(1.0)],
                    opacity,
                );
            }
            BoneId::LeftLeg | BoneId::RightLeg => {
                // Dark leather boots at the bottom of each leg
                push_shaded_voxel_box(
                    out,
                    mat * Mat4::from_translation(Vec3::new(0.0, -size.y * 0.34, 0.0)),
                    Vec3::new(size.x * 1.06, size.y * 0.32, size.z * 1.08),
                    cam_pos,
                    white_uv,
                    [0.22, 0.17, 0.14],
                    opacity,
                );
            }
            _ => {}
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

/// Appends a rectangular 3D wireframe volume + central diamond beacon for a box-shaped
/// `WorldInteraction` (`box_size: Some(size)`), centered at `center`.
#[allow(clippy::too_many_arguments)]
pub fn push_trigger_box_gizmo(
    out: &mut Vec<[f32; 8]>,
    center: Vec3,
    size: Vec3,
    rgb: [u8; 3],
    selected: bool,
    cam_pos: Vec3,
) {
    let clamped = Vec3::new(
        size.x.clamp(0.5, 64.0),
        size.y.clamp(0.5, 64.0),
        size.z.clamp(0.5, 64.0),
    );
    let alpha = if selected { 0xFFu32 } else { 0xC8u32 };
    let argb = (alpha << 24)
        | (u32::from(rgb[0]) << 16)
        | (u32::from(rgb[1]) << 8)
        | u32::from(rgb[2]);
    let width = if selected { 2.6 } else { 1.7 };

    // Outer wireframe volume
    push_wire_box(out, center, clamped, cam_pos, argb, width);

    // Subtle mid-plane crosshairs on bottom face so box footprint reads clearly on terrain
    let half = clamped * 0.5;
    let base_y = center.y - half.y + 0.04;
    let faint_argb = ((alpha / 2) << 24)
        | (u32::from(rgb[0]) << 16)
        | (u32::from(rgb[1]) << 8)
        | u32::from(rgb[2]);
    push_dashed_line(
        out,
        Vec3::new(center.x - half.x, base_y, center.z),
        Vec3::new(center.x + half.x, base_y, center.z),
        cam_pos,
        faint_argb,
        width * 0.75,
        0.35,
    );
    push_dashed_line(
        out,
        Vec3::new(center.x, base_y, center.z - half.z),
        Vec3::new(center.x, base_y, center.z + half.z),
        cam_pos,
        faint_argb,
        width * 0.75,
        0.35,
    );

    // Central floating diamond beacon at box center
    let d = if selected { 0.40 } else { 0.28 };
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
        push_line(out, center + a, center + b, cam_pos, argb, width);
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

/// World-space anchors emitted by [`push_wooden_fishing_boat`] so the seated Minecraft angler
/// can physically grip both wooden oar handles while rowing!
#[derive(Clone, Copy, Debug)]
pub struct FishingBoatAnchors {
    pub boat_base: Mat4,
    pub left_oar_grip: Vec3,
    pub right_oar_grip: Vec3,
}

/// World-space rod attachment anchors emitted by [`push_seated_fishing_angler`] so the
/// 3-segment flexible fishing rod & spinning reel attach seamlessly to the angler's hands!
#[derive(Clone, Copy, Debug)]
pub struct FishingAnglerAnchors {
    pub right_hand: Vec3,
    pub left_hand: Vec3,
    pub rod_butt: Vec3,
    pub rod_base_dir: Vec3,
    pub reel_crank_angle: f32,
}

/// Appends a multi-cube oak wooden fishing boat with animated interior-handle oars,
/// oar-blade water splash foam, and stern wake ripples while rowing!
#[allow(clippy::too_many_arguments)]
pub fn push_wooden_fishing_boat(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    boat_pos: Vec3,
    yaw_deg: f32,
    row_angle: f32,
    is_rowing: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) -> FishingBoatAnchors {
    let bob = (time_s * 2.2).sin() * 0.04;
    let row_pitch = if is_rowing {
        row_angle.sin() * 0.035
    } else {
        0.0
    };
    let roll = (time_s * 1.7).cos() * 0.022;
    // Negative yaw aligns local +Z with Horizon forward `(-sin(yaw), 0, cos(yaw))`
    // and local -X with Horizon right `(-cos(yaw), 0, -sin(yaw))`!
    let base = Mat4::from_translation(boat_pos + Vec3::new(0.0, bob, 0.0))
        * Mat4::from_rotation_y(-yaw_deg.to_radians())
        * Mat4::from_rotation_x(row_pitch)
        * Mat4::from_rotation_z(roll);

    let oak_hull = pack_rgba8(0.60, 0.43, 0.24, 1.0);
    let oak_dark = pack_rgba8(0.42, 0.28, 0.15, 1.0);
    let oak_bench = pack_rgba8(0.68, 0.51, 0.30, 1.0);
    let oar_wood = pack_rgba8(0.76, 0.58, 0.34, 1.0);
    let iron_lock = pack_rgba8(0.32, 0.34, 0.38, 1.0);

    // Bottom hull floor planks
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.08, 0.0)),
        Vec3::new(1.38, 0.16, 2.38),
        cam_pos,
        [white_uv; 6],
        oak_dark,
        FULL_BRIGHT_LIGHT,
    );
    // Left (+X) & right (-X) gunwale walls + top wood trim rail
    for sx in [-0.66f32, 0.66f32] {
        push_entity_box_uv(
            entity_out,
            base * Mat4::from_translation(Vec3::new(sx, 0.34, 0.0)),
            Vec3::new(0.14, 0.44, 2.38),
            cam_pos,
            [white_uv; 6],
            oak_hull,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            base * Mat4::from_translation(Vec3::new(sx, 0.57, 0.0)),
            Vec3::new(0.17, 0.06, 2.42),
            cam_pos,
            [white_uv; 6],
            oak_dark,
            FULL_BRIGHT_LIGHT,
        );
        // Iron oarlock pin on gunwale
        push_entity_box_uv(
            entity_out,
            base * Mat4::from_translation(Vec3::new(sx, 0.63, 0.14)),
            Vec3::new(0.08, 0.09, 0.10),
            cam_pos,
            [white_uv; 6],
            iron_lock,
            FULL_BRIGHT_LIGHT,
        );
    }
    // Bow (+Z) & stern (-Z) caps + tapered prow
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.34, 1.16)),
        Vec3::new(1.24, 0.44, 0.16),
        cam_pos,
        [white_uv; 6],
        oak_hull,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.36, 1.34)),
        Vec3::new(0.78, 0.38, 0.24),
        cam_pos,
        [white_uv; 6],
        oak_dark,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.34, -1.16)),
        Vec3::new(1.32, 0.44, 0.16),
        cam_pos,
        [white_uv; 6],
        oak_hull,
        FULL_BRIGHT_LIGHT,
    );
    // Wooden seat bench & red tackle box near the bow
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.32, -0.18)),
        Vec3::new(1.22, 0.10, 0.46),
        cam_pos,
        [white_uv; 6],
        oak_bench,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(-0.34, 0.28, 0.72)),
        Vec3::new(0.40, 0.24, 0.28),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.78, 0.22, 0.18, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    // Metal latch on tackle box
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(-0.34, 0.41, 0.72)),
        Vec3::new(0.18, 0.04, 0.10),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.86, 0.72, 0.28, 1.0),
        FULL_BRIGHT_LIGHT,
    );

    // Animated left (+X) & right (-X) wooden oars with interior grip handles!
    let mut left_oar_grip = base.transform_point3(Vec3::new(0.26, 0.66, 0.14));
    let mut right_oar_grip = base.transform_point3(Vec3::new(-0.26, 0.66, 0.14));

    for side in [-1.0f32, 1.0f32] {
        // When rowing, sweep oars rhythmically through water & dip paddle blades;
        // when fishing, stow oars neatly back along the gunwales!
        let (sweep, dip) = if is_rowing {
            let s = row_angle.sin() * 0.56 * side;
            let d = (row_angle.cos() * 0.24 - 0.18) * side;
            (s, d)
        } else {
            (-1.26 * side, -0.05 * side)
        };
        let oar_pivot = base
            * Mat4::from_translation(Vec3::new(side * 0.68, 0.60, 0.14))
            * Mat4::from_rotation_y(sweep)
            * Mat4::from_rotation_z(dip);

        // Full oar shaft extending from inner grip (-0.42*side) out to blade (+1.10*side)
        push_entity_box_uv(
            entity_out,
            oar_pivot * Mat4::from_translation(Vec3::new(side * 0.34, 0.0, 0.0)),
            Vec3::new(1.54, 0.065, 0.065),
            cam_pos,
            [white_uv; 6],
            oar_wood,
            FULL_BRIGHT_LIGHT,
        );
        // Dark leather grip wrap on the interior handle end
        push_entity_box_uv(
            entity_out,
            oar_pivot * Mat4::from_translation(Vec3::new(-side * 0.36, 0.0, 0.0)),
            Vec3::new(0.18, 0.08, 0.08),
            cam_pos,
            [white_uv; 6],
            oak_dark,
            FULL_BRIGHT_LIGHT,
        );
        // Paddle blade out in the water
        push_entity_box_uv(
            entity_out,
            oar_pivot * Mat4::from_translation(Vec3::new(side * 1.14, -0.04, 0.0)),
            Vec3::new(0.42, 0.05, 0.24),
            cam_pos,
            [white_uv; 6],
            oak_dark,
            FULL_BRIGHT_LIGHT,
        );

        let grip_world = oar_pivot.transform_point3(Vec3::new(-side * 0.36, 0.02, 0.0));
        if side > 0.0 {
            left_oar_grip = grip_world;
        } else {
            right_oar_grip = grip_world;
        }

        // White frothy oar-blade water splash droplets while actively rowing!
        if is_rowing {
            let blade_world = oar_pivot.transform_point3(Vec3::new(side * 1.15, -0.08, 0.0));
            let splash_alpha = (0.35 + row_angle.cos().max(0.0) * 0.55).clamp(0.15, 0.85);
            for k in 0..3 {
                let jitter = Vec3::new(
                    ((time_s * 12.0 + k as f32 * 2.1 + side).sin()) * 0.24,
                    0.08 + ((time_s * 15.0 + k as f32 * 1.7).cos().abs()) * 0.22,
                    -0.15 - k as f32 * 0.16,
                );
                let sp = Vec3::new(blade_world.x, boat_pos.y + 0.06, blade_world.z) + jitter;
                let sz = 0.13 + (k as f32) * 0.04;
                push_additive_quad(
                    additive_out,
                    sp - cam_right * sz - cam_up * sz,
                    sp + cam_right * sz - cam_up * sz,
                    sp + cam_right * sz + cam_up * sz,
                    sp - cam_right * sz + cam_up * sz,
                    cam_pos,
                    white_uv,
                    pack_rgba8(0.86, 0.96, 1.0, splash_alpha * 0.72),
                );
            }
        }
    }

    // Subtle white water wake behind boat stern during rowing approach!
    if is_rowing {
        for w in 0..5 {
            let dist = 1.25 + w as f32 * 0.55 + (time_s * 3.0).fract() * 0.4;
            let spread = 0.32 + w as f32 * 0.18;
            let alpha = (0.58 - w as f32 * 0.10).max(0.08);
            for side in [-1.0f32, 1.0f32] {
                let wake_p = base.transform_point3(Vec3::new(side * spread, 0.04, -dist));
                let sz = 0.16 + w as f32 * 0.03;
                push_additive_quad(
                    additive_out,
                    wake_p - cam_right * sz - cam_up * sz,
                    wake_p + cam_right * sz - cam_up * sz,
                    wake_p + cam_right * sz + cam_up * sz,
                    wake_p - cam_right * sz + cam_up * sz,
                    cam_pos,
                    white_uv,
                    pack_rgba8(0.82, 0.95, 1.0, alpha),
                );
            }
        }
    }

    FishingBoatAnchors {
        boat_base: base,
        left_oar_grip,
        right_oar_grip,
    }
}

/// Analytical 2-bone articulated Minecraft arm (Upper Arm + Bent Forearm/Hand) connecting
/// `shoulder` to `hand_target` with elbow bent toward `elbow_hint`!
#[allow(clippy::too_many_arguments)]
fn push_two_segment_arm(
    entity_out: &mut Vec<Vertex>,
    shoulder: Vec3,
    hand_target: Vec3,
    elbow_hint: Vec3,
    sleeve_col: u32,
    skin_col: u32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let upper_len = 0.36f32;
    let lower_len = 0.36f32;
    let to_hand = hand_target - shoulder;
    let raw_dist = to_hand.length().max(0.05);
    let max_reach = (upper_len + lower_len) - 0.015;
    let dist = raw_dist.clamp(0.14, max_reach);
    let dir = to_hand / raw_dist;
    let clamped_hand = shoulder + dir * dist;

    // Law of cosines for elbow position
    let cos_a = ((upper_len * upper_len + dist * dist - lower_len * lower_len)
        / (2.0 * upper_len * dist))
        .clamp(-1.0, 1.0);
    let along = upper_len * cos_a;
    let perp_len = (upper_len * upper_len - along * along).max(0.0).sqrt();
    let hint_perp = elbow_hint - dir * elbow_hint.dot(dir);
    let bend_dir = if hint_perp.length_squared() > 1e-5 {
        hint_perp.normalize()
    } else {
        Vec3::NEG_Y
    };
    let elbow = shoulder + dir * along + bend_dir * perp_len;

    // Upper arm box (sleeve)
    let u_vec = elbow - shoulder;
    let u_len = u_vec.length().max(0.05);
    let u_rot = Quat::from_rotation_arc(Vec3::Y, u_vec / u_len);
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(shoulder + u_vec * 0.5) * Mat4::from_quat(u_rot),
        Vec3::new(0.21, u_len + 0.05, 0.21),
        cam_pos,
        [white_uv; 6],
        sleeve_col,
        FULL_BRIGHT_LIGHT,
    );

    // Forearm + hand box (skin)
    let f_vec = clamped_hand - elbow;
    let f_len = f_vec.length().max(0.05);
    let f_rot = Quat::from_rotation_arc(Vec3::Y, f_vec / f_len);
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(elbow + f_vec * 0.5) * Mat4::from_quat(f_rot),
        Vec3::new(0.19, f_len + 0.04, 0.19),
        cam_pos,
        [white_uv; 6],
        skin_col,
        FULL_BRIGHT_LIGHT,
    );
}

/// Appends our fully articulated **Seated Minecraft Angler** sitting directly on the oak boat bench
/// with bent knees/legs inside the hull, Fisherman straw hat, synchronized rowing motion during
/// `BoatIntro`, expressive cast backswing/whip, left-hand reel cranking during `ReelingMinigame`,
/// and joyful overhead trophy hoist during `CatchCelebration`!
#[allow(clippy::too_many_arguments)]
pub fn push_seated_fishing_angler(
    entity_out: &mut Vec<Vertex>,
    boat: &FishingBoatAnchors,
    engine: &studio_gameplay::FishingEngine,
    is_reeling_input_held: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) -> FishingAnglerAnchors {
    use studio_gameplay::FishingPhase;

    let base = boat.boat_base;
    let phase = engine.phase;
    let row_ang = engine.row_angle();
    let rod_bend = engine.rod_bend();

    // Classic cozy Minecraft Fisherman / Explorer colors
    let skin_col = pack_rgba8(0.92, 0.72, 0.56, 1.0);
    let hair_col = pack_rgba8(0.68, 0.31, 0.14, 1.0);
    let shirt_col = pack_rgba8(0.86, 0.62, 0.22, 1.0);
    let vest_col = pack_rgba8(0.36, 0.24, 0.14, 1.0);
    let sleeve_col = pack_rgba8(0.78, 0.52, 0.18, 1.0);
    let pants_col = pack_rgba8(0.20, 0.34, 0.52, 1.0);
    let boot_col = pack_rgba8(0.22, 0.15, 0.10, 1.0);
    let straw_col = pack_rgba8(0.90, 0.78, 0.42, 1.0);
    let straw_band = pack_rgba8(0.78, 0.20, 0.18, 1.0);
    let eye_white = pack_rgba8(0.96, 0.96, 0.98, 1.0);
    let eye_pupil = pack_rgba8(0.16, 0.42, 0.24, 1.0);

    // 1. SEATED LEGS resting directly on the wooden seat bench (y = 0.37, z = -0.18)
    let seat_center = Vec3::new(0.0, 0.42, -0.18);
    for side in [-1.0f32, 1.0f32] {
        let hip_local = seat_center + Vec3::new(side * 0.15, 0.0, 0.04);
        // Horizontal thigh extending forward along +Z, slightly splayed
        let thigh_mat = base
            * Mat4::from_translation(hip_local)
            * Mat4::from_rotation_y(side * 0.14)
            * Mat4::from_rotation_x(82.0f32.to_radians());
        push_entity_box_uv(
            entity_out,
            thigh_mat * Mat4::from_translation(Vec3::new(0.0, 0.21, 0.0)),
            Vec3::new(0.23, 0.44, 0.23),
            cam_pos,
            [white_uv; 6],
            pants_col,
            FULL_BRIGHT_LIGHT,
        );
        // Bent knee -> shin dropping down toward boat floorboard
        let knee_mat = thigh_mat
            * Mat4::from_translation(Vec3::new(0.0, 0.40, 0.0))
            * Mat4::from_rotation_x(-76.0f32.to_radians());
        push_entity_box_uv(
            entity_out,
            knee_mat * Mat4::from_translation(Vec3::new(0.0, -0.14, 0.0)),
            Vec3::new(0.21, 0.30, 0.21),
            cam_pos,
            [white_uv; 6],
            pants_col,
            FULL_BRIGHT_LIGHT,
        );
        // Boot resting on the wooden hull floor
        push_entity_box_uv(
            entity_out,
            knee_mat * Mat4::from_translation(Vec3::new(0.0, -0.30, 0.04)),
            Vec3::new(0.22, 0.14, 0.28),
            cam_pos,
            [white_uv; 6],
            boot_col,
            FULL_BRIGHT_LIGHT,
        );
    }

    // 2. EXPRESSIVE ANIMATED TORSO (leaning with rowing strokes, cast charge, whip, or fish fight!)
    let breathe = (time_s * 2.4).sin() * 0.018;
    let (torso_pitch_deg, torso_yaw_deg, head_pitch_deg) = match phase {
        FishingPhase::BoatIntro => {
            // Brief rhythmic forward-reach & back-pull matching the 2.6s rowing intro!
            let row_fade = (1.0 - ((engine.intro_timer - 2.05) / 0.55).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let lean = -row_ang.sin() * 22.0 * row_fade;
            (lean + 4.0, 0.0, -lean * 0.45 + 4.0)
        }
        FishingPhase::IdleReady if engine.cast_charging => {
            let p = engine.cast_power;
            (-14.0 * p, -18.0 * p, -6.0 * p)
        }
        FishingPhase::IdleReady => (3.0, -3.0, 5.0),
        FishingPhase::Casting => {
            let t = (engine.cast_timer / 0.55).clamp(0.0, 1.0);
            let whip = (1.0 - t).powi(2);
            (16.0 * (1.0 - whip) - 10.0 * whip, 10.0 * (1.0 - whip), 6.0)
        }
        FishingPhase::WaitingForBite => {
            let bite_jolt = if engine.bite_active { -10.0 } else { 0.0 };
            (4.0 + bite_jolt, -4.0, 10.0)
        }
        FishingPhase::ReelingMinigame => {
            let sway = (time_s * 9.0).sin() * 5.0;
            let lean_back = -12.0 - rod_bend * 8.0;
            (lean_back, -8.0 + sway, 8.0)
        }
        FishingPhase::CatchCelebration => {
            let cheer = (time_s * 6.0).sin() * 3.0;
            (-7.0, cheer, -22.0)
        }
        FishingPhase::TitleMenu => (2.0, 0.0, 4.0),
    };

    let torso_pivot = base
        * Mat4::from_translation(seat_center + Vec3::new(0.0, 0.04 + breathe, 0.0))
        * Mat4::from_rotation_y(torso_yaw_deg.to_radians())
        * Mat4::from_rotation_x(torso_pitch_deg.to_radians());

    // Main shirt torso
    push_entity_box_uv(
        entity_out,
        torso_pivot * Mat4::from_translation(Vec3::new(0.0, 0.34, 0.0)),
        Vec3::new(0.48, 0.68, 0.25),
        cam_pos,
        [white_uv; 6],
        shirt_col,
        FULL_BRIGHT_LIGHT,
    );
    // Fisherman leather vest side panels & belt
    for sx in [-0.15f32, 0.15f32] {
        push_entity_box_uv(
            entity_out,
            torso_pivot * Mat4::from_translation(Vec3::new(sx, 0.36, 0.0)),
            Vec3::new(0.20, 0.62, 0.275),
            cam_pos,
            [white_uv; 6],
            vest_col,
            FULL_BRIGHT_LIGHT,
        );
    }
    push_entity_box_uv(
        entity_out,
        torso_pivot * Mat4::from_translation(Vec3::new(0.0, 0.08, 0.0)),
        Vec3::new(0.50, 0.09, 0.28),
        cam_pos,
        [white_uv; 6],
        boot_col,
        FULL_BRIGHT_LIGHT,
    );

    // 3. HEAD + PIXEL FACE + FISHERMAN STRAW HAT!
    let head_mat = torso_pivot
        * Mat4::from_translation(Vec3::new(0.0, 0.70, 0.0))
        * Mat4::from_rotation_x(head_pitch_deg.to_radians());

    // Head cube
    push_entity_box_uv(
        entity_out,
        head_mat * Mat4::from_translation(Vec3::new(0.0, 0.24, 0.0)),
        Vec3::splat(0.48),
        cam_pos,
        [white_uv; 6],
        skin_col,
        FULL_BRIGHT_LIGHT,
    );
    // Hair back & sides
    push_entity_box_uv(
        entity_out,
        head_mat * Mat4::from_translation(Vec3::new(0.0, 0.24, -0.14)),
        Vec3::new(0.50, 0.48, 0.24),
        cam_pos,
        [white_uv; 6],
        hair_col,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        head_mat * Mat4::from_translation(Vec3::new(0.0, 0.42, 0.0)),
        Vec3::new(0.50, 0.14, 0.50),
        cam_pos,
        [white_uv; 6],
        hair_col,
        FULL_BRIGHT_LIGHT,
    );
    // Crisp Minecraft pixel eyes on +Z front face of head
    for sx in [-0.11f32, 0.11f32] {
        push_entity_box_uv(
            entity_out,
            head_mat * Mat4::from_translation(Vec3::new(sx, 0.25, 0.248)),
            Vec3::new(0.11, 0.07, 0.02),
            cam_pos,
            [white_uv; 6],
            eye_white,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_mat * Mat4::from_translation(Vec3::new(sx * 0.82, 0.25, 0.254)),
            Vec3::new(0.06, 0.07, 0.02),
            cam_pos,
            [white_uv; 6],
            eye_pupil,
            FULL_BRIGHT_LIGHT,
        );
    }
    // Cozy Fisherman Straw Hat (wide brim + red ribbon band + crown)
    push_entity_box_uv(
        entity_out,
        head_mat * Mat4::from_translation(Vec3::new(0.0, 0.49, 0.0)),
        Vec3::new(0.84, 0.065, 0.84),
        cam_pos,
        [white_uv; 6],
        straw_col,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        head_mat * Mat4::from_translation(Vec3::new(0.0, 0.55, 0.0)),
        Vec3::new(0.56, 0.08, 0.56),
        cam_pos,
        [white_uv; 6],
        straw_band,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        head_mat * Mat4::from_translation(Vec3::new(0.0, 0.65, 0.0)),
        Vec3::new(0.54, 0.16, 0.54),
        cam_pos,
        [white_uv; 6],
        straw_col,
        FULL_BRIGHT_LIGHT,
    );

    // 4. ARTICULATED 2-SEGMENT ARMS (Rowing Oar Grip / Rod Cast & Crank / Overhead Fish Hoist!)
    // Local +X = angler's LEFT side, Local -X = angler's RIGHT side!
    let left_shoulder = torso_pivot.transform_point3(Vec3::new(0.32, 0.58, 0.0));
    let right_shoulder = torso_pivot.transform_point3(Vec3::new(-0.32, 0.58, 0.0));
    let world_fwd = base.transform_vector3(Vec3::Z).normalize_or(Vec3::Z);
    let world_left = base.transform_vector3(Vec3::X).normalize_or(Vec3::X);
    let world_right = -world_left;
    let world_up = base.transform_vector3(Vec3::Y).normalize_or(Vec3::Y);

    let crank_angle = if phase == FishingPhase::ReelingMinigame {
        time_s * if is_reeling_input_held { 13.5 } else { 4.2 }
    } else {
        0.0
    };

    // Compute exact world hand targets & rod base direction for every phase
    let (left_hand, right_hand, rod_base_dir) = match phase {
        FishingPhase::BoatIntro => {
            // Smooth blend off the oars during the final 0.5s of the intro!
            let settle = ((engine.intro_timer - 2.10) / 0.50).clamp(0.0, 1.0);
            let idle_l = torso_pivot.transform_point3(Vec3::new(0.04, 0.42, 0.42));
            let idle_r = torso_pivot.transform_point3(Vec3::new(-0.24, 0.44, 0.44));
            let lh = boat.left_oar_grip.lerp(idle_l, settle);
            let rh = boat.right_oar_grip.lerp(idle_r, settle);
            let rdir = (world_fwd * 0.85 + world_up * 0.52).normalize();
            (lh, rh, rdir)
        }
        FishingPhase::IdleReady if engine.cast_charging => {
            // Right arm pulls way back over right shoulder; left arm braces near chest!
            let p = engine.cast_power;
            let rh = torso_pivot.transform_point3(Vec3::new(
                -0.34 - p * 0.08,
                0.48 + p * 0.36,
                0.38 - p * 0.62,
            ));
            let lh = torso_pivot.transform_point3(Vec3::new(
                0.08 - p * 0.10,
                0.44 + p * 0.10,
                0.44 - p * 0.14,
            ));
            let rdir = (world_fwd * (0.72 - p * 1.45) + world_up * (0.65 + p * 0.55) + world_right * 0.12)
                .normalize();
            (lh, rh, rdir)
        }
        FishingPhase::Casting => {
            // Dynamic overhand forward cast whip!
            let t = (engine.cast_timer / 0.55).clamp(0.0, 1.0);
            let whip = (1.0 - t).powi(2);
            let rh = torso_pivot.transform_point3(Vec3::new(
                -0.28,
                0.46 + whip * 0.34,
                0.56 - whip * 0.65,
            ));
            let lh = torso_pivot.transform_point3(Vec3::new(0.20, 0.38, 0.38));
            let rdir = (world_fwd * (0.94 - whip * 0.85) + world_up * (0.34 + whip * 0.80)).normalize();
            (lh, rh, rdir)
        }
        FishingPhase::WaitingForBite => {
            let bite_jerk = if engine.bite_active { 0.14 } else { 0.0 };
            let rh = torso_pivot.transform_point3(Vec3::new(-0.24, 0.44 + bite_jerk, 0.48));
            let lh = torso_pivot.transform_point3(Vec3::new(-0.08, 0.44 + bite_jerk * 0.5, 0.52));
            let rdir = (world_fwd * 0.88 + world_up * (0.48 + bite_jerk)).normalize();
            (lh, rh, rdir)
        }
        FishingPhase::ReelingMinigame => {
            // Right hand hoists & braces rod with live struggle tremor;
            // Left hand actively cranks the spinning reel in a continuous circle!
            let jitter = (time_s * 20.0).sin() * 0.025;
            let rh = torso_pivot.transform_point3(Vec3::new(-0.22 + jitter, 0.50 + rod_bend * 0.10, 0.46));
            let rdir = (world_fwd * 0.80 + world_up * (0.62 - rod_bend * 0.12) + world_right * jitter)
                .normalize();
            let reel_hub = rh + rdir * 0.24 + world_left * 0.09;
            let crank_offset =
                (world_fwd * crank_angle.cos() + world_up * crank_angle.sin()) * 0.095;
            let lh = reel_hub + crank_offset;
            (lh, rh, rdir)
        }
        FishingPhase::CatchCelebration => {
            // BOTH hands raised joyfully high overhead in a crisp trophy-hoist V-pose cradling the 3D fish!
            let cheer_bob = (time_s * 6.5).sin() * 0.04;
            let lh = torso_pivot.transform_point3(Vec3::new(0.32, 1.18 + cheer_bob, 0.24));
            let rh = torso_pivot.transform_point3(Vec3::new(-0.32, 1.18 + cheer_bob, 0.24));
            let rdir = (world_fwd * 0.8 + world_up * 0.6).normalize();
            (lh, rh, rdir)
        }
        FishingPhase::TitleMenu | FishingPhase::IdleReady => {
            let rh = torso_pivot.transform_point3(Vec3::new(-0.24, 0.44, 0.46));
            let lh = torso_pivot.transform_point3(Vec3::new(-0.04, 0.42, 0.50));
            let rdir = (world_fwd * 0.84 + world_up * 0.54).normalize();
            (lh, rh, rdir)
        }
    };

    let (left_elbow_hint, right_elbow_hint) = if phase == FishingPhase::CatchCelebration {
        (
            world_left * 0.85 + world_fwd * 0.45 + world_up * 0.20,
            world_right * 0.85 + world_fwd * 0.45 + world_up * 0.20,
        )
    } else {
        (
            world_left * 0.75 - world_up * 0.55 - world_fwd * 0.25,
            world_right * 0.75 - world_up * 0.55 - world_fwd * 0.25,
        )
    };

    push_two_segment_arm(
        entity_out,
        left_shoulder,
        left_hand,
        left_elbow_hint,
        sleeve_col,
        skin_col,
        white_uv,
        cam_pos,
    );
    push_two_segment_arm(
        entity_out,
        right_shoulder,
        right_hand,
        right_elbow_hint,
        sleeve_col,
        skin_col,
        white_uv,
        cam_pos,
    );

    FishingAnglerAnchors {
        right_hand,
        left_hand,
        rod_butt: right_hand - rod_base_dir * 0.14,
        rod_base_dir,
        reel_crank_angle: crank_angle,
    }
}

/// Appends the detailed **3-segment flexible curved Minecraft fishing rod**, brass spinning reel
/// with rotating crank arm, taut catenary line, red-and-white voxel bobber, and animated ripples!
#[allow(clippy::too_many_arguments)]
pub fn push_fishing_rod_and_line(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    angler: &FishingAnglerAnchors,
    rod_bend: f32,
    bobber_pos: Option<Vec3>,
    in_water: bool,
    biting: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let butt = angler.rod_butt;
    let base_dir = angler.rod_base_dir.normalize_or(Vec3::Z);
    let rod_total_len = 1.92f32;
    let bend = rod_bend.clamp(0.0, 1.0);

    // Quadratic Bézier control points for realistic flexible 3-segment rod curvature!
    let p0 = butt;
    let p1 = butt + base_dir * (rod_total_len * 0.56);
    let bend_pull = if let Some(bob) = bobber_pos {
        let to_bob = (bob - p1).normalize_or(Vec3::NEG_Y);
        (to_bob * 0.65 + Vec3::NEG_Y * 0.55).normalize_or(Vec3::NEG_Y)
    } else {
        Vec3::NEG_Y
    };
    let p2 = butt + base_dir * rod_total_len + bend_pull * (bend * 0.78);

    let eval_rod = |u: f32| -> Vec3 {
        let inv = 1.0 - u;
        p0 * (inv * inv) + p1 * (2.0 * inv * u) + p2 * (u * u)
    };

    // Cork grip wrap & dark butt cap right in the angler's hand
    let grip_end = eval_rod(0.18);
    let grip_vec = grip_end - p0;
    let grip_rot = Quat::from_rotation_arc(Vec3::Y, grip_vec.normalize_or(Vec3::Y));
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(p0 + grip_vec * 0.5) * Mat4::from_quat(grip_rot),
        Vec3::new(0.085, grip_vec.length().max(0.24), 0.085),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.76, 0.58, 0.36, 1.0),
        FULL_BRIGHT_LIGHT,
    );

    // Detailed Brass & Iron Spinning Reel + rotating crank arm!
    let reel_center = eval_rod(0.20) - Vec3::Y * 0.08;
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(reel_center) * Mat4::from_quat(grip_rot),
        Vec3::new(0.14, 0.16, 0.16),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.90, 0.74, 0.26, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    let reel_side = base_dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let crank_arm_dir =
        (base_dir * angler.reel_crank_angle.cos() + Vec3::Y * angler.reel_crank_angle.sin())
            .normalize_or(Vec3::Y);
    let crank_hub = reel_center - reel_side * 0.085;
    let crank_knob = crank_hub + crank_arm_dir * 0.12;
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(crank_hub + crank_arm_dir * 0.06)
            * Mat4::from_quat(Quat::from_rotation_arc(Vec3::Y, crank_arm_dir)),
        Vec3::new(0.036, 0.12, 0.036),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.84, 0.88, 0.92, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(crank_knob - reel_side * 0.035),
        Vec3::splat(0.062),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.32, 0.20, 0.12, 1.0),
        FULL_BRIGHT_LIGHT,
    );

    // 3 tapered flexible rod segments + tiny iron line-guide eyelets
    let seg_specs: [(f32, f32, f32, u32); 3] = [
        (0.16, 0.46, 0.062, pack_rgba8(0.50, 0.32, 0.16, 1.0)),
        (0.46, 0.76, 0.048, pack_rgba8(0.62, 0.42, 0.20, 1.0)),
        (0.76, 1.00, 0.034, pack_rgba8(0.76, 0.56, 0.28, 1.0)),
    ];
    for (u0, u1, thickness, col) in seg_specs {
        let a = eval_rod(u0);
        let b = eval_rod(u1);
        let seg_v = b - a;
        let seg_l = seg_v.length().max(0.05);
        let seg_rot = Quat::from_rotation_arc(Vec3::Y, seg_v / seg_l);
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(a + seg_v * 0.5) * Mat4::from_quat(seg_rot),
            Vec3::new(thickness, seg_l + 0.02, thickness),
            cam_pos,
            [white_uv; 6],
            col,
            FULL_BRIGHT_LIGHT,
        );
        // Iron line-guide eyelet under each joint
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(b - Vec3::Y * 0.045),
            Vec3::splat(0.042),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.26, 0.28, 0.32, 1.0),
            FULL_BRIGHT_LIGHT,
        );
    }

    let rod_tip = p2;

    if let Some(bobber) = bobber_pos {
        // Curved fishing line (12 smooth 3D filament segments so it renders crisp under BOTH
        // vanilla AND Iris/Complementary shader packs where gbuffers_line may be skipped!)
        let segs = 12usize;
        let line_col = 0xEEFF_FFFFu32;
        let filament_col = pack_rgba8(0.92, 0.96, 1.0, 1.0);
        let sag = if biting { 0.08 } else { 0.42 };
        let mut prev = rod_tip;
        for i in 1..=segs {
            let u = i as f32 / segs as f32;
            let mut p = rod_tip.lerp(bobber, u);
            p.y -= (u * (1.0 - u)) * 4.0 * sag;
            push_line(debug_lines, prev, p, cam_pos, line_col, 2.0);
            let seg_v = p - prev;
            let seg_l = seg_v.length();
            if seg_l > 1e-4 {
                let seg_rot = Quat::from_rotation_arc(Vec3::Y, seg_v / seg_l);
                push_entity_box_uv(
                    entity_out,
                    Mat4::from_translation(prev + seg_v * 0.5) * Mat4::from_quat(seg_rot),
                    Vec3::new(0.022, seg_l + 0.015, 0.022),
                    cam_pos,
                    [white_uv; 6],
                    filament_col,
                    FULL_BRIGHT_LIGHT,
                );
            }
            prev = p;
        }

        // Red-and-white 3D voxel bobber
        let bob_jitter = if biting {
            Vec3::new(
                (time_s * 28.0).sin() * 0.08,
                -0.14 + (time_s * 34.0).cos() * 0.06,
                (time_s * 24.0).cos() * 0.08,
            )
        } else if in_water {
            Vec3::new(0.0, (time_s * 3.8).sin() * 0.04, 0.0)
        } else {
            Vec3::ZERO
        };
        let bpos = bobber + bob_jitter;
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(bpos + Vec3::new(0.0, 0.08, 0.0)),
            Vec3::new(0.18, 0.16, 0.18),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.95, 0.20, 0.18, 1.0),
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(bpos + Vec3::new(0.0, -0.06, 0.0)),
            Vec3::new(0.16, 0.14, 0.16),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.96, 0.97, 0.98, 1.0),
            FULL_BRIGHT_LIGHT,
        );

        // Expanding water ripple rings + bite splash spray
        if in_water {
            let pulse = (time_s * if biting { 3.2 } else { 1.1 }).fract();
            let r = 0.28 + pulse * if biting { 1.35 } else { 0.85 };
            let alpha = ((1.0 - pulse) * 210.0) as u32;
            let ring_col = (alpha << 24) | 0x00C8_F4FF;
            let r_segs = 14usize;
            for i in 0..r_segs {
                let a0 = (i as f32 / r_segs as f32) * std::f32::consts::TAU;
                let a1 = ((i + 1) as f32 / r_segs as f32) * std::f32::consts::TAU;
                let q0 = Vec3::new(bpos.x + a0.cos() * r, bobber.y + 0.03, bpos.z + a0.sin() * r);
                let q1 = Vec3::new(bpos.x + a1.cos() * r, bobber.y + 0.03, bpos.z + a1.sin() * r);
                push_line(debug_lines, q0, q1, cam_pos, ring_col, 2.0);
            }
            if biting {
                for k in 0..3 {
                    let ang = time_s * 11.0 + k as f32 * 2.1;
                    let off = Vec3::new(ang.cos() * 0.28, 0.16 + (ang * 1.4).sin().abs() * 0.24, ang.sin() * 0.28);
                    let s = 0.22 + (time_s * 16.0 + k as f32).sin().abs() * 0.12;
                    let sp = bpos + off;
                    push_additive_quad(
                        additive_out,
                        sp - cam_right * s - cam_up * s,
                        sp + cam_right * s - cam_up * s,
                        sp + cam_right * s + cam_up * s,
                        sp - cam_right * s + cam_up * s,
                        cam_pos,
                        white_uv,
                        pack_rgba8(0.80, 0.96, 1.0, 0.65),
                    );
                }
            }
        }
    } else {
        // Uncast dangling line + bobber swinging gently from the flexible rod tip!
        let sway = (time_s * 2.6).sin() * 0.10;
        let dangle = rod_tip + Vec3::new(sway, -0.58, 0.04);
        push_line(debug_lines, rod_tip, dangle, cam_pos, 0xCCFF_FFFF, 1.6);
        let d_vec = dangle - rod_tip;
        let d_len = d_vec.length();
        if d_len > 1e-4 {
            push_entity_box_uv(
                entity_out,
                Mat4::from_translation(rod_tip + d_vec * 0.5)
                    * Mat4::from_quat(Quat::from_rotation_arc(Vec3::Y, d_vec / d_len)),
                Vec3::new(0.018, d_len, 0.018),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.92, 0.96, 1.0, 1.0),
                FULL_BRIGHT_LIGHT,
            );
        }
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(dangle + Vec3::new(0.0, 0.05, 0.0)),
            Vec3::splat(0.11),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.95, 0.20, 0.18, 1.0),
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(dangle + Vec3::new(0.0, -0.05, 0.0)),
            Vec3::splat(0.10),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.96, 0.97, 0.98, 1.0),
            FULL_BRIGHT_LIGHT,
        );
    }
}

/// Appends a colorful multi-cube 3D voxel fish held proudly during Catch Celebration!
#[allow(clippy::too_many_arguments)]
pub fn push_voxel_fish(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    species: studio_gameplay::FishSpecies,
    pos: Vec3,
    yaw_deg: f32,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let hint = species.geometry_hint();
    let len = hint.body_size.z.max(hint.body_size.x).clamp(0.46, 1.08);
    let h = hint.body_size.y.clamp(0.22, 0.52);
    let w = hint.body_size.x.min(hint.body_size.z).clamp(0.15, 0.34);

    let wiggle = (time_s * 9.5).sin() * 0.14;
    let base = Mat4::from_translation(pos)
        * Mat4::from_rotation_y(yaw_deg.to_radians() + (time_s * 1.4).sin() * 0.25)
        * Mat4::from_rotation_z(wiggle * 0.4);

    let primary = pack_rgba8(hint.primary_rgb[0], hint.primary_rgb[1], hint.primary_rgb[2], 1.0);
    let accent = pack_rgba8(hint.accent_rgb[0], hint.accent_rgb[1], hint.accent_rgb[2], 1.0);
    let belly = pack_rgba8(
        (hint.primary_rgb[0] * 0.6 + 0.4).min(1.0),
        (hint.primary_rgb[1] * 0.6 + 0.4).min(1.0),
        (hint.primary_rgb[2] * 0.6 + 0.4).min(1.0),
        1.0,
    );
    let eye_col = pack_rgba8(0.08, 0.08, 0.12, 1.0);

    // Main body
    push_entity_box_uv(
        entity_out,
        base,
        Vec3::new(len * 0.64, h, w),
        cam_pos,
        [white_uv; 6],
        primary,
        FULL_BRIGHT_LIGHT,
    );
    // Head / nose
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(len * 0.36, -h * 0.04, 0.0)),
        Vec3::new(len * 0.22, h * 0.78, w * 0.88),
        cam_pos,
        [white_uv; 6],
        primary,
        FULL_BRIGHT_LIGHT,
    );
    // Belly stripe
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, -h * 0.36, 0.0)),
        Vec3::new(len * 0.56, h * 0.26, w * 0.92),
        cam_pos,
        [white_uv; 6],
        belly,
        FULL_BRIGHT_LIGHT,
    );
    // Dorsal fin
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(-len * 0.04, h * 0.62, 0.0)),
        Vec3::new(len * 0.42, h * 0.34, w * 0.22),
        cam_pos,
        [white_uv; 6],
        accent,
        FULL_BRIGHT_LIGHT,
    );
    // Wagging tail fin
    let tail_mat = base
        * Mat4::from_translation(Vec3::new(-len * 0.44, 0.0, 0.0))
        * Mat4::from_rotation_y(wiggle * 2.2);
    push_entity_box_uv(
        entity_out,
        tail_mat * Mat4::from_translation(Vec3::new(-len * 0.14, 0.0, 0.0)),
        Vec3::new(len * 0.28, h * 0.92, w * 0.20),
        cam_pos,
        [white_uv; 6],
        accent,
        FULL_BRIGHT_LIGHT,
    );
    // Side pectoral fins & pixel eyes
    for sz in [-1.0f32, 1.0f32] {
        push_entity_box_uv(
            entity_out,
            base * Mat4::from_translation(Vec3::new(len * 0.06, -h * 0.12, sz * (w * 0.58)))
                * Mat4::from_rotation_y(sz * 0.45),
            Vec3::new(len * 0.22, h * 0.24, 0.05),
            cam_pos,
            [white_uv; 6],
            accent,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            base * Mat4::from_translation(Vec3::new(len * 0.36, h * 0.12, sz * (w * 0.46))),
            Vec3::splat(0.07),
            cam_pos,
            [white_uv; 6],
            eye_col,
            FULL_BRIGHT_LIGHT,
        );
    }

    // Golden crown on Legendary species (e.g. Diamond Leviathan!)
    if hint.has_crown {
        push_entity_box_uv(
            entity_out,
            base * Mat4::from_translation(Vec3::new(len * 0.24, h * 0.62, 0.0)),
            Vec3::new(0.24, 0.16, w * 0.85),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(1.0, 0.86, 0.20, 1.0),
            FULL_BRIGHT_LIGHT,
        );
    }

    // Golden celebration sparkles orbiting the caught fish!
    for k in 0..6 {
        let ang = time_s * 2.8 + k as f32 * (std::f32::consts::TAU / 6.0);
        let r = len * 0.65 + (time_s * 4.0 + k as f32).sin() * 0.12;
        let sp = pos + Vec3::new(ang.cos() * r, (ang * 1.7).sin() * 0.35, ang.sin() * r);
        let sz = 0.14 + (time_s * 6.0 + k as f32).sin().abs() * 0.08;
        push_additive_quad(
            additive_out,
            sp - cam_right * sz - cam_up * sz,
            sp + cam_right * sz - cam_up * sz,
            sp + cam_right * sz + cam_up * sz,
            sp - cam_right * sz + cam_up * sz,
            cam_pos,
            white_uv,
            pack_rgba8(1.0, 0.90, 0.38, 0.72),
        );
    }
}

/// Appends a tumbling rigid-body [`studio_gameplay::PhysicsBlock`] into Horizon's entity buffer.
pub fn push_physics_block(
    entity_out: &mut Vec<Vertex>,
    block: &studio_gameplay::PhysicsBlock,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let mat = block.world_matrix();
    let sz = block.size();
    let c = block.color_rgb;
    push_entity_box_uv(
        entity_out,
        mat,
        sz,
        cam_pos,
        [white_uv; 6],
        pack_rgba8(c[0], c[1], c[2], 1.0),
        FULL_BRIGHT_LIGHT,
    );
    // Crisp dark wooden/stone edge trim frame so tumbling blocks read vividly in motion
    let trim = pack_rgba8(c[0] * 0.65, c[1] * 0.65, c[2] * 0.65, 1.0);
    push_entity_box_uv(
        entity_out,
        mat,
        Vec3::new(sz.x * 1.03, sz.y * 0.16, sz.z * 1.03),
        cam_pos,
        [white_uv; 6],
        trim,
        FULL_BRIGHT_LIGHT,
    );
}

/// Appends an articulated 6-limb Minecraft [`studio_gameplay::RagdollBody`] into Horizon's entity buffer.
pub fn push_ragdoll_body(
    entity_out: &mut Vec<Vertex>,
    ragdoll: &studio_gameplay::RagdollBody,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    use studio_gameplay::RagdollLimbKind;
    for limb in ragdoll.limbs() {
        let c = limb.color_rgb;
        push_entity_box_uv(
            entity_out,
            limb.world,
            limb.size,
            cam_pos,
            [white_uv; 6],
            pack_rgba8(c[0], c[1], c[2], 1.0),
            FULL_BRIGHT_LIGHT,
        );
        if limb.kind == RagdollLimbKind::Head {
            // Hair cap + crisp Minecraft eyes so the ragdoll clearly reads as a character!
            let hair = pack_rgba8(0.24, 0.15, 0.09, 1.0);
            push_entity_box_uv(
                entity_out,
                limb.world * Mat4::from_translation(Vec3::new(0.0, limb.size.y * 0.36, 0.0)),
                Vec3::new(limb.size.x * 1.04, limb.size.y * 0.32, limb.size.z * 1.04),
                cam_pos,
                [white_uv; 6],
                hair,
                FULL_BRIGHT_LIGHT,
            );
            let eye = pack_rgba8(0.14, 0.16, 0.36, 1.0);
            for sx in [-0.12f32, 0.12f32] {
                push_entity_box_uv(
                    entity_out,
                    limb.world * Mat4::from_translation(Vec3::new(sx, 0.02, limb.size.z * 0.51)),
                    Vec3::new(0.10, 0.08, 0.03),
                    cam_pos,
                    [white_uv; 6],
                    eye,
                    FULL_BRIGHT_LIGHT,
                );
            }
        }
    }
}

/// Appends an Emerald Spawn Point pad & facing arrow gizmo in Editor Mode.
pub fn push_spawn_point_gizmo(
    lines: &mut Vec<[f32; 8]>,
    entity_out: &mut Vec<Vertex>,
    pos: Vec3,
    yaw_deg: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let pad_pos = pos + Vec3::new(0.0, 0.06, 0.0);
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(pad_pos),
        Vec3::new(0.92, 0.10, 0.92),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.24, 0.88, 0.44, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    let yr = yaw_deg.to_radians();
    let fwd = Vec3::new(-yr.sin(), 0.0, yr.cos()).normalize_or(Vec3::Z);
    let arrow_start = pos + Vec3::new(0.0, 0.35, 0.0);
    let arrow_tip = arrow_start + fwd * 1.35;
    push_line(lines, arrow_start, arrow_tip, cam_pos, 0xFF44_FF88, 2.5);
    push_wire_box(
        lines,
        pos + Vec3::new(0.0, 0.9, 0.0),
        Vec3::new(0.45, 0.9, 0.45),
        cam_pos,
        0xFF44_FF88,
        1.6,
    );
}

/// Appends a glowing V8 Scene Portal volume (wire box in Editor + shimmering translucent energy curtain).
#[allow(clippy::too_many_arguments)]
pub fn push_portal_gizmo(
    lines: &mut Vec<[f32; 8]>,
    additive_out: &mut Vec<Vertex>,
    portal: &studio_world::Portal,
    show_wire: bool,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    time_s: f32,
) {
    let center = Vec3::from_array(portal.center);
    let size = Vec3::from_array(portal.size).max(Vec3::splat(0.5));
    if show_wire {
        push_wire_box(lines, center, size * 0.5, cam_pos, 0xFF44_EEFF, 2.0);
    }
    let pulse = 0.30 + 0.14 * (time_s * 3.4).sin();
    let col = pack_rgba8(0.26, 0.82, 1.0, pulse);
    push_entity_box_uv(
        additive_out,
        Mat4::from_translation(center),
        Vec3::new(size.x * 0.88, size.y * 0.92, 0.14),
        cam_pos,
        [white_uv; 6],
        col,
        FULL_BRIGHT_LIGHT,
    );
}

/// Appends an RPG Spawner gizmo cage & spawn radius ring in Editor Mode.
pub fn push_spawner_gizmo(
    lines: &mut Vec<[f32; 8]>,
    entity_out: &mut Vec<Vertex>,
    spawner: &studio_gameplay::SpawnerDef,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let center = Vec3::from_array(spawner.pos) + Vec3::new(0.0, 0.5, 0.0);
    push_entity_box_uv(
        entity_out,
        Mat4::from_translation(center),
        Vec3::splat(0.56),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.95, 0.52, 0.16, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    push_wire_box(lines, center, Vec3::splat(0.42), cam_pos, 0xFFFF_9933, 2.0);
    let r = spawner.radius.max(0.5);
    let segs = 16usize;
    let ring_y = spawner.pos[1] + 0.12;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let p0 = Vec3::new(spawner.pos[0] + a0.cos() * r, ring_y, spawner.pos[2] + a0.sin() * r);
        let p1 = Vec3::new(spawner.pos[0] + a1.cos() * r, ring_y, spawner.pos[2] + a1.sin() * r);
        push_line(lines, p0, p1, cam_pos, 0xCCFF_AA33, 1.5);
    }
}

/// Appends wireframe camera frustums for every Named Camera authored inside [`studio_timeline::SequencerDoc`].
pub fn push_named_camera_gizmos(
    lines: &mut Vec<[f32; 8]>,
    sequencer: &studio_timeline::SequencerDoc,
    t: f64,
    cam_pos: Vec3,
) {
    for cam in &sequencer.cameras {
        if cam.track.has_keys() {
            let pose = cam.track.sample(t);
            push_camera_frustum(lines, pose, cam_pos);
        }
    }
}

/// Appends a stylized 3D voxel enemy avatar and crisp billboard HP bar for a live RPG FSM agent!
#[allow(clippy::too_many_arguments)]
pub fn push_rpg_agent_and_health_bar(
    entity_out: &mut Vec<Vertex>,
    pos: Vec3,
    yaw_rad: f32,
    hp_frac: f32,
    hostile: bool,
    moving: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    // 1. Stylized voxel Minecraft mob body (Zombie Grunt green-teal / Friendly Elder emerald robe)
    let stride = if moving { (time_s * 9.0).sin() * 0.52 } else { 0.0 };
    let base = Mat4::from_translation(pos) * Mat4::from_rotation_y(yaw_rad);
    let (skin, shirt, pants) = if hostile {
        (
            pack_rgba8(0.32, 0.62, 0.34, 1.0),
            pack_rgba8(0.16, 0.48, 0.56, 1.0),
            pack_rgba8(0.24, 0.22, 0.44, 1.0),
        )
    } else {
        (
            pack_rgba8(0.84, 0.68, 0.54, 1.0),
            pack_rgba8(0.18, 0.56, 0.34, 1.0),
            pack_rgba8(0.26, 0.20, 0.16, 1.0),
        )
    };
    // Legs
    for (sx, swing) in [(-0.12f32, stride), (0.12f32, -stride)] {
        let m = base
            * Mat4::from_translation(Vec3::new(sx, 0.72, 0.0))
            * Mat4::from_rotation_x(swing)
            * Mat4::from_translation(Vec3::new(0.0, -0.36, 0.0));
        push_entity_box_uv(entity_out, m, Vec3::new(0.22, 0.72, 0.22), cam_pos, [white_uv; 6], pants, FULL_BRIGHT_LIGHT);
    }
    // Torso
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 1.08, 0.0)),
        Vec3::new(0.48, 0.70, 0.25),
        cam_pos,
        [white_uv; 6],
        shirt,
        FULL_BRIGHT_LIGHT,
    );
    // Arms (Zombie reaches arms forward menacingly!)
    let arm_pitch = if hostile { -1.35 } else { 0.0 };
    for (sx, swing) in [(-0.35f32, -stride * 0.6), (0.35f32, stride * 0.6)] {
        let m = base
            * Mat4::from_translation(Vec3::new(sx, 1.38, 0.0))
            * Mat4::from_rotation_x(arm_pitch + swing)
            * Mat4::from_translation(Vec3::new(0.0, -0.32, 0.0));
        push_entity_box_uv(entity_out, m, Vec3::new(0.20, 0.66, 0.20), cam_pos, [white_uv; 6], skin, FULL_BRIGHT_LIGHT);
    }
    // Head + glowing eyes
    let head_m = base * Mat4::from_translation(Vec3::new(0.0, 1.68, 0.0));
    push_entity_box_uv(entity_out, head_m, Vec3::splat(0.48), cam_pos, [white_uv; 6], skin, FULL_BRIGHT_LIGHT);
    let eye_col = if hostile {
        pack_rgba8(0.96, 0.22, 0.18, 1.0)
    } else {
        pack_rgba8(0.14, 0.68, 0.34, 1.0)
    };
    for sx in [-0.11f32, 0.11f32] {
        push_entity_box_uv(
            entity_out,
            head_m * Mat4::from_translation(Vec3::new(sx, 0.04, 0.25)),
            Vec3::new(0.09, 0.07, 0.03),
            cam_pos,
            [white_uv; 6],
            eye_col,
            FULL_BRIGHT_LIGHT,
        );
    }

    // 2. Crisp Minecraft-style billboard Health Bar floating above the agent!
    push_agent_health_bar(
        entity_out,
        pos + Vec3::new(0.0, 2.28, 0.0),
        hp_frac,
        hostile,
        white_uv,
        cam_pos,
        cam_right,
        cam_up,
    );
}

/// Appends a crisp 3D billboard health bar quad floating at `world_pos`.
#[allow(clippy::too_many_arguments)]
pub fn push_agent_health_bar(
    entity_out: &mut Vec<Vertex>,
    world_pos: Vec3,
    hp_frac: f32,
    hostile: bool,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let frac = hp_frac.clamp(0.0, 1.0);
    let half_w = 0.56f32;
    let half_h = 0.085f32;
    let fwd = cam_right.cross(cam_up).normalize_or(Vec3::Z);
    let basis = Mat4::from_cols(
        cam_right.extend(0.0),
        cam_up.extend(0.0),
        fwd.extend(0.0),
        world_pos.extend(1.0),
    );
    // Dark outline backing
    push_entity_box_uv(
        entity_out,
        basis,
        Vec3::new(half_w * 2.0 + 0.06, half_h * 2.0 + 0.05, 0.02),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.08, 0.07, 0.08, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    // Colored HP fill aligned to left edge
    if frac > 0.01 {
        let fill_w = (half_w * 2.0) * frac;
        let x_off = -half_w + fill_w * 0.5;
        let fill_col = if hostile {
            if frac > 0.5 {
                pack_rgba8(0.92, 0.24, 0.22, 1.0)
            } else {
                pack_rgba8(0.98, 0.64, 0.16, 1.0)
            }
        } else {
            pack_rgba8(0.28, 0.86, 0.44, 1.0)
        };
        push_entity_box_uv(
            entity_out,
            basis * Mat4::from_translation(Vec3::new(x_off, 0.0, 0.018)),
            Vec3::new(fill_w, half_h * 1.55, 0.018),
            cam_pos,
            [white_uv; 6],
            fill_col,
            FULL_BRIGHT_LIGHT,
        );
    }
}
