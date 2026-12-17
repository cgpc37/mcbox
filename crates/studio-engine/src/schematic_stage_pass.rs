#![forbid(unsafe_code)]
#![allow(dead_code)]
//! Dedicated, resizable, full-viewport GPU **Schematic & Blueprint Studio Stage** render pass
//! (`wgpu 30.0.1` + `egui_wgpu 0.38`).
//!
//! Renders any [`studio_world::Schematic`] on Horizon's shared `wgpu::Device` using Horizon's live
//! Minecraft 26.3 [`BlockRegistry`], [`RenderAssets`], [`MeshTables`], and 8-array GPU block
//! sprite textures (`block_sprite_views()`):
//! - Exact world-space voxel coordinates `[x..x+1, y..y+1, z..z+1]` (floor at `y = 0.0`) matching
//!   `studio_world::raycast_schematic_voxels` and `studio-editor`'s `SchematicStudio` camera 1:1.
//! - Incremental `16×16×16` sub-chunk GPU vertex buffers with seamless 1-voxel neighbor halo
//!   culling and fence/wall/pane/bars auto-connection across sub-chunk borders.
//! - Six-pass studio pipeline:
//!   - Pass 0: Graphite-dark studio vignette backdrop (`#15171C` -> `#1E2128`)
//!   - Pass 1: Infinite anti-aliased `fwidth()` floor grid (`y = -0.002`) with 1-block minor,
//!     16-block major, subtle red X / blue Z axes, and smooth radial distance fade
//!   - Pass 2: Opaque & cutout Minecraft 26.3 blocks with GPU Y-layer clipping (`All`/`UpTo`/
//!     `Single`), pulsing 3D material highlight + non-match dimming, and 3D sub-area dimming
//!   - Pass 3: Translucent blueprint-blue `Y - 1` ghost reference layer (`alpha = 0.28`)
//!   - Pass 4: Back-to-front translucent blocks (water, stained glass, ice)
//!   - Pass 5: Depth-tested and always-on-top 3D wireframe overlay boxes

use crate::schematic_preview_pass::{
    COLOR_FORMAT, DEPTH_FORMAT, FLAG_EMISSIVE, FLAG_UNSHADED, MAX_SPRITE_ARRAYS,
    ParsedPaletteEntry, box_face_quad, classify_connect_kind, create_bind_group_layout,
    create_depth_target, create_fallback_sprite_array, create_quad_index_buffer,
    create_sprite_bind_group, direction_offset, find_sprite_layer,
    has_explicit_horizontal_connections, is_emissive_block, is_glass_like,
    opaque_target_alpha_blend, parse_block_state_spec, quad_normal_from_positions,
    resolve_block_state, resolve_connected_state, synthetic_block_entity_boxes, tint_rgb,
};
use glam::{Mat4, Vec3};
use horizon_assets::model::Direction;
use horizon_client_render::{
    assets::RenderAssets, block_sprites::fluid_faces, mesher::MeshTables,
};
use horizon_core::position::BlockPos;
use horizon_world::registry::{BlockRegistry, BlockStateId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use studio_world::{Schematic, base_block_hash};
use wgpu::util::DeviceExt;

/// Initial offscreen stage width in pixels.
pub const DEFAULT_STAGE_WIDTH: u32 = 640;
/// Initial offscreen stage height in pixels.
pub const DEFAULT_STAGE_HEIGHT: u32 = 480;
/// Minimum clamped stage width or height in pixels.
pub const MIN_STAGE_DIM: u32 = 64;
/// Maximum clamped stage width in pixels.
pub const MAX_STAGE_WIDTH: u32 = 1920;
/// Maximum clamped stage height in pixels.
pub const MAX_STAGE_HEIGHT: u32 = 1200;
/// Edge length (in voxels) of each incrementally-meshed GPU sub-chunk (`16×16×16`).
pub const SUBCHUNK_SIZE: i32 = 16;

/// `StageGpuVertex` packed byte stride:
/// `pos(12) + normal(12) + uv(8) + color(16) + layer(4) + flags_and_y(4) + material_hash(4) = 60`.
pub const STAGE_VERTEX_STRIDE_BYTES: usize = 60;
/// `WireGpuVertex` packed byte stride: `pos(12) + color(16) = 28` bytes.
pub const WIRE_VERTEX_STRIDE_BYTES: usize = 28;
/// `SchematicStageUniforms` packed byte size:
/// `mat4x4(64) + 6 × vec4<f32>(96) + 2 × vec4<u32>(32) = 192` bytes.
pub const STAGE_UNIFORM_BYTES: usize = 192;

/// Initial quad capacity for the shared GPU quad index buffer (`4,096` quads = `24,576` indices).
const INITIAL_INDEX_QUAD_CAP: usize = 4096;
/// Initial byte capacity for the reusable dynamic wireframe overlay vertex buffer (`64` boxes).
const INITIAL_WIRE_BUF_BYTES: u64 = (WIRE_VERTEX_STRIDE_BYTES * 24 * 64) as u64;

/// Inline WGSL shader source for all six Schematic & Blueprint Studio Stage passes.
pub const SCHEMATIC_STAGE_WGSL: &str = r#"
struct SchematicStageUniforms {
    view_proj: mat4x4<f32>,
    // xyz = camera world eye position, w = 1.0
    camera_pos: vec4<f32>,
    // xyz = camera orbit target (grid focus), w = pulse_time_s
    grid_focus: vec4<f32>,
    // xyz = normalized warm studio key light direction, w = 0.0
    key_dir: vec4<f32>,
    // xyz = normalized cool studio fill light direction, w = 0.0
    fill_dir: vec4<f32>,
    // x = sprite_split, y = layer_mode (0=All, 1=UpTo, 2=Single), z = active_layer_y, w = ghost_pass_flag
    sprite_and_layer: vec4<u32>,
    // x = highlight_material_hash (0=none), y = subarea_enabled (0/1), z/w = 0
    highlight_params: vec4<u32>,
    // xyz = subarea inclusive min voxel coord, w = 0.0
    subarea_min: vec4<f32>,
    // xyz = subarea inclusive max voxel coord, w = 0.0
    subarea_max: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: SchematicStageUniforms;
@group(0) @binding(1) var sprites_0: texture_2d_array<f32>;
@group(0) @binding(2) var sprites_1: texture_2d_array<f32>;
@group(0) @binding(3) var sprites_2: texture_2d_array<f32>;
@group(0) @binding(4) var sprites_3: texture_2d_array<f32>;
@group(0) @binding(5) var sprites_4: texture_2d_array<f32>;
@group(0) @binding(6) var sprites_5: texture_2d_array<f32>;
@group(0) @binding(7) var sprites_6: texture_2d_array<f32>;
@group(0) @binding(8) var sprites_7: texture_2d_array<f32>;
@group(0) @binding(9) var samp: sampler;

// ============================================================================
// Pass 0: Dark Graphite Studio Vignette Backdrop (#15171C -> #1E2128)
// ============================================================================

struct BgVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_backdrop(@builtin(vertex_index) vid: u32) -> BgVsOut {
    var out: BgVsOut;
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    out.clip_pos = vec4<f32>(x, y, 0.9999, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

@fragment
fn fs_backdrop(in: BgVsOut) -> @location(0) vec4<f32> {
    let centered = (in.uv - vec2<f32>(0.5, 0.46)) * vec2<f32>(1.15, 1.05);
    let radial = clamp(length(centered), 0.0, 1.0);
    let vignette = 1.0 - smoothstep(0.06, 0.96, radial);
    // #15171C outer graphite edge -> #1E2128 soft studio center
    let edge_col = vec3<f32>(0.08235, 0.09020, 0.10980);
    let center_col = vec3<f32>(0.11765, 0.12941, 0.15686);
    let horizon = smoothstep(0.0, 1.0, 1.0 - abs(in.uv.y - 0.56) * 1.7) * 0.012;
    let rgb = mix(edge_col, center_col, vignette)
        + vec3<f32>(horizon * 0.85, horizon * 0.92, horizon * 1.12);
    return vec4<f32>(rgb, 1.0);
}

// ============================================================================
// Pass 1: Infinite Anti-Aliased Studio Floor Grid (y = -0.002)
// ============================================================================

struct GridVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_xz: vec2<f32>,
    @location(1) focus_xz: vec2<f32>,
};

@vertex
fn vs_grid(@builtin(vertex_index) vid: u32) -> GridVsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    let c = corners[vid % 6u];
    let world_xz = u.grid_focus.xz + c * 256.0;
    let world_pos = vec3<f32>(world_xz.x, -0.002, world_xz.y);
    var out: GridVsOut;
    out.clip_pos = u.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_xz = world_xz;
    out.focus_xz = u.grid_focus.xz;
    return out;
}

@fragment
fn fs_grid(in: GridVsOut) -> @location(0) vec4<f32> {
    let coord = in.world_xz;
    // Compute derivatives in strictly uniform control flow before any conditional/discard.
    let fw = max(fwidth(coord), vec2<f32>(1e-4, 1e-4));
    let major_coord = coord / 16.0;
    let major_fw = max(fwidth(major_coord), vec2<f32>(1e-4, 1e-4));

    // Crisp 1-block minor grid lines
    let minor_dist = abs(fract(coord - 0.5) - 0.5) / fw;
    let minor_line = 1.0 - min(min(minor_dist.x, minor_dist.y), 1.0);

    // 16-block chunk-boundary major grid lines
    let major_dist = abs(fract(major_coord - 0.5) - 0.5) / major_fw;
    let major_line = 1.0 - min(min(major_dist.x, major_dist.y), 1.0);

    // Subtle red X axis (z == 0) and subtle blue Z axis (x == 0)
    let axis_x_w = fw.y * 1.45;
    let axis_z_w = fw.x * 1.45;
    let axis_x_line = 1.0 - clamp(abs(coord.y) / axis_x_w, 0.0, 1.0);
    let axis_z_line = 1.0 - clamp(abs(coord.x) / axis_z_w, 0.0, 1.0);

    // Anti-moire suppression when 1-block cells shrink to sub-pixel width
    let minor_fade = 1.0 - smoothstep(0.18, 0.58, max(fw.x, fw.y));

    // Distance-adaptive smooth radial fade centered on camera focus target.
    // Guarantees fade_start <= 175 < fade_end <= 250 < 256 so clamp/smoothstep never invert.
    let focus_cam_dist = length(u.camera_pos.xyz - vec3<f32>(in.focus_xz.x, 0.0, in.focus_xz.y));
    let fade_start = clamp(max(24.0, focus_cam_dist * 0.65), 24.0, 175.0);
    let fade_end = clamp(max(96.0, focus_cam_dist * 1.85), fade_start + 24.0, 250.0);
    let radial_dist = length(coord - in.focus_xz);
    let radial_fade = 1.0 - smoothstep(fade_start, fade_end, radial_dist);

    // Grazing-angle shimmer suppression near horizontal horizon
    let to_frag = vec3<f32>(coord.x, -0.002, coord.y) - u.camera_pos.xyz;
    let grazing = abs(to_frag.y) / max(length(to_frag), 0.001);
    let grazing_fade = smoothstep(0.012, 0.085, grazing);
    let fade = radial_fade * grazing_fade;

    let minor_alpha = minor_line * minor_fade * 0.24;
    let major_alpha = major_line * 0.44;
    let axis_x_alpha = axis_x_line * 0.72;
    let axis_z_alpha = axis_z_line * 0.72;

    var col = vec3<f32>(0.34, 0.38, 0.46);
    var alpha = minor_alpha;

    if (major_alpha > alpha) {
        col = mix(col, vec3<f32>(0.48, 0.54, 0.64), major_line);
        alpha = major_alpha;
    }
    if (axis_x_alpha > alpha) {
        col = mix(col, vec3<f32>(0.86, 0.33, 0.35), axis_x_line);
        alpha = axis_x_alpha;
    }
    if (axis_z_alpha > alpha) {
        col = mix(col, vec3<f32>(0.33, 0.55, 0.88), axis_z_line);
        alpha = axis_z_alpha;
    }

    let final_alpha = alpha * fade;
    if (final_alpha < 0.008) {
        discard;
    }
    return vec4<f32>(col, final_alpha);
}

// ============================================================================
// Passes 2, 3 & 4: Minecraft 26.3 Blocks, Ghost Y-1 & Translucent Blocks
// ============================================================================

struct BlockVsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) layer: u32,
    @location(5) flags_and_y: u32,
    @location(6) material_hash: u32,
};

