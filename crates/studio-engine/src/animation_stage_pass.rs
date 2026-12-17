#![forbid(unsafe_code)]
#![allow(dead_code)]
//! Dedicated, resizable, full-viewport GPU **Animation & Fighting Moveset Stage** render pass
//! (`wgpu 30.0.1` + `egui_wgpu 0.38`).
//!
//! Renders skinned Minecraft humanoids (`SkinAtlas`), live posed Minecraft 26.3 mobs
//! (`entity_atlas_texture`), custom `.bbmodel` rigs (`CustomRgba` cached by key), and live
//! fighting/rigging 3D wireframes on Horizon's shared `wgpu::Device`:
//! - Exact shared world convention matching `studio-editor`'s 3D bone picker 1:1:
//!   character stands upright at `(0, 0, 0)` facing `+Z`, floor at `y = 0.0`, Test Dummy in front
//!   around `(0, 0, 1.35)` facing `-Z`.
//! - Four-pass studio pipeline:
//!   - Pass 0: Blender/Studio matte dark vignette backdrop (`#15171C` edge -> `#20242C` center)
//!   - Pass 1: Infinite anti-aliased `fwidth()` floor grid (`y = -0.002`) with 1-block minor lines,
//!     4-block major lines, subtle red X / blue Z axes, and smooth radial distance fade
//!   - Pass 2: Hardware-depth lit entity / rig / mob / prop meshes with per-batch `model_matrix`,
//!     `tint`, and `emissive_flash` hit-flash lift via dynamic uniform offsets
//!   - Pass 3: Depth-tested and always-on-top 3D wireframes (skeleton bones, joint octahedra,
//!     active Hitbox/Hurtbox/Guard OBB cages, Root Impulse arrows, and pulsing cyan Cancel Window
//!     ground ring)

use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::ops::Range;

/// Initial offscreen animation stage width in pixels.
pub const DEFAULT_ANIM_STAGE_WIDTH: u32 = 640;
/// Initial offscreen animation stage height in pixels.
pub const DEFAULT_ANIM_STAGE_HEIGHT: u32 = 480;
/// Minimum clamped stage width or height in pixels.
pub const MIN_ANIM_STAGE_DIM: u32 = 64;
/// Maximum clamped stage width in pixels.
pub const MAX_ANIM_STAGE_WIDTH: u32 = 1920;
/// Maximum clamped stage height in pixels.
pub const MAX_ANIM_STAGE_HEIGHT: u32 = 1200;

/// `egui_wgpu::Renderer::register_native_texture` expects gamma-encoded `Rgba8Unorm` textures.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Hardware 32-bit floating-point depth buffer format.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// `AnimStageVertex` packed byte stride: `pos(12) + normal(12) + uv(8) + color(16) = 48` bytes.
pub const ANIM_STAGE_VERTEX_STRIDE_BYTES: usize = 48;
/// `AnimWireVertex` packed byte stride: `pos(12) + color(16) = 28` bytes.
pub const ANIM_WIRE_VERTEX_STRIDE_BYTES: usize = 28;
/// `AnimStageUniforms` packed byte size: `2 × mat4x4(128) + 6 × vec4<f32>(96) = 224` bytes.
pub const ANIM_STAGE_UNIFORM_BYTES: usize = 224;

/// Initial number of dynamic uniform slots (1 frame slot + up to 31 per-batch mesh slots).
const INITIAL_UNIFORM_SLOTS: usize = 32;
/// Initial reusable GPU mesh vertex buffer capacity in bytes (4,096 vertices = 1,024 quads).
const INITIAL_VERTEX_BUF_BYTES: u64 = (ANIM_STAGE_VERTEX_STRIDE_BYTES * 4096) as u64;
/// Initial reusable GPU quad index capacity (in quads; 6 `u32` indices per quad).
const INITIAL_INDEX_QUAD_CAP: usize = 1024;
/// Initial reusable GPU wireframe vertex buffer capacity in bytes (1,024 line vertices).
const INITIAL_WIRE_BUF_BYTES: u64 = (ANIM_WIRE_VERTEX_STRIDE_BYTES * 1024) as u64;
/// Upper cap on cached `.bbmodel` `CustomRgba` GPU textures before LRU eviction.
const MAX_CACHED_CUSTOM_TEXTURES: usize = 64;

/// Inline WGSL shader source for all four Animation & Fighting Moveset Stage passes.
pub const ANIMATION_STAGE_WGSL: &str = r#"
struct AnimStageUniforms {
    view_proj: mat4x4<f32>,
    model_mat: mat4x4<f32>,
    // xyz = camera world eye position, w = 1.0
    camera_pos: vec4<f32>,
    // xyz = camera orbit target (grid focus), w = pulse_time_s
    grid_focus: vec4<f32>,
    // xyz = normalized warm upper-front-right studio key light direction, w = 0.0
    key_dir: vec4<f32>,
    // xyz = normalized cool soft back-left studio fill light direction, w = 0.0
    fill_dir: vec4<f32>,
    // rgba = per-batch tint multiplier (default [1, 1, 1, 1])
    tint: vec4<f32>,
    // x = emissive_flash (0..1), y = pulse_time_s, z/w = reserved
    fx_params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: AnimStageUniforms;
@group(1) @binding(0) var mesh_tex: texture_2d<f32>;
@group(1) @binding(1) var mesh_samp: sampler;

// ============================================================================
// Pass 0: Blender/Studio Matte Dark Vignette Backdrop (#15171C -> #20242C)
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
    let centered = (in.uv - vec2<f32>(0.5, 0.45)) * vec2<f32>(1.15, 1.05);
    let radial = clamp(length(centered), 0.0, 1.0);
    let vignette = 1.0 - smoothstep(0.06, 0.95, radial);
    // #15171C outer matte edge -> #20242C center lift so dark mobs/armor stand out cleanly
    let edge_col = vec3<f32>(0.08235, 0.09020, 0.10980);
    let center_col = vec3<f32>(0.12549, 0.14118, 0.17255);
    let horizon = smoothstep(0.0, 1.0, 1.0 - abs(in.uv.y - 0.56) * 1.7) * 0.015;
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
    let world_xz = u.grid_focus.xz + c * 128.0;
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
    // Compute screen-space derivatives in strictly uniform control flow before any discard.
    let fw = max(fwidth(coord), vec2<f32>(1e-4, 1e-4));
    let major_coord = coord / 4.0;
    let major_fw = max(fwidth(major_coord), vec2<f32>(1e-4, 1e-4));

    // Crisp 1-block minor grid lines
    let minor_dist = abs(fract(coord - 0.5) - 0.5) / fw;
    let minor_line = 1.0 - min(min(minor_dist.x, minor_dist.y), 1.0);

    // 4-block major stage grid lines
    let major_dist = abs(fract(major_coord - 0.5) - 0.5) / major_fw;
    let major_line = 1.0 - min(min(major_dist.x, major_dist.y), 1.0);

    // Subtle red X axis (z == 0) and subtle blue Z axis (x == 0)
    let axis_x_w = fw.y * 1.45;
    let axis_z_w = fw.x * 1.45;
    let axis_x_line = 1.0 - clamp(abs(coord.y) / axis_x_w, 0.0, 1.0);
    let axis_z_line = 1.0 - clamp(abs(coord.x) / axis_z_w, 0.0, 1.0);

    // Anti-moire suppression when 1-block cells shrink to sub-pixel width
    let minor_fade = 1.0 - smoothstep(0.18, 0.58, max(fw.x, fw.y));

    // Distance-adaptive smooth radial fade centered on orbit target.
    // Guarantees fade_start <= 80 < fade_end <= 124 < 128 so smoothstep never inverts.
    let focus_cam_dist = length(u.camera_pos.xyz - vec3<f32>(in.focus_xz.x, 0.0, in.focus_xz.y));
    let fade_start = clamp(max(8.0, focus_cam_dist * 1.15), 8.0, 80.0);
    let fade_end = clamp(max(24.0, focus_cam_dist * 3.2), fade_start + 12.0, 124.0);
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
        col = mix(col, vec3<f32>(0.50, 0.56, 0.66), major_line);
        alpha = major_alpha;
    }
    if (axis_x_alpha > alpha) {
        col = mix(col, vec3<f32>(0.88, 0.34, 0.36), axis_x_line);
        alpha = axis_x_alpha;
    }
    if (axis_z_alpha > alpha) {
        col = mix(col, vec3<f32>(0.34, 0.56, 0.90), axis_z_line);
        alpha = axis_z_alpha;
    }

    let final_alpha = alpha * fade;
    if (final_alpha < 0.008) {
        discard;
    }
    return vec4<f32>(col, final_alpha);
}

// ============================================================================
// Pass 2: Hardware-Depth Lit Entity / Rig / Mob / Prop Meshes
// ============================================================================

struct MeshVsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct MeshVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_mesh(in: MeshVsIn) -> MeshVsOut {
    var out: MeshVsOut;
    let wp = u.model_mat * vec4<f32>(in.pos, 1.0);
    out.clip_pos = u.view_proj * wp;
    out.world_pos = wp.xyz;

