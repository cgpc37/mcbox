//! Pure 3D overlay geometry & skinned-actor vertex builders for `studio-engine`.
//!
//! Stateless helper functions that accept `glam` transforms, `studio-cinematics` lights/emitters,
//! `studio-timeline` evaluated bones/mesh parts, and `studio-rigging` skins / `.bbmodel` posed
//! cubes, writing directly into Horizon's [`Vertex`] entity buffers or `[f32; 8]` debug line
//! buffers with zero dependency on editor UI or gameplay state.

#![allow(dead_code)]

use glam::{IVec3, Mat3, Mat4, Quat, Vec3};
use horizon_client_render::mesher::Vertex;
use studio_cinematics::{ActorVisualFx, LightKind, ParticleEmitter, ParticleKind, SceneLight};
use studio_rigging::{
    PosedCube,
    skin::{SkinAtlas, SkinPart},
};
use studio_timeline::{ActorEquipment, BoneId, CameraPose, EvaluatedBone, EvaluatedMeshPart, Sequence};
use studio_world::Schematic;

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

    let mut idx = 0usize;
    while idx < parts.len() {
        // Pair bendable Upper+Lower limb segments into one seamless curved mesh (zero block gap!)
        if let Some((full_skin, lower_idx)) = find_bent_limb_pair(parts, idx) {
            let upper = &parts[idx];
            let lower = &parts[lower_idx];
            let (u_mat, u_size) = apply_actor_fx_xform(upper, anchor, scale, jitter, time_s, idx);
            let (l_mat, l_size) =
                apply_actor_fx_xform(lower, anchor, scale, jitter, time_s, lower_idx);

            let px_uvs = full_skin.face_uvs();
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
                upper.fallback_color
            };
            let boost = 1.0 + emissive * 0.35;
            let color = pack_rgba8(
                (base_rgb[0] * tint[0] * boost).min(1.0),
                (base_rgb[1] * tint[1] * boost).min(1.0),
                (base_rgb[2] * tint[2] * boost).min(1.0),
                opacity,
            );
            push_smooth_bent_limb_uv(
                out,
                u_mat,
                u_size,
                l_mat,
                l_size,
                cam_pos,
                face_uvs,
                color,
                FULL_BRIGHT_LIGHT,
            );
            if emissive > 0.35 && !upper.is_overlay {
                let em_col = pack_rgba8(tint[0], tint[1], tint[2], (emissive * 0.45).min(0.9));
                push_smooth_bent_limb_uv(
                    glowing_out,
                    u_mat,
                    u_size * 1.03,
                    l_mat,
                    l_size * 1.03,
                    cam_pos,
                    [white_uv; 6],
                    em_col,
                    FULL_BRIGHT_LIGHT,
                );
            }
            if selected_bone == Some(upper.bone) && !upper.is_overlay {
                push_smooth_bent_limb_uv(
                    glowing_out,
                    u_mat,
                    u_size,
                    l_mat,
                    l_size,
                    cam_pos,
                    [white_uv; 6],
                    gold_rgba,
                    FULL_BRIGHT_LIGHT,
                );
            }
            idx = lower_idx + 1;
            continue;
        }

        let part = &parts[idx];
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
        let (mat, size) = apply_actor_fx_xform(part, anchor, scale, jitter, time_s, idx);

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
        idx += 1;
    }
}

/// Returns `true` when a Blockbench `.bbmodel` cube name marks a self-illuminated emissive element.
#[inline]
fn is_bbmodel_cube_emissive(cube_name: &str) -> bool {
    let lower = cube_name.to_ascii_lowercase();
    lower.contains("headlight")
        || lower.contains("taillight")
        || lower.contains("emissive")
        || lower.contains("eye")
        || lower.contains("shard")
        || lower.contains("flame")
        || lower.contains("dial")
        || lower.contains("lens")
        || lower.contains("shade")
}

#[allow(clippy::too_many_arguments)]
fn push_bbmodel_shaded_single_cube(
    out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    cube: &PosedCube,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    light: u32,
    mul: f32,
) {
    let is_emissive = is_bbmodel_cube_emissive(&cube.cube_name);
    let k = if is_emissive { 1.0 } else { mul };
    let face_rgbas = if let Some(fc) = cube.face_colors {
        fc.map(|c| {
            pack_rgba8(
                (c[0] * k).min(1.0),
                (c[1] * k).min(1.0),
                (c[2] * k).min(1.0),
                1.0,
            )
        })
    } else {
        let base_c = cube.color;
        let rgba = pack_rgba8(
            (base_c[0] * k).min(1.0),
            (base_c[1] * k).min(1.0),
            (base_c[2] * k).min(1.0),
            1.0,
        );
        [rgba; 6]
    };
    push_entity_box_face_colors(
        out,
        cube.world_matrix,
        cube.size,
        cam_pos,
        [white_uv; 6],
        face_rgbas,
        if is_emissive { FULL_BRIGHT_LIGHT } else { light },
    );
    if is_emissive {
        let base_c = cube.color;
        let glow_col = pack_rgba8(base_c[0], base_c[1], base_c[2], 0.58);
        push_entity_box_uv(
            additive_out,
            cube.world_matrix,
            cube.size * 1.18,
            cam_pos,
            [white_uv; 6],
            glow_col,
            FULL_BRIGHT_LIGHT,
        );
    }
}

/// Builds Horizon entity quad vertices for posed Blockbench `.bbmodel` cubes with authentic
/// per-face PNG-sampled colors (from `face_colors`), ambient lighting attenuation (`shade_mul`),
/// and emissive glow on lights/eyes!
#[allow(clippy::too_many_arguments)]
pub fn push_bbmodel_shaded_cubes(
    out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    cubes: &[PosedCube],
    white_uv: [f32; 4],
    cam_pos: Vec3,
    light_override: Option<u32>,
    shade_mul: f32,
) {
    let light = light_override.unwrap_or(FULL_BRIGHT_LIGHT);
    let mul = shade_mul.clamp(0.18, 1.25);
    for cube in cubes {
        push_bbmodel_shaded_single_cube(out, additive_out, cube, white_uv, cam_pos, light, mul);
    }
}

/// Builds per-pixel GPU-textured Horizon entity quad vertices for posed Blockbench `.bbmodel`
/// cubes whose embedded PNG atlas was registered in Horizon's live dynamic entity atlas.
///
/// When both `atlas_uv` and `cube.face_uvs` are present, maps each canonical face's normalized UV
/// linearly into `atlas_uv` (inset-clamped by `0.0002` inside sprite bounds to prevent atlas
/// bleed), applies sculpted per-face directional vertex shading (`top 1.0`, `N/S 0.92`,
/// `E/W 0.86`, `bottom 0.72`; full-bright `1.0` + additive aura on emissives), and emits textured
/// quads. Otherwise falls back identically to [`push_bbmodel_shaded_cubes`].
#[allow(clippy::too_many_arguments)]
pub fn push_bbmodel_textured_cubes(
    out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    cubes: &[PosedCube],
    atlas_uv: Option<[f32; 4]>,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    light_override: Option<u32>,
    shade_mul: f32,
) {
    // Canonical order: [+Z south, -Z north, +X east, -X west, +Y up, -Y down]
    const FACE_SHADE: [f32; 6] = [0.92, 0.92, 0.86, 0.86, 1.00, 0.72];

    let light = light_override.unwrap_or(FULL_BRIGHT_LIGHT);
    let mul = shade_mul.clamp(0.18, 1.25);
    for cube in cubes {
        if let (Some([su0, sv0, su1, sv1]), Some(fuvs)) = (atlas_uv, cube.face_uvs) {
            let du = su1 - su0;
            let dv = sv1 - sv0;
            let min_u = su0.min(su1);
            let max_u = su0.max(su1);
            let min_v = sv0.min(sv1);
            let max_v = sv0.max(sv1);
            let eps_u = 0.0002_f32.min((max_u - min_u) * 0.25);
            let eps_v = 0.0002_f32.min((max_v - min_v) * 0.25);
            let lo_u = min_u + eps_u;
            let hi_u = max_u - eps_u;
            let lo_v = min_v + eps_v;
            let hi_v = max_v - eps_v;

            let mapped_uvs = fuvs.map(|[lu0, lv0, lu1, lv1]| {
                [
                    (su0 + lu0 * du).clamp(lo_u, hi_u),
                    (sv0 + lv0 * dv).clamp(lo_v, hi_v),
                    (su0 + lu1 * du).clamp(lo_u, hi_u),
                    (sv0 + lv1 * dv).clamp(lo_v, hi_v),
                ]
            });

            let is_emissive = is_bbmodel_cube_emissive(&cube.cube_name);
            let face_rgbas = if is_emissive {
                [pack_rgba8(1.0, 1.0, 1.0, 1.0); 6]
            } else {
                FACE_SHADE.map(|f| {
                    let k = (mul * f).clamp(0.15, 1.0);
                    pack_rgba8(k, k, k, 1.0)
                })
            };

            push_entity_box_face_colors(
                out,
                cube.world_matrix,
                cube.size,
                cam_pos,
                mapped_uvs,
                face_rgbas,
                if is_emissive { FULL_BRIGHT_LIGHT } else { light },
            );

            if is_emissive {
                let base_c = cube.color;
                let glow_col = pack_rgba8(base_c[0], base_c[1], base_c[2], 0.58);
                push_entity_box_uv(
                    additive_out,
                    cube.world_matrix,
                    cube.size * 1.18,
                    cam_pos,
                    [white_uv; 6],
                    glow_col,
                    FULL_BRIGHT_LIGHT,
                );
            }
        } else {
            push_bbmodel_shaded_single_cube(out, additive_out, cube, white_uv, cam_pos, light, mul);
        }
    }
}

/// Builds camera-view-space vertices (`+X` right, `+Y` up, `-Z` forward, centered at origin) for
/// posed Blockbench `.bbmodel` props rendered inside Horizon's native sub-tick `hand` viewmodel pass
/// (`StudioFirstPersonMode::AdaptMinecraftHands`).
///
/// Non-emissive cubes emit `light = 0` so Horizon automatically lights them using the live eye-level
/// world lightmap (plus gentle lift when the flashlight spotlight is active), while emissive cubes
/// (e.g. `emissive_lens`) go into `emissive_out` so Horizon renders them full-bright unlit in the
/// exact same `hand_fov_degrees` projection with zero wall-clipping and zero walk-lag!
pub fn push_bbmodel_viewspace_hand_cubes(
    out: &mut Vec<Vertex>,
    emissive_out: &mut Vec<Vertex>,
    cubes: &[PosedCube],
    white_uv: [f32; 4],
    emissive_active: bool,
) {
    for cube in cubes {
        let lower = cube.cube_name.to_ascii_lowercase();
        let is_emissive = lower.contains("emissive") || lower.contains("lens");
        let face_rgbas = if let Some(fc) = cube.face_colors {
            fc.map(|c| pack_rgba8(c[0], c[1], c[2], 1.0))
        } else {
            [pack_rgba8(cube.color[0], cube.color[1], cube.color[2], 1.0); 6]
        };
        if is_emissive && emissive_active {
            push_entity_box_face_colors(
                emissive_out,
                cube.world_matrix,
                cube.size,
                Vec3::ZERO,
                [white_uv; 6],
                face_rgbas,
                FULL_BRIGHT_LIGHT,
            );
        } else {
            // `light = 0` tells Horizon's `AdaptMinecraftHands` pass to apply live eye-level light!
            push_entity_box_face_colors(
                out,
                cube.world_matrix,
                cube.size,
                Vec3::ZERO,
                [white_uv; 6],
                face_rgbas,
                0,
            );
        }
    }
}

/// Renders the Pine Hollow **Attic Anomaly (`.bbmodel`)** with articulated skeletal horror posing,
/// quantized out-of-reality horizontal slice glitches, emissive hollow eyes, and RGB cyan/crimson
/// chromatic-split ghost afterimages!
#[allow(clippy::too_many_arguments)]
pub fn push_glitched_anomaly_bbmodel(
    out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    model: &studio_rigging::CustomModel,
    world_pos: Vec3,
    yaw_deg: f32,
    glitch_level: f32,
    is_jumpscare: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    use std::collections::BTreeMap;

    let g = glitch_level.clamp(0.0, 1.0);
    // Quantized stutter clock makes the entity move in unsettling out-of-reality dropped frames!
    let stutter_t = (time_s * if is_jumpscare { 22.0 } else { 11.0 }).floor() * 0.11;
    let twitch = (stutter_t * 31.7).sin();
    let twitch2 = (stutter_t * 19.3 + 1.4).cos();

    let mut bones = BTreeMap::new();
    if is_jumpscare {
        // Violent unhinged jaw + outstretched wide lunging claw arms + eerie tilted skull!
        bones.insert(
            "head".to_owned(),
            Vec3::new(-4.0 + twitch * 6.0, twitch2 * 5.0, twitch * 14.0),
        );
        bones.insert("jaw".to_owned(), Vec3::new(36.0 + twitch.abs() * 12.0, 0.0, 0.0));
        bones.insert(
            "left_arm".to_owned(),
            Vec3::new(-72.0 + twitch * 14.0, 22.0, 34.0),
        );
        bones.insert(
            "right_arm".to_owned(),
            Vec3::new(-76.0 - twitch2 * 14.0, -22.0, -34.0),
        );
        bones.insert("torso".to_owned(), Vec3::new(8.0, twitch * 4.0, twitch2 * 4.0));
        bones.insert("shards".to_owned(), Vec3::new(time_s * 90.0, time_s * 170.0, 0.0));
    } else {
        // Uncanny motionless stance interrupted by sudden twitching head snaps & orbiting glitch shards
        let head_snap = if twitch > 0.72 { twitch * 28.0 * g } else { (time_s * 0.9).sin() * 6.0 };
        bones.insert(
            "head".to_owned(),
            Vec3::new(6.0 + (time_s * 1.4).sin() * 4.0, 0.0, -12.0 + head_snap),
        );
        bones.insert(
            "jaw".to_owned(),
            Vec3::new(8.0 + g * 22.0 + (time_s * 7.5).sin().abs() * 10.0 * g, 0.0, 0.0),
        );
        bones.insert(
            "left_arm".to_owned(),
            Vec3::new(-12.0 - g * 24.0 + (time_s * 1.7).sin() * 7.0, 0.0, 10.0),
        );
        bones.insert(
            "right_arm".to_owned(),
            Vec3::new(-10.0 - g * 28.0 + (time_s * 1.9 + 1.0).sin() * 7.0, 0.0, -10.0),
        );
        bones.insert(
            "shards".to_owned(),
            Vec3::new((time_s * 24.0).sin() * 14.0, time_s * 48.0, 0.0),
        );
    }

    // Subtle quantized body-teleport micro-stutter (keep jumpscare centered cleanly on camera!)
    let body_jit = if !is_jumpscare && g > 0.15 && twitch.abs() > 0.65 {
        Vec3::new(twitch * 0.16 * g, twitch2 * 0.05 * g, twitch2 * 0.10 * g)
    } else if is_jumpscare {
        Vec3::new(twitch * 0.05, twitch2 * 0.03, 0.0)
    } else {
        Vec3::ZERO
    };
    let cubes = model.evaluate(world_pos + body_jit, Vec3::new(0.0, yaw_deg, 0.0), &bones);
    let head_seed = (stutter_t * 17.0).sin();
    let head_shared_tear = if g > 0.15 && head_seed.abs() > 0.72 {
        Vec3::new(head_seed * (0.05 + g * 0.07), 0.0, 0.0)
    } else {
        Vec3::ZERO
    };

    for (idx, cube) in cubes.iter().enumerate() {
        let lower = cube.cube_name.to_ascii_lowercase();
        let is_eye = lower.contains("emissive_eye");
        let is_shard = lower.contains("glitch_shard");
        let is_face_feature = lower.contains("head_mask")
            || lower.contains("eye_socket")
            || lower.contains("mouth_void")
            || lower.contains("unhinged_jaw")
            || is_eye;

        // Per-cube horizontal reality-tear slice offset. Keep ALL face features locked together
        // (zero relative Z drift!) so dark eye sockets, glowing pupils & gaping jaw NEVER sink into the skull!
        let slice_seed = ((stutter_t * 23.0) + (idx as f32 * 4.17)).sin();
        let tear_off = if is_face_feature {
            head_shared_tear
        } else if g > 0.10 && (slice_seed.abs() > (0.86 - g * 0.42) || is_shard) {
            Vec3::new(
                slice_seed * (0.14 + g * 0.22),
                0.0,
                (slice_seed * 1.7).cos() * 0.06 * g,
            )
        } else {
            Vec3::ZERO
        };

        let mut mat = cube.world_matrix;
        mat.w_axis = (mat.w_axis.truncate() + tear_off).extend(1.0);

        let c = cube.color;
        // Tone down pale mask slightly during bright point-blank jumpscare so black sockets/mouth stay razor sharp!
        let mask_mul = if is_jumpscare && lower.contains("head_mask") {
            0.78
        } else {
            1.0
        };
        let rgba = pack_rgba8(c[0] * mask_mul, c[1] * mask_mul, c[2] * mask_mul, 1.0);
        push_entity_box_uv(
            out,
            mat,
            cube.size,
            cam_pos,
            [white_uv; 6],
            rgba,
            FULL_BRIGHT_LIGHT,
        );

        // Glowing piercing void-white eyes + cyan/crimson glitch shards
        if is_eye || is_shard {
            let em_col = if is_eye {
                pack_rgba8(0.88, 0.98, 1.0, 0.96)
            } else {
                pack_rgba8(c[0], c[1], c[2], 0.78)
            };
            push_entity_box_uv(
                additive_out,
                mat,
                cube.size * if is_eye { 1.15 } else { 1.24 },
                cam_pos,
                [white_uv; 6],
                em_col,
                FULL_BRIGHT_LIGHT,
            );
        }

        // Dual RGB Chromatic-Split Reality Ghost Trails (Cyan left + Crimson right!)
        if g > 0.12 && (is_jumpscare || slice_seed.abs() > 0.55 || idx % 3 == 0) {
            let split = (0.06 + g * 0.16) * (0.65 + 0.35 * (time_s * 29.0 + idx as f32).sin());
            let mut cyan_mat = mat;
            cyan_mat.w_axis = (mat.w_axis.truncate() + Vec3::new(-split, 0.015, 0.0)).extend(1.0);
            let mut red_mat = mat;
            red_mat.w_axis = (mat.w_axis.truncate() + Vec3::new(split, -0.015, 0.0)).extend(1.0);

            let alpha = (0.18 + g * 0.30).clamp(0.12, 0.52);
            push_entity_box_uv(
                additive_out,
                cyan_mat,
                cube.size * 1.02,
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.18, 0.92, 1.0, alpha),
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                additive_out,
                red_mat,
                cube.size * 1.02,
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.96, 0.16, 0.28, alpha),
                FULL_BRIGHT_LIGHT,
            );
        }
    }
}

/// Renders a subtle warm floor drop-zone frame inside Pine Hollow's foyer while carrying a moving box.
pub fn push_horror_drop_zone_marker(
    additive_out: &mut Vec<Vertex>,
    center: Vec3,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let pulse = 0.42 + 0.28 * (time_s * 3.2).sin();
    let col = pack_rgba8(0.96, 0.80, 0.44, pulse);
    let y = center.y + 0.03;
    let half = 0.85;
    let bar = 0.06;
    for &(ox, oz, sx, sz) in &[
        (0.0, -half, half * 2.0, bar),
        (0.0, half, half * 2.0, bar),
        (-half, 0.0, bar, half * 2.0),
        (half, 0.0, bar, half * 2.0),
    ] {
        push_entity_box_uv(
            additive_out,
            Mat4::from_translation(Vec3::new(center.x + ox, y, center.z + oz)),
            Vec3::new(sx, 0.02, sz),
            cam_pos,
            [white_uv; 6],
            col,
            FULL_BRIGHT_LIGHT,
        );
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

/// Returns `(full_skin_part, lower_idx)` when `parts[idx]` and `parts[idx + 1]` form a matching
/// bendable limb segment pair (`Upper` + `Lower` on the same arm or leg bone).
fn find_bent_limb_pair(parts: &[EvaluatedMeshPart], idx: usize) -> Option<(SkinPart, usize)> {
    let upper = parts.get(idx)?;
    let lower = parts.get(idx + 1)?;
    if upper.bone != lower.bone || upper.is_overlay || lower.is_overlay {
        return None;
    }
    let full = match (upper.skin_part, lower.skin_part) {
        (SkinPart::RightArmUpper, SkinPart::RightArmLower) => SkinPart::RightArmFull,
        (SkinPart::LeftArmUpper, SkinPart::LeftArmLower) => SkinPart::LeftArmFull,
        (SkinPart::RightLegUpper, SkinPart::RightLegLower) => SkinPart::RightLegFull,
        (SkinPart::LeftLegUpper, SkinPart::LeftLegLower) => SkinPart::LeftLegFull,
        _ => return None,
    };
    Some((full, idx + 1))
}

fn apply_actor_fx_xform(
    part: &EvaluatedMeshPart,
    anchor: Vec3,
    scale: f32,
    jitter: f32,
    time_s: f32,
    idx: usize,
) -> (Mat4, Vec3) {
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
    (mat, size)
}

/// Appends a single continuous, watertight, smoothly bent Minecraft limb mesh (arms & legs)
/// from its evaluated `upper` and `lower` segment transforms.
///
/// Instead of two detached rigid boxes that crack open into a V-gap at elbows and knees, this
/// sweeps a multi-ring square cross-section along a $C^1$-continuous quadratic Bézier curve
/// through the elbow/knee joint with SLERP-blended ring orientations and seamless Minecraft
/// 64×64 skin UV interpolation along the full 12-pixel limb length (Mine-imator / Blender Rig style).
#[allow(clippy::too_many_arguments)]
pub fn push_smooth_bent_limb_uv(
    out: &mut Vec<Vertex>,
    upper_mat: Mat4,
    upper_size: Vec3,
    lower_mat: Mat4,
    lower_size: Vec3,
    cam_pos: Vec3,
    face_uvs: [[f32; 4]; 6],
    color: u32,
    light: u32,
) {
    let seg_up = upper_size.y.max(0.05);
    let seg_lo = lower_size.y.max(0.05);
    let hx = upper_size.x.max(0.02) * 0.5;
    let hz = upper_size.z.max(0.02) * 0.5;

    let q_up = Quat::from_mat4(&upper_mat).normalize();
    let mut q_lo = Quat::from_mat4(&lower_mat).normalize();
    if q_up.dot(q_lo) < 0.0 {
        q_lo = -q_lo;
    }

    let shoulder = upper_mat.transform_point3(Vec3::new(0.0, seg_up * 0.5, 0.0));
    let elbow = upper_mat.transform_point3(Vec3::new(0.0, -seg_up * 0.5, 0.0));
    let hand = lower_mat.transform_point3(Vec3::new(0.0, -seg_lo * 0.5, 0.0));

    let bend_rad = (q_up.inverse() * q_lo)
        .normalize()
        .to_axis_angle()
        .1
        .min(std::f32::consts::PI * 0.88);

    // Local ring corner order matching `push_entity_box_uv`:
    // 0: (-hx, +hz) Front-Right, 1: (+hx, +hz) Front-Left, 2: (+hx, -hz) Back-Left, 3: (-hx, -hz) Back-Right
    let local_corners = [
        Vec3::new(-hx, 0.0, hz),
        Vec3::new(hx, 0.0, hz),
        Vec3::new(hx, 0.0, -hz),
        Vec3::new(-hx, 0.0, -hz),
    ];

    let make_ring = |center: Vec3, rot: Quat| -> [Vec3; 4] {
        [
            center + rot * local_corners[0],
            center + rot * local_corners[1],
            center + rot * local_corners[2],
            center + rot * local_corners[3],
        ]
    };

    // Build `(s_norm_0_to_1, ring_corners)` samples from shoulder (0.0) to hand/foot (1.0).
    let mut rings: Vec<(f32, [Vec3; 4])> = Vec::with_capacity(9);
    if bend_rad < 0.015 {
        rings.push((0.0, make_ring(shoulder, q_up)));
        rings.push((1.0, make_ring(hand, q_lo)));
    } else {
        // Widen the curved transition slightly at large bends so the curvature radius stays
        // strictly above `hz` (preventing inner-crease self-intersection even past 100°!).
        let bend_factor = (bend_rad / std::f32::consts::FRAC_PI_2).clamp(0.0, 1.35);
        let half_span = (0.18 + 0.16 * bend_factor).clamp(0.18, 0.36);
        let p0 = shoulder.lerp(elbow, (1.0 - half_span * 2.0).clamp(0.05, 0.95));
        let p2 = elbow.lerp(hand, (half_span * 2.0).clamp(0.05, 0.95));

        rings.push((0.0, make_ring(shoulder, q_up)));
        const CURVE_STEPS: usize = 6;
        for step in 0..=CURVE_STEPS {
            let u = step as f32 / CURVE_STEPS as f32;
            let inv = 1.0 - u;
            let s = (0.5 - half_span) + u * (2.0 * half_span);
            let center = p0 * (inv * inv) + elbow * (2.0 * inv * u) + p2 * (u * u);
            let rot = q_up.slerp(q_lo, u).normalize();
            rings.push((s, make_ring(center, rot)));
        }
        rings.push((1.0, make_ring(hand, q_lo)));
    }

    let push_quad = |out: &mut Vec<Vertex>, pts: [Vec3; 4], uvs: [[f32; 2]; 4]| {
        let wn = (pts[1] - pts[0])
            .cross(pts[3] - pts[0])
            .normalize_or_zero();
        let norm_snorm = [
            (wn.x * 127.0).round() as i8,
            (wn.y * 127.0).round() as i8,
            (wn.z * 127.0).round() as i8,
            -127,
        ];
        for (p, uv) in pts.into_iter().zip(uvs) {
            out.push(Vertex {
                pos: (p - cam_pos).to_array(),
                uv,
                layer: 0,
                color,
                light,
                normal: norm_snorm,
                glint_uv: [0.0, 0.0],
            });
        }
    };

    // 4 continuous side faces along each ring band (sharing exact corner positions across bands!)
    // Face index -> (left corner idx, right corner idx) matching `push_entity_box_uv`:
    //   0 (+Z Front): (0, 1) | 1 (-Z Back): (2, 3) | 2 (+X Left): (1, 2) | 3 (-X Right): (3, 0)
    const SIDE_EDGES: [(usize, usize, usize); 4] = [
        (0, 0, 1),
        (1, 2, 3),
        (2, 1, 2),
        (3, 3, 0),
    ];

    for band in rings.windows(2) {
        let (s_top, top) = band[0];
        let (s_bot, bot) = band[1];
        for &(face_idx, c_left, c_right) in &SIDE_EDGES {
            let [u0, v0, u1, v1] = face_uvs[face_idx];
            let vt = v0 + (v1 - v0) * s_top;
            let vb = v0 + (v1 - v0) * s_bot;
            push_quad(
                out,
                [bot[c_left], bot[c_right], top[c_right], top[c_left]],
                [[u0, vb], [u1, vb], [u1, vt], [u0, vt]],
            );
        }
    }

    // Top cap (+Y at ring 0 — shoulder/hip)
    let r0 = rings[0].1;
    let [tu0, tv0, tu1, tv1] = face_uvs[4];
    push_quad(
        out,
        [r0[0], r0[1], r0[2], r0[3]],
        [[tu0, tv1], [tu1, tv1], [tu1, tv0], [tu0, tv0]],
    );

    // Bottom cap (-Y at last ring — hand/foot)
    let rn = rings[rings.len() - 1].1;
    let [bu0, bv0, bu1, bv1] = face_uvs[5];
    push_quad(
        out,
        [rn[3], rn[2], rn[1], rn[0]],
        [[bu0, bv1], [bu1, bv1], [bu1, bv0], [bu0, bv0]],
    );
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

/// Same as [`push_entity_box_uv`], but accepts per-face packed RGBA8 colors in canonical order:
/// `[+Z (south), -Z (north), +X (east), -X (west), +Y (up), -Y (down)]`.
#[allow(clippy::too_many_arguments)]
pub fn push_entity_box_face_colors(
    out: &mut Vec<Vertex>,
    transform: Mat4,
    size: Vec3,
    cam_pos: Vec3,
    face_uvs: [[f32; 4]; 6],
    face_colors: [u32; 6],
    light: u32,
) {
    let h = size * 0.5;
    let faces: [([Vec3; 4], Vec3); 6] = [
        (
            [
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
            ],
            Vec3::Z,
        ),
        (
            [
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
            ],
            Vec3::NEG_Z,
        ),
        (
            [
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, h.z),
            ],
            Vec3::X,
        ),
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::NEG_X,
        ),
        (
            [
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::Y,
        ),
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

    for (idx, ((corners, local_n), [u0, v0, u1, v1])) in
        faces.into_iter().zip(face_uvs).enumerate()
    {
        let wn = (normal_mat * local_n).normalize_or_zero();
        let norm_snorm = [
            (wn.x * 127.0).round() as i8,
            (wn.y * 127.0).round() as i8,
            (wn.z * 127.0).round() as i8,
            -127,
        ];
        let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
        let col = face_colors[idx];
        for (c, uv) in corners.into_iter().zip(uvs) {
            let p = transform.transform_point3(c) - cam_pos;
            out.push(Vertex {
                pos: p.to_array(),
                uv,
                layer: 0,
                color: col,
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

    if opacity <= 1e-4 {
        return;
    }
    let cone_len = length.clamp(2.5, 48.0);
    let base_radius = cone_len * outer_angle_deg.to_radians().tan().clamp(0.12, 1.4);
    let apex_radius = 0.14;
    let base_center = apex + fwd * cone_len;
    let segments = 12usize;

    let top_col = pack_rgba8(rgb[0], rgb[1], rgb[2], (opacity * 0.55).clamp(0.0, 0.55));
    let bot_col = pack_rgba8(rgb[0], rgb[1], rgb[2], (opacity * 0.05).clamp(0.0, 0.12));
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

    let mut idx = 0usize;
    while idx < parts.len() {
        // Pair bendable Upper+Lower limb segments into a single seamless curved mesh!
        if let Some((_full_skin, lower_idx)) = find_bent_limb_pair(parts, idx) {
            let upper = &parts[idx];
            let lower = &parts[lower_idx];
            let (u_mat, u_size) = apply_actor_fx_xform(upper, anchor, scale, jitter, time_s, idx);
            let (l_mat, l_size) =
                apply_actor_fx_xform(lower, anchor, scale, jitter, time_s, lower_idx);
            let boost = 1.0 + emissive * 0.35;
            let rgb = [
                (upper.fallback_color[0] * tint[0] * boost).min(1.0),
                (upper.fallback_color[1] * tint[1] * boost).min(1.0),
                (upper.fallback_color[2] * tint[2] * boost).min(1.0),
            ];
            let color = pack_rgba8(rgb[0], rgb[1], rgb[2], opacity);
            push_smooth_bent_limb_uv(
                out,
                u_mat,
                u_size,
                l_mat,
                l_size,
                cam_pos,
                [white_uv; 6],
                color,
                FULL_BRIGHT_LIGHT,
            );
            if emissive > 0.35 {
                let em_col = pack_rgba8(tint[0], tint[1], tint[2], (emissive * 0.45).min(0.9));
                push_smooth_bent_limb_uv(
                    additive_out,
                    u_mat,
                    u_size * 1.03,
                    l_mat,
                    l_size * 1.03,
                    cam_pos,
                    [white_uv; 6],
                    em_col,
                    FULL_BRIGHT_LIGHT,
                );
            }
            if selected_bone == Some(upper.bone) {
                let glow = pack_rgba8(1.0, 0.85, 0.2, 0.32);
                push_smooth_bent_limb_uv(
                    additive_out,
                    u_mat,
                    u_size * 1.06,
                    l_mat,
                    l_size * 1.06,
                    cam_pos,
                    [white_uv; 6],
                    glow,
                    FULL_BRIGHT_LIGHT,
                );
            }
            idx = lower_idx + 1;
            continue;
        }

        let part = &parts[idx];
        // Skip outer overlay shell boxes when untextured so the layered crafted details stay crisp
        if part.is_overlay {
            idx += 1;
            continue;
        }
        let (mat, size) = apply_actor_fx_xform(part, anchor, scale, jitter, time_s, idx);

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
        idx += 1;
    }
}

/// Appends real textured 3D Minecraft character meshes for an evaluated timeline actor directly
/// into Horizon's live `extra_entity_verts` buffer by mapping each [`EvaluatedMeshPart`]'s
/// 64×64 Minecraft skin UV layout into Horizon's entity atlas sprite rect `skin_uv_rect`.
///
/// When `skin_uv_rect` is `None`, seamlessly delegates to [`push_stylized_timeline_actor`].
#[allow(clippy::too_many_arguments)]
pub fn push_textured_timeline_actor(
    out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    parts: &[EvaluatedMeshPart],
    skin_uv_rect: Option<[f32; 4]>,
    white_uv: [f32; 4],
    selected_bone: Option<BoneId>,
    cam_pos: Vec3,
    fx: Option<&ActorVisualFx>,
    time_s: f32,
) {
    let Some(skin_rect) = skin_uv_rect else {
        push_stylized_timeline_actor(
            out,
            additive_out,
            parts,
            white_uv,
            selected_bone,
            cam_pos,
            fx,
            time_s,
        );
        return;
    };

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

    let mut idx = 0usize;
    while idx < parts.len() {
        // Pair bendable Upper+Lower limb segments into a single seamless curved mesh with
        // continuous Minecraft 64×64 skin UVs (Mine-imator / Blender Minecraft Rig style!).
        if let Some((full_skin, lower_idx)) = find_bent_limb_pair(parts, idx) {
            let upper = &parts[idx];
            let lower = &parts[lower_idx];
            let (u_mat, u_size) = apply_actor_fx_xform(upper, anchor, scale, jitter, time_s, idx);
            let (l_mat, l_size) =
                apply_actor_fx_xform(lower, anchor, scale, jitter, time_s, lower_idx);
            let boost = 1.0 + emissive * 0.35;
            let color = pack_rgba8(
                (tint[0] * boost).min(1.0),
                (tint[1] * boost).min(1.0),
                (tint[2] * boost).min(1.0),
                opacity,
            );
            let face_uvs = map_mc_skin_face_uvs(full_skin, skin_rect);
            push_smooth_bent_limb_uv(
                out,
                u_mat,
                u_size,
                l_mat,
                l_size,
                cam_pos,
                face_uvs,
                color,
                FULL_BRIGHT_LIGHT,
            );
            if emissive > 0.35 {
                let em_col = pack_rgba8(tint[0], tint[1], tint[2], (emissive * 0.45).min(0.9));
                push_smooth_bent_limb_uv(
                    additive_out,
                    u_mat,
                    u_size * 1.03,
                    l_mat,
                    l_size * 1.03,
                    cam_pos,
                    [white_uv; 6],
                    em_col,
                    FULL_BRIGHT_LIGHT,
                );
            }
            if selected_bone == Some(upper.bone) {
                let glow = pack_rgba8(1.0, 0.85, 0.2, 0.32);
                push_smooth_bent_limb_uv(
                    additive_out,
                    u_mat,
                    u_size * 1.06,
                    l_mat,
                    l_size * 1.06,
                    cam_pos,
                    [white_uv; 6],
                    glow,
                    FULL_BRIGHT_LIGHT,
                );
            }
            idx = lower_idx + 1;
            continue;
        }

        let part = &parts[idx];
        let (mat, size) = apply_actor_fx_xform(part, anchor, scale, jitter, time_s, idx);

        let boost = 1.0 + emissive * 0.35;
        let color = pack_rgba8(
            (tint[0] * boost).min(1.0),
            (tint[1] * boost).min(1.0),
            (tint[2] * boost).min(1.0),
            opacity,
        );
        let face_uvs = map_mc_skin_face_uvs(part.skin_part, skin_rect);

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
                additive_out,
                mat,
                size * 1.03,
                cam_pos,
                [white_uv; 6],
                em_col,
                FULL_BRIGHT_LIGHT,
            );
        }

        if selected_bone == Some(part.bone) && !part.is_overlay {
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
        idx += 1;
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

// ============================================================================
// Minecraft Dungeons — Isometric ARPG 3D Combat, Telegraph & Loot VFX
// ============================================================================

/// Appends a crisp glowing ground ring (with optional expanding inner fill progress disc)
/// for Click-to-Move markers, Creeper fuse danger zones, Boss Seismic Slam / Ember Ring
/// telegraphs, Shock Powder shockwaves, and Harvester blasts.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_ground_ring(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    center: Vec3,
    radius: f32,
    progress: f32,
    rgb: [f32; 3],
    alpha: f32,
    fill_progress: bool,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let r = radius.max(0.2);
    let y = center.y + 0.065;
    let segs = 28usize;
    let ring_w = (r * 0.11).clamp(0.10, 0.34);
    let r_in = (r - ring_w).max(0.05);
    let outer_col = pack_rgba8(rgb[0], rgb[1], rgb[2], alpha.clamp(0.05, 0.95));
    let line_alpha = (alpha.clamp(0.15, 1.0) * 255.0).round() as u32;
    let line_argb = (line_alpha << 24)
        | (((rgb[0].clamp(0.0, 1.0) * 255.0) as u32) << 16)
        | (((rgb[1].clamp(0.0, 1.0) * 255.0) as u32) << 8)
        | ((rgb[2].clamp(0.0, 1.0) * 255.0) as u32);

    let prog = progress.clamp(0.0, 1.0);
    let fill_r = if fill_progress { (r * prog).max(0.12) } else { 0.0 };
    let fill_col = pack_rgba8(
        (rgb[0] * 1.1).min(1.0),
        (rgb[1] * 1.1).min(1.0),
        (rgb[2] * 1.1).min(1.0),
        (alpha * (0.22 + 0.36 * prog)).clamp(0.06, 0.62),
    );
    let fill_edge_col = pack_rgba8(
        (rgb[0] * 1.15).min(1.0),
        (rgb[1] * 1.15).min(1.0),
        (rgb[2] * 1.15).min(1.0),
        (alpha * 0.78).clamp(0.12, 0.88),
    );

    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
        let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());

        let o0 = Vec3::new(center.x + d0.x * r, y, center.z + d0.z * r);
        let o1 = Vec3::new(center.x + d1.x * r, y, center.z + d1.z * r);
        let i0 = Vec3::new(center.x + d0.x * r_in, y, center.z + d0.z * r_in);
        let i1 = Vec3::new(center.x + d1.x * r_in, y, center.z + d1.z * r_in);

        // CCW facing +Y (visible from overhead isometric camera)
        push_additive_quad(additive_out, i0, i1, o1, o0, cam_pos, white_uv, outer_col);
        push_line(debug_lines, o0, o1, cam_pos, line_argb, 2.2);

        if fill_progress && fill_r > 0.14 {
            let f_in = 0.05;
            let fi0 = Vec3::new(center.x + d0.x * f_in, y + 0.015, center.z + d0.z * f_in);
            let fi1 = Vec3::new(center.x + d1.x * f_in, y + 0.015, center.z + d1.z * f_in);
            let fo0 = Vec3::new(center.x + d0.x * fill_r, y + 0.015, center.z + d0.z * fill_r);
            let fo1 = Vec3::new(center.x + d1.x * fill_r, y + 0.015, center.z + d1.z * fill_r);
            push_additive_quad(additive_out, fi0, fi1, fo1, fo0, cam_pos, white_uv, fill_col);

            let rim_in = (fill_r - 0.16).max(0.06);
            let ri0 = Vec3::new(center.x + d0.x * rim_in, y + 0.025, center.z + d0.z * rim_in);
            let ri1 = Vec3::new(center.x + d1.x * rim_in, y + 0.025, center.z + d1.z * rim_in);
            push_additive_quad(
                additive_out,
                ri0,
                ri1,
                fo1 + Vec3::Y * 0.01,
                fo0 + Vec3::Y * 0.01,
                cam_pos,
                white_uv,
                fill_edge_col,
            );
        }
    }
}

/// Packs normalized `0.0..=1.0` RGBA floats into `0xAARRGGBB` (`ARGB8`) for `push_line`.
#[inline]
fn pack_argb8(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (f(a) << 24) | (f(r) << 16) | (f(g) << 8) | f(b)
}

/// Appends a single additive quad with per-vertex RGBA8 colors in camera-relative coordinates,
/// automatically oriented CCW toward `cam_pos` so volumetric ribbons & arcs never backface-cull.
#[allow(clippy::too_many_arguments)]
fn push_additive_quad_grad(
    out: &mut Vec<Vertex>,
    p0: Vec3,
    c0: u32,
    p1: Vec3,
    c1: u32,
    p2: Vec3,
    c2: u32,
    p3: Vec3,
    c3: u32,
    cam_pos: Vec3,
    uv_rect: [f32; 4],
) {
    let [u0, v0, u1, v1] = uv_rect;
    let front_facing = (p1 - p0).cross(p3 - p0).dot(cam_pos - p0) >= 0.0;
    let verts = if front_facing {
        [
            (p0, [u0, v1], c0),
            (p1, [u1, v1], c1),
            (p2, [u1, v0], c2),
            (p3, [u0, v0], c3),
        ]
    } else {
        [
            (p0, [u0, v1], c0),
            (p3, [u0, v0], c3),
            (p2, [u1, v0], c2),
            (p1, [u1, v1], c1),
        ]
    };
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

/// Appends a camera-facing additive billboard square centered at `center`.
#[allow(clippy::too_many_arguments)]
fn push_additive_billboard(
    out: &mut Vec<Vertex>,
    center: Vec3,
    half_size: f32,
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
    uv_rect: [f32; 4],
    color: u32,
) {
    let rx = cam_right * half_size;
    let uy = cam_up * half_size;
    push_additive_quad(
        out,
        center - rx - uy,
        center + rx - uy,
        center + rx + uy,
        center - rx + uy,
        cam_pos,
        uv_rect,
        color,
    );
}

/// Appends a horizontal additive quad automatically wound CCW facing `+Y` for overhead visibility.
#[allow(clippy::too_many_arguments)]
fn push_ground_quad_up(
    out: &mut Vec<Vertex>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    cam_pos: Vec3,
    uv_rect: [f32; 4],
    color: u32,
) {
    if (p1 - p0).cross(p3 - p0).y >= 0.0 {
        push_additive_quad(out, p0, p1, p2, p3, cam_pos, uv_rect, color);
    } else {
        push_additive_quad(out, p0, p3, p2, p1, cam_pos, uv_rect, color);
    }
}

/// Appends a glowing curved 3D blade sweep ribbon for Melee Combo 1, 2, and full 360° Swirling Combo 3.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_slash_arc(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    arc: &studio_gameplay::DungeonsSlashArc,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let prog = (arc.elapsed_s / arc.duration_s.max(0.05)).clamp(0.0, 1.0);
    let fade = (1.0 - prog).powf(0.62);
    if fade <= 0.02 {
        return;
    }
    let ease = 1.0 - (1.0 - prog).powi(3);

    let yr = arc.yaw_deg.to_radians();
    let fwd = Vec3::new(-yr.sin(), 0.0, yr.cos()).normalize_or(Vec3::Z);
    let base_ang = fwd.z.atan2(fwd.x);
    let total_rad = arc.arc_deg.to_radians().clamp(0.45, std::f32::consts::TAU);
    let is_full_spin = arc.arc_deg >= 350.0 || arc.combo_step >= 3;

    let (outer_rgb, core_rgb, shock_rgb) = if is_full_spin && arc.swirling {
        ([0.32, 0.86, 1.0], [0.92, 0.68, 1.0], [0.58, 0.34, 1.0])
    } else if is_full_spin {
        ([1.0, 0.52, 0.14], [1.0, 0.94, 0.62], [1.0, 0.34, 0.10])
    } else {
        match arc.combo_step {
            // Hit 1: Forehand Diagonal Cleave — crisp steel-cyan-white leading crescent
            1 => ([0.44, 0.88, 1.0], [0.95, 0.99, 1.0], [0.22, 0.64, 0.98]),
            // Hit 2: Reverse Backhand Slash — fiery gold-amber leading core
            2 => ([1.0, 0.72, 0.20], [1.0, 0.96, 0.74], [0.98, 0.44, 0.14]),
            _ => ([1.0, 0.56, 0.18], [1.0, 0.94, 0.60], [1.0, 0.36, 0.12]),
        }
    };

    if is_full_spin {
        // ── Hit 3: 360° Whirlwind Finisher (Double-Tiered Circular Vortex + Ground Shock Ring) ──
        let segs: usize = 28;
        let spin_phase = base_ang - prog * std::f32::consts::TAU * 0.85;
        let active_span = std::f32::consts::TAU * (0.62 + 0.38 * ease).min(1.0);
        let r_outer = arc.radius * (0.84 + 0.24 * ease);
        let r_inner = (r_outer * 0.46).max(0.45);
        let r_core = r_outer * 0.84;

        let line_outer_argb = pack_argb8(outer_rgb[0], outer_rgb[1], outer_rgb[2], fade * 0.94);
        let line_core_argb = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], fade);

        // Tier 1: Upper waist-level 360° swirling blade ribbon with energy undulation
        for i in 0..segs {
            let u0 = i as f32 / segs as f32;
            let u1 = (i + 1) as f32 / segs as f32;
            let a0 = spin_phase - active_span * u0;
            let a1 = spin_phase - active_span * u1;

            let wave0 = (a0 * 2.0 + prog * std::f32::consts::TAU * 1.5).sin() * 0.15;
            let wave1 = (a1 * 2.0 + prog * std::f32::consts::TAU * 1.5).sin() * 0.15;
            let y0 = arc.center.y + wave0;
            let y1 = arc.center.y + wave1;

            let trail0 = (0.18 + u0.powf(0.75) * 0.82).clamp(0.15, 1.0);
            let trail1 = (0.18 + u1.powf(0.75) * 0.82).clamp(0.15, 1.0);
            let a_mid = fade * ((trail0 + trail1) * 0.5);

            let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
            let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
            let ri0 = r_outer - (r_outer - r_inner) * trail0;
            let ri1 = r_outer - (r_outer - r_inner) * trail1;

            let p_in0 = Vec3::new(arc.center.x + d0.x * ri0, y0, arc.center.z + d0.z * ri0);
            let p_in1 = Vec3::new(arc.center.x + d1.x * ri1, y1, arc.center.z + d1.z * ri1);
            let p_out0 = Vec3::new(arc.center.x + d0.x * r_outer, y0, arc.center.z + d0.z * r_outer);
            let p_out1 = Vec3::new(arc.center.x + d1.x * r_outer, y1, arc.center.z + d1.z * r_outer);

            let col_in = pack_rgba8(shock_rgb[0], shock_rgb[1], shock_rgb[2], (a_mid * 0.14).min(0.32));
            let col_out = pack_rgba8(outer_rgb[0], outer_rgb[1], outer_rgb[2], (a_mid * 0.78).min(0.92));
            // a1 < a0 => (in1, in0, out0, out1) faces +Y
            push_additive_quad_grad(
                additive_out,
                p_in1,
                col_in,
                p_in0,
                col_in,
                p_out0,
                col_out,
                p_out1,
                col_out,
                cam_pos,
                white_uv,
            );

            // Blazing outer leading crescent core
            let rc_out = r_outer * 1.03;
            let c_in0 = Vec3::new(arc.center.x + d0.x * r_core, y0 + 0.04, arc.center.z + d0.z * r_core);
            let c_in1 = Vec3::new(arc.center.x + d1.x * r_core, y1 + 0.04, arc.center.z + d1.z * r_core);
            let c_out0 = Vec3::new(arc.center.x + d0.x * rc_out, y0 + 0.04, arc.center.z + d0.z * rc_out);
            let c_out1 = Vec3::new(arc.center.x + d1.x * rc_out, y1 + 0.04, arc.center.z + d1.z * rc_out);
            let core_in = pack_rgba8(outer_rgb[0], outer_rgb[1], outer_rgb[2], (a_mid * 0.35).min(0.55));
            let core_out = pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], (a_mid * 1.15).min(0.98));
            push_additive_quad_grad(
                additive_out,
                c_in1,
                core_in,
                c_in0,
                core_in,
                c_out0,
                core_out,
                c_out1,
                core_out,
                cam_pos,
                white_uv,
            );

            let lw = if u1 > 0.55 { 3.2 } else { 2.2 };
            push_line(debug_lines, p_out0, p_out1, cam_pos, line_outer_argb, lw);
            if u1 > 0.45 {
                push_line(debug_lines, c_out0, c_out1, cam_pos, line_core_argb, 2.2);
            }
        }

        // Tier 2: Lower ground shockwave ring expanding across the floor
        let y_ground = arc.center.y - 0.92;
        let r_shock_out = arc.radius * (0.48 + 0.68 * ease);
        let r_shock_in = (r_shock_out * 0.62).max(0.28);
        let shock_segs = 28usize;
        let shock_in_col = pack_rgba8(shock_rgb[0], shock_rgb[1], shock_rgb[2], (fade * 0.08).min(0.22));
        let shock_out_col = pack_rgba8(outer_rgb[0], outer_rgb[1], outer_rgb[2], (fade * 0.64).min(0.84));
        let shock_line_argb = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], fade * 0.82);

        for i in 0..shock_segs {
            let a0 = (i as f32 / shock_segs as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / shock_segs as f32) * std::f32::consts::TAU;
            let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
            let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
            let gi0 = Vec3::new(arc.center.x + d0.x * r_shock_in, y_ground, arc.center.z + d0.z * r_shock_in);
            let gi1 = Vec3::new(arc.center.x + d1.x * r_shock_in, y_ground, arc.center.z + d1.z * r_shock_in);
            let go0 = Vec3::new(arc.center.x + d0.x * r_shock_out, y_ground, arc.center.z + d0.z * r_shock_out);
            let go1 = Vec3::new(arc.center.x + d1.x * r_shock_out, y_ground, arc.center.z + d1.z * r_shock_out);
            push_additive_quad_grad(
                additive_out,
                gi0,
                shock_in_col,
                gi1,
                shock_in_col,
                go1,
                shock_out_col,
                go0,
                shock_out_col,
                cam_pos,
                white_uv,
            );
            push_line(debug_lines, go0, go1, cam_pos, shock_line_argb, 2.2);
        }

        // Tangential vortex energy flare sparks radiating off the whirlwind
        let spark_col = pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], (fade * 0.90).min(0.96));
        let spark_line = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], fade * 0.92);
        for k in 0..8 {
            let ang = spin_phase - (k as f32 / 8.0) * std::f32::consts::TAU;
            let rad = Vec3::new(ang.cos(), 0.0, ang.sin());
            let tan = Vec3::new(ang.sin(), 0.0, -ang.cos());
            let sp_base = Vec3::new(
                arc.center.x + rad.x * (r_outer * (0.94 + 0.10 * ease)),
                arc.center.y + ((k % 3) as f32 - 1.0) * 0.16,
                arc.center.z + rad.z * (r_outer * (0.94 + 0.10 * ease)),
            );
            let sp_tip = sp_base + (tan * 0.42 + rad * 0.24) * (0.65 + 0.35 * prog);
            let w = rad * 0.055;
            push_ground_quad_up(
                additive_out,
                sp_base - w,
                sp_base + w,
                sp_tip + w * 0.25,
                sp_tip - w * 0.25,
                cam_pos,
                white_uv,
                spark_col,
            );
            push_line(debug_lines, sp_base, sp_tip, cam_pos, spark_line, 2.0);
        }
        return;
    }

    // ── Hit 1 (Forehand Diagonal Downward-Left) & Hit 2 (Reverse Backhand Upward-Right) ──
    let sweep_dir = if arc.combo_step == 2 { -1.0f32 } else { 1.0f32 };
    let tilt_amp = if arc.combo_step == 2 { 0.36f32 } else { 0.42f32 };
    // Hit 1 (sweep_dir = +1): starts high-right (base_ang + half) -> sweeps downward-left (base_ang - half)
    // Hit 2 (sweep_dir = -1): starts low-left (base_ang - half) -> sweeps upward-right (base_ang + half)
    let start_ang = base_ang + sweep_dir * (total_rad * 0.54);
    let active_span = total_rad * (0.44 + 0.60 * ease).min(1.06);

    let segs: usize = 18;
    let r_outer = arc.radius * (0.86 + 0.22 * ease);
    let r_inner = (r_outer * 0.42).max(0.42);
    let r_core = r_outer * 0.81;

    let line_outer_argb = pack_argb8(outer_rgb[0], outer_rgb[1], outer_rgb[2], fade * 0.92);
    let line_core_argb = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], fade);

    for i in 0..segs {
        let u0 = i as f32 / segs as f32;
        let u1 = (i + 1) as f32 / segs as f32;
        let a0 = start_ang - sweep_dir * active_span * u0;
        let a1 = start_ang - sweep_dir * active_span * u1;

        // Crescent blade width profile: razor-thin tail, fat glowing belly, pointed leading tip
        let width_env = |u: f32| -> f32 {
            let lead_taper = if u > 0.88 {
                (1.0 - (u - 0.88) / 0.12 * 0.32).max(0.55)
            } else {
                1.0
            };
            (u.powf(0.72) * lead_taper).clamp(0.08, 1.0)
        };
        let w0 = width_env(u0);
        let w1 = width_env(u1);
        let trail0 = (u0 * 1.18).clamp(0.10, 1.0);
        let trail1 = (u1 * 1.18).clamp(0.10, 1.0);
        let seg_alpha = fade * ((trail0 + trail1) * 0.5);

        // Hit 1 (sweep_dir = +1): y descends +0.5*tilt -> -0.5*tilt (downward-left cleave)
        // Hit 2 (sweep_dir = -1): y ascends -0.5*tilt -> +0.5*tilt (upward-right backhand)
        let y0 = arc.center.y + (0.5 - u0) * tilt_amp * sweep_dir;
        let y1 = arc.center.y + (0.5 - u1) * tilt_amp * sweep_dir;

        let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
        let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());

        let ri0 = r_outer - (r_outer - r_inner) * w0;
        let ri1 = r_outer - (r_outer - r_inner) * w1;

        let p_in0 = Vec3::new(arc.center.x + d0.x * ri0, y0, arc.center.z + d0.z * ri0);
        let p_in1 = Vec3::new(arc.center.x + d1.x * ri1, y1, arc.center.z + d1.z * ri1);
        let p_out0 = Vec3::new(arc.center.x + d0.x * r_outer, y0, arc.center.z + d0.z * r_outer);
        let p_out1 = Vec3::new(arc.center.x + d1.x * r_outer, y1, arc.center.z + d1.z * r_outer);

        let col_in = pack_rgba8(shock_rgb[0], shock_rgb[1], shock_rgb[2], (seg_alpha * 0.10).min(0.28));
        let col_out = pack_rgba8(outer_rgb[0], outer_rgb[1], outer_rgb[2], (seg_alpha * 0.78).min(0.92));

        if a1 >= a0 {
            push_additive_quad_grad(
                additive_out,
                p_in0,
                col_in,
                p_in1,
                col_in,
                p_out1,
                col_out,
                p_out0,
                col_out,
                cam_pos,
                white_uv,
            );
        } else {
            push_additive_quad_grad(
                additive_out,
                p_in1,
                col_in,
                p_in0,
                col_in,
                p_out0,
                col_out,
                p_out1,
                col_out,
                cam_pos,
                white_uv,
            );
        }

        // Blazing leading crescent core ribbon
        let rc0 = r_outer - (r_outer - r_core) * w0;
        let rc1 = r_outer - (r_outer - r_core) * w1;
        let r_tip = r_outer * 1.035;
        let c_in0 = Vec3::new(arc.center.x + d0.x * rc0, y0 + 0.035, arc.center.z + d0.z * rc0);
        let c_in1 = Vec3::new(arc.center.x + d1.x * rc1, y1 + 0.035, arc.center.z + d1.z * rc1);
        let c_out0 = Vec3::new(arc.center.x + d0.x * r_tip, y0 + 0.035, arc.center.z + d0.z * r_tip);
        let c_out1 = Vec3::new(arc.center.x + d1.x * r_tip, y1 + 0.035, arc.center.z + d1.z * r_tip);

        let core_in = pack_rgba8(outer_rgb[0], outer_rgb[1], outer_rgb[2], (seg_alpha * 0.36).min(0.60));
        let core_out = pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], (seg_alpha * 1.25).min(0.98));

        if a1 >= a0 {
            push_additive_quad_grad(
                additive_out,
                c_in0,
                core_in,
                c_in1,
                core_in,
                c_out1,
                core_out,
                c_out0,
                core_out,
                cam_pos,
                white_uv,
            );
        } else {
            push_additive_quad_grad(
                additive_out,
                c_in1,
                core_in,
                c_in0,
                core_in,
                c_out0,
                core_out,
                c_out1,
                core_out,
                cam_pos,
                white_uv,
            );
        }

        let lw = if u1 > 0.55 { 3.0 } else { 2.1 };
        push_line(debug_lines, p_out0, p_out1, cam_pos, line_outer_argb, lw);
        if u1 > 0.50 {
            push_line(debug_lines, c_out0, c_out1, cam_pos, line_core_argb, 2.2);
        }
    }

    // Subtle trailing spark flecks along the leading crescent edge
    let fleck_col = pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], (fade * 0.92).min(0.98));
    let fleck_line = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], fade * 0.90);
    for (idx, u_frac) in [0.96f32, 0.86, 0.75, 0.64].into_iter().enumerate() {
        let a = start_ang - sweep_dir * active_span * u_frac;
        let rad = Vec3::new(a.cos(), 0.0, a.sin());
        // Tangent pointing backward against sweep motion so flecks trail kinetically
        let trail_tan = Vec3::new(-a.sin(), 0.0, a.cos()) * sweep_dir;
        let radial_jitter = 1.02 + (idx as f32 * 0.045) + prog * 0.08;
        let y_f = arc.center.y
            + (0.5 - u_frac) * tilt_amp * sweep_dir
            + ((idx as f32 - 1.5) * 0.07);
        let head = Vec3::new(
            arc.center.x + rad.x * r_outer * radial_jitter,
            y_f,
            arc.center.z + rad.z * r_outer * radial_jitter,
        );
        let tail = head + trail_tan * (0.28 + 0.14 * prog) + rad * 0.08;
        let half_w = rad * 0.042;
        push_ground_quad_up(
            additive_out,
            head - half_w,
            head + half_w,
            tail + half_w * 0.25,
            tail - half_w * 0.25,
            cam_pos,
            white_uv,
            fleck_col,
        );
        push_line(debug_lines, head, tail, cam_pos, fleck_line, 1.9);
    }
}

/// Appends a jagged glowing electric-cyan vertical lightning pillar from sky to `center`
/// for the `Lightning Rod` artifact!
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_lightning_bolt(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    center: Vec3,
    bolt_id: u32,
    progress: f32,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let fade = (1.0 - progress.clamp(0.0, 1.0)).powf(0.55);
    if fade <= 0.02 {
        return;
    }

    let sky_height = 17.5f32;
    let segs = 10usize;
    let jitter_step = (time_s * 24.0).floor();
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let y = center.y + 0.1 + sky_height * u;
        let (jx, jz) = if i == 0 || i == segs {
            (0.0, 0.0)
        } else {
            let s = bolt_id as f32 * 19.3 + i as f32 * 7.13 + jitter_step * 3.7;
            let amp = 0.65 * (1.0 - (u - 0.5).abs()).max(0.3);
            ((s * 12.9898).sin() * amp, (s * 78.233).cos() * amp)
        };
        pts.push(Vec3::new(center.x + jx, y, center.z + jz));
    }

    let core_col = pack_rgba8(0.88, 0.99, 1.0, fade.min(1.0));
    let glow_col = pack_rgba8(0.24, 0.88, 1.0, (fade * 0.68).clamp(0.05, 0.82));
    let halo_col = pack_rgba8(0.45, 0.94, 1.0, (fade * 0.42).clamp(0.04, 0.55));
    let line_col = (((fade * 255.0) as u32) << 24) | 0x00A8_F8FF;

    let half_glow = 0.34 * (0.6 + 0.4 * fade);
    let half_halo = 0.72 * (0.6 + 0.4 * fade);

    for seg in pts.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let delta = b - a;
        let len = delta.length();
        if len < 1e-4 {
            continue;
        }
        let dir = delta / len;
        let rot = Quat::from_rotation_arc(Vec3::Y, dir);
        // Blazing white-cyan solid inner bolt core
        push_entity_box_uv(
            entity_out,
            Mat4::from_translation(a + delta * 0.5) * Mat4::from_quat(rot),
            Vec3::new(0.14 * fade.max(0.45), len + 0.08, 0.14 * fade.max(0.45)),
            cam_pos,
            [white_uv; 6],
            core_col,
            FULL_BRIGHT_LIGHT,
        );
        // Camera-facing electric-cyan outer glow ribbon & wide plasma halo
        push_additive_quad(
            additive_out,
            a - cam_right * half_glow,
            a + cam_right * half_glow,
            b + cam_right * half_glow,
            b - cam_right * half_glow,
            cam_pos,
            white_uv,
            glow_col,
        );
        push_additive_quad(
            additive_out,
            a - cam_right * half_halo,
            a + cam_right * half_halo,
            b + cam_right * half_halo,
            b - cam_right * half_halo,
            cam_pos,
            white_uv,
            halo_col,
        );
        push_line(debug_lines, a, b, cam_pos, line_col, 3.0);
    }

    // Two crackling forked tendrils branching off mid-bolt
    for (idx, side) in [(4usize, 1.0f32), (6usize, -1.0f32)] {
        if let Some(&root) = pts.get(idx) {
            let mid = root + Vec3::new(side * 1.15, -1.4, -side * 0.85);
            let tip = mid + Vec3::new(side * 0.95, -1.7, side * 0.65);
            for (p0, p1) in [(root, mid), (mid, tip)] {
                let w = 0.14 * fade;
                push_additive_quad(
                    additive_out,
                    p0 - cam_right * w,
                    p0 + cam_right * w,
                    p1 + cam_right * w,
                    p1 - cam_right * w,
                    cam_pos,
                    white_uv,
                    glow_col,
                );
                push_line(debug_lines, p0, p1, cam_pos, line_col, 2.0);
            }
        }
    }

    // Impact flash flare at strike point
    let flare = 1.85 * (0.4 + 0.6 * fade);
    let flash_pos = center + Vec3::Y * 0.55;
    push_additive_quad(
        additive_out,
        flash_pos - cam_right * flare - cam_up * flare,
        flash_pos + cam_right * flare - cam_up * flare,
        flash_pos + cam_right * flare + cam_up * flare,
        flash_pos - cam_right * flare + cam_up * flare,
        cam_pos,
        white_uv,
        pack_rgba8(0.65, 0.96, 1.0, (fade * 0.72).clamp(0.05, 0.80)),
    );
}

/// Appends a spinning 3D Dungeons loot drop (Emerald, Arrow, Bread, Soul Orb, or Gear Item)
/// plus a towering Diablo-style vertical rarity light beam for Rare & Unique gear!
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_loot_drop(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    drop: &studio_gameplay::DungeonsLootDrop,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::{DungeonsLootKind, ItemRarity};

    let bob = (time_s * 3.6 + drop.id as f32 * 1.37).sin() * 0.11;
    let spin = time_s * 2.8 + drop.id as f32 * 0.91;
    let pos = drop.pos + Vec3::new(0.0, 0.28 + bob, 0.0);
    let rot = Mat4::from_translation(pos) * Mat4::from_rotation_y(spin);

    match &drop.kind {
        DungeonsLootKind::Emeralds(_) => {
            // Faceted glowing emerald gem
            push_entity_box_uv(
                entity_out,
                rot * Mat4::from_rotation_z(0.22),
                Vec3::new(0.24, 0.36, 0.14),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.18, 0.86, 0.42, 1.0),
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                rot,
                Vec3::new(0.14, 0.22, 0.18),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.62, 1.0, 0.74, 1.0),
                FULL_BRIGHT_LIGHT,
            );
            let s = 0.36;
            push_additive_quad(
                additive_out,
                pos - cam_right * s - cam_up * s,
                pos + cam_right * s - cam_up * s,
                pos + cam_right * s + cam_up * s,
                pos - cam_right * s + cam_up * s,
                cam_pos,
                white_uv,
                pack_rgba8(0.22, 0.92, 0.46, 0.36),
            );
        }
        DungeonsLootKind::Arrows(_) => {
            let tilted = rot * Mat4::from_rotation_z(0.62);
            push_entity_box_uv(
                entity_out,
                tilted,
                Vec3::new(0.08, 0.52, 0.08),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.62, 0.46, 0.26, 1.0),
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                tilted * Mat4::from_translation(Vec3::new(0.0, 0.26, 0.0)),
                Vec3::new(0.14, 0.14, 0.14),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.84, 0.88, 0.92, 1.0),
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                tilted * Mat4::from_translation(Vec3::new(0.0, -0.22, 0.0)),
                Vec3::new(0.18, 0.12, 0.06),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.96, 0.96, 0.98, 1.0),
                FULL_BRIGHT_LIGHT,
            );
        }
        DungeonsLootKind::FoodBread(_) => {
            push_entity_box_uv(
                entity_out,
                rot,
                Vec3::new(0.42, 0.22, 0.24),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.82, 0.56, 0.24, 1.0),
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                rot * Mat4::from_translation(Vec3::new(0.0, 0.09, 0.0)),
                Vec3::new(0.36, 0.08, 0.20),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.94, 0.72, 0.36, 1.0),
                FULL_BRIGHT_LIGHT,
            );
        }
        DungeonsLootKind::SoulOrb(_) => {
            let pulse = 0.88 + 0.18 * (time_s * 6.5 + drop.id as f32).sin();
            push_entity_box_uv(
                entity_out,
                rot * Mat4::from_rotation_x(spin * 0.7),
                Vec3::splat(0.24 * pulse),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(0.32, 0.92, 1.0, 1.0),
                FULL_BRIGHT_LIGHT,
            );
            let s = 0.48 * pulse;
            push_additive_quad(
                additive_out,
                pos - cam_right * s - cam_up * s,
                pos + cam_right * s - cam_up * s,
                pos + cam_right * s + cam_up * s,
                pos - cam_right * s + cam_up * s,
                cam_pos,
                white_uv,
                pack_rgba8(0.26, 0.88, 1.0, 0.55),
            );
        }
        DungeonsLootKind::GearItem(item) => {
            let rgb = item.rarity.beam_rgb();
            let main_col = pack_rgba8(rgb[0], rgb[1], rgb[2], 1.0);
            let trim_col = pack_rgba8(
                (rgb[0] * 0.45 + 0.55).min(1.0),
                (rgb[1] * 0.45 + 0.55).min(1.0),
                (rgb[2] * 0.45 + 0.55).min(1.0),
                1.0,
            );
            // Spinning stylized loot chest/relic box
            push_entity_box_uv(
                entity_out,
                rot,
                Vec3::new(0.42, 0.34, 0.42),
                cam_pos,
                [white_uv; 6],
                main_col,
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                rot * Mat4::from_translation(Vec3::new(0.0, 0.04, 0.0)),
                Vec3::new(0.46, 0.10, 0.46),
                cam_pos,
                [white_uv; 6],
                trim_col,
                FULL_BRIGHT_LIGHT,
            );

            // Tall Diablo-style vertical rarity light beam!
            let (beam_h, beam_w, beam_alpha) = match item.rarity {
                ItemRarity::Unique => (9.5f32, 0.42f32, 0.52f32),
                ItemRarity::Rare => (6.4f32, 0.28f32, 0.38f32),
                ItemRarity::Common => (2.8f32, 0.16f32, 0.22f32),
            };
            let base = Vec3::new(drop.pos.x, drop.pos.y + 0.05, drop.pos.z);
            let top = base + Vec3::Y * beam_h;
            let bot_col = pack_rgba8(rgb[0], rgb[1], rgb[2], beam_alpha);
            let mid_col = pack_rgba8(rgb[0], rgb[1], rgb[2], beam_alpha * 0.55);
            let top_col = pack_rgba8(rgb[0], rgb[1], rgb[2], 0.02);
            let mid = base + Vec3::Y * (beam_h * 0.42);

            // Camera-aligned vertical pillar + perpendicular cross sheet
            for axis in [cam_right, Vec3::X, Vec3::Z] {
                let flat_axis = Vec3::new(axis.x, 0.0, axis.z).normalize_or(Vec3::X);
                let w_bot = flat_axis * beam_w;
                let w_mid = flat_axis * (beam_w * 0.72);
                let w_top = flat_axis * (beam_w * 0.25);

                // Lower intense half
                let [u0, v0, u1, v1] = white_uv;
                for (p, uv, color) in [
                    (base - w_bot, [u0, v1], bot_col),
                    (base + w_bot, [u1, v1], bot_col),
                    (mid + w_mid, [u1, v0], mid_col),
                    (mid - w_mid, [u0, v0], mid_col),
                ] {
                    additive_out.push(Vertex {
                        pos: (p - cam_pos).to_array(),
                        uv,
                        layer: 0,
                        color,
                        light: FULL_BRIGHT_LIGHT,
                        normal: [0, 127, 0, -127],
                        glint_uv: [0.0, 0.0],
                    });
                }
                // Upper fading sky shaft
                for (p, uv, color) in [
                    (mid - w_mid, [u0, v1], mid_col),
                    (mid + w_mid, [u1, v1], mid_col),
                    (top + w_top, [u1, v0], top_col),
                    (top - w_top, [u0, v0], top_col),
                ] {
                    additive_out.push(Vertex {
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

            // Radiant rising sparkles for Unique & Rare gear drops
            let spark_count = match item.rarity {
                ItemRarity::Unique => 6,
                ItemRarity::Rare => 3,
                ItemRarity::Common => 0,
            };
            for k in 0..spark_count {
                let phase = ((time_s * 0.75) + k as f32 / spark_count.max(1) as f32).fract();
                let ang = time_s * 2.2 + k as f32 * 2.1;
                let sr = 0.35 + (1.0 - phase) * 0.25;
                let sp = base + Vec3::new(ang.cos() * sr, 0.2 + phase * beam_h * 0.62, ang.sin() * sr);
                let sz = 0.14 * (1.0 - phase * 0.5);
                let sc = pack_rgba8(rgb[0], rgb[1], rgb[2], (1.0 - phase) * 0.85);
                push_additive_quad(
                    additive_out,
                    sp - cam_right * sz - cam_up * sz,
                    sp + cam_right * sz - cam_up * sz,
                    sp + cam_right * sz + cam_up * sz,
                    sp - cam_right * sz + cam_up * sz,
                    cam_pos,
                    white_uv,
                    sc,
                );
            }
        }
    }
}

/// Appends a rich articulated, back-hinged 3D Minecraft Treasure Chest (Wooden / Fancy Gold /
/// Obsidian Boss) with a hollow-top cavity, rear-hinged opening lid, lid-parented front clasp,
/// dynamic opening sunburst shafts & sparkles, and pre-open beacon/lock aura.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_chest(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    chest: &studio_gameplay::DungeonsChest,
    boss_defeated: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::DungeonsChestKind;

    let locked = chest.locked_until_boss && !boss_defeated;
    let pulse = 0.72 + 0.28 * (time_s * 3.4 + chest.id as f32).sin();

    let (body_rgb, trim_rgb, clasp_rgb, interior_rgb, glow_rgb): (
        [f32; 3],
        [f32; 3],
        [f32; 3],
        [f32; 3],
        [f32; 3],
    ) = match chest.kind {
        DungeonsChestKind::Wooden => (
            [0.58, 0.38, 0.18],
            [0.26, 0.28, 0.32],
            [0.98, 0.84, 0.26],
            [0.22, 0.13, 0.07],
            [1.0, 0.82, 0.28],
        ),
        DungeonsChestKind::FancyGold => (
            [0.92, 0.74, 0.20],
            [0.32, 0.22, 0.14],
            [0.18, 0.90, 0.44],
            [0.28, 0.08, 0.12],
            [0.24, 0.96, 0.50],
        ),
        DungeonsChestKind::ObsidianBoss => (
            [0.14, 0.10, 0.22],
            [0.72, 0.32, 1.0],
            [1.0, 0.72, 0.18],
            [0.18, 0.06, 0.26],
            [0.80, 0.38, 1.0],
        ),
    };
    let aura_rgb = if locked {
        [0.95, 0.24, 0.26]
    } else {
        chest.kind.beam_rgb()
    };

    // Chest root transform: sits at chest.pos + rattle_offset(), rotated by -yaw_deg
    // (+Z = chest front with clasp, -Z = chest rear with hinge)
    let base_mat = Mat4::from_translation(chest.pos + chest.rattle_offset())
        * Mat4::from_rotation_y(-chest.yaw_deg.to_radians());

    // ── 1. Hollow-Top Chest Base (0.88 x 0.56 x 0.88, bottom at y = 0.0 to y = 0.56) ──
    // Bottom plate
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.0, 0.06, 0.0)),
        Vec3::new(0.88, 0.12, 0.88),
        cam_pos,
        white_uv,
        body_rgb,
        1.0,
    );
    // Dark velvet/gold recessed interior floor visible inside the cavity
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.0, 0.135, 0.0)),
        Vec3::new(0.68, 0.04, 0.68),
        cam_pos,
        white_uv,
        interior_rgb,
        1.0,
    );
    // 4 perimeter walls (front +Z, back -Z, left +X, right -X) leaving a crisp 0.68x0.44x0.68 cavity
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.0, 0.34, 0.39)),
        Vec3::new(0.88, 0.44, 0.10),
        cam_pos,
        white_uv,
        body_rgb,
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.0, 0.34, -0.39)),
        Vec3::new(0.88, 0.44, 0.10),
        cam_pos,
        white_uv,
        body_rgb,
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.39, 0.34, 0.0)),
        Vec3::new(0.10, 0.44, 0.68),
        cam_pos,
        white_uv,
        body_rgb,
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(-0.39, 0.34, 0.0)),
        Vec3::new(0.10, 0.44, 0.68),
        cam_pos,
        white_uv,
        body_rgb,
        1.0,
    );

    // Metallic/amethyst bottom plinth, 4 vertical corner reinforcement bands & hollow top rim
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.0, 0.04, 0.0)),
        Vec3::new(0.92, 0.08, 0.92),
        cam_pos,
        white_uv,
        trim_rgb,
        1.0,
    );
    for sx in [-0.425f32, 0.425f32] {
        for sz in [-0.425f32, 0.425f32] {
            push_shaded_voxel_box(
                entity_out,
                base_mat * Mat4::from_translation(Vec3::new(sx, 0.28, sz)),
                Vec3::new(0.08, 0.56, 0.08),
                cam_pos,
                white_uv,
                trim_rgb,
                1.0,
            );
        }
    }
    // 4 perimeter upper lip trim rails (keep cavity 100% open!)
    for sz in [-0.43f32, 0.43f32] {
        push_shaded_voxel_box(
            entity_out,
            base_mat * Mat4::from_translation(Vec3::new(0.0, 0.525, sz)),
            Vec3::new(0.92, 0.07, 0.06),
            cam_pos,
            white_uv,
            trim_rgb,
            1.0,
        );
    }
    for sx in [-0.43f32, 0.43f32] {
        push_shaded_voxel_box(
            entity_out,
            base_mat * Mat4::from_translation(Vec3::new(sx, 0.525, 0.0)),
            Vec3::new(0.06, 0.07, 0.80),
            cam_pos,
            white_uv,
            trim_rgb,
            1.0,
        );
    }
    // Front keyhole lock plate on base front wall
    push_shaded_voxel_box(
        entity_out,
        base_mat * Mat4::from_translation(Vec3::new(0.0, 0.45, 0.455)),
        Vec3::new(0.18, 0.14, 0.04),
        cam_pos,
        white_uv,
        trim_rgb,
        1.0,
    );

    // ── 2. Glowing Interior Treasure Light Core When Lid Opens (> 0.08 rad) ──
    let lid_angle = chest.lid_angle_rad();
    let mouth_world = base_mat.transform_point3(Vec3::new(0.0, 0.56, 0.0));
    if lid_angle > 0.08 {
        let open_frac = ((lid_angle - 0.08) / 1.45).clamp(0.0, 1.0);
        let core_col = pack_rgba8(
            (glow_rgb[0] * 0.65 + 0.35).min(1.0),
            (glow_rgb[1] * 0.65 + 0.35).min(1.0),
            (glow_rgb[2] * 0.65 + 0.35).min(1.0),
            1.0,
        );
        // Gleaming recessed treasure core & gold/gem nuggets inside cavity
        push_entity_box_uv(
            entity_out,
            base_mat * Mat4::from_translation(Vec3::new(0.0, 0.23, 0.0)),
            Vec3::new(0.54, 0.14 * (0.4 + 0.6 * open_frac), 0.54),
            cam_pos,
            [white_uv; 6],
            core_col,
            FULL_BRIGHT_LIGHT,
        );
        for (gx, gz, rot_y) in [(-0.16f32, 0.12f32, 0.4f32), (0.17, -0.08, -0.5), (0.04, 0.16, 0.9)] {
            push_entity_box_uv(
                entity_out,
                base_mat
                    * Mat4::from_translation(Vec3::new(gx, 0.30, gz))
                    * Mat4::from_rotation_y(rot_y),
                Vec3::new(0.16, 0.11, 0.14),
                cam_pos,
                [white_uv; 6],
                pack_rgba8(clasp_rgb[0], clasp_rgb[1], clasp_rgb[2], 1.0),
                FULL_BRIGHT_LIGHT,
            );
        }
        // Soft inner treasure glow billowing at the chest mouth
        let glow_intensity = if chest.opening { 0.68 } else { 0.32 } * open_frac * pulse;
        push_additive_billboard(
            additive_out,
            mouth_world + Vec3::Y * 0.06,
            0.52 * (0.65 + 0.35 * open_frac),
            cam_pos,
            cam_right,
            cam_up,
            white_uv,
            pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], glow_intensity.clamp(0.05, 0.85)),
        );
    }

    // ── 3. Real Back-Hinged 3D Lid (0.88 x 0.28 x 0.88) ──
    // Pivots strictly around rear top hinge edge (0.0, 0.56, -0.44) via -lid_angle_rad()
    let lid_mat = base_mat
        * Mat4::from_translation(Vec3::new(0.0, 0.56, -0.44))
        * Mat4::from_rotation_x(-lid_angle);

    // Main lid slab
    push_shaded_voxel_box(
        entity_out,
        lid_mat * Mat4::from_translation(Vec3::new(0.0, 0.14, 0.44)),
        Vec3::new(0.88, 0.28, 0.88),
        cam_pos,
        white_uv,
        body_rgb,
        1.0,
    );
    // Lower rim lip wrapping the lid edge
    push_shaded_voxel_box(
        entity_out,
        lid_mat * Mat4::from_translation(Vec3::new(0.0, 0.035, 0.44)),
        Vec3::new(0.92, 0.07, 0.92),
        cam_pos,
        white_uv,
        trim_rgb,
        1.0,
    );
    // Twin forged over-the-top reinforcement straps
    for sx in [-0.30f32, 0.30f32] {
        push_shaded_voxel_box(
            entity_out,
            lid_mat * Mat4::from_translation(Vec3::new(sx, 0.15, 0.44)),
            Vec3::new(0.09, 0.30, 0.90),
            cam_pos,
            white_uv,
            trim_rgb,
            1.0,
        );
    }
    // Twin rear hinge knuckles seated right along the hinge edge (z = 0.0 in lid space)
    for sx in [-0.26f32, 0.26f32] {
        push_shaded_voxel_box(
            entity_out,
            lid_mat * Mat4::from_translation(Vec3::new(sx, 0.0, -0.01)),
            Vec3::new(0.14, 0.08, 0.08),
            cam_pos,
            white_uv,
            trim_rgb,
            1.0,
        );
    }
    // Crown emerald / fiery-gold top crest inlay on FancyGold & ObsidianBoss chests
    if chest.kind != DungeonsChestKind::Wooden {
        push_shaded_voxel_box(
            entity_out,
            lid_mat * Mat4::from_translation(Vec3::new(0.0, 0.285, 0.44)),
            Vec3::new(0.28, 0.04, 0.28),
            cam_pos,
            white_uv,
            clasp_rgb,
            1.0,
        );
    }
    // Front metallic latch clasp (0.16 x 0.22 x 0.10) parented directly to the front edge of the lid!
    push_shaded_voxel_box(
        entity_out,
        lid_mat * Mat4::from_translation(Vec3::new(0.0, 0.02, 0.89)),
        Vec3::new(0.16, 0.22, 0.10),
        cam_pos,
        white_uv,
        clasp_rgb,
        1.0,
    );

    // ── 4. Dynamic Opening Sunburst VFX (0.15 < open_anim_s < 1.15) ──
    if chest.open_anim_s > 0.15 && chest.open_anim_s < 1.15 {
        let burst_u = ((chest.open_anim_s - 0.15) / 1.0).clamp(0.0, 1.0);
        let burst_env = (burst_u * 4.5).min(1.0) * (1.0 - burst_u).powf(0.65);

        // 3 upward glowing golden/emerald/amethyst sunburst light shafts bursting out of chest mouth
        let shaft_h = 2.4 + burst_u * 1.45;
        let base_c = pack_rgba8(
            (glow_rgb[0] * 0.4 + 0.6).min(1.0),
            (glow_rgb[1] * 0.4 + 0.6).min(1.0),
            (glow_rgb[2] * 0.4 + 0.6).min(1.0),
            (burst_env * 0.72).clamp(0.04, 0.88),
        );
        let top_c = pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], 0.02);
        let fwd_chest = (base_mat.z_axis.truncate()).normalize_or(Vec3::Z);
        let right_chest = (base_mat.x_axis.truncate()).normalize_or(Vec3::X);

        for (tilt_r, tilt_f, width_b, width_t) in [
            (0.0f32, 0.0f32, 0.30f32, 0.62f32),
            (0.24, 0.10, 0.20, 0.46),
            (-0.24, 0.10, 0.20, 0.46),
        ] {
            let dir = (Vec3::Y + right_chest * tilt_r + fwd_chest * tilt_f).normalize_or(Vec3::Y);
            let side = dir.cross((cam_pos - mouth_world).normalize_or(Vec3::Z)).normalize_or(cam_right);
            let p_bot = mouth_world + Vec3::Y * 0.04;
            let p_top = p_bot + dir * shaft_h;
            push_additive_quad_grad(
                additive_out,
                p_bot - side * width_b,
                base_c,
                p_bot + side * width_b,
                base_c,
                p_top + side * width_t,
                top_c,
                p_top - side * width_t,
                top_c,
                cam_pos,
                white_uv,
            );
        }

        // Blazing burst core flare right at the chest mouth
        push_additive_billboard(
            additive_out,
            mouth_world + Vec3::Y * 0.18,
            0.78 * (0.55 + 0.45 * burst_env),
            cam_pos,
            cam_right,
            cam_up,
            white_uv,
            pack_rgba8(1.0, 0.97, 0.84, (burst_env * 0.88).clamp(0.04, 0.95)),
        );

        // 6 rising sparkle quads bursting straight UP out of the open chest mouth
        for k in 0..6 {
            let seed = chest.id as f32 * 3.1 + k as f32 * 1.618_034;
            let ang = (k as f32 / 6.0) * std::f32::consts::TAU + burst_u * 2.4 + seed;
            let radial = (0.14 + burst_u * 0.56) * (0.65 + 0.35 * (seed * 7.3).sin().abs());
            let rise = 0.20 + burst_u * (2.25 + 0.75 * (seed * 11.7).cos().abs());
            let sp = mouth_world + Vec3::new(ang.cos() * radial, rise, ang.sin() * radial);
            let sz = (0.16 + 0.06 * (k % 2) as f32) * (1.0 - burst_u * 0.48);
            let col = if k % 2 == 0 {
                pack_rgba8(1.0, 0.96, 0.78, (burst_env * 0.95).clamp(0.05, 1.0))
            } else {
                pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], (burst_env * 0.90).clamp(0.05, 0.96))
            };
            push_additive_billboard(
                additive_out,
                sp,
                sz,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                col,
            );
        }
    }

    // ── 5. Pre-Opening Beacon Shimmer / Red Boss Lock Aura ──
    if !chest.opened && !chest.opening {
        let glow_pos = mouth_world + Vec3::Y * 0.44;
        let sz = 0.64 * pulse;
        push_additive_billboard(
            additive_out,
            glow_pos,
            sz,
            cam_pos,
            cam_right,
            cam_up,
            white_uv,
            pack_rgba8(
                aura_rgb[0],
                aura_rgb[1],
                aura_rgb[2],
                if locked { 0.34 } else { 0.44 } * pulse,
            ),
        );

        if locked {
            // Pulsing crimson lock halo around locked boss chest
            let lock_col = pack_rgba8(1.0, 0.22, 0.24, 0.55 * pulse);
            let diag_a = (cam_right + cam_up).normalize_or(cam_right) * 0.46;
            let diag_b = (cam_right - cam_up).normalize_or(cam_up) * 0.06;
            push_additive_quad(
                additive_out,
                glow_pos - diag_a - diag_b,
                glow_pos + diag_a - diag_b,
                glow_pos + diag_a + diag_b,
                glow_pos - diag_a + diag_b,
                cam_pos,
                white_uv,
                lock_col,
            );
            let diag_c = (cam_right - cam_up).normalize_or(cam_up) * 0.46;
            let diag_d = (cam_right + cam_up).normalize_or(cam_right) * 0.06;
            push_additive_quad(
                additive_out,
                glow_pos - diag_c - diag_d,
                glow_pos + diag_c - diag_d,
                glow_pos + diag_c + diag_d,
                glow_pos - diag_c + diag_d,
                cam_pos,
                white_uv,
                lock_col,
            );
        } else if chest.kind != DungeonsChestKind::Wooden {
            // Inviting rising light shaft on unlocked Fancy Gold & Obsidian Boss chests
            let h = if chest.kind == DungeonsChestKind::ObsidianBoss {
                4.8
            } else {
                3.2
            };
            let base = mouth_world + Vec3::Y * 0.28;
            let top = base + Vec3::Y * h;
            let w = cam_right * 0.36;
            push_additive_quad_grad(
                additive_out,
                base - w,
                pack_rgba8(aura_rgb[0], aura_rgb[1], aura_rgb[2], 0.28 * pulse),
                base + w,
                pack_rgba8(aura_rgb[0], aura_rgb[1], aura_rgb[2], 0.28 * pulse),
                top + w * 0.32,
                pack_rgba8(aura_rgb[0], aura_rgb[1], aura_rgb[2], 0.02),
                top - w * 0.32,
                pack_rgba8(aura_rgb[0], aura_rgb[1], aura_rgb[2], 0.02),
                cam_pos,
                white_uv,
            );
        }
    }
}

/// Appends orbiting luminous shimmer rings & sparks around Enchanted mobs, Bosses, or a
/// Hero buffed by `Death Cap Mushroom` / `Iron Hide Amulet`.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_enchanted_aura(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    center: Vec3,
    radius: f32,
    height: f32,
    rgb: [f32; 3],
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let segs = 18usize;
    let ring_col = pack_rgba8(rgb[0], rgb[1], rgb[2], 0.42);
    let line_argb = 0xCC00_0000u32
        | (((rgb[0].clamp(0.0, 1.0) * 255.0) as u32) << 16)
        | (((rgb[1].clamp(0.0, 1.0) * 255.0) as u32) << 8)
        | ((rgb[2].clamp(0.0, 1.0) * 255.0) as u32);

    // Two counter-rotating tilted orbital bands around the torso/feet
    for (ring_idx, (y_frac, tilt, speed)) in
        [(0.28f32, 0.22f32, 2.2f32), (0.64f32, -0.26f32, -2.8f32)]
            .into_iter()
            .enumerate()
    {
        let y_mid = center.y + height * y_frac;
        let rot = time_s * speed + ring_idx as f32 * 1.5;
        let r_in = (radius * 0.86).max(0.35);
        let r_out = radius.max(0.45);
        for i in 0..segs {
            let a0 = rot + (i as f32 / segs as f32) * std::f32::consts::TAU;
            let a1 = rot + ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            let dy0 = a0.sin() * tilt;
            let dy1 = a1.sin() * tilt;
            let i0 = Vec3::new(center.x + a0.cos() * r_in, y_mid + dy0, center.z + a0.sin() * r_in);
            let i1 = Vec3::new(center.x + a1.cos() * r_in, y_mid + dy1, center.z + a1.sin() * r_in);
            let o0 = Vec3::new(center.x + a0.cos() * r_out, y_mid + dy0, center.z + a0.sin() * r_out);
            let o1 = Vec3::new(center.x + a1.cos() * r_out, y_mid + dy1, center.z + a1.sin() * r_out);
            push_additive_quad(additive_out, i0, i1, o1, o0, cam_pos, white_uv, ring_col);
            push_line(debug_lines, o0, o1, cam_pos, line_argb, 1.7);
        }
    }

    // 6 orbiting enchantment rune sparks
    for k in 0..6 {
        let ang = time_s * 3.1 + k as f32 * (std::f32::consts::TAU / 6.0);
        let bob = (time_s * 2.5 + k as f32 * 1.4).sin() * 0.5 + 0.5;
        let sp = Vec3::new(
            center.x + ang.cos() * (radius * 1.02),
            center.y + 0.25 + bob * (height * 0.85),
            center.z + ang.sin() * (radius * 1.02),
        );
        let sz = 0.13 + (time_s * 7.0 + k as f32).sin().abs() * 0.06;
        push_additive_quad(
            additive_out,
            sp - cam_right * sz - cam_up * sz,
            sp + cam_right * sz - cam_up * sz,
            sp + cam_right * sz + cam_up * sz,
            sp - cam_right * sz + cam_up * sz,
            cam_pos,
            white_uv,
            pack_rgba8(
                (rgb[0] * 0.65 + 0.35).min(1.0),
                (rgb[1] * 0.65 + 0.35).min(1.0),
                (rgb[2] * 0.65 + 0.35).min(1.0),
                0.82,
            ),
        );
    }
}

/// Appends a sleek oriented 3D arrow/bolt shaft, tip, fletching, and glowing motion trail.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_projectile(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    proj: &studio_gameplay::DungeonsProjectile,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let dir = proj.vel.normalize_or(Vec3::Z);
    let rot = Quat::from_rotation_arc(Vec3::Z, dir);
    let base = Mat4::from_translation(proj.pos) * Mat4::from_quat(rot);

    let (shaft_col, tip_col, trail_rgb) = if proj.from_player {
        if proj.piercing {
            (
                pack_rgba8(0.32, 0.88, 1.0, 1.0),
                pack_rgba8(0.86, 0.98, 1.0, 1.0),
                [0.34, 0.90, 1.0],
            )
        } else if proj.is_crit {
            (
                pack_rgba8(0.76, 0.54, 0.24, 1.0),
                pack_rgba8(1.0, 0.86, 0.24, 1.0),
                [1.0, 0.78, 0.22],
            )
        } else {
            (
                pack_rgba8(0.66, 0.48, 0.26, 1.0),
                pack_rgba8(0.86, 0.90, 0.94, 1.0),
                [0.95, 0.92, 0.72],
            )
        }
    } else {
        (
            pack_rgba8(0.42, 0.24, 0.24, 1.0),
            pack_rgba8(1.0, 0.28, 0.24, 1.0),
            [1.0, 0.24, 0.20],
        )
    };

    // Arrow shaft
    push_entity_box_uv(
        entity_out,
        base,
        Vec3::new(0.07, 0.07, 0.74),
        cam_pos,
        [white_uv; 6],
        shaft_col,
        FULL_BRIGHT_LIGHT,
    );
    // Arrowhead tip
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.38)),
        Vec3::new(0.14, 0.14, 0.16),
        cam_pos,
        [white_uv; 6],
        tip_col,
        FULL_BRIGHT_LIGHT,
    );
    // Crossed white/colored fletching fins
    let fletch_col = if proj.from_player {
        pack_rgba8(0.96, 0.97, 0.99, 1.0)
    } else {
        pack_rgba8(0.92, 0.30, 0.28, 1.0)
    };
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.30)),
        Vec3::new(0.22, 0.05, 0.20),
        cam_pos,
        [white_uv; 6],
        fletch_col,
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        base * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.30)),
        Vec3::new(0.05, 0.22, 0.20),
        cam_pos,
        [white_uv; 6],
        fletch_col,
        FULL_BRIGHT_LIGHT,
    );

    // Glowing aerodynamic streak trail behind the arrow
    let tail_start = proj.pos - dir * 0.28;
    let tail_end = proj.pos - dir * 1.85;
    let side = dir.cross(Vec3::Y).normalize_or(cam_right) * 0.11;
    let head_c = pack_rgba8(trail_rgb[0], trail_rgb[1], trail_rgb[2], 0.65);
    let tail_c = pack_rgba8(trail_rgb[0], trail_rgb[1], trail_rgb[2], 0.04);
    let [u0, v0, u1, v1] = white_uv;
    for (p, uv, color) in [
        (tail_end - side * 0.3, [u0, v1], tail_c),
        (tail_end + side * 0.3, [u1, v1], tail_c),
        (tail_start + side, [u1, v0], head_c),
        (tail_start - side, [u0, v0], head_c),
    ] {
        additive_out.push(Vertex {
            pos: (p - cam_pos).to_array(),
            uv,
            layer: 0,
            color,
            light: FULL_BRIGHT_LIGHT,
            normal: [0, 127, 0, -127],
            glint_uv: [0.0, 0.0],
        });
    }
    // Tip glint flare
    let s = if proj.is_crit || proj.piercing { 0.22 } else { 0.14 };
    let tip = proj.pos + dir * 0.38;
    push_additive_quad(
        additive_out,
        tip - cam_right * s - cam_up * s,
        tip + cam_right * s - cam_up * s,
        tip + cam_right * s + cam_up * s,
        tip - cam_right * s + cam_up * s,
        cam_pos,
        white_uv,
        pack_rgba8(trail_rgb[0], trail_rgb[1], trail_rgb[2], 0.68),
    );
}

/// Visual styling descriptor derived from the hero's equipped melee weapon.
struct DungeonsMeleeWeaponStyle {
    blade_main: [f32; 3],
    blade_edge: [f32; 3],
    guard_rgb: [f32; 3],
    grip_rgb: [f32; 3],
    pommel_rgb: [f32; 3],
    glint_rgb: [f32; 3],
    blade_len: f32,
    blade_w: f32,
    guard_w: f32,
    is_axe: bool,
    has_glint: bool,
}

fn dungeons_melee_weapon_style(item: &studio_gameplay::DungeonsItem) -> DungeonsMeleeWeaponStyle {
    use studio_gameplay::ItemRarity;

    let lower = item.name.to_ascii_lowercase();
    let is_enchanted = item.enchantments.iter().any(|(_, tier)| *tier > 0);
    let has_glint = is_enchanted || item.rarity != ItemRarity::Common;

    if lower.contains("emerald") || lower.contains("claymore") {
        DungeonsMeleeWeaponStyle {
            blade_main: [0.22, 0.88, 0.54],
            blade_edge: [0.68, 1.0, 0.80],
            guard_rgb: [0.95, 0.78, 0.24],
            grip_rgb: [0.34, 0.20, 0.12],
            pommel_rgb: [0.24, 0.96, 0.56],
            glint_rgb: [0.26, 0.98, 0.60],
            blade_len: 1.28,
            blade_w: 0.21,
            guard_w: 0.44,
            is_axe: false,
            has_glint: true,
        }
    } else if lower.contains("whirlwind") || lower.contains("axe") {
        DungeonsMeleeWeaponStyle {
            blade_main: [1.0, 0.64, 0.18],
            blade_edge: [1.0, 0.94, 0.62],
            guard_rgb: [0.34, 0.30, 0.36],
            grip_rgb: [0.40, 0.24, 0.14],
            pommel_rgb: [0.96, 0.74, 0.22],
            glint_rgb: [1.0, 0.70, 0.22],
            blade_len: 1.22,
            blade_w: 0.26,
            guard_w: 0.32,
            is_axe: true,
            has_glint: true,
        }
    } else if lower.contains("firebrand")
        || lower.contains("ember")
        || lower.contains("flame")
        || item.rarity == ItemRarity::Unique
    {
        DungeonsMeleeWeaponStyle {
            blade_main: [1.0, 0.56, 0.16],
            blade_edge: [1.0, 0.94, 0.58],
            guard_rgb: [0.96, 0.76, 0.22],
            grip_rgb: [0.32, 0.16, 0.12],
            pommel_rgb: [1.0, 0.78, 0.24],
            glint_rgb: [1.0, 0.66, 0.18],
            blade_len: 1.20,
            blade_w: 0.18,
            guard_w: 0.40,
            is_axe: false,
            has_glint: true,
        }
    } else if lower.contains("katana")
        || lower.contains("runed")
        || item.rarity == ItemRarity::Rare
    {
        DungeonsMeleeWeaponStyle {
            blade_main: [0.32, 0.86, 0.98],
            blade_edge: [0.82, 0.99, 1.0],
            guard_rgb: [0.92, 0.78, 0.30],
            grip_rgb: [0.22, 0.24, 0.38],
            pommel_rgb: [0.42, 0.90, 1.0],
            glint_rgb: [0.38, 0.90, 1.0],
            blade_len: 1.15,
            blade_w: 0.145,
            guard_w: 0.34,
            is_axe: false,
            has_glint: true,
        }
    } else {
        // Default / Hero's Sword / Iron Broadsword
        DungeonsMeleeWeaponStyle {
            blade_main: [0.80, 0.86, 0.92],
            blade_edge: [0.96, 0.98, 1.0],
            guard_rgb: [0.94, 0.76, 0.24],
            grip_rgb: [0.40, 0.24, 0.13],
            pommel_rgb: [0.92, 0.74, 0.22],
            glint_rgb: [0.68, 0.86, 1.0],
            blade_len: 1.05,
            blade_w: 0.155,
            guard_w: 0.36,
            is_axe: false,
            has_glint,
        }
    }
}

/// Appends an unmistakable 6-part 3D Minecraft voxel sword (or battleaxe for axe uniques)
/// transformed by `weapon_mat` (origin = hilt grip in hand, `+Z` = blade length, `±Y` = blade width).
/// Returns `(blade_base_world, blade_tip_world)`.
#[allow(clippy::too_many_arguments)]
fn push_dungeons_voxel_sword(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    weapon_mat: Mat4,
    style: &DungeonsMeleeWeaponStyle,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) -> (Vec3, Vec3) {
    let main_col = pack_rgba8(style.blade_main[0], style.blade_main[1], style.blade_main[2], 1.0);
    let edge_col = pack_rgba8(style.blade_edge[0], style.blade_edge[1], style.blade_edge[2], 1.0);
    let guard_col = pack_rgba8(style.guard_rgb[0], style.guard_rgb[1], style.guard_rgb[2], 1.0);
    let grip_col = pack_rgba8(style.grip_rgb[0], style.grip_rgb[1], style.grip_rgb[2], 1.0);
    let pommel_col = pack_rgba8(style.pommel_rgb[0], style.pommel_rgb[1], style.pommel_rgb[2], 1.0);

    // 1. Pommel jewel/cap
    push_entity_box_uv(
        entity_out,
        weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.21)),
        Vec3::new(0.11, 0.12, 0.11),
        cam_pos,
        [white_uv; 6],
        pommel_col,
        FULL_BRIGHT_LIGHT,
    );
    // 2. Leather hilt grip
    push_entity_box_uv(
        entity_out,
        weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.06)),
        Vec3::new(0.075, 0.088, 0.22),
        cam_pos,
        [white_uv; 6],
        grip_col,
        FULL_BRIGHT_LIGHT,
    );

    let blade_start_z = 0.11f32;
    let blade_tip_z = blade_start_z + style.blade_len;

    if style.is_axe {
        // Reinforced battleaxe haft
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, blade_start_z + style.blade_len * 0.42)),
            Vec3::new(0.078, 0.085, style.blade_len * 0.92),
            cam_pos,
            [white_uv; 6],
            guard_col,
            FULL_BRIGHT_LIGHT,
        );
        // Double-bit glowing battleaxe cheeks (±Y)
        let head_z = blade_start_z + style.blade_len * 0.72;
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, head_z)),
            Vec3::new(0.068, style.blade_w * 2.15, 0.34),
            cam_pos,
            [white_uv; 6],
            main_col,
            FULL_BRIGHT_LIGHT,
        );
        // Outer blazing axe bevels
        for side in [-1.0f32, 1.0f32] {
            push_entity_box_uv(
                entity_out,
                weapon_mat * Mat4::from_translation(Vec3::new(0.0, side * style.blade_w * 1.08, head_z + 0.02)),
                Vec3::new(0.052, 0.11, 0.42),
                cam_pos,
                [white_uv; 6],
                edge_col,
                FULL_BRIGHT_LIGHT,
            );
        }
        // Finial spearhead spike
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, blade_tip_z - 0.06)),
            Vec3::new(0.06, 0.12, 0.18),
            cam_pos,
            [white_uv; 6],
            edge_col,
            FULL_BRIGHT_LIGHT,
        );
    } else {
        // 3. Chunky Minecraft crossguard + wing caps
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.065)),
            Vec3::new(0.105, style.guard_w, 0.095),
            cam_pos,
            [white_uv; 6],
            guard_col,
            FULL_BRIGHT_LIGHT,
        );
        for side in [-1.0f32, 1.0f32] {
            push_entity_box_uv(
                entity_out,
                weapon_mat
                    * Mat4::from_translation(Vec3::new(0.0, side * (style.guard_w * 0.50), 0.095)),
                Vec3::new(0.09, 0.085, 0.09),
                cam_pos,
                [white_uv; 6],
                guard_col,
                FULL_BRIGHT_LIGHT,
            );
        }

        // 4. Lower steel blade + crisp central fuller highlight
        let lower_len = style.blade_len * 0.56;
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, blade_start_z + lower_len * 0.5)),
            Vec3::new(0.056, style.blade_w, lower_len),
            cam_pos,
            [white_uv; 6],
            main_col,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, blade_start_z + lower_len * 0.52)),
            Vec3::new(0.066, style.blade_w * 0.36, lower_len * 0.94),
            cam_pos,
            [white_uv; 6],
            edge_col,
            FULL_BRIGHT_LIGHT,
        );

        // 5. Upper tapered blade body
        let upper_len = style.blade_len * 0.28;
        let upper_center_z = blade_start_z + lower_len + upper_len * 0.5;
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, upper_center_z)),
            Vec3::new(0.050, style.blade_w * 0.78, upper_len),
            cam_pos,
            [white_uv; 6],
            edge_col,
            FULL_BRIGHT_LIGHT,
        );

        // 6. Voxel pointed blade tip
        let tip_len = style.blade_len * 0.16;
        let tip_center_z = blade_start_z + lower_len + upper_len + tip_len * 0.5;
        push_entity_box_uv(
            entity_out,
            weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, tip_center_z)),
            Vec3::new(0.044, style.blade_w * 0.44, tip_len),
            cam_pos,
            [white_uv; 6],
            edge_col,
            FULL_BRIGHT_LIGHT,
        );
    }

    let blade_base = weapon_mat.transform_point3(Vec3::new(0.0, 0.0, blade_start_z + 0.06));
    let blade_tip = weapon_mat.transform_point3(Vec3::new(0.0, 0.0, blade_tip_z));

    // Subtle pulsing enchantment / rarity glint aura along the blade
    if style.has_glint {
        let pulse = 0.65 + 0.35 * (time_s * 5.2).sin();
        let blade_dir = (blade_tip - blade_base).normalize_or(Vec3::Z);
        let to_cam = (cam_pos - (blade_base + blade_tip) * 0.5).normalize_or(Vec3::Y);
        let side = blade_dir.cross(to_cam).normalize_or(cam_right) * (style.blade_w * 0.72);
        let g_base = pack_rgba8(style.glint_rgb[0], style.glint_rgb[1], style.glint_rgb[2], 0.14 * pulse);
        let g_tip = pack_rgba8(style.glint_rgb[0], style.glint_rgb[1], style.glint_rgb[2], 0.42 * pulse);
        push_additive_quad_grad(
            additive_out,
            blade_base - side,
            g_base,
            blade_base + side,
            g_base,
            blade_tip + side * 0.65,
            g_tip,
            blade_tip - side * 0.65,
            g_tip,
            cam_pos,
            white_uv,
        );
        let glint_pos = blade_base.lerp(blade_tip, 0.35 + 0.55 * ((time_s * 1.4).fract()));
        push_additive_billboard(
            additive_out,
            glint_pos,
            0.13 * pulse,
            cam_pos,
            cam_right,
            cam_up,
            white_uv,
            pack_rgba8(style.glint_rgb[0], style.glint_rgb[1], style.glint_rgb[2], 0.52 * pulse),
        );
    }

    (blade_base, blade_tip)
}

/// Appends the Hero's animated 3D Minecraft voxel weapon (Sword / Claymore / Axe / Bow),
/// 3-hit melee combo swing smears, Dodge Roll cyan acrobatic dash afterimages & landing dust,
/// and Artifact cast rune flares.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_hero_weapon_and_anim(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    engine: &studio_gameplay::DungeonsEngine,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::{EnchantmentKind, HeroAnimState, ItemRarity};

    let hero_base = Vec3::new(engine.player_pos.x, engine.player_visual_y, engine.player_pos.z);
    let yr = engine.player_yaw_deg.to_radians();
    // Minecraft yaw basis (right-handed Y-up): yaw = 0 faces +Z (South), right = fwd × Y = (-cos, 0, -sin)
    let fwd = Vec3::new(-yr.sin(), 0.0, yr.cos()).normalize_or(Vec3::Z);
    let right = fwd.cross(Vec3::Y).normalize_or(Vec3::NEG_X);
    let p = engine.hero_anim_progress();
    let style = dungeons_melee_weapon_style(&engine.equipped_melee);

    let smoothstep = |t: f32| -> f32 {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let lerp = |a: f32, b: f32, t: f32| -> f32 { a + (b - a) * t };

    match engine.hero_anim {
        HeroAnimState::BowShoot => {
            // ── Curved 3D Voxel Bow in Hero's Left Hand (-right) + Taut String + Nocked Arrow ──
            let bow_center = hero_base - right * 0.34 + Vec3::Y * 1.18 + fwd * 0.56;
            let bow_mat = Mat4::from_translation(bow_center) * Mat4::from_rotation_y(-yr);

            let (wood_rgb, tip_rgb, glow_rgb) = match engine.equipped_ranged.rarity {
                ItemRarity::Unique => ([0.52, 0.24, 0.16], [1.0, 0.78, 0.24], [1.0, 0.72, 0.24]),
                ItemRarity::Rare => ([0.44, 0.30, 0.20], [0.38, 0.90, 1.0], [0.36, 0.90, 1.0]),
                ItemRarity::Common => ([0.62, 0.42, 0.22], [0.82, 0.68, 0.44], [0.95, 0.92, 0.68]),
            };
            let wood_col = pack_rgba8(wood_rgb[0], wood_rgb[1], wood_rgb[2], 1.0);
            let grip_col = pack_rgba8(0.28, 0.18, 0.11, 1.0);
            let tip_col = pack_rgba8(tip_rgb[0], tip_rgb[1], tip_rgb[2], 1.0);

            let draw = if p < 0.35 {
                let u = (p / 0.35).clamp(0.0, 1.0);
                1.0 - (1.0 - u).powi(2)
            } else {
                0.0
            };
            let snap_u = if p >= 0.35 {
                ((p - 0.35) / 0.65).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let string_vib = if p >= 0.35 {
                (snap_u * 28.0).sin() * (1.0 - snap_u) * 0.065
            } else {
                0.0
            };
            let flex = draw * 0.08;

            // Central leather grip
            push_entity_box_uv(
                entity_out,
                bow_mat,
                Vec3::new(0.08, 0.24, 0.095),
                cam_pos,
                [white_uv; 6],
                grip_col,
                FULL_BRIGHT_LIGHT,
            );
            // Upper & lower curved wooden limbs
            for side in [1.0f32, -1.0f32] {
                push_entity_box_uv(
                    entity_out,
                    bow_mat
                        * Mat4::from_translation(Vec3::new(0.0, side * 0.28, -0.065 - flex * 0.5))
                        * Mat4::from_rotation_x(side * (0.40 + draw * 0.14)),
                    Vec3::new(0.072, 0.34, 0.082),
                    cam_pos,
                    [white_uv; 6],
                    wood_col,
                    FULL_BRIGHT_LIGHT,
                );
                // Angled recurve bow tips
                push_entity_box_uv(
                    entity_out,
                    bow_mat
                        * Mat4::from_translation(Vec3::new(0.0, side * 0.51, -0.20 - flex))
                        * Mat4::from_rotation_x(side * (0.76 + draw * 0.18)),
                    Vec3::new(0.062, 0.24, 0.072),
                    cam_pos,
                    [white_uv; 6],
                    tip_col,
                    FULL_BRIGHT_LIGHT,
                );
            }

            // Taut bowstring (upper_tip -> nock -> lower_tip)
            let upper_tip = bow_mat.transform_point3(Vec3::new(0.0, 0.59, -0.27 - flex * 1.2));
            let lower_tip = bow_mat.transform_point3(Vec3::new(0.0, -0.59, -0.27 - flex * 1.2));
            let pull_z = if p < 0.35 {
                -0.27 - draw * 0.44
            } else {
                -0.27 + string_vib
            };
            let nock = bow_mat.transform_point3(Vec3::new(0.0, 0.0, pull_z));
            let string_argb = pack_argb8(0.95, 0.94, 0.86, 0.94);
            push_line(debug_lines, upper_tip, nock, cam_pos, string_argb, 2.0);
            push_line(debug_lines, nock, lower_tip, cam_pos, string_argb, 2.0);

            if p < 0.35 {
                // Glowing nocked arrow pulling smoothly back
                let arrow_len = 0.78f32;
                let arrow_center_z = pull_z + arrow_len * 0.5;
                push_entity_box_uv(
                    entity_out,
                    bow_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, arrow_center_z)),
                    Vec3::new(0.058, 0.058, arrow_len),
                    cam_pos,
                    [white_uv; 6],
                    pack_rgba8(0.68, 0.48, 0.24, 1.0),
                    FULL_BRIGHT_LIGHT,
                );
                // Glowing arrowhead
                let head_z = pull_z + arrow_len;
                push_entity_box_uv(
                    entity_out,
                    bow_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, head_z)),
                    Vec3::new(0.12, 0.12, 0.15),
                    cam_pos,
                    [white_uv; 6],
                    pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], 1.0),
                    FULL_BRIGHT_LIGHT,
                );
                // White fletching
                push_entity_box_uv(
                    entity_out,
                    bow_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, pull_z + 0.08)),
                    Vec3::new(0.16, 0.05, 0.16),
                    cam_pos,
                    [white_uv; 6],
                    pack_rgba8(0.96, 0.97, 1.0, 1.0),
                    FULL_BRIGHT_LIGHT,
                );
                // Charging glint on arrowhead
                let head_world = bow_mat.transform_point3(Vec3::new(0.0, 0.0, head_z + 0.06));
                push_additive_billboard(
                    additive_out,
                    head_world,
                    0.18 + 0.14 * draw,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], 0.45 + 0.42 * draw),
                );
            } else {
                // Bright release glint spark on snap release (p >= 0.35)
                let rel_fade = (1.0 - (snap_u * 1.35).min(1.0)).powf(0.65);
                if rel_fade > 0.03 {
                    let release_pt = bow_center + fwd * 0.20;
                    push_additive_billboard(
                        additive_out,
                        release_pt,
                        0.46 * (1.0 - snap_u * 0.35),
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(1.0, 0.97, 0.84, rel_fade * 0.92),
                    );
                    let spark_argb = pack_argb8(glow_rgb[0], glow_rgb[1], glow_rgb[2], rel_fade);
                    for (sx, sy) in [(1.0f32, 0.7f32), (-1.0, 0.7), (0.85, -0.75), (-0.85, -0.75)] {
                        let d = (right * sx + Vec3::Y * sy + fwd * 0.5).normalize_or(fwd);
                        push_line(
                            debug_lines,
                            release_pt + d * (0.08 + snap_u * 0.18),
                            release_pt + d * (0.34 + snap_u * 0.42),
                            cam_pos,
                            spark_argb,
                            2.2,
                        );
                    }
                }
            }

            // Keep melee sword neatly slung diagonally across hero's back while shooting
            let back_pos = hero_base - fwd * 0.24 + Vec3::Y * 1.08 + right * 0.14;
            let back_mat = Mat4::from_translation(back_pos)
                * Mat4::from_rotation_y(-yr)
                * Mat4::from_rotation_x(-2.15)
                * Mat4::from_rotation_z(0.55);
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                back_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }

        HeroAnimState::DodgeRoll => {
            // ── 3 Fading Translucent Cyan-White Acrobatic Dash Rings & Streak Ribbons ──
            let roll_dir = engine.roll_dir.normalize_or(fwd);
            let roll_back = -roll_dir;
            let roll_right = roll_dir.cross(Vec3::Y).normalize_or(right);

            for (idx, dist) in [0.45f32, 0.95, 1.50].into_iter().enumerate() {
                let ring_fade = ((1.0 - idx as f32 * 0.26) * (1.0 - p * 0.48)).clamp(0.05, 0.85);
                let ring_center = hero_base + Vec3::Y * (0.84 - idx as f32 * 0.08) + roll_back * dist;
                let r_out = 0.64 - idx as f32 * 0.10;
                let r_in = (r_out - 0.14).max(0.16);
                let segs = 16usize;
                let col_in = pack_rgba8(0.36, 0.90, 1.0, ring_fade * 0.14);
                let col_out = pack_rgba8(0.84, 0.98, 1.0, ring_fade * 0.72);
                let line_argb = pack_argb8(0.62, 0.95, 1.0, ring_fade * 0.92);

                for i in 0..segs {
                    let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    let radial0 = roll_right * a0.cos() + Vec3::Y * a0.sin();
                    let radial1 = roll_right * a1.cos() + Vec3::Y * a1.sin();
                    let p_in0 = ring_center + radial0 * r_in;
                    let p_in1 = ring_center + radial1 * r_in;
                    let p_out0 = ring_center + radial0 * r_out;
                    let p_out1 = ring_center + radial1 * r_out;
                    push_additive_quad_grad(
                        additive_out,
                        p_in0,
                        col_in,
                        p_in1,
                        col_in,
                        p_out1,
                        col_out,
                        p_out0,
                        col_out,
                        cam_pos,
                        white_uv,
                    );
                    push_line(debug_lines, p_out0, p_out1, cam_pos, line_argb, 2.0);
                }
            }

            // 3 aerodynamic cyan-white dash streak ribbons streaming behind the hero
            let streak_fade = (1.0 - p * 0.55).clamp(0.08, 0.90);
            let head_c = pack_rgba8(0.88, 0.99, 1.0, streak_fade * 0.76);
            let tail_c = pack_rgba8(0.28, 0.86, 1.0, 0.03);
            let streak_argb = pack_argb8(0.68, 0.96, 1.0, streak_fade * 0.85);
            for (y_off, side_off, len) in [
                (0.46f32, -0.34f32, 1.65f32),
                (0.88, 0.0, 1.95),
                (1.24, 0.34, 1.55),
            ] {
                let s_head = hero_base + Vec3::Y * y_off + roll_right * side_off + roll_back * 0.15;
                let s_tail = s_head + roll_back * len;
                let to_cam = (cam_pos - s_head).normalize_or(Vec3::Y);
                let ribbon_perp = roll_dir.cross(to_cam).normalize_or(Vec3::Y) * 0.085;
                push_additive_quad_grad(
                    additive_out,
                    s_tail - ribbon_perp * 0.25,
                    tail_c,
                    s_tail + ribbon_perp * 0.25,
                    tail_c,
                    s_head + ribbon_perp,
                    head_c,
                    s_head - ribbon_perp,
                    head_c,
                    cam_pos,
                    white_uv,
                );
                push_line(debug_lines, s_head, s_tail, cam_pos, streak_argb, 1.9);
            }

            // Subtle ground landing dust ring when p > 0.72
            if p > 0.72 {
                let land_u = ((p - 0.72) / 0.28).clamp(0.0, 1.0);
                let land_fade = (1.0 - land_u).powf(0.68);
                let r_out = 0.36 + land_u * 0.92;
                let r_in = (r_out * 0.58).max(0.14);
                let y_dust = hero_base.y + 0.06;
                let segs = 20usize;
                let dust_in = pack_rgba8(0.76, 0.92, 0.96, land_fade * 0.10);
                let dust_out = pack_rgba8(0.88, 0.95, 0.98, land_fade * 0.52);
                let dust_argb = pack_argb8(0.84, 0.94, 0.98, land_fade * 0.74);
                for i in 0..segs {
                    let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
                    let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
                    let gi0 = Vec3::new(hero_base.x + d0.x * r_in, y_dust, hero_base.z + d0.z * r_in);
                    let gi1 = Vec3::new(hero_base.x + d1.x * r_in, y_dust, hero_base.z + d1.z * r_in);
                    let go0 = Vec3::new(hero_base.x + d0.x * r_out, y_dust, hero_base.z + d0.z * r_out);
                    let go1 = Vec3::new(hero_base.x + d1.x * r_out, y_dust, hero_base.z + d1.z * r_out);
                    push_additive_quad_grad(
                        additive_out,
                        gi0,
                        dust_in,
                        gi1,
                        dust_in,
                        go1,
                        dust_out,
                        go0,
                        dust_out,
                        cam_pos,
                        white_uv,
                    );
                    push_line(debug_lines, go0, go1, cam_pos, dust_argb, 1.8);
                }
            }

            // Keep sword tucked tight along the hero's right side during roll
            let tuck_pos = hero_base + right * 0.34 + Vec3::Y * 0.68 - fwd * 0.10;
            let tuck_mat = Mat4::from_translation(tuck_pos)
                * Mat4::from_rotation_y(-(yr + 0.32))
                * Mat4::from_rotation_x(0.68 + (p * std::f32::consts::PI).sin() * 0.45)
                * Mat4::from_rotation_z(0.25);
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                tuck_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }

        HeroAnimState::MeleeCombo1 => {
            // ── Hit 1: Forehand Diagonal Cleave (Windup -> Explosive R-to-L Sweep -> Recovery) ──
            let (yaw_off, pitch_off, roll_off, reach_boost, y_boost, swing_glow) = if p < 0.18 {
                let u = smoothstep(p / 0.18);
                (
                    lerp(0.20, 1.35, u),
                    lerp(-0.62, -0.55, u),
                    lerp(0.08, 0.38, u),
                    -0.12 * u,
                    0.22 * u,
                    0.0,
                )
            } else if p < 0.68 {
                let u = ((p - 0.18) / 0.50).clamp(0.0, 1.0);
                let s = 1.0 - (1.0 - u).powf(2.4);
                (
                    lerp(1.35, -1.55, s),
                    lerp(-0.55, 0.42, s),
                    0.46,
                    0.28 * (u * std::f32::consts::PI).sin(),
                    lerp(0.22, -0.06, s),
                    (u * std::f32::consts::PI).sin(),
                )
            } else {
                let u = smoothstep((p - 0.68) / 0.32);
                (
                    lerp(-1.55, 0.12, u),
                    lerp(0.42, -0.62, u),
                    lerp(0.46, 0.08, u),
                    0.0,
                    lerp(-0.06, 0.0, u),
                    0.0,
                )
            };

            let eff_yr = yr + yaw_off;
            let swing_fwd = Vec3::new(-eff_yr.sin(), 0.0, eff_yr.cos()).normalize_or(fwd);
            let hand_pos = hero_base
                + Vec3::Y * (1.00 + y_boost)
                + swing_fwd * (0.44 + reach_boost)
                + right * 0.12;
            let weapon_mat = Mat4::from_translation(hand_pos)
                * Mat4::from_rotation_y(-eff_yr)
                * Mat4::from_rotation_x(pitch_off)
                * Mat4::from_rotation_z(roll_off);
            let (blade_base, blade_tip) = push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                weapon_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );

            // Gleaming steel-cyan-white additive motion blade flare & sparkling tip
            if swing_glow > 0.06 {
                let lag_yr = eff_yr + 0.52;
                let lag_fwd = Vec3::new(-lag_yr.sin(), 0.0, lag_yr.cos()).normalize_or(fwd);
                let lag_pos = hero_base + Vec3::Y * (1.00 + y_boost + 0.12) + lag_fwd * 0.44 + right * 0.12;
                let lag_mat = Mat4::from_translation(lag_pos)
                    * Mat4::from_rotation_y(-lag_yr)
                    * Mat4::from_rotation_x(pitch_off - 0.18)
                    * Mat4::from_rotation_z(roll_off);
                let prev_base = lag_mat.transform_point3(Vec3::new(0.0, 0.0, 0.17));
                let prev_tip = lag_mat.transform_point3(Vec3::new(0.0, 0.0, 0.11 + style.blade_len));

                let lead_c = pack_rgba8(0.92, 0.99, 1.0, (swing_glow * 0.82).min(0.92));
                let trail_c = pack_rgba8(0.36, 0.86, 1.0, 0.04);
                push_additive_quad_grad(
                    additive_out,
                    prev_base,
                    trail_c,
                    blade_base,
                    pack_rgba8(0.46, 0.90, 1.0, swing_glow * 0.45),
                    blade_tip,
                    lead_c,
                    prev_tip,
                    trail_c,
                    cam_pos,
                    white_uv,
                );
                push_additive_billboard(
                    additive_out,
                    blade_tip,
                    0.34 * swing_glow,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.95, 0.99, 1.0, (swing_glow * 0.95).min(1.0)),
                );
                push_line(
                    debug_lines,
                    blade_tip,
                    prev_tip,
                    cam_pos,
                    pack_argb8(0.76, 0.96, 1.0, swing_glow * 0.92),
                    2.6,
                );
            }
        }

        HeroAnimState::MeleeCombo2 => {
            // ── Hit 2: Backhand Reverse Cleave (Coil Left -> Explosive L-to-R Sweep -> Recovery) ──
            let (yaw_off, pitch_off, roll_off, reach_boost, y_boost, swing_glow) = if p < 0.15 {
                let u = smoothstep(p / 0.15);
                (
                    lerp(-0.40, -1.50, u),
                    lerp(0.0, 0.35, u),
                    lerp(-0.10, -0.48, u),
                    -0.10 * u,
                    -0.08 * u,
                    0.0,
                )
            } else if p < 0.68 {
                let u = ((p - 0.15) / 0.53).clamp(0.0, 1.0);
                let s = 1.0 - (1.0 - u).powf(2.35);
                (
                    lerp(-1.50, 1.55, s),
                    lerp(0.35, -0.45, s),
                    -0.50,
                    0.30 * (u * std::f32::consts::PI).sin(),
                    lerp(-0.08, 0.20, s),
                    (u * std::f32::consts::PI).sin(),
                )
            } else {
                let u = smoothstep((p - 0.68) / 0.32);
                (
                    lerp(1.55, 0.12, u),
                    lerp(-0.45, -0.62, u),
                    lerp(-0.50, 0.08, u),
                    0.0,
                    lerp(0.20, 0.0, u),
                    0.0,
                )
            };

            let eff_yr = yr + yaw_off;
            let swing_fwd = Vec3::new(-eff_yr.sin(), 0.0, eff_yr.cos()).normalize_or(fwd);
            let hand_pos = hero_base
                + Vec3::Y * (1.00 + y_boost)
                + swing_fwd * (0.45 + reach_boost)
                + right * 0.10;
            let weapon_mat = Mat4::from_translation(hand_pos)
                * Mat4::from_rotation_y(-eff_yr)
                * Mat4::from_rotation_x(pitch_off)
                * Mat4::from_rotation_z(roll_off);
            let (blade_base, blade_tip) = push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                weapon_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );

            // Warm golden-cyan glowing blade motion flare & sparkling tip
            if swing_glow > 0.06 {
                let lag_yr = eff_yr - 0.54;
                let lag_fwd = Vec3::new(-lag_yr.sin(), 0.0, lag_yr.cos()).normalize_or(fwd);
                let lag_pos = hero_base + Vec3::Y * (1.00 + y_boost - 0.10) + lag_fwd * 0.44 + right * 0.10;
                let lag_mat = Mat4::from_translation(lag_pos)
                    * Mat4::from_rotation_y(-lag_yr)
                    * Mat4::from_rotation_x(pitch_off + 0.16)
                    * Mat4::from_rotation_z(roll_off);
                let prev_base = lag_mat.transform_point3(Vec3::new(0.0, 0.0, 0.17));
                let prev_tip = lag_mat.transform_point3(Vec3::new(0.0, 0.0, 0.11 + style.blade_len));

                let lead_c = pack_rgba8(1.0, 0.94, 0.64, (swing_glow * 0.88).min(0.95));
                let trail_c = pack_rgba8(0.45, 0.88, 1.0, 0.05);
                push_additive_quad_grad(
                    additive_out,
                    blade_base,
                    pack_rgba8(1.0, 0.72, 0.24, swing_glow * 0.48),
                    prev_base,
                    trail_c,
                    prev_tip,
                    trail_c,
                    blade_tip,
                    lead_c,
                    cam_pos,
                    white_uv,
                );
                push_additive_billboard(
                    additive_out,
                    blade_tip,
                    0.38 * swing_glow,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.92, 0.58, (swing_glow * 0.95).min(1.0)),
                );
                push_line(
                    debug_lines,
                    blade_tip,
                    prev_tip,
                    cam_pos,
                    pack_argb8(1.0, 0.84, 0.34, swing_glow * 0.95),
                    2.8,
                );
            }
        }

        HeroAnimState::MeleeCombo3Spin => {
            // ── Hit 3: Heavy 360° Whirlwind Finisher (Overhead Windup -> 360° Spin -> Slam Settle) ──
            let swirling = engine.equipped_melee.enchantment_tier(EnchantmentKind::Swirling) > 0;
            let (vortex_rgb, core_rgb) = if swirling {
                ([0.38, 0.88, 1.0], [0.92, 0.68, 1.0])
            } else {
                ([1.0, 0.56, 0.16], [1.0, 0.94, 0.62])
            };

            let (yaw_off, pitch_off, roll_off, reach_ext, y_off, spin_active, spin_u) = if p < 0.16 {
                let u = smoothstep(p / 0.16);
                (
                    lerp(0.15, 0.55, u),
                    lerp(-0.62, -1.24, u),
                    lerp(0.08, 0.35, u),
                    0.06 * u,
                    0.38 * u,
                    false,
                    0.0,
                )
            } else if p < 0.85 {
                let u = ((p - 0.16) / 0.69).clamp(0.0, 1.0);
                (
                    u * std::f32::consts::TAU,
                    0.04,
                    1.48,
                    0.42,
                    0.04,
                    true,
                    u,
                )
            } else {
                let u = smoothstep((p - 0.85) / 0.15);
                let slam_dip = (u * std::f32::consts::PI).sin() * 0.14;
                (
                    lerp(std::f32::consts::TAU, std::f32::consts::TAU + 0.12, u),
                    lerp(0.18 + slam_dip, -0.62, u),
                    lerp(1.48, 0.08, u),
                    lerp(0.42, 0.0, u),
                    -slam_dip,
                    false,
                    1.0,
                )
            };

            let eff_yr = yr + yaw_off;
            let spin_fwd = Vec3::new(-eff_yr.sin(), 0.0, eff_yr.cos()).normalize_or(fwd);
            let hand_pos = if spin_active {
                hero_base + Vec3::Y * (1.02 + y_off) + spin_fwd * (0.48 + reach_ext)
            } else {
                hero_base
                    + Vec3::Y * (0.98 + y_off)
                    + spin_fwd * (0.34 + reach_ext)
                    + right * 0.24
            };
            let weapon_mat = Mat4::from_translation(hand_pos)
                * Mat4::from_rotation_y(-eff_yr)
                * Mat4::from_rotation_x(pitch_off)
                * Mat4::from_rotation_z(roll_off);
            let (_blade_base, blade_tip) = push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                weapon_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );

            if !spin_active && p < 0.16 {
                // Overhead windup charge flare
                let charge = (p / 0.16).clamp(0.0, 1.0);
                push_additive_billboard(
                    additive_out,
                    blade_tip,
                    0.22 + 0.26 * charge,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], 0.40 + 0.50 * charge),
                );
            } else if spin_active {
                // Glowing energy vortex ring + 6-segment spinning blade tip ribbon trail
                let spin_fade = (1.0 - spin_u * 0.28).clamp(0.35, 1.0);
                let trail_segs = 6usize;
                let trail_arc = 1.45f32;
                let r_tip = 0.48 + reach_ext + 0.11 + style.blade_len;
                let r_mid = 0.48 + reach_ext + 0.25;
                let y_vortex = hero_base.y + 1.02;

                for i in 0..trail_segs {
                    let f0 = i as f32 / trail_segs as f32;
                    let f1 = (i + 1) as f32 / trail_segs as f32;
                    let a0 = eff_yr - trail_arc * f0;
                    let a1 = eff_yr - trail_arc * f1;
                    let d0 = Vec3::new(-a0.sin(), 0.0, a0.cos());
                    let d1 = Vec3::new(-a1.sin(), 0.0, a1.cos());
                    let c0 = pack_rgba8(
                        core_rgb[0],
                        core_rgb[1],
                        core_rgb[2],
                        (1.0 - f0) * 0.82 * spin_fade,
                    );
                    let c1 = pack_rgba8(
                        vortex_rgb[0],
                        vortex_rgb[1],
                        vortex_rgb[2],
                        (1.0 - f1) * 0.65 * spin_fade,
                    );
                    let p_in0 = Vec3::new(hero_base.x + d0.x * r_mid, y_vortex, hero_base.z + d0.z * r_mid);
                    let p_in1 = Vec3::new(hero_base.x + d1.x * r_mid, y_vortex, hero_base.z + d1.z * r_mid);
                    let p_out0 = Vec3::new(hero_base.x + d0.x * r_tip, y_vortex, hero_base.z + d0.z * r_tip);
                    let p_out1 = Vec3::new(hero_base.x + d1.x * r_tip, y_vortex, hero_base.z + d1.z * r_tip);
                    push_additive_quad_grad(
                        additive_out,
                        p_in0,
                        pack_rgba8(vortex_rgb[0], vortex_rgb[1], vortex_rgb[2], (1.0 - f0) * 0.22),
                        p_in1,
                        pack_rgba8(vortex_rgb[0], vortex_rgb[1], vortex_rgb[2], (1.0 - f1) * 0.16),
                        p_out1,
                        c1,
                        p_out0,
                        c0,
                        cam_pos,
                        white_uv,
                    );
                    push_line(
                        debug_lines,
                        p_out0,
                        p_out1,
                        cam_pos,
                        pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], (1.0 - f0) * 0.94),
                        2.8,
                    );
                }

                // Glowing waist energy vortex halo ring around hero
                let ring_segs = 20usize;
                let rv_out = 1.25 + 0.35 * (spin_u * std::f32::consts::PI).sin();
                let rv_in = rv_out * 0.72;
                let ring_col = pack_rgba8(vortex_rgb[0], vortex_rgb[1], vortex_rgb[2], 0.42 * spin_fade);
                let ring_line = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], 0.72 * spin_fade);
                for i in 0..ring_segs {
                    let a0 = eff_yr + (i as f32 / ring_segs as f32) * std::f32::consts::TAU;
                    let a1 = eff_yr + ((i + 1) as f32 / ring_segs as f32) * std::f32::consts::TAU;
                    let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
                    let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
                    let gi0 = Vec3::new(hero_base.x + d0.x * rv_in, y_vortex - 0.12, hero_base.z + d0.z * rv_in);
                    let gi1 = Vec3::new(hero_base.x + d1.x * rv_in, y_vortex - 0.12, hero_base.z + d1.z * rv_in);
                    let go0 = Vec3::new(hero_base.x + d0.x * rv_out, y_vortex - 0.12, hero_base.z + d0.z * rv_out);
                    let go1 = Vec3::new(hero_base.x + d1.x * rv_out, y_vortex - 0.12, hero_base.z + d1.z * rv_out);
                    push_additive_quad(additive_out, gi0, gi1, go1, go0, cam_pos, white_uv, ring_col);
                    push_line(debug_lines, go0, go1, cam_pos, ring_line, 1.9);
                }

                // Blazing spinning tip star flare
                push_additive_billboard(
                    additive_out,
                    blade_tip,
                    0.46 * spin_fade,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], 0.96),
                );
            }
        }

        HeroAnimState::CastArtifact => {
            // ── Raises Weapon Skyward + Pulsing Golden-Violet Rune Flare Above Hero ──
            let lift = (p * std::f32::consts::PI).sin();
            let hand_pos = hero_base + right * 0.36 + Vec3::Y * (1.06 + lift * 0.46) + fwd * 0.26;
            let weapon_mat = Mat4::from_translation(hand_pos)
                * Mat4::from_rotation_y(-(yr + 0.18))
                * Mat4::from_rotation_x(-0.62 - lift * 0.72)
                * Mat4::from_rotation_z(0.10);
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                weapon_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );

            let fade = (1.0 - p * 0.65) * lift.max(0.25);
            let rune_center = hero_base + Vec3::Y * (2.32 + 0.22 * lift);
            let rune_r = 0.46 + 0.42 * p;
            let segs = 16usize;
            let gold_argb = pack_argb8(1.0, 0.84, 0.28, fade);
            let violet_argb = pack_argb8(0.76, 0.42, 1.0, fade * 0.92);
            let ring_col = pack_rgba8(0.84, 0.54, 1.0, fade * 0.48);

            for i in 0..segs {
                let a0 = time_s * 3.5 + (i as f32 / segs as f32) * std::f32::consts::TAU;
                let a1 = time_s * 3.5 + ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
                let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
                let ri = rune_r * 0.76;
                push_additive_quad(
                    additive_out,
                    rune_center + d0 * ri,
                    rune_center + d1 * ri,
                    rune_center + d1 * rune_r,
                    rune_center + d0 * rune_r,
                    cam_pos,
                    white_uv,
                    ring_col,
                );
                push_line(
                    debug_lines,
                    rune_center + d0 * rune_r,
                    rune_center + d1 * rune_r,
                    cam_pos,
                    violet_argb,
                    2.2,
                );
            }
            // Rotating inner golden rune diamond
            let mut pts = [Vec3::ZERO; 4];
            for (k, slot) in pts.iter_mut().enumerate() {
                let a = -time_s * 4.5 + k as f32 * std::f32::consts::FRAC_PI_2;
                *slot = rune_center + Vec3::new(a.cos(), 0.0, a.sin()) * (rune_r * 0.85);
            }
            for k in 0..4 {
                push_line(debug_lines, pts[k], pts[(k + 1) % 4], cam_pos, gold_argb, 2.4);
            }
            push_additive_billboard(
                additive_out,
                rune_center,
                0.52 * (0.65 + 0.35 * lift),
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(1.0, 0.82, 0.42, fade * 0.75),
            );
        }

        HeroAnimState::Idle | HeroAnimState::Run | HeroAnimState::Hurt => {
            // ── Guard Stance (Idle breathing bob / Run 11 rad/s martial stride / Hurt recoil) ──
            let base_hand = hero_base + right * 0.42 + Vec3::Y * 0.92 + fwd * 0.28;
            let (hand_pos, yaw_off, pitch_off, roll_off) = match engine.hero_anim {
                HeroAnimState::Idle => {
                    let bob = (time_s * 2.6).sin() * 0.045;
                    let sway = (time_s * 2.6 - 0.5).sin() * 0.045;
                    (
                        base_hand + Vec3::Y * bob,
                        0.12 + sway * 0.5,
                        -0.62 + sway,
                        0.08,
                    )
                }
                HeroAnimState::Run => {
                    let stride = (time_s * 11.0).sin();
                    let bounce = stride.abs() * 0.055;
                    (
                        base_hand + fwd * (stride * 0.18) + Vec3::Y * bounce,
                        0.22 - stride * 0.16,
                        -0.48 + stride * 0.24,
                        0.12 + stride * 0.08,
                    )
                }
                HeroAnimState::Hurt => {
                    let recoil = (p * std::f32::consts::PI).sin();
                    (
                        base_hand - fwd * (0.14 * recoil) - right * (0.12 * recoil) + Vec3::Y * (0.10 * recoil),
                        -0.55 * recoil,
                        -0.62 - 0.35 * recoil,
                        -0.25 * recoil,
                    )
                }
                _ => (base_hand, 0.12, -0.62, 0.08),
            };

            let weapon_mat = Mat4::from_translation(hand_pos)
                * Mat4::from_rotation_y(-(yr + yaw_off))
                * Mat4::from_rotation_x(pitch_off)
                * Mat4::from_rotation_z(roll_off);
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                weapon_mat,
                &style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }
    }
}

/// Maps a Minecraft 64x64 [`studio_rigging::skin::BoxFaceUvs`] layout into Horizon's live entity
/// atlas sprite rect `[su0, sv0, su1, sv1]`.
#[inline]
fn map_mc_box_face_uvs(
    box_uv: studio_rigging::skin::BoxFaceUvs,
    skin_rect: [f32; 4],
) -> [[f32; 4]; 6] {
    let du = skin_rect[2] - skin_rect[0];
    let dv = skin_rect[3] - skin_rect[1];
    box_uv.faces.map(|[pu0, pv0, pu1, pv1]| {
        [
            skin_rect[0] + (pu0 / 64.0) * du,
            skin_rect[1] + (pv0 / 64.0) * dv,
            skin_rect[0] + (pu1 / 64.0) * du,
            skin_rect[1] + (pv1 / 64.0) * dv,
        ]
    })
}

/// Maps a Minecraft 64x64 [`SkinPart`] face UV layout into Horizon's live entity atlas sprite
/// rect `[su0, sv0, su1, sv1]`.
#[inline]
fn map_mc_skin_face_uvs(part: SkinPart, skin_rect: [f32; 4]) -> [[f32; 4]; 6] {
    map_mc_box_face_uvs(part.face_uvs(), skin_rect)
}

/// Clean stylized fallback palette used when `skin_uv_rect` is `None`.
struct DungeonsHeroFallbackPalette {
    skin: [f32; 3],
    hair: [f32; 3],
    tunic: [f32; 3],
    arms: [f32; 3],
    pants: [f32; 3],
    eyes: [f32; 3],
}

fn dungeons_hero_fallback_palette(skin_lower: &str) -> DungeonsHeroFallbackPalette {
    match skin_lower {
        "kai" => DungeonsHeroFallbackPalette {
            skin: [0.88, 0.72, 0.56],
            hair: [0.46, 0.24, 0.12],
            tunic: [0.76, 0.24, 0.22],
            arms: [0.70, 0.22, 0.20],
            pants: [0.24, 0.26, 0.34],
            eyes: [0.20, 0.44, 0.78],
        },
        "steve" => DungeonsHeroFallbackPalette {
            skin: [0.82, 0.63, 0.48],
            hair: [0.26, 0.16, 0.10],
            tunic: [0.16, 0.62, 0.68],
            arms: [0.16, 0.58, 0.64],
            pants: [0.24, 0.24, 0.54],
            eyes: [0.22, 0.24, 0.58],
        },
        "alex" => DungeonsHeroFallbackPalette {
            skin: [0.92, 0.76, 0.62],
            hair: [0.74, 0.34, 0.14],
            tunic: [0.34, 0.58, 0.24],
            arms: [0.36, 0.56, 0.24],
            pants: [0.34, 0.24, 0.16],
            eyes: [0.22, 0.56, 0.26],
        },
        "ari" => DungeonsHeroFallbackPalette {
            skin: [0.84, 0.64, 0.48],
            hair: [0.56, 0.18, 0.14],
            tunic: [0.84, 0.38, 0.16],
            arms: [0.72, 0.30, 0.16],
            pants: [0.28, 0.18, 0.18],
            eyes: [0.92, 0.52, 0.16],
        },
        "noor" => DungeonsHeroFallbackPalette {
            skin: [0.64, 0.44, 0.32],
            hair: [0.16, 0.12, 0.14],
            tunic: [0.24, 0.20, 0.36],
            arms: [0.22, 0.18, 0.32],
            pants: [0.16, 0.14, 0.24],
            eyes: [0.68, 0.38, 0.96],
        },
        "sunny" => DungeonsHeroFallbackPalette {
            skin: [0.86, 0.68, 0.52],
            hair: [0.34, 0.22, 0.14],
            tunic: [0.30, 0.52, 0.28],
            arms: [0.56, 0.58, 0.62],
            pants: [0.26, 0.22, 0.18],
            eyes: [0.24, 0.48, 0.36],
        },
        "zuri" => DungeonsHeroFallbackPalette {
            skin: [0.50, 0.32, 0.22],
            hair: [0.14, 0.10, 0.08],
            tunic: [0.84, 0.78, 0.66],
            arms: [0.76, 0.24, 0.26],
            pants: [0.30, 0.24, 0.22],
            eyes: [0.86, 0.66, 0.22],
        },
        "makena" => DungeonsHeroFallbackPalette {
            skin: [0.46, 0.30, 0.20],
            hair: [0.12, 0.10, 0.12],
            tunic: [0.86, 0.62, 0.20],
            arms: [0.74, 0.52, 0.18],
            pants: [0.24, 0.22, 0.28],
            eyes: [0.34, 0.86, 0.98],
        },
        "efe" => DungeonsHeroFallbackPalette {
            skin: [0.76, 0.58, 0.44],
            hair: [0.26, 0.14, 0.38],
            tunic: [0.44, 0.22, 0.66],
            arms: [0.38, 0.20, 0.58],
            pants: [0.20, 0.16, 0.32],
            eyes: [0.36, 0.94, 1.0],
        },
        _ => DungeonsHeroFallbackPalette {
            skin: [0.86, 0.68, 0.54],
            hair: [0.32, 0.20, 0.12],
            tunic: [0.26, 0.56, 0.64],
            arms: [0.24, 0.52, 0.60],
            pants: [0.24, 0.24, 0.40],
            eyes: [0.20, 0.40, 0.74],
        },
    }
}

/// Complete articulated skeletal pose angles for the Minecraft Dungeons Hero rig.
#[derive(Clone, Copy, Default)]
struct ArticulatedHeroPose {
    root_y_offset: f32,
    effective_yaw_rad: f32,
    root_pitch: f32,
    root_roll: f32,
    torso_yaw: f32,
    torso_pitch: f32,
    torso_roll: f32,
    head_yaw: f32,
    head_pitch: f32,
    head_roll: f32,
    r_arm_yaw: f32,
    r_arm_pitch: f32,
    r_arm_roll: f32,
    l_arm_yaw: f32,
    l_arm_pitch: f32,
    l_arm_roll: f32,
    r_leg_pitch: f32,
    l_leg_pitch: f32,
    r_knee_bend: f32,
    l_knee_bend: f32,
    wrist_pitch: f32,
    wrist_roll: f32,
}

/// Computed hierarchical bone world transforms for the articulated MC 26.3 hero rig.
struct ArticulatedHeroBones {
    root_mat: Mat4,
    torso_mat: Mat4,
    head_mat: Mat4,
    right_shoulder_mat: Mat4,
    left_shoulder_mat: Mat4,
    right_hand_mat: Mat4,
    left_hand_mat: Mat4,
    right_leg_mat: Mat4,
    left_leg_mat: Mat4,
}

/// Evaluates the rigid Minecraft 26.3 bone hierarchy from `hero_world_pos` and `pose`.
fn compute_articulated_hero_bones(
    hero_world_pos: Vec3,
    pose: &ArticulatedHeroPose,
    px: f32,
) -> ArticulatedHeroBones {
    let pelvis_y = 12.0 * px;
    // Pivot somersault root_pitch/root_roll around torso center so DodgeRoll never clips the floor
    let body_pivot_y = 14.0 * px;
    let tilt_mat = if pose.root_pitch.abs() > 1e-4 || pose.root_roll.abs() > 1e-4 {
        Mat4::from_translation(Vec3::Y * body_pivot_y)
            * Mat4::from_rotation_x(pose.root_pitch)
            * Mat4::from_rotation_z(pose.root_roll)
            * Mat4::from_translation(Vec3::Y * -body_pivot_y)
    } else {
        Mat4::IDENTITY
    };
    let root_mat = Mat4::from_translation(hero_world_pos + Vec3::Y * pose.root_y_offset)
        * Mat4::from_rotation_y(-pose.effective_yaw_rad)
        * tilt_mat;

    let torso_mat = root_mat
        * Mat4::from_translation(Vec3::new(0.0, pelvis_y, 0.0))
        * Mat4::from_rotation_y(pose.torso_yaw)
        * Mat4::from_rotation_x(pose.torso_pitch)
        * Mat4::from_rotation_z(pose.torso_roll);

    let head_mat = torso_mat
        * Mat4::from_translation(Vec3::new(0.0, 12.0 * px, 0.0))
        * Mat4::from_rotation_y(pose.head_yaw)
        * Mat4::from_rotation_x(pose.head_pitch)
        * Mat4::from_rotation_z(pose.head_roll);

    let right_shoulder_mat = torso_mat
        * Mat4::from_translation(Vec3::new(-6.0 * px, 10.0 * px, 0.0))
        * Mat4::from_rotation_y(pose.r_arm_yaw)
        * Mat4::from_rotation_x(pose.r_arm_pitch)
        * Mat4::from_rotation_z(pose.r_arm_roll);

    let left_shoulder_mat = torso_mat
        * Mat4::from_translation(Vec3::new(6.0 * px, 10.0 * px, 0.0))
        * Mat4::from_rotation_y(pose.l_arm_yaw)
        * Mat4::from_rotation_x(pose.l_arm_pitch)
        * Mat4::from_rotation_z(pose.l_arm_roll);

    let right_hand_mat = right_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -9.2 * px, 1.5 * px));
    let left_hand_mat = left_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -9.2 * px, 1.5 * px));

    let right_leg_mat = root_mat
        * Mat4::from_translation(Vec3::new(-2.0 * px, pelvis_y, 0.0))
        * Mat4::from_rotation_x(pose.r_leg_pitch);
    let left_leg_mat = root_mat
        * Mat4::from_translation(Vec3::new(2.0 * px, pelvis_y, 0.0))
        * Mat4::from_rotation_x(pose.l_leg_pitch);

    ArticulatedHeroBones {
        root_mat,
        torso_mat,
        head_mat,
        right_shoulder_mat,
        left_shoulder_mat,
        right_hand_mat,
        left_hand_mat,
        right_leg_mat,
        left_leg_mat,
    }
}

/// Evaluates the deterministic combat & locomotion pose for `!in_campfire_glade` at progress `p`.
fn eval_dungeons_hero_combat_pose(
    anim: studio_gameplay::HeroAnimState,
    p: f32,
    hero_yaw_rad: f32,
    horiz_speed: f32,
    time_s: f32,
) -> ArticulatedHeroPose {
    use studio_gameplay::HeroAnimState;

    let smoothstep = |t: f32| -> f32 {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let lerp = |a: f32, b: f32, t: f32| -> f32 { a + (b - a) * t };

    let mut pose = ArticulatedHeroPose {
        effective_yaw_rad: hero_yaw_rad,
        ..Default::default()
    };

    match anim {
        HeroAnimState::Idle => {
            let breath = (time_s * 2.4).sin();
            pose.torso_pitch = 0.025 + breath * 0.025;
            pose.head_yaw = (time_s * 0.85).sin() * 0.08;
            pose.head_pitch = breath * 0.02;
            pose.r_arm_pitch = -0.22 + breath * 0.04;
            pose.r_arm_roll = -0.08;
            pose.l_arm_pitch = -0.06 - breath * 0.03;
            pose.l_arm_roll = 0.08;
            pose.wrist_pitch = -0.22;
        }
        HeroAnimState::Run => {
            let amp = (horiz_speed / 6.5).clamp(0.25, 1.0);
            let s = (time_s * 11.5).sin();
            pose.root_y_offset = (time_s * 23.0).cos().abs() * 0.045 * amp;
            pose.r_leg_pitch = s * 0.78 * amp;
            pose.l_leg_pitch = -pose.r_leg_pitch;
            pose.l_arm_pitch = s * 0.72 * amp;
            pose.l_arm_roll = 0.10;
            pose.r_arm_pitch = -s * 0.55 * amp - 0.25;
            pose.r_arm_roll = -0.14;
            pose.torso_pitch = 0.14 * amp;
            pose.torso_yaw = -s * 0.09 * amp;
            pose.head_pitch = -0.08 * amp;
            pose.wrist_pitch = -0.18 + s * 0.10 * amp;
        }
        HeroAnimState::MeleeCombo1 => {
            if p < 0.18 {
                let u = smoothstep(p / 0.18);
                pose.torso_yaw = lerp(0.0, -0.55, u);
                pose.torso_pitch = lerp(0.03, -0.08, u);
                pose.r_arm_pitch = lerp(-0.22, -1.95, u);
                pose.r_arm_yaw = lerp(0.0, -0.60, u);
                pose.r_arm_roll = lerp(-0.08, -0.55, u);
                pose.wrist_pitch = lerp(-0.20, 0.25, u);
                pose.wrist_roll = lerp(0.0, -0.35, u);
                pose.l_arm_pitch = lerp(-0.08, -0.52, u);
                pose.l_arm_roll = lerp(0.08, 0.30, u);
                pose.r_leg_pitch = 0.18 * u;
                pose.l_leg_pitch = -0.18 * u;
            } else if p < 0.68 {
                let u = ((p - 0.18) / 0.50).clamp(0.0, 1.0);
                let s = 1.0 - (1.0 - u).powf(2.4);
                pose.torso_yaw = lerp(-0.55, 0.62, s);
                pose.torso_pitch = lerp(-0.08, 0.22, s);
                pose.r_arm_pitch = lerp(-1.95, -0.35, s);
                pose.r_arm_yaw = lerp(-0.60, 0.85, s);
                pose.r_arm_roll = lerp(-0.55, 0.42, s);
                pose.wrist_pitch = lerp(0.25, 0.64, s);
                pose.wrist_roll = lerp(-0.35, 0.52, s);
                pose.l_arm_pitch = lerp(-0.52, 0.46, s);
                pose.l_arm_roll = 0.28;
                pose.r_leg_pitch = lerp(0.18, -0.26, s);
                pose.l_leg_pitch = lerp(-0.18, 0.24, s);
            } else {
                let u = smoothstep((p - 0.68) / 0.32);
                pose.torso_yaw = lerp(0.62, 0.0, u);
                pose.torso_pitch = lerp(0.22, 0.025, u);
                pose.r_arm_pitch = lerp(-0.35, -0.22, u);
                pose.r_arm_yaw = lerp(0.85, 0.0, u);
                pose.r_arm_roll = lerp(0.42, -0.08, u);
                pose.wrist_pitch = lerp(0.64, -0.22, u);
                pose.wrist_roll = lerp(0.52, 0.0, u);
                pose.l_arm_pitch = lerp(0.46, -0.06, u);
                pose.l_arm_roll = lerp(0.28, 0.08, u);
                pose.r_leg_pitch = lerp(-0.26, 0.0, u);
                pose.l_leg_pitch = lerp(0.24, 0.0, u);
            }
            pose.head_yaw = -pose.torso_yaw * 0.55;
        }
        HeroAnimState::MeleeCombo2 => {
            if p < 0.15 {
                let u = smoothstep(p / 0.15);
                pose.torso_yaw = lerp(0.28, 0.66, u);
                pose.torso_pitch = lerp(0.12, 0.16, u);
                pose.r_arm_pitch = lerp(-0.38, -0.55, u);
                pose.r_arm_yaw = lerp(0.48, 0.90, u);
                pose.r_arm_roll = lerp(0.18, 0.48, u);
                pose.wrist_pitch = lerp(0.35, 0.68, u);
                pose.wrist_roll = -0.52;
                pose.l_arm_pitch = lerp(0.20, 0.42, u);
                pose.l_arm_roll = 0.24;
                pose.r_leg_pitch = -0.22 * u;
                pose.l_leg_pitch = 0.22 * u;
            } else if p < 0.68 {
                let u = ((p - 0.15) / 0.53).clamp(0.0, 1.0);
                let s = 1.0 - (1.0 - u).powf(2.35);
                pose.torso_yaw = lerp(0.66, -0.62, s);
                pose.torso_pitch = lerp(0.16, 0.04, s);
                pose.r_arm_pitch = lerp(-0.55, -1.45, s);
                pose.r_arm_yaw = lerp(0.90, -0.95, s);
                pose.r_arm_roll = lerp(0.48, -0.58, s);
                pose.wrist_pitch = lerp(0.68, 0.85, s);
                pose.wrist_roll = lerp(-0.52, 0.48, s);
                pose.l_arm_pitch = lerp(0.42, -0.45, s);
                pose.l_arm_roll = 0.26;
                pose.r_leg_pitch = lerp(-0.22, 0.22, s);
                pose.l_leg_pitch = lerp(0.22, -0.22, s);
            } else {
                let u = smoothstep((p - 0.68) / 0.32);
                pose.torso_yaw = lerp(-0.62, 0.0, u);
                pose.torso_pitch = lerp(0.04, 0.025, u);
                pose.r_arm_pitch = lerp(-1.45, -0.22, u);
                pose.r_arm_yaw = lerp(-0.95, 0.0, u);
                pose.r_arm_roll = lerp(-0.58, -0.08, u);
                pose.wrist_pitch = lerp(0.85, -0.22, u);
                pose.wrist_roll = lerp(0.48, 0.0, u);
                pose.l_arm_pitch = lerp(-0.45, -0.06, u);
                pose.l_arm_roll = lerp(0.26, 0.08, u);
                pose.r_leg_pitch = lerp(0.22, 0.0, u);
                pose.l_leg_pitch = lerp(-0.22, 0.0, u);
            }
            pose.head_yaw = -pose.torso_yaw * 0.55;
        }
        HeroAnimState::MeleeCombo3Spin => {
            if p < 0.16 {
                let u = smoothstep(p / 0.16);
                pose.torso_yaw = lerp(0.0, -0.44, u);
                pose.torso_pitch = lerp(0.03, -0.06, u);
                pose.r_arm_pitch = lerp(-0.25, -1.78, u);
                pose.r_arm_yaw = lerp(0.0, -0.42, u);
                pose.r_arm_roll = lerp(-0.08, -0.68, u);
                pose.wrist_pitch = lerp(-0.18, 0.92, u);
                pose.wrist_roll = lerp(0.0, std::f32::consts::FRAC_PI_2, u);
                pose.l_arm_pitch = lerp(-0.08, -1.05, u);
                pose.l_arm_roll = lerp(0.08, 0.58, u);
                pose.r_leg_pitch = -0.24 * u;
                pose.l_leg_pitch = 0.24 * u;
            } else if p < 0.86 {
                let u = ((p - 0.16) / 0.70).clamp(0.0, 1.0);
                pose.effective_yaw_rad += u * std::f32::consts::TAU;
                pose.torso_pitch = 0.12;
                pose.r_arm_pitch = -1.52;
                pose.r_arm_roll = -0.85;
                pose.wrist_pitch = 1.32;
                pose.wrist_roll = std::f32::consts::FRAC_PI_2;
                pose.l_arm_pitch = -1.25;
                pose.l_arm_roll = 0.72;
                pose.r_leg_pitch = -0.28;
                pose.l_leg_pitch = 0.28;
            } else {
                let u = smoothstep((p - 0.86) / 0.14);
                pose.effective_yaw_rad += std::f32::consts::TAU;
                pose.torso_pitch = lerp(0.12, 0.025, u);
                pose.r_arm_pitch = lerp(-1.52, -0.22, u);
                pose.r_arm_roll = lerp(-0.85, -0.08, u);
                pose.wrist_pitch = lerp(1.32, -0.22, u);
                pose.wrist_roll = lerp(std::f32::consts::FRAC_PI_2, 0.0, u);
                pose.l_arm_pitch = lerp(-1.25, -0.06, u);
                pose.l_arm_roll = lerp(0.72, 0.08, u);
                pose.r_leg_pitch = lerp(-0.28, 0.0, u);
                pose.l_leg_pitch = lerp(0.28, 0.0, u);
            }
        }
        HeroAnimState::BowShoot => {
            pose.torso_yaw = -0.35;
            pose.head_yaw = 0.35;
            pose.l_arm_pitch = -1.52;
            pose.l_arm_yaw = 0.22;
            pose.r_leg_pitch = -0.14;
            pose.l_leg_pitch = 0.16;
            if p < 0.36 {
                let u = (p / 0.36).clamp(0.0, 1.0);
                let draw = 1.0 - (1.0 - u).powi(2);
                pose.r_arm_pitch = -1.48;
                pose.r_arm_yaw = lerp(0.92, 1.22, draw);
                pose.r_arm_roll = -0.06 * draw;
            } else {
                let snap_u = smoothstep((p - 0.36) / 0.64);
                pose.r_arm_pitch = lerp(-1.48, -1.02, snap_u);
                pose.r_arm_yaw = lerp(0.58, 0.12, snap_u);
                pose.r_arm_roll = lerp(-0.32, -0.10, snap_u);
            }
        }
        HeroAnimState::DodgeRoll => {
            let tuck = (p * std::f32::consts::PI).sin();
            pose.root_pitch = p * std::f32::consts::TAU;
            pose.root_y_offset = tuck * 0.25;
            pose.torso_pitch = 0.42 * tuck;
            pose.head_pitch = 0.55 * tuck;
            pose.r_arm_pitch = -1.15 * tuck - 0.18;
            pose.r_arm_roll = -0.16 * tuck - 0.06;
            pose.l_arm_pitch = -1.15 * tuck;
            pose.l_arm_roll = 0.16 * tuck + 0.06;
            pose.r_leg_pitch = -1.05 * tuck;
            pose.l_leg_pitch = -0.92 * tuck;
            pose.wrist_pitch = -0.35;
        }
        HeroAnimState::CastArtifact => {
            let lift = (p * std::f32::consts::PI).sin();
            pose.r_arm_pitch = lerp(-0.28, -2.55, lift);
            pose.r_arm_roll = -0.26 * lift - 0.08;
            pose.l_arm_pitch = lerp(-0.14, -2.45, lift);
            pose.l_arm_roll = 0.26 * lift + 0.08;
            pose.torso_pitch = -0.14 * lift;
            pose.head_pitch = -0.24 * lift;
            pose.wrist_pitch = lerp(-0.20, 0.92, lift);
        }
        HeroAnimState::Hurt => {
            let recoil = (p * std::f32::consts::PI).sin();
            pose.torso_pitch = -0.28 * recoil;
            pose.head_pitch = -0.22 * recoil;
            pose.r_arm_pitch = -0.22 - 0.55 * recoil;
            pose.r_arm_roll = -0.08 - 0.35 * recoil;
            pose.l_arm_pitch = -0.45 * recoil;
            pose.l_arm_roll = 0.08 + 0.35 * recoil;
            pose.wrist_pitch = -0.25;
        }
    }

    pose
}

/// Appends a 3D Curved Voxel Bow rigidly anchored at `bow_mat` (origin = leather grip in left fist,
/// `+Y/-Y` = curved wooden limbs, `+Z` = arrow aim direction), with taut bowstring (`upper_tip ->
/// nock -> lower_tip`), optional glowing nocked arrow, and release snap spark.
#[allow(clippy::too_many_arguments)]
fn push_dungeons_curved_bow(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    bow_mat: Mat4,
    rarity: studio_gameplay::ItemRarity,
    draw: f32,
    draw_hand_world: Option<Vec3>,
    show_arrow: bool,
    release_u: Option<f32>,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::ItemRarity;

    let (wood_rgb, tip_rgb, glow_rgb) = match rarity {
        ItemRarity::Unique => ([0.52, 0.24, 0.16], [1.0, 0.78, 0.24], [1.0, 0.72, 0.24]),
        ItemRarity::Rare => ([0.44, 0.30, 0.20], [0.38, 0.90, 1.0], [0.36, 0.90, 1.0]),
        ItemRarity::Common => ([0.62, 0.42, 0.22], [0.82, 0.68, 0.44], [0.95, 0.92, 0.68]),
    };
    let flex = draw.clamp(0.0, 1.0) * 0.08;

    // Central leather grip locked right inside the hero's left fist
    push_shaded_voxel_box(
        entity_out,
        bow_mat,
        Vec3::new(0.08, 0.24, 0.095),
        cam_pos,
        white_uv,
        [0.28, 0.18, 0.11],
        1.0,
    );
    // Upper & lower curved wooden limbs + recurve tips
    for side in [1.0f32, -1.0f32] {
        push_shaded_voxel_box(
            entity_out,
            bow_mat
                * Mat4::from_translation(Vec3::new(0.0, side * 0.27, -0.065 - flex * 0.5))
                * Mat4::from_rotation_x(side * (0.40 + draw * 0.14)),
            Vec3::new(0.072, 0.32, 0.082),
            cam_pos,
            white_uv,
            wood_rgb,
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            bow_mat
                * Mat4::from_translation(Vec3::new(0.0, side * 0.49, -0.19 - flex))
                * Mat4::from_rotation_x(side * (0.76 + draw * 0.18)),
            Vec3::new(0.062, 0.22, 0.072),
            cam_pos,
            white_uv,
            tip_rgb,
            1.0,
        );
    }

    // Taut bowstring (upper_tip -> right_hand_nock -> lower_tip)
    let upper_tip = bow_mat.transform_point3(Vec3::new(0.0, 0.56, -0.25 - flex * 1.2));
    let lower_tip = bow_mat.transform_point3(Vec3::new(0.0, -0.56, -0.25 - flex * 1.2));
    let nock = if show_arrow {
        let local_nock = bow_mat.transform_point3(Vec3::new(0.0, 0.0, -0.25 - draw * 0.40));
        if let Some(hand_pos) = draw_hand_world {
            local_nock.lerp(hand_pos, 0.65)
        } else {
            local_nock
        }
    } else if let Some(su) = release_u {
        let vib = (su * 28.0).sin() * (1.0 - su) * 0.065;
        bow_mat.transform_point3(Vec3::new(0.0, 0.0, -0.25 + vib))
    } else {
        bow_mat.transform_point3(Vec3::new(0.0, 0.0, -0.25))
    };
    let string_argb = pack_argb8(0.95, 0.94, 0.86, 0.95);
    push_line(debug_lines, upper_tip, nock, cam_pos, string_argb, 2.0);
    push_line(debug_lines, nock, lower_tip, cam_pos, string_argb, 2.0);

    if show_arrow {
        let bow_rest = bow_mat.transform_point3(Vec3::new(0.0, 0.03, 0.04));
        let aim_fwd = (bow_rest - nock)
            .normalize_or(bow_mat.z_axis.truncate().normalize_or(Vec3::Z));
        let arrow_rot = Quat::from_rotation_arc(Vec3::Z, aim_fwd);
        let arrow_len = 0.78f32;
        let arrow_base = Mat4::from_translation(nock) * Mat4::from_quat(arrow_rot);

        // Wooden arrow shaft
        push_entity_box_uv(
            entity_out,
            arrow_base * Mat4::from_translation(Vec3::new(0.0, 0.0, arrow_len * 0.5)),
            Vec3::new(0.056, 0.056, arrow_len),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.68, 0.48, 0.24, 1.0),
            FULL_BRIGHT_LIGHT,
        );
        // Glowing arrowhead tip
        push_entity_box_uv(
            entity_out,
            arrow_base * Mat4::from_translation(Vec3::new(0.0, 0.0, arrow_len)),
            Vec3::new(0.115, 0.115, 0.145),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], 1.0),
            FULL_BRIGHT_LIGHT,
        );
        // Crisp white fletching
        push_entity_box_uv(
            entity_out,
            arrow_base * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.08)),
            Vec3::new(0.15, 0.05, 0.15),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(0.96, 0.97, 1.0, 1.0),
            FULL_BRIGHT_LIGHT,
        );
        // Charging glint on arrowhead
        let head_world = arrow_base.transform_point3(Vec3::new(0.0, 0.0, arrow_len + 0.05));
        push_additive_billboard(
            additive_out,
            head_world,
            0.16 + 0.14 * draw,
            cam_pos,
            cam_right,
            cam_up,
            white_uv,
            pack_rgba8(glow_rgb[0], glow_rgb[1], glow_rgb[2], 0.42 + 0.44 * draw),
        );
    } else if let Some(snap_u) = release_u {
        let rel_fade = (1.0 - (snap_u * 1.35).min(1.0)).powf(0.65);
        if rel_fade > 0.03 {
            let fwd = bow_mat.z_axis.truncate().normalize_or(Vec3::Z);
            let right = bow_mat.x_axis.truncate().normalize_or(Vec3::X);
            let release_pt = bow_mat.transform_point3(Vec3::new(0.0, 0.0, 0.18));
            push_additive_billboard(
                additive_out,
                release_pt,
                0.44 * (1.0 - snap_u * 0.35),
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(1.0, 0.97, 0.84, rel_fade * 0.92),
            );
            let spark_argb = pack_argb8(glow_rgb[0], glow_rgb[1], glow_rgb[2], rel_fade);
            for (sx, sy) in [(1.0f32, 0.7f32), (-1.0, 0.7), (0.85, -0.75), (-0.85, -0.75)] {
                let d = (right * sx + Vec3::Y * sy + fwd * 0.5).normalize_or(fwd);
                push_line(
                    debug_lines,
                    release_pt + d * (0.08 + snap_u * 0.18),
                    release_pt + d * (0.34 + snap_u * 0.42),
                    cam_pos,
                    spark_argb,
                    2.2,
                );
            }
        }
    }
}

/// Appends a gleaming dark-obsidian & violet-edged Shadow Dagger rigidly parented to `dagger_mat`.
#[allow(clippy::too_many_arguments)]
fn push_dungeons_shadow_dagger(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    dagger_mat: Mat4,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    // Pommel jewel
    push_shaded_voxel_box(
        entity_out,
        dagger_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.15)),
        Vec3::new(0.085, 0.09, 0.085),
        cam_pos,
        white_uv,
        [0.68, 0.30, 1.0],
        1.0,
    );
    // Wrapped shadow grip
    push_shaded_voxel_box(
        entity_out,
        dagger_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.04)),
        Vec3::new(0.065, 0.075, 0.17),
        cam_pos,
        white_uv,
        [0.18, 0.14, 0.22],
        1.0,
    );
    // Swept crossguard
    push_shaded_voxel_box(
        entity_out,
        dagger_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.055)),
        Vec3::new(0.09, 0.24, 0.07),
        cam_pos,
        white_uv,
        [0.42, 0.24, 0.58],
        1.0,
    );
    // Dark obsidian dagger blade & glowing violet edge spine
    push_shaded_voxel_box(
        entity_out,
        dagger_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.28)),
        Vec3::new(0.046, 0.125, 0.38),
        cam_pos,
        white_uv,
        [0.16, 0.12, 0.24],
        1.0,
    );
    push_entity_box_uv(
        entity_out,
        dagger_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.30)),
        Vec3::new(0.054, 0.055, 0.36),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.76, 0.36, 1.0, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        dagger_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.53)),
        Vec3::new(0.040, 0.070, 0.14),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.86, 0.56, 1.0, 1.0),
        FULL_BRIGHT_LIGHT,
    );

    // Dark-violet edge shimmer ribbon + tip sparkle
    let base = dagger_mat.transform_point3(Vec3::new(0.0, 0.0, 0.10));
    let tip = dagger_mat.transform_point3(Vec3::new(0.0, 0.0, 0.60));
    let pulse = 0.68 + 0.32 * (time_s * 5.6).sin();
    let dir = (tip - base).normalize_or(Vec3::Z);
    let side = dir
        .cross((cam_pos - tip).normalize_or(Vec3::Y))
        .normalize_or(cam_right)
        * 0.085;
    push_additive_quad_grad(
        additive_out,
        base - side,
        pack_rgba8(0.42, 0.16, 0.84, 0.18 * pulse),
        base + side,
        pack_rgba8(0.42, 0.16, 0.84, 0.18 * pulse),
        tip + side * 0.55,
        pack_rgba8(0.82, 0.44, 1.0, 0.60 * pulse),
        tip - side * 0.55,
        pack_rgba8(0.82, 0.44, 1.0, 0.60 * pulse),
        cam_pos,
        white_uv,
    );
    push_additive_billboard(
        additive_out,
        tip,
        0.13 * pulse,
        cam_pos,
        cam_right,
        cam_up,
        white_uv,
        pack_rgba8(0.86, 0.52, 1.0, 0.72 * pulse),
    );
}

/// Appends Makena's gleaming electric Lightning Rod rigidly parented to `rod_mat` and returns
/// the world-space spire tip position for crackling electric arcs.
#[allow(clippy::too_many_arguments)]
fn push_dungeons_lightning_rod(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    rod_mat: Mat4,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) -> Vec3 {
    // Butt cap & leather-bound forged bronze shaft
    push_shaded_voxel_box(
        entity_out,
        rod_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.22)),
        Vec3::new(0.10, 0.10, 0.10),
        cam_pos,
        white_uv,
        [0.92, 0.72, 0.24],
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        rod_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.28)),
        Vec3::new(0.072, 0.072, 0.96),
        cam_pos,
        white_uv,
        [0.54, 0.34, 0.20],
        1.0,
    );
    // Copper-gold conducting rings along the rod
    for z in [0.16f32, 0.52, 0.74] {
        push_shaded_voxel_box(
            entity_out,
            rod_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, z)),
            Vec3::new(0.12, 0.12, 0.065),
            cam_pos,
            white_uv,
            [0.95, 0.76, 0.26],
            1.0,
        );
    }
    // Glowing cyan storm crystal cage & pointed lightning spire tip
    let pulse = 0.76 + 0.24 * (time_s * 9.0).sin();
    push_entity_box_uv(
        entity_out,
        rod_mat
            * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.92))
            * Mat4::from_rotation_z(time_s * 3.0),
        Vec3::new(0.16, 0.16, 0.22),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.42, 0.95, 1.0, 1.0),
        FULL_BRIGHT_LIGHT,
    );
    push_entity_box_uv(
        entity_out,
        rod_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 1.12)),
        Vec3::new(0.075, 0.075, 0.22),
        cam_pos,
        [white_uv; 6],
        pack_rgba8(0.92, 0.99, 1.0, 1.0),
        FULL_BRIGHT_LIGHT,
    );

    let tip = rod_mat.transform_point3(Vec3::new(0.0, 0.0, 1.24));
    push_additive_billboard(
        additive_out,
        tip,
        0.30 * pulse,
        cam_pos,
        cam_right,
        cam_up,
        white_uv,
        pack_rgba8(0.68, 0.97, 1.0, 0.88 * pulse),
    );
    tip
}

/// Appends the 3 fading cyan-white acrobatic dash rings, speed ribbons & ground landing dust ring
/// for `HeroAnimState::DodgeRoll`.
#[allow(clippy::too_many_arguments)]
fn push_dungeons_dodge_roll_vfx(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    hero_world_pos: Vec3,
    roll_dir: Vec3,
    p: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let dir = roll_dir.normalize_or(Vec3::Z);
    let roll_back = -dir;
    let roll_right = dir.cross(Vec3::Y).normalize_or(Vec3::NEG_X);

    // 3 fading cyan-white acrobatic dash rings trailing behind -engine.roll_dir
    for (idx, dist) in [0.45f32, 0.95, 1.50].into_iter().enumerate() {
        let ring_fade = ((1.0 - idx as f32 * 0.26) * (1.0 - p * 0.48)).clamp(0.05, 0.85);
        let ring_center = hero_world_pos + Vec3::Y * (0.84 - idx as f32 * 0.08) + roll_back * dist;
        let r_out = 0.64 - idx as f32 * 0.10;
        let r_in = (r_out - 0.14).max(0.16);
        let segs = 16usize;
        let col_in = pack_rgba8(0.36, 0.90, 1.0, ring_fade * 0.14);
        let col_out = pack_rgba8(0.84, 0.98, 1.0, ring_fade * 0.72);
        let line_argb = pack_argb8(0.62, 0.95, 1.0, ring_fade * 0.92);

        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            let radial0 = roll_right * a0.cos() + Vec3::Y * a0.sin();
            let radial1 = roll_right * a1.cos() + Vec3::Y * a1.sin();
            let p_in0 = ring_center + radial0 * r_in;
            let p_in1 = ring_center + radial1 * r_in;
            let p_out0 = ring_center + radial0 * r_out;
            let p_out1 = ring_center + radial1 * r_out;
            push_additive_quad_grad(
                additive_out,
                p_in0,
                col_in,
                p_in1,
                col_in,
                p_out1,
                col_out,
                p_out0,
                col_out,
                cam_pos,
                white_uv,
            );
            push_line(debug_lines, p_out0, p_out1, cam_pos, line_argb, 2.0);
        }
    }

    // 3 aerodynamic cyan-white dash streak ribbons
    let streak_fade = (1.0 - p * 0.55).clamp(0.08, 0.90);
    let head_c = pack_rgba8(0.88, 0.99, 1.0, streak_fade * 0.76);
    let tail_c = pack_rgba8(0.28, 0.86, 1.0, 0.03);
    let streak_argb = pack_argb8(0.68, 0.96, 1.0, streak_fade * 0.85);
    for (y_off, side_off, len) in [
        (0.46f32, -0.34f32, 1.65f32),
        (0.88, 0.0, 1.95),
        (1.24, 0.34, 1.55),
    ] {
        let s_head = hero_world_pos + Vec3::Y * y_off + roll_right * side_off + roll_back * 0.15;
        let s_tail = s_head + roll_back * len;
        let to_cam = (cam_pos - s_head).normalize_or(Vec3::Y);
        let ribbon_perp = dir.cross(to_cam).normalize_or(Vec3::Y) * 0.085;
        push_additive_quad_grad(
            additive_out,
            s_tail - ribbon_perp * 0.25,
            tail_c,
            s_tail + ribbon_perp * 0.25,
            tail_c,
            s_head + ribbon_perp,
            head_c,
            s_head - ribbon_perp,
            head_c,
            cam_pos,
            white_uv,
        );
        push_line(debug_lines, s_head, s_tail, cam_pos, streak_argb, 1.9);
    }

    // Ground landing dust ring for p > 0.72
    if p > 0.72 {
        let land_u = ((p - 0.72) / 0.28).clamp(0.0, 1.0);
        let land_fade = (1.0 - land_u).powf(0.68);
        let r_out = 0.36 + land_u * 0.92;
        let r_in = (r_out * 0.58).max(0.14);
        let y_dust = hero_world_pos.y + 0.06;
        let segs = 20usize;
        let dust_in = pack_rgba8(0.76, 0.92, 0.96, land_fade * 0.10);
        let dust_out = pack_rgba8(0.88, 0.95, 0.98, land_fade * 0.52);
        let dust_argb = pack_argb8(0.84, 0.94, 0.98, land_fade * 0.74);
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
            let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
            let gi0 = Vec3::new(hero_world_pos.x + d0.x * r_in, y_dust, hero_world_pos.z + d0.z * r_in);
            let gi1 = Vec3::new(hero_world_pos.x + d1.x * r_in, y_dust, hero_world_pos.z + d1.z * r_in);
            let go0 = Vec3::new(hero_world_pos.x + d0.x * r_out, y_dust, hero_world_pos.z + d0.z * r_out);
            let go1 = Vec3::new(hero_world_pos.x + d1.x * r_out, y_dust, hero_world_pos.z + d1.z * r_out);
            push_additive_quad_grad(
                additive_out,
                gi0,
                dust_in,
                gi1,
                dust_in,
                go1,
                dust_out,
                go0,
                dust_out,
                cam_pos,
                white_uv,
            );
            push_line(debug_lines, go0, go1, cam_pos, dust_argb, 1.8);
        }
    }
}

/// Appends the glowing golden-violet overhead rune halo pulse for `HeroAnimState::CastArtifact`.
#[allow(clippy::too_many_arguments)]
fn push_dungeons_artifact_cast_vfx(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    hero_world_pos: Vec3,
    p: f32,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let lift = (p * std::f32::consts::PI).sin();
    let fade = (1.0 - p * 0.65) * lift.max(0.25);
    let rune_center = hero_world_pos + Vec3::Y * (2.32 + 0.24 * lift);
    let rune_r = 0.46 + 0.42 * p;
    let segs = 16usize;
    let gold_argb = pack_argb8(1.0, 0.84, 0.28, fade);
    let violet_argb = pack_argb8(0.76, 0.42, 1.0, fade * 0.92);
    let ring_col = pack_rgba8(0.84, 0.54, 1.0, fade * 0.48);

    for i in 0..segs {
        let a0 = time_s * 3.5 + (i as f32 / segs as f32) * std::f32::consts::TAU;
        let a1 = time_s * 3.5 + ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
        let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
        let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
        let ri = rune_r * 0.76;
        push_additive_quad(
            additive_out,
            rune_center + d0 * ri,
            rune_center + d1 * ri,
            rune_center + d1 * rune_r,
            rune_center + d0 * rune_r,
            cam_pos,
            white_uv,
            ring_col,
        );
        push_line(
            debug_lines,
            rune_center + d0 * rune_r,
            rune_center + d1 * rune_r,
            cam_pos,
            violet_argb,
            2.2,
        );
    }
    let mut pts = [Vec3::ZERO; 4];
    for (k, slot) in pts.iter_mut().enumerate() {
        let a = -time_s * 4.5 + k as f32 * std::f32::consts::FRAC_PI_2;
        *slot = rune_center + Vec3::new(a.cos(), 0.0, a.sin()) * (rune_r * 0.85);
    }
    for k in 0..4 {
        push_line(debug_lines, pts[k], pts[(k + 1) % 4], cam_pos, gold_argb, 2.4);
    }
    push_additive_billboard(
        additive_out,
        rune_center,
        0.52 * (0.65 + 0.35 * lift),
        cam_pos,
        cam_right,
        cam_up,
        white_uv,
        pack_rgba8(1.0, 0.82, 0.42, fade * 0.75),
    );
}

/// Appends the full textured, articulated Minecraft 26.3 Hero rig with rigidly bone-parented
/// 3D weapons (zero floating!) across all combat/locomotion states AND 9 distinct live Dark
/// Forest Glade campfire animations for `kai`, `steve`, `alex`, `ari`, `noor`, `sunny`,
/// `zuri`, `makena`, and `efe`.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_articulated_hero(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    engine: &studio_gameplay::DungeonsEngine,
    hero_world_pos: Vec3,
    hero_yaw_deg: f32,
    in_campfire_glade: bool,
    skin_uv_rect: Option<[f32; 4]>,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::{EnchantmentKind, HeroAnimState};

    let px = 0.058_f32;
    let base_yaw_rad = hero_yaw_deg.to_radians();
    let skin_lower = engine.config.hero_skin.to_ascii_lowercase();
    let p = engine.hero_anim_progress();
    let horiz_speed = Vec3::new(engine.player_vel.x, 0.0, engine.player_vel.z).length();
    let equipped_style = dungeons_melee_weapon_style(&engine.equipped_melee);

    let smoothstep = |t: f32| -> f32 {
        let x = t.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };

    // ── 1. Evaluate Articulated Pose (Glade 9-Hero Showcase vs. Live Combat/Locomotion) ──
    let mut alex_draw = 0.0f32;
    let pose = if in_campfire_glade {
        let mut gp = ArticulatedHeroPose {
            effective_yaw_rad: base_yaw_rad,
            ..Default::default()
        };

        // Snappy spin-in + celebratory hop when cycling heroes in the Dark Forest Glade!
        if engine.hero_switch_anim > 0.001 {
            let sw = engine.hero_switch_anim.clamp(0.0, 1.0);
            gp.effective_yaw_rad += sw * sw * engine.hero_switch_dir * 1.4;
            gp.root_y_offset += (sw * std::f32::consts::PI).sin() * 0.22;
        }

        match skin_lower.as_str() {
            "kai" => {
                // 1. Kai: Broadsword Flourish — raises gleaming broadsword cleanly across chest/upward
                let cyc = (time_s * 1.55).sin();
                let lift = cyc * 0.5 + 0.5;
                gp.torso_yaw = -0.10 + cyc * 0.08;
                gp.torso_pitch = 0.03 * cyc;
                gp.head_yaw = -0.18 + cyc * 0.12;
                gp.head_pitch = -0.06 + lift * 0.10;
                gp.head_roll = 0.08 * cyc;
                gp.r_arm_pitch = -1.35 + lift * 0.50;
                gp.r_arm_yaw = 0.22 + cyc * 0.20;
                gp.r_arm_roll = -0.14 + cyc * 0.10;
                gp.wrist_pitch = -0.16 + cyc * 0.14;
                gp.l_arm_pitch = -0.22 - lift * 0.10;
                gp.l_arm_roll = 0.12;
                gp.r_leg_pitch = -0.08;
                gp.l_leg_pitch = 0.08;
            }
            "steve" => {
                // 2. Steve: Ironclad Ready Guard — planted heroic stance, confident steel sword guard
                let breath = (time_s * 1.8).sin();
                let guard = (time_s * 1.15).sin();
                gp.torso_yaw = -0.14 + breath * 0.06;
                gp.torso_pitch = 0.04 + breath * 0.025;
                gp.head_yaw = 0.14 - breath * 0.04;
                gp.head_pitch = 0.02 * breath;
                gp.r_arm_pitch = -0.68 - (guard * 0.5 + 0.5) * 0.42;
                gp.r_arm_yaw = 0.14 - guard * 0.12;
                gp.r_arm_roll = -0.14;
                gp.wrist_pitch = -0.14;
                gp.l_arm_pitch = -0.34 + breath * 0.06;
                gp.l_arm_roll = 0.14;
                gp.r_leg_pitch = -0.10;
                gp.l_leg_pitch = 0.12;
            }
            "alex" => {
                // 3. Alex: Recurve Bow Sighting — Left arm extends bow, Right arm draws & holds aim
                let cyc = (time_s * 0.85).fract();
                alex_draw = if cyc < 0.35 {
                    smoothstep(cyc / 0.35)
                } else if cyc < 0.82 {
                    1.0
                } else {
                    1.0 - smoothstep((cyc - 0.82) / 0.18)
                };
                let scan = (time_s * 0.9).sin() * 0.14;
                gp.torso_yaw = -0.36 + scan * 0.4;
                gp.head_yaw = 0.36 + scan * 0.6;
                gp.head_pitch = -0.04;
                gp.l_arm_pitch = -1.52;
                gp.l_arm_yaw = 0.22 + scan * 0.45;
                gp.r_arm_pitch = -1.46;
                gp.r_arm_yaw = 0.92 + alex_draw * 0.28 + scan * 0.25;
                gp.r_arm_roll = -0.05 * alex_draw;
                gp.r_leg_pitch = -0.12;
                gp.l_leg_pitch = 0.14;
            }
            "ari" => {
                // 4. Ari: Ember Orb Conjuring — both arms raised cupping 2 orbiting fiery ember orbs
                let pulse = (time_s * 2.4).sin();
                gp.torso_pitch = -0.04 + pulse * 0.03;
                gp.head_pitch = -0.06;
                gp.head_yaw = (time_s * 1.1).sin() * 0.12;
                gp.r_arm_pitch = -1.55 + pulse * 0.09;
                gp.r_arm_yaw = 0.24;
                gp.r_arm_roll = -0.10;
                gp.l_arm_pitch = -1.55 - pulse * 0.09;
                gp.l_arm_yaw = -0.24;
                gp.l_arm_roll = 0.10;
                gp.r_leg_pitch = -0.06;
                gp.l_leg_pitch = 0.08;
            }
            "noor" => {
                // 5. Noor: Twin Dagger Shadow Stance — agile crouched stance with twin shadow daggers
                let fl = (time_s * 2.6).sin();
                gp.root_y_offset -= 0.08;
                gp.torso_pitch = 0.22;
                gp.torso_yaw = fl * 0.16;
                gp.head_pitch = -0.16;
                gp.head_yaw = -fl * 0.14;
                gp.r_arm_pitch = -0.95 + fl * 0.34;
                gp.r_arm_yaw = -0.20 + fl * 0.24;
                gp.r_arm_roll = -0.26;
                gp.l_arm_pitch = -0.95 - fl * 0.34;
                gp.l_arm_yaw = 0.20 + fl * 0.24;
                gp.l_arm_roll = 0.26;
                gp.r_leg_pitch = -0.32;
                gp.l_leg_pitch = 0.36;
                gp.wrist_pitch = 0.22;
            }
            "sunny" => {
                // 6. Sunny: Forge Axe & Campfire Warmth — battleaxe on right shoulder, left hand warming
                let breath = (time_s * 1.7).sin();
                let warm = (time_s * 2.8).sin();
                gp.torso_yaw = 0.12 + breath * 0.04;
                gp.torso_pitch = 0.04;
                gp.head_yaw = 0.22 + breath * 0.06;
                gp.head_pitch = 0.06;
                gp.r_arm_pitch = -2.05 + breath * 0.05;
                gp.r_arm_yaw = -0.12;
                gp.r_arm_roll = -0.18;
                gp.wrist_pitch = -0.35;
                gp.l_arm_pitch = -1.05 + warm * 0.06;
                gp.l_arm_yaw = 0.48;
                gp.l_arm_roll = 0.32;
                gp.r_leg_pitch = -0.06;
                gp.l_leg_pitch = 0.08;
            }
            "zuri" => {
                // 7. Zuri: Runic Shield Salute — noble paladin vertical sword salute + orbiting runic halo
                let breath = (time_s * 1.6).sin();
                gp.torso_pitch = -0.02 + breath * 0.02;
                gp.head_pitch = -0.03;
                gp.head_yaw = (time_s * 0.8).sin() * 0.06;
                gp.r_arm_pitch = -1.65 + breath * 0.04;
                gp.r_arm_yaw = 0.34;
                gp.r_arm_roll = -0.08;
                gp.wrist_pitch = 0.08;
                gp.l_arm_pitch = -0.32;
                gp.l_arm_roll = 0.12;
                gp.r_leg_pitch = -0.06;
                gp.l_leg_pitch = 0.06;
            }
            "makena" => {
                // 8. Makena: Storm Rod Sparking — raises electric Lightning Rod aloft with crackling bolts
                let sway = (time_s * 1.9).sin();
                gp.torso_yaw = -0.10 + sway * 0.05;
                gp.torso_pitch = -0.05;
                gp.head_pitch = -0.16;
                gp.head_yaw = -0.18 + sway * 0.06;
                gp.r_arm_pitch = -2.35 + sway * 0.08;
                gp.r_arm_yaw = -0.14;
                gp.r_arm_roll = -0.22;
                gp.wrist_pitch = 0.78;
                gp.l_arm_pitch = -0.44 - sway * 0.05;
                gp.l_arm_roll = 0.24;
                gp.r_leg_pitch = -0.10;
                gp.l_leg_pitch = 0.12;
            }
            "efe" => {
                // 9. Efe: Soul Wisp Levitation — hovers smoothly above mossy floor with 3 cyan wisps & rune ring
                let hover = (time_s * 2.2).sin();
                gp.root_y_offset += 0.24 + hover * 0.12;
                gp.torso_pitch = -0.06 + hover * 0.03;
                gp.head_pitch = -0.08 + hover * 0.05;
                gp.head_yaw = (time_s * 0.9).sin() * 0.10;
                gp.r_arm_pitch = -0.28 + hover * 0.08;
                gp.r_arm_roll = -0.55 - hover * 0.06;
                gp.l_arm_pitch = -0.28 + hover * 0.08;
                gp.l_arm_roll = 0.55 + hover * 0.06;
                gp.r_leg_pitch = 0.22 + hover * 0.06;
                gp.l_leg_pitch = 0.34 - hover * 0.06;
            }
            _ => {
                // Default hero glade guard
                let breath = (time_s * 1.9).sin();
                gp.torso_pitch = 0.03 + breath * 0.025;
                gp.r_arm_pitch = -0.82 + breath * 0.08;
                gp.r_arm_roll = -0.12;
                gp.l_arm_pitch = -0.24;
                gp.l_arm_roll = 0.12;
                gp.wrist_pitch = -0.16;
            }
        }
        gp
    } else {
        eval_dungeons_hero_combat_pose(engine.hero_anim, p, base_yaw_rad, horiz_speed, time_s)
    };

    let bones = compute_articulated_hero_bones(hero_world_pos, &pose, px);

    // ── 2. Emit Articulated Minecraft 26.3 Body Geometry (Textured Skin Atlas or Fallback) ──
    let torso_box_mat = bones.torso_mat * Mat4::from_translation(Vec3::new(0.0, 6.0 * px, 0.0));
    let head_box_mat = bones.head_mat * Mat4::from_translation(Vec3::new(0.0, 4.0 * px, 0.0));
    let r_arm_box_mat = bones.right_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));
    let l_arm_box_mat = bones.left_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));
    let r_leg_box_mat = bones.right_leg_mat * Mat4::from_translation(Vec3::new(0.0, -6.0 * px, 0.0));
    let l_leg_box_mat = bones.left_leg_mat * Mat4::from_translation(Vec3::new(0.0, -6.0 * px, 0.0));

    let torso_sz = Vec3::new(8.0 * px, 12.0 * px, 4.0 * px);
    let head_sz = Vec3::new(8.0 * px, 8.0 * px, 8.0 * px);
    let limb_sz = Vec3::new(4.0 * px, 12.0 * px, 4.0 * px);

    if let Some(skin_rect) = skin_uv_rect {
        let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
        // Base inner skin boxes
        push_entity_box_uv(
            entity_out,
            torso_box_mat,
            torso_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Torso, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box_mat,
            head_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Head, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_arm_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::RightArmFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_arm_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::LeftArmFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_leg_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::RightLegFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_leg_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::LeftLegFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        // Second-layer 3D skin jacket & hat overlays
        push_entity_box_uv(
            entity_out,
            torso_box_mat,
            Vec3::new(8.5 * px, 12.5 * px, 4.5 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::TorsoOverlay, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box_mat,
            Vec3::new(8.9 * px, 8.9 * px, 8.9 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::HeadOverlay, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
    } else {
        // Stylized shaded fallback character when skin atlas rect is unavailable
        let pal = dungeons_hero_fallback_palette(&skin_lower);
        push_shaded_voxel_box(entity_out, torso_box_mat, torso_sz, cam_pos, white_uv, pal.tunic, 1.0);
        push_shaded_voxel_box(
            entity_out,
            torso_box_mat * Mat4::from_translation(Vec3::new(0.0, -4.2 * px, 0.0)),
            Vec3::new(8.3 * px, 1.5 * px, 4.3 * px),
            cam_pos,
            white_uv,
            [0.24, 0.16, 0.11],
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            torso_box_mat * Mat4::from_translation(Vec3::new(0.0, -4.2 * px, 2.2 * px)),
            Vec3::new(2.0 * px, 1.3 * px, 0.3 * px),
            cam_pos,
            white_uv,
            [0.94, 0.78, 0.24],
            1.0,
        );
        push_shaded_voxel_box(entity_out, head_box_mat, head_sz, cam_pos, white_uv, pal.skin, 1.0);
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, 2.9 * px, 0.0)),
            Vec3::new(8.5 * px, 2.8 * px, 8.5 * px),
            cam_pos,
            white_uv,
            pal.hair,
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, 0.4 * px, -3.4 * px)),
            Vec3::new(8.4 * px, 5.8 * px, 1.8 * px),
            cam_pos,
            white_uv,
            pal.hair,
            1.0,
        );
        for sx in [-2.0 * px, 2.0 * px] {
            push_shaded_voxel_box(
                entity_out,
                head_box_mat * Mat4::from_translation(Vec3::new(sx, 0.2 * px, 4.05 * px)),
                Vec3::new(1.6 * px, 1.0 * px, 0.2 * px),
                cam_pos,
                white_uv,
                [0.96, 0.97, 0.99],
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                head_box_mat * Mat4::from_translation(Vec3::new(sx * 0.88, 0.15 * px, 4.15 * px)),
                Vec3::new(0.95 * px, 0.9 * px, 0.2 * px),
                cam_pos,
                white_uv,
                pal.eyes,
                1.0,
            );
        }
        push_shaded_voxel_box(entity_out, r_arm_box_mat, limb_sz, cam_pos, white_uv, pal.arms, 1.0);
        push_shaded_voxel_box(entity_out, l_arm_box_mat, limb_sz, cam_pos, white_uv, pal.arms, 1.0);
        push_shaded_voxel_box(entity_out, r_leg_box_mat, limb_sz, cam_pos, white_uv, pal.pants, 1.0);
        push_shaded_voxel_box(entity_out, l_leg_box_mat, limb_sz, cam_pos, white_uv, pal.pants, 1.0);
    }

    // ── 3. Rigid Bone-Parented Weapons, Props & Live VFX ──
    let right_weapon_mat = bones.right_hand_mat
        * Mat4::from_rotation_x(pose.wrist_pitch)
        * Mat4::from_rotation_z(pose.wrist_roll);

    if in_campfire_glade {
        // Quick golden sparkle burst around boots on hero switch spin-in
        if engine.hero_switch_anim > 0.12 {
            let sw = engine.hero_switch_anim.clamp(0.0, 1.0);
            for k in 0..6 {
                let a = time_s * 6.0 + k as f32 * (std::f32::consts::TAU / 6.0);
                let r = 0.55 + (1.0 - sw) * 0.45;
                let sp = hero_world_pos + Vec3::new(a.cos() * r, 0.18 + (1.0 - sw) * 0.65, a.sin() * r);
                push_additive_billboard(
                    additive_out,
                    sp,
                    0.16 * sw,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.88, 0.36, sw * 0.85),
                );
            }
        }

        match skin_lower.as_str() {
            "kai" => {
                // Gleaming broadsword flourish + subtle golden blade glint sparkles
                let mut kai_sword = equipped_style;
                kai_sword.is_axe = false;
                kai_sword.has_glint = true;
                kai_sword.glint_rgb = [1.0, 0.86, 0.34];
                let (blade_base, blade_tip) = push_dungeons_voxel_sword(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    &kai_sword,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
                for k in 0..3 {
                    let u = ((time_s * 0.85) + k as f32 * 0.33).fract();
                    let sp = blade_base.lerp(blade_tip, u);
                    let fade = (u * std::f32::consts::PI).sin();
                    push_additive_billboard(
                        additive_out,
                        sp,
                        0.15 * fade,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(1.0, 0.92, 0.46, 0.78 * fade),
                    );
                }
            }
            "steve" => {
                // Classic forged steel broadsword in confident Ironclad guard
                let steve_sword = DungeonsMeleeWeaponStyle {
                    blade_main: [0.80, 0.86, 0.92],
                    blade_edge: [0.96, 0.98, 1.0],
                    guard_rgb: [0.92, 0.74, 0.22],
                    grip_rgb: [0.38, 0.22, 0.12],
                    pommel_rgb: [0.90, 0.72, 0.20],
                    glint_rgb: [0.74, 0.90, 1.0],
                    blade_len: 1.06,
                    blade_w: 0.155,
                    guard_w: 0.36,
                    is_axe: false,
                    has_glint: true,
                };
                push_dungeons_voxel_sword(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    &steve_sword,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
            }
            "alex" => {
                // Curved 3D wooden recurve bow rigidly in Left Hand + taut string to Right Hand
                let bow_mat = bones.left_hand_mat
                    * Mat4::from_rotation_x(-pose.l_arm_pitch)
                    * Mat4::from_rotation_y(-(pose.torso_yaw + pose.l_arm_yaw) * 0.35);
                let right_hand_world = bones.right_hand_mat.w_axis.truncate();
                push_dungeons_curved_bow(
                    entity_out,
                    additive_out,
                    debug_lines,
                    bow_mat,
                    engine.equipped_ranged.rarity,
                    alex_draw,
                    Some(right_hand_world),
                    true,
                    None,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
            }
            "ari" => {
                // 2 fiery orange-gold ember orbs orbiting right between both hands + rising flame sparks
                let r_hand = bones.right_hand_mat.w_axis.truncate();
                let l_hand = bones.left_hand_mat.w_axis.truncate();
                let fwd = bones.torso_mat.z_axis.truncate().normalize_or(Vec3::Z);
                let right = bones.torso_mat.x_axis.truncate().normalize_or(Vec3::X);
                let orb_center = (r_hand + l_hand) * 0.5 + fwd * 0.14 + Vec3::Y * 0.08;

                for k in 0..2 {
                    let ang = time_s * 3.4 + k as f32 * std::f32::consts::PI;
                    let orb_pos = orb_center
                        + right * (ang.cos() * 0.22)
                        + Vec3::Y * (ang.sin() * 0.14)
                        + fwd * ((ang * 1.5).sin() * 0.07);
                    let orb_mat = Mat4::from_translation(orb_pos)
                        * Mat4::from_rotation_y(time_s * 4.5 + k as f32)
                        * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_4);
                    push_entity_box_uv(
                        entity_out,
                        orb_mat,
                        Vec3::splat(0.14),
                        cam_pos,
                        [white_uv; 6],
                        pack_rgba8(1.0, 0.72, 0.18, 1.0),
                        FULL_BRIGHT_LIGHT,
                    );
                    push_additive_billboard(
                        additive_out,
                        orb_pos,
                        0.32,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(1.0, 0.46, 0.12, 0.76),
                    );
                    push_additive_billboard(
                        additive_out,
                        orb_pos,
                        0.17,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(1.0, 0.94, 0.60, 0.94),
                    );
                }
                // Rising ember flame sparks drifting upward between hands
                for k in 0..6 {
                    let phase = ((time_s * 1.15) + k as f32 / 6.0).fract();
                    let a = time_s * 2.6 + k as f32 * 1.7;
                    let r = 0.08 + (1.0 - phase) * 0.18;
                    let sp = orb_center + Vec3::new(a.cos() * r, phase * 0.85, a.sin() * r);
                    let fade = (1.0 - phase) * (phase * 5.0).min(1.0);
                    push_additive_billboard(
                        additive_out,
                        sp,
                        0.10 * (1.0 - phase * 0.4),
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(1.0, 0.64, 0.18, fade * 0.86),
                    );
                }
            }
            "noor" => {
                // Twin gleaming shadow daggers: right hand + left hand!
                push_dungeons_shadow_dagger(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
                let left_dagger_mat = bones.left_hand_mat * Mat4::from_rotation_x(0.22);
                push_dungeons_shadow_dagger(
                    entity_out,
                    additive_out,
                    left_dagger_mat,
                    time_s + 0.7,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
            }
            "sunny" => {
                // Heavy double-bit forged battleaxe resting on right shoulder + warm campfire glow on left palm
                let forge_axe = DungeonsMeleeWeaponStyle {
                    blade_main: [0.84, 0.56, 0.22],
                    blade_edge: [1.0, 0.90, 0.54],
                    guard_rgb: [0.34, 0.28, 0.26],
                    grip_rgb: [0.42, 0.24, 0.14],
                    pommel_rgb: [0.96, 0.74, 0.22],
                    glint_rgb: [1.0, 0.66, 0.22],
                    blade_len: 1.24,
                    blade_w: 0.27,
                    guard_w: 0.34,
                    is_axe: true,
                    has_glint: true,
                };
                push_dungeons_voxel_sword(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    &forge_axe,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
                // Warm flickering hearth glow on Sunny's outstretched left hand
                let l_hand = bones.left_hand_mat.w_axis.truncate();
                let flicker = 0.76 + 0.24 * (time_s * 8.5).sin();
                push_additive_billboard(
                    additive_out,
                    l_hand,
                    0.26 * flicker,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.62, 0.20, 0.42 * flicker),
                );
            }
            "zuri" => {
                // Noble paladin runic sword salute + orbiting golden-violet runic shield halo & sparks
                let runic_sword = DungeonsMeleeWeaponStyle {
                    blade_main: [0.86, 0.88, 0.96],
                    blade_edge: [1.0, 0.96, 0.74],
                    guard_rgb: [0.98, 0.80, 0.26],
                    grip_rgb: [0.36, 0.18, 0.42],
                    pommel_rgb: [0.76, 0.40, 1.0],
                    glint_rgb: [0.96, 0.76, 1.0],
                    blade_len: 1.16,
                    blade_w: 0.175,
                    guard_w: 0.42,
                    is_axe: false,
                    has_glint: true,
                };
                push_dungeons_voxel_sword(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    &runic_sword,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );

                // Serene orbiting golden-violet runic shield halo around Zuri
                let halo_center = hero_world_pos + Vec3::Y * (1.08 + pose.root_y_offset);
                let segs = 16usize;
                let r_out = 0.88f32;
                let r_in = 0.72f32;
                let ring_col = pack_rgba8(0.84, 0.56, 1.0, 0.34);
                let gold_argb = pack_argb8(1.0, 0.84, 0.32, 0.86);
                let violet_argb = pack_argb8(0.76, 0.42, 1.0, 0.82);
                for i in 0..segs {
                    let a0 = time_s * 1.4 + (i as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = time_s * 1.4 + ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    let dy0 = a0.sin() * 0.20;
                    let dy1 = a1.sin() * 0.20;
                    let i0 = halo_center + Vec3::new(a0.cos() * r_in, dy0, a0.sin() * r_in);
                    let i1 = halo_center + Vec3::new(a1.cos() * r_in, dy1, a1.sin() * r_in);
                    let o0 = halo_center + Vec3::new(a0.cos() * r_out, dy0, a0.sin() * r_out);
                    let o1 = halo_center + Vec3::new(a1.cos() * r_out, dy1, a1.sin() * r_out);
                    push_additive_quad_grad(
                        additive_out,
                        i0,
                        pack_rgba8(1.0, 0.82, 0.30, 0.14),
                        i1,
                        pack_rgba8(1.0, 0.82, 0.30, 0.14),
                        o1,
                        ring_col,
                        o0,
                        ring_col,
                        cam_pos,
                        white_uv,
                    );
                    push_line(
                        debug_lines,
                        o0,
                        o1,
                        cam_pos,
                        if i % 2 == 0 { gold_argb } else { violet_argb },
                        2.0,
                    );
                }
                for k in 0..6 {
                    let a = -time_s * 2.1 + k as f32 * (std::f32::consts::TAU / 6.0);
                    let sp = halo_center + Vec3::new(a.cos() * 0.90, (a * 2.0).sin() * 0.26, a.sin() * 0.90);
                    let col = if k % 2 == 0 {
                        pack_rgba8(1.0, 0.86, 0.34, 0.86)
                    } else {
                        pack_rgba8(0.78, 0.44, 1.0, 0.82)
                    };
                    push_additive_billboard(additive_out, sp, 0.12, cam_pos, cam_right, cam_up, white_uv, col);
                }
            }
            "makena" => {
                // Gleaming electric Lightning Rod aloft + crackling cyan-white mini lightning bolts
                let tip = push_dungeons_lightning_rod(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
                let step = (time_s * 16.0).floor();
                let bolt_argb = pack_argb8(0.68, 0.97, 1.0, 0.96);
                let core_argb = pack_argb8(0.95, 0.99, 1.0, 1.0);
                for k in 0..3 {
                    let s = step * 5.7 + k as f32 * 13.3;
                    let ang = (k as f32 / 3.0) * std::f32::consts::TAU + (s * 1.9).sin() * 0.65;
                    let mid = tip
                        + Vec3::new(
                            ang.cos() * 0.24 + (s * 7.1).sin() * 0.08,
                            0.18 + (s * 3.9).cos().abs() * 0.18,
                            ang.sin() * 0.24 + (s * 9.3).cos() * 0.08,
                        );
                    let end = mid
                        + Vec3::new(
                            ang.cos() * 0.28 + (s * 11.1).cos() * 0.10,
                            -0.14 + (s * 5.3).sin() * 0.22,
                            ang.sin() * 0.28 + (s * 13.7).sin() * 0.10,
                        );
                    push_line(debug_lines, tip, mid, cam_pos, core_argb, 2.5);
                    push_line(debug_lines, mid, end, cam_pos, bolt_argb, 1.9);
                    push_additive_billboard(
                        additive_out,
                        end,
                        0.11,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(0.54, 0.96, 1.0, 0.85),
                    );
                }
            }
            "efe" => {
                // 3 orbiting glowing cyan soul wisps + spinning violet rune ring beneath Efe's floating feet
                let wisp_center = hero_world_pos + Vec3::Y * (1.02 + pose.root_y_offset);
                for k in 0..3 {
                    let ang = time_s * 2.4 + k as f32 * (std::f32::consts::TAU / 3.0);
                    let bob = (time_s * 3.2 + k as f32 * 2.1).sin() * 0.24;
                    let pos = wisp_center + Vec3::new(ang.cos() * 0.82, bob, ang.sin() * 0.82);
                    let prev_ang = ang - 0.42;
                    let prev_pos = wisp_center
                        + Vec3::new(
                            prev_ang.cos() * 0.82,
                            (time_s * 3.2 + k as f32 * 2.1 - 0.5).sin() * 0.24,
                            prev_ang.sin() * 0.82,
                        );

                    push_entity_box_uv(
                        entity_out,
                        Mat4::from_translation(pos)
                            * Mat4::from_rotation_y(time_s * 4.0 + k as f32)
                            * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_4),
                        Vec3::splat(0.14),
                        cam_pos,
                        [white_uv; 6],
                        pack_rgba8(0.46, 0.96, 1.0, 1.0),
                        FULL_BRIGHT_LIGHT,
                    );
                    push_additive_billboard(
                        additive_out,
                        pos,
                        0.32,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(0.24, 0.90, 1.0, 0.64),
                    );
                    push_line(
                        debug_lines,
                        prev_pos,
                        pos,
                        cam_pos,
                        pack_argb8(0.40, 0.94, 1.0, 0.78),
                        2.0,
                    );
                }

                // Spinning violet arcane rune ring on the mossy ground beneath Efe
                let ring_y = hero_world_pos.y + 0.055;
                let segs = 20usize;
                let r_out = 0.92f32;
                let r_in = 0.72f32;
                let ring_in_c = pack_rgba8(0.56, 0.22, 0.96, 0.14);
                let ring_out_c = pack_rgba8(0.76, 0.36, 1.0, 0.62);
                let rune_argb = pack_argb8(0.78, 0.44, 1.0, 0.90);
                let cyan_argb = pack_argb8(0.36, 0.92, 1.0, 0.82);
                for i in 0..segs {
                    let a0 = time_s * 1.5 + (i as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = time_s * 1.5 + ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    let i0 = Vec3::new(hero_world_pos.x + a0.cos() * r_in, ring_y, hero_world_pos.z + a0.sin() * r_in);
                    let i1 = Vec3::new(hero_world_pos.x + a1.cos() * r_in, ring_y, hero_world_pos.z + a1.sin() * r_in);
                    let o0 = Vec3::new(hero_world_pos.x + a0.cos() * r_out, ring_y, hero_world_pos.z + a0.sin() * r_out);
                    let o1 = Vec3::new(hero_world_pos.x + a1.cos() * r_out, ring_y, hero_world_pos.z + a1.sin() * r_out);
                    push_additive_quad_grad(
                        additive_out,
                        i0,
                        ring_in_c,
                        i1,
                        ring_in_c,
                        o1,
                        ring_out_c,
                        o0,
                        ring_out_c,
                        cam_pos,
                        white_uv,
                    );
                    push_line(debug_lines, o0, o1, cam_pos, rune_argb, 2.0);
                }
                // Counter-rotating inner arcane triangle star
                for tri in 0..2 {
                    let base_a = -time_s * 1.8 + tri as f32 * (std::f32::consts::PI / 3.0);
                    let pts: [Vec3; 3] = std::array::from_fn(|k| {
                        let a = base_a + k as f32 * (std::f32::consts::TAU / 3.0);
                        Vec3::new(
                            hero_world_pos.x + a.cos() * 0.74,
                            ring_y + 0.015,
                            hero_world_pos.z + a.sin() * 0.74,
                        )
                    });
                    for k in 0..3 {
                        push_line(debug_lines, pts[k], pts[(k + 1) % 3], cam_pos, cyan_argb, 1.8);
                    }
                }
            }
            _ => {
                push_dungeons_voxel_sword(
                    entity_out,
                    additive_out,
                    right_weapon_mat,
                    &equipped_style,
                    time_s,
                    white_uv,
                    cam_pos,
                    cam_right,
                    cam_up,
                );
            }
        }
        return;
    }

    // ── 4. Combat & Locomotion Weapons + Action VFX (!in_campfire_glade) ──
    match engine.hero_anim {
        HeroAnimState::BowShoot => {
            let draw = if p < 0.36 {
                let u = (p / 0.36).clamp(0.0, 1.0);
                1.0 - (1.0 - u).powi(2)
            } else {
                0.0
            };
            let release_u = if p >= 0.36 {
                Some(((p - 0.36) / 0.64).clamp(0.0, 1.0))
            } else {
                None
            };
            let bow_mat = bones.left_hand_mat
                * Mat4::from_rotation_x(-pose.l_arm_pitch)
                * Mat4::from_rotation_y(-(pose.torso_yaw + pose.l_arm_yaw));
            let right_hand_world = bones.right_hand_mat.w_axis.truncate();
            push_dungeons_curved_bow(
                entity_out,
                additive_out,
                debug_lines,
                bow_mat,
                engine.equipped_ranged.rarity,
                draw,
                Some(right_hand_world),
                p < 0.36,
                release_u,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );

            // Equipped melee sword rests slung diagonally across the Hero's back (parented to torso_mat!)
            let back_sword_mat = bones.torso_mat
                * Mat4::from_translation(Vec3::new(1.5 * px, 7.5 * px, -2.8 * px))
                * Mat4::from_rotation_x(-2.25)
                * Mat4::from_rotation_z(0.58);
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                back_sword_mat,
                &equipped_style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }

        HeroAnimState::MeleeCombo1 | HeroAnimState::MeleeCombo2 => {
            let (blade_base, blade_tip) = push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                right_weapon_mat,
                &equipped_style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );

            let is_combo1 = engine.hero_anim == HeroAnimState::MeleeCombo1;
            let active_start = if is_combo1 { 0.18 } else { 0.15 };
            if p >= active_start && p < 0.68 {
                let u = ((p - active_start) / (0.68 - active_start)).clamp(0.0, 1.0);
                let swing_glow = (u * std::f32::consts::PI).sin();
                if swing_glow > 0.06 {
                    // Evaluate exact lagged skeletal hand transform so the smear ribbon locks 100% to the blade!
                    let lag_p = (p - 0.085).max(active_start);
                    let lag_pose = eval_dungeons_hero_combat_pose(
                        engine.hero_anim,
                        lag_p,
                        base_yaw_rad,
                        horiz_speed,
                        time_s,
                    );
                    let lag_bones = compute_articulated_hero_bones(hero_world_pos, &lag_pose, px);
                    let lag_weapon_mat = lag_bones.right_hand_mat
                        * Mat4::from_rotation_x(lag_pose.wrist_pitch)
                        * Mat4::from_rotation_z(lag_pose.wrist_roll);
                    let prev_base = lag_weapon_mat.transform_point3(Vec3::new(0.0, 0.0, 0.17));
                    let prev_tip =
                        lag_weapon_mat.transform_point3(Vec3::new(0.0, 0.0, 0.11 + equipped_style.blade_len));

                    let (lead_c, base_c, trail_c, tip_c, line_argb) = if is_combo1 {
                        (
                            pack_rgba8(0.92, 0.99, 1.0, (swing_glow * 0.85).min(0.95)),
                            pack_rgba8(0.46, 0.90, 1.0, swing_glow * 0.45),
                            pack_rgba8(0.36, 0.86, 1.0, 0.04),
                            pack_rgba8(0.95, 0.99, 1.0, (swing_glow * 0.96).min(1.0)),
                            pack_argb8(0.76, 0.96, 1.0, swing_glow * 0.94),
                        )
                    } else {
                        (
                            pack_rgba8(1.0, 0.94, 0.64, (swing_glow * 0.88).min(0.96)),
                            pack_rgba8(1.0, 0.72, 0.24, swing_glow * 0.48),
                            pack_rgba8(0.45, 0.88, 1.0, 0.05),
                            pack_rgba8(1.0, 0.92, 0.58, (swing_glow * 0.96).min(1.0)),
                            pack_argb8(1.0, 0.84, 0.34, swing_glow * 0.95),
                        )
                    };
                    push_additive_quad_grad(
                        additive_out,
                        prev_base,
                        trail_c,
                        blade_base,
                        base_c,
                        blade_tip,
                        lead_c,
                        prev_tip,
                        trail_c,
                        cam_pos,
                        white_uv,
                    );
                    push_additive_billboard(
                        additive_out,
                        blade_tip,
                        0.36 * swing_glow,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        tip_c,
                    );
                    push_line(debug_lines, blade_tip, prev_tip, cam_pos, line_argb, 2.8);
                }
            }
        }

        HeroAnimState::MeleeCombo3Spin => {
            let (_blade_base, blade_tip) = push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                right_weapon_mat,
                &equipped_style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
            let swirling = engine.equipped_melee.enchantment_tier(EnchantmentKind::Swirling) > 0;
            let (vortex_rgb, core_rgb) = if swirling {
                ([0.38, 0.88, 1.0], [0.92, 0.68, 1.0])
            } else {
                ([1.0, 0.62, 0.18], [0.56, 0.96, 1.0])
            };

            if p < 0.16 {
                let charge = (p / 0.16).clamp(0.0, 1.0);
                push_additive_billboard(
                    additive_out,
                    blade_tip,
                    0.22 + 0.26 * charge,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], 0.42 + 0.50 * charge),
                );
            } else if p < 0.86 {
                let spin_u = ((p - 0.16) / 0.70).clamp(0.0, 1.0);
                let spin_fade = (1.0 - spin_u * 0.28).clamp(0.35, 1.0);
                let y_vortex = blade_tip.y;
                let ring_segs = 20usize;
                let rv_out = (Vec3::new(blade_tip.x - hero_world_pos.x, 0.0, blade_tip.z - hero_world_pos.z)
                    .length())
                .clamp(1.15, 2.25);
                let rv_in = rv_out * 0.64;
                let ring_col = pack_rgba8(vortex_rgb[0], vortex_rgb[1], vortex_rgb[2], 0.42 * spin_fade);
                let ring_line = pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], 0.76 * spin_fade);

                for i in 0..ring_segs {
                    let a0 = pose.effective_yaw_rad + (i as f32 / ring_segs as f32) * std::f32::consts::TAU;
                    let a1 =
                        pose.effective_yaw_rad + ((i + 1) as f32 / ring_segs as f32) * std::f32::consts::TAU;
                    let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
                    let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
                    let gi0 = Vec3::new(hero_world_pos.x + d0.x * rv_in, y_vortex - 0.06, hero_world_pos.z + d0.z * rv_in);
                    let gi1 = Vec3::new(hero_world_pos.x + d1.x * rv_in, y_vortex - 0.06, hero_world_pos.z + d1.z * rv_in);
                    let go0 = Vec3::new(hero_world_pos.x + d0.x * rv_out, y_vortex - 0.06, hero_world_pos.z + d0.z * rv_out);
                    let go1 = Vec3::new(hero_world_pos.x + d1.x * rv_out, y_vortex - 0.06, hero_world_pos.z + d1.z * rv_out);
                    push_additive_quad(additive_out, gi0, gi1, go1, go0, cam_pos, white_uv, ring_col);
                    push_line(debug_lines, go0, go1, cam_pos, ring_line, 2.0);
                }

                // Trailing arc behind the real blade tip
                let trail_segs = 6usize;
                let tip_ang = (blade_tip.z - hero_world_pos.z).atan2(blade_tip.x - hero_world_pos.x);
                for i in 0..trail_segs {
                    let f0 = i as f32 / trail_segs as f32;
                    let f1 = (i + 1) as f32 / trail_segs as f32;
                    let a0 = tip_ang + 1.45 * f0;
                    let a1 = tip_ang + 1.45 * f1;
                    let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
                    let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
                    let p_in0 = Vec3::new(hero_world_pos.x + d0.x * rv_in, y_vortex, hero_world_pos.z + d0.z * rv_in);
                    let p_in1 = Vec3::new(hero_world_pos.x + d1.x * rv_in, y_vortex, hero_world_pos.z + d1.z * rv_in);
                    let p_out0 = Vec3::new(hero_world_pos.x + d0.x * rv_out, y_vortex, hero_world_pos.z + d0.z * rv_out);
                    let p_out1 = Vec3::new(hero_world_pos.x + d1.x * rv_out, y_vortex, hero_world_pos.z + d1.z * rv_out);
                    push_additive_quad_grad(
                        additive_out,
                        p_in0,
                        pack_rgba8(vortex_rgb[0], vortex_rgb[1], vortex_rgb[2], (1.0 - f0) * 0.22),
                        p_in1,
                        pack_rgba8(vortex_rgb[0], vortex_rgb[1], vortex_rgb[2], (1.0 - f1) * 0.16),
                        p_out1,
                        pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], (1.0 - f1) * 0.68 * spin_fade),
                        p_out0,
                        pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], (1.0 - f0) * 0.86 * spin_fade),
                        cam_pos,
                        white_uv,
                    );
                    push_line(
                        debug_lines,
                        p_out0,
                        p_out1,
                        cam_pos,
                        pack_argb8(core_rgb[0], core_rgb[1], core_rgb[2], (1.0 - f0) * 0.95),
                        2.8,
                    );
                }

                push_additive_billboard(
                    additive_out,
                    blade_tip,
                    0.46 * spin_fade,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(core_rgb[0], core_rgb[1], core_rgb[2], 0.96),
                );
            }
        }

        HeroAnimState::DodgeRoll => {
            // Sword stays 100% locked inside right hand throughout the forward somersault
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                right_weapon_mat,
                &equipped_style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
            push_dungeons_dodge_roll_vfx(
                additive_out,
                debug_lines,
                hero_world_pos,
                engine.roll_dir,
                p,
                white_uv,
                cam_pos,
            );
        }

        HeroAnimState::CastArtifact => {
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                right_weapon_mat,
                &equipped_style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
            push_dungeons_artifact_cast_vfx(
                additive_out,
                debug_lines,
                hero_world_pos,
                p,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }

        HeroAnimState::Idle | HeroAnimState::Run | HeroAnimState::Hurt => {
            push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                right_weapon_mat,
                &equipped_style,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }
    }
}

/// Helper appending a crisp inward-pointing 3D ground chevron arrow (additive blade quads + bold V-lines).
#[allow(clippy::too_many_arguments)]
fn push_dungeons_inward_chevron(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    center: Vec3,
    y: f32,
    angle: f32,
    radius: f32,
    size: f32,
    quad_col: u32,
    line_argb: u32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let rad = Vec3::new(angle.cos(), 0.0, angle.sin());
    let tan = Vec3::new(-angle.sin(), 0.0, angle.cos());
    let c = Vec3::new(center.x, y, center.z);

    // Arrowhead pointing INWARD toward `center`
    let tip = c + rad * (radius - size * 0.85);
    let notch = c + rad * (radius - size * 0.18);
    let wing_l = c + rad * (radius + size * 0.45) + tan * (size * 0.92);
    let wing_r = c + rad * (radius + size * 0.45) - tan * (size * 0.92);
    let wing_l_in = wing_l - rad * (size * 0.32) - tan * (size * 0.16);
    let wing_r_in = wing_r - rad * (size * 0.32) + tan * (size * 0.16);

    push_ground_quad_up(additive_out, tip, notch, wing_l, wing_l_in, cam_pos, white_uv, quad_col);
    push_ground_quad_up(additive_out, tip, wing_r_in, wing_r, notch, cam_pos, white_uv, quad_col);

    push_line(debug_lines, wing_l, tip, cam_pos, line_argb, 2.6);
    push_line(debug_lines, wing_r, tip, cam_pos, line_argb, 2.6);
}

/// Appends tactile Minecraft Dungeons 3D Click-to-Move / Attack-Target / Interact ground markers
/// with animated ripple rings, inward-sliding chevron arrows, and rising center beacon pins.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_click_marker(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    marker: &studio_gameplay::DungeonsClickMarker,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::DungeonsClickMarkerKind;

    let p = marker.progress();
    let fade = (1.0 - p).powf(0.75);
    if fade <= 0.02 {
        return;
    }

    let y = marker.pos.y + 0.06;
    let center = Vec3::new(marker.pos.x, y, marker.pos.z);
    let ease_out = 1.0 - (1.0 - p).powi(2);
    let ease_in_out = p * p * (3.0 - 2.0 * p);

    let push_ring = |additive_out: &mut Vec<Vertex>,
                     debug_lines: &mut Vec<[f32; 8]>,
                     r_out: f32,
                     band_w: f32,
                     rgb: [f32; 3],
                     alpha: f32,
                     line_w: f32,
                     y_lift: f32| {
        let segs = 24usize;
        let r_in = (r_out - band_w).max(0.04);
        let col_in = pack_rgba8(rgb[0], rgb[1], rgb[2], (alpha * 0.14).clamp(0.02, 0.40));
        let col_out = pack_rgba8(rgb[0], rgb[1], rgb[2], alpha.clamp(0.04, 0.95));
        let line_argb = pack_argb8(rgb[0], rgb[1], rgb[2], (alpha * 1.15).clamp(0.08, 1.0));
        for i in 0..segs {
            let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
            let d0 = Vec3::new(a0.cos(), 0.0, a0.sin());
            let d1 = Vec3::new(a1.cos(), 0.0, a1.sin());
            let yi = y + y_lift;
            let i0 = Vec3::new(center.x + d0.x * r_in, yi, center.z + d0.z * r_in);
            let i1 = Vec3::new(center.x + d1.x * r_in, yi, center.z + d1.z * r_in);
            let o0 = Vec3::new(center.x + d0.x * r_out, yi, center.z + d0.z * r_out);
            let o1 = Vec3::new(center.x + d1.x * r_out, yi, center.z + d1.z * r_out);
            push_additive_quad_grad(
                additive_out,
                i0,
                col_in,
                i1,
                col_in,
                o1,
                col_out,
                o0,
                col_out,
                cam_pos,
                white_uv,
            );
            push_line(debug_lines, o0, o1, cam_pos, line_argb, line_w);
        }
    };

    match marker.kind {
        DungeonsClickMarkerKind::WalkGround => {
            let emerald = [0.22, 0.96, 0.52];
            let gold = [1.0, 0.88, 0.36];

            if marker.is_drag_ripple {
                // Compact subtle continuous mouse-drag steering ripple + crisp bright dot
                let r = 0.25 + (0.72 - 0.25) * ease_out;
                push_ring(additive_out, debug_lines, r, 0.11, emerald, fade * 0.62, 1.9, 0.0);
                push_additive_billboard(
                    additive_out,
                    center + Vec3::Y * 0.05,
                    0.14 * (1.0 - p * 0.45),
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(gold[0], gold[1], gold[2], fade * 0.88),
                );
            } else {
                // 1. Outer Expanding Ripple Ring (0.35 -> 1.18)
                let r_outer = 0.35 + (1.18 - 0.35) * ease_out;
                push_ring(additive_out, debug_lines, r_outer, 0.16, emerald, fade * 0.72, 2.2, 0.0);

                // 2. Inner Contracting Lock-In Ring (0.78 -> 0.22)
                let r_inner = 0.78 + (0.22 - 0.78) * ease_in_out;
                let inner_rgb = [
                    emerald[0] * 0.45 + gold[0] * 0.55,
                    emerald[1] * 0.45 + gold[1] * 0.55,
                    emerald[2] * 0.45 + gold[2] * 0.55,
                ];
                push_ring(additive_out, debug_lines, r_inner, 0.10, inner_rgb, fade * 0.86, 2.4, 0.015);

                // 3. 4 Animated Inward-Pointing Ground Chevron Arrows at 0°, 90°, 180°, 270°
                let r_chev = 0.95 + (0.36 - 0.95) * ease_out;
                let chev_quad = pack_rgba8(emerald[0], emerald[1], emerald[2], (fade * 0.80).min(0.92));
                let chev_line = pack_argb8(gold[0], gold[1], gold[2], fade);
                for k in 0..4 {
                    let ang = k as f32 * std::f32::consts::FRAC_PI_2;
                    push_dungeons_inward_chevron(
                        additive_out,
                        debug_lines,
                        center,
                        y + 0.025,
                        ang,
                        r_chev,
                        0.17,
                        chev_quad,
                        chev_line,
                        white_uv,
                        cam_pos,
                    );
                }

                // 4. Center Ground Beacon Pin (rises 0.0..0.38 then shrinks cleanly into the floor)
                let rise = (p * std::f32::consts::PI).sin();
                let pin_scale = ((p * 6.0).min(1.0) * (1.0 - p * 0.65)).max(0.0);
                if pin_scale > 0.05 {
                    let pin_pos = center + Vec3::Y * (0.04 + 0.38 * rise);
                    let spin = time_s * 4.2 + marker.id as f32;
                    let pin_mat = Mat4::from_translation(pin_pos)
                        * Mat4::from_rotation_y(spin)
                        * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_4)
                        * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4);
                    push_entity_box_uv(
                        entity_out,
                        pin_mat,
                        Vec3::splat(0.15 * pin_scale),
                        cam_pos,
                        [white_uv; 6],
                        pack_rgba8(emerald[0], emerald[1], emerald[2], 1.0),
                        FULL_BRIGHT_LIGHT,
                    );
                    push_entity_box_uv(
                        entity_out,
                        Mat4::from_translation(pin_pos) * Mat4::from_rotation_y(-spin),
                        Vec3::new(0.09 * pin_scale, 0.24 * pin_scale, 0.09 * pin_scale),
                        cam_pos,
                        [white_uv; 6],
                        pack_rgba8(gold[0], gold[1], gold[2], 1.0),
                        FULL_BRIGHT_LIGHT,
                    );
                    push_additive_billboard(
                        additive_out,
                        pin_pos,
                        0.28 * rise.max(0.25) * fade,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(gold[0], gold[1], gold[2], fade * 0.78),
                    );
                }
            }
        }

        DungeonsClickMarkerKind::AttackTarget => {
            let crimson = [1.0, 0.24, 0.20];
            let orange = [1.0, 0.68, 0.22];

            // Pulsing contracting combat target ring (0.85 -> 0.52)
            let pulse = 0.04 * (time_s * 16.0).sin();
            let r_target = (0.85 + (0.52 - 0.85) * ease_out + pulse).max(0.32);
            push_ring(additive_out, debug_lines, r_target, 0.14, crimson, fade * 0.86, 2.6, 0.0);
            push_ring(
                additive_out,
                debug_lines,
                (r_target * 0.74).max(0.20),
                0.08,
                orange,
                fade * 0.72,
                2.0,
                0.015,
            );

            // 4 crisp inward-pointing crimson cross/bracket chevrons rotating slightly around enemy
            let rot = 0.35 + p * 0.65;
            let r_chev = 1.02 + (0.56 - 1.02) * ease_out;
            let chev_quad = pack_rgba8(crimson[0], crimson[1], crimson[2], (fade * 0.84).min(0.95));
            let chev_line = pack_argb8(orange[0], orange[1], orange[2], fade);
            for k in 0..4 {
                let ang = rot + k as f32 * std::f32::consts::FRAC_PI_2;
                push_dungeons_inward_chevron(
                    additive_out,
                    debug_lines,
                    center,
                    y + 0.025,
                    ang,
                    r_chev,
                    0.20,
                    chev_quad,
                    chev_line,
                    white_uv,
                    cam_pos,
                );
            }

            // Hot orange lock-on center flash
            push_additive_billboard(
                additive_out,
                center + Vec3::Y * 0.10,
                0.28 * fade,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(orange[0], orange[1], orange[2], fade * 0.76),
            );
        }

        DungeonsClickMarkerKind::InteractTarget => {
            let gold = [1.0, 0.84, 0.26];
            let cream = [1.0, 0.96, 0.68];

            // Warm gold pulsing outer & inner rings
            let r_out = 0.44 + (0.96 - 0.44) * ease_out;
            let r_in = 0.72 + (0.34 - 0.72) * ease_in_out;
            push_ring(additive_out, debug_lines, r_out, 0.14, gold, fade * 0.76, 2.2, 0.0);
            push_ring(additive_out, debug_lines, r_in, 0.09, cream, fade * 0.82, 2.2, 0.015);

            // 4 golden inward chevrons
            let r_chev = 0.90 + (0.42 - 0.90) * ease_out;
            let rot = time_s * 1.1;
            let chev_quad = pack_rgba8(gold[0], gold[1], gold[2], (fade * 0.80).min(0.92));
            let chev_line = pack_argb8(cream[0], cream[1], cream[2], fade);
            for k in 0..4 {
                let ang = rot + k as f32 * std::f32::consts::FRAC_PI_2;
                push_dungeons_inward_chevron(
                    additive_out,
                    debug_lines,
                    center,
                    y + 0.025,
                    ang,
                    r_chev,
                    0.18,
                    chev_quad,
                    chev_line,
                    white_uv,
                    cam_pos,
                );
            }

            // Soft rising golden beacon sparkle
            let rise = (p * std::f32::consts::PI).sin();
            let spark_pos = center + Vec3::Y * (0.12 + 0.56 * p);
            let pin_scale = ((p * 5.0).min(1.0) * (1.0 - p * 0.55)).max(0.0);
            if pin_scale > 0.05 {
                let pin_mat = Mat4::from_translation(spark_pos)
                    * Mat4::from_rotation_y(time_s * 3.8 + marker.id as f32)
                    * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_4)
                    * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4);
                push_entity_box_uv(
                    entity_out,
                    pin_mat,
                    Vec3::splat(0.14 * pin_scale),
                    cam_pos,
                    [white_uv; 6],
                    pack_rgba8(gold[0], gold[1], gold[2], 1.0),
                    FULL_BRIGHT_LIGHT,
                );
            }
            push_additive_billboard(
                additive_out,
                spark_pos,
                0.34 * (0.5 + 0.5 * rise) * fade,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(cream[0], cream[1], cream[2], fade * 0.85),
            );
            push_line(
                debug_lines,
                center + Vec3::Y * 0.04,
                spark_pos + Vec3::Y * 0.25,
                cam_pos,
                pack_argb8(gold[0], gold[1], gold[2], fade * 0.78),
                2.0,
            );
        }
    }
}

/// Appends a kinetic white-hot 3D hit impact flash billboard and 6 radial flying spark streaks
/// at `spark.pos` upon melee, ranged, or artifact strikes.
#[allow(clippy::too_many_arguments)]
pub fn push_dungeons_impact_spark(
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    spark: &studio_gameplay::DungeonsImpactSpark,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    let p = spark.progress();
    let fade = (1.0 - p).powf(0.7);
    if fade <= 0.02 {
        return;
    }

    let ease_out = 1.0 - (1.0 - p).powi(2);

    // 1. Bright white-hot impact flash billboard + colored outer halo
    let size = if spark.is_crit { 0.85 } else { 0.52 } * (1.0 - p * 0.45);
    let halo_size = size * 1.42;
    push_additive_billboard(
        additive_out,
        spark.pos,
        halo_size,
        cam_pos,
        cam_right,
        cam_up,
        white_uv,
        pack_rgba8(spark.rgb[0], spark.rgb[1], spark.rgb[2], (fade * 0.62).min(0.85)),
    );
    push_additive_billboard(
        additive_out,
        spark.pos,
        size,
        cam_pos,
        cam_right,
        cam_up,
        white_uv,
        pack_rgba8(1.0, 0.98, 0.92, (fade * 0.95).min(1.0)),
    );

    // Extra crisp X-starburst cross flare on Critical Hits
    if spark.is_crit {
        let diag_a = (cam_right + cam_up).normalize_or(cam_right);
        let diag_b = (cam_right - cam_up).normalize_or(cam_up);
        let cross_len = size * 2.15;
        let cross_w = size * 0.16;
        let crit_col = pack_rgba8(1.0, 0.94, 0.56, (fade * 0.88).min(0.98));
        for (axis, perp) in [(diag_a, diag_b), (diag_b, diag_a)] {
            push_additive_quad_grad(
                additive_out,
                spark.pos - axis * cross_len - perp * cross_w,
                crit_col,
                spark.pos + axis * cross_len - perp * cross_w,
                crit_col,
                spark.pos + axis * cross_len + perp * cross_w,
                crit_col,
                spark.pos - axis * cross_len + perp * cross_w,
                crit_col,
                cam_pos,
                white_uv,
            );
        }
    }

    // 2. 6 radial flying spark streaks fanning outward along spark.dir + orthogonal spray vectors
    let dir = spark.dir.normalize_or(Vec3::Y);
    let up_hint = if dir.y.abs() > 0.90 { Vec3::X } else { Vec3::Y };
    let ortho_u = dir.cross(up_hint).normalize_or(Vec3::X);
    let ortho_v = dir.cross(ortho_u).normalize_or(Vec3::Z);

    let max_travel = if spark.is_crit { 1.65 } else { 1.15 };
    let base_streak_len = (if spark.is_crit { 0.54 } else { 0.38 }) * (1.0 - p * 0.42);
    let half_w = (if spark.is_crit { 0.068 } else { 0.048 }) * fade.max(0.28);
    let line_w = if spark.is_crit { 2.6 } else { 2.0 };
    let head_col = pack_rgba8(1.0, 0.97, 0.86, (fade * 0.95).min(1.0));
    let tail_col = pack_rgba8(spark.rgb[0], spark.rgb[1], spark.rgb[2], (fade * 0.14).min(0.35));
    let line_argb = pack_argb8(
        (spark.rgb[0] * 0.55 + 0.45).min(1.0),
        (spark.rgb[1] * 0.55 + 0.45).min(1.0),
        (spark.rgb[2] * 0.55 + 0.45).min(1.0),
        fade * 0.96,
    );

    for k in 0..6 {
        let seed = spark.id as f32 * 2.17 + k as f32 * 1.618_034;
        let ang = (k as f32 / 6.0) * std::f32::consts::TAU + (spark.id as f32 * 0.93);
        let speed_var = 0.78 + 0.46 * (seed * 12.9898).sin().abs();
        let spread = 0.62 + 0.34 * (seed * 78.233).cos().abs();

        let spray_dir = (dir * 0.62
            + (ortho_u * ang.cos() + ortho_v * ang.sin()) * spread
            + Vec3::Y * 0.16)
            .normalize_or(dir);

        let dist = 0.16 + ease_out * max_travel * speed_var;
        let droop = Vec3::Y * (p * p * 0.36);
        let head = spark.pos + spray_dir * dist - droop;
        let tail = head - spray_dir * (base_streak_len * speed_var);

        let to_cam = (cam_pos - head).normalize_or(Vec3::Y);
        let perp = spray_dir.cross(to_cam).normalize_or(cam_right) * half_w;
        push_additive_quad_grad(
            additive_out,
            tail - perp * 0.25,
            tail_col,
            tail + perp * 0.25,
            tail_col,
            head + perp,
            head_col,
            head - perp,
            head_col,
            cam_pos,
            white_uv,
        );
        push_line(debug_lines, tail, head, cam_pos, line_argb, line_w);
    }
}

/// Appends the 3D cinematic set pieces & volumetric VFX for *"The Sign in the Dark"*
/// (`ShowcasePreset::CaveFallShort`), anchored cleanly relative to `origin` (typically `(0, 64, 0)`):
///
/// - **Element A**: High-detail 3D oak wooden signpost at `origin + (0.5, 0.0, 3.25)` facing `-Z`
///   with a raised 3D carved dark-ink sad face `:(`, worried eyebrows, eye glints, and teardrop,
///   plus an ominous shiver/tilt right before the floor gives way (`timeline_t in 4.6..6.2`).
/// - **Element B**: Expanding pre-shatter stress cracks & jittering stone dust across the trap
///   floor block (`origin + (0.5, -0.5, 0.5)`) during `5.3..break_time`, transitioning into 16
///   deterministic slow-motion tumbling stone/deepslate/mossy-cobble debris chunks and a dusty
///   cave-in puff cloud once `timeline_t >= break_time`.
/// - **Element C**: Blinding sunlit ceiling opening portal, dual-layer 35-block volumetric
///   spotlight cones, 3 crossed vertical god-ray ribbon sheets, and 28 drifting sunlit dust motes
///   pouring down into the dark cavern after `break_time`.
#[allow(clippy::too_many_arguments)]
pub fn push_cave_fall_set_and_vfx(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    origin: Vec3,
    timeline_t: f32,
    break_time: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    // ────────────────────────────────────────────────────────────────────────────────────────────
    // Element A — High-Detail 3D Wooden Signpost with Carved Sad Face `:(`
    // ────────────────────────────────────────────────────────────────────────────────────────────
    let sign_base = origin + Vec3::new(0.5, 0.0, 3.25);
    let wobble = if (4.6..=6.2).contains(&timeline_t) {
        let ramp_in = ((timeline_t - 4.6) / 0.35).clamp(0.0, 1.0);
        let ramp_out = ((6.2 - timeline_t) / 0.35).clamp(0.0, 1.0);
        let ramp = ramp_in * ramp_out;
        (timeline_t * 28.0).sin() * 0.03 * ramp
    } else {
        0.0
    };
    let sign_root = Mat4::from_translation(sign_base)
        * Mat4::from_rotation_z(wobble)
        * Mat4::from_rotation_x(wobble * 0.45);

    let dark_oak = [0.42, 0.27, 0.14];
    let post_oak = [0.36, 0.23, 0.12];
    let warm_oak = [0.68, 0.49, 0.28];
    let seam_oak = [0.50, 0.34, 0.18];
    let ink_dark = [0.12, 0.08, 0.06];
    let glint_rgb = [0.85, 0.90, 0.95];
    let tear_rgb = [0.42, 0.78, 1.0];

    // Grounded wooden post collar + vertical dark oak post (0.16 x 1.15 x 0.16, center y = 0.575)
    push_shaded_voxel_box(
        entity_out,
        sign_root * Mat4::from_translation(Vec3::new(0.0, 0.045, 0.0)),
        Vec3::new(0.22, 0.09, 0.22),
        cam_pos,
        white_uv,
        [0.30, 0.19, 0.10],
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        sign_root * Mat4::from_translation(Vec3::new(0.0, 0.575, 0.0)),
        Vec3::new(0.16, 1.15, 0.16),
        cam_pos,
        white_uv,
        post_oak,
        1.0,
    );

    // Wide oak plank signboard centered at y = 1.48
    let board_mat = sign_root * Mat4::from_translation(Vec3::new(0.0, 1.48, 0.0));
    // Outer dark oak frame border (1.50 x 0.92 x 0.09)
    push_shaded_voxel_box(
        entity_out,
        board_mat,
        Vec3::new(1.50, 0.92, 0.09),
        cam_pos,
        white_uv,
        dark_oak,
        1.0,
    );
    // Inner warm oak plank face (1.36 x 0.78 x 0.12)
    push_shaded_voxel_box(
        entity_out,
        board_mat,
        Vec3::new(1.36, 0.78, 0.12),
        cam_pos,
        white_uv,
        warm_oak,
        1.0,
    );
    // Two subtle horizontal wood-plank seam grooves across the signboard
    for seam_y in [0.13f32, -0.13f32] {
        push_shaded_voxel_box(
            entity_out,
            board_mat * Mat4::from_translation(Vec3::new(0.0, seam_y, 0.0)),
            Vec3::new(1.35, 0.018, 0.126),
            cam_pos,
            white_uv,
            seam_oak,
            1.0,
        );
    }
    // Four subtle corner wood-peg rivets on the -Z front face
    for sx in [-0.62f32, 0.62f32] {
        for sy in [-0.33f32, 0.33f32] {
            push_shaded_voxel_box(
                entity_out,
                board_mat * Mat4::from_translation(Vec3::new(sx, sy, -0.062)),
                Vec3::new(0.045, 0.045, 0.018),
                cam_pos,
                white_uv,
                [0.34, 0.21, 0.11],
                1.0,
            );
        }
    }

    // Carved 3D dark-ink sad face `:(` raised on the -Z front face (facing Steve & Shot 2 camera)
    let face_z = -0.075f32;
    for side in [-1.0f32, 1.0f32] {
        // Left & Right sad eyes (0.13 x 0.15 x 0.04 at x = +/-0.26, y = +0.11)
        push_shaded_voxel_box(
            entity_out,
            board_mat * Mat4::from_translation(Vec3::new(side * 0.26, 0.11, face_z)),
            Vec3::new(0.13, 0.15, 0.04),
            cam_pos,
            white_uv,
            ink_dark,
            1.0,
        );
        // Tiny bright sad eye glint at top-inner corner
        push_shaded_voxel_box(
            entity_out,
            board_mat
                * Mat4::from_translation(Vec3::new(
                    side * (0.26 - 0.032),
                    0.11 + 0.040,
                    face_z - 0.014,
                )),
            Vec3::new(0.042, 0.042, 0.022),
            cam_pos,
            white_uv,
            glint_rgb,
            1.0,
        );
        // Worried sad eyebrows angled downward outward above each eye
        push_shaded_voxel_box(
            entity_out,
            board_mat
                * Mat4::from_translation(Vec3::new(side * 0.27, 0.245, face_z))
                * Mat4::from_rotation_z(-side * 0.28),
            Vec3::new(0.18, 0.052, 0.04),
            cam_pos,
            white_uv,
            ink_dark,
            1.0,
        );
    }

    // Subtle glowing cyan teardrop pixel below the left eye (viewer's left on -Z face)
    push_shaded_voxel_box(
        entity_out,
        board_mat * Mat4::from_translation(Vec3::new(0.28, -0.018, face_z)),
        Vec3::new(0.062, 0.088, 0.04),
        cam_pos,
        white_uv,
        tear_rgb,
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        board_mat * Mat4::from_translation(Vec3::new(0.268, 0.002, face_z - 0.014)),
        Vec3::new(0.024, 0.028, 0.020),
        cam_pos,
        white_uv,
        [0.82, 0.96, 1.0],
        1.0,
    );

    // Bold downturned sad frown arc: 7 connected dark voxel blocks across x = -0.34..+0.34,
    // peaking at y = -0.09 in the center and curving down to y = -0.24 at both outer corners.
    for k in 0..7usize {
        let u = (k as f32 - 3.0) / 3.0;
        let fx = u * 0.34;
        let fy = -0.09 - 0.15 * u * u;
        push_shaded_voxel_box(
            entity_out,
            board_mat * Mat4::from_translation(Vec3::new(fx, fy, face_z)),
            Vec3::new(0.135, 0.088, 0.04),
            cam_pos,
            white_uv,
            ink_dark,
            1.0,
        );
    }

    // ────────────────────────────────────────────────────────────────────────────────────────────
    // Element B — Trap Floor Cracks & Slow-Motion Shattering Stone Debris
    // ────────────────────────────────────────────────────────────────────────────────────────────
    let trap = origin + Vec3::new(0.5, -0.5, 0.5);

    if break_time > 5.3 && timeline_t >= 5.3 && timeline_t < break_time {
        // Pre-shatter expanding dark fracture lines & jittering dust sparks across top surface
        let crack_p = ((timeline_t - 5.3) / (break_time - 5.3)).clamp(0.0, 1.0);
        let surf_y = trap.y + 0.53; // origin.y + 0.03
        let surf_center = Vec3::new(trap.x, surf_y, trap.z);
        let jitter_amp = 0.008 + 0.022 * crack_p;
        let crack_argb = pack_argb8(0.06, 0.05, 0.05, 0.85 + 0.15 * crack_p);
        let crack_w = 2.4 + 2.0 * crack_p;

        let mut outer_pts = [Vec3::ZERO; 6];
        for (i, slot) in outer_pts.iter_mut().enumerate() {
            let fi = i as f32;
            let base_ang = (fi / 6.0) * std::f32::consts::TAU + 0.27;
            let bend_ang = base_ang + if i % 2 == 0 { 0.24 } else { -0.22 };
            let reach = 0.16 + 0.52 * crack_p * (0.82 + 0.24 * (fi * 2.13).sin().abs());
            let jx = (timeline_t * 54.0 + fi * 3.7).sin() * jitter_amp;
            let jz = (timeline_t * 49.0 + fi * 5.1).cos() * jitter_amp;

            let mid = surf_center
                + Vec3::new(
                    base_ang.cos() * reach * 0.48 + jx * 0.5,
                    0.0,
                    base_ang.sin() * reach * 0.48 + jz * 0.5,
                );
            let tip = surf_center
                + Vec3::new(
                    bend_ang.cos() * reach + jx,
                    0.0,
                    bend_ang.sin() * reach + jz,
                );
            *slot = tip;

            push_line(debug_lines, surf_center, mid, cam_pos, crack_argb, crack_w);
            push_line(debug_lines, mid, tip, cam_pos, crack_argb, crack_w * 0.88);

            // Crisp 3D dark fracture strips embedded flush on top of the stone trap block
            for (seg_a, seg_b, seg_scale) in [(surf_center, mid, 1.0f32), (mid, tip, 0.78f32)] {
                let delta = seg_b - seg_a;
                let seg_len = delta.length();
                if seg_len > 1e-3 {
                    let yaw = delta.x.atan2(delta.z);
                    let seg_mid = (seg_a + seg_b) * 0.5 - Vec3::Y * 0.006;
                    let strip_mat =
                        Mat4::from_translation(seg_mid) * Mat4::from_rotation_y(yaw);
                    push_shaded_voxel_box(
                        entity_out,
                        strip_mat,
                        Vec3::new((0.028 + 0.024 * crack_p) * seg_scale, 0.014, seg_len),
                        cam_pos,
                        white_uv,
                        [0.09, 0.08, 0.08],
                        1.0,
                    );
                }
            }
        }

        // Cross-fracture spiderweb ring as stress peaks
        if crack_p > 0.35 {
            let ring_fade = ((crack_p - 0.35) / 0.65).clamp(0.0, 1.0);
            let ring_argb = pack_argb8(0.08, 0.07, 0.07, 0.75 * ring_fade);
            for i in 0..6usize {
                let a = surf_center.lerp(outer_pts[i], 0.62);
                let b = surf_center.lerp(outer_pts[(i + 1) % 6], 0.62);
                push_line(debug_lines, a, b, cam_pos, ring_argb, 1.8 + ring_fade);
            }
        }

        // Jittering glowing dust sparks + tiny rattling stone chips across the cracking surface
        for i in 0..10usize {
            let seed = 17.3 + i as f32 * 2.618;
            let h1 = (seed * 12.9898).sin().fract().abs();
            let h2 = (seed * 78.233).sin().fract().abs();
            let ang = h1 * std::f32::consts::TAU + timeline_t * (1.8 + h2 * 2.4);
            let rad = (0.10 + 0.44 * h2) * (0.45 + 0.55 * crack_p);
            let hop = ((timeline_t * (12.0 + 9.0 * h1) + seed).sin().abs()) * (0.04 + 0.20 * crack_p);
            let spark_pos = surf_center + Vec3::new(ang.cos() * rad, hop, ang.sin() * rad);
            push_additive_billboard(
                additive_out,
                spark_pos,
                0.045 + 0.045 * crack_p,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(0.96, 0.88, 0.66, 0.35 + 0.50 * crack_p),
            );

            if i < 4 {
                let chip_mat = Mat4::from_translation(spark_pos + Vec3::Y * 0.02)
                    * Mat4::from_rotation_x(timeline_t * 9.0 + seed)
                    * Mat4::from_rotation_y(timeline_t * 7.5 + seed * 1.4);
                let sz = 0.055 + 0.032 * h1;
                push_shaded_voxel_box(
                    entity_out,
                    chip_mat,
                    Vec3::new(sz, sz * 0.72, sz * 0.92),
                    cam_pos,
                    white_uv,
                    if i % 2 == 0 {
                        [0.48, 0.49, 0.52]
                    } else {
                        [0.34, 0.35, 0.38]
                    },
                    1.0,
                );
            }
        }
    } else if timeline_t >= break_time {
        // Post-shatter slow-motion tumbling stone debris + cave-in dust cloud
        let raw_age = (timeline_t - break_time).max(0.0);
        let slow_age = if raw_age <= 0.6 {
            raw_age
        } else {
            0.6 + (raw_age - 0.6) * 0.22
        };

        let burst_origin = origin + Vec3::new(0.5, -0.4, 0.5);
        let debris_palette: [[f32; 3]; 5] = [
            [0.52, 0.53, 0.55], // Stone
            [0.44, 0.45, 0.47], // Cobblestone
            [0.29, 0.30, 0.34], // Deepslate
            [0.36, 0.46, 0.32], // Mossy cobble
            [0.45, 0.35, 0.25], // Cracked earth / turf
        ];

        for i in 0..16usize {
            let fi = i as f32;
            let seed = 41.7 + fi * 1.618_034;
            let h1 = (seed * 12.9898).sin().fract().abs();
            let h2 = (seed * 78.233).sin().fract().abs();
            let h3 = (seed * 37.719).sin().fract().abs();

            let angle = (fi / 16.0) * std::f32::consts::TAU + (h3 - 0.5) * 0.42;
            let r_init = 0.08 + 0.34 * h1;
            let r_burst = (0.34 + 0.84 * h2) * (1.0 - (-slow_age * 2.1).exp());
            let r = r_init + r_burst;

            let grav_scale = 0.88 + 0.24 * h1;
            let y_init_off = (h2 - 0.45) * 0.36;
            let chunk_pos = Vec3::new(
                burst_origin.x + angle.cos() * r,
                burst_origin.y + y_init_off - 0.5 * 12.5 * grav_scale * slow_age * slow_age,
                burst_origin.z + angle.sin() * r,
            );

            let rx0 = h1 * std::f32::consts::TAU;
            let ry0 = h2 * std::f32::consts::TAU;
            let rz0 = h3 * std::f32::consts::TAU;
            let wx = (if i % 2 == 0 { 1.0 } else { -1.0 }) * (2.6 + 3.4 * h1);
            let wy = (if i % 3 == 0 { -1.0 } else { 1.0 }) * (2.2 + 3.1 * h2);
            let wz = (if i % 4 < 2 { 1.0 } else { -1.0 }) * (1.9 + 2.9 * h3);

            let chunk_mat = Mat4::from_translation(chunk_pos)
                * Mat4::from_rotation_x(rx0 + wx * slow_age)
                * Mat4::from_rotation_y(ry0 + wy * slow_age)
                * Mat4::from_rotation_z(rz0 + wz * slow_age);

            let base_sz = 0.16 + 0.22 * h3;
            let chunk_size = Vec3::new(
                base_sz,
                base_sz * (0.76 + 0.28 * h2),
                base_sz * (0.82 + 0.26 * h1),
            );
            push_shaded_voxel_box(
                entity_out,
                chunk_mat,
                chunk_size,
                cam_pos,
                white_uv,
                debris_palette[i % debris_palette.len()],
                1.0,
            );
        }

        // Soft dusty cave-in puff cloud at the broken hole during raw_age in 0.0..1.4
        if raw_age < 1.4 {
            let dust_p = (raw_age / 1.4).clamp(0.0, 1.0);
            let dust_in = (raw_age / 0.12).clamp(0.0, 1.0);
            let dust_fade = (1.0 - dust_p).powf(1.35) * dust_in;
            let puff_origin = origin + Vec3::new(0.5, -0.25, 0.5);

            for i in 0..12usize {
                let fi = i as f32;
                let seed = 89.1 + fi * 2.37;
                let h1 = (seed * 12.9898).sin().fract().abs();
                let h2 = (seed * 78.233).sin().fract().abs();
                let ang = (fi / 12.0) * std::f32::consts::TAU + h1 * 0.5;
                let spread = (0.30 + 1.25 * dust_p) * (0.65 + 0.45 * h2);
                let drift_y = (h1 - 0.62) * (0.35 + 1.10 * dust_p);
                let puff_pos = puff_origin + Vec3::new(ang.cos() * spread, drift_y, ang.sin() * spread);
                let half_sz = (0.24 + 0.40 * dust_p) * (0.82 + 0.32 * h1);
                push_additive_billboard(
                    additive_out,
                    puff_pos,
                    half_sz,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.76, 0.72, 0.64, (0.34 * dust_fade).clamp(0.0, 0.45)),
                );
            }
        }
    }

    // ────────────────────────────────────────────────────────────────────────────────────────────
    // Element C — Volumetric Spotlight God-Ray Beam from the Broken Ceiling Hole
    // ────────────────────────────────────────────────────────────────────────────────────────────
    if timeline_t >= break_time {
        let beam_fade = ((timeline_t - break_time) / 0.35).clamp(0.0, 1.0);
        if beam_fade > 1e-3 {
            // 1. Sunlit Sky Opening Portal right inside the broken ceiling hole
            let hole_pos = origin + Vec3::new(0.5, -0.15, 0.5);
            let portal_half = 0.72f32; // 1.44 x 1.44
            let portal_col = pack_rgba8(1.0, 0.96, 0.84, (0.58 * beam_fade).clamp(0.0, 0.75));
            push_additive_quad_grad(
                additive_out,
                hole_pos + Vec3::new(-portal_half, 0.0, -portal_half),
                portal_col,
                hole_pos + Vec3::new(portal_half, 0.0, -portal_half),
                portal_col,
                hole_pos + Vec3::new(portal_half, 0.0, portal_half),
                portal_col,
                hole_pos + Vec3::new(-portal_half, 0.0, portal_half),
                portal_col,
                cam_pos,
                white_uv,
            );
            // Warm inner sky core
            let core_half = 0.48f32;
            let core_col = pack_rgba8(1.0, 0.99, 0.92, (0.82 * beam_fade).clamp(0.0, 0.90));
            let core_pos = hole_pos + Vec3::Y * 0.03;
            push_additive_quad_grad(
                additive_out,
                core_pos + Vec3::new(-core_half, 0.0, -core_half),
                core_col,
                core_pos + Vec3::new(core_half, 0.0, -core_half),
                core_col,
                core_pos + Vec3::new(core_half, 0.0, core_half),
                core_col,
                core_pos + Vec3::new(-core_half, 0.0, core_half),
                core_col,
                cam_pos,
                white_uv,
            );
            // Soft sunlit bloom halo beneath the opening
            push_additive_billboard(
                additive_out,
                hole_pos - Vec3::Y * 0.25,
                1.20,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(1.0, 0.93, 0.74, (0.20 * beam_fade).clamp(0.0, 0.30)),
            );

            // 2. Translucent Dual-Layer Volumetric Spotlight Cone beaming straight down 34 blocks
            //    Keep alpha >= 0.16 so Iris/Complementary shader packs never alpha-discard the
            //    cone, while controlling volumetric luminance cleanly via warm golden RGB!
            let apex = origin + Vec3::new(0.5, 0.8, 0.5);
            push_volumetric_spot_cone(
                additive_out,
                apex,
                Vec3::NEG_Y,
                34.0,
                14.0,
                [0.24, 0.21, 0.13],
                0.38 * beam_fade,
                white_uv,
                cam_pos,
            );
            push_volumetric_spot_cone(
                additive_out,
                apex,
                Vec3::NEG_Y,
                33.0,
                6.8,
                [0.40, 0.35, 0.22],
                0.42 * beam_fade,
                white_uv,
                cam_pos,
            );

            // 3. Two Crossed Vertical God-Ray Ribbon Sheets (0° and 90°)
            //    Alpha stays >= 0.14 across the visible shaft while RGB fades smoothly downward.
            let stops: [(f32, f32, f32, [f32; 3]); 4] = [
                (0.10, 0.68, 0.28, [0.46, 0.41, 0.28]),
                (9.50, 1.70, 0.22, [0.34, 0.30, 0.19]),
                (21.50, 2.75, 0.18, [0.22, 0.19, 0.12]),
                (35.00, 3.80, 0.14, [0.06, 0.05, 0.03]),
            ];
            let shaft_xz = Vec3::new(origin.x + 0.5, 0.0, origin.z + 0.5);
            for plane_idx in 0..2usize {
                let ang = (plane_idx as f32) * std::f32::consts::FRAC_PI_2 + 0.38;
                let dir_xz = Vec3::new(ang.cos(), 0.0, ang.sin());
                for seg in 0..3usize {
                    let (d0, hw0, a0, rgb0) = stops[seg];
                    let (d1, hw1, a1, rgb1) = stops[seg + 1];
                    let y0 = origin.y - d0;
                    let y1 = origin.y - d1;
                    let c_top = Vec3::new(shaft_xz.x, y0, shaft_xz.z);
                    let c_bot = Vec3::new(shaft_xz.x, y1, shaft_xz.z);
                    let col_top = pack_rgba8(rgb0[0], rgb0[1], rgb0[2], (a0 * beam_fade).clamp(0.0, 0.40));
                    let col_bot = pack_rgba8(rgb1[0], rgb1[1], rgb1[2], (a1 * beam_fade).clamp(0.0, 0.40));
                    push_additive_quad_grad(
                        additive_out,
                        c_bot - dir_xz * hw1,
                        col_bot,
                        c_bot + dir_xz * hw1,
                        col_bot,
                        c_top + dir_xz * hw0,
                        col_top,
                        c_top - dir_xz * hw0,
                        col_top,
                        cam_pos,
                        white_uv,
                    );
                }
            }

            // 4. 28 Sunlit Floating Dust Motes drifting slowly inside the spotlight cone
            let tan_outer = 14.0_f32.to_radians().tan();
            let y_min = origin.y - 30.0;
            let y_max = origin.y - 1.5;
            for i in 0..28usize {
                let fi = i as f32;
                let seed = 131.4 + fi * 1.618_034;
                let h1 = (seed * 12.9898).sin().fract().abs();
                let h2 = (seed * 78.233).sin().fract().abs();
                let h3 = (seed * 37.719).sin().fract().abs();

                let y_base = y_max - ((fi + h1) / 28.0) * (y_max - y_min);
                let bob = (timeline_t * (0.42 + 0.34 * h2) + seed).sin() * 0.34;
                let mote_y = (y_base + bob).clamp(y_min, y_max);

                let depth = (apex.y - mote_y).max(0.5);
                let cone_r_at_y = 0.14 + depth * tan_outer;
                let max_r = (cone_r_at_y * 0.82).min(3.6);
                let rad = (0.14 + 0.86 * h2.sqrt()) * max_r;
                let ang = h3 * std::f32::consts::TAU
                    + timeline_t * (0.18 + 0.16 * h1) * if i % 2 == 0 { 1.0 } else { -1.0 };

                let mote_pos = Vec3::new(
                    apex.x + ang.cos() * rad,
                    mote_y,
                    apex.z + ang.sin() * rad,
                );
                let twinkle = 0.45 + 0.55 * (timeline_t * (2.1 + 2.3 * h3) + seed * 3.1).sin().abs();
                let half_sz = (0.045 + 0.055 * h1) * (0.85 + 0.25 * twinkle);
                let alpha = ((0.40 + 0.45 * twinkle) * beam_fade).clamp(0.0, 0.90);
                push_additive_billboard(
                    additive_out,
                    mote_pos,
                    half_sz,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.93, 0.72, alpha),
                );
                // Crisp sunlit 3D dust mote micro-cube inside `entity_out` so sparkling motes
                // are also visible under Iris/Complementary shader packs!
                let cube_sz = 0.042 + 0.036 * h1;
                push_shaded_voxel_box(
                    entity_out,
                    Mat4::from_translation(mote_pos)
                        * Mat4::from_rotation_y(timeline_t * 0.8 + seed),
                    Vec3::splat(cube_sz),
                    cam_pos,
                    white_uv,
                    [1.0, 0.94, 0.72],
                    1.0,
                );
            }
        }
    }
}

/// Transforms a Horizon `item_preview_mesh` vertex slice by `world_mat` and rebases positions
/// relative to `cam_pos`, appending ready-to-render quads directly into `extra_entity_verts`.
///
/// Uses the inverse-transpose normal matrix so non-uniform scales (such as flat 2D item cards)
/// retain crisp outward lighting normals while preserving Horizon's back-face culling flag.
pub fn push_transformed_item_mesh(
    out: &mut Vec<Vertex>,
    verts: &[Vertex],
    world_mat: Mat4,
    cam_pos: Vec3,
) {
    if verts.is_empty() {
        return;
    }
    let m3 = Mat3::from_mat4(world_mat);
    let normal_mat = if m3.determinant().abs() > 1e-8 {
        m3.inverse().transpose()
    } else {
        m3
    };
    out.reserve(verts.len());
    for v in verts {
        let wp = world_mat.transform_point3(Vec3::from_array(v.pos));
        if !wp.is_finite() {
            continue;
        }
        let n_in = Vec3::new(
            f32::from(v.normal[0]),
            f32::from(v.normal[1]),
            f32::from(v.normal[2]),
        );
        let packed_n = if n_in.length_squared() > 0.5 {
            let n_out = (normal_mat * n_in).normalize_or(Vec3::Y);
            [
                (n_out.x * 127.0).round().clamp(-127.0, 127.0) as i8,
                (n_out.y * 127.0).round().clamp(-127.0, 127.0) as i8,
                (n_out.z * 127.0).round().clamp(-127.0, 127.0) as i8,
                v.normal[3],
            ]
        } else {
            v.normal
        };
        out.push(Vertex {
            pos: (wp - cam_pos).to_array(),
            uv: v.uv,
            layer: v.layer,
            color: v.color,
            light: if v.light == 0 { FULL_BRIGHT_LIGHT } else { v.light },
            normal: packed_n,
            glint_uv: v.glint_uv,
        });
    }
}

/// Returns `true` when `item_id` is a handheld weapon/tool/rod whose sprite diagonal should align
/// forward-upward in the actor's grip plane (`YZ`).
fn is_handheld_tool_or_weapon(bare: &str) -> bool {
    bare.ends_with("_sword")
        || bare.ends_with("_axe")
        || bare.ends_with("_pickaxe")
        || bare.ends_with("_shovel")
        || bare.ends_with("_hoe")
        || bare.ends_with("_rod")
        || bare.ends_with("_torch")
        || matches!(
            bare,
            "trident"
                | "mace"
                | "bow"
                | "crossbow"
                | "torch"
                | "stick"
                | "bone"
                | "shears"
                | "spyglass"
                | "brush"
                | "flint_and_steel"
                | "carrot_on_a_stick"
                | "warped_fungus_on_a_stick"
                | "lead"
        )
}

/// Returns `true` when `item_id` mounted in the `Head` equipment slot should be rendered via its
/// real 3D `item_preview_mesh` (e.g. `carved_pumpkin`, `skeleton_skull`, `zombie_head`, blocks)
/// rather than synthetic layered Minecraft helmet plates.
pub fn is_non_helmet_head_item(item_id: &str) -> bool {
    let lower = item_id.trim().to_ascii_lowercase();
    let bare = lower
        .rsplit_once(':')
        .map(|(_, r)| r)
        .unwrap_or(lower.as_str());
    !(bare.ends_with("_helmet") || bare.ends_with("_cap") || bare == "turtle_helmet")
}

/// Computes the canonical local-space transform for a held item mounted at
/// `bone.hand_socket_world_matrix()` (`RightArm` main hand or `LeftArm` off hand).
pub fn held_item_local_matrix(
    item_id: &str,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    is_offhand: bool,
) -> Mat4 {
    let lower = item_id.trim().to_ascii_lowercase();
    let bare = lower
        .rsplit_once(':')
        .map(|(_, r)| r)
        .unwrap_or(lower.as_str());
    let extents = (Vec3::from_array(bounds_max) - Vec3::from_array(bounds_min)).abs();
    let max_dim = extents.max_element().max(0.15);

    if bare == "shield" {
        let side = if is_offhand { 1.0f32 } else { -1.0f32 };
        let scale = (0.94 / max_dim).clamp(0.75, 1.85);
        return Mat4::from_translation(Vec3::new(side * 0.14, 0.10, 0.14))
            * Mat4::from_rotation_y(side * 0.42)
            * Mat4::from_rotation_x(0.08)
            * Mat4::from_scale(Vec3::splat(scale));
    }

    if is_handheld_tool_or_weapon(bare) {
        let scale = (0.84 / max_dim).clamp(0.58, 1.65);
        return Mat4::from_translation(Vec3::new(0.0, 0.06, 0.24))
            * Mat4::from_rotation_x(0.36)
            * Mat4::from_rotation_y(-std::f32::consts::FRAC_PI_2)
            * Mat4::from_scale(Vec3::splat(scale));
    }

    let scale = (0.44 / max_dim).clamp(0.45, 1.15);
    Mat4::from_translation(Vec3::new(0.0, 0.04, 0.14))
        * Mat4::from_rotation_x(0.18)
        * Mat4::from_scale(Vec3::splat(scale))
}

/// Computes the world-space transform for a non-helmet item (`carved_pumpkin`, `skeleton_skull`,
/// `creeper_head`, etc.) mounted cleanly over a rigged actor's `BoneId::Head`.
pub fn head_mounted_item_world_matrix(
    head_bone: &EvaluatedBone,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
) -> Mat4 {
    let extents = (Vec3::from_array(bounds_max) - Vec3::from_array(bounds_min)).abs();
    let max_dim = extents.max_element().max(0.15);
    let scale = (0.58 / max_dim).clamp(0.45, 1.35);
    head_bone.world_matrix
        * Mat4::from_translation(Vec3::new(0.0, 0.26, 0.0))
        * Mat4::from_scale(Vec3::splat(scale))
}

/// Returns `(primary_rgb, highlight_rgb, trim_rgb)` for a Minecraft armor tier ID.
fn armor_material_colors(item_id: &str) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let lower = item_id.trim().to_ascii_lowercase();
    let bare = lower
        .rsplit_once(':')
        .map(|(_, r)| r)
        .unwrap_or(lower.as_str());

    if bare.contains("netherite") {
        ([0.29, 0.26, 0.29], [0.43, 0.39, 0.44], [0.18, 0.16, 0.19])
    } else if bare.contains("diamond") {
        ([0.24, 0.84, 0.82], [0.54, 0.96, 0.94], [0.14, 0.56, 0.60])
    } else if bare.contains("gold") {
        ([0.96, 0.80, 0.22], [1.00, 0.93, 0.52], [0.72, 0.52, 0.10])
    } else if bare.contains("iron") {
        ([0.82, 0.84, 0.87], [0.95, 0.96, 0.98], [0.54, 0.56, 0.60])
    } else if bare.contains("chainmail") {
        ([0.62, 0.65, 0.69], [0.78, 0.80, 0.84], [0.38, 0.40, 0.44])
    } else if bare.contains("leather") {
        ([0.60, 0.38, 0.23], [0.74, 0.50, 0.32], [0.42, 0.25, 0.14])
    } else if bare.contains("turtle") {
        ([0.28, 0.72, 0.36], [0.48, 0.86, 0.52], [0.17, 0.48, 0.24])
    } else if bare.contains("copper") {
        if bare.contains("oxidized") {
            ([0.32, 0.66, 0.56], [0.48, 0.80, 0.70], [0.22, 0.48, 0.42])
        } else if bare.contains("weathered") {
            ([0.44, 0.62, 0.48], [0.58, 0.76, 0.60], [0.30, 0.44, 0.34])
        } else {
            ([0.82, 0.46, 0.30], [0.95, 0.62, 0.42], [0.56, 0.30, 0.19])
        }
    } else if bare.contains("elytra") {
        ([0.55, 0.56, 0.64], [0.74, 0.76, 0.82], [0.32, 0.33, 0.40])
    } else {
        ([0.74, 0.76, 0.80], [0.88, 0.90, 0.94], [0.48, 0.50, 0.56])
    }
}

/// Emits a directionally shaded 3D armor plate cuboid so plates read with sculptural depth.
#[inline]
fn push_armor_box(
    out: &mut Vec<Vertex>,
    transform: Mat4,
    size: Vec3,
    rgb: [f32; 3],
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    // 0: +Z Front, 1: -Z Back, 2: +X Left, 3: -X Right, 4: +Y Top, 5: -Y Bottom
    const FACE_SHADE: [f32; 6] = [0.96, 0.86, 0.82, 0.82, 1.05, 0.68];
    let face_colors = FACE_SHADE.map(|k| {
        pack_rgba8(
            (rgb[0] * k).min(1.0),
            (rgb[1] * k).min(1.0),
            (rgb[2] * k).min(1.0),
            1.0,
        )
    });
    push_entity_box_face_colors(
        out,
        transform,
        size,
        cam_pos,
        [white_uv; 6],
        face_colors,
        FULL_BRIGHT_LIGHT,
    );
}

/// Builds crisp Minecraft-proportioned layered 3D armor geometry (Helmet, Chestplate + shoulder
/// pauldrons / twin angled Elytra wings, Leggings, and Boots) attached directly to a rigged
/// actor's evaluated skeleton `bones`.
///
/// Non-helmet head items (e.g. `carved_pumpkin`, `skeleton_skull`) are intentionally skipped here
/// so the caller can render their authentic `item_preview_mesh` via [`head_mounted_item_world_matrix`].
pub fn build_actor_armor_vertices(
    out: &mut Vec<Vertex>,
    bones: &[EvaluatedBone],
    equipment: &ActorEquipment,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let find_bone = |id: BoneId| -> Option<&EvaluatedBone> { bones.iter().find(|b| b.id == id) };

    // 1. Helmet (open-face Minecraft helm with crown, backplate, cheek guards, nose bridge & brow trim)
    if let Some(head_id) = equipment.head.as_deref()
        && !is_non_helmet_head_item(head_id)
        && let Some(head) = find_bone(BoneId::Head)
    {
        let (primary, highlight, trim) = armor_material_colors(head_id);
        let m = head.world_matrix;
        // Crown cap
        push_armor_box(
            out,
            m * Mat4::from_translation(Vec3::new(0.0, 0.455, 0.0)),
            Vec3::new(0.585, 0.19, 0.585),
            primary,
            white_uv,
            cam_pos,
        );
        // Back skull plate
        push_armor_box(
            out,
            m * Mat4::from_translation(Vec3::new(0.0, 0.255, -0.25)),
            Vec3::new(0.585, 0.54, 0.09),
            primary,
            white_uv,
            cam_pos,
        );
        // Left & right cheek/temple guards (leave eyes & mouth cleanly visible)
        for sign in [-1.0f32, 1.0] {
            push_armor_box(
                out,
                m * Mat4::from_translation(Vec3::new(sign * 0.252, 0.255, 0.01)),
                Vec3::new(0.088, 0.50, 0.48),
                primary,
                white_uv,
                cam_pos,
            );
        }
        // Center nose-bridge visor guard + brow rim
        push_armor_box(
            out,
            m * Mat4::from_translation(Vec3::new(0.0, 0.34, 0.265)),
            Vec3::new(0.105, 0.165, 0.075),
            highlight,
            white_uv,
            cam_pos,
        );
        push_armor_box(
            out,
            m * Mat4::from_translation(Vec3::new(0.0, 0.385, 0.0)),
            Vec3::new(0.60, 0.06, 0.60),
            trim,
            white_uv,
            cam_pos,
        );
    }

    // 2. Chestplate (+ shoulder pauldrons on arms) OR twin angled Elytra wings on Body
    if let Some(chest_id) = equipment.chest.as_deref()
        && let Some(body) = find_bone(BoneId::Body)
    {
        let (primary, highlight, trim) = armor_material_colors(chest_id);
        let lower = chest_id.to_ascii_lowercase();
        if lower.contains("elytra") {
            for sign in [-1.0f32, 1.0] {
                let wing_mat = body.world_matrix
                    * Mat4::from_translation(Vec3::new(sign * 0.19, 0.66, -0.17))
                    * Mat4::from_rotation_x(-0.24)
                    * Mat4::from_rotation_z(sign * 0.26)
                    * Mat4::from_translation(Vec3::new(sign * 0.08, -0.42, -0.02));
                push_armor_box(
                    out,
                    wing_mat,
                    Vec3::new(0.36, 0.90, 0.055),
                    primary,
                    white_uv,
                    cam_pos,
                );
                push_armor_box(
                    out,
                    wing_mat * Mat4::from_translation(Vec3::new(sign * 0.02, 0.04, -0.025)),
                    Vec3::new(0.24, 0.72, 0.03),
                    highlight,
                    white_uv,
                    cam_pos,
                );
                push_armor_box(
                    out,
                    wing_mat * Mat4::from_translation(Vec3::new(sign * 0.165, 0.0, 0.0)),
                    Vec3::new(0.05, 0.90, 0.065),
                    trim,
                    white_uv,
                    cam_pos,
                );
            }
        } else {
            let m = body.world_matrix;
            // Main torso cuirass
            push_armor_box(
                out,
                m * Mat4::from_translation(Vec3::new(0.0, 0.39, 0.0)),
                Vec3::new(0.575, 0.72, 0.325),
                primary,
                white_uv,
                cam_pos,
            );
            // Front sternum crest highlight
            push_armor_box(
                out,
                m * Mat4::from_translation(Vec3::new(0.0, 0.49, 0.165)),
                Vec3::new(0.40, 0.30, 0.045),
                highlight,
                white_uv,
                cam_pos,
            );
            // Waist strap & collar trim
            push_armor_box(
                out,
                m * Mat4::from_translation(Vec3::new(0.0, 0.095, 0.0)),
                Vec3::new(0.59, 0.105, 0.34),
                trim,
                white_uv,
                cam_pos,
            );
            push_armor_box(
                out,
                m * Mat4::from_translation(Vec3::new(0.0, 0.735, 0.0)),
                Vec3::new(0.38, 0.055, 0.34),
                trim,
                white_uv,
                cam_pos,
            );

            // Shoulder pauldrons attached to RightArm & LeftArm
            for arm_id in [BoneId::RightArm, BoneId::LeftArm] {
                if let Some(arm) = find_bone(arm_id) {
                    push_armor_box(
                        out,
                        arm.world_matrix * Mat4::from_translation(Vec3::new(0.0, -0.025, 0.0)),
                        Vec3::new(0.315, 0.35, 0.315),
                        primary,
                        white_uv,
                        cam_pos,
                    );
                    push_armor_box(
                        out,
                        arm.world_matrix * Mat4::from_translation(Vec3::new(0.0, 0.13, 0.0)),
                        Vec3::new(0.338, 0.078, 0.338),
                        trim,
                        white_uv,
                        cam_pos,
                    );
                }
            }
        }
    }

    // 3. Leggings (pelvis belt + front buckle on Body, upper thigh greaves on RightLeg / LeftLeg)
    if let Some(legs_id) = equipment.legs.as_deref() {
        let (primary, highlight, trim) = armor_material_colors(legs_id);
        if let Some(body) = find_bone(BoneId::Body) {
            push_armor_box(
                out,
                body.world_matrix * Mat4::from_translation(Vec3::new(0.0, 0.075, 0.0)),
                Vec3::new(0.555, 0.21, 0.305),
                primary,
                white_uv,
                cam_pos,
            );
            push_armor_box(
                out,
                body.world_matrix * Mat4::from_translation(Vec3::new(0.0, 0.095, 0.155)),
                Vec3::new(0.13, 0.10, 0.045),
                highlight,
                white_uv,
                cam_pos,
            );
        }
        for leg_id in [BoneId::RightLeg, BoneId::LeftLeg] {
            if let Some(leg) = find_bone(leg_id) {
                push_armor_box(
                    out,
                    leg.world_matrix * Mat4::from_translation(Vec3::new(0.0, -0.215, 0.0)),
                    Vec3::new(0.295, 0.43, 0.295),
                    primary,
                    white_uv,
                    cam_pos,
                );
                push_armor_box(
                    out,
                    leg.world_matrix * Mat4::from_translation(Vec3::new(0.0, -0.40, 0.0)),
                    Vec3::new(0.308, 0.06, 0.308),
                    trim,
                    white_uv,
                    cam_pos,
                );
            }
        }
    }

    // 4. Boots (distal shin cuff + reinforced sole/toe on RightLeg / LeftLeg, follows knee bend!)
    if let Some(feet_id) = equipment.feet.as_deref() {
        let (primary, _highlight, trim) = armor_material_colors(feet_id);
        for leg_id in [BoneId::RightLeg, BoneId::LeftLeg] {
            if let Some(leg) = find_bone(leg_id) {
                let knee_mat = leg
                    .lower_world_matrix
                    .unwrap_or_else(|| leg.world_matrix * Mat4::from_translation(Vec3::new(0.0, -0.375, 0.0)));
                push_armor_box(
                    out,
                    knee_mat * Mat4::from_translation(Vec3::new(0.0, -0.21, 0.0)),
                    Vec3::new(0.32, 0.31, 0.32),
                    primary,
                    white_uv,
                    cam_pos,
                );
                push_armor_box(
                    out,
                    knee_mat * Mat4::from_translation(Vec3::new(0.0, -0.065, 0.0)),
                    Vec3::new(0.335, 0.065, 0.335),
                    trim,
                    white_uv,
                    cam_pos,
                );
                push_armor_box(
                    out,
                    knee_mat * Mat4::from_translation(Vec3::new(0.0, -0.34, 0.015)),
                    Vec3::new(0.328, 0.085, 0.35),
                    trim,
                    white_uv,
                    cam_pos,
                );
            }
        }
    }
}

/// Appends a crisp 3D Smart Auto-Snap highlight wireframe box (`world_pos`, `half_extents * 2`)
/// and optional outward surface normal tick arrow into `debug_lines_on_top`.
pub fn push_auto_snap_reticle(
    out: &mut Vec<[f32; 8]>,
    world_pos: Vec3,
    half_extents: Vec3,
    normal: Option<Vec3>,
    is_valid: bool,
    cam_pos: Vec3,
) {
    let box_argb = if is_valid { 0xFF4C_E680 } else { 0xFFFF_5A5A };
    let size = (half_extents * 2.0).max(Vec3::splat(0.08));
    push_wire_box(out, world_pos, size, cam_pos, box_argb, 2.5);

    if let Some(raw_n) = normal {
        let n = raw_n.normalize_or_zero();
        if n.length_squared() > 0.5 {
            let arrow_argb = if is_valid { 0xFFFF_E048 } else { 0xFFFF_5A5A };
            let tip = world_pos + n * 0.65;
            push_line(out, world_pos, tip, cam_pos, arrow_argb, 2.6);
            let up_hint = if n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
            let side = n.cross(up_hint).normalize_or(Vec3::X);
            let ortho = n.cross(side).normalize_or(Vec3::Z);
            let head_base = tip - n * 0.16;
            push_line(out, tip, head_base + side * 0.10, cam_pos, arrow_argb, 2.2);
            push_line(out, tip, head_base - side * 0.10, cam_pos, arrow_argb, 2.2);
            push_line(out, tip, head_base + ortho * 0.10, cam_pos, arrow_argb, 2.2);
            push_line(out, tip, head_base - ortho * 0.10, cam_pos, arrow_argb, 2.2);
        }
    } else if !is_valid {
        // Crossed X through invalid placement volume so rejection is unmistakable in 3D
        let h = size * 0.45;
        push_line(
            out,
            world_pos + Vec3::new(-h.x, -h.y, -h.z),
            world_pos + Vec3::new(h.x, h.y, h.z),
            cam_pos,
            box_argb,
            2.2,
        );
        push_line(
            out,
            world_pos + Vec3::new(h.x, -h.y, -h.z),
            world_pos + Vec3::new(-h.x, h.y, h.z),
            cam_pos,
            box_argb,
            2.2,
        );
    }
}

/// Appends translucent cyan-tinted ghost block quads for surface voxels of `schem` (capped at
/// 600 voxels) into `additive_out` so `VoxelEditTool::SchematicPaste` displays the real 3D
/// structure silhouette while hovering in the world.
pub fn push_schematic_paste_ghost(
    additive_out: &mut Vec<Vertex>,
    schem: &Schematic,
    anchor_cell: IVec3,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    const MAX_GHOST_VOXELS: usize = 600;
    if schem.voxels.is_empty() {
        return;
    }

    let occupied: std::collections::HashSet<(u16, u16, u16)> = schem
        .voxels
        .iter()
        .map(|&[x, y, z, _]| (x, y, z))
        .collect();

    let mut surface: Vec<[u16; 4]> = Vec::with_capacity(schem.voxels.len().min(MAX_GHOST_VOXELS));
    for &v in &schem.voxels {
        let [x, y, z, _] = v;
        let is_interior = x > 0
            && y > 0
            && z > 0
            && occupied.contains(&(x - 1, y, z))
            && occupied.contains(&(x + 1, y, z))
            && occupied.contains(&(x, y - 1, z))
            && occupied.contains(&(x, y + 1, z))
            && occupied.contains(&(x, y, z - 1))
            && occupied.contains(&(x, y, z + 1));
        if !is_interior {
            surface.push(v);
        }
    }

    let total = surface.len();
    if total == 0 {
        return;
    }
    let count = total.min(MAX_GHOST_VOXELS);
    let anchor = anchor_cell.as_vec3();

    for i in 0..count {
        let idx = if total <= MAX_GHOST_VOXELS {
            i
        } else {
            (i * total) / MAX_GHOST_VOXELS
        };
        let [vx, vy, vz, pid] = surface[idx];
        let block_id = schem
            .palette
            .get(usize::from(pid))
            .map(String::as_str)
            .unwrap_or("minecraft:stone");
        let lower = block_id.to_ascii_lowercase();
        let (r, g, b, a) = if lower.contains("lantern")
            || lower.contains("glowstone")
            || lower.contains("torch")
            || lower.contains("campfire")
        {
            (0.98, 0.80, 0.36, 0.34)
        } else if lower.contains("planks") || lower.contains("log") || lower.contains("wood") {
            (0.44, 0.78, 0.94, 0.24)
        } else if lower.contains("leaves") || lower.contains("grass") {
            (0.36, 0.88, 0.68, 0.24)
        } else if lower.contains("wool") || lower.contains("glass") {
            (0.62, 0.88, 1.00, 0.26)
        } else {
            (0.34, 0.72, 0.96, 0.24)
        };
        let center = anchor + Vec3::new(f32::from(vx) + 0.5, f32::from(vy) + 0.5, f32::from(vz) + 0.5);
        push_entity_box_uv(
            additive_out,
            Mat4::from_translation(center),
            Vec3::splat(0.96),
            cam_pos,
            [white_uv; 6],
            pack_rgba8(r, g, b, a),
            FULL_BRIGHT_LIGHT,
        );
    }
}

/// Renders a 3D Minecraft Heavy Core + Breeze Rod Mace parented to `weapon_mat`.
#[allow(clippy::too_many_arguments)]
fn push_survivors_voxel_mace(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    weapon_mat: Mat4,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    // Breeze-rod shaft (+Z forward from hand grip)
    push_shaded_voxel_box(
        entity_out,
        weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.34)),
        Vec3::new(0.09, 0.09, 0.78),
        cam_pos,
        white_uv,
        [0.72, 0.84, 0.96],
        1.0,
    );
    // Pommel cap
    push_shaded_voxel_box(
        entity_out,
        weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.08)),
        Vec3::new(0.13, 0.13, 0.10),
        cam_pos,
        white_uv,
        [0.44, 0.56, 0.72],
        1.0,
    );
    // Heavy Core iron-slate cube head
    let head_center = Vec3::new(0.0, 0.0, 0.84);
    push_shaded_voxel_box(
        entity_out,
        weapon_mat * Mat4::from_translation(head_center),
        Vec3::new(0.32, 0.32, 0.32),
        cam_pos,
        white_uv,
        [0.34, 0.38, 0.46],
        1.0,
    );
    // Glowing cyan/gold heavy core energy bands
    push_shaded_voxel_box(
        entity_out,
        weapon_mat * Mat4::from_translation(head_center),
        Vec3::new(0.35, 0.10, 0.35),
        cam_pos,
        white_uv,
        [0.36, 0.88, 1.0],
        1.0,
    );
    let head_world = weapon_mat.transform_point3(head_center);
    let pulse = 0.65 + 0.35 * (time_s * 6.0).sin().abs();
    push_additive_billboard(
        additive_out,
        head_world,
        0.26 * pulse,
        cam_pos,
        cam_right,
        cam_up,
        white_uv,
        pack_rgba8(0.45, 0.90, 1.0, 0.45 * pulse),
    );
}

/// Renders a 3D Minecraft voxel Pickaxe parented to `weapon_mat`.
#[allow(clippy::too_many_arguments)]
fn push_survivors_voxel_pickaxe(
    entity_out: &mut Vec<Vertex>,
    weapon_mat: Mat4,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    head_rgb: [f32; 3],
) {
    // Oak handle
    push_shaded_voxel_box(
        entity_out,
        weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.36)),
        Vec3::new(0.08, 0.08, 0.86),
        cam_pos,
        white_uv,
        [0.48, 0.32, 0.18],
        1.0,
    );
    // Center pick head collar
    push_shaded_voxel_box(
        entity_out,
        weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.78)),
        Vec3::new(0.11, 0.24, 0.14),
        cam_pos,
        white_uv,
        head_rgb,
        1.0,
    );
    // Curved upper & lower prongs
    push_shaded_voxel_box(
        entity_out,
        weapon_mat
            * Mat4::from_translation(Vec3::new(0.0, 0.24, 0.72))
            * Mat4::from_rotation_x(0.32),
        Vec3::new(0.09, 0.30, 0.11),
        cam_pos,
        white_uv,
        head_rgb,
        1.0,
    );
    push_shaded_voxel_box(
        entity_out,
        weapon_mat
            * Mat4::from_translation(Vec3::new(0.0, -0.24, 0.72))
            * Mat4::from_rotation_x(-0.32),
        Vec3::new(0.09, 0.30, 0.11),
        cam_pos,
        white_uv,
        head_rgb,
        1.0,
    );
}

/// Appends all 3D world geometry & additive VFX for **MCBOX Survivors — Overworld Horde**:
/// - 3D Articulated Player Hero (real MC skin or fallback) with walk cycle, airborne Wind Charge
///   super-jump pose, tier-colored 3D Helmet/Chestplate/Leggings/Boots armor plates, and held
///   3D Sword / Mace / Pickaxe / Bow / Giant Glove swinging during `player_swing_timer`.
/// - Wide bright-white crescent slash arcs (`eng.slashes`).
/// - Expanding Mace / Wind Charge radial shockwave rings (`eng.shockwaves`).
/// - Glowing purple Abyss Chains beams connecting chained mobs (`eng.chains`).
/// - Orbiting Blaze Fireballs around the player when `BlazeOrbit` is owned.
/// - Flying Arrows, spinning colorful Razor Cards & Witch Potions (`eng.projectiles`).
/// - Glowing green/yellow bobbing XP Orbs, spinning Emeralds & Hearts (`eng.orbs`).
/// - Glowing 3D Treasure Chest highlight boxes + gold beacon beams (`eng.chests`).
/// - Pulsing cyan-blue Champion boss outlines/rings, flashing red Creeper fuse rings, and
///   purple Abyss Chain root rings (`eng.enemies`).
/// - Impact sparks & billowing white mob death clouds (`eng.sparks`).
#[allow(clippy::too_many_arguments)]
pub fn push_survivors_world_vfx(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    eng: &studio_gameplay::SurvivorsEngine,
    skin_uv_rect: Option<[f32; 4]>,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::{
        ArmorTier, CardRarity, SurvivorEnemyKind, SurvivorOrbKind, SurvivorProjectileKind,
        SurvivorWeaponKind,
    };

    let px = 0.058_f32;
    let hero_world_pos = eng.player_pos + Vec3::Y * eng.player_altitude.max(0.0);
    let base_yaw_rad = eng.player_yaw_deg.to_radians();
    let horiz_speed = Vec3::new(eng.player_vel.x, 0.0, eng.player_vel.z).length();
    let speed_norm = eng
        .player_move_speed_norm
        .max((horiz_speed / 6.5).clamp(0.0, 1.0))
        .clamp(0.0, 1.0);
    let walk_s = eng.player_walk_cycle.sin() * speed_norm;
    let walk_bounce = eng.player_walk_cycle.sin().abs() * speed_norm;
    let airborne = eng.player_altitude > 0.20;
    let swing_t = (eng.player_swing_timer / 0.28).clamp(0.0, 1.0);
    let swing_prog = 1.0 - swing_t;
    let swing_arc = (swing_t * std::f32::consts::PI).sin();

    let squash_y = if eng.player_squash_y > 0.1 {
        eng.player_squash_y.clamp(0.64, 1.38)
    } else {
        1.0
    };
    let squash_xz = (1.0 / squash_y.sqrt()).clamp(0.84, 1.24);
    let landing_crouch = (1.0 - squash_y).max(0.0);
    let lean_pitch = eng.player_lean_pitch.clamp(-0.45, 0.55);
    let bank_roll = eng.player_bank_roll.clamp(-0.38, 0.38);

    let shown_weapon = if eng.player_swing_timer > 0.01 {
        eng.player_swing_weapon
    } else {
        eng.primary_weapon()
    };
    let is_mace_pose = shown_weapon == SurvivorWeaponKind::Mace
        || (airborne
            && eng
                .weapons
                .iter()
                .any(|w| w.kind == SurvivorWeaponKind::Mace));
    let is_sword_pose = shown_weapon == SurvivorWeaponKind::Sword;
    let mace_smash = is_mace_pose && !airborne && (swing_t > 0.01 || landing_crouch > 0.06);

    // ── 1. 3D Articulated Player Hero + Expressive Motion + Armor + Swinging Weapon ──
    let mut pose = ArticulatedHeroPose {
        effective_yaw_rad: base_yaw_rad,
        root_y_offset: if airborne {
            0.0
        } else {
            walk_bounce * 0.055 - landing_crouch * 0.10
        },
        root_roll: bank_roll * 0.45,
        torso_pitch: speed_norm * 0.10
            + lean_pitch
            + if airborne {
                if eng.player_vertical_vel < -2.0 {
                    0.26
                } else {
                    0.06
                }
            } else {
                landing_crouch * 0.34
            },
        torso_yaw: -swing_arc * 0.52,
        torso_roll: bank_roll * 0.65,
        head_pitch: if airborne {
            if eng.player_vertical_vel < -2.0 {
                0.24
            } else {
                -0.18
            }
        } else {
            -lean_pitch * 0.35 + 0.025 * (time_s * 2.2).sin()
        },
        head_roll: -bank_roll * 0.48,
        r_arm_pitch: if airborne {
            -2.15 + swing_arc * 1.35
        } else if swing_t > 0.01 {
            -1.45 + swing_prog * 2.10
        } else {
            -0.32 - walk_s * 0.72
        },
        r_arm_yaw: if swing_t > 0.01 {
            0.55 - swing_prog * 1.25
        } else {
            0.12
        },
        r_arm_roll: -0.10 - swing_arc * 0.24 + bank_roll * 0.35,
        l_arm_pitch: if airborne {
            -1.65
        } else {
            -0.20 + walk_s * 0.72
        },
        l_arm_roll: (if airborne { 0.35 } else { 0.12 }) + bank_roll * 0.55 + landing_crouch * 0.45,
        r_leg_pitch: if airborne {
            -0.46 + (eng.player_vertical_vel.clamp(-10.0, 10.0) * 0.025)
        } else {
            walk_s * 0.78 - landing_crouch * 0.45
        },
        l_leg_pitch: if airborne {
            0.40 - (eng.player_vertical_vel.clamp(-10.0, 10.0) * 0.025)
        } else {
            -walk_s * 0.78 + landing_crouch * 0.45
        },
        wrist_pitch: -0.16 - swing_arc * 0.38,
        ..Default::default()
    };

    // Expressive Weapon-Specific Full-Body Combat Poses!
    if is_mace_pose && airborne {
        // BOTH arms raised high overhead clutching the Heavy Core Mace ready to smash down!
        let dive = ((-eng.player_vertical_vel - 1.5) / 14.0).clamp(0.0, 1.0);
        pose.torso_pitch = -0.18 + dive * 0.44 + lean_pitch * 0.5;
        pose.torso_yaw = 0.0;
        pose.r_arm_pitch = -2.85 + dive * 0.55;
        pose.l_arm_pitch = -2.75 + dive * 0.55;
        pose.r_arm_yaw = -0.22;
        pose.l_arm_yaw = 0.22;
        pose.r_arm_roll = 0.24;
        pose.l_arm_roll = -0.24;
        pose.wrist_pitch = -0.48 + dive * 0.35;
    } else if mace_smash {
        // Violent two-handed downward Mace smash on swing or Air-Slam landing!
        let smash_p = if swing_t > 0.01 {
            swing_prog.powf(0.65)
        } else {
            (landing_crouch / 0.28).clamp(0.0, 1.0)
        };
        let arm_down = -2.65 + smash_p * 2.95;
        pose.torso_pitch += 0.38 * (smash_p * std::f32::consts::PI * 0.85).sin();
        pose.torso_yaw = (0.18 - smash_p * 0.36) * swing_arc;
        pose.r_arm_pitch = arm_down;
        pose.l_arm_pitch = arm_down + 0.08;
        pose.r_arm_yaw = -0.20;
        pose.l_arm_yaw = 0.20;
        pose.r_arm_roll = 0.22;
        pose.l_arm_roll = -0.22;
        pose.wrist_pitch = -0.20 + smash_p * 0.65;
    } else if is_sword_pose && swing_t > 0.01 {
        // Wide full-body shoulder twist horizontal/diagonal Sword cleave!
        let cleave_eased = swing_prog * swing_prog * (3.0 - 2.0 * swing_prog);
        let twist = (0.72 - cleave_eased * 1.62) * (0.35 + 0.65 * swing_arc);
        pose.torso_yaw = twist;
        pose.head_yaw = -twist * 0.58;
        pose.torso_pitch += 0.14 * swing_arc;
        pose.r_arm_pitch = -1.55 + cleave_eased * 1.10;
        pose.r_arm_yaw = 0.88 - cleave_eased * 2.05;
        pose.r_arm_roll = -0.44 - swing_arc * 0.36;
        pose.l_arm_pitch = -0.45 - swing_arc * 0.55;
        pose.l_arm_roll = 0.36 + swing_arc * 0.28;
        pose.wrist_pitch = -0.34 - swing_arc * 0.45;
    }

    if eng.hurt_flash > 0.05 {
        pose.torso_pitch -= eng.hurt_flash.min(1.0) * 0.22;
    }

    let bones = compute_articulated_hero_bones(hero_world_pos, &pose, px);
    let squash_xform = if (squash_y - 1.0).abs() > 1e-3 {
        Mat4::from_translation(hero_world_pos)
            * Mat4::from_scale(Vec3::new(squash_xz, squash_y, squash_xz))
            * Mat4::from_translation(-hero_world_pos)
    } else {
        Mat4::IDENTITY
    };
    let torso_box_mat =
        squash_xform * bones.torso_mat * Mat4::from_translation(Vec3::new(0.0, 6.0 * px, 0.0));
    let head_box_mat =
        squash_xform * bones.head_mat * Mat4::from_translation(Vec3::new(0.0, 4.0 * px, 0.0));
    let r_arm_box_mat = squash_xform
        * bones.right_shoulder_mat
        * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));
    let l_arm_box_mat = squash_xform
        * bones.left_shoulder_mat
        * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));
    let r_leg_box_mat = squash_xform
        * bones.right_leg_mat
        * Mat4::from_translation(Vec3::new(0.0, -6.0 * px, 0.0));
    let l_leg_box_mat = squash_xform
        * bones.left_leg_mat
        * Mat4::from_translation(Vec3::new(0.0, -6.0 * px, 0.0));

    let torso_sz = Vec3::new(8.0 * px, 12.0 * px, 4.0 * px);
    let head_sz = Vec3::new(8.0 * px, 8.0 * px, 8.0 * px);
    let limb_sz = Vec3::new(4.0 * px, 12.0 * px, 4.0 * px);

    let hurt_tint = if eng.hurt_flash > 0.05 {
        pack_rgba8(1.0, 0.45, 0.45, 1.0)
    } else {
        pack_rgba8(1.0, 1.0, 1.0, 1.0)
    };

    if let Some(skin_rect) = skin_uv_rect {
        push_entity_box_uv(
            entity_out,
            torso_box_mat,
            torso_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Torso, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box_mat,
            head_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Head, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_arm_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::RightArmFull, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_arm_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::LeftArmFull, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_leg_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::RightLegFull, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_leg_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::LeftLegFull, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            torso_box_mat,
            Vec3::new(8.45 * px, 12.45 * px, 4.45 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::TorsoOverlay, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box_mat,
            Vec3::new(8.85 * px, 8.85 * px, 8.85 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::HeadOverlay, skin_rect),
            hurt_tint,
            FULL_BRIGHT_LIGHT,
        );
    } else {
        let skin_lower = eng.config.hero_skin.to_ascii_lowercase();
        let pal = dungeons_hero_fallback_palette(&skin_lower);
        push_shaded_voxel_box(entity_out, torso_box_mat, torso_sz, cam_pos, white_uv, pal.tunic, 1.0);
        push_shaded_voxel_box(entity_out, head_box_mat, head_sz, cam_pos, white_uv, pal.skin, 1.0);
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, 2.9 * px, 0.0)),
            Vec3::new(8.4 * px, 2.6 * px, 8.4 * px),
            cam_pos,
            white_uv,
            pal.hair,
            1.0,
        );
        push_shaded_voxel_box(entity_out, r_arm_box_mat, limb_sz, cam_pos, white_uv, pal.arms, 1.0);
        push_shaded_voxel_box(entity_out, l_arm_box_mat, limb_sz, cam_pos, white_uv, pal.arms, 1.0);
        push_shaded_voxel_box(entity_out, r_leg_box_mat, limb_sz, cam_pos, white_uv, pal.pants, 1.0);
        push_shaded_voxel_box(entity_out, l_leg_box_mat, limb_sz, cam_pos, white_uv, pal.pants, 1.0);
    }

    // 1b. Tier-colored 3D Armor Plates matching `eng.armor` ([Helmet, Chestplate, Leggings, Boots])
    let tier_rgb01 = |t: ArmorTier| -> [f32; 3] {
        let c = t.rgb();
        // Attenuate bright metallic tiers slightly so Complementary shaders never bloom white!
        let scale = if t == ArmorTier::Iron { 0.72 } else { 0.86 };
        [
            (f32::from(c[0]) / 255.0) * scale,
            (f32::from(c[1]) / 255.0) * scale,
            (f32::from(c[2]) / 255.0) * scale,
        ]
    };
    let trim_rgb01 = |base: [f32; 3]| -> [f32; 3] {
        [
            (base[0] * 0.68).clamp(0.0, 1.0),
            (base[1] * 0.68).clamp(0.0, 1.0),
            (base[2] * 0.68).clamp(0.0, 1.0),
        ]
    };
    // Helmet (slot 0)
    if eng.armor[0] != ArmorTier::None {
        let rgb = tier_rgb01(eng.armor[0]);
        let trim = trim_rgb01(rgb);
        // Crown cap + back guard + side cheek guards (leaving face eyes open!)
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, 2.9 * px, 0.0)),
            Vec3::new(9.2 * px, 3.2 * px, 9.2 * px),
            cam_pos,
            white_uv,
            rgb,
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, -0.4 * px, -3.9 * px)),
            Vec3::new(9.1 * px, 6.2 * px, 1.6 * px),
            cam_pos,
            white_uv,
            trim,
            1.0,
        );
        for sx in [-4.2 * px, 4.2 * px] {
            push_shaded_voxel_box(
                entity_out,
                head_box_mat * Mat4::from_translation(Vec3::new(sx, -0.5 * px, 0.2 * px)),
                Vec3::new(1.1 * px, 5.4 * px, 8.6 * px),
                cam_pos,
                white_uv,
                rgb,
                1.0,
            );
        }
        // Nose bridge plate
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, 0.9 * px, 4.35 * px)),
            Vec3::new(2.0 * px, 2.4 * px, 0.7 * px),
            cam_pos,
            white_uv,
            trim,
            1.0,
        );
    }
    // Chestplate (slot 1)
    if eng.armor[1] != ArmorTier::None {
        let rgb = tier_rgb01(eng.armor[1]);
        let trim = trim_rgb01(rgb);
        push_shaded_voxel_box(
            entity_out,
            torso_box_mat,
            Vec3::new(9.0 * px, 11.6 * px, 5.0 * px),
            cam_pos,
            white_uv,
            rgb,
            1.0,
        );
        // Chest emblem band + shoulder pauldrons
        push_shaded_voxel_box(
            entity_out,
            torso_box_mat * Mat4::from_translation(Vec3::new(0.0, 1.4 * px, 2.55 * px)),
            Vec3::new(5.6 * px, 3.6 * px, 0.55 * px),
            cam_pos,
            white_uv,
            trim,
            1.0,
        );
        for arm_mat in [r_arm_box_mat, l_arm_box_mat] {
            push_shaded_voxel_box(
                entity_out,
                arm_mat * Mat4::from_translation(Vec3::new(0.0, 3.4 * px, 0.0)),
                Vec3::new(5.1 * px, 5.2 * px, 5.1 * px),
                cam_pos,
                white_uv,
                rgb,
                1.0,
            );
        }
    }
    // Leggings (slot 2)
    if eng.armor[2] != ArmorTier::None {
        let rgb = tier_rgb01(eng.armor[2]);
        let trim = trim_rgb01(rgb);
        push_shaded_voxel_box(
            entity_out,
            torso_box_mat * Mat4::from_translation(Vec3::new(0.0, -5.0 * px, 0.0)),
            Vec3::new(8.8 * px, 2.5 * px, 4.8 * px),
            cam_pos,
            white_uv,
            trim,
            1.0,
        );
        for leg_mat in [r_leg_box_mat, l_leg_box_mat] {
            push_shaded_voxel_box(
                entity_out,
                leg_mat * Mat4::from_translation(Vec3::new(0.0, 2.0 * px, 0.0)),
                Vec3::new(4.7 * px, 7.2 * px, 4.7 * px),
                cam_pos,
                white_uv,
                rgb,
                1.0,
            );
        }
    }
    // Boots (slot 3)
    if eng.armor[3] != ArmorTier::None {
        let rgb = tier_rgb01(eng.armor[3]);
        let trim = trim_rgb01(rgb);
        for leg_mat in [r_leg_box_mat, l_leg_box_mat] {
            push_shaded_voxel_box(
                entity_out,
                leg_mat * Mat4::from_translation(Vec3::new(0.0, -3.9 * px, 0.0)),
                Vec3::new(5.0 * px, 4.6 * px, 5.0 * px),
                cam_pos,
                white_uv,
                rgb,
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                leg_mat * Mat4::from_translation(Vec3::new(0.0, -5.4 * px, 0.55 * px)),
                Vec3::new(5.0 * px, 1.6 * px, 5.4 * px),
                cam_pos,
                white_uv,
                trim,
                1.0,
            );
        }
    }

    // 1c. Held 3D Weapon parented rigidly to the squashed right-hand anchor!
    let mut anchored_right_hand = bones.right_hand_mat;
    let squashed_r_pos = squash_xform.transform_point3(bones.right_hand_mat.w_axis.truncate());
    anchored_right_hand.w_axis = squashed_r_pos.extend(1.0);
    let right_weapon_mat = anchored_right_hand
        * Mat4::from_rotation_x(pose.wrist_pitch)
        * Mat4::from_rotation_z(pose.wrist_roll);
    let mut anchored_left_hand = bones.left_hand_mat;
    let squashed_l_pos = squash_xform.transform_point3(bones.left_hand_mat.w_axis.truncate());
    anchored_left_hand.w_axis = squashed_l_pos.extend(1.0);
    let shown_hand_weapon = if is_mace_pose && airborne {
        SurvivorWeaponKind::Mace
    } else {
        shown_weapon
    };
    match shown_hand_weapon {
        SurvivorWeaponKind::Mace => {
            push_survivors_voxel_mace(
                entity_out,
                additive_out,
                right_weapon_mat,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }
        SurvivorWeaponKind::Pickaxe => {
            push_survivors_voxel_pickaxe(
                entity_out,
                right_weapon_mat,
                white_uv,
                cam_pos,
                [0.32, 0.88, 0.92],
            );
        }
        SurvivorWeaponKind::HunterBow => {
            push_dungeons_curved_bow(
                entity_out,
                additive_out,
                debug_lines,
                anchored_left_hand,
                studio_gameplay::ItemRarity::Rare,
                0.45 + 0.55 * swing_arc,
                None,
                true,
                None,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }
        SurvivorWeaponKind::GiantGlove => {
            // Chunky crimson slap gauntlet around the right fist!
            push_shaded_voxel_box(
                entity_out,
                right_weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.24)),
                Vec3::new(0.34, 0.34, 0.42),
                cam_pos,
                white_uv,
                [0.90, 0.16, 0.18],
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                right_weapon_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.04)),
                Vec3::new(0.38, 0.38, 0.12),
                cam_pos,
                white_uv,
                [0.98, 0.80, 0.22],
                1.0,
            );
        }
        _ => {
            // Default gleaming Diamond Broadsword
            let diamond_sword = DungeonsMeleeWeaponStyle {
                blade_main: [0.24, 0.86, 0.92],
                blade_edge: [0.76, 0.99, 1.0],
                guard_rgb: [0.18, 0.58, 0.64],
                grip_rgb: [0.42, 0.26, 0.14],
                pommel_rgb: [0.30, 0.90, 0.96],
                glint_rgb: [0.68, 0.96, 1.0],
                blade_len: 1.08,
                blade_w: 0.16,
                guard_w: 0.36,
                is_axe: false,
                has_glint: true,
            };
            let _ = push_dungeons_voxel_sword(
                entity_out,
                additive_out,
                right_weapon_mat,
                &diamond_sword,
                time_s,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
        }
    }

    // Airborne ground target shadow ring for Mace Air-Slam readability!
    if airborne {
        let slam_r = (0.7 + eng.player_altitude * 0.22).min(2.6);
        push_dungeons_ground_ring(
            additive_out,
            debug_lines,
            eng.player_pos,
            slam_r,
            0.0,
            [0.82, 0.94, 1.0],
            0.55,
            false,
            white_uv,
            cam_pos,
        );
    }

    // Totem of Undying golden revival aura around hero
    if eng.totem_pop_timer > 0.01 {
        let t_fade = (eng.totem_pop_timer / 1.45).clamp(0.0, 1.0);
        push_dungeons_enchanted_aura(
            additive_out,
            debug_lines,
            hero_world_pos,
            1.15,
            2.0,
            [1.0, 0.88, 0.24],
            time_s * 1.8,
            white_uv,
            cam_pos,
            cam_right,
            cam_up,
        );
        push_dungeons_ground_ring(
            additive_out,
            debug_lines,
            eng.player_pos,
            1.4 + (1.0 - t_fade) * 4.5,
            0.0,
            [0.36, 1.0, 0.48],
            t_fade * 0.82,
            false,
            white_uv,
            cam_pos,
        );
    }

    // ── 2. Wide Luminous Multi-Layer White Crescent Slash Arcs (`eng.slashes`) ──
    for slash in &eng.slashes {
        if slash.duration <= 1e-4 {
            continue;
        }
        let p = (slash.age / slash.duration).clamp(0.0, 1.0);
        let fade = (1.0 - p).powf(0.58);
        if fade <= 0.02 {
            continue;
        }
        let base_r = f32::from(slash.color[0]) / 255.0;
        let base_g = f32::from(slash.color[1]) / 255.0;
        let base_b = f32::from(slash.color[2]) / 255.0;
        let base_a = (f32::from(slash.color[3]) / 255.0) * fade;
        // Pale cyan-white outer trail tint blended with weapon slash color
        let trail_r = (base_r * 0.55 + 0.76 * 0.45).min(1.0);
        let trail_g = (base_g * 0.55 + 0.96 * 0.45).min(1.0);
        let trail_b = (base_b * 0.55 + 1.00 * 0.45).min(1.0);

        let half_arc = (slash.arc_deg.max(125.0) * 0.55).to_radians();
        let center_yaw = slash.yaw_deg.to_radians();
        let r_trail_out = slash.radius * (0.94 + 0.28 * p);
        let r_trail_in = (r_trail_out * 0.34).max(0.28);
        let r_core_out = slash.radius * (0.90 + 0.24 * p);
        let r_core_in = (r_core_out * 0.60).max(0.42);
        let y_arc = slash.pos.y + 1.06;
        let segs = 18usize;

        let outer_line_argb = pack_argb8(1.0, 1.0, 1.0, (base_a * 0.98).min(1.0));
        let trail_line_argb = pack_argb8(trail_r, trail_g, trail_b, (base_a * 0.72).min(0.88));
        for i in 0..segs {
            let u0 = i as f32 / segs as f32;
            let u1 = (i + 1) as f32 / segs as f32;
            let a0 = center_yaw - half_arc + (2.0 * half_arc) * u0;
            let a1 = center_yaw - half_arc + (2.0 * half_arc) * u1;
            let taper0 = (u0 * std::f32::consts::PI).sin().powf(0.42);
            let taper1 = (u1 * std::f32::consts::PI).sin().powf(0.42);
            let y_tilt0 = (u0 - 0.5) * 0.26;
            let y_tilt1 = (u1 - 0.5) * 0.26;
            let d0 = Vec3::new(-a0.sin(), 0.0, a0.cos());
            let d1 = Vec3::new(-a1.sin(), 0.0, a1.cos());

            // Layer A: Wide outer luminous pale cyan-white trail crescent
            let t_in0 = Vec3::new(
                slash.pos.x + d0.x * (r_trail_out - (r_trail_out - r_trail_in) * taper0),
                y_arc + y_tilt0 - 0.02,
                slash.pos.z + d0.z * (r_trail_out - (r_trail_out - r_trail_in) * taper0),
            );
            let t_in1 = Vec3::new(
                slash.pos.x + d1.x * (r_trail_out - (r_trail_out - r_trail_in) * taper1),
                y_arc + y_tilt1 - 0.02,
                slash.pos.z + d1.z * (r_trail_out - (r_trail_out - r_trail_in) * taper1),
            );
            let t_out0 = Vec3::new(
                slash.pos.x + d0.x * r_trail_out,
                y_arc + y_tilt0 + 0.02,
                slash.pos.z + d0.z * r_trail_out,
            );
            let t_out1 = Vec3::new(
                slash.pos.x + d1.x * r_trail_out,
                y_arc + y_tilt1 + 0.02,
                slash.pos.z + d1.z * r_trail_out,
            );
            push_additive_quad_grad(
                additive_out,
                t_in0,
                pack_rgba8(trail_r, trail_g, trail_b, (base_a * taper0 * 0.16).min(0.45)),
                t_in1,
                pack_rgba8(trail_r, trail_g, trail_b, (base_a * taper1 * 0.16).min(0.45)),
                t_out1,
                pack_rgba8(trail_r, trail_g, trail_b, (base_a * taper1 * 0.78).min(0.88)),
                t_out0,
                pack_rgba8(trail_r, trail_g, trail_b, (base_a * taper0 * 0.78).min(0.88)),
                cam_pos,
                white_uv,
            );

            // Layer B: Inner blinding pure-white razor crescent core
            let c_in0 = Vec3::new(
                slash.pos.x + d0.x * (r_core_out - (r_core_out - r_core_in) * taper0),
                y_arc + y_tilt0 + 0.04,
                slash.pos.z + d0.z * (r_core_out - (r_core_out - r_core_in) * taper0),
            );
            let c_in1 = Vec3::new(
                slash.pos.x + d1.x * (r_core_out - (r_core_out - r_core_in) * taper1),
                y_arc + y_tilt1 + 0.04,
                slash.pos.z + d1.z * (r_core_out - (r_core_out - r_core_in) * taper1),
            );
            let c_out0 = Vec3::new(
                slash.pos.x + d0.x * r_core_out,
                y_arc + y_tilt0 + 0.06,
                slash.pos.z + d0.z * r_core_out,
            );
            let c_out1 = Vec3::new(
                slash.pos.x + d1.x * r_core_out,
                y_arc + y_tilt1 + 0.06,
                slash.pos.z + d1.z * r_core_out,
            );
            push_additive_quad_grad(
                additive_out,
                c_in0,
                pack_rgba8(1.0, 1.0, 1.0, (base_a * taper0 * 0.48).min(0.82)),
                c_in1,
                pack_rgba8(1.0, 1.0, 1.0, (base_a * taper1 * 0.48).min(0.82)),
                c_out1,
                pack_rgba8(1.0, 1.0, 1.0, (base_a * taper1 * 0.98).min(1.0)),
                c_out0,
                pack_rgba8(1.0, 1.0, 1.0, (base_a * taper0 * 0.98).min(1.0)),
                cam_pos,
                white_uv,
            );

            push_line(debug_lines, c_out0, c_out1, cam_pos, outer_line_argb, 3.0);
            push_line(debug_lines, t_out0, t_out1, cam_pos, trail_line_argb, 1.8);
        }
    }

    // ── 3. Expanding Mace / Wind Charge Radial Shockwave Rings (`eng.shockwaves`) ──
    for sw in &eng.shockwaves {
        if sw.duration <= 1e-4 {
            continue;
        }
        let p = (sw.age / sw.duration).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - p).powi(2);
        let fade = (1.0 - p).powf(0.75);
        if fade <= 0.02 {
            continue;
        }
        let rgb = [
            f32::from(sw.color[0]) / 255.0,
            f32::from(sw.color[1]) / 255.0,
            f32::from(sw.color[2]) / 255.0,
        ];
        let a = (f32::from(sw.color[3]) / 255.0) * fade;
        let cur_r = (sw.max_radius * (0.18 + 0.82 * ease)).max(0.35);

        push_dungeons_ground_ring(
            additive_out,
            debug_lines,
            sw.pos,
            cur_r,
            p,
            rgb,
            a * 0.90,
            sw.heavy,
            white_uv,
            cam_pos,
        );

        // Heavy Mace Air-Slam: second raised bright-white shock-wall ring + center flash!
        if sw.heavy {
            let wall_h = 0.72 * fade;
            let segs = 20usize;
            let col_bot = pack_rgba8(1.0, 0.98, 0.90, (a * 0.88).min(0.95));
            let col_top = pack_rgba8(rgb[0], rgb[1], rgb[2], 0.04);
            for i in 0..segs {
                let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                let p0 = sw.pos + Vec3::new(a0.cos() * cur_r, 0.08, a0.sin() * cur_r);
                let p1 = sw.pos + Vec3::new(a1.cos() * cur_r, 0.08, a1.sin() * cur_r);
                push_additive_quad_grad(
                    additive_out,
                    p0,
                    col_bot,
                    p1,
                    col_bot,
                    p1 + Vec3::Y * wall_h,
                    col_top,
                    p0 + Vec3::Y * wall_h,
                    col_top,
                    cam_pos,
                    white_uv,
                );
            }
            if p < 0.45 {
                let flash = 1.0 - p / 0.45;
                push_additive_billboard(
                    additive_out,
                    sw.pos + Vec3::Y * 0.65,
                    1.35 * flash,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.97, 0.86, flash * 0.88),
                );
            }
        }
    }

    // ── 4. Glowing Purple Abyss Chains Beams (`eng.chains`) ──
    for chain in &eng.chains {
        if chain.duration <= 1e-4 || chain.points.len() < 2 {
            continue;
        }
        let p = (chain.age / chain.duration).clamp(0.0, 1.0);
        let fade = (1.0 - p).powf(0.6);
        if fade <= 0.02 {
            continue;
        }
        let beam_col = pack_rgba8(0.68, 0.24, 1.0, 0.86 * fade);
        let core_col = pack_rgba8(0.95, 0.78, 1.0, 0.95 * fade);
        let line_col = pack_argb8(0.84, 0.42, 1.0, 0.92 * fade);

        for pair in chain.points.windows(2) {
            let a = pair[0] + Vec3::Y * 0.95;
            let b = pair[1] + Vec3::Y * 0.95;
            let dir = (b - a).normalize_or(Vec3::X);
            let side = dir.cross(Vec3::Y).normalize_or(Vec3::Z) * 0.14;
            let up = Vec3::Y * 0.14;
            push_additive_quad(
                additive_out,
                a - side,
                b - side,
                b + side,
                a + side,
                cam_pos,
                white_uv,
                beam_col,
            );
            push_additive_quad(
                additive_out,
                a - up,
                b - up,
                b + up,
                a + up,
                cam_pos,
                white_uv,
                beam_col,
            );
            push_line(debug_lines, a, b, cam_pos, line_col, 2.5);
        }
        for &pt in &chain.points {
            push_additive_billboard(
                additive_out,
                pt + Vec3::Y * 0.95,
                0.28 * fade,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                core_col,
            );
        }
    }

    // ── 5. Orbiting Blaze Fireballs around Player (`BlazeOrbit`) ──
    if let Some(blaze) = eng
        .weapons
        .iter()
        .find(|w| w.kind == SurvivorWeaponKind::BlazeOrbit)
    {
        let count = (2 + (blaze.level as usize).div_ceil(2)).clamp(2, 6);
        let orbit_r = (2.6 * eng.area_mult).clamp(2.0, 5.6);
        let center = hero_world_pos + Vec3::Y * 1.05;
        for k in 0..count {
            let ang = eng.blaze_orbit_angle + (k as f32 / count as f32) * std::f32::consts::TAU;
            let bob = (time_s * 6.5 + k as f32 * 1.3).sin() * 0.16;
            let fb_pos = center + Vec3::new(ang.cos() * orbit_r, bob, ang.sin() * orbit_r);
            let fb_mat = Mat4::from_translation(fb_pos)
                * Mat4::from_rotation_y(time_s * 5.0 + k as f32)
                * Mat4::from_rotation_x(time_s * 3.5);
            push_shaded_voxel_box(
                entity_out,
                fb_mat,
                Vec3::splat(0.28),
                cam_pos,
                white_uv,
                [1.0, 0.46, 0.08],
                1.0,
            );
            push_additive_billboard(
                additive_out,
                fb_pos,
                0.44,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(1.0, 0.66, 0.14, 0.78),
            );
            // Trailing ember spark
            let trail_ang = ang - 0.18;
            let trail_pos = center + Vec3::new(trail_ang.cos() * orbit_r, bob, trail_ang.sin() * orbit_r);
            push_additive_billboard(
                additive_out,
                trail_pos,
                0.24,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(1.0, 0.34, 0.06, 0.52),
            );
        }
    }

    // ── 6. Flying Arrows, Colorful Spinning Razor Cards & Witch Potions (`eng.projectiles`) ──
    for proj in &eng.projectiles {
        let dir = proj.vel.normalize_or(Vec3::Z);
        let yaw = (-dir.x).atan2(dir.z);
        match proj.kind {
            SurvivorProjectileKind::PlayerArrow | SurvivorProjectileKind::EnemyArrow => {
                let is_player = proj.kind == SurvivorProjectileKind::PlayerArrow;
                let arrow_mat = Mat4::from_translation(proj.pos) * Mat4::from_rotation_y(yaw);
                push_shaded_voxel_box(
                    entity_out,
                    arrow_mat,
                    Vec3::new(0.06, 0.06, 0.66),
                    cam_pos,
                    white_uv,
                    if is_player { [0.68, 0.48, 0.24] } else { [0.46, 0.36, 0.30] },
                    1.0,
                );
                push_shaded_voxel_box(
                    entity_out,
                    arrow_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.34)),
                    Vec3::new(0.11, 0.11, 0.16),
                    cam_pos,
                    white_uv,
                    if is_player { [0.90, 0.96, 1.0] } else { [0.95, 0.30, 0.26] },
                    1.0,
                );
                let tail = proj.pos - dir * 0.85;
                let line_col = if is_player {
                    pack_argb8(0.95, 0.98, 1.0, 0.82)
                } else {
                    pack_argb8(1.0, 0.32, 0.22, 0.82)
                };
                push_line(debug_lines, tail, proj.pos, cam_pos, line_col, 2.0);
            }
            SurvivorProjectileKind::RazorCard { color_idx } => {
                let card_rgb = match color_idx % 4 {
                    0 => [0.96, 0.22, 0.32], // Crimson
                    1 => [0.18, 0.82, 0.98], // Cyan
                    2 => [1.00, 0.82, 0.18], // Gold
                    _ => [0.74, 0.32, 0.98], // Violet
                };
                let spin = time_s * 14.0 + proj.id as f32 * 1.7;
                let card_mat = Mat4::from_translation(proj.pos) * Mat4::from_rotation_y(spin);
                push_shaded_voxel_box(
                    entity_out,
                    card_mat,
                    Vec3::new(0.38, 0.04, 0.52),
                    cam_pos,
                    white_uv,
                    [0.97, 0.97, 0.99],
                    1.0,
                );
                push_shaded_voxel_box(
                    entity_out,
                    card_mat * Mat4::from_translation(Vec3::new(0.0, 0.025, 0.0)),
                    Vec3::new(0.28, 0.02, 0.40),
                    cam_pos,
                    white_uv,
                    card_rgb,
                    1.0,
                );
                push_additive_billboard(
                    additive_out,
                    proj.pos,
                    0.34,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(card_rgb[0], card_rgb[1], card_rgb[2], 0.52),
                );
            }
            SurvivorProjectileKind::WitchPotion => {
                let vial_mat = Mat4::from_translation(proj.pos)
                    * Mat4::from_rotation_x(time_s * 9.0)
                    * Mat4::from_rotation_z(time_s * 6.0);
                push_shaded_voxel_box(
                    entity_out,
                    vial_mat,
                    Vec3::splat(0.26),
                    cam_pos,
                    white_uv,
                    [0.42, 0.95, 0.26],
                    1.0,
                );
                push_additive_billboard(
                    additive_out,
                    proj.pos,
                    0.38,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.56, 0.98, 0.24, 0.68),
                );
            }
        }
    }

    // ── 7. Glowing Green/Yellow Bobbing XP Orbs & Spinning Emeralds (`eng.orbs`) ──
    for orb in &eng.orbs {
        let bob = (time_s * 5.2 + orb.id as f32 * 0.9).sin() * 0.14;
        let pos = orb.pos + Vec3::Y * (0.36 + bob);
        let spin = time_s * 3.8 + orb.id as f32 * 1.1;
        match orb.kind {
            SurvivorOrbKind::XpSmall | SurvivorOrbKind::XpLarge => {
                let is_large = orb.kind == SurvivorOrbKind::XpLarge;
                let pulse = 0.5 + 0.5 * (time_s * 7.0 + orb.id as f32).sin();
                let rgb = if is_large {
                    [0.62 + 0.36 * pulse, 1.0, 0.18]
                } else {
                    [0.32 + 0.45 * pulse, 0.98, 0.20]
                };
                let sz = if is_large { 0.24 } else { 0.17 };
                let orb_mat = Mat4::from_translation(pos)
                    * Mat4::from_rotation_y(spin)
                    * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_4);
                push_shaded_voxel_box(
                    entity_out,
                    orb_mat,
                    Vec3::splat(sz),
                    cam_pos,
                    white_uv,
                    rgb,
                    1.0,
                );
                push_additive_billboard(
                    additive_out,
                    pos,
                    if is_large { 0.42 } else { 0.30 },
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(rgb[0], rgb[1], rgb[2], 0.72),
                );
            }
            SurvivorOrbKind::Emerald => {
                let gem_mat = Mat4::from_translation(pos)
                    * Mat4::from_rotation_y(spin * 1.4)
                    * Mat4::from_rotation_x(0.45)
                    * Mat4::from_rotation_z(0.45);
                push_shaded_voxel_box(
                    entity_out,
                    gem_mat,
                    Vec3::new(0.22, 0.34, 0.22),
                    cam_pos,
                    white_uv,
                    [0.14, 0.94, 0.42],
                    1.0,
                );
                push_additive_billboard(
                    additive_out,
                    pos,
                    0.40,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.24, 1.0, 0.54, 0.65),
                );
            }
            SurvivorOrbKind::HeartHeal => {
                let heart_mat = Mat4::from_translation(pos) * Mat4::from_rotation_y(spin);
                push_shaded_voxel_box(
                    entity_out,
                    heart_mat,
                    Vec3::new(0.28, 0.26, 0.14),
                    cam_pos,
                    white_uv,
                    [0.98, 0.18, 0.28],
                    1.0,
                );
                push_additive_billboard(
                    additive_out,
                    pos,
                    0.38,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.30, 0.42, 0.72),
                );
            }
        }
    }

    // ── 8. Glowing 3D Treasure Chest Highlight Boxes + Subtle Gold Beacon Beam (`eng.chests`) ──
    for chest in &eng.chests {
        if chest.opened {
            continue;
        }
        let dx = chest.pos.x - eng.player_pos.x;
        let dz = chest.pos.z - eng.player_pos.z;
        let dist = (dx * dx + dz * dz).sqrt();
        let near = dist <= 4.8;
        let pulse = 0.72 + 0.28 * (time_s * if near { 8.0 } else { 3.5 } + chest.id as f32).sin().abs();

        let (r, g, b): (f32, f32, f32) = match chest.rarity {
            CardRarity::Legendary => (1.0, 0.80, 0.18),
            CardRarity::Epic => (0.76, 0.36, 1.0),
            CardRarity::Rare => (0.30, 0.76, 1.0),
            _ => (1.0, 0.88, 0.32),
        };
        let boost: f32 = if near { 1.0 } else { 0.78 };
        let box_center = chest.pos + Vec3::Y * 0.48;
        let wire_col = pack_argb8(
            (r * boost + if near { 0.18 } else { 0.0 }).min(1.0),
            (g * boost + if near { 0.18 } else { 0.0 }).min(1.0),
            (b * boost + if near { 0.12 } else { 0.0 }).min(1.0),
            (0.88 * pulse).min(0.98),
        );
        push_wire_box(
            debug_lines,
            box_center,
            Vec3::splat(if near { 1.08 } else { 1.02 }),
            cam_pos,
            wire_col,
            if near { 3.0 } else { 2.0 },
        );

        // Subtle vertical gold beacon shaft so player can spot random chests across the Overworld
        let beam_h = if near { 5.4 } else { 4.2 };
        let beam_w = if near { 0.34 } else { 0.24 };
        let base = chest.pos + Vec3::Y * 0.90;
        let top = base + Vec3::Y * beam_h;
        let c_bot = pack_rgba8(r, g, b, (if near { 0.46 } else { 0.28 }) * pulse);
        let c_top = pack_rgba8(r, g, b, 0.01);
        for axis in [Vec3::X * beam_w, Vec3::Z * beam_w] {
            push_additive_quad_grad(
                additive_out,
                base - axis,
                c_bot,
                base + axis,
                c_bot,
                top + axis * 0.35,
                c_top,
                top - axis * 0.35,
                c_top,
                cam_pos,
                white_uv,
            );
        }

        if near {
            push_dungeons_ground_ring(
                additive_out,
                debug_lines,
                chest.pos,
                1.25 + 0.12 * pulse,
                0.0,
                [1.0, 0.90, 0.30],
                0.78 * pulse,
                false,
                white_uv,
                cam_pos,
            );
        }
    }

    // ── 9. Champion Boss Blue Outlines/Rings, Fusing Creeper Red Rings & Root/Hit Rings ──
    for enemy in &eng.enemies {
        if !enemy.alive {
            continue;
        }
        if enemy.kind.is_champion() {
            let champ_h = if enemy.kind == SurvivorEnemyKind::WardenChampion {
                2.9
            } else {
                2.3
            };
            let champ_r = (enemy.radius + 0.42).max(1.1);
            let pulse = 0.78 + 0.22 * (time_s * 5.0).sin().abs();
            // Electric blue Champion ground ring + orbital blue aura + crisp wireframe outline
            push_dungeons_ground_ring(
                additive_out,
                debug_lines,
                enemy.pos,
                champ_r,
                0.0,
                [0.18, 0.72, 1.0],
                0.90 * pulse,
                false,
                white_uv,
                cam_pos,
            );
            push_dungeons_enchanted_aura(
                additive_out,
                debug_lines,
                enemy.pos,
                champ_r,
                champ_h,
                [0.22, 0.76, 1.0],
                time_s * 1.25,
                white_uv,
                cam_pos,
                cam_right,
                cam_up,
            );
            push_wire_box(
                debug_lines,
                enemy.pos + Vec3::Y * (champ_h * 0.5),
                Vec3::new(enemy.radius * 2.1, champ_h, enemy.radius * 2.1),
                cam_pos,
                pack_argb8(0.32, 0.86, 1.0, 0.85 * pulse),
                2.4,
            );
        }

        if enemy.kind == SurvivorEnemyKind::Creeper && enemy.fuse_timer > 0.01 {
            let flash = (time_s * 22.0).sin().abs();
            let prog = (1.0 - (enemy.fuse_timer / 1.4).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            push_dungeons_ground_ring(
                additive_out,
                debug_lines,
                enemy.pos,
                3.2,
                prog,
                [1.0, 0.14 + 0.35 * flash, 0.12],
                0.78 + 0.20 * flash,
                true,
                white_uv,
                cam_pos,
            );
        }

        if enemy.root_timer > 0.01 {
            push_dungeons_ground_ring(
                additive_out,
                debug_lines,
                enemy.pos,
                enemy.radius + 0.32,
                0.0,
                [0.74, 0.28, 1.0],
                0.80,
                false,
                white_uv,
                cam_pos,
            );
        }

        if enemy.hit_flash > 0.04
            && (enemy.pos - eng.player_pos).length_squared() <= 18.0 * 18.0
        {
            let f = (enemy.hit_flash / 0.22).clamp(0.0, 1.0);
            let hit_center = enemy.pos + Vec3::Y * (0.9 + enemy.knockback_y.max(0.0));
            let burst_expand = 1.0 - f;

            // Crisp crimson-red impact flash burst + 4 kinetic hit-lines (real Horizon hurt_time
            // already renders the bright red mob tint at zero overlay vertex cost!)
            push_additive_billboard(
                additive_out,
                hit_center,
                (enemy.radius * 1.35 + 0.42) * (0.72 + 0.50 * burst_expand),
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(1.0, 0.14, 0.16, (0.78 * f).min(0.92)),
            );

            let seed = enemy.id as f32 * 1.731;
            let r_inner = enemy.radius * 0.52 + burst_expand * 0.24;
            let r_outer = enemy.radius * 1.12 + 0.44 + burst_expand * 0.58;
            let crimson_line = pack_argb8(1.0, 0.16, 0.18, (0.94 * f).min(1.0));
            let hot_line = pack_argb8(1.0, 0.86, 0.82, (0.90 * f).min(1.0));
            for k in 0..4usize {
                let ang = seed + (k as f32 / 4.0) * std::f32::consts::TAU;
                let elev = ((k as f32 * 2.1 + seed).sin()) * 0.55;
                let dir = Vec3::new(ang.cos(), elev, ang.sin()).normalize_or(Vec3::X);
                let col = if k % 2 == 0 { crimson_line } else { hot_line };
                push_line(
                    debug_lines,
                    hit_center + dir * r_inner,
                    hit_center + dir * r_outer,
                    cam_pos,
                    col,
                    if k % 2 == 0 { 2.5 } else { 2.0 },
                );
            }
        }
    }

    // ── 10. Impact Sparks & Fluffy Billowing White Minecraft Death Smoke Cubes (`eng.sparks`) ──
    for sp in &eng.sparks {
        if sp.duration <= 1e-4 {
            continue;
        }
        let p = (sp.age / sp.duration).clamp(0.0, 1.0);
        let fade = (1.0 - p).powf(0.7);
        if fade <= 0.02 {
            continue;
        }
        let r = f32::from(sp.color[0]) / 255.0;
        let g = f32::from(sp.color[1]) / 255.0;
        let b = f32::from(sp.color[2]) / 255.0;
        let a = (f32::from(sp.color[3]) / 255.0) * fade;

        let is_white_death_puff = sp.color[0] > 220 && sp.color[1] > 220 && sp.color[2] > 220;
        if is_white_death_puff {
            // Fluffy Minecraft mob death smoke cubes billowing upward and dissipating softly!
            let expand = 1.0 - (1.0 - p).powi(2);
            let puff_pos = sp.pos + Vec3::Y * (p * 0.45);
            let puff_size = sp.size.max(0.20) * (0.70 + 1.30 * expand);
            let tumble = Mat4::from_rotation_y(p * 1.7 + sp.pos.x * 2.3)
                * Mat4::from_rotation_x(p * 1.1 + sp.pos.z * 1.9);
            let cloud_rgb = [
                (0.96 - 0.12 * p).clamp(0.75, 1.0),
                (0.97 - 0.10 * p).clamp(0.78, 1.0),
                (0.99 - 0.08 * p).clamp(0.82, 1.0),
            ];

            // Chunky opaque Minecraft voxel smoke core that puffs wide then shrinks cleanly out
            if p < 0.78 {
                let core_env = if p < 0.25 {
                    0.55 + (p / 0.25) * 0.45
                } else {
                    1.0 - ((p - 0.25) / 0.53).powi(2)
                }
                .clamp(0.0, 1.0);
                let core_sz = puff_size * 0.78 * core_env;
                if core_sz > 0.04 {
                    push_shaded_voxel_box(
                        entity_out,
                        Mat4::from_translation(puff_pos) * tumble,
                        Vec3::splat(core_sz),
                        cam_pos,
                        white_uv,
                        cloud_rgb,
                        1.0,
                    );
                    if sp.size >= 0.22 {
                        let sub_off = Vec3::new(
                            (sp.pos.x * 3.7).sin() * core_sz * 0.42,
                            core_sz * 0.34,
                            (sp.pos.z * 3.1).cos() * core_sz * 0.42,
                        );
                        push_shaded_voxel_box(
                            entity_out,
                            Mat4::from_translation(puff_pos + sub_off) * tumble,
                            Vec3::splat(core_sz * 0.68),
                            cam_pos,
                            white_uv,
                            [cloud_rgb[0] * 0.94, cloud_rgb[1] * 0.95, cloud_rgb[2] * 0.97],
                            1.0,
                        );
                    }
                }
            }

            // Soft expanding outer translucent volumetric smoke cube + wispy halo billboard
            let mist_alpha = (a * 0.48).clamp(0.0, 0.72);
            push_shaded_voxel_box(
                additive_out,
                Mat4::from_translation(puff_pos) * tumble,
                Vec3::splat(puff_size * 1.08),
                cam_pos,
                white_uv,
                cloud_rgb,
                mist_alpha,
            );
            push_additive_billboard(
                additive_out,
                puff_pos,
                puff_size * 1.15,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(cloud_rgb[0], cloud_rgb[1], cloud_rgb[2], (a * 0.38).min(0.60)),
            );
        } else {
            let sz = (sp.size * (0.75 + 0.55 * p)).max(0.06);
            push_additive_billboard(
                additive_out,
                sp.pos,
                sz,
                cam_pos,
                cam_right,
                cam_up,
                white_uv,
                pack_rgba8(r, g, b, a),
            );
        }
    }
}

/// Pushes a single outward-oriented shaded triangular facet (as a zero-seam degenerate quad) into
/// Horizon's entity or additive vertex buffer.
#[allow(clippy::too_many_arguments)]
fn push_shaded_tri_facet(
    out: &mut Vec<Vertex>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    center_ref: Vec3,
    cam_pos: Vec3,
    white_uv: [f32; 4],
    color: u32,
    light: u32,
) {
    let mut n = (p1 - p0).cross(p2 - p0);
    let centroid = (p0 + p1 + p2) * (1.0 / 3.0);
    let (v0, v1, v2) = if n.dot(centroid - center_ref) < 0.0 {
        n = -n;
        (p0, p2, p1)
    } else {
        (p0, p1, p2)
    };
    let n = n.normalize_or(Vec3::Y);
    let enc_n = [
        (n.x * 127.0).round().clamp(-127.0, 127.0) as i8,
        (n.y * 127.0).round().clamp(-127.0, 127.0) as i8,
        (n.z * 127.0).round().clamp(-127.0, 127.0) as i8,
        0i8,
    ];
    let [u0, v0_uv, u1, v1_uv] = white_uv;
    let pts = [
        (v0, [u0, v1_uv]),
        (v1, [u1, v1_uv]),
        (v2, [u1, v0_uv]),
        (v2, [u0, v0_uv]),
    ];
    for (p, uv) in pts {
        out.push(Vertex {
            pos: (p - cam_pos).to_array(),
            uv,
            layer: 0,
            color,
            light,
            normal: enc_n,
            glint_uv: [0.0, 0.0],
        });
    }
}

/// Renders the iconic floating, rotating **3D Sims Plumbob (`♦` double-pyramid octahedron)**
/// with faceted crystalline lighting, glowing inner core, translucent outer aura & bright crystal edges.
#[allow(clippy::too_many_arguments)]
fn push_sims_plumbob_octahedron(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    center: Vec3,
    rgb: [f32; 3],
    rot_rad: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let half_h = 0.36_f32;
    let radius = 0.19_f32;
    let apex_top = center + Vec3::Y * half_h;
    let apex_bot = center - Vec3::Y * half_h;

    let mut eq = [Vec3::ZERO; 4];
    for (k, slot) in eq.iter_mut().enumerate() {
        let a = rot_rad + (k as f32) * std::f32::consts::FRAC_PI_2;
        *slot = center + Vec3::new(a.cos() * radius, 0.0, a.sin() * radius);
    }

    let sun_dir = Vec3::new(0.45, 0.80, 0.38).normalize();
    let edge_argb = pack_argb8(
        (rgb[0] * 0.55 + 0.45).min(1.0),
        (rgb[1] * 0.55 + 0.45).min(1.0),
        (rgb[2] * 0.55 + 0.45).min(1.0),
        0.92,
    );

    for k in 0..4 {
        let a = eq[k];
        let b = eq[(k + 1) % 4];

        // Upper crystal pyramid facet
        let n_up = (b - a).cross(apex_top - a).normalize_or(Vec3::Y);
        let n_up = if n_up.y < 0.0 { -n_up } else { n_up };
        let shade_up = (0.74 + 0.34 * n_up.dot(sun_dir).max(0.0)).clamp(0.55, 1.12);
        let col_up = pack_rgba8(
            (rgb[0] * shade_up + 0.12).min(1.0),
            (rgb[1] * shade_up + 0.12).min(1.0),
            (rgb[2] * shade_up + 0.12).min(1.0),
            1.0,
        );
        push_shaded_tri_facet(
            entity_out,
            a,
            b,
            apex_top,
            center,
            cam_pos,
            white_uv,
            col_up,
            FULL_BRIGHT_LIGHT,
        );

        // Lower crystal pyramid facet (slightly deeper jewel tone for authentic Sims facet contrast!)
        let n_dn = (a - b).cross(apex_bot - b).normalize_or(Vec3::NEG_Y);
        let n_dn = if n_dn.y > 0.0 { -n_dn } else { n_dn };
        let shade_dn = (0.50 + 0.28 * n_dn.dot(sun_dir).max(0.0)).clamp(0.42, 0.88);
        let col_dn = pack_rgba8(
            (rgb[0] * shade_dn).min(1.0),
            (rgb[1] * shade_dn).min(1.0),
            (rgb[2] * shade_dn).min(1.0),
            1.0,
        );
        push_shaded_tri_facet(
            entity_out,
            b,
            a,
            apex_bot,
            center,
            cam_pos,
            white_uv,
            col_dn,
            FULL_BRIGHT_LIGHT,
        );

        // Soft glowing outer aura shell & bright inner core
        let aura_scale = 1.18_f32;
        let a_out = center + (a - center) * aura_scale;
        let b_out = center + (b - center) * aura_scale;
        let top_out = center + Vec3::Y * (half_h * aura_scale);
        let bot_out = center - Vec3::Y * (half_h * aura_scale);
        let aura_col = pack_rgba8(rgb[0], rgb[1], rgb[2], 0.26);
        push_shaded_tri_facet(
            additive_out,
            a_out,
            b_out,
            top_out,
            center,
            cam_pos,
            white_uv,
            aura_col,
            FULL_BRIGHT_LIGHT,
        );
        push_shaded_tri_facet(
            additive_out,
            b_out,
            a_out,
            bot_out,
            center,
            cam_pos,
            white_uv,
            aura_col,
            FULL_BRIGHT_LIGHT,
        );

        let core_scale = 0.56_f32;
        let a_in = center + (a - center) * core_scale;
        let b_in = center + (b - center) * core_scale;
        let top_in = center + Vec3::Y * (half_h * core_scale);
        let bot_in = center - Vec3::Y * (half_h * core_scale);
        let core_col = pack_rgba8(
            (rgb[0] * 0.45 + 0.55).min(1.0),
            (rgb[1] * 0.45 + 0.55).min(1.0),
            (rgb[2] * 0.45 + 0.55).min(1.0),
            0.55,
        );
        push_shaded_tri_facet(
            additive_out,
            a_in,
            b_in,
            top_in,
            center,
            cam_pos,
            white_uv,
            core_col,
            FULL_BRIGHT_LIGHT,
        );
        push_shaded_tri_facet(
            additive_out,
            b_in,
            a_in,
            bot_in,
            center,
            cam_pos,
            white_uv,
            core_col,
            FULL_BRIGHT_LIGHT,
        );

        // Crisp crystalline edge lines
        push_line(debug_lines, a, b, cam_pos, edge_argb, 1.8);
        push_line(debug_lines, a, apex_top, cam_pos, edge_argb, 1.6);
        push_line(debug_lines, a, apex_bot, cam_pos, edge_argb, 1.6);
    }
}

/// Renders the iconic Sims Privacy Pixel Mosaic (colorful pastel translucent floating mosaic cubes)
/// around a Sim using the Toilet or Shower (`sim.privacy_mosaic == true`).
#[allow(clippy::too_many_arguments)]
fn push_sims_privacy_mosaic(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    sim_pos: Vec3,
    seated: bool,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    const PASTEL_PALETTE: [[f32; 3]; 6] = [
        [0.98, 0.86, 0.80], // warm peach
        [0.86, 0.94, 0.99], // soft sky
        [0.95, 0.93, 0.84], // ivory cream
        [0.84, 0.96, 0.89], // pastel mint
        [0.92, 0.86, 0.98], // soft lavender
        [0.99, 0.91, 0.78], // pale apricot
    ];
    let tick = (time_s * 5.0).floor() as u32;
    let base_y = if seated { sim_pos.y + 0.24 } else { sim_pos.y + 0.30 };
    let cols = 3i32;
    let rows = if seated { 4i32 } else { 5i32 };
    let step = 0.25_f32;
    let half_w = 0.36_f32;

    for row in 0..rows {
        let y = base_y + (row as f32) * step;
        for col in 0..cols {
            let off = ((col as f32) - 1.0) * step;
            for (face_idx, (dx, dz)) in [
                (0u32, (off, half_w)),
                (1, (off, -half_w)),
                (2, (half_w, off)),
                (3, (-half_w, off)),
            ] {
                let hash = ((row as u32)
                    .wrapping_mul(17)
                    .wrapping_add((col as u32).wrapping_mul(31))
                    .wrapping_add(face_idx.wrapping_mul(13))
                    .wrapping_add(tick.wrapping_mul(7)))
                    % (PASTEL_PALETTE.len() as u32);
                let rgb = PASTEL_PALETTE[hash as usize];
                let jitter = ((hash as f32) * 0.7 + time_s * 3.0).sin() * 0.025;
                let center = Vec3::new(sim_pos.x + dx + jitter, y, sim_pos.z + dz - jitter);
                let tile_sz = Vec3::splat(0.22);
                push_shaded_voxel_box(
                    entity_out,
                    Mat4::from_translation(center),
                    tile_sz,
                    cam_pos,
                    white_uv,
                    rgb,
                    0.96,
                );
                let shimmer = pack_rgba8(rgb[0], rgb[1], rgb[2], 0.34);
                push_entity_box_uv(
                    additive_out,
                    Mat4::from_translation(center),
                    tile_sz * 1.16,
                    cam_pos,
                    [white_uv; 6],
                    shimmer,
                    FULL_BRIGHT_LIGHT,
                );
            }
        }
    }
}

/// Expressive 3D prop held by a BlockSims character both in-world and inside the live GPU 3D HUD
/// bust portrait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimsHeldProp {
    None,
    /// Open hardcover book held with both hands + animated sweeping page turn!
    OpenBook,
    /// Ceramic coffee/espresso mug with handle & dark espresso top.
    CoffeeMug,
    /// Stainless steel spatula with wooden handle for cooking/grilling.
    Spatula,
    /// White ceramic dinner plate topped with golden grilled cheese / burger (plus right-hand fork).
    MealPlate,
    /// Sleek matte-black TV remote control with colorful buttons & red IR tip.
    TvRemote,
    /// 3D oval wooden artist palette with colorful paint dabs (left hand) + wooden paintbrush with
    /// cyan/gold tip (right hand) sweeping graceful arcs across the easel canvas!
    ArtistPaletteAndBrush,
}

const SIMS_CHAR_PX: f32 = 0.058;

#[inline]
fn sims_smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[inline]
fn sims_lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Evaluates the periodic smooth sip envelope (`0.0` at chest .. `1.0` sipping at lips, 3.2s cycle).
#[inline]
fn sims_coffee_sip_amount(time_s: f32, phase: f32) -> f32 {
    let c = (time_s + phase).rem_euclid(3.2);
    if c < 0.4 {
        0.0
    } else if c < 1.0 {
        sims_smoothstep((c - 0.4) / 0.6)
    } else if c < 1.75 {
        1.0
    } else if c < 2.35 {
        1.0 - sims_smoothstep((c - 1.75) / 0.6)
    } else {
        0.0
    }
}

/// Evaluates the periodic open-book page-turn progress (`0.0..=1.0` over 0.65s every 2.6s).
#[inline]
fn sims_book_page_turn_t(time_s: f32, phase: f32) -> f32 {
    let c = (time_s + phase * 0.7).rem_euclid(2.6);
    if c > 1.95 {
        sims_smoothstep((c - 1.95) / 0.65)
    } else {
        0.0
    }
}

/// Unified pose & 3D held-prop evaluator shared identically between live in-world 3D Sims
/// (`for_portrait = false`) and the transparent hardware GPU 3D HUD portrait bust
/// (`for_portrait = true`), covering all **24 [`studio_gameplay::SimPoseKind`]** stances.
///
/// Returns `(pose, held_prop, plumbob_head_y)`.
fn compute_sims_pose_and_prop(
    sim: &studio_gameplay::SimCharacter,
    time_s: f32,
    for_portrait: bool,
) -> (ArticulatedHeroPose, SimsHeldProp, f32) {
    use studio_gameplay::{SimEmotion, SimPoseKind};

    let phase = (sim.id as f32) * 1.37;
    let breathe = (time_s * 2.1 + phase).sin();
    let yaw_rad = if for_portrait {
        0.0
    } else {
        sim.yaw_deg.to_radians()
    };

    let mut pose = ArticulatedHeroPose {
        effective_yaw_rad: yaw_rad,
        ..Default::default()
    };
    let seated_thigh = -86.0_f32.to_radians();
    let seated_knee = 86.0_f32.to_radians() + 0.04;

    let (prop, plumbob_head_y) = match sim.pose {
        SimPoseKind::Idle => {
            let stressed =
                sim.emotion == SimEmotion::Uncomfortable || sim.needs.lowest().1 < 25.0;
            if stressed {
                // Iconic Sims 2 stressed/flustered reaction: both hands raised beside cheeks,
                // worried head shake & tense shoulder lift!
                let shake = (time_s * 3.8 + phase).sin();
                let tremor = (time_s * 8.5 + phase).sin();
                pose.torso_pitch = -0.05 + breathe * 0.02;
                pose.torso_roll = shake * 0.04;
                pose.head_yaw = shake * 0.24;
                pose.head_pitch = -0.06 + (time_s * 2.2 + phase).sin() * 0.06;
                pose.head_roll = (time_s * 2.6 + phase).cos() * 0.10;
                pose.r_arm_pitch = -2.42 + tremor * 0.06;
                pose.r_arm_yaw = 0.34;
                pose.r_arm_roll = -0.22;
                pose.l_arm_pitch = -2.42 - tremor * 0.06;
                pose.l_arm_yaw = -0.34;
                pose.l_arm_roll = 0.22;
            } else {
                pose.torso_pitch = breathe * 0.025;
                pose.head_yaw = (time_s * 0.78 + phase).sin() * if for_portrait { 0.22 } else { 0.16 };
                pose.head_pitch = (time_s * 1.15 + phase).cos() * 0.05;
                pose.head_roll = if for_portrait
                    && matches!(
                        sim.emotion,
                        SimEmotion::Happy | SimEmotion::Playful | SimEmotion::Energized
                    )
                {
                    (time_s * 1.4 + phase).sin() * 0.07
                } else {
                    0.0
                };
                pose.r_arm_pitch = -0.08 + breathe * 0.04;
                pose.l_arm_pitch = -0.08 - breathe * 0.04;
                pose.r_arm_roll = -0.07;
                pose.l_arm_roll = 0.07;
            }
            (SimsHeldProp::None, 1.86)
        }
        SimPoseKind::Walking => {
            let cyc = if for_portrait { time_s * 5.2 + phase } else { sim.walk_cycle };
            let s = cyc.sin();
            if !for_portrait {
                pose.root_y_offset = s.abs() * 0.045;
            }
            pose.torso_pitch = 0.08;
            pose.torso_yaw = s * 0.08;
            pose.head_yaw = -s * 0.05;
            pose.r_leg_pitch = s * 0.74;
            pose.l_leg_pitch = -s * 0.74;
            pose.r_arm_pitch = -s * 0.64;
            pose.l_arm_pitch = s * 0.64;
            pose.r_arm_roll = -0.07;
            pose.l_arm_roll = 0.07;
            (SimsHeldProp::None, 1.90)
        }
        SimPoseKind::Jogging => {
            let cyc = if for_portrait { time_s * 7.8 + phase } else { sim.walk_cycle };
            let s = cyc.sin();
            if !for_portrait {
                pose.root_y_offset = s.abs() * 0.085;
            }
            pose.torso_pitch = 0.22;
            pose.torso_yaw = s * 0.14;
            pose.head_pitch = -0.10;
            pose.r_leg_pitch = s * 1.04;
            pose.l_leg_pitch = -s * 1.04;
            pose.r_arm_pitch = -0.68 - s * 0.90;
            pose.l_arm_pitch = -0.68 + s * 0.90;
            pose.r_arm_roll = -0.12;
            pose.l_arm_roll = 0.12;
            (SimsHeldProp::None, 1.94)
        }
        SimPoseKind::TransitionSeat => {
            // Smooth continuous standing (0.0) <-> 90° bent-knee seated (1.0) transition!
            let b = sims_smoothstep(sim.transition_blend);
            let arch = (b * std::f32::consts::PI).sin();
            if !for_portrait {
                pose.root_y_offset = -0.34 * b;
            }
            pose.torso_pitch = 0.24 * arch - 0.06 * b + breathe * 0.015;
            pose.head_pitch = -0.10 * arch + 0.04 * b;
            pose.head_yaw = (time_s * 0.8 + phase).sin() * 0.08;
            pose.r_leg_pitch = -1.48 * b;
            pose.l_leg_pitch = -1.48 * b;
            pose.r_knee_bend = 1.48 * b;
            pose.l_knee_bend = 1.48 * b;
            pose.r_arm_pitch = -0.08 - 0.56 * b - 0.20 * arch;
            pose.l_arm_pitch = -0.08 - 0.56 * b - 0.20 * arch;
            pose.r_arm_yaw = 0.12 * b;
            pose.l_arm_yaw = -0.12 * b;
            pose.r_arm_roll = -0.07 - 0.07 * b - 0.10 * arch;
            pose.l_arm_roll = 0.07 + 0.07 * b + 0.10 * arch;
            (SimsHeldProp::None, sims_lerp(1.86, 1.68, b))
        }
        SimPoseKind::TransitionBed => {
            // Smooth 3-stage bed enter/exit animation:
            //  - b >= 0.50: lying flat <-> sitting on mattress edge
            //  - 0.22 <= b < 0.50: sitting on mattress edge <-> standing upright beside bed
            //  - b < 0.22 && exiting: classic cozy Sims overhead morning stretch (3D world + HUD bust!)
            let b = sim.transition_blend.clamp(0.0, 1.0);
            if b >= 0.50 {
                let t = sims_smoothstep((b - 0.50) / 0.50);
                let push = (t * std::f32::consts::PI).sin();
                if !for_portrait {
                    pose.root_pitch = -std::f32::consts::FRAC_PI_2 * t;
                    pose.root_y_offset = sims_lerp(-0.30, -0.06, t);
                }
                let leg_bend = 1.45 * (1.0 - t);
                pose.r_leg_pitch = -leg_bend;
                pose.l_leg_pitch = -leg_bend;
                pose.r_knee_bend = leg_bend;
                pose.l_knee_bend = leg_bend;
                pose.torso_pitch = 0.14 * push + breathe * 0.015;
                pose.head_pitch = sims_lerp(0.08, 0.0, t) - 0.06 * push;
                pose.r_arm_pitch = sims_lerp(-0.55, -0.10, t) - 0.22 * push;
                pose.l_arm_pitch = sims_lerp(-0.55, -0.10, t) - 0.22 * push;
                pose.r_arm_roll = -0.14 - 0.12 * push;
                pose.l_arm_roll = 0.14 + 0.12 * push;
                (SimsHeldProp::None, sims_lerp(1.68, 1.08, t))
            } else if b >= 0.22 {
                let t = sims_smoothstep((b - 0.22) / 0.28);
                let push = (t * std::f32::consts::PI).sin();
                if !for_portrait {
                    pose.root_y_offset = -0.30 * t;
                }
                let leg_bend = 1.45 * t;
                pose.r_leg_pitch = -leg_bend;
                pose.l_leg_pitch = -leg_bend;
                pose.r_knee_bend = leg_bend;
                pose.l_knee_bend = leg_bend;
                pose.torso_pitch = 0.22 * push + breathe * 0.015;
                pose.head_pitch = 0.08 * t - 0.08 * push;
                pose.r_arm_pitch = sims_lerp(-0.08, -0.55, t) - 0.18 * push;
                pose.l_arm_pitch = sims_lerp(-0.08, -0.55, t) - 0.18 * push;
                pose.r_arm_roll = sims_lerp(-0.07, -0.14, t) - 0.08 * push;
                pose.l_arm_roll = sims_lerp(0.07, 0.14, t) + 0.08 * push;
                (SimsHeldProp::None, sims_lerp(1.86, 1.68, t))
            } else if sim.transition_exiting {
                // Classic cozy Sims morning stretch — BOTH arms sweep high overhead!
                let s = ((b / 0.22).clamp(0.0, 1.0) * std::f32::consts::PI).sin();
                pose.torso_pitch = -0.14 * s + breathe * 0.015;
                pose.head_pitch = -0.18 * s;
                pose.head_roll = (time_s * 1.4 + phase).sin() * 0.05 * s;
                pose.r_arm_pitch = -2.65 * s;
                pose.l_arm_pitch = -2.65 * s;
                pose.r_arm_roll = -0.45 * s;
                pose.l_arm_roll = 0.45 * s;
                (SimsHeldProp::None, 1.86 + 0.14 * s)
            } else {
                let t = sims_smoothstep(b / 0.22);
                pose.torso_pitch = 0.06 * t + breathe * 0.02;
                pose.r_arm_pitch = -0.08 - 0.10 * t;
                pose.l_arm_pitch = -0.08 - 0.10 * t;
                pose.r_arm_roll = -0.07;
                pose.l_arm_roll = 0.07;
                (SimsHeldProp::None, 1.86)
            }
        }
        SimPoseKind::Sitting => {
            // 90° bent-knee seated posture resting cleanly on cushion, torso reclined against backrest!
            if !for_portrait {
                pose.root_y_offset = -0.155;
            }
            pose.torso_pitch = -0.08 + breathe * 0.02;
            pose.head_yaw = (time_s * 0.85 + phase).sin() * 0.22;
            pose.head_pitch = 0.04 + (time_s * 1.1 + phase).cos() * 0.03;
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            pose.r_arm_pitch = -0.66 + (time_s * 1.8 + phase).sin() * 0.06;
            pose.l_arm_pitch = -0.66 - (time_s * 1.7 + phase).sin() * 0.06;
            pose.r_arm_yaw = 0.12;
            pose.l_arm_yaw = -0.12;
            pose.r_arm_roll = -0.14;
            pose.l_arm_roll = 0.14;
            (SimsHeldProp::None, 1.68)
        }
        SimPoseKind::WatchingTv => {
            // Bent-knee seated reclined on Sofa holding TV remote with occasional click lift & chuckle bob!
            if !for_portrait {
                pose.root_y_offset = -0.155;
            }
            let chuckle = ((time_s * 5.4 + phase).sin() * 0.5 + 0.5).powf(2.0)
                * ((time_s * 0.75 + phase).sin().max(0.0));
            let click_c = (time_s + phase * 0.5).rem_euclid(2.9);
            let click_lift = if (2.2..2.75).contains(&click_c) {
                ((click_c - 2.2) / 0.55 * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            pose.torso_pitch = -0.12 + breathe * 0.018 + chuckle * 0.03;
            pose.head_yaw = (time_s * 0.85 + phase).sin() * 0.12;
            pose.head_pitch = -0.04 + chuckle * 0.07;
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            pose.r_arm_pitch = -1.16 - click_lift * 0.20;
            pose.r_arm_yaw = 0.14;
            pose.r_arm_roll = -0.06;
            pose.l_arm_pitch = -0.56 + breathe * 0.03;
            pose.l_arm_yaw = -0.10;
            pose.l_arm_roll = 0.18;
            (SimsHeldProp::TvRemote, 1.68)
        }
        SimPoseKind::ReadingBook => {
            // Bent-knee seated holding open hardcover 3D book with both hands + line-scanning head + page sweep!
            if !for_portrait {
                pose.root_y_offset = -0.155;
            }
            let page_t = sims_book_page_turn_t(time_s, phase);
            let page_lift = (page_t * std::f32::consts::PI).sin();
            pose.torso_pitch = if for_portrait { 0.03 } else { 0.04 } + breathe * 0.015;
            pose.head_pitch = if for_portrait { 0.21 } else { 0.26 };
            pose.head_yaw = (time_s * 1.45 + phase).sin() * 0.14;
            pose.head_roll = (time_s * 0.72 + phase).cos() * 0.04;
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            let arm_pitch = if for_portrait { -1.32 } else { -1.04 };
            pose.r_arm_pitch = arm_pitch - page_lift * 0.18;
            pose.r_arm_yaw = 0.36 + page_lift * 0.06;
            pose.r_arm_roll = -0.08;
            pose.l_arm_pitch = arm_pitch;
            pose.l_arm_yaw = -0.36;
            pose.l_arm_roll = 0.08;
            (SimsHeldProp::OpenBook, 1.68)
        }
        SimPoseKind::UsingPc => {
            // Bent-knee seated leaning forward onto keyboard with rapid alternating typing bounces!
            if !for_portrait {
                pose.root_y_offset = -0.16;
            }
            let type_r = (time_s * 14.5 + phase).sin();
            let type_l = (time_s * 16.0 + phase + 1.4).cos();
            pose.torso_pitch = 0.10 + breathe * 0.015;
            pose.head_yaw = (time_s * 1.2 + phase).sin() * 0.14;
            pose.head_pitch = 0.06 + (time_s * 2.1 + phase).cos() * 0.03;
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            pose.r_arm_pitch = -1.16 + type_r * 0.075;
            pose.r_arm_yaw = 0.22 + type_l * 0.03;
            pose.r_arm_roll = -0.06;
            pose.l_arm_pitch = -1.16 + type_l * 0.075;
            pose.l_arm_yaw = -0.22 + type_r * 0.03;
            pose.l_arm_roll = 0.06;
            (SimsHeldProp::None, 1.68)
        }
        SimPoseKind::SittingToilet => {
            if for_portrait {
                // Bashful/embarrassed Sims 2 hands-by-cheeks pose glancing shyly sideways!
                let glance = (time_s * 1.5 + phase).sin();
                pose.torso_pitch = 0.02;
                pose.head_yaw = 0.28 + glance * 0.12;
                pose.head_pitch = 0.08;
                pose.head_roll = -0.11;
                pose.r_arm_pitch = -2.34;
                pose.r_arm_yaw = 0.34;
                pose.r_arm_roll = -0.22;
                pose.l_arm_pitch = -2.34;
                pose.l_arm_yaw = -0.34;
                pose.l_arm_roll = 0.22;
            } else {
                pose.root_y_offset = -0.10;
                pose.torso_pitch = 0.08 + breathe * 0.02;
                pose.head_yaw = (time_s * 0.8 + phase).sin() * 0.16;
                pose.head_pitch = 0.10;
                pose.r_leg_pitch = seated_thigh;
                pose.l_leg_pitch = seated_thigh;
                pose.r_knee_bend = seated_knee;
                pose.l_knee_bend = seated_knee;
                pose.r_arm_pitch = -0.62;
                pose.l_arm_pitch = -0.62;
                pose.r_arm_yaw = 0.16;
                pose.l_arm_yaw = -0.16;
            }
            (SimsHeldProp::None, 1.72)
        }
        SimPoseKind::Sleeping => {
            if for_portrait {
                // Upright peaceful sleeping bust resting tilted head on folded hands + closed eyelids!
                pose.torso_pitch = breathe * 0.02;
                pose.torso_roll = 0.06;
                pose.head_yaw = -0.12;
                pose.head_pitch = 0.16 + breathe * 0.02;
                pose.head_roll = 0.28;
                pose.r_arm_pitch = -2.16;
                pose.r_arm_yaw = 0.42;
                pose.r_arm_roll = -0.18;
                pose.l_arm_pitch = -1.62;
                pose.l_arm_yaw = -0.44;
                pose.l_arm_roll = 0.10;
            } else {
                // Lying cleanly flat ON TOP of Double Bed mattress (y + 0.56) with head right on white pillow!
                pose.root_y_offset = -0.12 + breathe * 0.012;
                pose.root_pitch = -std::f32::consts::FRAC_PI_2;
                pose.head_yaw = 0.14 * (time_s * 0.35 + phase).sin();
                pose.r_arm_pitch = -0.10;
                pose.l_arm_pitch = -0.10;
                pose.r_arm_roll = -0.14;
                pose.l_arm_roll = 0.14;
            }
            (SimsHeldProp::None, 1.08)
        }
        SimPoseKind::Cooking => {
            // Standing at Stove/BBQ, right hand holding 3D Spatula stirring in figure-8 arcs + periodic flip!
            let stir_x = (time_s * 3.8 + phase).sin();
            let stir_y = (time_s * 7.6 + phase).sin();
            let flip_c = (time_s + phase * 0.4).rem_euclid(3.4);
            let flip = if flip_c > 2.85 {
                ((flip_c - 2.85) / 0.55 * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            pose.torso_pitch = 0.08 + breathe * 0.015;
            pose.torso_yaw = stir_x * 0.05;
            pose.head_pitch = 0.18 - flip * 0.08;
            pose.head_yaw = stir_x * 0.10;
            pose.r_arm_pitch = -1.10 + stir_y * 0.12 - flip * 0.38;
            pose.r_arm_yaw = 0.18 + stir_x * 0.22;
            pose.r_arm_roll = -0.10 + flip * 0.24;
            pose.l_arm_pitch = -0.52 + breathe * 0.03;
            pose.l_arm_yaw = -0.18;
            pose.l_arm_roll = 0.26;
            (SimsHeldProp::Spatula, 1.86)
        }
        SimPoseKind::DrinkingCoffee => {
            // Right hand holding 3D Ceramic Coffee Mug smoothly lifting toward mouth every ~3.2s!
            let sip_t = sims_coffee_sip_amount(time_s, phase);
            pose.torso_pitch = sims_lerp(0.02, -0.05, sip_t) + breathe * 0.015;
            pose.head_pitch = sims_lerp(0.04, -0.15, sip_t);
            pose.head_yaw = (time_s * 0.72 + phase).sin() * 0.10 * (1.0 - sip_t * 0.7);
            pose.r_arm_pitch = sims_lerp(-1.12, -1.78, sip_t);
            pose.r_arm_yaw = sims_lerp(0.24, 0.46, sip_t);
            pose.r_arm_roll = sims_lerp(-0.08, -0.04, sip_t);
            pose.l_arm_pitch = -0.18 + breathe * 0.03;
            pose.l_arm_roll = 0.12;
            (SimsHeldProp::CoffeeMug, 1.86)
        }
        SimPoseKind::Eating => {
            // Bent-knee seated holding MealPlate in left hand while right hand lifts fork bites to mouth!
            if !for_portrait {
                pose.root_y_offset = -0.155;
            }
            let bite_c = (time_s + phase * 0.6).rem_euclid(2.1);
            let bite = if (0.3..1.35).contains(&bite_c) {
                ((bite_c - 0.3) / 1.05 * std::f32::consts::PI).sin().powf(1.2)
            } else {
                0.0
            };
            let chew = (time_s * 8.0 + phase).sin() * 0.028 * (1.0 - bite);
            pose.torso_pitch = 0.06;
            pose.head_pitch = 0.09 + bite * 0.08 + chew;
            pose.head_yaw = (time_s * 0.9 + phase).sin() * 0.08;
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            pose.l_arm_pitch = if for_portrait { -1.18 } else { -1.04 };
            pose.l_arm_yaw = -0.32;
            pose.l_arm_roll = 0.08;
            pose.r_arm_pitch = -1.02 - bite * 0.70;
            pose.r_arm_yaw = 0.28 + bite * 0.18;
            pose.r_arm_roll = -0.06;
            (SimsHeldProp::MealPlate, 1.68)
        }
        SimPoseKind::WashingHands => {
            // Leaning slightly over sink/shower with brisk alternating forearm scrub!
            let scrub = (time_s * 9.5 + phase).sin();
            pose.torso_pitch = 0.16 + breathe * 0.02;
            pose.head_pitch = 0.24;
            pose.head_yaw = scrub * 0.05;
            pose.r_arm_pitch = -1.16 + scrub * 0.14;
            pose.r_arm_yaw = 0.34 - scrub * 0.08;
            pose.r_arm_roll = -0.08;
            pose.l_arm_pitch = -1.16 - scrub * 0.14;
            pose.l_arm_yaw = -0.34 - scrub * 0.08;
            pose.l_arm_roll = 0.08;
            (SimsHeldProp::None, 1.84)
        }
        SimPoseKind::AdmiringMirror => {
            // Confident chest-out pose rotating head 3/4 left/right + playful finger-gun / collar adjust!
            let admire = (time_s * 1.45 + phase).sin();
            let pose_phase = (time_s * 0.85 + phase).sin() * 0.5 + 0.5;
            pose.torso_pitch = -0.07;
            pose.torso_yaw = admire * 0.18;
            pose.head_yaw = admire * 0.34;
            pose.head_roll = (time_s * 1.45 + phase).cos() * 0.08;
            pose.head_pitch = -0.05;
            pose.r_arm_pitch = -1.45 - pose_phase * 0.35;
            pose.r_arm_yaw = 0.16 + pose_phase * 0.18;
            pose.r_arm_roll = -0.14;
            pose.l_arm_pitch = -0.78 + pose_phase * 0.22;
            pose.l_arm_yaw = -0.26;
            pose.l_arm_roll = 0.28;
            (SimsHeldProp::None, 1.88)
        }
        SimPoseKind::UsingStanding => {
            let w = (time_s * 5.2 + phase).sin();
            pose.torso_pitch = 0.10;
            pose.head_pitch = 0.14;
            pose.r_arm_pitch = -1.10 + w * 0.28;
            pose.l_arm_pitch = -0.96 - w * 0.24;
            pose.r_arm_yaw = 0.18;
            pose.l_arm_yaw = -0.18;
            pose.r_arm_roll = -0.08;
            pose.l_arm_roll = 0.08;
            (SimsHeldProp::None, 1.86)
        }
        SimPoseKind::Chatting => {
            let g1 = (time_s * 4.4 + phase).sin();
            let g2 = (time_s * 3.1 + phase + 1.1).cos();
            pose.torso_yaw = g2 * 0.11;
            pose.head_yaw = g2 * 0.20;
            pose.head_pitch = (time_s * 2.6 + phase).sin() * 0.11;
            pose.r_arm_pitch = -0.82 + g1 * 0.38;
            pose.l_arm_pitch = -0.74 - g2 * 0.34;
            pose.r_arm_yaw = 0.14 + g1 * 0.12;
            pose.l_arm_yaw = -0.14 - g2 * 0.12;
            pose.r_arm_roll = -0.22 - g1.abs() * 0.16;
            pose.l_arm_roll = 0.22 + g2.abs() * 0.16;
            (SimsHeldProp::None, 1.86)
        }
        SimPoseKind::Listening => {
            // Attentive partner stance during 2-Sim chat: encouraging nods, warm sway & chuckle bounce!
            let nod = (time_s * 3.4 + phase).sin();
            let sway = (time_s * 1.45 + phase).sin();
            let chuckle = ((time_s * 5.2 + phase).sin() * 0.5 + 0.5).powf(2.0)
                * ((time_s * 0.85 + phase + 0.6).sin().max(0.0));
            if !for_portrait {
                pose.root_y_offset = chuckle * 0.028;
            }
            pose.torso_pitch = 0.04 + breathe * 0.02 - chuckle * 0.04;
            pose.torso_yaw = sway * 0.08;
            pose.torso_roll = sway * 0.035;
            pose.head_pitch = 0.06 + nod * 0.13 + chuckle * 0.06;
            pose.head_yaw = sway * 0.11;
            pose.head_roll = (time_s * 1.1 + phase).cos() * 0.07;
            pose.r_arm_pitch = -0.46 - chuckle * 0.18 + breathe * 0.04;
            pose.l_arm_pitch = -0.46 - chuckle * 0.14 - breathe * 0.04;
            pose.r_arm_yaw = 0.24;
            pose.l_arm_yaw = -0.24;
            pose.r_arm_roll = -0.12;
            pose.l_arm_roll = 0.12;
            (SimsHeldProp::None, 1.86)
        }
        SimPoseKind::PlayingPiano => {
            // Seated 90° bent-knee on piano bench with rhythmic alternating ivory-key playing & sway!
            if !for_portrait {
                pose.root_y_offset = -0.155;
            }
            let sway = (time_s * 1.85 + phase).sin();
            let key_r = (time_s * 8.4 + phase).sin();
            let key_l = (time_s * 6.8 + phase + 1.3).cos();
            let flourish = (time_s * 2.1 + phase).sin();
            pose.torso_pitch = 0.11 + (time_s * 3.7 + phase).sin() * 0.03;
            pose.torso_yaw = sway * 0.09;
            pose.torso_roll = sway * 0.06;
            pose.head_pitch = 0.18 + (time_s * 3.7 + phase).cos() * 0.06;
            pose.head_yaw = sway * 0.18;
            pose.head_roll = sway * 0.10;
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            pose.r_arm_pitch = -1.14 + key_r * 0.10;
            pose.l_arm_pitch = -1.14 + key_l * 0.10;
            pose.r_arm_yaw = 0.10 + flourish * 0.14;
            pose.l_arm_yaw = -0.10 + flourish * 0.12;
            pose.r_arm_roll = -0.10 - key_r.abs() * 0.05;
            pose.l_arm_roll = 0.10 + key_l.abs() * 0.05;
            (SimsHeldProp::None, 1.68)
        }
        SimPoseKind::PlayingChess => {
            // Seated 90° bent-knee at chessboard: left hand resting thoughtfully on chin,
            // right hand periodically reaching forward to move a chess piece!
            if !for_portrait {
                pose.root_y_offset = -0.155;
            }
            let move_c = (time_s + phase * 0.6).rem_euclid(3.6);
            let reach = if (2.2..3.3).contains(&move_c) {
                ((move_c - 2.2) / 1.1 * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            pose.torso_pitch = 0.10 + reach * 0.12 + breathe * 0.015;
            pose.head_pitch = 0.24 - reach * 0.05;
            pose.head_yaw = (time_s * 0.85 + phase).sin() * 0.16 * (1.0 - reach * 0.5);
            pose.head_roll = 0.08 * (1.0 - reach * 0.5);
            pose.r_leg_pitch = seated_thigh;
            pose.l_leg_pitch = seated_thigh;
            pose.r_knee_bend = seated_knee;
            pose.l_knee_bend = seated_knee;
            pose.l_arm_pitch = -2.18 + breathe * 0.03;
            pose.l_arm_yaw = -0.42;
            pose.l_arm_roll = 0.16;
            pose.r_arm_pitch = sims_lerp(-0.66, -1.36, reach);
            pose.r_arm_yaw = sims_lerp(0.14, 0.24, reach);
            pose.r_arm_roll = -0.10;
            (SimsHeldProp::None, 1.68)
        }
        SimPoseKind::PaintingEasel => {
            // Standing at artist easel cradling 3D oval wooden palette in left hand while sweeping
            // graceful paintbrush strokes across the canvas with the right hand!
            let stroke_x = (time_s * 2.8 + phase).sin();
            let stroke_y = (time_s * 4.2 + phase + 0.7).cos();
            let admire = ((time_s * 0.55 + phase).sin() * 0.5 + 0.5).powf(3.0);
            pose.torso_pitch = 0.05 - admire * 0.08 + breathe * 0.015;
            pose.torso_yaw = -0.10 + stroke_x * 0.06;
            pose.head_pitch = -0.04 + stroke_y * 0.05;
            pose.head_yaw = 0.08 + stroke_x * 0.10;
            pose.head_roll = (time_s * 1.1 + phase).sin() * 0.08;
            pose.l_arm_pitch = if for_portrait { -1.24 } else { -1.08 } + breathe * 0.03;
            pose.l_arm_yaw = -0.34;
            pose.l_arm_roll = 0.14;
            pose.r_arm_pitch = if for_portrait { -1.48 } else { -1.36 }
                + stroke_y * 0.22 * (1.0 - admire * 0.5);
            pose.r_arm_yaw = 0.22 + stroke_x * 0.26 * (1.0 - admire * 0.5);
            pose.r_arm_roll = -0.12 - stroke_x * 0.10;
            (SimsHeldProp::ArtistPaletteAndBrush, 1.88)
        }
        SimPoseKind::Dancing => {
            // Joyful rhythmic full-body dance groove: alternating pumping arms, swaying hips/shoulders,
            // bouncy knees & nodding head!
            let beat = time_s * 6.8 + phase;
            let b_sin = beat.sin();
            let b_cos = beat.cos();
            let bounce = (beat * 2.0).sin() * 0.5 + 0.5;
            if !for_portrait {
                pose.root_y_offset = -0.055 * bounce + 0.035;
            }
            pose.torso_yaw = b_sin * 0.24;
            pose.torso_roll = b_cos * 0.13;
            pose.torso_pitch = 0.06 * bounce - 0.04;
            pose.head_yaw = -b_sin * 0.14;
            pose.head_pitch = 0.10 * bounce - 0.04;
            pose.head_roll = b_sin * 0.12;
            pose.r_arm_pitch = -1.65 - b_sin * 0.62;
            pose.l_arm_pitch = -1.65 + b_sin * 0.62;
            pose.r_arm_yaw = 0.18 + b_cos * 0.16;
            pose.l_arm_yaw = -0.18 + b_cos * 0.16;
            pose.r_arm_roll = -0.28 - b_sin.max(0.0) * 0.24;
            pose.l_arm_roll = 0.28 + (-b_sin).max(0.0) * 0.24;
            let knee = 0.26 * bounce;
            pose.r_leg_pitch = -knee + b_sin * 0.18;
            pose.l_leg_pitch = -knee - b_sin * 0.18;
            pose.r_knee_bend = knee + 0.12 * bounce;
            pose.l_knee_bend = knee + 0.12 * bounce;
            (SimsHeldProp::None, 1.92)
        }
        SimPoseKind::WorkingOut => {
            // Energetic jogging-in-place fitness run on the treadmill belt with brisk pumping arms
            // & athletic forward lean!
            let cyc = time_s * 9.6 + phase;
            let s = cyc.sin();
            if !for_portrait {
                pose.root_y_offset = s.abs() * 0.075;
            }
            pose.torso_pitch = 0.18 + (cyc * 2.0).sin() * 0.03;
            pose.torso_yaw = s * 0.16;
            pose.torso_roll = -s * 0.05;
            pose.head_pitch = -0.10 + (cyc * 2.0).cos() * 0.03;
            pose.head_yaw = -s * 0.06;
            pose.r_arm_pitch = -0.92 - s * 0.88;
            pose.l_arm_pitch = -0.92 + s * 0.88;
            pose.r_arm_yaw = 0.16;
            pose.l_arm_yaw = -0.16;
            pose.r_arm_roll = -0.14;
            pose.l_arm_roll = 0.14;
            pose.r_leg_pitch = s * 0.96;
            pose.l_leg_pitch = -s * 0.96;
            pose.r_knee_bend = (-s).max(0.0) * 0.65;
            pose.l_knee_bend = s.max(0.0) * 0.65;
            (SimsHeldProp::None, 1.94)
        }
    };

    (pose, prop, plumbob_head_y)
}

/// Emits crisp 3D held prop geometry (`OpenBook`, `CoffeeMug`, `Spatula`, `MealPlate`, `TvRemote`)
/// attached to the Sim's evaluated skeletal bones for both in-world Sims and the live GPU 3D bust.
#[allow(clippy::too_many_arguments)]
fn push_sims_held_prop(
    out: &mut Vec<Vertex>,
    prop: SimsHeldProp,
    sim: &studio_gameplay::SimCharacter,
    bones: &ArticulatedHeroBones,
    px: f32,
    time_s: f32,
    for_portrait: bool,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let phase = (sim.id as f32) * 1.37;
    let is_alex = sim.skin_name.eq_ignore_ascii_case("alex");
    let upright_rot = Mat4::from_rotation_y(if for_portrait {
        0.0
    } else {
        -sim.yaw_deg.to_radians()
    });

    match prop {
        SimsHeldProp::None => {}
        SimsHeldProp::OpenBook => {
            // Rich crimson leather cover for Steve, deep teal leather cover for Alex!
            let cover_rgb = if is_alex {
                [0.10, 0.44, 0.50]
            } else {
                [0.58, 0.12, 0.16]
            };
            let spine_rgb = [cover_rgb[0] * 0.72, cover_rgb[1] * 0.72, cover_rgb[2] * 0.72];
            let gold_rgb = [0.92, 0.76, 0.30];
            let page_l_rgb = [0.97, 0.94, 0.85];
            let page_r_rgb = [0.95, 0.91, 0.81];
            let ink_rgb = [0.34, 0.30, 0.28];

            let book_y = if for_portrait { 7.6 * px } else { 5.2 * px };
            let book_z = if for_portrait { 6.2 * px } else { 6.6 * px };
            let book_tilt = if for_portrait { -0.46 } else { -0.55 };
            let book_mat = bones.torso_mat
                * Mat4::from_translation(Vec3::new(0.0, book_y, book_z))
                * Mat4::from_rotation_x(book_tilt);

            // Leather spine + gold foil spine trim
            push_shaded_voxel_box(
                out,
                book_mat * Mat4::from_translation(Vec3::new(0.0, -0.012, 0.0)),
                Vec3::new(0.046, 0.036, 0.32),
                cam_pos,
                white_uv,
                spine_rgb,
                1.0,
            );
            for &gz in &[-0.105_f32, 0.105] {
                push_shaded_voxel_box(
                    out,
                    book_mat * Mat4::from_translation(Vec3::new(0.0, -0.014, gz)),
                    Vec3::new(0.050, 0.038, 0.020),
                    cam_pos,
                    white_uv,
                    gold_rgb,
                    1.0,
                );
            }

            // Left & right angled leather covers + cream page blocks + subtle ink text lines
            let open_angle = 0.28_f32;
            let left_wing = book_mat * Mat4::from_rotation_z(-open_angle);
            let right_wing = book_mat * Mat4::from_rotation_z(open_angle);

            push_shaded_voxel_box(
                out,
                left_wing * Mat4::from_translation(Vec3::new(-0.108, 0.0, 0.0)),
                Vec3::new(0.21, 0.020, 0.32),
                cam_pos,
                white_uv,
                cover_rgb,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                right_wing * Mat4::from_translation(Vec3::new(0.108, 0.0, 0.0)),
                Vec3::new(0.21, 0.020, 0.32),
                cam_pos,
                white_uv,
                cover_rgb,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                left_wing * Mat4::from_translation(Vec3::new(-0.100, 0.026, 0.0)),
                Vec3::new(0.188, 0.034, 0.288),
                cam_pos,
                white_uv,
                page_l_rgb,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                right_wing * Mat4::from_translation(Vec3::new(0.100, 0.026, 0.0)),
                Vec3::new(0.188, 0.034, 0.288),
                cam_pos,
                white_uv,
                page_r_rgb,
                1.0,
            );

            // Subtle printed text rows on both open pages
            for row in 0..3 {
                let rz = -0.075 + (row as f32) * 0.070;
                push_shaded_voxel_box(
                    out,
                    left_wing * Mat4::from_translation(Vec3::new(-0.100, 0.045, rz)),
                    Vec3::new(0.132, 0.006, 0.018),
                    cam_pos,
                    white_uv,
                    ink_rgb,
                    1.0,
                );
                push_shaded_voxel_box(
                    out,
                    right_wing * Mat4::from_translation(Vec3::new(0.100, 0.045, rz)),
                    Vec3::new(0.132, 0.006, 0.018),
                    cam_pos,
                    white_uv,
                    ink_rgb,
                    1.0,
                );
            }

            // Animated thin cream page sweeping smoothly across every ~2.6s!
            let page_t = sims_book_page_turn_t(time_s, phase);
            let sweep_angle = if page_t > 0.001 {
                sims_lerp(open_angle, std::f32::consts::PI - open_angle, page_t)
            } else {
                // Gentle resting curled page edge ready to flip
                open_angle + 0.14 + (time_s * 1.8 + phase).sin().abs() * 0.05
            };
            let turn_hinge = book_mat
                * Mat4::from_translation(Vec3::new(0.0, 0.040, 0.0))
                * Mat4::from_rotation_z(sweep_angle);
            push_shaded_voxel_box(
                out,
                turn_hinge * Mat4::from_translation(Vec3::new(0.094, 0.004, 0.0)),
                Vec3::new(0.186, 0.009, 0.280),
                cam_pos,
                white_uv,
                [0.99, 0.97, 0.90],
                1.0,
            );
        }
        SimsHeldProp::CoffeeMug => {
            let sip_t = sims_coffee_sip_amount(time_s, phase);
            let hand_pos = bones.right_hand_mat.w_axis.truncate();
            let mug_mat = Mat4::from_translation(hand_pos)
                * upright_rot
                * Mat4::from_rotation_x(-sip_t * 0.44);
            let ceramic = [0.95, 0.93, 0.88];
            let band = if is_alex {
                [0.24, 0.68, 0.56]
            } else {
                [0.20, 0.58, 0.72]
            };
            let espresso = [0.22, 0.12, 0.06];
            let crema = [0.76, 0.58, 0.36];

            // Mug body + accent band
            push_shaded_voxel_box(
                out,
                mug_mat,
                Vec3::new(0.135, 0.165, 0.135),
                cam_pos,
                white_uv,
                ceramic,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                mug_mat * Mat4::from_translation(Vec3::new(0.0, -0.01, 0.0)),
                Vec3::new(0.142, 0.042, 0.142),
                cam_pos,
                white_uv,
                band,
                1.0,
            );
            // Dark steamed espresso top + creamy foam dot
            push_shaded_voxel_box(
                out,
                mug_mat * Mat4::from_translation(Vec3::new(0.0, 0.078, 0.0)),
                Vec3::new(0.105, 0.018, 0.105),
                cam_pos,
                white_uv,
                espresso,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                mug_mat * Mat4::from_translation(Vec3::new(0.015, 0.088, 0.010)),
                Vec3::new(0.042, 0.008, 0.042),
                cam_pos,
                white_uv,
                crema,
                1.0,
            );
            // Ceramic C-handle on outer side (-X)
            push_shaded_voxel_box(
                out,
                mug_mat * Mat4::from_translation(Vec3::new(-0.085, 0.042, 0.0)),
                Vec3::new(0.048, 0.022, 0.028),
                cam_pos,
                white_uv,
                ceramic,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                mug_mat * Mat4::from_translation(Vec3::new(-0.085, -0.042, 0.0)),
                Vec3::new(0.048, 0.022, 0.028),
                cam_pos,
                white_uv,
                ceramic,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                mug_mat * Mat4::from_translation(Vec3::new(-0.104, 0.0, 0.0)),
                Vec3::new(0.024, 0.102, 0.028),
                cam_pos,
                white_uv,
                ceramic,
                1.0,
            );
        }
        SimsHeldProp::Spatula => {
            let spat_mat = bones.right_hand_mat
                * Mat4::from_translation(Vec3::new(0.0, -0.02, 0.03))
                * Mat4::from_rotation_x(-0.42);
            let wood = [0.50, 0.29, 0.14];
            let steel = [0.80, 0.84, 0.89];
            let slot_dark = [0.24, 0.27, 0.31];

            // Wooden handle + brass bolster + stainless shaft + slotted turner blade
            push_shaded_voxel_box(
                out,
                spat_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.04)),
                Vec3::new(0.044, 0.040, 0.21),
                cam_pos,
                white_uv,
                wood,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                spat_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.21)),
                Vec3::new(0.028, 0.022, 0.17),
                cam_pos,
                white_uv,
                steel,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                spat_mat * Mat4::from_translation(Vec3::new(0.0, -0.012, 0.36)),
                Vec3::new(0.135, 0.016, 0.155),
                cam_pos,
                white_uv,
                steel,
                1.0,
            );
            for &sx in &[-0.028_f32, 0.028] {
                push_shaded_voxel_box(
                    out,
                    spat_mat * Mat4::from_translation(Vec3::new(sx, -0.008, 0.365)),
                    Vec3::new(0.018, 0.019, 0.095),
                    cam_pos,
                    white_uv,
                    slot_dark,
                    1.0,
                );
            }
        }
        SimsHeldProp::MealPlate => {
            // Left hand cradles a level white ceramic dinner plate + golden grilled cheese/burger!
            let l_hand_pos = bones.left_hand_mat.w_axis.truncate();
            let plate_mat = Mat4::from_translation(l_hand_pos + Vec3::Y * 0.03) * upright_rot;
            push_shaded_voxel_box(
                out,
                plate_mat,
                Vec3::new(0.30, 0.026, 0.30),
                cam_pos,
                white_uv,
                [0.97, 0.98, 1.0],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                plate_mat * Mat4::from_translation(Vec3::new(0.0, 0.014, 0.0)),
                Vec3::new(0.22, 0.012, 0.22),
                cam_pos,
                white_uv,
                [0.91, 0.94, 0.97],
                1.0,
            );
            // Golden toasted grilled cheese / burger stack
            push_shaded_voxel_box(
                out,
                plate_mat * Mat4::from_translation(Vec3::new(0.0, 0.034, 0.0)),
                Vec3::new(0.145, 0.030, 0.145),
                cam_pos,
                white_uv,
                [0.86, 0.62, 0.26],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                plate_mat * Mat4::from_translation(Vec3::new(0.0, 0.056, 0.0)),
                Vec3::new(0.158, 0.020, 0.158),
                cam_pos,
                white_uv,
                [0.99, 0.78, 0.16],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                plate_mat * Mat4::from_translation(Vec3::new(0.0, 0.074, 0.0)),
                Vec3::new(0.142, 0.024, 0.142),
                cam_pos,
                white_uv,
                [0.44, 0.24, 0.13],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                plate_mat * Mat4::from_translation(Vec3::new(0.0, 0.090, 0.0)),
                Vec3::new(0.152, 0.016, 0.152),
                cam_pos,
                white_uv,
                [0.32, 0.74, 0.24],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                plate_mat * Mat4::from_translation(Vec3::new(0.0, 0.110, 0.0)),
                Vec3::new(0.145, 0.028, 0.145),
                cam_pos,
                white_uv,
                [0.89, 0.65, 0.28],
                1.0,
            );

            // Sleek silver fork held in right hand lifting bites smoothly to mouth!
            let fork_mat = bones.right_hand_mat
                * Mat4::from_translation(Vec3::new(0.0, -0.01, 0.04))
                * Mat4::from_rotation_x(-0.25);
            push_shaded_voxel_box(
                out,
                fork_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.05)),
                Vec3::new(0.024, 0.020, 0.18),
                cam_pos,
                white_uv,
                [0.82, 0.86, 0.90],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                fork_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.16)),
                Vec3::new(0.056, 0.014, 0.065),
                cam_pos,
                white_uv,
                [0.85, 0.89, 0.93],
                1.0,
            );
        }
        SimsHeldProp::TvRemote => {
            let rem_mat = bones.right_hand_mat
                * Mat4::from_translation(Vec3::new(0.0, -0.01, 0.06))
                * Mat4::from_rotation_x(-0.20);
            // Matte charcoal remote body
            push_shaded_voxel_box(
                out,
                rem_mat,
                Vec3::new(0.072, 0.032, 0.21),
                cam_pos,
                white_uv,
                [0.16, 0.18, 0.23],
                1.0,
            );
            // Red power button + sky/emerald control buttons + IR LED tip
            push_shaded_voxel_box(
                out,
                rem_mat * Mat4::from_translation(Vec3::new(-0.016, 0.019, 0.068)),
                Vec3::new(0.022, 0.010, 0.022),
                cam_pos,
                white_uv,
                [0.94, 0.20, 0.22],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                rem_mat * Mat4::from_translation(Vec3::new(0.0, 0.019, 0.015)),
                Vec3::new(0.038, 0.010, 0.038),
                cam_pos,
                white_uv,
                [0.32, 0.74, 0.96],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                rem_mat * Mat4::from_translation(Vec3::new(0.0, 0.019, -0.042)),
                Vec3::new(0.044, 0.010, 0.044),
                cam_pos,
                white_uv,
                [0.24, 0.86, 0.44],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                rem_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.110)),
                Vec3::new(0.022, 0.018, 0.016),
                cam_pos,
                white_uv,
                [0.72, 0.12, 0.14],
                1.0,
            );
        }
        SimsHeldProp::ArtistPaletteAndBrush => {
            // Left hand: 3D oval honey-birch artist palette with thumb hole + 5 vibrant paint dabs!
            let l_hand_pos = bones.left_hand_mat.w_axis.truncate();
            let palette_tilt = if for_portrait { -0.62 } else { -0.24 };
            let pal_mat = Mat4::from_translation(l_hand_pos + Vec3::new(0.0, 0.03, 0.03))
                * upright_rot
                * Mat4::from_rotation_x(palette_tilt)
                * Mat4::from_rotation_z(if for_portrait { 0.18 } else { 0.06 });
            let wood_main = [0.76, 0.56, 0.34];
            let wood_rim = [0.64, 0.44, 0.25];
            // Layered oval wooden palette body
            push_shaded_voxel_box(
                out,
                pal_mat,
                Vec3::new(0.28, 0.020, 0.22),
                cam_pos,
                white_uv,
                wood_main,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                pal_mat,
                Vec3::new(0.33, 0.018, 0.145),
                cam_pos,
                white_uv,
                wood_main,
                1.0,
            );
            push_shaded_voxel_box(
                out,
                pal_mat,
                Vec3::new(0.19, 0.018, 0.27),
                cam_pos,
                white_uv,
                wood_rim,
                1.0,
            );
            // Dark thumb-hole cutout accent
            push_shaded_voxel_box(
                out,
                pal_mat * Mat4::from_translation(Vec3::new(-0.075, 0.008, -0.055)),
                Vec3::new(0.048, 0.012, 0.048),
                cam_pos,
                white_uv,
                [0.24, 0.16, 0.10],
                1.0,
            );
            // 5 vivid oil-paint dabs arranged along the outer artist arc
            const DABS: [([f32; 2], [f32; 3]); 5] = [
                ([-0.085, 0.055], [0.92, 0.20, 0.22]), // crimson red
                ([-0.020, 0.095], [0.98, 0.80, 0.18]), // cadmium yellow
                ([0.060, 0.082], [0.18, 0.72, 0.96]),  // cerulean cyan-blue
                ([0.105, 0.020], [0.22, 0.80, 0.38]),  // emerald green
                ([0.072, -0.055], [0.97, 0.96, 0.92]), // titanium white
            ];
            for ([dx, dz], rgb) in DABS {
                push_shaded_voxel_box(
                    out,
                    pal_mat * Mat4::from_translation(Vec3::new(dx, 0.018, dz)),
                    Vec3::new(0.046, 0.018, 0.046),
                    cam_pos,
                    white_uv,
                    rgb,
                    1.0,
                );
            }

            // Right hand: wooden artist paintbrush with silver ferrule & cyan/gold paint-dipped tip!
            let brush_mat = bones.right_hand_mat
                * Mat4::from_translation(Vec3::new(0.0, -0.01, 0.04))
                * Mat4::from_rotation_x(-0.34);
            // Tapered hardwood handle
            push_shaded_voxel_box(
                out,
                brush_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.04)),
                Vec3::new(0.026, 0.026, 0.24),
                cam_pos,
                white_uv,
                [0.56, 0.30, 0.15],
                1.0,
            );
            // Brushed silver ferrule collar
            push_shaded_voxel_box(
                out,
                brush_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.185)),
                Vec3::new(0.032, 0.032, 0.058),
                cam_pos,
                white_uv,
                [0.82, 0.86, 0.90],
                1.0,
            );
            // Sable bristle base
            push_shaded_voxel_box(
                out,
                brush_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.235)),
                Vec3::new(0.034, 0.024, 0.048),
                cam_pos,
                white_uv,
                [0.24, 0.18, 0.14],
                1.0,
            );
            // Vivid cyan + golden highlight paint-dipped tip
            push_shaded_voxel_box(
                out,
                brush_mat * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.276)),
                Vec3::new(0.030, 0.020, 0.040),
                cam_pos,
                white_uv,
                [0.20, 0.84, 0.96],
                1.0,
            );
            push_shaded_voxel_box(
                out,
                brush_mat * Mat4::from_translation(Vec3::new(0.0, 0.006, 0.288)),
                Vec3::new(0.022, 0.012, 0.020),
                cam_pos,
                white_uv,
                [0.98, 0.82, 0.24],
                1.0,
            );
        }
    }
}

/// Emits subtle 3D closed-eyelid strips over the Sim's eyes when `Sleeping`.
fn push_sims_sleeping_eyelids(
    out: &mut Vec<Vertex>,
    head_box_mat: Mat4,
    px: f32,
    skin_name: &str,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let pal = dungeons_hero_fallback_palette(&skin_name.to_ascii_lowercase());
    let lid_rgb = [
        (pal.skin[0] * 0.94).min(1.0),
        (pal.skin[1] * 0.92).min(1.0),
        (pal.skin[2] * 0.92).min(1.0),
    ];
    let lash_rgb = [0.22, 0.14, 0.10];

    for &ex in &[-2.0_f32, 2.0] {
        // Warm skin-colored closed eyelid covering the eye strip
        push_shaded_voxel_box(
            out,
            head_box_mat * Mat4::from_translation(Vec3::new(ex * px, -0.45 * px, 4.10 * px)),
            Vec3::new(2.15 * px, 1.15 * px, 0.20 * px),
            cam_pos,
            white_uv,
            lid_rgb,
            1.0,
        );
        // Crisp dark closed-eyelash crease line along the bottom of the lid
        push_shaded_voxel_box(
            out,
            head_box_mat * Mat4::from_translation(Vec3::new(ex * px, -0.82 * px, 4.18 * px)),
            Vec3::new(2.05 * px, 0.36 * px, 0.16 * px),
            cam_pos,
            white_uv,
            lash_rgb,
            1.0,
        );
    }
}

/// Emits the waist-up articulated Sim upper body (`torso + head + arms + outer skin layers +
/// sleeping closed eyelids + 3D held props`, NO legs!), shared identically by
/// [`build_sims_bust_preview_mesh`] and [`push_sims_world_vfx`].
#[allow(clippy::too_many_arguments)]
fn push_sims_upper_body_geometry(
    entity_out: &mut Vec<Vertex>,
    sim: &studio_gameplay::SimCharacter,
    bones: &ArticulatedHeroBones,
    prop: SimsHeldProp,
    skin_uv_rect: Option<[f32; 4]>,
    px: f32,
    time_s: f32,
    for_portrait: bool,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let torso_sz = Vec3::new(8.0 * px, 12.0 * px, 4.0 * px);
    let head_sz = Vec3::new(8.0 * px, 8.0 * px, 8.0 * px);
    let limb_sz = Vec3::new(4.0 * px, 12.0 * px, 4.0 * px);
    let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);

    let torso_box_mat = bones.torso_mat * Mat4::from_translation(Vec3::new(0.0, 6.0 * px, 0.0));
    let head_box_mat = bones.head_mat * Mat4::from_translation(Vec3::new(0.0, 4.0 * px, 0.0));
    let r_arm_box_mat =
        bones.right_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));
    let l_arm_box_mat =
        bones.left_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));

    if let Some(skin_rect) = skin_uv_rect {
        let r_sleeve_uv = studio_rigging::skin::mc_box_uv(40.0, 32.0, 4.0, 12.0, 4.0);
        let l_sleeve_uv = studio_rigging::skin::mc_box_uv(48.0, 48.0, 4.0, 12.0, 4.0);
        let sleeve_sz = Vec3::new(4.45 * px, 12.45 * px, 4.45 * px);

        push_entity_box_uv(
            entity_out,
            torso_box_mat,
            torso_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Torso, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box_mat,
            head_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Head, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_arm_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::RightArmFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_arm_box_mat,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::LeftArmFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        // Outer 64×64 Minecraft skin layers: jacket, hair/hat, right & left sleeves!
        push_entity_box_uv(
            entity_out,
            torso_box_mat,
            Vec3::new(8.45 * px, 12.45 * px, 4.45 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::TorsoOverlay, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box_mat,
            Vec3::new(8.85 * px, 8.85 * px, 8.85 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::HeadOverlay, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_arm_box_mat,
            sleeve_sz,
            cam_pos,
            map_mc_box_face_uvs(r_sleeve_uv, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_arm_box_mat,
            sleeve_sz,
            cam_pos,
            map_mc_box_face_uvs(l_sleeve_uv, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
    } else {
        let skin_lower = sim.skin_name.to_ascii_lowercase();
        let pal = dungeons_hero_fallback_palette(&skin_lower);
        push_shaded_voxel_box(
            entity_out,
            torso_box_mat,
            torso_sz,
            cam_pos,
            white_uv,
            pal.tunic,
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            head_box_mat,
            head_sz,
            cam_pos,
            white_uv,
            pal.skin,
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            head_box_mat * Mat4::from_translation(Vec3::new(0.0, 2.9 * px, 0.0)),
            Vec3::new(8.4 * px, 2.6 * px, 8.4 * px),
            cam_pos,
            white_uv,
            pal.hair,
            1.0,
        );
        // Stylized fallback eyes when entity atlas skin is absent
        for &ex in &[-2.0_f32, 2.0] {
            push_shaded_voxel_box(
                entity_out,
                head_box_mat * Mat4::from_translation(Vec3::new(ex * px, -0.45 * px, 4.05 * px)),
                Vec3::new(1.8 * px, 1.0 * px, 0.14 * px),
                cam_pos,
                white_uv,
                [0.98, 0.98, 1.0],
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                head_box_mat
                    * Mat4::from_translation(Vec3::new((ex * 0.82) * px, -0.45 * px, 4.10 * px)),
                Vec3::new(0.95 * px, 0.95 * px, 0.12 * px),
                cam_pos,
                white_uv,
                pal.eyes,
                1.0,
            );
        }
        push_shaded_voxel_box(
            entity_out,
            r_arm_box_mat,
            limb_sz,
            cam_pos,
            white_uv,
            pal.arms,
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            l_arm_box_mat,
            limb_sz,
            cam_pos,
            white_uv,
            pal.arms,
            1.0,
        );
    }

    if sim.pose == studio_gameplay::SimPoseKind::Sleeping {
        push_sims_sleeping_eyelids(entity_out, head_box_mat, px, &sim.skin_name, white_uv, cam_pos);
    }

    if prop != SimsHeldProp::None {
        push_sims_held_prop(
            entity_out,
            prop,
            sim,
            bones,
            px,
            time_s,
            for_portrait,
            white_uv,
            cam_pos,
        );
    }
}

/// Emits articulated in-world legs for a Sim with **continuous knee bend** (`pose.r_knee_bend`
/// & `pose.l_knee_bend`):
/// - When either knee bends (`> 0.015 rad`), splits each leg cleanly into upper thigh + hinged
///   lower shin rotating by `+knee_bend` at the knee pivot so `TransitionSeat`, `TransitionBed`,
///   seated poses (`0° <-> 90°`), `Dancing`, and `WorkingOut` animate knees silk-smoothly!
/// - When straight (`<= 0.015 rad`), renders crisp single-piece full 12px legs.
#[allow(clippy::too_many_arguments)]
fn push_sims_legs_geometry(
    entity_out: &mut Vec<Vertex>,
    sim: &studio_gameplay::SimCharacter,
    pose: &ArticulatedHeroPose,
    bones: &ArticulatedHeroBones,
    skin_uv_rect: Option<[f32; 4]>,
    px: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
    let limb_sz = Vec3::new(4.0 * px, 12.0 * px, 4.0 * px);
    let max_knee = pose.r_knee_bend.abs().max(pose.l_knee_bend.abs());

    if max_knee > 0.015 {
        let legs: [(Mat4, f32, f32, SkinPart, SkinPart); 2] = [
            (
                bones.right_leg_mat,
                pose.r_leg_pitch,
                pose.r_knee_bend,
                SkinPart::RightLegUpper,
                SkinPart::RightLegLower,
            ),
            (
                bones.left_leg_mat,
                pose.l_leg_pitch,
                pose.l_knee_bend,
                SkinPart::LeftLegUpper,
                SkinPart::LeftLegLower,
            ),
        ];

        let pal = dungeons_hero_fallback_palette(&sim.skin_name.to_ascii_lowercase());
        for (leg_mat, leg_pitch, knee_bend, upper_part, lower_part) in legs {
            let bend_t = (knee_bend.abs() / 1.48).clamp(0.0, 1.0);
            let thigh_len = sims_lerp(6.0 * px, 6.6 * px, bend_t);
            let knee_drop = sims_lerp(6.0 * px, 5.2 * px, bend_t);
            let shin_top_overlap = sims_lerp(0.0, 0.9 * px, bend_t);
            let natural_shin = 6.0 * px + shin_top_overlap;
            let shin_len = if pose.root_pitch.abs() < 0.08 {
                let hip_y = (12.0 * px + pose.root_y_offset).max(0.28);
                let knee_y = hip_y - knee_drop * leg_pitch.cos();
                let floor_shin = (knee_y + shin_top_overlap - 0.015).clamp(5.5 * px, 10.6 * px);
                sims_lerp(natural_shin, floor_shin, bend_t)
            } else {
                natural_shin
            };
            let shin_center_y = shin_top_overlap - shin_len * 0.5;
            let thigh_sz = Vec3::new(4.0 * px, thigh_len, 4.0 * px);
            let shin_sz = Vec3::new(4.0 * px, shin_len, 4.0 * px);

            let thigh_box_mat =
                leg_mat * Mat4::from_translation(Vec3::new(0.0, -thigh_len * 0.5, 0.0));
            let shin_pivot = leg_mat
                * Mat4::from_translation(Vec3::new(0.0, -knee_drop, 0.0))
                * Mat4::from_rotation_x(knee_bend);
            let shin_box_mat =
                shin_pivot * Mat4::from_translation(Vec3::new(0.0, shin_center_y, 0.0));

            if let Some(skin_rect) = skin_uv_rect {
                push_entity_box_uv(
                    entity_out,
                    thigh_box_mat,
                    thigh_sz,
                    cam_pos,
                    map_mc_skin_face_uvs(upper_part, skin_rect),
                    white_rgba,
                    FULL_BRIGHT_LIGHT,
                );
                push_entity_box_uv(
                    entity_out,
                    shin_box_mat,
                    shin_sz,
                    cam_pos,
                    map_mc_skin_face_uvs(lower_part, skin_rect),
                    white_rgba,
                    FULL_BRIGHT_LIGHT,
                );
            } else {
                push_shaded_voxel_box(
                    entity_out,
                    thigh_box_mat,
                    thigh_sz,
                    cam_pos,
                    white_uv,
                    pal.pants,
                    1.0,
                );
                push_shaded_voxel_box(
                    entity_out,
                    shin_box_mat,
                    shin_sz,
                    cam_pos,
                    white_uv,
                    pal.pants,
                    1.0,
                );
            }
        }
    } else {
        let r_leg_box_mat =
            bones.right_leg_mat * Mat4::from_translation(Vec3::new(0.0, -6.0 * px, 0.0));
        let l_leg_box_mat =
            bones.left_leg_mat * Mat4::from_translation(Vec3::new(0.0, -6.0 * px, 0.0));

        if let Some(skin_rect) = skin_uv_rect {
            push_entity_box_uv(
                entity_out,
                r_leg_box_mat,
                limb_sz,
                cam_pos,
                map_mc_skin_face_uvs(SkinPart::RightLegFull, skin_rect),
                white_rgba,
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                l_leg_box_mat,
                limb_sz,
                cam_pos,
                map_mc_skin_face_uvs(SkinPart::LeftLegFull, skin_rect),
                white_rgba,
                FULL_BRIGHT_LIGHT,
            );
        } else {
            let pal = dungeons_hero_fallback_palette(&sim.skin_name.to_ascii_lowercase());
            push_shaded_voxel_box(
                entity_out,
                r_leg_box_mat,
                limb_sz,
                cam_pos,
                white_uv,
                pal.pants,
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                l_leg_box_mat,
                limb_sz,
                cam_pos,
                white_uv,
                pal.pants,
                1.0,
            );
        }
    }
}

/// Builds a waist-up **3D upper-body Sim portrait mesh** (`torso + head + arms + outer skin
/// hair/jacket/sleeve layers + 3D held props + sleeping closed-eyelid overlays`, NO legs!)
/// centered at origin facing `+Z` for transparent hardware-depth rendering via
/// [`crate::entity_preview_pass::EntityPreviewPass::render_sims_bust`].
pub fn build_sims_bust_preview_mesh(
    sim: &studio_gameplay::SimCharacter,
    skin_uv_rect: Option<[f32; 4]>,
    white_uv: [f32; 4],
    time_s: f32,
) -> crate::entity_preview_pass::EntityPreviewMesh {
    let (pose, prop, _) = compute_sims_pose_and_prop(sim, time_s, true);
    let bones = compute_articulated_hero_bones(Vec3::ZERO, &pose, SIMS_CHAR_PX);

    let mut verts = Vec::with_capacity(14 * 24);
    push_sims_upper_body_geometry(
        &mut verts,
        sim,
        &bones,
        prop,
        skin_uv_rect,
        SIMS_CHAR_PX,
        time_s,
        true,
        white_uv,
        Vec3::ZERO,
    );

    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for v in &verts {
        let p = Vec3::from_array(v.pos);
        if p.is_finite() {
            bmin = bmin.min(p);
            bmax = bmax.max(p);
        }
    }
    if !bmin.is_finite() || !bmax.is_finite() {
        bmin = Vec3::new(-0.5, 0.7, -0.4);
        bmax = Vec3::new(0.5, 1.9, 0.5);
    }

    crate::entity_preview_pass::EntityPreviewMesh {
        verts,
        bounds_min: bmin.to_array(),
        bounds_max: bmax.to_array(),
    }
}

/// Appends all 3D world geometry & additive VFX for **BlockSims — Suburban Life**:
/// - Articulated 3D Minecraft Sims (`Steve` & `Alex`) on visible floors with real 64×64 skins,
///   all **16 `SimPoseKind`s**, **90° bent-knee seating**, **3D held props** (`OpenBook`,
///   `CoffeeMug`, `Spatula`, `MealPlate`, `TvRemote`), plus subtle ground shadow discs.
/// - Floating spinning 3D **Plumbob (`♦` double-pyramid octahedron)** above the selected Sim's head
///   tinted by `sim.emotion.plumbob_rgb01(sim.needs.average())`.
/// - Iconic floating pastel **Privacy Pixel Mosaic** whenever `sim.privacy_mosaic == true`.
/// - Sky-blue hover highlight box around `eng.hovered_object_id` & hover ring around `eng.hovered_sim_idx`.
/// - Pulsing emerald-green walk destination ring (`eng.walk_marker`).
/// - Active furniture glow/steam accents (TV, PC, BBQ Grill, Shower, Stove, Lamps, Espresso) and 3D particles.
#[allow(clippy::too_many_arguments)]
pub fn push_sims_world_vfx(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    debug_lines: &mut Vec<[f32; 8]>,
    eng: &studio_gameplay::SimsEngine,
    mut resolve_skin_uv: impl FnMut(&str) -> Option<[f32; 4]>,
    time_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
) {
    use studio_gameplay::{SimPoseKind, SimsPropKind};

    let max_floor = eng.floor_view.max_visible_floor();

    // ── 1. Articulated 3D Sims + 90° Bent-Knee Seating + Held Props + Plumbob + Mosaic ──
    for (sim_idx, sim) in eng.sims.iter().enumerate() {
        if sim.floor > max_floor {
            continue;
        }
        let is_selected = sim_idx == eng.selected_sim_idx;
        let (pose, prop, plumbob_head_y) = compute_sims_pose_and_prop(sim, time_s, false);
        let bones = compute_articulated_hero_bones(sim.pos, &pose, SIMS_CHAR_PX);
        let skin_rect = resolve_skin_uv(&sim.skin_name);

        push_sims_upper_body_geometry(
            entity_out,
            sim,
            &bones,
            prop,
            skin_rect,
            SIMS_CHAR_PX,
            time_s,
            false,
            white_uv,
            cam_pos,
        );
        push_sims_legs_geometry(
            entity_out,
            sim,
            &pose,
            &bones,
            skin_rect,
            SIMS_CHAR_PX,
            white_uv,
            cam_pos,
        );

        // Subtle white ground disc beneath each non-sleeping Sim
        if sim.pose != SimPoseKind::Sleeping {
            let disc_y = sim.pos.y + 0.028;
            let disc_r = if is_selected { 0.44 } else { 0.36 };
            let disc_col = pack_rgba8(0.92, 0.96, 1.0, if is_selected { 0.22 } else { 0.14 });
            let segs = 12usize;
            for i in 0..segs {
                let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                let c = Vec3::new(sim.pos.x, disc_y, sim.pos.z);
                let p0 = Vec3::new(
                    sim.pos.x + a0.cos() * disc_r,
                    disc_y,
                    sim.pos.z + a0.sin() * disc_r,
                );
                let p1 = Vec3::new(
                    sim.pos.x + a1.cos() * disc_r,
                    disc_y,
                    sim.pos.z + a1.sin() * disc_r,
                );
                push_ground_quad_up(additive_out, c, p0, p1, c, cam_pos, white_uv, disc_col);
            }
        }

        // Iconic Floating Spinning 3D Plumbob (~0.55 blocks above selected Sim's head!)
        if is_selected {
            let bob = (time_s * 3.0).sin() * 0.075;
            let plumbob_center =
                Vec3::new(sim.pos.x, sim.pos.y + plumbob_head_y + 0.55 + bob, sim.pos.z);
            let plumbob_rgb = sim.emotion.plumbob_rgb01(sim.needs.average());
            push_sims_plumbob_octahedron(
                entity_out,
                additive_out,
                debug_lines,
                plumbob_center,
                plumbob_rgb,
                time_s * 1.65,
                white_uv,
                cam_pos,
            );
        }

        // Iconic Sims Privacy Pixel Mosaic on Toilet / Shower
        if sim.privacy_mosaic {
            push_sims_privacy_mosaic(
                entity_out,
                additive_out,
                sim.pos,
                sim.pose.is_seated(),
                time_s,
                white_uv,
                cam_pos,
            );
        }

        // Sky-blue hover ring when cursor hovers over a Sim
        if eng.hovered_sim_idx == Some(sim_idx) {
            let pulse = 0.78 + 0.22 * (time_s * 6.0).sin().abs();
            push_dungeons_ground_ring(
                additive_out,
                debug_lines,
                sim.pos,
                0.62,
                0.0,
                [0.36, 0.78, 1.0],
                0.85 * pulse,
                false,
                white_uv,
                cam_pos,
            );
        }
    }

    // ── 2. Crisp Sky-Blue Hover Highlight Box around `eng.hovered_object_id` ──
    if let Some(hov_id) = eng.hovered_object_id
        && let Some(obj) = eng.objects.iter().find(|o| o.id == hov_id)
        && obj.floor <= max_floor
    {
        let ext = obj.kind.pick_half_extents();
        let pulse = 0.80 + 0.20 * (time_s * 5.5).sin().abs();
        let box_world = Mat4::from_translation(obj.pos + Vec3::Y * ext.y)
            * Mat4::from_rotation_y(-obj.yaw_deg.to_radians());
        push_oriented_wire_box(
            debug_lines,
            box_world,
            ext * 2.04,
            cam_pos,
            pack_argb8(0.36, 0.80, 1.0, 0.92 * pulse),
            2.4,
        );
        // Subtle sky-blue footprint glow underneath hovered furniture
        let pad = ext.x.max(ext.z) + 0.14;
        push_dungeons_ground_ring(
            additive_out,
            debug_lines,
            obj.pos,
            pad,
            0.0,
            [0.36, 0.80, 1.0],
            0.48 * pulse,
            false,
            white_uv,
            cam_pos,
        );
    }

    // ── 3. Pulsing Emerald-Green Walk Destination Ring (`eng.walk_marker`) ──
    if let Some((wpos, age)) = eng.walk_marker {
        let fade = (1.0 - (age / 1.4).clamp(0.0, 1.0)).max(0.0);
        if fade > 0.02 {
            let pulse_r = 0.42 + (age * 2.2).sin().abs() * 0.16;
            push_dungeons_ground_ring(
                additive_out,
                debug_lines,
                wpos,
                pulse_r,
                (age / 1.4).clamp(0.0, 1.0),
                [0.18, 0.94, 0.42],
                0.86 * fade,
                true,
                white_uv,
                cam_pos,
            );
        }
    }

    // ── 4. Active Furniture Glow / Steam Accents (`obj.active_visual == true`) ──
    for obj in &eng.objects {
        if !obj.active_visual || obj.floor > max_floor {
            continue;
        }
        let yr = obj.yaw_deg.to_radians();
        let fwd = Vec3::new(-yr.sin(), 0.0, yr.cos());
        let flicker = 0.78 + 0.22 * (time_s * 9.0 + obj.id as f32).sin().abs();
        match obj.kind {
            SimsPropKind::TvStand => {
                let scr = obj.pos + Vec3::Y * 1.05 + fwd * 0.26;
                push_additive_billboard(
                    additive_out,
                    scr,
                    0.72,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.32, 0.74, 1.0, 0.34 * flicker),
                );
            }
            SimsPropKind::PcDesk => {
                let scr = obj.pos + Vec3::Y * 1.12 + fwd * 0.14;
                push_additive_billboard(
                    additive_out,
                    scr,
                    0.46,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.38, 0.84, 1.0, 0.34 * flicker),
                );
            }
            SimsPropKind::BbqGrill | SimsPropKind::StoveOven => {
                let coals = obj.pos + Vec3::Y * 0.98;
                push_additive_billboard(
                    additive_out,
                    coals,
                    0.42,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.56, 0.16, 0.42 * flicker),
                );
            }
            SimsPropKind::FloorLamp => {
                let shade = obj.pos + Vec3::Y * 1.58;
                push_additive_billboard(
                    additive_out,
                    shade,
                    0.56,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.86, 0.54, 0.28 * flicker),
                );
            }
            SimsPropKind::NightstandLamp => {
                let shade = obj.pos + Vec3::Y * 0.96;
                push_additive_billboard(
                    additive_out,
                    shade,
                    0.42,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.82, 0.48, 0.26 * flicker),
                );
            }
            SimsPropKind::GardenLampPost => {
                let lantern = obj.pos + Vec3::Y * 2.10;
                push_additive_billboard(
                    additive_out,
                    lantern,
                    0.64,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.86, 0.50, 0.34 * flicker),
                );
            }
            SimsPropKind::SuburbanCar => {
                let right = Vec3::new(yr.cos(), 0.0, yr.sin());
                for side in [-0.62_f32, 0.62] {
                    let lamp = obj.pos + fwd * 1.98 + right * side + Vec3::Y * 0.54;
                    push_additive_billboard(
                        additive_out,
                        lamp,
                        0.44,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(1.0, 0.96, 0.80, 0.38 * flicker),
                    );
                }
            }
            SimsPropKind::KitchenCounterSink => {
                let lift = (time_s * 0.8 % 1.0) * 0.45;
                let puff = obj.pos + Vec3::Y * (1.06 + lift);
                push_additive_billboard(
                    additive_out,
                    puff,
                    0.18,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.96, 0.94, 0.90, 0.24 * (1.0 - lift / 0.45)),
                );
            }
            SimsPropKind::BrickFireplace => {
                let fire = obj.pos + fwd * 0.24 + Vec3::Y * 0.56;
                push_additive_billboard(
                    additive_out,
                    fire,
                    0.78,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.54, 0.14, 0.44 * flicker),
                );
                let spark_lift = ((time_s * 1.4 + obj.id as f32 * 0.37) % 1.0) * 0.46;
                let spark = obj.pos
                    + fwd * 0.26
                    + Vec3::new(
                        (time_s * 3.8 + obj.id as f32).sin() * 0.16,
                        0.48 + spark_lift,
                        (time_s * 3.1 + obj.id as f32).cos() * 0.12,
                    );
                push_additive_billboard(
                    additive_out,
                    spark,
                    0.18,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(1.0, 0.84, 0.30, 0.46 * (1.0 - spark_lift / 0.46)),
                );
            }
            SimsPropKind::FishAquarium => {
                let tank = obj.pos + fwd * 0.18 + Vec3::Y * 1.12;
                push_additive_billboard(
                    additive_out,
                    tank,
                    0.64,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.22, 0.86, 1.0, 0.28 * flicker),
                );
            }
            SimsPropKind::HiFiStereo => {
                let eq = obj.pos + fwd * 0.26 + Vec3::Y * 0.84;
                push_additive_billboard(
                    additive_out,
                    eq,
                    0.36,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.24, 0.94, 0.68, 0.32 * flicker),
                );
            }
            SimsPropKind::TreadmillGym => {
                let console = obj.pos + fwd * 0.36 + Vec3::Y * 1.18;
                push_additive_billboard(
                    additive_out,
                    console,
                    0.32,
                    cam_pos,
                    cam_right,
                    cam_up,
                    white_uv,
                    pack_rgba8(0.28, 0.95, 0.56, 0.32 * flicker),
                );
            }
            SimsPropKind::ShowerTub => {
                for k in 0..3 {
                    let lift = ((time_s * 0.9 + k as f32 * 0.33) % 1.0) * 1.1;
                    let puff = obj.pos
                        + Vec3::new(
                            ((time_s * 1.7 + k as f32 * 2.1).sin()) * 0.25,
                            0.9 + lift,
                            ((time_s * 1.5 + k as f32 * 1.9).cos()) * 0.25,
                        );
                    push_additive_billboard(
                        additive_out,
                        puff,
                        0.32,
                        cam_pos,
                        cam_right,
                        cam_up,
                        white_uv,
                        pack_rgba8(0.92, 0.97, 1.0, 0.28 * (1.0 - lift / 1.1)),
                    );
                }
            }
            _ => {}
        }
    }

    // ── 5. 3D World Particles (steam puffs, water drops, cooking sizzle, ambient sparkles) ──
    for part in &eng.particles {
        if part.text.is_some() || part.duration <= 1e-4 {
            continue;
        }
        let p = (part.age / part.duration).clamp(0.0, 1.0);
        let fade = (1.0 - p).powf(0.7);
        let a = (f32::from(part.color[3]) / 255.0) * fade;
        if a <= 0.02 {
            continue;
        }
        let r = f32::from(part.color[0]) / 255.0;
        let g = f32::from(part.color[1]) / 255.0;
        let b = f32::from(part.color[2]) / 255.0;
        let sz = (part.size * (0.75 + 0.45 * p)).max(0.05);
        push_additive_billboard(
            additive_out,
            part.pos,
            sz,
            cam_pos,
            cam_right,
            cam_up,
            white_uv,
            pack_rgba8(r, g, b, a),
        );
    }
}

/// Sub-rect mapping helper into a dynamic GPU atlas UV `[su0, sv0, su1, sv1]`.
#[inline]
fn wheelie_sub_uv(atlas_uv: [f32; 4], u0: f32, v0: f32, u1: f32, v1: f32) -> [f32; 4] {
    let [su0, sv0, su1, sv1] = atlas_uv;
    let du = su1 - su0;
    let dv = sv1 - sv0;
    let eps_u = 0.00025_f32.min(du.abs() * 0.15);
    let eps_v = 0.00025_f32.min(dv.abs() * 0.15);
    [
        (su0 + u0 * du).clamp(su0.min(su1) + eps_u, su0.max(su1) - eps_u),
        (sv0 + v0 * dv).clamp(sv0.min(sv1) + eps_v, sv0.max(sv1) - eps_v),
        (su0 + u1 * du).clamp(su0.min(su1) + eps_u, su0.max(su1) - eps_u),
        (sv0 + v1 * dv).clamp(sv0.min(sv1) + eps_v, sv0.max(sv1) - eps_v),
    ]
}

/// Renders an articulated 3D Minecraft character (`Steve` / `Alex`) standing and balancing on top
/// of the rolling Wheelie wheel, with full 64×64 Minecraft skin + outer layers, rapid backward
/// pedaling legs with continuous knee bend, tightrope counter-balancing arms, jump tuck, and
/// celebratory victory wave!
#[allow(clippy::too_many_arguments)]
fn push_wheelie_articulated_rider(
    entity_out: &mut Vec<Vertex>,
    engine: &studio_gameplay::WheelieEngine,
    frame_mat: Mat4,
    squash_y: f32,
    skin_uv_rect: Option<[f32; 4]>,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) {
    let px = 1.0_f32 / 16.0;
    let is_victory = engine.phase == studio_gameplay::WheeliePhase::Victory;
    let speed_norm = (engine.speed.abs() / 11.8).clamp(0.0, 1.0);
    let step = engine.rider_step_phase;

    // Crouch absorption on landing + joyful bounce on victory
    let victory_bounce = if is_victory {
        (engine.victory_timer * 4.2).sin().abs() * 0.055
    } else {
        0.0
    };
    let crouch = engine.landing_squash * 0.16;
    let feet_y = studio_gameplay::WHEELIE_WHEEL_RADIUS * 2.0 * squash_y - 0.03 - crouch + victory_bounce;

    // Rider faces forward (-Z in wheel frame = PI around Y from Minecraft local +Z face!)
    let rider_root = frame_mat
        * Mat4::from_translation(Vec3::new(0.0, feet_y, 0.0))
        * Mat4::from_rotation_y(std::f32::consts::PI);

    let pelvis_y = 12.0 * px;

    // Legs: pedaling backward against the rolling wheel crown, tucking when airborne, standing proud on Victory!
    let (r_leg_pitch, l_leg_pitch, r_knee_bend, l_knee_bend) = if is_victory {
        (0.06, -0.06, 0.08, 0.08)
    } else if !engine.grounded {
        // Dynamic airborne jump tuck!
        let air_t = (engine.vel.y / 8.5).clamp(-1.0, 1.0);
        (
            -0.55 - air_t * 0.25,
            -0.32 - air_t * 0.20,
            0.78 + air_t.max(0.0) * 0.28,
            0.56 + air_t.max(0.0) * 0.24,
        )
    } else {
        let amp = 0.16 + speed_norm * 0.72;
        let rl = step.sin() * amp - crouch * 1.4;
        let ll = (-step.sin()) * amp - crouch * 1.4;
        let rk = (step.cos().max(0.0) * (0.28 + speed_norm * 0.58) + crouch * 2.4).clamp(0.0, 1.25);
        let lk = ((-step.cos()).max(0.0) * (0.28 + speed_norm * 0.58) + crouch * 2.4).clamp(0.0, 1.25);
        (rl, ll, rk, lk)
    };

    // Torso & head counter-balance into turns and look happily at camera during Victory!
    let torso_pitch = if is_victory {
        -0.06
    } else if !engine.grounded {
        0.16
    } else {
        0.08 + speed_norm * 0.12 + crouch * 0.45
    };
    let torso_roll = if is_victory {
        (engine.victory_timer * 2.1).sin() * 0.06
    } else {
        // Counter-lean torso slightly opposite tilt like a real tightrope walker!
        (-engine.tilt_rad * 0.42).clamp(-0.35, 0.35)
    };
    let head_yaw = if is_victory {
        // Turn gently right toward the 3/4 victory camera!
        -0.38 + (engine.victory_timer * 1.3).sin() * 0.08
    } else {
        (-engine.heading_vel * 0.14).clamp(-0.32, 0.32)
    };
    let head_pitch = if is_victory {
        -0.08 + (engine.victory_timer * 4.2).sin() * 0.05
    } else {
        -0.05
    };

    // Tightrope counter-balancing arms (spread out wide & windmilling reactively, lifting on jumps,
    // waving high on Victory!)
    let (r_arm_pitch, r_arm_roll, l_arm_pitch, l_arm_roll) = if is_victory {
        let wave = (engine.victory_timer * 7.2).sin() * 0.34;
        (-2.65, -0.35 + wave, -0.18, 0.38)
    } else if !engine.grounded {
        // Both arms flung high & wide during sky jumps!
        (-1.65, -0.92, -1.65, 0.92)
    } else {
        let windmill = (engine.sim_time_s * 6.5).sin() * (0.14 + engine.wobble_intensity * 0.45);
        let tilt_comp = (engine.tilt_rad * 1.15 + engine.tilt_vel * 0.18).clamp(-0.75, 0.75);
        // Note: in local +Z-facing rig, Right arm is at -X (negative Z roll lifts arm outward),
        // Left arm is at +X (positive Z roll lifts arm outward).
        (
            -0.32 + windmill * 0.45,
            (-1.12 - tilt_comp * 0.55 - windmill * 0.35).clamp(-2.15, -0.35),
            -0.32 - windmill * 0.45,
            (1.12 - tilt_comp * 0.55 + windmill * 0.35).clamp(0.35, 2.15),
        )
    };

    let torso_mat = rider_root
        * Mat4::from_translation(Vec3::new(0.0, pelvis_y, 0.0))
        * Mat4::from_rotation_x(torso_pitch)
        * Mat4::from_rotation_z(torso_roll);
    let head_mat = torso_mat
        * Mat4::from_translation(Vec3::new(0.0, 12.0 * px, 0.0))
        * Mat4::from_rotation_y(head_yaw)
        * Mat4::from_rotation_x(head_pitch);
    let r_shoulder_mat = torso_mat
        * Mat4::from_translation(Vec3::new(-6.0 * px, 10.0 * px, 0.0))
        * Mat4::from_rotation_x(r_arm_pitch)
        * Mat4::from_rotation_z(r_arm_roll);
    let l_shoulder_mat = torso_mat
        * Mat4::from_translation(Vec3::new(6.0 * px, 10.0 * px, 0.0))
        * Mat4::from_rotation_x(l_arm_pitch)
        * Mat4::from_rotation_z(l_arm_roll);
    let r_leg_mat = rider_root
        * Mat4::from_translation(Vec3::new(-2.0 * px, pelvis_y, 0.0))
        * Mat4::from_rotation_x(r_leg_pitch);
    let l_leg_mat = rider_root
        * Mat4::from_translation(Vec3::new(2.0 * px, pelvis_y, 0.0))
        * Mat4::from_rotation_x(l_leg_pitch);

    let torso_box = torso_mat * Mat4::from_translation(Vec3::new(0.0, 6.0 * px, 0.0));
    let head_box = head_mat * Mat4::from_translation(Vec3::new(0.0, 4.0 * px, 0.0));
    let r_arm_box = r_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));
    let l_arm_box = l_shoulder_mat * Mat4::from_translation(Vec3::new(0.0, -4.0 * px, 0.0));

    let torso_sz = Vec3::new(8.0 * px, 12.0 * px, 4.0 * px);
    let head_sz = Vec3::new(8.0 * px, 8.0 * px, 8.0 * px);
    let limb_sz = Vec3::new(4.0 * px, 12.0 * px, 4.0 * px);
    let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
    let pal = dungeons_hero_fallback_palette(&engine.config.rider_skin.to_ascii_lowercase());

    if let Some(skin_rect) = skin_uv_rect {
        let r_sleeve_uv = studio_rigging::skin::mc_box_uv(40.0, 32.0, 4.0, 12.0, 4.0);
        let l_sleeve_uv = studio_rigging::skin::mc_box_uv(48.0, 48.0, 4.0, 12.0, 4.0);
        let sleeve_sz = Vec3::new(4.42 * px, 12.42 * px, 4.42 * px);

        push_entity_box_uv(
            entity_out,
            torso_box,
            torso_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Torso, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box,
            head_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::Head, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_arm_box,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::RightArmFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_arm_box,
            limb_sz,
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::LeftArmFull, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        // Outer 64×64 Minecraft skin layers (jacket, hair/hat, sleeves)
        push_entity_box_uv(
            entity_out,
            torso_box,
            Vec3::new(8.42 * px, 12.42 * px, 4.42 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::TorsoOverlay, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            head_box,
            Vec3::new(8.82 * px, 8.82 * px, 8.82 * px),
            cam_pos,
            map_mc_skin_face_uvs(SkinPart::HeadOverlay, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            r_arm_box,
            sleeve_sz,
            cam_pos,
            map_mc_box_face_uvs(r_sleeve_uv, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
        push_entity_box_uv(
            entity_out,
            l_arm_box,
            sleeve_sz,
            cam_pos,
            map_mc_box_face_uvs(l_sleeve_uv, skin_rect),
            white_rgba,
            FULL_BRIGHT_LIGHT,
        );
    } else {
        push_shaded_voxel_box(entity_out, torso_box, torso_sz, cam_pos, white_uv, pal.tunic, 1.0);
        push_shaded_voxel_box(entity_out, head_box, head_sz, cam_pos, white_uv, pal.skin, 1.0);
        push_shaded_voxel_box(
            entity_out,
            head_box * Mat4::from_translation(Vec3::new(0.0, 2.9 * px, 0.0)),
            Vec3::new(8.4 * px, 2.6 * px, 8.4 * px),
            cam_pos,
            white_uv,
            pal.hair,
            1.0,
        );
        push_shaded_voxel_box(entity_out, r_arm_box, limb_sz, cam_pos, white_uv, pal.arms, 1.0);
        push_shaded_voxel_box(entity_out, l_arm_box, limb_sz, cam_pos, white_uv, pal.arms, 1.0);
    }

    // Articulated two-segment hinged legs (thigh + bent shin) pedaling seamlessly atop the wheel!
    let legs: [(Mat4, f32, SkinPart, SkinPart); 2] = [
        (r_leg_mat, r_knee_bend, SkinPart::RightLegUpper, SkinPart::RightLegLower),
        (l_leg_mat, l_knee_bend, SkinPart::LeftLegUpper, SkinPart::LeftLegLower),
    ];
    let thigh_sz = Vec3::new(4.0 * px, 6.4 * px, 4.0 * px);
    let shin_sz = Vec3::new(4.0 * px, 6.4 * px, 4.0 * px);
    for (leg_mat, knee_bend, upper_part, lower_part) in legs {
        let thigh_box = leg_mat * Mat4::from_translation(Vec3::new(0.0, -3.2 * px, 0.0));
        let shin_pivot = leg_mat
            * Mat4::from_translation(Vec3::new(0.0, -5.8 * px, 0.0))
            * Mat4::from_rotation_x(knee_bend);
        let shin_box = shin_pivot * Mat4::from_translation(Vec3::new(0.0, -3.0 * px, 0.0));
        if let Some(skin_rect) = skin_uv_rect {
            push_entity_box_uv(
                entity_out,
                thigh_box,
                thigh_sz,
                cam_pos,
                map_mc_skin_face_uvs(upper_part, skin_rect),
                white_rgba,
                FULL_BRIGHT_LIGHT,
            );
            push_entity_box_uv(
                entity_out,
                shin_box,
                shin_sz,
                cam_pos,
                map_mc_skin_face_uvs(lower_part, skin_rect),
                white_rgba,
                FULL_BRIGHT_LIGHT,
            );
        } else {
            push_shaded_voxel_box(entity_out, thigh_box, thigh_sz, cam_pos, white_uv, pal.pants, 1.0);
            push_shaded_voxel_box(entity_out, shin_box, shin_sz, cam_pos, white_uv, pal.pants, 1.0);
        }
    }
}

/// Emits all live 3D geometry for **MCBOX Wheelie — Sky Balance**:
/// 1. Per-pixel Nano Banana 3 `.bbmodel` `"WHEELIE"` Wheel pivoted around its ground contact patch.
/// 2. Articulated 64×64 skinned Minecraft rider (`Steve` / `Alex`) pedaling & tightrope-balancing atop the wheel.
/// 3. Smooth 90° curved metallic diamond-plate & oak bridges with raised side curbs & trusses.
/// 4. Giant counter-rotating metallic steel & oak circular turntable discs with bolted 3D hubs.
/// 5. 3 giant swinging oak barrel-log pendulums (`.bbmodel`) hanging from alternating 3D iron chains.
/// 6. Sagging catenary dock ropes, fluttering Finish Archway pennant bunting, contact shadow & particles!
#[allow(clippy::too_many_arguments)]
pub fn push_wheelie_world_vfx<F>(
    entity_out: &mut Vec<Vertex>,
    additive_out: &mut Vec<Vertex>,
    engine: &studio_gameplay::WheelieEngine,
    wheel_model: &studio_rigging::CustomModel,
    wheel_atlas_uv: Option<[f32; 4]>,
    log_model: &studio_rigging::CustomModel,
    log_atlas_uv: Option<[f32; 4]>,
    surfaces_atlas_uv: Option<[f32; 4]>,
    mut skin_uv_lookup: F,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) where
    F: FnMut(&str) -> Option<[f32; 4]>,
{
    let empty_pose = std::collections::BTreeMap::new();
    let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
    let course = &engine.course;

    // ── 1. HERO WHEEL + ARTICULATED MINECRAFT RIDER ──
    let squash_y = (1.0 - 0.11 * engine.landing_squash).clamp(0.84, 1.0);
    let squash_xz = 1.0 + 0.055 * engine.landing_squash;
    let frame_mat = Mat4::from_translation(engine.pos)
        * Mat4::from_rotation_y(-engine.heading_rad)
        * Mat4::from_rotation_z(-engine.tilt_rad);
    let wheel_mat = frame_mat
        * Mat4::from_translation(Vec3::new(
            0.0,
            studio_gameplay::WHEELIE_WHEEL_RADIUS * squash_y,
            0.0,
        ))
        * Mat4::from_scale(Vec3::new(squash_xz, squash_y, squash_xz))
        * Mat4::from_rotation_x(-engine.wheel_spin_rad);

    let mut wheel_cubes = wheel_model.evaluate(Vec3::ZERO, Vec3::ZERO, &empty_pose);
    for c in &mut wheel_cubes {
        c.world_matrix = wheel_mat * c.world_matrix;
    }
    push_bbmodel_textured_cubes(
        entity_out,
        additive_out,
        &wheel_cubes,
        wheel_atlas_uv,
        white_uv,
        cam_pos,
        Some(FULL_BRIGHT_LIGHT),
        1.0,
    );

    let rider_skin_uv = skin_uv_lookup(&engine.config.rider_skin);
    push_wheelie_articulated_rider(
        entity_out,
        engine,
        frame_mat,
        squash_y,
        rider_skin_uv,
        white_uv,
        cam_pos,
    );

    // Subtle luminous airborne landing-guide ring ONLY while jumping over a deck
    // (avoids opaque contact box while grounded; Complementary/Horizon sunlight shadows ground the wheel naturally!)
    if !engine.grounded
        && let Some(surf) = course.sample_surface(engine.pos.x, engine.pos.z)
    {
        let h_above = (engine.pos.y - surf.surface_y).max(0.0);
        if (0.25..4.8).contains(&h_above) {
            let t = 1.0 - (h_above / 4.8);
            let c = Vec3::new(engine.pos.x, surf.surface_y + 0.03, engine.pos.z);
            let ring_r = 0.28 + 0.24 * t;
            let ring_col = pack_rgba8(0.95, 0.88, 0.56, 0.45 * t);
            push_additive_quad(
                additive_out,
                c + Vec3::new(-ring_r, 0.0, ring_r),
                c + Vec3::new(ring_r, 0.0, ring_r),
                c + Vec3::new(ring_r, 0.0, -ring_r),
                c + Vec3::new(-ring_r, 0.0, -ring_r),
                cam_pos,
                white_uv,
                ring_col,
            );
        }
    }

    // ── 2. SMOOTH 90° CURVED SKY BRIDGES (Metallic Diamond-Plate & Sunlit Oak Planks) ──
    for curve in &course.curves {
        let n_seg = 16usize;
        let d_ang = (curve.end_angle - curve.start_angle) / n_seg as f32;
        let deck_w = curve.half_width * 2.0;
        let chord_len = (curve.radius + curve.half_width) * d_ang.abs() * 1.14;
        let is_metal = curve.material == studio_gameplay::WheelieSurfaceKind::Metal;
        let deck_uv = surfaces_atlas_uv.map(|a| {
            if is_metal {
                wheelie_sub_uv(a, 0.0, 0.0, 0.5, 0.5)
            } else {
                wheelie_sub_uv(a, 0.5, 0.0, 1.0, 0.5)
            }
        });
        let deck_col = if is_metal {
            [0.84, 0.87, 0.91]
        } else {
            [0.76, 0.56, 0.34]
        };
        let curb_col = if is_metal {
            [0.44, 0.49, 0.56]
        } else {
            [0.42, 0.28, 0.16]
        };

        for s in 0..n_seg {
            let ang = curve.start_angle + (s as f32 + 0.5) * d_ang;
            let cx = curve.center_xz[0] + curve.radius * ang.cos();
            let cz = curve.center_xz[1] + curve.radius * ang.sin();
            // Tangent direction along curve: (-sin(ang), 0, cos(ang)) -> yaw around Y aligns +X radially, +Z tangentially
            let seg_yaw = -ang;
            // Subtle 0.003 alternating vertical offset completely prevents Z-fighting on overlapping wedge corners!
            let z_bias = if s % 2 == 0 { 0.0 } else { -0.003 };
            let deck_mat = Mat4::from_translation(Vec3::new(cx, curve.surface_y - 0.18 + z_bias, cz))
                * Mat4::from_rotation_y(seg_yaw);
            if let Some(uv) = deck_uv {
                push_entity_box_uv(
                    entity_out,
                    deck_mat,
                    Vec3::new(deck_w, 0.36, chord_len),
                    cam_pos,
                    [uv; 6],
                    white_rgba,
                    FULL_BRIGHT_LIGHT,
                );
            } else {
                push_shaded_voxel_box(
                    entity_out,
                    deck_mat,
                    Vec3::new(deck_w, 0.36, chord_len),
                    cam_pos,
                    white_uv,
                    deck_col,
                    1.0,
                );
            }
            // Inner & outer raised curb trims framing the curve crisply
            for &side in &[-1.0_f32, 1.0] {
                let r_curb = curve.radius + side * (curve.half_width + 0.08);
                let kx = curve.center_xz[0] + r_curb * ang.cos();
                let kz = curve.center_xz[1] + r_curb * ang.sin();
                let curb_mat = Mat4::from_translation(Vec3::new(
                    kx,
                    curve.surface_y - 0.10 + z_bias * 1.2,
                    kz,
                )) * Mat4::from_rotation_y(seg_yaw);
                let curb_len = r_curb * d_ang.abs() * 1.15;
                push_shaded_voxel_box(
                    entity_out,
                    curb_mat,
                    Vec3::new(0.22, 0.44, curb_len),
                    cam_pos,
                    white_uv,
                    curb_col,
                    1.0,
                );
            }
        }
    }

    // ── 3. GIANT COUNTER-ROTATING CIRCULAR TURNTABLE DISCS ──
    for disc in &course.discs {
        let spin_ang = disc.initial_angle + disc.angular_speed * engine.sim_time_s;
        let is_metal = disc.material == studio_gameplay::WheelieSurfaceKind::Metal;
        let disc_mat_base = Mat4::from_translation(Vec3::new(
            disc.center_xz[0],
            disc.surface_y - 0.22,
            disc.center_xz[1],
        )) * Mat4::from_rotation_y(-spin_ang);

        // 21 non-overlapping chord strips forming a circular 3D turntable snugly tucked right
        // inside the outer riveted bezel ring (zero stairstep edge gaps, zero Z-fighting!).
        let n_strips = 21usize;
        let fill_r = disc.radius + 0.05;
        let step_x = (fill_r * 2.0) / n_strips as f32;
        let quad_u0 = if is_metal { 0.0 } else { 0.5 };
        let quad_v0 = 0.5;
        let fallback_col = if is_metal {
            [0.78, 0.82, 0.88]
        } else {
            [0.74, 0.55, 0.34]
        };

        for i in 0..n_strips {
            let x0 = -fill_r + i as f32 * step_x;
            let x1 = x0 + step_x;
            let x_mid = 0.5 * (x0 + x1);
            let x_eff = x_mid.abs().min(fill_r - 0.02);
            let z_half = (fill_r * fill_r - x_eff * x_eff).max(0.06).sqrt();
            let strip_mat = disc_mat_base * Mat4::from_translation(Vec3::new(x_mid, 0.0, 0.0));
            let strip_sz = Vec3::new(step_x + 0.004, 0.44, z_half * 2.0);
            if let Some(atlas) = surfaces_atlas_uv {
                let u0 = quad_u0 + ((x0.clamp(-disc.radius, disc.radius) + disc.radius) / (2.0 * disc.radius)) * 0.5;
                let u1 = quad_u0 + ((x1.clamp(-disc.radius, disc.radius) + disc.radius) / (2.0 * disc.radius)) * 0.5;
                let z_clamped = z_half.min(disc.radius);
                let v0 = quad_v0 + ((disc.radius - z_clamped) / (2.0 * disc.radius)) * 0.5;
                let v1 = quad_v0 + ((disc.radius + z_clamped) / (2.0 * disc.radius)) * 0.5;
                let top_uv = wheelie_sub_uv(atlas, u0, v0, u1, v1);
                let rim_uv = wheelie_sub_uv(atlas, quad_u0 + 0.02, 0.52, quad_u0 + 0.12, 0.62);
                let face_uvs = [rim_uv, rim_uv, rim_uv, rim_uv, top_uv, rim_uv];
                push_entity_box_uv(
                    entity_out,
                    strip_mat,
                    strip_sz,
                    cam_pos,
                    face_uvs,
                    white_rgba,
                    FULL_BRIGHT_LIGHT,
                );
            } else {
                push_shaded_voxel_box(
                    entity_out,
                    strip_mat,
                    strip_sz,
                    cam_pos,
                    white_uv,
                    fallback_col,
                    1.0,
                );
            }
        }

        // Outer riveted steel bezel rim segments & raised 3D central axle hub dome
        let bezel_col = if is_metal {
            [0.36, 0.42, 0.49]
        } else {
            [0.32, 0.30, 0.32]
        };
        let n_rim = 24usize;
        let rim_chord = 2.0 * (disc.radius + 0.08) * (std::f32::consts::PI / n_rim as f32) * 1.12;
        for k in 0..n_rim {
            let a = k as f32 * (std::f32::consts::TAU / n_rim as f32);
            let rm = disc_mat_base
                * Mat4::from_rotation_y(a)
                * Mat4::from_translation(Vec3::new(0.0, 0.015, disc.radius + 0.06));
            push_shaded_voxel_box(
                entity_out,
                rm,
                Vec3::new(rim_chord, 0.48, 0.24),
                cam_pos,
                white_uv,
                bezel_col,
                1.0,
            );
        }
        // Raised central bolt hub so rotation speed is immediately clear from any angle!
        let hub_mat = disc_mat_base * Mat4::from_translation(Vec3::new(0.0, 0.25, 0.0));
        push_shaded_voxel_box(
            entity_out,
            hub_mat,
            Vec3::new(0.92, 0.14, 0.92),
            cam_pos,
            white_uv,
            [0.82, 0.85, 0.89],
            1.0,
        );
        push_shaded_voxel_box(
            entity_out,
            hub_mat * Mat4::from_translation(Vec3::new(0.0, 0.09, 0.0)),
            Vec3::new(0.42, 0.08, 0.42),
            cam_pos,
            white_uv,
            [0.48, 0.52, 0.58],
            1.0,
        );
    }

    // ── 4. THREE GIANT SWINGING OAK BARREL-LOG PENDULUMS + DUAL 3D IRON CHAINS ──
    for pend in &course.pendulums {
        let (swing_ang, log_center, _) = pend.evaluate(engine.sim_time_s);
        let log_mat =
            Mat4::from_translation(log_center) * Mat4::from_rotation_z(swing_ang);
        let mut log_cubes = log_model.evaluate(Vec3::ZERO, Vec3::ZERO, &empty_pose);
        for c in &mut log_cubes {
            c.world_matrix = log_mat * c.world_matrix;
        }
        push_bbmodel_textured_cubes(
            entity_out,
            additive_out,
            &log_cubes,
            log_atlas_uv,
            white_uv,
            cam_pos,
            Some(FULL_BRIGHT_LIGHT),
            1.0,
        );

        // Two interlocking 3D wrought-iron chains hanging from overhead crossbeam to front/back shackles
        let chain_col = [0.46, 0.50, 0.56];
        let chain_hi = [0.68, 0.72, 0.78];
        for &z_off in &[-0.59_f32, 0.59] {
            let top_anchor = pend.pivot + Vec3::new(0.0, -0.15, z_off);
            let bot_anchor = log_mat.transform_point3(Vec3::new(0.0, 0.58, z_off));
            let span = bot_anchor - top_anchor;
            let len = span.length().max(0.1);
            let dir = span / len;
            let link_rot = Quat::from_rotation_arc(Vec3::NEG_Y, dir);
            let n_links = 14usize;
            let link_h = (len / n_links as f32) * 1.18;
            for l in 0..n_links {
                let frac = (l as f32 + 0.5) / n_links as f32;
                let lp = top_anchor.lerp(bot_anchor, frac);
                let twist = if l % 2 == 0 {
                    0.0
                } else {
                    std::f32::consts::FRAC_PI_2
                };
                let l_mat = Mat4::from_translation(lp)
                    * Mat4::from_quat(link_rot)
                    * Mat4::from_rotation_y(twist);
                push_shaded_voxel_box(
                    entity_out,
                    l_mat,
                    Vec3::new(0.18, link_h, 0.08),
                    cam_pos,
                    white_uv,
                    if l % 2 == 0 { chain_col } else { chain_hi },
                    1.0,
                );
            }
        }
    }

    // ── 5. SAGGING CATENARY DOCK ROPES ──
    let rope_col = [0.76, 0.62, 0.42];
    for rope in &course.ropes {
        let n_seg = 7usize;
        for i in 0..n_seg {
            let t0 = i as f32 / n_seg as f32;
            let t1 = (i + 1) as f32 / n_seg as f32;
            let sag0 = 4.0 * rope.sag * t0 * (1.0 - t0);
            let sag1 = 4.0 * rope.sag * t1 * (1.0 - t1);
            let p0 = rope.start.lerp(rope.end, t0) - Vec3::Y * sag0;
            let p1 = rope.start.lerp(rope.end, t1) - Vec3::Y * sag1;
            let mid = 0.5 * (p0 + p1);
            let delta = p1 - p0;
            let seg_len = delta.length().max(0.02);
            let rot = Quat::from_rotation_arc(Vec3::Z, delta / seg_len);
            push_shaded_voxel_box(
                entity_out,
                Mat4::from_translation(mid) * Mat4::from_quat(rot),
                Vec3::new(0.065, 0.065, seg_len + 0.03),
                cam_pos,
                white_uv,
                rope_col,
                1.0,
            );
        }
    }

    // ── 6. FESTIVE FINISH ARCHWAY FLUTTERING PENNANT BUNTING ──
    let left_top = course.finish_posts[0];
    let right_top = course.finish_posts[1];
    for &(y_drop, sag, n_flags) in &[(0.0_f32, 0.34_f32, 9usize), (-0.72_f32, 0.42_f32, 9usize)] {
        let a = left_top + Vec3::Y * y_drop;
        let b = right_top + Vec3::Y * y_drop;
        // Rope line across finish archway
        let n_cord = 10usize;
        for i in 0..n_cord {
            let t0 = i as f32 / n_cord as f32;
            let t1 = (i + 1) as f32 / n_cord as f32;
            let p0 = a.lerp(b, t0) - Vec3::Y * (4.0 * sag * t0 * (1.0 - t0));
            let p1 = a.lerp(b, t1) - Vec3::Y * (4.0 * sag * t1 * (1.0 - t1));
            let mid = 0.5 * (p0 + p1);
            let delta = p1 - p0;
            let len = delta.length().max(0.02);
            let rot = Quat::from_rotation_arc(Vec3::X, delta / len);
            push_shaded_voxel_box(
                entity_out,
                Mat4::from_translation(mid) * Mat4::from_quat(rot),
                Vec3::new(len + 0.02, 0.04, 0.04),
                cam_pos,
                white_uv,
                [0.62, 0.48, 0.32],
                1.0,
            );
        }
        // Tapered stepped voxel pennant triangles fluttering gently in the cloud breeze!
        for f in 0..n_flags {
            let t = (f as f32 + 0.5) / n_flags as f32;
            let top_p = a.lerp(b, t) - Vec3::Y * (4.0 * sag * t * (1.0 - t));
            let flutter = (engine.sim_time_s * 3.8 + f as f32 * 0.9 + y_drop).sin() * 0.22;
            let flag_col = if f % 3 == 1 {
                [0.98, 0.88, 0.62]
            } else {
                [0.96, 0.95, 0.91]
            };
            let pivot = Mat4::from_translation(top_p) * Mat4::from_rotation_x(flutter);
            // 3-tier inverted triangular pennant shape (wide top -> mid -> pointed tip!)
            push_shaded_voxel_box(
                entity_out,
                pivot * Mat4::from_translation(Vec3::new(0.0, -0.09, 0.0)),
                Vec3::new(0.36, 0.14, 0.025),
                cam_pos,
                white_uv,
                flag_col,
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                pivot * Mat4::from_translation(Vec3::new(0.0, -0.22, 0.0)),
                Vec3::new(0.24, 0.13, 0.025),
                cam_pos,
                white_uv,
                flag_col,
                1.0,
            );
            push_shaded_voxel_box(
                entity_out,
                pivot * Mat4::from_translation(Vec3::new(0.0, -0.34, 0.0)),
                Vec3::new(0.11, 0.12, 0.025),
                cam_pos,
                white_uv,
                flag_col,
                1.0,
            );
        }
    }

    // ── 7. 3D VOXEL DUST, SPLINTER & VICTORY CONFETTI PARTICLES ──
    for part in &engine.particles {
        let life_t = 1.0 - (part.age / part.lifetime).clamp(0.0, 1.0);
        let sz = part.size * (0.45 + 0.55 * life_t);
        let p_mat = Mat4::from_translation(part.pos)
            * Mat4::from_rotation_y(part.age * 4.5)
            * Mat4::from_rotation_x(part.age * 3.2);
        push_shaded_voxel_box(
            entity_out,
            p_mat,
            Vec3::splat(sz),
            cam_pos,
            white_uv,
            part.color,
            1.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_actor_parts() -> Vec<EvaluatedMeshPart> {
        vec![
            EvaluatedMeshPart {
                bone: BoneId::Body,
                skin_part: SkinPart::Torso,
                world_matrix: Mat4::from_translation(Vec3::new(0.5, 65.1, 0.2)),
                size: Vec3::new(0.5, 0.75, 0.25),
                fallback_color: [0.16, 0.62, 0.68],
                is_overlay: false,
            },
            EvaluatedMeshPart {
                bone: BoneId::Head,
                skin_part: SkinPart::Head,
                world_matrix: Mat4::from_translation(Vec3::new(0.5, 65.7, 0.2)),
                size: Vec3::splat(0.5),
                fallback_color: [0.82, 0.63, 0.48],
                is_overlay: false,
            },
            EvaluatedMeshPart {
                bone: BoneId::Head,
                skin_part: SkinPart::HeadOverlay,
                world_matrix: Mat4::from_translation(Vec3::new(0.5, 65.7, 0.2)),
                size: Vec3::splat(0.5625),
                fallback_color: [0.26, 0.16, 0.10],
                is_overlay: true,
            },
        ]
    }

    #[test]
    fn textured_timeline_actor_maps_skin_uvs_and_falls_back_when_none() {
        let parts = sample_actor_parts();
        let skin_rect = [0.25, 0.50, 0.50, 0.75];
        let white_uv = [0.0, 0.0, 0.01, 0.01];
        let fx = ActorVisualFx {
            tint_rgb: [0.9, 0.95, 1.0],
            opacity: 0.9,
            scale: 1.2,
            glitch_jitter: 0.2,
            emissive_boost: 0.8,
        };

        let mut out_tex = Vec::new();
        let mut add_tex = Vec::new();
        push_textured_timeline_actor(
            &mut out_tex,
            &mut add_tex,
            &parts,
            Some(skin_rect),
            white_uv,
            Some(BoneId::Head),
            Vec3::new(0.5, 65.5, -2.5),
            Some(&fx),
            1.25,
        );
        // 3 boxes * 24 vertices each (includes HeadOverlay when textured)
        assert_eq!(out_tex.len(), 3 * 24);
        // Emissive shell on 2 non-overlay parts + selected-bone glow on 1 non-overlay Head part
        assert_eq!(add_tex.len(), 3 * 24);
        // All textured UVs lie strictly inside skin_rect
        for v in &out_tex {
            assert!(v.uv[0] >= skin_rect[0] - 1e-5 && v.uv[0] <= skin_rect[2] + 1e-5);
            assert!(v.uv[1] >= skin_rect[1] - 1e-5 && v.uv[1] <= skin_rect[3] + 1e-5);
        }

        // None delegates identically to push_stylized_timeline_actor
        let mut out_fallback = Vec::new();
        let mut add_fallback = Vec::new();
        let mut out_stylized = Vec::new();
        let mut add_stylized = Vec::new();
        push_textured_timeline_actor(
            &mut out_fallback,
            &mut add_fallback,
            &parts,
            None,
            white_uv,
            Some(BoneId::Head),
            Vec3::new(0.5, 65.5, -2.5),
            Some(&fx),
            1.25,
        );
        push_stylized_timeline_actor(
            &mut out_stylized,
            &mut add_stylized,
            &parts,
            white_uv,
            Some(BoneId::Head),
            Vec3::new(0.5, 65.5, -2.5),
            Some(&fx),
            1.25,
        );
        assert_eq!(out_fallback.len(), out_stylized.len());
        assert_eq!(add_fallback.len(), add_stylized.len());
    }

    #[test]
    fn cave_fall_set_and_vfx_emits_sign_cracks_debris_and_spotlight_across_phases() {
        let origin = Vec3::new(0.0, 64.0, 0.0);
        let white_uv = [0.0, 0.0, 0.01, 0.01];
        let cam_pos = Vec3::new(0.5, 65.5, -2.0);
        let cam_right = Vec3::X;
        let cam_up = Vec3::Y;
        let break_time = 6.2;

        // Phase 1: Idle signpost only (t = 2.0)
        let (mut e1, mut a1, mut l1) = (Vec::new(), Vec::new(), Vec::new());
        push_cave_fall_set_and_vfx(
            &mut e1,
            &mut a1,
            &mut l1,
            origin,
            2.0,
            break_time,
            white_uv,
            cam_pos,
            cam_right,
            cam_up,
        );
        assert!(!e1.is_empty(), "signpost must emit 3D entity geometry");
        assert!(a1.is_empty(), "no spotlight or sparks before cracks");
        assert!(l1.is_empty(), "no stress crack lines before t=5.3");

        // Phase 2: Pre-shatter stress cracks + jittering sparks (t = 5.8)
        let (mut e2, mut a2, mut l2) = (Vec::new(), Vec::new(), Vec::new());
        push_cave_fall_set_and_vfx(
            &mut e2,
            &mut a2,
            &mut l2,
            origin,
            5.8,
            break_time,
            white_uv,
            cam_pos,
            cam_right,
            cam_up,
        );
        assert!(e2.len() > e1.len(), "cracks & chips add entity geometry");
        assert!(!a2.is_empty(), "dust sparks emit additive quads");
        assert!(!l2.is_empty(), "fracture cracks emit debug lines");

        // Phase 3: Post-shatter slow-mo debris + volumetric spotlight beam + 28 dust motes (t = 7.2)
        let (mut e3, mut a3, mut l3) = (Vec::new(), Vec::new(), Vec::new());
        push_cave_fall_set_and_vfx(
            &mut e3,
            &mut a3,
            &mut l3,
            origin,
            7.2,
            break_time,
            white_uv,
            Vec3::new(3.0, 56.0, 3.0),
            cam_right,
            cam_up,
        );
        // Signpost + 16 tumbling debris chunks + 28 crisp 3D dust mote micro-cubes ((16 + 28) * 24)
        assert_eq!(e3.len(), e1.len() + (16 + 28) * 24);
        // Additive quads: 12 dust puffs + 3 portal/halo + 2*12 cone segments + 2*3 crossed sheets + 28 dust motes = 73 quads * 4 = 292 verts
        assert_eq!(a3.len(), (12 + 3 + 24 + 6 + 28) * 4);
        assert!(l3.is_empty());
    }

    #[test]
    fn smooth_bent_limb_is_watertight_with_continuous_uvs() {
        use studio_timeline::{BoneId, Interpolation, RigTrack};

        let mut rig = RigTrack {
            name: "Steve".to_string(),
            skin_name: "steve".to_string(),
            bendable_limbs: true,
            ..Default::default()
        };
        rig.set_limb_bend(BoneId::RightArm, 0.0, -90.0, Interpolation::Linear);
        rig.set_limb_bend(BoneId::LeftLeg, 0.0, 60.0, Interpolation::Linear);
        rig.set_limb_bend(BoneId::LeftArm, 0.0, 0.0, Interpolation::Linear);

        let (parts, _) = rig.evaluate_full(0.0);
        let skin_rect = [0.0f32, 0.0, 1.0, 1.0];
        let white_uv = [0.0f32, 0.0, 0.01, 0.01];
        let mut out = Vec::new();
        let mut add = Vec::new();

        push_textured_timeline_actor(
            &mut out,
            &mut add,
            &parts,
            Some(skin_rect),
            white_uv,
            None,
            Vec3::ZERO,
            None,
            0.0,
        );

        assert!(!out.is_empty());
        assert_eq!(out.len() % 4, 0, "all emitted vertices must form complete quads");
        for v in &out {
            assert!(v.pos.iter().all(|x| x.is_finite()));
            assert!(v.uv[0] >= -1e-5 && v.uv[0] <= 1.0 + 1e-5);
            assert!(v.uv[1] >= -1e-5 && v.uv[1] <= 1.0 + 1e-5);
        }

        // Direct isolated 90-degree bent arm test: verify adjacent ring bands share exact edge vertices (0.0 gap!)
        let seg_len = 0.375f32;
        let seg_size = Vec3::new(0.25, seg_len, 0.25);
        let upper_mat = Mat4::from_translation(Vec3::new(0.0, -seg_len * 0.5, 0.0));
        let lower_mat = Mat4::from_translation(Vec3::new(0.0, -seg_len, 0.0))
            * Mat4::from_rotation_x((-90.0f32).to_radians())
            * Mat4::from_translation(Vec3::new(0.0, -seg_len * 0.5, 0.0));
        let face_uvs = map_mc_skin_face_uvs(SkinPart::RightArmFull, skin_rect);

        let mut limb_verts = Vec::new();
        push_smooth_bent_limb_uv(
            &mut limb_verts,
            upper_mat,
            seg_size,
            lower_mat,
            seg_size,
            Vec3::ZERO,
            face_uvs,
            0xFFFF_FFFF,
            FULL_BRIGHT_LIGHT,
        );
        // 9 rings -> 8 bands * 4 side faces + 2 caps = 34 quads = 136 vertices
        assert_eq!(limb_verts.len(), 34 * 4);

        // Verify front face (face 0) band k bottom-left == band k+1 top-left (bit-exact watertight join!)
        for band in 0..7usize {
            let quad_a = &limb_verts[(band * 4) * 4..(band * 4 + 1) * 4];
            let quad_b = &limb_verts[((band + 1) * 4) * 4..((band + 1) * 4 + 1) * 4];
            let a_bl = Vec3::from_array(quad_a[0].pos);
            let a_br = Vec3::from_array(quad_a[1].pos);
            let b_tl = Vec3::from_array(quad_b[3].pos);
            let b_tr = Vec3::from_array(quad_b[2].pos);
            assert!(
                (a_bl - b_tl).length() < 1e-5 && (a_br - b_tr).length() < 1e-5,
                "band {band} and {} must share exact edge corners with zero gap",
                band + 1
            );
            // Continuous UV along V with zero seam jump
            assert!((quad_a[0].uv[1] - quad_b[3].uv[1]).abs() < 1e-6);
        }
    }

    #[test]
    fn actor_armor_and_elytra_emit_valid_quads() {
        use studio_timeline::{ActorEquipment, RigTrack};

        let rig = RigTrack::default();
        let (_, bones) = rig.evaluate_full(0.0);
        let white_uv = [0.0f32, 0.0, 0.01, 0.01];

        let full_diamond = ActorEquipment {
            head: Some("minecraft:diamond_helmet".to_string()),
            chest: Some("minecraft:diamond_chestplate".to_string()),
            legs: Some("minecraft:diamond_leggings".to_string()),
            feet: Some("minecraft:diamond_boots".to_string()),
            main_hand: Some("minecraft:netherite_sword".to_string()),
            off_hand: Some("minecraft:shield".to_string()),
        };
        let mut verts = Vec::new();
        build_actor_armor_vertices(&mut verts, &bones, &full_diamond, white_uv, Vec3::ZERO);
        assert!(!verts.is_empty());
        assert_eq!(verts.len() % 4, 0);
        assert!(verts.iter().all(|v| v.pos.iter().all(|f| f.is_finite())));

        // Elytra + carved_pumpkin (head skipped here for item_preview_mesh)
        let elytra_equip = ActorEquipment {
            head: Some("minecraft:carved_pumpkin".to_string()),
            chest: Some("minecraft:elytra".to_string()),
            ..Default::default()
        };
        let mut elytra_verts = Vec::new();
        build_actor_armor_vertices(&mut elytra_verts, &bones, &elytra_equip, white_uv, Vec3::ZERO);
        // 2 wings * 3 boxes * 24 verts = 144 verts
        assert_eq!(elytra_verts.len(), 144);
        assert!(is_non_helmet_head_item("minecraft:carved_pumpkin"));
        assert!(!is_non_helmet_head_item("minecraft:diamond_helmet"));
    }

    #[test]
    fn schematic_paste_ghost_culls_interior_and_caps_at_600() {
        let mut schem = Schematic::empty("Huge Cube", [12, 12, 12]);
        for x in 0..12 {
            for y in 0..12 {
                for z in 0..12 {
                    schem.set_voxel(x, y, z, Some("minecraft:stone_bricks"));
                }
            }
        }
        let mut out = Vec::new();
        push_schematic_paste_ghost(
            &mut out,
            &schem,
            IVec3::new(0, 64, 0),
            [0.0, 0.0, 0.01, 0.01],
            Vec3::ZERO,
        );
        // Capped at 600 voxels * 24 vertices = 14,400 vertices
        assert_eq!(out.len(), 600 * 24);
    }

    #[test]
    fn auto_snap_reticle_emits_box_and_normal_arrow() {
        let mut lines = Vec::new();
        push_auto_snap_reticle(
            &mut lines,
            Vec3::new(2.0, 65.5, -5.0),
            Vec3::splat(0.5),
            Some(Vec3::Z),
            true,
            Vec3::ZERO,
        );
        // 12 wire box edges + 1 shaft + 4 arrowhead barbs = 17 segments
        assert_eq!(lines.len(), 17);
    }

    #[test]
    fn survivors_world_vfx_emits_valid_hero_armor_and_effects() {
        let mut eng = studio_gameplay::SurvivorsEngine::new(IVec3::new(0, 64, 0));
        eng.start_run();
        eng.armor = [
            studio_gameplay::ArmorTier::Diamond,
            studio_gameplay::ArmorTier::Gold,
            studio_gameplay::ArmorTier::Iron,
            studio_gameplay::ArmorTier::Leather,
        ];
        eng.player_swing_timer = 0.18;
        eng.player_altitude = 1.5;
        eng.player_lean_pitch = 0.22;
        eng.player_bank_roll = -0.18;
        eng.player_squash_y = 0.82;
        eng.player_move_speed_norm = 0.85;
        if let Some(first_enemy) = eng.enemies.first_mut() {
            first_enemy.hit_flash = 0.18;
            first_enemy.knockback_y = 0.45;
        }
        eng.slashes.push(studio_gameplay::SurvivorSlashVfx {
            pos: eng.player_pos,
            yaw_deg: 0.0,
            radius: 3.2,
            arc_deg: 145.0,
            age: 0.04,
            duration: 0.22,
            color: [235, 250, 255, 240],
        });
        eng.sparks.push(studio_gameplay::SurvivorSparkVfx {
            pos: eng.player_pos + Vec3::new(1.5, 0.8, 0.0),
            vel: Vec3::Y,
            color: [248, 250, 255, 235],
            size: 0.34,
            age: 0.10,
            duration: 0.55,
        });

        let mut entity_verts = Vec::new();
        let mut additive_verts = Vec::new();
        let mut debug_lines = Vec::new();
        let white_uv = [0.0f32, 0.0, 0.01, 0.01];
        push_survivors_world_vfx(
            &mut entity_verts,
            &mut additive_verts,
            &mut debug_lines,
            &eng,
            None,
            1.25,
            white_uv,
            Vec3::ZERO,
            Vec3::X,
            Vec3::Y,
        );

        assert!(!entity_verts.is_empty(), "expected armored hero & weapon vertices");
        assert_eq!(entity_verts.len() % 4, 0);
        assert!(entity_verts.iter().all(|v| v.pos.iter().all(|f| f.is_finite())));
        assert!(!additive_verts.is_empty(), "expected chest beacon & airborne ring additive vertices");
        assert_eq!(additive_verts.len() % 4, 0);
        assert!(!debug_lines.is_empty(), "expected chest highlight boxes & rings");
    }

    #[test]
    fn sims_world_vfx_emits_sims_plumbob_mosaic_and_markers() {
        let mut eng = studio_gameplay::SimsEngine::new(IVec3::new(0, 64, 0));
        eng.start_demo();
        if let Some(sim) = eng.sims.first_mut() {
            sim.privacy_mosaic = true;
            sim.pose = studio_gameplay::SimPoseKind::Sitting;
        }
        eng.hovered_object_id = eng.objects.first().map(|o| o.id);
        eng.walk_marker = Some((Vec3::new(0.5, 65.0, 2.5), 0.25));
        eng.particles.push(studio_gameplay::SimsWorldParticle {
            pos: Vec3::new(4.0, 66.2, -5.0),
            vel: Vec3::Y * 0.4,
            text: None,
            color: [230, 245, 255, 210],
            size: 0.18,
            age: 0.1,
            duration: 0.8,
        });

        let mut entity_verts = Vec::new();
        let mut additive_verts = Vec::new();
        let mut debug_lines = Vec::new();
        let white_uv = [0.0f32, 0.0, 0.01, 0.01];
        push_sims_world_vfx(
            &mut entity_verts,
            &mut additive_verts,
            &mut debug_lines,
            &eng,
            |_| None,
            1.25,
            white_uv,
            Vec3::new(-12.0, 78.0, 12.0),
            Vec3::X,
            Vec3::Y,
        );

        assert!(!entity_verts.is_empty(), "expected Sims, Plumbob & Privacy Mosaic vertices");
        assert_eq!(entity_verts.len() % 4, 0);
        assert!(entity_verts.iter().all(|v| v.pos.iter().all(|f| f.is_finite())));
        assert!(!additive_verts.is_empty(), "expected Plumbob aura, shadow disc & walk ring vertices");
        assert_eq!(additive_verts.len() % 4, 0);
        assert!(!debug_lines.is_empty(), "expected Plumbob crystal edges & hover highlight box");
    }

    #[test]
    fn bbmodel_textured_cubes_map_atlas_uvs_shade_faces_and_fallback_cleanly() {
        let white_uv = [0.0f32, 0.0, 0.01, 0.01];
        let atlas_uv = [0.25f32, 0.50, 0.50, 0.75];
        let cubes = vec![
            PosedCube {
                world_matrix: Mat4::from_translation(Vec3::new(1.0, 65.5, 2.0)),
                size: Vec3::splat(0.5),
                color: [0.8, 0.5, 0.3],
                face_colors: Some([[0.8, 0.5, 0.3]; 6]),
                cube_name: "oak_body".to_owned(),
                bone_name: "root".to_owned(),
                face_uvs: Some([[0.0, 0.0, 1.0, 1.0]; 6]),
            },
            PosedCube {
                world_matrix: Mat4::from_translation(Vec3::new(1.0, 66.0, 2.0)),
                size: Vec3::splat(0.25),
                color: [1.0, 0.6, 0.15],
                face_colors: Some([[1.0, 0.6, 0.15]; 6]),
                cube_name: "emissive_fireplace_fire".to_owned(),
                bone_name: "root".to_owned(),
                face_uvs: Some([[0.25, 0.25, 0.75, 0.75]; 6]),
            },
        ];

        let (mut out_tex, mut add_tex) = (Vec::new(), Vec::new());
        push_bbmodel_textured_cubes(
            &mut out_tex,
            &mut add_tex,
            &cubes,
            Some(atlas_uv),
            white_uv,
            Vec3::ZERO,
            Some(0x0000_E0F0),
            0.96,
        );
        // 2 cubes * 24 vertices each, plus 1 emissive additive aura box (24 verts)
        assert_eq!(out_tex.len(), 48);
        assert_eq!(add_tex.len(), 24);
        // Every textured vertex UV stays strictly inset inside atlas_uv (preventing atlas bleed!)
        for v in &out_tex {
            assert!(v.uv[0] >= atlas_uv[0] + 0.00019 && v.uv[0] <= atlas_uv[2] - 0.00019);
            assert!(v.uv[1] >= atlas_uv[1] + 0.00019 && v.uv[1] <= atlas_uv[3] - 0.00019);
        }
        // First cube has sculpted directional shading (top face > N/S > E/W > bottom)
        let south_r = out_tex[0].color & 0xFF;
        let east_r = out_tex[8].color & 0xFF;
        let top_r = out_tex[16].color & 0xFF;
        let bot_r = out_tex[20].color & 0xFF;
        assert!(top_r > south_r && south_r > east_r && east_r > bot_r);
        // Emissive cube renders full-bright white tint & FULL_BRIGHT_LIGHT
        assert_eq!(out_tex[24].color, pack_rgba8(1.0, 1.0, 1.0, 1.0));
        assert_eq!(out_tex[24].light, FULL_BRIGHT_LIGHT);

        // None atlas_uv delegates identically to push_bbmodel_shaded_cubes
        let (mut out_fb, mut add_fb) = (Vec::new(), Vec::new());
        let (mut out_sh, mut add_sh) = (Vec::new(), Vec::new());
        push_bbmodel_textured_cubes(
            &mut out_fb,
            &mut add_fb,
            &cubes,
            None,
            white_uv,
            Vec3::ZERO,
            Some(0x0000_E0F0),
            0.96,
        );
        push_bbmodel_shaded_cubes(
            &mut out_sh,
            &mut add_sh,
            &cubes,
            white_uv,
            Vec3::ZERO,
            Some(0x0000_E0F0),
            0.96,
        );
        assert_eq!(out_fb.len(), out_sh.len());
        assert_eq!(add_fb.len(), add_sh.len());
        for (a, b) in out_fb.iter().zip(out_sh.iter()) {
            assert_eq!(a.color, b.color);
            assert_eq!(a.uv, b.uv);
            assert_eq!(a.light, b.light);
        }
    }

    #[test]
    fn sims_bust_preview_and_all_24_poses_emit_props_bent_knees_and_waist_up_geometry() {
        use studio_gameplay::{SimEmotion, SimPoseKind};

        let mut eng = studio_gameplay::SimsEngine::new(IVec3::new(0, 64, 0));
        eng.start_demo();
        let white_uv = [0.0f32, 0.0, 0.01, 0.01];
        let skin_rect = [0.25f32, 0.25, 0.50, 0.50];

        let all_poses = [
            (SimPoseKind::Idle, SimsHeldProp::None),
            (SimPoseKind::Walking, SimsHeldProp::None),
            (SimPoseKind::Jogging, SimsHeldProp::None),
            (SimPoseKind::TransitionSeat, SimsHeldProp::None),
            (SimPoseKind::TransitionBed, SimsHeldProp::None),
            (SimPoseKind::Sitting, SimsHeldProp::None),
            (SimPoseKind::WatchingTv, SimsHeldProp::TvRemote),
            (SimPoseKind::ReadingBook, SimsHeldProp::OpenBook),
            (SimPoseKind::UsingPc, SimsHeldProp::None),
            (SimPoseKind::SittingToilet, SimsHeldProp::None),
            (SimPoseKind::Sleeping, SimsHeldProp::None),
            (SimPoseKind::Cooking, SimsHeldProp::Spatula),
            (SimPoseKind::DrinkingCoffee, SimsHeldProp::CoffeeMug),
            (SimPoseKind::WashingHands, SimsHeldProp::None),
            (SimPoseKind::AdmiringMirror, SimsHeldProp::None),
            (SimPoseKind::UsingStanding, SimsHeldProp::None),
            (SimPoseKind::Eating, SimsHeldProp::MealPlate),
            (SimPoseKind::Chatting, SimsHeldProp::None),
            (SimPoseKind::Listening, SimsHeldProp::None),
            (SimPoseKind::PlayingPiano, SimsHeldProp::None),
            (SimPoseKind::PlayingChess, SimsHeldProp::None),
            (SimPoseKind::PaintingEasel, SimsHeldProp::ArtistPaletteAndBrush),
            (SimPoseKind::Dancing, SimsHeldProp::None),
            (SimPoseKind::WorkingOut, SimsHeldProp::None),
        ];

        let idle_bust = build_sims_bust_preview_mesh(&eng.sims[0], Some(skin_rect), white_uv, 1.0);
        // Waist-up bust omits legs (min Y stays comfortably above ground/feet y >= 0.45)
        assert!(idle_bust.bounds_min[1] > 0.40, "bust must omit legs");
        assert!(idle_bust.bounds_max[1] > 1.75 && idle_bust.bounds_max[1] < 2.25);

        for (pose_kind, expected_prop) in all_poses {
            let sim = &mut eng.sims[0];
            sim.pose = pose_kind;
            sim.emotion = SimEmotion::Happy;
            sim.transition_blend = 0.55;
            sim.transition_exiting = false;

            let (world_pose, world_prop, _) = compute_sims_pose_and_prop(sim, 2.25, false);
            let (port_pose, port_prop, _) = compute_sims_pose_and_prop(sim, 2.25, true);
            assert_eq!(world_prop, expected_prop, "world prop mismatch for {pose_kind:?}");
            assert_eq!(port_prop, expected_prop, "portrait prop mismatch for {pose_kind:?}");
            assert_eq!(port_pose.root_pitch, 0.0, "portrait must stay upright for {pose_kind:?}");
            assert_eq!(port_pose.root_y_offset, 0.0, "portrait must stay centered for {pose_kind:?}");
            if pose_kind == SimPoseKind::Sleeping {
                assert!((world_pose.root_pitch + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
            }

            let bust_tex = build_sims_bust_preview_mesh(sim, Some(skin_rect), white_uv, 2.25);
            let bust_fb = build_sims_bust_preview_mesh(sim, None, white_uv, 2.25);
            assert!(!bust_tex.verts.is_empty());
            assert_eq!(bust_tex.verts.len() % 4, 0);
            assert!(!bust_fb.verts.is_empty());
            assert_eq!(bust_fb.verts.len() % 4, 0);
            if expected_prop != SimsHeldProp::None || pose_kind == SimPoseKind::Sleeping {
                assert!(
                    bust_tex.verts.len() > idle_bust.verts.len(),
                    "expected extra 3D prop / eyelid geometry for {pose_kind:?}"
                );
            }

            // Also verify live in-world rendering emits bent-knee legs & held props cleanly
            let (mut ev, mut av, mut dl) = (Vec::new(), Vec::new(), Vec::new());
            push_sims_world_vfx(
                &mut ev,
                &mut av,
                &mut dl,
                &eng,
                |_| Some(skin_rect),
                2.25,
                white_uv,
                Vec3::new(-10.0, 76.0, 10.0),
                Vec3::X,
                Vec3::Y,
            );
            assert!(!ev.is_empty());
            assert_eq!(ev.len() % 4, 0);
            assert!(ev.iter().all(|v| v.pos.iter().all(|f| f.is_finite())));
        }

        // Verify TransitionSeat smoothly interpolates root_y & knee bend from 0° -> 90°
        eng.sims[0].pose = SimPoseKind::TransitionSeat;
        eng.sims[0].transition_blend = 0.5;
        let (seat_mid, _, _) = compute_sims_pose_and_prop(&eng.sims[0], 1.0, false);
        assert!((seat_mid.root_y_offset + 0.17).abs() < 1e-4);
        assert!((seat_mid.r_leg_pitch + 0.74).abs() < 1e-4);
        assert!((seat_mid.r_knee_bend - 0.74).abs() < 1e-4);

        // Verify TransitionBed morning stretch (exiting = true, blend = 0.12) raises BOTH arms
        // high overhead in BOTH 3D world and live 3D HUD bust!
        eng.sims[0].pose = SimPoseKind::TransitionBed;
        eng.sims[0].transition_exiting = true;
        eng.sims[0].transition_blend = 0.12;
        let (stretch_world, _, _) = compute_sims_pose_and_prop(&eng.sims[0], 1.0, false);
        let (stretch_bust, _, _) = compute_sims_pose_and_prop(&eng.sims[0], 1.0, true);
        assert!(stretch_world.r_arm_pitch < -2.4 && stretch_world.l_arm_pitch < -2.4);
        assert!(stretch_bust.r_arm_pitch < -2.4 && stretch_bust.l_arm_pitch < -2.4);
        assert!(stretch_world.r_arm_roll < -0.35 && stretch_world.l_arm_roll > 0.35);
        assert!(stretch_world.torso_pitch < -0.10 && stretch_world.head_pitch < -0.14);

        // Verify stressed Idle adopts raised Sims 2 hands-by-cheeks pose!
        eng.sims[0].pose = SimPoseKind::Idle;
        eng.sims[0].emotion = SimEmotion::Uncomfortable;
        let (stressed_pose, _, _) = compute_sims_pose_and_prop(&eng.sims[0], 1.5, true);
        assert!(stressed_pose.r_arm_pitch < -2.0 && stressed_pose.l_arm_pitch < -2.0);
    }
}