struct BlockVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) @interpolate(flat) layer: u32,
    @location(5) @interpolate(flat) flags_and_y: u32,
    @location(6) @interpolate(flat) material_hash: u32,
};

@vertex
fn vs_block(in: BlockVsIn) -> BlockVsOut {
    var out: BlockVsOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.world_normal = in.normal;
    out.uv = in.uv;
    out.color = in.color;
    out.layer = in.layer;
    out.flags_and_y = in.flags_and_y;
    out.material_hash = in.material_hash;
    return out;
}

fn sample_block_sprite(uv: vec2<f32>, layer: u32) -> vec4<f32> {
    let split = max(u.sprite_and_layer.x, 1u);
    let array_idx = layer / split;
    let local_layer = i32(layer % split);
    switch array_idx {
        case 0u: { return textureSampleLevel(sprites_0, samp, uv, local_layer, 0.0); }
        case 1u: { return textureSampleLevel(sprites_1, samp, uv, local_layer, 0.0); }
        case 2u: { return textureSampleLevel(sprites_2, samp, uv, local_layer, 0.0); }
        case 3u: { return textureSampleLevel(sprites_3, samp, uv, local_layer, 0.0); }
        case 4u: { return textureSampleLevel(sprites_4, samp, uv, local_layer, 0.0); }
        case 5u: { return textureSampleLevel(sprites_5, samp, uv, local_layer, 0.0); }
        case 6u: { return textureSampleLevel(sprites_6, samp, uv, local_layer, 0.0); }
        default: { return textureSampleLevel(sprites_7, samp, uv, local_layer, 0.0); }
    }
}

fn layer_clipped(flags_and_y: u32) -> bool {
    let layer_mode = u.sprite_and_layer.y;
    let active_y = u.sprite_and_layer.z;
    let voxel_y = flags_and_y >> 16u;
    if (layer_mode == 1u) {
        return voxel_y > active_y;
    }
    if (layer_mode == 2u) {
        return voxel_y != active_y;
    }
    return false;
}

fn shade_stage_block(texel: vec4<f32>, in: BlockVsOut) -> vec4<f32> {
    let base_rgb = texel.rgb * in.color.rgb;
    let out_alpha = texel.a * in.color.a;
    let flags = in.flags_and_y & 0xFFFFu;
    let is_emissive = (flags & 1u) != 0u;
    let is_unshaded = (flags & 2u) != 0u;

    var n = in.world_normal;
    if (dot(n, n) < 0.0001) {
        n = vec3<f32>(0.0, 1.0, 0.0);
    } else {
        n = normalize(n);
    }

    let to_cam = u.camera_pos.xyz - in.world_pos;
    let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), normalize(to_cam), dot(to_cam, to_cam) > 1e-8);
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }

    let f1 = 1.0 - clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = f1 * f1 * sqrt(max(f1, 0.0));

    var shaded: vec3<f32>;
    if (is_emissive && is_unshaded) {
        shaded = base_rgb * vec3<f32>(1.08, 1.03, 0.94) + vec3<f32>(0.07, 0.035, 0.008);
    } else {
        var mc_face_shade = 1.0;
        if (!is_unshaded) {
            let abs_n = abs(n);
            let up_down = select(0.55, 1.00, n.y >= 0.0);
            let horiz = select(0.84, 0.72, abs_n.x > abs_n.z);
            mc_face_shade = mix(horiz, up_down, clamp(abs_n.y, 0.0, 1.0));
        }

        let key_l = normalize(u.key_dir.xyz);
        let fill_l = normalize(u.fill_dir.xyz);
        let ndl_key = max(dot(n, key_l), 0.0);
        let ndl_fill = max(dot(n, fill_l), 0.0);
        let hemi = n.y * 0.5 + 0.5;
        let ambient = mix(vec3<f32>(0.38, 0.40, 0.46), vec3<f32>(0.50, 0.51, 0.54), hemi);
        let key_light = vec3<f32>(1.04, 1.01, 0.96) * (ndl_key * 0.48);
        let fill_light = vec3<f32>(0.84, 0.91, 1.05) * (ndl_fill * 0.24);
        let studio_lit = min(ambient + key_light + fill_light, vec3<f32>(1.12));

        let face_weight = mix(0.74, 1.04, clamp((mc_face_shade - 0.55) / 0.45, 0.0, 1.0));
        let combined_lit = studio_lit * face_weight;
        let rim_light = vec3<f32>(0.74, 0.84, 1.00) * (fresnel * 0.11);
        shaded = base_rgb * combined_lit + rim_light * (0.24 + 0.76 * base_rgb);

        if (is_emissive) {
            let emissive_base = base_rgb * 1.06;
            shaded = mix(shaded, emissive_base, 0.72) + base_rgb * 0.06;
        }
    }

    // 3D Material Highlight: vivid cyan-gold pulse on matching blocks, soft dim on non-matches.
    let highlight_hash = u.highlight_params.x;
    if (highlight_hash != 0u) {
        if (in.material_hash == highlight_hash) {
            let pulse_t = u.grid_focus.w;
            let pulse = 0.22 + 0.12 * sin(pulse_t * 4.5);
            let cyan_gold = mix(
                vec3<f32>(0.22, 0.90, 1.00),
                vec3<f32>(1.00, 0.84, 0.34),
                0.35 + 0.25 * sin(pulse_t * 2.25)
            );
            let highlight_rim = cyan_gold * (fresnel * 0.65);
            shaded = mix(shaded, cyan_gold, pulse * 0.52) + cyan_gold * (pulse * 0.48) + highlight_rim;
        } else {
            let luma = dot(shaded, vec3<f32>(0.2126, 0.7152, 0.0722));
            shaded = mix(shaded, vec3<f32>(luma), 0.55) * 0.36;
        }
    }

    // 3D Sub-Area Dimming: softly dim voxels outside [subarea_min - 0.01, subarea_max + 1.01].
    if (u.highlight_params.y != 0u) {
        let lo = u.subarea_min.xyz - vec3<f32>(0.01);
        let hi = u.subarea_max.xyz + vec3<f32>(1.01);
        if (any(in.world_pos < lo) || any(in.world_pos > hi)) {
            shaded = shaded * 0.40;
        }
    }

    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), out_alpha);
}

@fragment
fn fs_block_opaque(in: BlockVsOut) -> @location(0) vec4<f32> {
    if (layer_clipped(in.flags_and_y)) {
        discard;
    }
    let texel = sample_block_sprite(in.uv, in.layer);
    let out_alpha = texel.a * in.color.a;
    if (out_alpha < 0.1) {
        discard;
    }
    let shaded = shade_stage_block(texel, in);
    return vec4<f32>(shaded.rgb, 1.0);
}

@fragment
fn fs_block_ghost(in: BlockVsOut) -> @location(0) vec4<f32> {
    let voxel_y = in.flags_and_y >> 16u;
    let active_y = u.sprite_and_layer.z;
    if (active_y == 0u || voxel_y + 1u != active_y) {
        discard;
    }
    let texel = sample_block_sprite(in.uv, in.layer);
    let out_alpha = texel.a * in.color.a;
    if (out_alpha < 0.1) {
        discard;
    }
    let luma = dot(texel.rgb * in.color.rgb, vec3<f32>(0.299, 0.587, 0.114));
    let blueprint_rgb = vec3<f32>(0.30, 0.62, 0.96) * (0.68 + 0.48 * luma);
    return vec4<f32>(clamp(blueprint_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 0.28);
}

@fragment
fn fs_block_translucent(in: BlockVsOut) -> @location(0) vec4<f32> {
    if (layer_clipped(in.flags_and_y)) {
        discard;
    }
    let texel = sample_block_sprite(in.uv, in.layer);
    let out_alpha = texel.a * in.color.a;
    if (out_alpha < 0.02) {
        discard;
    }
    return shade_stage_block(texel, in);
}

// ============================================================================
// Pass 5: 3D Wireframe Overlays (Depth-Tested & Always-On-Top)
// ============================================================================

struct WireVsIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct WireVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_wire(in: WireVsIn) -> WireVsOut {
    var out: WireVsOut;
    out.clip_pos = u.view_proj * vec4<f32>(in.pos, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_wire(in: WireVsOut) -> @location(0) vec4<f32> {
    if (in.color.a < 0.01) {
        discard;
    }
    return in.color;
}
"#;

// ============================================================================
// Shared Camera & Public Render Parameter Types
// ============================================================================

/// Computes the exact shared Schematic Studio orbit camera `(eye, view, view_proj)` matching
/// `studio-editor`'s raycast unprojection 1:1.
///
/// Voxel `(x, y, z)` sits directly in `[x..x+1, y..y+1, z..z+1]` with floor at `y = 0.0`.
pub fn compute_stage_camera(
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
    fov_deg: f32,
    aspect: f32,
) -> (Vec3, Mat4, Mat4) {
    let target = if target.is_finite() {
        target
    } else {
        Vec3::ZERO
    };
    let yaw = if yaw.is_finite() { yaw } else { 0.65 };
    let pitch = (if pitch.is_finite() { pitch } else { 0.45 }).clamp(-1.48, 1.48);
    let dist = (if distance.is_finite() {
        distance
    } else {
        16.0
    })
    .clamp(1.0, 400.0);
    let fov_deg = if fov_deg.is_finite() && (1.0..=178.0).contains(&fov_deg) {
        fov_deg
    } else {
        45.0
    };
    let aspect = if aspect.is_finite() {
        aspect.max(0.1)
    } else {
        1.0
    };

    let eye = target
        + Vec3::new(
            dist * pitch.cos() * yaw.sin(),
            dist * pitch.sin(),
            dist * pitch.cos() * yaw.cos(),
        );
    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.05, (dist * 8.0).max(500.0));
    (eye, view, proj * view)
}

/// GPU Y-layer clipping mode for the Blueprint Layer Scrubber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StageLayerMode {
    #[default]
    All = 0,
    UpTo = 1,
    Single = 2,
}

impl StageLayerMode {
    /// Returns the numeric uniform value expected by [`SCHEMATIC_STAGE_WGSL`].
    #[inline]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    /// Converts a uniform mode integer (`0`/`1`/`2`) back into [`StageLayerMode`].
    #[inline]
    pub const fn from_u32(value: u32) -> Self {
        match value {
            1 => Self::UpTo,
            2 => Self::Single,
            _ => Self::All,
        }
    }
}

/// Axis-aligned 3D wireframe box overlay drawn in Pass 5.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageOverlayBox {
    pub min: Vec3,
    pub max: Vec3,
    pub color: [f32; 4],
    pub on_top: bool,
}