    // Cofactor/adjugate of upper 3x3 preserves accurate normals even under non-uniform scale,
    // while keeping zero normals (emissive eyes) strictly zero.
    let m0 = u.model_mat[0].xyz;
    let m1 = u.model_mat[1].xyz;
    let m2 = u.model_mat[2].xyz;
    let adj0 = cross(m1, m2);
    let adj1 = cross(m2, m0);
    let adj2 = cross(m0, m1);
    let det = dot(m0, adj0);
    let cofactor_n = adj0 * in.normal.x + adj1 * in.normal.y + adj2 * in.normal.z;
    let linear_n = (u.model_mat * vec4<f32>(in.normal, 0.0)).xyz;
    out.world_normal = select(linear_n, cofactor_n, abs(det) > 1e-8);

    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_mesh(in: MeshVsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(mesh_tex, mesh_samp, in.uv);
    let c = texel * in.color * u.tint;
    if (c.a < 0.1) {
        discard;
    }

    let flash = clamp(u.fx_params.x, 0.0, 1.0);
    let flash_col = mix(vec3<f32>(1.0, 1.0, 1.0), max(u.tint.rgb, vec3<f32>(0.25)), 0.45);

    // Zero normal encodes full-bright emissive overlays (Enderman/Spider/Phantom/Breeze eyes).
    let n_len_sq = dot(in.world_normal, in.world_normal);
    if (n_len_sq < 0.0001) {
        let emissive_rgb = mix(c.rgb, flash_col, flash * 0.55) + flash_col * (flash * 0.32);
        return vec4<f32>(clamp(emissive_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
    }

    var n = normalize(in.world_normal);
    let to_cam = u.camera_pos.xyz - in.world_pos;
    let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), normalize(to_cam), dot(to_cam, to_cam) > 1e-8);
    // Double-sided shading for thin Minecraft planes (outer skin layers, capes, wings, robes).
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }

    let key_l = normalize(u.key_dir.xyz);
    let fill_l = normalize(u.fill_dir.xyz);

    let ndl_key = max(dot(n, key_l), 0.0);
    let ndl_fill = max(dot(n, fill_l), 0.0);
    let hemi = n.y * 0.5 + 0.5;
    let ambient = mix(vec3<f32>(0.36, 0.38, 0.44), vec3<f32>(0.47, 0.48, 0.51), hemi);

    let key_light = vec3<f32>(1.04, 1.01, 0.96) * (ndl_key * 0.56);
    let fill_light = vec3<f32>(0.84, 0.91, 1.05) * (ndl_fill * 0.28);

    // Subtle cool studio rim highlight keeps pitch-dark mobs & netherite armor sculpted.
    // Uses f^2.5 via sqrt to avoid pow(0.0, y) UB across DX12/Vulkan/Metal backends.
    let f1 = 1.0 - clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = f1 * f1 * sqrt(max(f1, 0.0));
    let rim_light = vec3<f32>(0.76, 0.85, 1.00) * (fresnel * 0.14);

    let lit = min(ambient + key_light + fill_light, vec3<f32>(1.10));
    let shaded = c.rgb * lit + rim_light * (0.28 + 0.72 * c.rgb);
    let final_rgb = mix(shaded, flash_col, flash * 0.55) + flash_col * (flash * 0.32);
    return vec4<f32>(clamp(final_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
}

// ============================================================================
// Pass 3: Depth-Tested & Always-On-Top 3D Wireframes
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
// Shared Camera & Public Drawable / Overlay Structs
// ============================================================================

/// Clamps requested stage texture dimensions to safe GPU bounds (`64..=1920`, `64..=1200`).
#[inline]
pub fn clamp_anim_stage_size(width: u32, height: u32) -> [u32; 2] {
    [
        width.clamp(MIN_ANIM_STAGE_DIM, MAX_ANIM_STAGE_WIDTH),
        height.clamp(MIN_ANIM_STAGE_DIM, MAX_ANIM_STAGE_HEIGHT),
    ]
}

/// Computes the exact shared Animation & Fighting Moveset Stage orbit camera
/// `(eye, view, view_proj)` matching `studio-editor`'s 3D bone picker 1:1.
///
/// Convention: character stands upright at `(0, 0, 0)` facing `+Z`, floor at `y = 0.0`,
/// Test Dummy in front around `(0, 0, 1.35)` facing `-Z`.
pub fn compute_anim_stage_camera(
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
        Vec3::new(0.0, 0.9, 0.0)
    };
    let yaw = if yaw.is_finite() { yaw } else { 0.55 };
    let pitch = (if pitch.is_finite() { pitch } else { 0.25 }).clamp(-1.45, 1.45);
    let dist = (if distance.is_finite() { distance } else { 4.2 }).clamp(1.2, 60.0);
    let fov_deg = if fov_deg.is_finite() && (1.0..=178.0).contains(&fov_deg) {
        fov_deg
    } else {
        42.0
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
    let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.05, (dist * 8.0).max(200.0));
    (eye, view, proj * view)
}

/// Texture source bound when drawing a [`StageMeshBatch`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StageTextureSource<'a> {
    /// Horizon's live shared Minecraft 26.3 entity / GUI atlas.
    #[default]
    EntityAtlas,
    /// Studio's uploaded `SkinAtlas` RGBA texture for skinned humanoids.
    SkinAtlas,
    /// Custom `.bbmodel` or prop RGBA8 pixel buffer cached on GPU by `key`.
    CustomRgba {
        key: &'a str,
        width: u32,
        height: u32,
        rgba: &'a [u8],
    },
}

/// One textured quad-mesh batch rendered in Pass 2 of [`AnimationStagePass::render`].
#[derive(Clone, Copy, Debug)]
pub struct StageMeshBatch<'a> {
    /// Horizon entity quad vertices (4 vertices per quad).
    pub verts: &'a [horizon_client_render::mesher::Vertex],
    /// Texture atlas or cached `.bbmodel` custom RGBA texture to bind.
    pub texture: StageTextureSource<'a>,
    /// World-space transform matrix (default `Mat4::IDENTITY`).
    pub model_matrix: Mat4,
    /// RGBA color tint multiplier (default `[1.0; 4]`; e.g. `[1.0, 0.35, 0.35, 1.0]` for hurt flash).
    pub tint: [f32; 4],
    /// Brightness lift in `0.0..=1.0` applied during hit-flash impact frames.
    pub emissive_flash: f32,
}

impl Default for StageMeshBatch<'_> {
    fn default() -> Self {
        Self {
            verts: &[],
            texture: StageTextureSource::EntityAtlas,
            model_matrix: Mat4::IDENTITY,
            tint: [1.0; 4],
            emissive_flash: 0.0,
        }
    }
}

/// Oriented 3D wireframe bounding box (12 edges) for Hitboxes, Hurtboxes, and Guard/Parry cages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageObbWire {
    pub center: Vec3,
    pub half_extents: Vec3,
    pub rotation: Quat,
    pub color: [f32; 4],
    pub on_top: bool,
}

/// Single 3D wireframe segment for skeleton bones, joint crosshairs, and Root Impulse arrows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageLine {
    pub a: Vec3,
    pub b: Vec3,
    pub color: [f32; 4],
    pub on_top: bool,
}

/// Per-frame camera, meshes, combat/skeleton wireframes, and cancel-ring parameters for
/// [`AnimationStagePass::render`].
#[derive(Clone, Copy, Debug)]
pub struct AnimStageRenderParams<'a> {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_deg: f32,
    pub meshes: &'a [StageMeshBatch<'a>],
    pub obb_wires: &'a [StageObbWire],
    pub lines: &'a [StageLine],
    /// When `> 0.0`, draws a crisp pulsing cyan ground ring around `(0, 0.02, 0)`.
    pub cancel_ring_radius: f32,
    pub pulse_time_s: f32,
}

impl Default for AnimStageRenderParams<'_> {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.9, 0.0),
            yaw: 0.55,
            pitch: 0.25,
            distance: 4.2,
            fov_deg: 42.0,
            meshes: &[],
            obb_wires: &[],
            lines: &[],
            cancel_ring_radius: 0.0,
            pulse_time_s: 0.0,
        }
    }
}

// ============================================================================
// GPU Vertex & Uniform Layouts (Manual LE Packing, Zero Unsafe)
// ============================================================================

/// Packed 48-byte GPU mesh vertex matching `MeshVsIn` in [`ANIMATION_STAGE_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimStageVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl AnimStageVertex {
    /// Appends the 48-byte little-endian GPU representation of this vertex into `out`.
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
    }
}

/// Packed 28-byte GPU wireframe line vertex matching `WireVsIn` in [`ANIMATION_STAGE_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimWireVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

impl AnimWireVertex {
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

/// 16-byte-aligned 224-byte uniform block matching `AnimStageUniforms` in
/// [`ANIMATION_STAGE_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimStageUniforms {
    pub view_proj: [f32; 16],
    pub model_mat: [f32; 16],
    pub camera_pos: [f32; 4],
    pub grid_focus: [f32; 4],
    pub key_dir: [f32; 4],
    pub fill_dir: [f32; 4],
    pub tint: [f32; 4],
    pub fx_params: [f32; 4],
}

impl AnimStageUniforms {
    /// Serializes this uniform block into its exact 224-byte little-endian GPU layout.
    pub fn to_le_bytes(self) -> [u8; ANIM_STAGE_UNIFORM_BYTES] {
        let mut out = [0u8; ANIM_STAGE_UNIFORM_BYTES];
        let mut offset = 0usize;
        let slices: [&[f32]; 8] = [
            &self.view_proj,
            &self.model_mat,
            &self.camera_pos,
            &self.grid_focus,
            &self.key_dir,
            &self.fill_dir,
            &self.tint,
            &self.fx_params,
        ];
        for slice in slices {
            for &f in slice {
                out[offset..offset + 4].copy_from_slice(&f.to_le_bytes());
                offset += 4;
            }
        }
        out
    }
}

// ============================================================================
// Vertex Unpacking & Pure Wireframe Geometry Builders
// ============================================================================

/// Unpacks Horizon's little-endian `RGBA8` (`0xAA_BB_GG_RR`) `u32` vertex color into `[r, g, b, a]`.
#[inline]
fn unpack_rgba8(color: u32) -> [f32; 4] {
    [
        (color & 0xFF) as f32 / 255.0,
        ((color >> 8) & 0xFF) as f32 / 255.0,
        ((color >> 16) & 0xFF) as f32 / 255.0,
        ((color >> 24) & 0xFF) as f32 / 255.0,
    ]
}

/// Returns `true` when Horizon tagged `v` as a full-bright emissive overlay (e.g. Enderman,
/// Spider, Phantom, or Breeze eyes: `normal == [0; 4]` with non-zero HDR tier in `layer[16..24]`).
#[inline]
fn is_horizon_emissive_vertex(v: &horizon_client_render::mesher::Vertex) -> bool {
    v.normal == [0; 4] && ((v.layer >> 16) & 0xFF) != 0
}

/// Unpacks a single `horizon_client_render::mesher::Vertex` (`pos`, signed `i8/127` normal,
/// `uv`, and little-endian `RGBA8` `color`) into an [`AnimStageVertex`].
///
/// Preserves `[0.0, 0.0, 0.0]` normal for Horizon full-bright emissive layers and non-encoded
/// normals; sanitizes non-finite coordinates/UVs cleanly to `0.0`.
#[inline]
pub fn convert_horizon_vertex(v: &horizon_client_render::mesher::Vertex) -> AnimStageVertex {
    let pos = [
        if v.pos[0].is_finite() { v.pos[0] } else { 0.0 },
        if v.pos[1].is_finite() { v.pos[1] } else { 0.0 },
        if v.pos[2].is_finite() { v.pos[2] } else { 0.0 },
    ];
    let uv = [
        if v.uv[0].is_finite() { v.uv[0] } else { 0.0 },
        if v.uv[1].is_finite() { v.uv[1] } else { 0.0 },
    ];
    let normal = if is_horizon_emissive_vertex(v) {
        [0.0, 0.0, 0.0]
    } else {
        let raw = Vec3::new(
            (f32::from(v.normal[0]) / 127.0).clamp(-1.0, 1.0),
            (f32::from(v.normal[1]) / 127.0).clamp(-1.0, 1.0),
            (f32::from(v.normal[2]) / 127.0).clamp(-1.0, 1.0),
        );
        if raw.length_squared() > 1e-6 {
            raw.normalize().to_array()
        } else {
            [0.0, 0.0, 0.0]
        }
    };
    AnimStageVertex {
        pos,
        normal,
        uv,
        color: unpack_rgba8(v.color),
    }
}

/// Computes a flat geometric fallback normal for a quad whose vertices omitted `RGBA8_SNORM` normals.
#[inline]
fn fallback_quad_normal(quad: &[horizon_client_render::mesher::Vertex; 4]) -> [f32; 3] {
    let p0 = Vec3::from_array(quad[0].pos);
    let p1 = Vec3::from_array(quad[1].pos);
    let p2 = Vec3::from_array(quad[2].pos);
    let n012 = (p1 - p0).cross(p2 - p0);
    if n012.length_squared() > 1e-10 {
        return n012.normalize_or(Vec3::Y).to_array();
    }
    let p3 = Vec3::from_array(quad[3].pos);
    (p2 - p0).cross(p3 - p0).normalize_or(Vec3::Y).to_array()
}

/// Appends all valid 4-vertex quads from `verts` as packed little-endian bytes into `out` and
/// returns the number of packed quads.
fn pack_horizon_quad_vertices(
    verts: &[horizon_client_render::mesher::Vertex],
    out: &mut Vec<u8>,
) -> usize {
    let max_quads = verts.len() / 4;
    if max_quads == 0 {
        return 0;
    }
    out.reserve(max_quads * 4 * ANIM_STAGE_VERTEX_STRIDE_BYTES);

    let mut quad_count = 0usize;
    for chunk in verts.chunks_exact(4) {
        let quad = [chunk[0], chunk[1], chunk[2], chunk[3]];
        if !quad
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite())
        {
            continue;
        }
        let mut flat_fallback: Option<[f32; 3]> = None;
        for v in quad {
            let mut gpu_v = convert_horizon_vertex(&v);
            if gpu_v.normal == [0.0, 0.0, 0.0] && !is_horizon_emissive_vertex(&v) {
                let n = *flat_fallback.get_or_insert_with(|| fallback_quad_normal(&quad));
                gpu_v.normal = n;
            }
            gpu_v.push_le_bytes(out);
        }
        quad_count += 1;
    }
    quad_count
}

/// Emits the 12 wireframe edges (`24` line-list vertices) of an oriented 3D box [`StageObbWire`]
/// rotated by `obb.rotation` around `obb.center` into `out`.
///
/// Boxes with any non-finite center, half-extent, or rotation component are ignored safely.
pub fn append_obb_wire_lines(obb: &StageObbWire, out: &mut Vec<AnimWireVertex>) {
    if !obb.center.is_finite() || !obb.half_extents.is_finite() || !obb.rotation.is_finite() {
        return;
    }
    let rot = if obb.rotation.length_squared() > 1e-8 {
        obb.rotation.normalize()
    } else {
        Quat::IDENTITY
    };
    let he = obb.half_extents.abs();
    let corner = |sx: f32, sy: f32, sz: f32| -> [f32; 3] {
        (obb.center + rot * Vec3::new(sx * he.x, sy * he.y, sz * he.z)).to_array()
    };

    let c000 = corner(-1.0, -1.0, -1.0);
    let c100 = corner(1.0, -1.0, -1.0);
    let c010 = corner(-1.0, 1.0, -1.0);
    let c110 = corner(1.0, 1.0, -1.0);
    let c001 = corner(-1.0, -1.0, 1.0);
    let c101 = corner(1.0, -1.0, 1.0);
    let c011 = corner(-1.0, 1.0, 1.0);
    let c111 = corner(1.0, 1.0, 1.0);

    let edges: [([f32; 3], [f32; 3]); 12] = [
        // Local -Y face loop
        (c000, c100),
        (c100, c101),
        (c101, c001),
        (c001, c000),
        // Local +Y face loop
        (c010, c110),
        (c110, c111),
        (c111, c011),
        (c011, c010),
        // Vertical pillars connecting -Y to +Y
        (c000, c010),
        (c100, c110),
        (c101, c111),
        (c001, c011),
    ];

    let color = obb.color;
    out.reserve(24);
    for (a, b) in edges {
        out.push(AnimWireVertex { pos: a, color });
        out.push(AnimWireVertex { pos: b, color });
    }
}

/// Emits a closed horizontal ground ring in the XZ plane at `center.y` with `radius` and
/// `segments` line segments (`segments * 2` vertices) into `out`.
///
/// Non-finite inputs, `radius <= 0.0`, or `segments < 3` are ignored safely.
pub fn append_ground_ring_lines(
    center: Vec3,
    radius: f32,
    segments: u32,
    color: [f32; 4],
    out: &mut Vec<AnimWireVertex>,
) {
    if !center.is_finite() || !radius.is_finite() || radius <= 0.0 || segments < 3 {
        return;
    }
    let segs = segments.min(512);
    let inv_segs = 1.0 / (segs as f32);
    out.reserve((segs as usize) * 2);

    for i in 0..segs {
        let a0 = TAU * (i as f32) * inv_segs;
        let a1 = TAU * (((i + 1) % segs) as f32) * inv_segs;
        let p0 = [
            center.x + radius * a0.cos(),
            center.y,
            center.z + radius * a0.sin(),
        ];
        let p1 = [
            center.x + radius * a1.cos(),
            center.y,
            center.z + radius * a1.sin(),
        ];
        out.push(AnimWireVertex { pos: p0, color });
        out.push(AnimWireVertex { pos: p1, color });
    }
}

/// Emits a crisp 3D octahedron joint marker (`12` edges = `24` vertices) centered at `pos` with
/// apex radius `radius` into `out` for selected or hoverable skeleton joints.
///
/// Non-finite inputs or `radius <= 0.0` are ignored safely.
pub fn append_joint_diamond_lines(
    pos: Vec3,
    radius: f32,
    color: [f32; 4],
    out: &mut Vec<AnimWireVertex>,
) {
    if !pos.is_finite() || !radius.is_finite() || radius <= 0.0 {
        return;
    }
    let top = [pos.x, pos.y + radius, pos.z];
    let bot = [pos.x, pos.y - radius, pos.z];
    let px = [pos.x + radius, pos.y, pos.z];
    let nx = [pos.x - radius, pos.y, pos.z];
    let pz = [pos.x, pos.y, pos.z + radius];
    let nz = [pos.x, pos.y, pos.z - radius];

    let edges: [([f32; 3], [f32; 3]); 12] = [
        // Equator diamond
        (px, pz),
        (pz, nx),
        (nx, nz),
        (nz, px),
        // Upper pyramid
        (top, px),
        (top, pz),
        (top, nx),
        (top, nz),
        // Lower pyramid
        (bot, px),
        (bot, pz),
        (bot, nx),
        (bot, nz),
    ];

    out.reserve(24);
    for (a, b) in edges {
        out.push(AnimWireVertex { pos: a, color });
        out.push(AnimWireVertex { pos: b, color });
    }
}