/// Per-frame camera, layer-slicer, highlight, sub-area, and overlay parameters for
/// [`SchematicStagePass::render`].
#[derive(Clone, Debug)]
pub struct SchematicStageRenderParams {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_deg: f32,
    pub layer_mode: StageLayerMode,
    pub active_layer_y: i32,
    pub ghost_below: bool,
    pub highlight_material_hash: u32,
    pub pulse_time_s: f32,
    pub subarea_bounds: Option<([u32; 3], [u32; 3])>,
    pub overlay_boxes: Vec<StageOverlayBox>,
}

impl Default for SchematicStageRenderParams {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.65,
            pitch: 0.45,
            distance: 16.0,
            fov_deg: 45.0,
            layer_mode: StageLayerMode::All,
            active_layer_y: 0,
            ghost_below: true,
            highlight_material_hash: 0,
            pulse_time_s: 0.0,
            subarea_bounds: None,
            overlay_boxes: Vec::new(),
        }
    }
}

// ============================================================================
// GPU Vertex & Uniform Layouts (Manual LE Packing, Zero Unsafe)
// ============================================================================

/// Packed 60-byte GPU vertex matching `BlockVsIn` in [`SCHEMATIC_STAGE_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageGpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub layer: u32,
    /// Low 16 bits = shading flags (`FLAG_EMISSIVE`, `FLAG_UNSHADED`);
    /// high 16 bits = `voxel_y & 0xFFFF`.
    pub flags_and_y: u32,
    /// Deterministic non-zero FNV-1a material hash from `studio_world::base_block_hash`.
    pub material_hash: u32,
}

impl StageGpuVertex {
    /// Packs `flags` (low 16 bits) and `voxel_y` (high 16 bits) into `flags_and_y`.
    #[inline]
    pub fn pack_flags_and_y(flags: u32, voxel_y: i32) -> u32 {
        let clamped_y = voxel_y.clamp(0, 0xFFFF) as u32;
        (flags & 0xFFFF) | (clamped_y << 16)
    }