/// Appends one sanitized 3D wireframe segment (`2` vertices) into `out`.
#[inline]
pub fn append_stage_line(line: &StageLine, out: &mut Vec<AnimWireVertex>) {
    if !line.a.is_finite() || !line.b.is_finite() {
        return;
    }
    out.push(AnimWireVertex {
        pos: line.a.to_array(),
        color: line.color,
    });
    out.push(AnimWireVertex {
        pos: line.b.to_array(),
        color: line.color,
    });
}

// ============================================================================
// Internal GPU Resource Caching Helpers
// ============================================================================

/// Owned RGBA8 GPU texture + bind group cached for SkinAtlas or `.bbmodel` `CustomRgba`.
struct CachedRgbaTexture {
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    size: [u32; 2],
    content_hash: u64,
    last_used_frame: u64,
}

enum ResolvedBatchTexture {
    EntityAtlas,
    SkinAtlas,
    Custom(String),
    WhiteFallback,
}

struct PreparedMeshBatch {
    vertex_byte_range: Range<u64>,
    index_count: u32,
    uniform_slot: usize,
    model_matrix: Mat4,
    tint: [f32; 4],
    emissive_flash: f32,
    texture: ResolvedBatchTexture,
}

/// Validates RGBA buffer dimensions & length and returns the exact byte count `width * height * 4`.
#[inline]
fn valid_rgba_byte_len(width: u32, height: u32, rgba_len: usize) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))?;
    if rgba_len < expected {
        return None;
    }
    Some(expected)
}

/// Fast deterministic 64-bit FNV-1a hash of dimensions + RGBA pixels to skip redundant GPU uploads
/// for unchanged `.bbmodel` `CustomRgba` textures across frames.
fn hash_rgba_payload(width: u32, height: u32, bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in width.to_le_bytes().into_iter().chain(height.to_le_bytes()) {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // Hash in 8-byte chunks for high throughput even on 512×512 textures.
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        hash ^= word;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in chunks.remainder() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

// ============================================================================
// Resizable Full-Viewport GPU Animation & Fighting Moveset Stage Pass
// ============================================================================

/// Resizable, full-viewport GPU **Animation & Fighting Moveset Stage** renderer sharing Horizon's
/// `wgpu::Device`, entity atlas, `SkinAtlas`, and cached `.bbmodel` textures.
pub struct AnimationStagePass {
    width: u32,
    height: u32,
    _color_tex: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    tex_id: egui::TextureId,

    uniform_bgl: wgpu::BindGroupLayout,
    texture_bgl: wgpu::BindGroupLayout,
    nearest_sampler: wgpu::Sampler,

    uniform_slot_stride: usize,
    uniform_slot_cap: usize,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,

    entity_atlas_bind_group: wgpu::BindGroup,
    skin_atlas_tex: Option<CachedRgbaTexture>,
    _white_tex: wgpu::Texture,
    _white_view: wgpu::TextureView,
    white_bind_group: wgpu::BindGroup,
    custom_textures: BTreeMap<String, CachedRgbaTexture>,
    frame_counter: u64,

    bg_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    wire_depth_pipeline: wgpu::RenderPipeline,
    wire_ontop_pipeline: wgpu::RenderPipeline,

    vertex_buf: wgpu::Buffer,
    vertex_buf_cap: u64,
    index_buf: wgpu::Buffer,
    index_quad_cap: usize,
    wire_vertex_buf: wgpu::Buffer,
    wire_vertex_buf_cap: u64,

    scratch_uniform_bytes: Vec<u8>,
    scratch_vertex_bytes: Vec<u8>,
    scratch_batches: Vec<PreparedMeshBatch>,
    scratch_wire_verts: Vec<AnimWireVertex>,
    scratch_wire_bytes: Vec<u8>,
}

impl AnimationStagePass {
    /// Initializes the GPU Animation & Fighting Moveset Stage pass at `640×480`, registers a
    /// persistent `egui::TextureId` once, binds Horizon's live entity atlas, and uploads the
    /// initial `SkinAtlas` RGBA buffer cleanly.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        egui_renderer: &mut egui_wgpu::Renderer,
        entity_atlas_view: &wgpu::TextureView,
        skin_atlas_rgba: (&[u8], u32, u32),
    ) -> Self {
        let width = DEFAULT_ANIM_STAGE_WIDTH;
        let height = DEFAULT_ANIM_STAGE_HEIGHT;
        let (color_tex, color_view) = create_color_target(device, width, height);
        let (depth_tex, depth_view) = create_depth_target(device, width, height);
        let tex_id =
            egui_renderer.register_native_texture(device, &color_view, wgpu::FilterMode::Linear);

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("studio_anim_stage_nearest_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let align = device
            .limits()
            .min_uniform_buffer_offset_alignment
            .max(1) as usize;
        let uniform_slot_stride = ANIM_STAGE_UNIFORM_BYTES.div_ceil(align) * align;
        let uniform_slot_cap = INITIAL_UNIFORM_SLOTS;

        let uniform_bgl = create_uniform_bind_group_layout(device);
        let texture_bgl = create_texture_bind_group_layout(device);

        let uniform_buffer = create_uniform_buffer(device, uniform_slot_stride * uniform_slot_cap);
        let uniform_bind_group =
            create_uniform_bind_group(device, &uniform_bgl, &uniform_buffer);

        let entity_atlas_bind_group = create_texture_bind_group(
            device,
            &texture_bgl,
            entity_atlas_view,
            &nearest_sampler,
            "studio_anim_stage_entity_atlas_bg",
        );

        let (white_tex, white_view) = create_solid_white_texture(device, queue);
        let white_bind_group = create_texture_bind_group(
            device,
            &texture_bgl,
            &white_view,
            &nearest_sampler,
            "studio_anim_stage_white_bg",
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio_anim_stage_shader"),
            source: wgpu::ShaderSource::Wgsl(ANIMATION_STAGE_WGSL.into()),
        });

        let frame_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("studio_anim_stage_frame_pipeline_layout"),
                bind_group_layouts: &[Some(&uniform_bgl)],
                immediate_size: 0,
            });
        let mesh_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("studio_anim_stage_mesh_pipeline_layout"),
                bind_group_layouts: &[Some(&uniform_bgl), Some(&texture_bgl)],
                immediate_size: 0,
            });

        let bg_pipeline = create_backdrop_pipeline(device, &frame_pipeline_layout, &shader);
        let grid_pipeline = create_grid_pipeline(device, &frame_pipeline_layout, &shader);
        let mesh_pipeline = create_mesh_pipeline(device, &mesh_pipeline_layout, &shader);
        let wire_depth_pipeline =
            create_wire_pipeline(device, &frame_pipeline_layout, &shader, false);
        let wire_ontop_pipeline =
            create_wire_pipeline(device, &frame_pipeline_layout, &shader, true);

        let vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_anim_stage_mesh_verts"),
            size: INITIAL_VERTEX_BUF_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let index_buf = create_quad_index_buffer(device, queue, INITIAL_INDEX_QUAD_CAP);
        let wire_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_anim_stage_wire_verts"),
            size: INITIAL_WIRE_BUF_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut pass = Self {
            width,
            height,
            _color_tex: color_tex,
            color_view,
            _depth_tex: depth_tex,
            depth_view,
            tex_id,
            uniform_bgl,
            texture_bgl,
            nearest_sampler,
            uniform_slot_stride,
            uniform_slot_cap,
            uniform_buffer,
            uniform_bind_group,
            entity_atlas_bind_group,
            skin_atlas_tex: None,
            _white_tex: white_tex,
            _white_view: white_view,
            white_bind_group,
            custom_textures: BTreeMap::new(),
            frame_counter: 0,
            bg_pipeline,
            grid_pipeline,
            mesh_pipeline,
            wire_depth_pipeline,
            wire_ontop_pipeline,
            vertex_buf,
            vertex_buf_cap: INITIAL_VERTEX_BUF_BYTES,
            index_buf,
            index_quad_cap: INITIAL_INDEX_QUAD_CAP,
            wire_vertex_buf,
            wire_vertex_buf_cap: INITIAL_WIRE_BUF_BYTES,
            scratch_uniform_bytes: Vec::with_capacity(uniform_slot_stride * INITIAL_UNIFORM_SLOTS),
            scratch_vertex_bytes: Vec::with_capacity(INITIAL_VERTEX_BUF_BYTES as usize),
            scratch_batches: Vec::with_capacity(8),
            scratch_wire_verts: Vec::with_capacity(512),
            scratch_wire_bytes: Vec::with_capacity(INITIAL_WIRE_BUF_BYTES as usize),
        };

        pass.sync_skin_atlas(device, queue, skin_atlas_rgba.0, skin_atlas_rgba.1, skin_atlas_rgba.2);
        pass
    }

    /// Returns the persistent `egui::TextureId` displaying the animation stage render target.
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
    /// from the current size (`64..=1920`, `64..=1200`), updating the existing [`egui::TextureId`]
    /// in place.
    pub fn ensure_size(
        &mut self,
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        width: u32,
        height: u32,
    ) {
        let [clamped_w, clamped_h] = clamp_anim_stage_size(width, height);
        if clamped_w == self.width && clamped_h == self.height {
            return;
        }
        let (color_tex, color_view) = create_color_target(device, clamped_w, clamped_h);
        let (depth_tex, depth_view) = create_depth_target(device, clamped_w, clamped_h);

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

    /// Rebinds Horizon's live shared entity atlas view after a resource-pack or shader-pack reload.
    pub fn sync_entity_atlas(
        &mut self,
        device: &wgpu::Device,
        entity_atlas_view: &wgpu::TextureView,
    ) {
        self.entity_atlas_bind_group = create_texture_bind_group(
            device,
            &self.texture_bgl,
            entity_atlas_view,
            &self.nearest_sampler,
            "studio_anim_stage_entity_atlas_bg",
        );
    }

    /// Uploads or updates the `SkinAtlas` RGBA8 GPU texture, recreating the texture only when
    /// `(width, height)` changes.
    pub fn sync_skin_atlas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) {
        let Some(expected_len) = valid_rgba_byte_len(width, height, rgba.len()) else {
            return;
        };
        let payload = &rgba[..expected_len];
        let hash = hash_rgba_payload(width, height, payload);

        let needs_recreate = self
            .skin_atlas_tex
            .as_ref()
            .is_none_or(|t| t.size != [width, height]);
        if needs_recreate {
            let entry = create_rgba_texture(
                device,
                &self.texture_bgl,
                &self.nearest_sampler,
                [width, height],
                hash,
                self.frame_counter,
                "studio_anim_stage_skin_atlas",
            );
            write_rgba_texture(queue, &entry.texture, payload, width, height);
            self.skin_atlas_tex = Some(entry);
        } else if let Some(entry) = self.skin_atlas_tex.as_mut() {
            if entry.content_hash != hash {
                write_rgba_texture(queue, &entry.texture, payload, width, height);
                entry.content_hash = hash;
            }
            entry.last_used_frame = self.frame_counter;
        }
    }

    /// Releases all cached `.bbmodel` `CustomRgba` GPU textures.
    pub fn clear_custom_textures(&mut self) {
        self.custom_textures.clear();
    }

    /// Uploads or reuses a cached `.bbmodel` `CustomRgba` GPU texture identified by `key`.
    fn prepare_custom_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<String> {
        if key.is_empty() {
            return None;
        }
        let expected_len = valid_rgba_byte_len(width, height, rgba.len())?;
        let payload = &rgba[..expected_len];
        let hash = hash_rgba_payload(width, height, payload);

        if let Some(existing) = self.custom_textures.get_mut(key) {
            existing.last_used_frame = self.frame_counter;
            if existing.size == [width, height] {
                if existing.content_hash != hash {
                    write_rgba_texture(queue, &existing.texture, payload, width, height);
                    existing.content_hash = hash;
                }
                return Some(key.to_owned());
            }
        }

        // Evict the least-recently-used texture outside the current frame if cache is full.
        if !self.custom_textures.contains_key(key)
            && self.custom_textures.len() >= MAX_CACHED_CUSTOM_TEXTURES
            && let Some(oldest_key) = self
                .custom_textures
                .iter()
                .filter(|(_, tex)| tex.last_used_frame < self.frame_counter)
                .min_by_key(|(_, tex)| tex.last_used_frame)
                .map(|(k, _)| k.clone())
        {
            self.custom_textures.remove(&oldest_key);
        }

        let entry = create_rgba_texture(
            device,
            &self.texture_bgl,
            &self.nearest_sampler,
            [width, height],
            hash,
            self.frame_counter,
            "studio_anim_stage_custom_rgba",
        );
        write_rgba_texture(queue, &entry.texture, payload, width, height);
        let owned_key = key.to_owned();
        self.custom_textures.insert(owned_key.clone(), entry);
        Some(owned_key)
    }

    /// Executes all four render passes into the offscreen Animation Stage target:
    /// backdrop -> infinite floor grid -> all mesh batches -> depth-tested wires -> on-top wires.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        params: &AnimStageRenderParams<'_>,
    ) {
        self.frame_counter = self.frame_counter.wrapping_add(1);

        let aspect = self.width as f32 / self.height.max(1) as f32;
        let (eye, _view, view_proj) = compute_anim_stage_camera(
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
            Vec3::new(0.0, 0.9, 0.0)
        };
        let pulse_time_s = if params.pulse_time_s.is_finite() {
            params.pulse_time_s
        } else {
            0.0
        };

        // Camera-relative warm key & cool fill studio lighting rig so characters & dark mobs
        // remain crisply sculpted from every orbit angle.
        let cam_to_eye = (eye - safe_target).normalize_or(Vec3::Z);
        let cam_right = Vec3::Y.cross(cam_to_eye).normalize_or(Vec3::X);
        let cam_up = cam_to_eye.cross(cam_right).normalize_or(Vec3::Y);
        let key_dir = (cam_right * 0.48 + cam_up * 0.78 + cam_to_eye * 0.62).normalize_or(Vec3::Y);
        let fill_dir =
            (-cam_right * 0.65 + cam_up * 0.35 - cam_to_eye * 0.45).normalize_or(Vec3::Y);

        // Pack all mesh batches contiguously into one vertex buffer upload and cache textures.
        self.scratch_vertex_bytes.clear();
        self.scratch_batches.clear();
        let mut max_batch_quads = 0usize;

        for batch in params.meshes {
            let start_byte = self.scratch_vertex_bytes.len() as u64;
            let quad_count = pack_horizon_quad_vertices(batch.verts, &mut self.scratch_vertex_bytes);
            if quad_count == 0 {
                continue;
            }
            let end_byte = self.scratch_vertex_bytes.len() as u64;
            max_batch_quads = max_batch_quads.max(quad_count);

            let resolved_tex = match batch.texture {
                StageTextureSource::EntityAtlas => ResolvedBatchTexture::EntityAtlas,
                StageTextureSource::SkinAtlas => ResolvedBatchTexture::SkinAtlas,
                StageTextureSource::CustomRgba {
                    key,
                    width,
                    height,
                    rgba,
                } => match self.prepare_custom_texture(device, queue, key, width, height, rgba) {
                    Some(k) => ResolvedBatchTexture::Custom(k),
                    None => ResolvedBatchTexture::WhiteFallback,
                },
            };

            let model_matrix = if batch.model_matrix.is_finite() {
                batch.model_matrix
            } else {
                Mat4::IDENTITY
            };
            let tint = [
                if batch.tint[0].is_finite() { batch.tint[0] } else { 1.0 },
                if batch.tint[1].is_finite() { batch.tint[1] } else { 1.0 },
                if batch.tint[2].is_finite() { batch.tint[2] } else { 1.0 },
                if batch.tint[3].is_finite() { batch.tint[3] } else { 1.0 },
            ];
            let emissive_flash = if batch.emissive_flash.is_finite() {
                batch.emissive_flash.clamp(0.0, 1.0)
            } else {
                0.0
            };

            let uniform_slot = 1 + self.scratch_batches.len();
            self.scratch_batches.push(PreparedMeshBatch {
                vertex_byte_range: start_byte..end_byte,
                index_count: (quad_count * 6) as u32,
                uniform_slot,
                model_matrix,
                tint,
                emissive_flash,
                texture: resolved_tex,
            });
        }

        // Pack frame uniform slot (slot 0) plus one dynamic slot per prepared mesh batch.
        let total_slots = 1 + self.scratch_batches.len();
        if total_slots > self.uniform_slot_cap {
            let new_cap = total_slots.next_power_of_two().max(INITIAL_UNIFORM_SLOTS);
            self.uniform_buffer =
                create_uniform_buffer(device, self.uniform_slot_stride * new_cap);
            self.uniform_bind_group =
                create_uniform_bind_group(device, &self.uniform_bgl, &self.uniform_buffer);
            self.uniform_slot_cap = new_cap;
        }

        let needed_uniform_bytes = total_slots * self.uniform_slot_stride;
        self.scratch_uniform_bytes.clear();
        self.scratch_uniform_bytes.resize(needed_uniform_bytes, 0u8);

        let base_uniforms = AnimStageUniforms {
            view_proj: view_proj.to_cols_array(),
            model_mat: Mat4::IDENTITY.to_cols_array(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            grid_focus: [safe_target.x, safe_target.y, safe_target.z, pulse_time_s],
            key_dir: [key_dir.x, key_dir.y, key_dir.z, 0.0],
            fill_dir: [fill_dir.x, fill_dir.y, fill_dir.z, 0.0],
            tint: [1.0, 1.0, 1.0, 1.0],
            fx_params: [0.0, pulse_time_s, 0.0, 0.0],
        };
        self.scratch_uniform_bytes[0..ANIM_STAGE_UNIFORM_BYTES]
            .copy_from_slice(&base_uniforms.to_le_bytes());

        for batch in &self.scratch_batches {
            let u = AnimStageUniforms {
                model_mat: batch.model_matrix.to_cols_array(),
                tint: batch.tint,
                fx_params: [batch.emissive_flash, pulse_time_s, 0.0, 0.0],
                ..base_uniforms
            };
            let byte_off = batch.uniform_slot * self.uniform_slot_stride;
            self.scratch_uniform_bytes[byte_off..byte_off + ANIM_STAGE_UNIFORM_BYTES]
                .copy_from_slice(&u.to_le_bytes());
        }
        queue.write_buffer(&self.uniform_buffer, 0, &self.scratch_uniform_bytes);

        // Upload mesh vertices and ensure quad index buffer covers the largest batch.
        if !self.scratch_vertex_bytes.is_empty() {
            let needed_vbytes = self.scratch_vertex_bytes.len() as u64;
            if needed_vbytes > self.vertex_buf_cap {
                let new_cap = needed_vbytes
                    .next_power_of_two()
                    .max(INITIAL_VERTEX_BUF_BYTES);
                self.vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_anim_stage_mesh_verts"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.vertex_buf_cap = new_cap;
            }
            queue.write_buffer(&self.vertex_buf, 0, &self.scratch_vertex_bytes);

            if max_batch_quads > self.index_quad_cap {
                let new_quad_cap = max_batch_quads
                    .next_power_of_two()
                    .max(INITIAL_INDEX_QUAD_CAP);
                self.index_buf = create_quad_index_buffer(device, queue, new_quad_cap);
                self.index_quad_cap = new_quad_cap;
            }
        }

        // Pack Pass 3 wireframes: depth-tested first (including pulsing Cancel Window ring),
        // followed by always-on-top wireframes.
        self.scratch_wire_verts.clear();
        if params.cancel_ring_radius.is_finite() && params.cancel_ring_radius > 0.0 {
            let pulse = 0.5 + 0.5 * (pulse_time_s * 7.5).sin();
            let outer_r = params.cancel_ring_radius * (1.0 + 0.04 * pulse);
            let outer_col = [0.18, 0.94, 1.0, 0.78 + 0.22 * pulse];
            append_ground_ring_lines(
                Vec3::new(0.0, 0.02, 0.0),
                outer_r,
                48,
                outer_col,
                &mut self.scratch_wire_verts,
            );
            let inner_r = params.cancel_ring_radius * 0.86;
            let inner_col = [0.40, 0.96, 1.0, 0.34 + 0.26 * pulse];
            append_ground_ring_lines(
                Vec3::new(0.0, 0.02, 0.0),
                inner_r,
                48,
                inner_col,
                &mut self.scratch_wire_verts,
            );
        }
        for obb in params.obb_wires {
            if !obb.on_top {
                append_obb_wire_lines(obb, &mut self.scratch_wire_verts);
            }
        }
        for line in params.lines {
            if !line.on_top {
                append_stage_line(line, &mut self.scratch_wire_verts);
            }
        }
        let depth_wire_vert_count = self.scratch_wire_verts.len() as u32;

        for obb in params.obb_wires {
            if obb.on_top {
                append_obb_wire_lines(obb, &mut self.scratch_wire_verts);
            }
        }
        for line in params.lines {
            if line.on_top {
                append_stage_line(line, &mut self.scratch_wire_verts);
            }
        }
        let total_wire_vert_count = self.scratch_wire_verts.len() as u32;
        let ontop_wire_vert_count = total_wire_vert_count - depth_wire_vert_count;

        if total_wire_vert_count > 0 {
            self.scratch_wire_bytes.clear();
            self.scratch_wire_bytes
                .reserve(self.scratch_wire_verts.len() * ANIM_WIRE_VERTEX_STRIDE_BYTES);
            for &v in &self.scratch_wire_verts {
                v.push_le_bytes(&mut self.scratch_wire_bytes);
            }
            let needed = self.scratch_wire_bytes.len() as u64;
            if needed > self.wire_vertex_buf_cap {
                let new_cap = needed.next_power_of_two().max(INITIAL_WIRE_BUF_BYTES);
                self.wire_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_anim_stage_wire_verts"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.wire_vertex_buf_cap = new_cap;
            }
            queue.write_buffer(&self.wire_vertex_buf, 0, &self.scratch_wire_bytes);
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("studio_anim_stage_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_anim_stage_pass"),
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

            // Pass 0 — Studio Matte Dark Vignette Backdrop
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[0]);
            pass.draw(0..3, 0..1);

            // Pass 1 — Infinite Anti-Aliased Studio Floor Grid (y = -0.002)
            pass.set_pipeline(&self.grid_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[0]);
            pass.draw(0..6, 0..1);

            // Pass 2 — Hardware-Depth Lit Entity / Rig / Mob / Prop Meshes
            if !self.scratch_batches.is_empty() {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                for batch in &self.scratch_batches {
                    let dyn_offset = (batch.uniform_slot * self.uniform_slot_stride) as u32;
                    let tex_bg = match &batch.texture {
                        ResolvedBatchTexture::EntityAtlas => &self.entity_atlas_bind_group,
                        ResolvedBatchTexture::SkinAtlas => self
                            .skin_atlas_tex
                            .as_ref()
                            .map(|t| &t.bind_group)
                            .unwrap_or(&self.white_bind_group),
                        ResolvedBatchTexture::Custom(key) => self
                            .custom_textures
                            .get(key)
                            .map(|t| &t.bind_group)
                            .unwrap_or(&self.white_bind_group),
                        ResolvedBatchTexture::WhiteFallback => &self.white_bind_group,
                    };
                    pass.set_bind_group(0, &self.uniform_bind_group, &[dyn_offset]);
                    pass.set_bind_group(1, tex_bg, &[]);
                    pass.set_vertex_buffer(0, self.vertex_buf.slice(batch.vertex_byte_range.clone()));
                    pass.draw_indexed(0..batch.index_count, 0, 0..1);
                }
            }

            // Pass 3 — Depth-Tested + Always-On-Top 3D Wireframes
            if depth_wire_vert_count > 0 {
                pass.set_pipeline(&self.wire_depth_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[0]);
                pass.set_vertex_buffer(0, self.wire_vertex_buf.slice(..));
                pass.draw(0..depth_wire_vert_count, 0..1);
            }
            if ontop_wire_vert_count > 0 {
                pass.set_pipeline(&self.wire_ontop_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[0]);
                pass.set_vertex_buffer(0, self.wire_vertex_buf.slice(..));
                pass.draw(depth_wire_vert_count..total_wire_vert_count, 0..1);
            }
        }

        queue.submit(Some(encoder.finish()));
    }
}