    /// Appends the 60-byte little-endian GPU representation of this vertex into `out`.
    #[inline]
    pub fn push_le_bytes(self, out: &mut Vec<u8>) {
        for f in self.pos {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in self.normal {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in self.uv {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in self.color {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&self.layer.to_le_bytes());
        out.extend_from_slice(&self.flags_and_y.to_le_bytes());
        out.extend_from_slice(&self.material_hash.to_le_bytes());
    }
}

/// Packed 28-byte GPU wireframe line vertex matching `WireVsIn` in [`SCHEMATIC_STAGE_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireGpuVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

impl WireGpuVertex {
    /// Appends the 28-byte little-endian GPU representation of this wireframe vertex into `out`.
    #[inline]
    pub fn push_le_bytes(self, out: &mut Vec<u8>) {
        for f in self.pos {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in self.color {
            out.extend_from_slice(&f.to_le_bytes());
        }
    }
}

/// 16-byte-aligned 192-byte uniform block matching `SchematicStageUniforms` in
/// [`SCHEMATIC_STAGE_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicStageUniforms {
    pub view_proj: [f32; 16],
    pub camera_pos: [f32; 4],
    pub grid_focus: [f32; 4],
    pub key_dir: [f32; 4],
    pub fill_dir: [f32; 4],
    pub sprite_and_layer: [u32; 4],
    pub highlight_params: [u32; 4],
    pub subarea_min: [f32; 4],
    pub subarea_max: [f32; 4],
}

impl SchematicStageUniforms {
    /// Serializes this uniform block into its exact 192-byte little-endian GPU layout.
    pub fn to_le_bytes(self) -> [u8; STAGE_UNIFORM_BYTES] {
        let mut out = [0u8; STAGE_UNIFORM_BYTES];
        let mut offset = 0usize;

        let leading_floats: [&[f32]; 5] = [
            &self.view_proj,
            &self.camera_pos,
            &self.grid_focus,
            &self.key_dir,
            &self.fill_dir,
        ];
        for slice in leading_floats {
            for &f in slice {
                out[offset..offset + 4].copy_from_slice(&f.to_le_bytes());
                offset += 4;
            }
        }
        for slice in [&self.sprite_and_layer, &self.highlight_params] {
            for &u in slice {
                out[offset..offset + 4].copy_from_slice(&u.to_le_bytes());
                offset += 4;
            }
        }
        for slice in [&self.subarea_min, &self.subarea_max] {
            for &f in slice {
                out[offset..offset + 4].copy_from_slice(&f.to_le_bytes());
                offset += 4;
            }
        }
        out
    }
}

// ============================================================================
// Pure Sub-Chunk & Overlay Geometry Helpers
// ============================================================================

/// Clamps requested stage texture dimensions to safe GPU bounds (`64..=1920`, `64..=1200`).
#[inline]
pub fn clamp_stage_size(width: u32, height: u32) -> [u32; 2] {
    [
        width.clamp(MIN_STAGE_DIM, MAX_STAGE_WIDTH),
        height.clamp(MIN_STAGE_DIM, MAX_STAGE_HEIGHT),
    ]
}

/// Maps integer voxel coordinates `(x, y, z)` to their `16×16×16` sub-chunk coordinate via
/// Euclidean division (`div_euclid(16)`).
#[inline]
pub fn voxel_to_subchunk(x: i32, y: i32, z: i32) -> [i32; 3] {
    [
        x.div_euclid(SUBCHUNK_SIZE),
        y.div_euclid(SUBCHUNK_SIZE),
        z.div_euclid(SUBCHUNK_SIZE),
    ]
}

/// Returns the sub-chunk containing `(x, y, z)` plus any face-adjacent sub-chunks touched when
/// the voxel sits on a `16×16×16` border (`rem_euclid(16) == 0` or `15`).
pub fn affected_subchunks_for_voxel(x: i32, y: i32, z: i32) -> Vec<[i32; 3]> {
    let base = voxel_to_subchunk(x, y, z);
    let mut out = Vec::with_capacity(4);
    out.push(base);

    let lx = x.rem_euclid(SUBCHUNK_SIZE);
    let ly = y.rem_euclid(SUBCHUNK_SIZE);
    let lz = z.rem_euclid(SUBCHUNK_SIZE);

    if lx == 0 {
        out.push([base[0] - 1, base[1], base[2]]);
    } else if lx == SUBCHUNK_SIZE - 1 {
        out.push([base[0] + 1, base[1], base[2]]);
    }
    if ly == 0 {
        out.push([base[0], base[1] - 1, base[2]]);
    } else if ly == SUBCHUNK_SIZE - 1 {
        out.push([base[0], base[1] + 1, base[2]]);
    }
    if lz == 0 {
        out.push([base[0], base[1], base[2] - 1]);
    } else if lz == SUBCHUNK_SIZE - 1 {
        out.push([base[0], base[1], base[2] + 1]);
    }
    out
}

/// Emits the 12 wireframe edges (`24` line-list vertices) of `overlay` into `out`.
///
/// Boxes with any non-finite corner coordinate are ignored safely.
pub fn append_overlay_box_wire_vertices(overlay: &StageOverlayBox, out: &mut Vec<WireGpuVertex>) {
    if !overlay.min.is_finite() || !overlay.max.is_finite() {
        return;
    }
    let lo = overlay.min.min(overlay.max);
    let hi = overlay.min.max(overlay.max);
    let color = overlay.color;

    let c000 = [lo.x, lo.y, lo.z];
    let c100 = [hi.x, lo.y, lo.z];
    let c010 = [lo.x, hi.y, lo.z];
    let c110 = [hi.x, hi.y, lo.z];
    let c001 = [lo.x, lo.y, hi.z];
    let c101 = [hi.x, lo.y, hi.z];
    let c011 = [lo.x, hi.y, hi.z];
    let c111 = [hi.x, hi.y, hi.z];

    let edges: [([f32; 3], [f32; 3]); 12] = [
        // Bottom loop (y = lo.y)
        (c000, c100),
        (c100, c101),
        (c101, c001),
        (c001, c000),
        // Top loop (y = hi.y)
        (c010, c110),
        (c110, c111),
        (c111, c011),
        (c011, c010),
        // Vertical pillars
        (c000, c010),
        (c100, c110),
        (c101, c111),
        (c001, c011),
    ];

    out.reserve(24);
    for (a, b) in edges {
        out.push(WireGpuVertex { pos: a, color });
        out.push(WireGpuVertex { pos: b, color });
    }
}

// ============================================================================
// Sub-Chunk Meshing & Per-Chunk GPU Storage
// ============================================================================

/// Owned GPU vertex buffers and counts for one `16×16×16` schematic sub-chunk.
struct SubChunkGpuBuffers {
    opaque_vertex_buf: Option<wgpu::Buffer>,
    opaque_quad_count: usize,
    translucent_vertex_buf: Option<wgpu::Buffer>,
    translucent_quad_count: usize,
    block_count: usize,
    min_y: i32,
    max_y: i32,
}

impl SubChunkGpuBuffers {
    #[inline]
    fn triangle_count(&self) -> usize {
        (self.opaque_quad_count + self.translucent_quad_count) * 2
    }

    #[inline]
    fn max_quad_count(&self) -> usize {
        self.opaque_quad_count.max(self.translucent_quad_count)
    }
}

struct SubChunkCpuMesh {
    opaque_verts: Vec<StageGpuVertex>,
    translucent_verts: Vec<StageGpuVertex>,
    block_count: usize,
    min_y: i32,
    max_y: i32,
}

/// Resolves every palette entry in `schem` once alongside its deterministic GPU material hash.
fn parse_stage_palette(
    schem: &Schematic,
    registry: &BlockRegistry,
    tables: &MeshTables,
) -> (Vec<Option<ParsedPaletteEntry>>, Vec<u32>) {
    let mut parsed_palette = Vec::with_capacity(schem.palette.len());
    let mut material_hashes = Vec::with_capacity(schem.palette.len());

    for raw in &schem.palette {
        material_hashes.push(base_block_hash(raw));
        let entry = parse_block_state_spec(raw).and_then(|(base_name, props)| {
            let prop_refs: Vec<(&str, &str)> = props
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let state_id = resolve_block_state(registry, &base_name, &prop_refs)?;
            let is_opaque_full_cube = tables.opaque_cube(state_id);
            let connect_kind = classify_connect_kind(&base_name);
            let has_explicit_connections = has_explicit_horizontal_connections(&props);
            Some(ParsedPaletteEntry {
                base_name,
                props,
                base_state_id: state_id,
                is_opaque_full_cube,
                connect_kind,
                has_explicit_connections,
            })
        });
        parsed_palette.push(entry);
    }

    (parsed_palette, material_hashes)
}

/// Emits one outward-facing quad of `[from, to]` in block-local `[0..1]^3` space into `out`.
#[allow(clippy::too_many_arguments)]
fn emit_stage_box_face(
    origin: Vec3,
    from: [f32; 3],
    to: [f32; 3],
    dir: Direction,
    layer: u32,
    color: [f32; 4],
    flags_and_y: u32,
    material_hash: u32,
    out: &mut Vec<StageGpuVertex>,
) {
    let (positions, uvs, normal) = box_face_quad(origin, from, to, dir);
    for i in 0..4 {
        out.push(StageGpuVertex {
            pos: positions[i],
            normal,
            uv: uvs[i],
            color,
            layer,
            flags_and_y,
            material_hash,
        });
    }
}

/// Meshes all voxels belonging to a single `16×16×16` sub-chunk using `voxel_map` (which includes
/// the 1-voxel neighbor halo across sub-chunk boundaries for seamless culling & auto-connections).
fn mesh_subchunk_voxels(
    voxels: &mut [((i32, i32, i32), usize)],
    voxel_map: &HashMap<(i32, i32, i32), usize>,
    parsed_palette: &[Option<ParsedPaletteEntry>],
    material_hashes: &[u32],
    registry: &BlockRegistry,
    render_assets: &RenderAssets,
    tables: &MeshTables,
    connected_cache: &mut HashMap<(usize, u8), BlockStateId>,
) -> SubChunkCpuMesh {
    voxels.sort_unstable_by_key(|&((x, y, z), _)| (y, z, x));

    let block_count = voxels.len();
    let mut opaque_verts = Vec::with_capacity(block_count * 12);
    let mut translucent_verts = Vec::new();
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;

    for &((x, y, z), pidx) in voxels.iter() {
        let Some(entry) = parsed_palette.get(pidx).and_then(Option::as_ref) else {
            continue;
        };
        min_y = min_y.min(y);
        max_y = max_y.max(y);

        let material_hash = material_hashes.get(pidx).copied().unwrap_or(0);
        let state_id = resolve_connected_state(
            (x, y, z),
            pidx,
            entry,
            voxel_map,
            parsed_palette,
            registry,
            connected_cache,
        );
        let origin = Vec3::new(x as f32, y as f32, z as f32);

        // A. Fluids (`water`, `bubble_column`, `lava`)
        if let Some((tex_name, tint_opt, translucent)) = fluid_faces(&entry.base_name) {
            if let Some(layer) = find_sprite_layer(render_assets, tex_name) {
                let tint = tint_rgb(tint_opt);
                let is_lava = entry.base_name == "minecraft:lava";
                let flags = if is_lava {
                    FLAG_EMISSIVE | FLAG_UNSHADED
                } else {
                    0
                };
                let flags_and_y = StageGpuVertex::pack_flags_and_y(flags, y);
                let alpha = if translucent { 0.78 } else { 1.0 };
                let same_above = voxel_map
                    .get(&(x, y + 1, z))
                    .and_then(|&np| parsed_palette.get(np).and_then(Option::as_ref))
                    .is_some_and(|ne| ne.base_name == entry.base_name);
                let top_y = if same_above { 1.0 } else { 0.875 };
                let from = [0.0, 0.0, 0.0];
                let to = [1.0, top_y, 1.0];

                let target = if translucent {
                    &mut translucent_verts
                } else {
                    &mut opaque_verts
                };

                for dir in Direction::ALL {
                    let (dx, dy, dz) = direction_offset(dir);
                    if let Some(&np) = voxel_map.get(&(x + dx, y + dy, z + dz))
                        && let Some(nbr) = parsed_palette.get(np).and_then(Option::as_ref)
                    {
                        let is_vertical = matches!(dir, Direction::Up | Direction::Down);
                        if is_vertical {
                            // Cull internal same-fluid horizontal sheets, keep solid-capped floor
                            // boundaries intact when slicing Y layers in the Blueprint Studio.
                            if nbr.base_name == entry.base_name {
                                continue;
                            }
                        } else if nbr.base_name == entry.base_name || nbr.is_opaque_full_cube {
                            continue;
                        }
                    }
                    emit_stage_box_face(
                        origin,
                        from,
                        to,
                        dir,
                        layer,
                        [tint[0], tint[1], tint[2], alpha],
                        flags_and_y,
                        material_hash,
                        target,
                    );
                }
            }
            continue;
        }

        // B. Real Horizon 26.3 baked block models
        let models = render_assets
            .model_catalog
            .collect(state_id, BlockPos::new(x, y, z))
            .unwrap_or_default();

        let has_model_faces = models.iter().any(|(_, m)| !m.faces.is_empty());

        if has_model_faces {
            let block_emissive = is_emissive_block(&entry.base_name, &entry.props)
                || tables
                    .facts(state_id)
                    .is_some_and(|f| f.emissive || f.emission >= 10);
            let block_offset = tables
                .offset(state_id, x, z)
                .map(|[ox, oy, oz]| Vec3::new(ox as f32, oy as f32, oz as f32))
                .unwrap_or(Vec3::ZERO);
            let base_pos = origin + block_offset;
            let self_glass_like = is_glass_like(&entry.base_name);

            for (_, model) in &models {
                for face in &model.faces {
                    if let Some(cull_dir) = face.quad.cull {
                        let (dx, dy, dz) = direction_offset(cull_dir);
                        if let Some(&np) = voxel_map.get(&(x + dx, y + dy, z + dz))
                            && let Some(nbr) = parsed_palette.get(np).and_then(Option::as_ref)
                        {
                            let cull_same_glass = (face.translucent || self_glass_like)
                                && nbr.base_name == entry.base_name;
                            let is_vertical = matches!(cull_dir, Direction::Up | Direction::Down);
                            if is_vertical {
                                // Keep opaque Up/Down caps un-culled so GPU Y-layer slicing
                                // (`UpTo` / `Single` / `Ghost Y-1`) never exposes hollow tops or
                                // undersides without CPU re-meshing. Still cull internal stacked
                                // glass faces so translucent glass stays crystal-clear in `All`.
                                if cull_same_glass {
                                    continue;
                                }
                            } else if nbr.is_opaque_full_cube || cull_same_glass {
                                continue;
                            }
                        }
                    }

                    let mut tint = if face.quad.tint_index >= 0 {
                        tint_rgb(tables.tint_source(state_id, face.quad.tint_index))
                    } else {
                        [1.0, 1.0, 1.0]
                    };
                    if let Some(argb) = face.quad.color {
                        let cr = f32::from(((argb >> 16) & 0xFF) as u8) / 255.0;
                        let cg = f32::from(((argb >> 8) & 0xFF) as u8) / 255.0;
                        let cb = f32::from((argb & 0xFF) as u8) / 255.0;
                        tint[0] *= cr;
                        tint[1] *= cg;
                        tint[2] *= cb;
                    }

                    let mut flags = 0u32;
                    if block_emissive || face.quad.light_emission >= 8 {
                        flags |= FLAG_EMISSIVE;
                    }
                    if !face.quad.shade {
                        flags |= FLAG_UNSHADED;
                    }
                    let flags_and_y = StageGpuVertex::pack_flags_and_y(flags, y);

                    let normal = quad_normal_from_positions(
                        &face.quad.positions,
                        face.quad.shade_direction_override.unwrap_or(face.quad.facing),
                    )
                    .to_array();

                    let target = if face.translucent {
                        &mut translucent_verts
                    } else {
                        &mut opaque_verts
                    };

                    for i in 0..4 {
                        let local = face.quad.positions[i];
                        let world = [
                            base_pos.x + local[0],
                            base_pos.y + local[1],
                            base_pos.z + local[2],
                        ];
                        let raw_uv = face.quad.uv[i];
                        let uv = [
                            if raw_uv[0].is_finite() { raw_uv[0] } else { 0.0 },
                            if raw_uv[1].is_finite() { raw_uv[1] } else { 0.0 },
                        ];
                        target.push(StageGpuVertex {
                            pos: world,
                            normal,
                            uv,
                            color: [tint[0], tint[1], tint[2], 1.0],
                            layer: face.layer,
                            flags_and_y,
                            material_hash,
                        });
                    }
                }
            }
            continue;
        }

        // C. Block-entity-only blocks (chests, signs, banners, beds, shulker boxes, heads/skulls)
        if let Some(particle_layer) = render_assets.model_catalog.particle(state_id) {
            let tint = tint_rgb(tables.tint_source(state_id, 0));
            let flags = if is_emissive_block(&entry.base_name, &entry.props) {
                FLAG_EMISSIVE
            } else {
                0
            };
            let flags_and_y = StageGpuVertex::pack_flags_and_y(flags, y);
            let boxes = synthetic_block_entity_boxes(&entry.base_name, &entry.props);
            for (from, to) in boxes {
                for dir in Direction::ALL {
                    emit_stage_box_face(
                        origin,
                        from,
                        to,
                        dir,
                        particle_layer,
                        [tint[0], tint[1], tint[2], 1.0],
                        flags_and_y,
                        material_hash,
                        &mut opaque_verts,
                    );
                }
            }
        }
    }

    if min_y > max_y {
        min_y = 0;
        max_y = 0;
    }

    SubChunkCpuMesh {
        opaque_verts,
        translucent_verts,
        block_count,
        min_y,
        max_y,
    }
}

/// Packs finite 4-vertex quads from `verts` into little-endian bytes and returns the quad count.
fn pack_stage_vertices(verts: &[StageGpuVertex], out: &mut Vec<u8>) -> usize {
    out.clear();
    let max_quads = verts.len() / 4;
    if max_quads == 0 {
        return 0;
    }
    out.reserve(max_quads * 4 * STAGE_VERTEX_STRIDE_BYTES);

    let mut quad_count = 0usize;
    for chunk in verts.chunks_exact(4) {
        if !chunk
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite())
        {
            continue;
        }
        for &v in chunk {
            v.push_le_bytes(out);
        }
        quad_count += 1;
    }
    quad_count
}

fn upload_subchunk_buffers(
    device: &wgpu::Device,
    mesh: &SubChunkCpuMesh,
    scratch: &mut Vec<u8>,
) -> SubChunkGpuBuffers {
    let opaque_quad_count = pack_stage_vertices(&mesh.opaque_verts, scratch);
    let opaque_vertex_buf = if opaque_quad_count > 0 {
        Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("studio_schematic_stage_subchunk_opaque"),
                contents: scratch,
                usage: wgpu::BufferUsages::VERTEX,
            }),
        )
    } else {
        None
    };

    let translucent_quad_count = pack_stage_vertices(&mesh.translucent_verts, scratch);
    let translucent_vertex_buf = if translucent_quad_count > 0 {
        Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("studio_schematic_stage_subchunk_translucent"),
                contents: scratch,
                usage: wgpu::BufferUsages::VERTEX,
            }),
        )
    } else {
        None
    };

    SubChunkGpuBuffers {
        opaque_vertex_buf,
        opaque_quad_count,
        translucent_vertex_buf,
        translucent_quad_count,
        block_count: mesh.block_count,
        min_y: mesh.min_y,
        max_y: mesh.max_y,
    }
}

// ============================================================================
// Resizable Full-Viewport GPU Stage Pass
// ============================================================================

/// Resizable, full-viewport GPU **Schematic & Blueprint Studio Stage** renderer sharing Horizon's
/// `wgpu::Device` and live GPU block sprite texture arrays.
pub struct SchematicStagePass {
    width: u32,
    height: u32,
    _color_tex: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    tex_id: egui::TextureId,

    bind_group_layout: wgpu::BindGroupLayout,
    nearest_sampler: wgpu::Sampler,
    uniform_buffer: wgpu::Buffer,
    _fallback_sprite_tex: wgpu::Texture,
    fallback_sprite_view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    sprite_split: u32,
    sprite_array_count: u32,
    sprite_views_generation: u64,

    bg_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    ghost_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    wire_depth_pipeline: wgpu::RenderPipeline,
    wire_ontop_pipeline: wgpu::RenderPipeline,

    index_buf: wgpu::Buffer,
    index_quad_cap: usize,
    wire_vertex_buf: wgpu::Buffer,
    wire_vertex_buf_cap: u64,

    subchunks: BTreeMap<[i32; 3], SubChunkGpuBuffers>,

    scratch_vertex_bytes: Vec<u8>,
    scratch_wire_verts: Vec<WireGpuVertex>,
    scratch_wire_bytes: Vec<u8>,
    scratch_translucent_order: Vec<([i32; 3], f32)>,
}