// ============================================================================
// wgpu Render Target, Texture, Buffer & Pipeline Construction
// ============================================================================

fn create_color_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_anim_stage_color"),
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

fn create_depth_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_anim_stage_depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn create_solid_white_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_anim_stage_white_1x1"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_rgba_texture(queue, &texture, &[255u8, 255, 255, 255], 1, 1);
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn create_rgba_texture(
    device: &wgpu::Device,
    texture_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    size: [u32; 2],
    content_hash: u64,
    frame_counter: u64,
    label: &str,
) -> CachedRgbaTexture {
    let [width, height] = size;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = create_texture_bind_group(device, texture_bgl, &view, sampler, label);
    CachedRgbaTexture {
        texture,
        _view: view,
        bind_group,
        size,
        content_hash,
        last_used_frame: frame_counter,
    }
}

fn write_rgba_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    rgba: &[u8],
    width: u32,
    height: u32,
) {
    queue.write_texture(
        texture.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

fn create_uniform_buffer(device: &wgpu::Device, size_bytes: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("studio_anim_stage_uniforms"),
        size: size_bytes as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_quad_index_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    quad_count: usize,
) -> wgpu::Buffer {
    let index_count = quad_count * 6;
    let mut bytes = Vec::with_capacity(index_count * 4);
    for q in 0..quad_count {
        let base = (q * 4) as u32;
        for idx in [base, base + 1, base + 2, base, base + 2, base + 3] {
            bytes.extend_from_slice(&idx.to_le_bytes());
        }
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("studio_anim_stage_quad_indices"),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, &bytes);
    buffer
}

fn create_uniform_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("studio_anim_stage_uniform_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: wgpu::BufferSize::new(ANIM_STAGE_UNIFORM_BYTES as u64),
            },
            count: None,
        }],
    })
}

fn create_texture_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("studio_anim_stage_texture_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn create_uniform_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("studio_anim_stage_uniform_bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: uniform_buffer,
                offset: 0,
                size: wgpu::BufferSize::new(ANIM_STAGE_UNIFORM_BYTES as u64),
            }),
        }],
    })
}

fn create_texture_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    label: &str,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

const ANIM_MESH_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x3,
    2 => Float32x2,
    3 => Float32x4,
];

fn anim_mesh_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: ANIM_STAGE_VERTEX_STRIDE_BYTES as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ANIM_MESH_VERTEX_ATTRIBUTES,
    }
}

const ANIM_WIRE_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x4,
];

fn anim_wire_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: ANIM_WIRE_VERTEX_STRIDE_BYTES as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ANIM_WIRE_VERTEX_ATTRIBUTES,
    }
}

/// Premultiplied-safe alpha blend that keeps the offscreen render target opaque (`a = 1.0`)
/// so `egui_wgpu` composites the viewport cleanly while grid/wires/layers still alpha-blend.
fn opaque_target_alpha_blend() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn create_backdrop_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_anim_stage_backdrop_pipeline"),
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

fn create_grid_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_anim_stage_grid_pipeline"),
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