impl SchematicStagePass {
    /// Initializes the GPU Schematic Stage pass at `640×480` and registers a persistent
    /// `egui::TextureId` that stays valid across all subsequent [`Self::ensure_size`] calls.
    pub fn new(
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        block_sprite_views: &[wgpu::TextureView],
        _block_sprite_sampler: &wgpu::Sampler,
        sprite_split: u32,
        sprite_views_generation: u64,
    ) -> Self {
        let width = DEFAULT_STAGE_WIDTH;
        let height = DEFAULT_STAGE_HEIGHT;
        let (color_tex, color_view) = create_stage_color_target(device, width, height);
        let (depth_tex, depth_view) =
            create_depth_target(device, width, height, "studio_schematic_stage_depth");
        let tex_id =
            egui_renderer.register_native_texture(device, &color_view, wgpu::FilterMode::Linear);

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("studio_schematic_stage_nearest_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_schematic_stage_uniforms"),
            size: STAGE_UNIFORM_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let (fallback_sprite_tex, fallback_sprite_view) = create_fallback_sprite_array(device);
        let bind_group_layout = create_bind_group_layout(device);

        let split = sprite_split.max(1);
        let array_count = block_sprite_views.len().clamp(1, MAX_SPRITE_ARRAYS) as u32;
        let bind_group = create_sprite_bind_group(
            device,
            &bind_group_layout,
            &uniform_buffer,
            block_sprite_views,
            &fallback_sprite_view,
            &nearest_sampler,
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio_schematic_stage_shader"),
            source: wgpu::ShaderSource::Wgsl(SCHEMATIC_STAGE_WGSL.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("studio_schematic_stage_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let bg_pipeline = create_stage_backdrop_pipeline(device, &pipeline_layout, &shader);
        let grid_pipeline = create_stage_grid_pipeline(device, &pipeline_layout, &shader);
        let opaque_pipeline = create_stage_opaque_pipeline(device, &pipeline_layout, &shader);
        let ghost_pipeline = create_stage_ghost_pipeline(device, &pipeline_layout, &shader);
        let translucent_pipeline =
            create_stage_translucent_pipeline(device, &pipeline_layout, &shader);
        let wire_depth_pipeline =
            create_stage_wire_pipeline(device, &pipeline_layout, &shader, false);
        let wire_ontop_pipeline =
            create_stage_wire_pipeline(device, &pipeline_layout, &shader, true);

        let index_buf = create_quad_index_buffer(device, INITIAL_INDEX_QUAD_CAP);
        let wire_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_schematic_stage_wire_verts"),
            size: INITIAL_WIRE_BUF_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            width,
            height,
            _color_tex: color_tex,
            color_view,
            _depth_tex: depth_tex,
            depth_view,
            tex_id,
            bind_group_layout,
            nearest_sampler,
            uniform_buffer,
            _fallback_sprite_tex: fallback_sprite_tex,
            fallback_sprite_view,
            bind_group,
            sprite_split: split,
            sprite_array_count: array_count,
            sprite_views_generation,
            bg_pipeline,
            grid_pipeline,
            opaque_pipeline,
            ghost_pipeline,
            translucent_pipeline,
            wire_depth_pipeline,
            wire_ontop_pipeline,
            index_buf,
            index_quad_cap: INITIAL_INDEX_QUAD_CAP,
            wire_vertex_buf,
            wire_vertex_buf_cap: INITIAL_WIRE_BUF_BYTES,
            subchunks: BTreeMap::new(),
            scratch_vertex_bytes: Vec::with_capacity(STAGE_VERTEX_STRIDE_BYTES * 2048),
            scratch_wire_verts: Vec::with_capacity(24 * 16),
            scratch_wire_bytes: Vec::with_capacity(INITIAL_WIRE_BUF_BYTES as usize),
            scratch_translucent_order: Vec::new(),
        }
    }

    /// Returns the persistent `egui::TextureId` displaying the stage render target.
    #[inline]
    pub fn texture_id(&self) -> egui::TextureId {
        self.tex_id
    }

    /// Returns the current stage render target resolution `[width, height]`.
    #[inline]
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    /// Resizes the offscreen color and depth render targets when clamped `(width, height)` differs
    /// from the current size, updating the existing [`egui::TextureId`] in place.
    pub fn ensure_size(
        &mut self,
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        width: u32,
        height: u32,
    ) {
        let [clamped_w, clamped_h] = clamp_stage_size(width, height);
        if clamped_w == self.width && clamped_h == self.height {
            return;
        }
        let (color_tex, color_view) = create_stage_color_target(device, clamped_w, clamped_h);
        let (depth_tex, depth_view) =
            create_depth_target(device, clamped_w, clamped_h, "studio_schematic_stage_depth");

        egui_renderer.update_egui_texture_from_wgpu_texture(
            device,
            &color_view,
            wgpu::FilterMode::Linear,
            self.tex_id,
        );

        self.width = clamped_w;
        self.height = clamped_h;
        self._color_tex = color_tex;
        self.color_view = color_view;
        self._depth_tex = depth_tex;
        self.depth_view = depth_view;
    }

    /// Rebuilds the block-sprite bind group whenever Horizon reloads resource packs or reallocates
    /// block sprite texture arrays.
    pub fn sync_sprite_views(
        &mut self,
        device: &wgpu::Device,
        block_sprite_views: &[wgpu::TextureView],
        _block_sprite_sampler: &wgpu::Sampler,
        sprite_split: u32,
        sprite_views_generation: u64,
    ) {
        let split = sprite_split.max(1);
        let array_count = block_sprite_views.len().clamp(1, MAX_SPRITE_ARRAYS) as u32;
        if self.sprite_views_generation == sprite_views_generation
            && self.sprite_split == split
            && self.sprite_array_count == array_count
        {
            return;
        }
        self.sprite_split = split;
        self.sprite_array_count = array_count;
        self.sprite_views_generation = sprite_views_generation;
        self.bind_group = create_sprite_bind_group(
            device,
            &self.bind_group_layout,
            &self.uniform_buffer,
            block_sprite_views,
            &self.fallback_sprite_view,
            &self.nearest_sampler,
        );
    }

    /// Rebuilds all `16×16×16` sub-chunk GPU vertex buffers from scratch for `schem`.
    pub fn rebuild_all(
        &mut self,
        device: &wgpu::Device,
        schem: &Schematic,
        registry: &BlockRegistry,
        render_assets: &RenderAssets,
        tables: &MeshTables,
    ) {
        self.subchunks.clear();

        let (parsed_palette, material_hashes) = parse_stage_palette(schem, registry, tables);

        let mut voxel_map: HashMap<(i32, i32, i32), usize> =
            HashMap::with_capacity(schem.voxels.len());
        for &[x, y, z, pid] in &schem.voxels {
            let pos = (i32::from(x), i32::from(y), i32::from(z));
            let pidx = usize::from(pid);
            if parsed_palette.get(pidx).and_then(Option::as_ref).is_some() {
                voxel_map.insert(pos, pidx);
            } else {
                voxel_map.remove(&pos);
            }
        }

        if voxel_map.is_empty() {
            return;
        }

        let mut per_chunk: BTreeMap<[i32; 3], Vec<((i32, i32, i32), usize)>> = BTreeMap::new();
        for (&pos, &pidx) in &voxel_map {
            let sc = voxel_to_subchunk(pos.0, pos.1, pos.2);
            per_chunk.entry(sc).or_default().push((pos, pidx));
        }

        let mut connected_cache: HashMap<(usize, u8), BlockStateId> = HashMap::new();
        let mut max_quads = 0usize;

        for (sc, mut chunk_voxels) in per_chunk {
            let cpu_mesh = mesh_subchunk_voxels(
                &mut chunk_voxels,
                &voxel_map,
                &parsed_palette,
                &material_hashes,
                registry,
                render_assets,
                tables,
                &mut connected_cache,
            );
            let gpu_bufs =
                upload_subchunk_buffers(device, &cpu_mesh, &mut self.scratch_vertex_bytes);
            max_quads = max_quads.max(gpu_bufs.max_quad_count());
            self.subchunks.insert(sc, gpu_bufs);
        }

        self.ensure_index_capacity(device, max_quads);
    }

    /// Incrementally re-meshes and re-uploads ONLY the requested `16×16×16` `dirty_chunks`.
    ///
    /// Neighbor voxels within a 1-block halo across sub-chunk borders are read from `schem` so
    /// hidden-face culling and fence/wall/pane/bars auto-connections stay 100% seamless.
    pub fn rebuild_dirty_subchunks(
        &mut self,
        device: &wgpu::Device,
        schem: &Schematic,
        dirty_chunks: &[[i32; 3]],
        registry: &BlockRegistry,
        render_assets: &RenderAssets,
        tables: &MeshTables,
    ) {
        if dirty_chunks.is_empty() {
            return;
        }

        let dirty_set: BTreeSet<[i32; 3]> = dirty_chunks.iter().copied().collect();
        let mut halo_min = [i32::MAX; 3];
        let mut halo_max = [i32::MIN; 3];
        for &[cx, cy, cz] in &dirty_set {
            halo_min[0] = halo_min[0].min(cx * SUBCHUNK_SIZE - 1);
            halo_min[1] = halo_min[1].min(cy * SUBCHUNK_SIZE - 1);
            halo_min[2] = halo_min[2].min(cz * SUBCHUNK_SIZE - 1);
            halo_max[0] = halo_max[0].max((cx + 1) * SUBCHUNK_SIZE);
            halo_max[1] = halo_max[1].max((cy + 1) * SUBCHUNK_SIZE);
            halo_max[2] = halo_max[2].max((cz + 1) * SUBCHUNK_SIZE);
        }

        let (parsed_palette, material_hashes) = parse_stage_palette(schem, registry, tables);

        let mut voxel_map: HashMap<(i32, i32, i32), usize> = HashMap::new();
        for &[x, y, z, pid] in &schem.voxels {
            let (xi, yi, zi) = (i32::from(x), i32::from(y), i32::from(z));
            if !(halo_min[0]..=halo_max[0]).contains(&xi)
                || !(halo_min[1]..=halo_max[1]).contains(&yi)
                || !(halo_min[2]..=halo_max[2]).contains(&zi)
            {
                continue;
            }
            if !voxel_in_any_dirty_halo(xi, yi, zi, &dirty_set) {
                continue;
            }
            let pidx = usize::from(pid);
            if parsed_palette.get(pidx).and_then(Option::as_ref).is_some() {
                voxel_map.insert((xi, yi, zi), pidx);
            } else {
                voxel_map.remove(&(xi, yi, zi));
            }
        }

        let mut per_chunk: BTreeMap<[i32; 3], Vec<((i32, i32, i32), usize)>> = BTreeMap::new();
        for (&pos, &pidx) in &voxel_map {
            let sc = voxel_to_subchunk(pos.0, pos.1, pos.2);
            if dirty_set.contains(&sc) {
                per_chunk.entry(sc).or_default().push((pos, pidx));
            }
        }

        let mut connected_cache: HashMap<(usize, u8), BlockStateId> = HashMap::new();
        let mut max_quads = 0usize;

        for sc in dirty_set {
            let Some(mut chunk_voxels) = per_chunk.remove(&sc) else {
                self.subchunks.remove(&sc);
                continue;
            };
            let cpu_mesh = mesh_subchunk_voxels(
                &mut chunk_voxels,
                &voxel_map,
                &parsed_palette,
                &material_hashes,
                registry,
                render_assets,
                tables,
                &mut connected_cache,
            );
            if cpu_mesh.block_count == 0 {
                self.subchunks.remove(&sc);
            } else {
                let gpu_bufs =
                    upload_subchunk_buffers(device, &cpu_mesh, &mut self.scratch_vertex_bytes);
                max_quads = max_quads.max(gpu_bufs.max_quad_count());
                self.subchunks.insert(sc, gpu_bufs);
            }
        }

        self.ensure_index_capacity(device, max_quads);
    }

    /// Drops all uploaded sub-chunk GPU vertex buffers.
    pub fn clear_geometry(&mut self) {
        self.subchunks.clear();
    }

    /// Returns `(total_blocks, total_triangles)` across all currently uploaded sub-chunks.
    pub fn stats(&self) -> (usize, usize) {
        let mut total_blocks = 0usize;
        let mut total_triangles = 0usize;
        for sc in self.subchunks.values() {
            total_blocks += sc.block_count;
            total_triangles += sc.triangle_count();
        }
        (total_blocks, total_triangles)
    }

    /// Returns the number of currently populated `16×16×16` GPU sub-chunks.
    #[inline]
    pub fn subchunk_count(&self) -> usize {
        self.subchunks.len()
    }

    fn ensure_index_capacity(&mut self, device: &wgpu::Device, needed_quads: usize) {
        if needed_quads > self.index_quad_cap {
            let new_cap = needed_quads
                .next_power_of_two()
                .max(INITIAL_INDEX_QUAD_CAP);
            self.index_buf = create_quad_index_buffer(device, new_cap);
            self.index_quad_cap = new_cap;
        }
    }

    /// Executes all six render passes into the stage offscreen target.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        params: &SchematicStageRenderParams,
    ) {
        let aspect = self.width as f32 / self.height.max(1) as f32;
        let (eye, _view, view_proj) = compute_stage_camera(
            params.target,
            params.yaw,
            params.pitch,
            params.distance,
            params.fov_deg,
            aspect,
        );

        let safe_target = if params.target.is_finite() {
            params.target
        } else {
            Vec3::ZERO
        };
        let pulse_time_s = if params.pulse_time_s.is_finite() {
            params.pulse_time_s
        } else {
            0.0
        };

        // Camera-relative warm key / cool fill studio lighting rig matching SchematicPreviewPass.
        let cam_to_eye = (eye - safe_target).normalize_or(Vec3::Z);
        let cam_right = Vec3::Y.cross(cam_to_eye).normalize_or(Vec3::X);
        let cam_up = cam_to_eye.cross(cam_right).normalize_or(Vec3::Y);
        let key_dir = (cam_right * 0.48 + cam_up * 0.78 + cam_to_eye * 0.62).normalize_or(Vec3::Y);
        let fill_dir =
            (-cam_right * 0.65 + cam_up * 0.35 - cam_to_eye * 0.45).normalize_or(Vec3::Y);

        let draw_blocks = params.layer_mode == StageLayerMode::All || params.active_layer_y >= 0;
        let active_layer_u = params.active_layer_y.max(0) as u32;
        let draw_ghost = params.layer_mode == StageLayerMode::Single
            && params.ghost_below
            && params.active_layer_y > 0;

        let (subarea_enabled, subarea_min, subarea_max) = match params.subarea_bounds {
            Some((a, b)) => (
                1u32,
                [
                    a[0].min(b[0]) as f32,
                    a[1].min(b[1]) as f32,
                    a[2].min(b[2]) as f32,
                    0.0,
                ],
                [
                    a[0].max(b[0]) as f32,
                    a[1].max(b[1]) as f32,
                    a[2].max(b[2]) as f32,
                    0.0,
                ],
            ),
            None => (0u32, [0.0; 4], [0.0; 4]),
        };

        let uniforms = SchematicStageUniforms {
            view_proj: view_proj.to_cols_array(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            grid_focus: [safe_target.x, safe_target.y, safe_target.z, pulse_time_s],
            key_dir: [key_dir.x, key_dir.y, key_dir.z, 0.0],
            fill_dir: [fill_dir.x, fill_dir.y, fill_dir.z, 0.0],
            sprite_and_layer: [
                self.sprite_split,
                params.layer_mode.as_u32(),
                active_layer_u,
                u32::from(draw_ghost),
            ],
            highlight_params: [params.highlight_material_hash, subarea_enabled, 0, 0],
            subarea_min,
            subarea_max,
        };
        queue.write_buffer(&self.uniform_buffer, 0, &uniforms.to_le_bytes());

        // Pack Pass 5 wireframe overlays (depth-tested first, always-on-top second).
        self.scratch_wire_verts.clear();
        for b in &params.overlay_boxes {
            if !b.on_top {
                append_overlay_box_wire_vertices(b, &mut self.scratch_wire_verts);
            }
        }
        let depth_wire_vert_count = self.scratch_wire_verts.len() as u32;
        for b in &params.overlay_boxes {
            if b.on_top {
                append_overlay_box_wire_vertices(b, &mut self.scratch_wire_verts);
            }
        }
        let total_wire_vert_count = self.scratch_wire_verts.len() as u32;
        let ontop_wire_vert_count = total_wire_vert_count - depth_wire_vert_count;

        if total_wire_vert_count > 0 {
            self.scratch_wire_bytes.clear();
            self.scratch_wire_bytes
                .reserve(self.scratch_wire_verts.len() * WIRE_VERTEX_STRIDE_BYTES);
            for &v in &self.scratch_wire_verts {
                v.push_le_bytes(&mut self.scratch_wire_bytes);
            }
            let needed = self.scratch_wire_bytes.len() as u64;
            if needed > self.wire_vertex_buf_cap {
                let new_cap = needed.next_power_of_two().max(INITIAL_WIRE_BUF_BYTES);
                self.wire_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_schematic_stage_wire_verts"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.wire_vertex_buf_cap = new_cap;
            }
            queue.write_buffer(&self.wire_vertex_buf, 0, &self.scratch_wire_bytes);
        }

        // Order translucent sub-chunks back-to-front relative to camera eye.
        self.scratch_translucent_order.clear();
        if draw_blocks {
            for (&sc_key, sc) in &self.subchunks {
                if sc.translucent_quad_count == 0 || sc.translucent_vertex_buf.is_none() {
                    continue;
                }
                if !subchunk_visible_for_layer(sc, params.layer_mode, params.active_layer_y) {
                    continue;
                }
                let center = Vec3::new(
                    (sc_key[0] * SUBCHUNK_SIZE) as f32 + 8.0,
                    (sc_key[1] * SUBCHUNK_SIZE) as f32 + 8.0,
                    (sc_key[2] * SUBCHUNK_SIZE) as f32 + 8.0,
                );
                let dist_sq = (center - eye).length_squared();
                self.scratch_translucent_order.push((sc_key, dist_sq));
            }
            self.scratch_translucent_order
                .sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("studio_schematic_stage_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_schematic_stage_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 21.0 / 255.0,
                            g: 23.0 / 255.0,
                            b: 28.0 / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Pass 0 — Dark Studio Backdrop
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);

            // Pass 1 — Infinite Anti-Aliased Studio Floor Grid (y = -0.002)
            pass.set_pipeline(&self.grid_pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..6, 0..1);

            // Pass 2 — Opaque & Cutout Blocks
            if draw_blocks && !self.subchunks.is_empty() {
                pass.set_pipeline(&self.opaque_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                for sc in self.subchunks.values() {
                    if sc.opaque_quad_count == 0
                        || !subchunk_visible_for_layer(sc, params.layer_mode, params.active_layer_y)
                    {
                        continue;
                    }
                    if let Some(buf) = &sc.opaque_vertex_buf {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        pass.draw_indexed(0..(sc.opaque_quad_count * 6) as u32, 0, 0..1);
                    }
                }
            }

            // Pass 3 — Blueprint Ghost Y - 1
            if draw_ghost && !self.subchunks.is_empty() {
                let ghost_y = params.active_layer_y - 1;
                pass.set_pipeline(&self.ghost_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                for sc in self.subchunks.values() {
                    if !(sc.min_y..=sc.max_y).contains(&ghost_y) {
                        continue;
                    }
                    if sc.opaque_quad_count > 0
                        && let Some(buf) = &sc.opaque_vertex_buf
                    {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        pass.draw_indexed(0..(sc.opaque_quad_count * 6) as u32, 0, 0..1);
                    }
                    if sc.translucent_quad_count > 0
                        && let Some(buf) = &sc.translucent_vertex_buf
                    {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        pass.draw_indexed(0..(sc.translucent_quad_count * 6) as u32, 0, 0..1);
                    }
                }
            }

            // Pass 4 — Translucent Blocks (sorted back-to-front per sub-chunk)
            if !self.scratch_translucent_order.is_empty() {
                pass.set_pipeline(&self.translucent_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                for &(sc_key, _) in &self.scratch_translucent_order {
                    if let Some(sc) = self.subchunks.get(&sc_key)
                        && let Some(buf) = &sc.translucent_vertex_buf
                    {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        pass.draw_indexed(0..(sc.translucent_quad_count * 6) as u32, 0, 0..1);
                    }
                }
            }

            // Pass 5 — 3D Wireframe Overlays (depth-tested, then always-on-top)
            if depth_wire_vert_count > 0 {
                pass.set_pipeline(&self.wire_depth_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, self.wire_vertex_buf.slice(..));
                pass.draw(0..depth_wire_vert_count, 0..1);
            }
            if ontop_wire_vert_count > 0 {
                pass.set_pipeline(&self.wire_ontop_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, self.wire_vertex_buf.slice(..));
                pass.draw(depth_wire_vert_count..total_wire_vert_count, 0..1);
            }
        }

        queue.submit(Some(encoder.finish()));
    }
}

#[inline]
fn subchunk_visible_for_layer(
    sc: &SubChunkGpuBuffers,
    mode: StageLayerMode,
    active_layer_y: i32,
) -> bool {
    match mode {
        StageLayerMode::All => true,
        StageLayerMode::UpTo => sc.min_y <= active_layer_y,
        StageLayerMode::Single => (sc.min_y..=sc.max_y).contains(&active_layer_y),
    }
}

/// Returns `true` if integer voxel `(x, y, z)` lies inside any chunk in `dirty_set` OR within its
/// 1-voxel face/corner halo needed for neighbor culling & auto-connections.
#[inline]
fn voxel_in_any_dirty_halo(x: i32, y: i32, z: i32, dirty_set: &BTreeSet<[i32; 3]>) -> bool {
    let cx = x.div_euclid(SUBCHUNK_SIZE);
    let cy = y.div_euclid(SUBCHUNK_SIZE);
    let cz = z.div_euclid(SUBCHUNK_SIZE);
    if dirty_set.contains(&[cx, cy, cz]) {
        return true;
    }
    let lx = x.rem_euclid(SUBCHUNK_SIZE);
    let ly = y.rem_euclid(SUBCHUNK_SIZE);
    let lz = z.rem_euclid(SUBCHUNK_SIZE);

    if lx == 0 && dirty_set.contains(&[cx - 1, cy, cz]) {
        return true;
    }
    if lx == SUBCHUNK_SIZE - 1 && dirty_set.contains(&[cx + 1, cy, cz]) {
        return true;
    }
    if ly == 0 && dirty_set.contains(&[cx, cy - 1, cz]) {
        return true;
    }
    if ly == SUBCHUNK_SIZE - 1 && dirty_set.contains(&[cx, cy + 1, cz]) {
        return true;
    }
    if lz == 0 && dirty_set.contains(&[cx, cy, cz - 1]) {
        return true;
    }
    if lz == SUBCHUNK_SIZE - 1 && dirty_set.contains(&[cx, cy, cz + 1]) {
        return true;
    }
    false
}

// ============================================================================
// wgpu Render Target & Pipeline Construction
// ============================================================================

fn create_stage_color_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_schematic_stage_color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

const STAGE_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x3,
    2 => Float32x2,
    3 => Float32x4,
    4 => Uint32,
    5 => Uint32,
    6 => Uint32,
];

fn stage_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: STAGE_VERTEX_STRIDE_BYTES as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &STAGE_VERTEX_ATTRIBUTES,
    }
}

const WIRE_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x4,
];

fn wire_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: WIRE_VERTEX_STRIDE_BYTES as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &WIRE_VERTEX_ATTRIBUTES,
    }
}

fn create_stage_backdrop_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_stage_backdrop_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_backdrop"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_backdrop"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_stage_grid_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_stage_grid_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_grid"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_grid"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: Some(opaque_target_alpha_blend()),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_stage_opaque_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_stage_opaque_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_block"),
            compilation_options: Default::default(),
            buffers: &[Some(stage_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_block_opaque"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_stage_ghost_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_stage_ghost_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_block"),
            compilation_options: Default::default(),
            buffers: &[Some(stage_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_block_ghost"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: Some(opaque_target_alpha_blend()),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_stage_translucent_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_stage_translucent_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_block"),
            compilation_options: Default::default(),
            buffers: &[Some(stage_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_block_translucent"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: Some(opaque_target_alpha_blend()),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_stage_wire_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    on_top: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if on_top {
            "studio_schematic_stage_wire_ontop_pipeline"
        } else {
            "studio_schematic_stage_wire_depth_pipeline"
        }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_wire"),
            compilation_options: Default::default(),
            buffers: &[Some(wire_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_wire"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: Some(opaque_target_alpha_blend()),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(if on_top {
                wgpu::CompareFunction::Always
            } else {
                wgpu::CompareFunction::LessEqual
            }),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgsl_shader_validates_with_naga_all_flags() {
        let module = wgpu::naga::front::wgsl::parse_str(SCHEMATIC_STAGE_WGSL)
            .expect("SCHEMATIC_STAGE_WGSL must parse cleanly with Naga");
        let mut validator = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        );
        let info = validator
            .validate(&module)
            .expect("SCHEMATIC_STAGE_WGSL must pass full Naga validation");

        // Verify all 10 expected shader entry points exist and validated cleanly.
        let entry_names: Vec<&str> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
        for expected in [
            "vs_backdrop",
            "fs_backdrop",
            "vs_grid",
            "fs_grid",
            "vs_block",
            "fs_block_opaque",
            "fs_block_ghost",
            "fs_block_translucent",
            "vs_wire",
            "fs_wire",
        ] {
            assert!(
                entry_names.contains(&expected),
                "missing WGSL entry point `{expected}` in {entry_names:?}"
            );
        }
        assert_eq!(module.entry_points.len(), 10);
        for i in 0..module.entry_points.len() {
            let _ = info.get_entry_point(i);
        }

        // Verify Naga's uniform struct byte span matches our manual Rust packing byte-for-byte.
        let uniform_span = module
            .types
            .iter()
            .find_map(|(_, ty)| {
                if ty.name.as_deref() == Some("SchematicStageUniforms") {
                    match ty.inner {
                        wgpu::naga::TypeInner::Struct { span, .. } => Some(span as usize),
                        _ => None,
                    }
                } else {
                    None
                }
            })
            .expect("SchematicStageUniforms struct present in WGSL");
        assert_eq!(uniform_span, STAGE_UNIFORM_BYTES);

        // Verify all 10 resource bindings (@group(0) @binding(0..=9)) are declared.
        let mut bound_slots: BTreeSet<u32> = BTreeSet::new();
        for (_, global) in module.global_variables.iter() {
            if let Some(ref binding) = global.binding {
                assert_eq!(binding.group, 0);
                bound_slots.insert(binding.binding);
            }
        }
        assert_eq!(bound_slots, (0u32..=9u32).collect::<BTreeSet<_>>());
    }

    #[test]
    fn stage_vertex_wire_vertex_and_uniform_byte_layouts_are_exact() {
        assert_eq!(std::mem::size_of::<StageGpuVertex>(), STAGE_VERTEX_STRIDE_BYTES);
        assert_eq!(STAGE_VERTEX_STRIDE_BYTES, 60);
        assert_eq!(std::mem::size_of::<WireGpuVertex>(), WIRE_VERTEX_STRIDE_BYTES);
        assert_eq!(WIRE_VERTEX_STRIDE_BYTES, 28);
        assert_eq!(
            std::mem::size_of::<SchematicStageUniforms>(),
            STAGE_UNIFORM_BYTES
        );
        assert_eq!(STAGE_UNIFORM_BYTES, 192);
        assert_eq!(STAGE_UNIFORM_BYTES % 16, 0);

        let flags_and_y = StageGpuVertex::pack_flags_and_y(FLAG_EMISSIVE | FLAG_UNSHADED, 42);
        assert_eq!(flags_and_y & 0xFFFF, FLAG_EMISSIVE | FLAG_UNSHADED);
        assert_eq!(flags_and_y >> 16, 42);

        let mut v_bytes = Vec::new();
        let hash = base_block_hash("minecraft:lantern[hanging=true]");
        assert_ne!(hash, 0);
        StageGpuVertex {
            pos: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            color: [1.0, 0.8, 0.6, 1.0],
            layer: 77,
            flags_and_y,
            material_hash: hash,
        }
        .push_le_bytes(&mut v_bytes);
        assert_eq!(v_bytes.len(), 60);
        assert_eq!(
            u32::from_le_bytes(v_bytes[48..52].try_into().expect("4 bytes")),
            77
        );
        assert_eq!(
            u32::from_le_bytes(v_bytes[52..56].try_into().expect("4 bytes")),
            flags_and_y
        );
        assert_eq!(
            u32::from_le_bytes(v_bytes[56..60].try_into().expect("4 bytes")),
            hash
        );

        let last_stage_attr = STAGE_VERTEX_ATTRIBUTES.last().expect("stage attrs");
        assert_eq!(
            last_stage_attr.offset + last_stage_attr.format.size(),
            STAGE_VERTEX_STRIDE_BYTES as u64
        );

        let mut w_bytes = Vec::new();
        WireGpuVertex {
            pos: [4.0, 5.0, 6.0],
            color: [0.2, 0.9, 1.0, 1.0],
        }
        .push_le_bytes(&mut w_bytes);
        assert_eq!(w_bytes.len(), 28);
        let last_wire_attr = WIRE_VERTEX_ATTRIBUTES.last().expect("wire attrs");
        assert_eq!(
            last_wire_attr.offset + last_wire_attr.format.size(),
            WIRE_VERTEX_STRIDE_BYTES as u64
        );

        let uniforms = SchematicStageUniforms {
            view_proj: Mat4::IDENTITY.to_cols_array(),
            camera_pos: [3.0, 4.0, 5.0, 1.0],
            grid_focus: [1.0, 2.0, 3.0, 1.25],
            key_dir: [0.5, 0.8, 0.4, 0.0],
            fill_dir: [-0.6, 0.3, -0.5, 0.0],
            sprite_and_layer: [2048, StageLayerMode::Single.as_u32(), 7, 1],
            highlight_params: [hash, 1, 0, 0],
            subarea_min: [1.0, 0.0, 2.0, 0.0],
            subarea_max: [5.0, 4.0, 6.0, 0.0],
        };
        let u_bytes = uniforms.to_le_bytes();
        assert_eq!(u_bytes.len(), STAGE_UNIFORM_BYTES);
        assert_eq!(
            u32::from_le_bytes(u_bytes[128..132].try_into().expect("4 bytes")),
            2048
        );
        assert_eq!(
            u32::from_le_bytes(u_bytes[132..136].try_into().expect("4 bytes")),
            2
        );
        assert_eq!(
            u32::from_le_bytes(u_bytes[136..140].try_into().expect("4 bytes")),
            7
        );
        assert_eq!(
            u32::from_le_bytes(u_bytes[144..148].try_into().expect("4 bytes")),
            hash
        );
        assert_eq!(
            f32::from_le_bytes(u_bytes[160..164].try_into().expect("4 bytes")),
            1.0
        );
        assert_eq!(
            f32::from_le_bytes(u_bytes[176..180].try_into().expect("4 bytes")),
            5.0
        );
    }

    #[test]
    fn compute_stage_camera_matches_shared_convention_and_unprojection() {
        let target = Vec3::new(4.5, 2.5, 4.5);
        let yaw = 0.72f32;
        let pitch = 0.48f32;
        let distance = 18.0f32;
        let fov_deg = 45.0f32;
        let aspect = 16.0f32 / 9.0f32;

        let (eye, view, view_proj) =
            compute_stage_camera(target, yaw, pitch, distance, fov_deg, aspect);

        // Exact eye position formula shared with schematic-studio-ui
        let expected_eye = target
            + Vec3::new(
                distance * pitch.cos() * yaw.sin(),
                distance * pitch.sin(),
                distance * pitch.cos() * yaw.cos(),
            );
        assert!((eye - expected_eye).length() < 1e-5);
        assert!(((eye - target).length() - distance).abs() < 1e-4);

        // Target projects directly to NDC center (0, 0) with valid depth in (0, 1).
        let clip = view_proj * target.extend(1.0);
        assert!(clip.w > 0.0);
        let ndc = clip.truncate() / clip.w;
        assert!(ndc.x.abs() < 1e-5 && ndc.y.abs() < 1e-5);
        assert!(ndc.z > 0.0 && ndc.z < 1.0);

        // Unprojecting screen center (0, 0, 0..1) recovers a ray passing directly through target.
        let inv_vp = view_proj.inverse();
        let p_near_h = inv_vp * Vec3::new(0.0, 0.0, 0.0).extend(1.0);
        let p_far_h = inv_vp * Vec3::new(0.0, 0.0, 1.0).extend(1.0);
        let p_near = p_near_h.truncate() / p_near_h.w;
        let p_far = p_far_h.truncate() / p_far_h.w;
        let ray_dir = (p_far - p_near).normalize();
        let expected_dir = (target - eye).normalize();
        assert!(ray_dir.dot(expected_dir) > 0.99999);

        // View matrix maps target to (0, 0, -distance).
        let view_target = view.transform_point3(target);
        assert!((view_target - Vec3::new(0.0, 0.0, -distance)).length() < 1e-4);

        // Clamping behavior for extreme inputs.
        let (eye_clamped, _, _) = compute_stage_camera(target, 0.0, 3.0, 9999.0, 45.0, 0.001);
        assert!(((eye_clamped - target).length() - 400.0).abs() < 1e-3);
        let (eye_min, _, _) = compute_stage_camera(target, 0.0, -3.0, 0.01, 45.0, 1.0);
        assert!(((eye_min - target).length() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn subchunk_coordinates_and_halo_boundaries_use_euclidean_division() {
        assert_eq!(voxel_to_subchunk(0, 0, 0), [0, 0, 0]);
        assert_eq!(voxel_to_subchunk(15, 15, 15), [0, 0, 0]);
        assert_eq!(voxel_to_subchunk(16, 0, 0), [1, 0, 0]);
        assert_eq!(voxel_to_subchunk(31, 32, 48), [1, 2, 3]);
        assert_eq!(voxel_to_subchunk(-1, -16, -17), [-1, -1, -2]);

        // Interior voxel only affects its own sub-chunk.
        assert_eq!(affected_subchunks_for_voxel(8, 8, 8), vec![[0, 0, 0]]);

        // Corner border voxel (15, 0, 16) touches neighbor sub-chunks along X+, Y-, and Z-.
        let border = affected_subchunks_for_voxel(15, 0, 16);
        assert!(border.contains(&[0, 0, 1]));
        assert!(border.contains(&[1, 0, 1]));
        assert!(border.contains(&[0, -1, 1]));
        assert!(border.contains(&[0, 0, 0]));

        // Halo test verifies 1-voxel neighbor visibility across sub-chunk boundary.
        let dirty: BTreeSet<[i32; 3]> = [[1, 0, 0]].into_iter().collect();
        assert!(voxel_in_any_dirty_halo(16, 5, 5, &dirty)); // inside [1, 0, 0]
        assert!(voxel_in_any_dirty_halo(15, 5, 5, &dirty)); // west halo in [0, 0, 0]
        assert!(voxel_in_any_dirty_halo(32, 5, 5, &dirty)); // east halo in [2, 0, 0]
        assert!(!voxel_in_any_dirty_halo(14, 5, 5, &dirty)); // 2 blocks away
    }

    #[test]
    fn overlay_box_generates_24_wire_vertices_for_12_unique_edges() {
        let overlay = StageOverlayBox {
            min: Vec3::new(2.0, 1.0, 3.0),
            max: Vec3::new(5.0, 4.0, 7.0),
            color: [0.25, 0.88, 1.0, 0.95],
            on_top: true,
        };
        let mut verts = Vec::new();
        append_overlay_box_wire_vertices(&overlay, &mut verts);
        assert_eq!(verts.len(), 24);

        // Every vertex carries the box color and sits strictly on one of the 8 corners.
        for v in &verts {
            assert_eq!(v.color, overlay.color);
            assert!(v.pos[0] == 2.0 || v.pos[0] == 5.0);
            assert!(v.pos[1] == 1.0 || v.pos[1] == 4.0);
            assert!(v.pos[2] == 3.0 || v.pos[2] == 7.0);
        }

        // Every edge moves along exactly 1 axis with the expected box length.
        let mut dx_edges = 0usize;
        let mut dy_edges = 0usize;
        let mut dz_edges = 0usize;
        for edge in verts.chunks_exact(2) {
            let delta = (Vec3::from_array(edge[1].pos) - Vec3::from_array(edge[0].pos)).abs();
            let non_zero_axes = usize::from(delta.x > 0.0)
                + usize::from(delta.y > 0.0)
                + usize::from(delta.z > 0.0);
            assert_eq!(non_zero_axes, 1, "edge must be axis-aligned: {edge:?}");
            if delta.x > 0.0 {
                assert!((delta.x - 3.0).abs() < 1e-6);
                dx_edges += 1;
            } else if delta.y > 0.0 {
                assert!((delta.y - 3.0).abs() < 1e-6);
                dy_edges += 1;
            } else {
                assert!((delta.z - 4.0).abs() < 1e-6);
                dz_edges += 1;
            }
        }
        assert_eq!((dx_edges, dy_edges, dz_edges), (4, 4, 4));

        // Non-finite overlay box is safely ignored.
        let mut bad = Vec::new();
        append_overlay_box_wire_vertices(
            &StageOverlayBox {
                min: Vec3::new(f32::NAN, 0.0, 0.0),
                max: Vec3::ONE,
                color: [1.0; 4],
                on_top: false,
            },
            &mut bad,
        );
        assert!(bad.is_empty());

        // Reversed (min > max) overlay box normalizes identically to ordered bounds.
        let mut swapped = Vec::new();
        append_overlay_box_wire_vertices(
            &StageOverlayBox {
                min: overlay.max,
                max: overlay.min,
                color: overlay.color,
                on_top: false,
            },
            &mut swapped,
        );
        assert_eq!(swapped, verts);
    }

    #[test]
    fn pack_stage_vertices_filters_non_finite_quads_and_preserves_fields() {
        let hash = base_block_hash("minecraft:stone_bricks");
        let flags_and_y = StageGpuVertex::pack_flags_and_y(FLAG_EMISSIVE, 11);
        let good = StageGpuVertex {
            pos: [1.0, 11.0, 2.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.5, 0.5],
            color: [1.0, 1.0, 1.0, 1.0],
            layer: 19,
            flags_and_y,
            material_hash: hash,
        };
        let bad = StageGpuVertex {
            pos: [f32::INFINITY, 0.0, 0.0],
            ..good
        };
        let verts = vec![good, good, good, good, bad, good, good, good];
        let mut out = Vec::new();
        let quad_count = pack_stage_vertices(&verts, &mut out);
        assert_eq!(quad_count, 1);
        assert_eq!(out.len(), 4 * STAGE_VERTEX_STRIDE_BYTES);
        assert_eq!(
            u32::from_le_bytes(out[52..56].try_into().expect("4 bytes")),
            flags_and_y
        );
        assert_eq!(
            u32::from_le_bytes(out[56..60].try_into().expect("4 bytes")),
            hash
        );
    }

    #[test]
    fn subchunk_layer_visibility_culls_disjoint_y_ranges() {
        let sc = SubChunkGpuBuffers {
            opaque_vertex_buf: None,
            opaque_quad_count: 6,
            translucent_vertex_buf: None,
            translucent_quad_count: 0,
            block_count: 1,
            min_y: 16,
            max_y: 31,
        };
        assert_eq!(sc.triangle_count(), 12);
        assert!(subchunk_visible_for_layer(&sc, StageLayerMode::All, 0));
        assert!(!subchunk_visible_for_layer(&sc, StageLayerMode::UpTo, 15));
        assert!(subchunk_visible_for_layer(&sc, StageLayerMode::UpTo, 16));
        assert!(subchunk_visible_for_layer(&sc, StageLayerMode::UpTo, 40));
        assert!(!subchunk_visible_for_layer(&sc, StageLayerMode::Single, 15));
        assert!(subchunk_visible_for_layer(&sc, StageLayerMode::Single, 16));
        assert!(subchunk_visible_for_layer(&sc, StageLayerMode::Single, 31));
        assert!(!subchunk_visible_for_layer(&sc, StageLayerMode::Single, 32));
    }

    #[test]
    fn stage_size_clamping_and_layer_mode_roundtrip() {
        assert_eq!(clamp_stage_size(0, 10), [64, 64]);
        assert_eq!(clamp_stage_size(1280, 720), [1280, 720]);
        assert_eq!(clamp_stage_size(4096, 2160), [1920, 1200]);

        for (raw, expected) in [
            (0, StageLayerMode::All),
            (1, StageLayerMode::UpTo),
            (2, StageLayerMode::Single),
            (99, StageLayerMode::All),
        ] {
            assert_eq!(StageLayerMode::from_u32(raw), expected);
            if raw <= 2 {
                assert_eq!(expected.as_u32(), raw);
            }
        }
    }
}