fn create_mesh_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_anim_stage_mesh_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_mesh"),
            compilation_options: Default::default(),
            buffers: &[Some(anim_mesh_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_mesh"),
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

fn create_wire_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    on_top: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if on_top {
            "studio_anim_stage_wire_ontop_pipeline"
        } else {
            "studio_anim_stage_wire_depth_pipeline"
        }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_wire"),
            compilation_options: Default::default(),
            buffers: &[Some(anim_wire_vertex_buffer_layout())],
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
    use std::collections::BTreeSet;

    #[test]
    fn wgsl_shader_validates_with_naga_all_flags() {
        let module = wgpu::naga::front::wgsl::parse_str(ANIMATION_STAGE_WGSL)
            .expect("ANIMATION_STAGE_WGSL must parse cleanly with Naga");
        let mut validator = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        );
        let info = validator
            .validate(&module)
            .expect("ANIMATION_STAGE_WGSL must pass full Naga ValidationFlags::all()");

        // Verify all 8 expected entry points exist and validate cleanly.
        let entry_names: Vec<&str> = module.entry_points.iter().map(|e| e.name.as_str()).collect();
        for expected in [
            "vs_backdrop",
            "fs_backdrop",
            "vs_grid",
            "fs_grid",
            "vs_mesh",
            "fs_mesh",
            "vs_wire",
            "fs_wire",
        ] {
            assert!(
                entry_names.contains(&expected),
                "missing WGSL entry point `{expected}` in {entry_names:?}"
            );
        }
        assert_eq!(module.entry_points.len(), 8);
        for i in 0..module.entry_points.len() {
            let _ = info.get_entry_point(i);
        }

        // Verify Naga's uniform struct byte span matches our manual Rust packing byte-for-byte.
        let uniform_span = module
            .types
            .iter()
            .find_map(|(_, ty)| {
                if ty.name.as_deref() == Some("AnimStageUniforms") {
                    match ty.inner {
                        wgpu::naga::TypeInner::Struct { span, .. } => Some(span as usize),
                        _ => None,
                    }
                } else {
                    None
                }
            })
            .expect("AnimStageUniforms struct present in WGSL");
        assert_eq!(uniform_span, ANIM_STAGE_UNIFORM_BYTES);

        // Verify exact bindings: @group(0) @binding(0) + @group(1) @binding(0..=1).
        let mut bindings: BTreeSet<(u32, u32)> = BTreeSet::new();
        for (_, global) in module.global_variables.iter() {
            if let Some(ref b) = global.binding {
                bindings.insert((b.group, b.binding));
            }
        }
        let expected_bindings: BTreeSet<(u32, u32)> = [(0, 0), (1, 0), (1, 1)].into_iter().collect();
        assert_eq!(bindings, expected_bindings);
    }

    #[test]
    fn anim_vertex_wire_vertex_and_uniform_byte_layouts_are_exact() {
        assert_eq!(
            std::mem::size_of::<AnimStageVertex>(),
            ANIM_STAGE_VERTEX_STRIDE_BYTES
        );
        assert_eq!(ANIM_STAGE_VERTEX_STRIDE_BYTES, 48);
        assert_eq!(
            std::mem::size_of::<AnimWireVertex>(),
            ANIM_WIRE_VERTEX_STRIDE_BYTES
        );
        assert_eq!(ANIM_WIRE_VERTEX_STRIDE_BYTES, 28);
        assert_eq!(
            std::mem::size_of::<AnimStageUniforms>(),
            ANIM_STAGE_UNIFORM_BYTES
        );
        assert_eq!(ANIM_STAGE_UNIFORM_BYTES, 224);
        assert_eq!(ANIM_STAGE_UNIFORM_BYTES % 16, 0);

        let mut v_bytes = Vec::new();
        AnimStageVertex {
            pos: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            color: [1.0, 0.5, 0.25, 1.0],
        }
        .push_le_bytes(&mut v_bytes);
        assert_eq!(v_bytes.len(), ANIM_STAGE_VERTEX_STRIDE_BYTES);
        assert_eq!(
            f32::from_le_bytes(v_bytes[0..4].try_into().expect("4 bytes")),
            1.0
        );
        assert_eq!(
            f32::from_le_bytes(v_bytes[24..28].try_into().expect("4 bytes")),
            0.25
        );
        assert_eq!(
            f32::from_le_bytes(v_bytes[44..48].try_into().expect("4 bytes")),
            1.0
        );

        let last_mesh_attr = ANIM_MESH_VERTEX_ATTRIBUTES.last().expect("mesh attrs");
        assert_eq!(
            last_mesh_attr.offset + last_mesh_attr.format.size(),
            ANIM_STAGE_VERTEX_STRIDE_BYTES as u64
        );

        let mut w_bytes = Vec::new();
        AnimWireVertex {
            pos: [0.5, 1.5, -0.5],
            color: [0.18, 0.94, 1.0, 0.9],
        }
        .push_le_bytes(&mut w_bytes);
        assert_eq!(w_bytes.len(), ANIM_WIRE_VERTEX_STRIDE_BYTES);
        let last_wire_attr = ANIM_WIRE_VERTEX_ATTRIBUTES.last().expect("wire attrs");
        assert_eq!(
            last_wire_attr.offset + last_wire_attr.format.size(),
            ANIM_WIRE_VERTEX_STRIDE_BYTES as u64
        );

        let uniforms = AnimStageUniforms {
            view_proj: Mat4::IDENTITY.to_cols_array(),
            model_mat: Mat4::from_translation(Vec3::new(0.0, 0.0, 1.35)).to_cols_array(),
            camera_pos: [1.0, 2.0, 3.0, 1.0],
            grid_focus: [0.0, 0.9, 0.0, 2.5],
            key_dir: [0.5, 0.8, 0.4, 0.0],
            fill_dir: [-0.6, 0.3, -0.5, 0.0],
            tint: [1.0, 0.35, 0.35, 1.0],
            fx_params: [0.75, 2.5, 0.0, 0.0],
        };
        let u_bytes = uniforms.to_le_bytes();
        assert_eq!(u_bytes.len(), ANIM_STAGE_UNIFORM_BYTES);
        assert_eq!(
            f32::from_le_bytes(u_bytes[192..196].try_into().expect("4 bytes")),
            1.0
        );
        assert_eq!(
            f32::from_le_bytes(u_bytes[196..200].try_into().expect("4 bytes")),
            0.35
        );
        assert_eq!(
            f32::from_le_bytes(u_bytes[208..212].try_into().expect("4 bytes")),
            0.75
        );
        assert_eq!(
            f32::from_le_bytes(u_bytes[212..216].try_into().expect("4 bytes")),
            2.5
        );
    }

    #[test]
    fn compute_anim_stage_camera_matches_shared_convention_and_clamps() {
        let target = Vec3::new(0.0, 0.9, 0.4);
        let yaw = 0.62f32;
        let pitch = 0.28f32;
        let distance = 4.5f32;
        let fov_deg = 42.0f32;
        let aspect = 16.0f32 / 9.0f32;

        let (eye, view, view_proj) =
            compute_anim_stage_camera(target, yaw, pitch, distance, fov_deg, aspect);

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

        // Unprojecting screen center recovers exact ray from eye through target (for bone picking).
        let inv_vp = view_proj.inverse();
        let p_near_h = inv_vp * Vec3::new(0.0, 0.0, 0.0).extend(1.0);
        let p_far_h = inv_vp * Vec3::new(0.0, 0.0, 1.0).extend(1.0);
        let p_near = p_near_h.truncate() / p_near_h.w;
        let p_far = p_far_h.truncate() / p_far_h.w;
        let ray_dir = (p_far - p_near).normalize();
        let expected_dir = (target - eye).normalize();
        assert!(ray_dir.dot(expected_dir) > 0.99999);

        // View matrix places target at (0, 0, -distance).
        let view_target = view.transform_point3(target);
        assert!((view_target - Vec3::new(0.0, 0.0, -distance)).length() < 1e-4);

        // Distance clamps to [1.2, 60.0] and pitch clamps to [-1.45, 1.45].
        let (eye_far, _, _) = compute_anim_stage_camera(target, 0.0, 3.0, 999.0, 42.0, 0.001);
        assert!(((eye_far - target).length() - 60.0).abs() < 1e-3);
        let expected_far_y = target.y + 60.0 * 1.45f32.sin();
        assert!((eye_far.y - expected_far_y).abs() < 1e-3);

        let (eye_near, _, _) = compute_anim_stage_camera(target, 0.0, -3.0, 0.05, 42.0, 1.0);
        assert!(((eye_near - target).length() - 1.2).abs() < 1e-3);
        let expected_near_y = target.y + 1.2 * (-1.45f32).sin();
        assert!((eye_near.y - expected_near_y).abs() < 1e-3);
    }

    #[test]
    fn append_obb_wire_lines_emits_24_rotated_edge_vertices() {
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4)
            * Quat::from_rotation_x(0.35);
        let obb = StageObbWire {
            center: Vec3::new(0.2, 1.1, 0.85),
            half_extents: Vec3::new(0.35, 0.25, 0.55),
            rotation: rot,
            color: [1.0, 0.18, 0.22, 0.95],
            on_top: true,
        };
        let mut verts = Vec::new();
        append_obb_wire_lines(&obb, &mut verts);
        assert_eq!(verts.len(), 24);

        let inv_rot = rot.inverse();
        let mut dx_edges = 0usize;
        let mut dy_edges = 0usize;
        let mut dz_edges = 0usize;
        for edge in verts.chunks_exact(2) {
            assert_eq!(edge[0].color, obb.color);
            assert_eq!(edge[1].color, obb.color);

            // Transform endpoints back into OBB-local frame; corners must lie at ±half_extents.
            let la = inv_rot * (Vec3::from_array(edge[0].pos) - obb.center);
            let lb = inv_rot * (Vec3::from_array(edge[1].pos) - obb.center);
            for lp in [la, lb] {
                assert!((lp.x.abs() - obb.half_extents.x).abs() < 1e-5);
                assert!((lp.y.abs() - obb.half_extents.y).abs() < 1e-5);
                assert!((lp.z.abs() - obb.half_extents.z).abs() < 1e-5);
            }

            let delta = (lb - la).abs();
            let active_axes = usize::from(delta.x > 1e-4)
                + usize::from(delta.y > 1e-4)
                + usize::from(delta.z > 1e-4);
            assert_eq!(active_axes, 1);
            if delta.x > 1e-4 {
                assert!((delta.x - 2.0 * obb.half_extents.x).abs() < 1e-4);
                dx_edges += 1;
            } else if delta.y > 1e-4 {
                assert!((delta.y - 2.0 * obb.half_extents.y).abs() < 1e-4);
                dy_edges += 1;
            } else {
                assert!((delta.z - 2.0 * obb.half_extents.z).abs() < 1e-4);
                dz_edges += 1;
            }
        }
        assert_eq!((dx_edges, dy_edges, dz_edges), (4, 4, 4));

        // Non-finite OBB is safely ignored.
        let mut bad = Vec::new();
        append_obb_wire_lines(
            &StageObbWire {
                center: Vec3::new(f32::NAN, 0.0, 0.0),
                half_extents: Vec3::ONE,
                rotation: Quat::IDENTITY,
                color: [1.0; 4],
                on_top: false,
            },
            &mut bad,
        );
        assert!(bad.is_empty());
    }

    #[test]
    fn append_ground_ring_lines_builds_closed_xz_loop() {
        let center = Vec3::new(0.0, 0.02, 0.0);
        let radius = 1.15f32;
        let segments = 32u32;
        let color = [0.18, 0.94, 1.0, 0.9];
        let mut verts = Vec::new();
        append_ground_ring_lines(center, radius, segments, color, &mut verts);

        assert_eq!(verts.len(), (segments as usize) * 2);
        for v in &verts {
            assert_eq!(v.color, color);
            assert!((v.pos[1] - center.y).abs() < 1e-6);
            let r = ((v.pos[0] - center.x).powi(2) + (v.pos[2] - center.z).powi(2)).sqrt();
            assert!((r - radius).abs() < 1e-5);
        }
        // Verify segment connectivity around the closed loop.
        for i in 0..segments as usize {
            let cur_end = verts[i * 2 + 1].pos;
            let next_start = verts[((i + 1) % segments as usize) * 2].pos;
            assert!((Vec3::from_array(cur_end) - Vec3::from_array(next_start)).length() < 1e-5);
        }

        // Degenerate/invalid ring inputs are safely ignored.
        let mut ignored = Vec::new();
        append_ground_ring_lines(center, 0.0, 32, color, &mut ignored);
        append_ground_ring_lines(center, -1.0, 32, color, &mut ignored);
        append_ground_ring_lines(center, 1.0, 2, color, &mut ignored);
        append_ground_ring_lines(Vec3::NAN, 1.0, 16, color, &mut ignored);
        assert!(ignored.is_empty());
    }

    #[test]
    fn append_joint_diamond_lines_emits_12_octahedron_edges() {
        let pos = Vec3::new(0.3, 1.45, -0.1);
        let radius = 0.08f32;
        let color = [1.0, 0.85, 0.2, 1.0];
        let mut verts = Vec::new();
        append_joint_diamond_lines(pos, radius, color, &mut verts);

        assert_eq!(verts.len(), 24);
        let expected_edge_len = radius * std::f32::consts::SQRT_2;
        for edge in verts.chunks_exact(2) {
            assert_eq!(edge[0].color, color);
            assert_eq!(edge[1].color, color);
            let a = Vec3::from_array(edge[0].pos);
            let b = Vec3::from_array(edge[1].pos);
            assert!(((a - pos).length() - radius).abs() < 1e-6);
            assert!(((b - pos).length() - radius).abs() < 1e-6);
            assert!(((b - a).length() - expected_edge_len).abs() < 1e-5);
        }

        let mut ignored = Vec::new();
        append_joint_diamond_lines(pos, 0.0, color, &mut ignored);
        append_joint_diamond_lines(pos, -0.5, color, &mut ignored);
        append_joint_diamond_lines(Vec3::INFINITY, 0.1, color, &mut ignored);
        assert!(ignored.is_empty());
    }

    #[test]
    fn convert_horizon_vertex_unpacks_normals_rgba8_and_emissive_eyes() {
        // Standard lit vertex with RGBA8 = (R=0xFF, G=0x80, B=0x40, A=0xCC) and +Y normal.
        let lit = horizon_client_render::mesher::Vertex {
            pos: [0.5, 1.25, -0.75],
            uv: [0.125, 0.875],
            layer: 0,
            color: 0xCC_40_80_FF,
            light: 0x00F0_00F0,
            normal: [0, 127, 0, -127],
            glint_uv: [0.0, 0.0],
        };
        let converted = convert_horizon_vertex(&lit);
        assert_eq!(converted.pos, [0.5, 1.25, -0.75]);
        assert_eq!(converted.uv, [0.125, 0.875]);
        assert!((Vec3::from_array(converted.normal) - Vec3::Y).length() < 1e-5);
        assert!((converted.color[0] - 1.0).abs() < 1e-5);
        assert!((converted.color[1] - (128.0 / 255.0)).abs() < 1e-5);
        assert!((converted.color[2] - (64.0 / 255.0)).abs() < 1e-5);
        assert!((converted.color[3] - (204.0 / 255.0)).abs() < 1e-5);

        // Signed negative normal component (`-128` clamps cleanly to `-1.0`).
        let neg_n = horizon_client_render::mesher::Vertex {
            normal: [-128, 0, 0, 0],
            ..lit
        };
        let conv_neg = convert_horizon_vertex(&neg_n);
        assert!((Vec3::from_array(conv_neg.normal) - (-Vec3::X)).length() < 1e-5);

        // Horizon full-bright emissive eyes preserve zero normal when `layer[16..24] != 0`.
        let emissive_eyes = horizon_client_render::mesher::Vertex {
            normal: [0, 0, 0, 0],
            layer: 1 << 16,
            ..lit
        };
        let conv_em = convert_horizon_vertex(&emissive_eyes);
        assert_eq!(conv_em.normal, [0.0, 0.0, 0.0]);

        // Packing non-emissive zero-normal quads synthesizes a valid geometric flat normal.
        let make_v = |pos: [f32; 3]| horizon_client_render::mesher::Vertex {
            pos,
            uv: [0.0, 0.0],
            layer: 0,
            color: 0xFFFF_FFFF,
            light: 0,
            normal: [0, 0, 0, 0],
            glint_uv: [0.0, 0.0],
        };
        let quad = [
            make_v([0.0, 0.0, 0.0]),
            make_v([1.0, 0.0, 0.0]),
            make_v([1.0, 1.0, 0.0]),
            make_v([0.0, 1.0, 0.0]),
        ];
        let mut packed = Vec::new();
        assert_eq!(pack_horizon_quad_vertices(&quad, &mut packed), 1);
        assert_eq!(packed.len(), 4 * ANIM_STAGE_VERTEX_STRIDE_BYTES);
        let nz = f32::from_le_bytes(packed[20..24].try_into().expect("4 bytes"));
        assert!((nz - 1.0).abs() < 1e-5, "expected +Z flat fallback normal, got nz={nz}");

        // Non-finite positions filter out the invalid quad cleanly.
        let bad_quad = [
            make_v([f32::NAN, 0.0, 0.0]),
            make_v([1.0, 0.0, 0.0]),
            make_v([1.0, 1.0, 0.0]),
            make_v([0.0, 1.0, 0.0]),
        ];
        packed.clear();
        assert_eq!(pack_horizon_quad_vertices(&bad_quad, &mut packed), 0);
        assert!(packed.is_empty());

        // Packing emissive-eye quads preserves zero normal so fs_mesh renders them full-bright.
        let em_quad = [emissive_eyes; 4];
        packed.clear();
        assert_eq!(pack_horizon_quad_vertices(&em_quad, &mut packed), 1);
        let nx = f32::from_le_bytes(packed[12..16].try_into().expect("4 bytes"));
        let ny = f32::from_le_bytes(packed[16..20].try_into().expect("4 bytes"));
        let nz = f32::from_le_bytes(packed[20..24].try_into().expect("4 bytes"));
        assert_eq!([nx, ny, nz], [0.0, 0.0, 0.0]);

        // StageLine builder emits 2 vertices for finite endpoints and skips non-finite lines.
        let mut line_verts = Vec::new();
        append_stage_line(
            &StageLine {
                a: Vec3::ZERO,
                b: Vec3::Y,
                color: [0.9, 0.9, 0.2, 1.0],
                on_top: true,
            },
            &mut line_verts,
        );
        assert_eq!(line_verts.len(), 2);
        append_stage_line(
            &StageLine {
                a: Vec3::NAN,
                b: Vec3::Y,
                color: [1.0; 4],
                on_top: false,
            },
            &mut line_verts,
        );
        assert_eq!(line_verts.len(), 2);
    }

    #[test]
    fn stage_size_clamping_and_rgba_validation_work() {
        assert_eq!(clamp_anim_stage_size(0, 12), [64, 64]);
        assert_eq!(clamp_anim_stage_size(960, 540), [960, 540]);
        assert_eq!(clamp_anim_stage_size(3840, 2160), [1920, 1200]);

        assert_eq!(valid_rgba_byte_len(0, 64, 16384), None);
        assert_eq!(valid_rgba_byte_len(64, 0, 16384), None);
        assert_eq!(valid_rgba_byte_len(64, 64, 100), None);
        assert_eq!(valid_rgba_byte_len(64, 64, 16384), Some(16384));

        let h1 = hash_rgba_payload(2, 2, &[1u8; 16]);
        let h2 = hash_rgba_payload(2, 2, &[2u8; 16]);
        assert_ne!(h1, h2);
    }
}
