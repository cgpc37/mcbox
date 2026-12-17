#![forbid(unsafe_code)]
#![allow(dead_code)]
//! Real GPU Offscreen Minecraft 26.3 Structure Preview & Thumbnail render pass (`wgpu 30.0.1` +
//! `egui_wgpu 0.38`).
//!
//! Converts any [`studio_world::Schematic`] into real Minecraft 26.3 3D block geometry using
//! Horizon's live [`BlockRegistry`], [`RenderAssets`] (`model_catalog`), and [`MeshTables`]
//! (with exact BlockState resolution, smart fence/wall/pane/bars auto-connection, interior
//! hidden-face culling, fluids, block-entity fallbacks, biome/fixed tinting, and warm emissive
//! lighting) and renders it directly on Horizon's shared `wgpu::Device` sampling Horizon's live
//! GPU block sprite arrays (`block_sprite_views()`):
//! - Primary interactive 360° orbit + scroll-zoom preview (`320×240`, registered once in
//!   [`SchematicPreviewPass::new`])
//! - Per-schematic cached library thumbnails (`80×80`, rendered on demand and cached by key)

use glam::{Mat4, Vec3};
use horizon_assets::model::Direction;
use horizon_client_render::{
    assets::RenderAssets,
    block_sprites::fluid_faces,
    mesher::{MeshTables, TintSource},
};
use horizon_core::position::BlockPos;
use horizon_world::registry::{BlockRegistry, BlockStateId};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use studio_world::Schematic;
use wgpu::util::DeviceExt;

/// Width in pixels of the primary interactive structure preview texture (4:3 studio showcase).
pub const PRIMARY_WIDTH: u32 = 320;
/// Height in pixels of the primary interactive structure preview texture (4:3 studio showcase).
pub const PRIMARY_HEIGHT: u32 = 240;
/// Side length in pixels of cached schematic library thumbnail textures (`80×80`).
pub const THUMBNAIL_SIZE: u32 = 80;
/// Canonical front-3/4 orbit yaw (radians) used for cached structure thumbnails.
const THUMBNAIL_YAW_RAD: f32 = 0.62;
/// Canonical front-3/4 orbit pitch (radians) used for cached structure thumbnails.
const THUMBNAIL_PITCH_RAD: f32 = 0.36;
/// Vertical field of view (degrees) for auto-framed perspective preview cameras.
const CAMERA_FOV_DEG: f32 = 34.0;
/// `egui_wgpu::Renderer::register_native_texture` expects gamma-encoded `Rgba8Unorm` textures.
pub(crate) const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Hardware 32-bit floating-point depth buffer format.
pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Maximum number of Horizon GPU block sprite `texture_2d_array` views bound in `@group(0)`.
pub(crate) const MAX_SPRITE_ARRAYS: usize = 8;
/// `SchematicGpuVertex` packed byte stride:
/// `pos(12) + normal(12) + uv(8) + color(16) + layer(4) + flags(4) = 56` bytes.
const SCHEMATIC_VERTEX_STRIDE_BYTES: usize = 56;
/// `SchematicPreviewUniforms` packed byte size:
/// `mat4x4(64) + 4 × vec4<f32>(64) + vec4<u32>(16) = 144` bytes.
const UNIFORM_BYTES: usize = 144;
/// Number of cells per axis on the studio turntable floor grid (`6×6` cells = 7 lines per axis).
const GRID_CELLS: usize = 6;
/// Total line vertices in the `6×6` turntable floor grid: `(7 + 7) lines × 2 verts = 28`.
const GRID_VERTEX_COUNT: usize = (GRID_CELLS + 1) * 4;
/// Initial reusable GPU vertex buffer capacity in bytes (4,096 verts = 1,024 quads).
const INITIAL_VERTEX_BUF_BYTES: u64 = (SCHEMATIC_VERTEX_STRIDE_BYTES * 4096) as u64;
/// Initial reusable GPU translucent vertex buffer capacity in bytes (512 verts = 128 quads).
const INITIAL_TRANSLUCENT_BUF_BYTES: u64 = (SCHEMATIC_VERTEX_STRIDE_BYTES * 512) as u64;
/// Initial reusable GPU quad index capacity (in quads; 6 `u32` indices per quad).
const INITIAL_INDEX_QUAD_CAP: usize = 1024;

/// Vertex flag bit 0: emissive light-source block (lantern, glowstone, torch, campfire, lava, etc.).
pub const FLAG_EMISSIVE: u32 = 1 << 0;
/// Vertex flag bit 1: disable Minecraft cardinal face darkening (e.g. lava or `quad.shade == false`).
pub const FLAG_UNSHADED: u32 = 1 << 1;

/// Inline WGSL shader for the Blender-dark studio backdrop vignette, circularly-faded turntable
/// floor grid, and real Minecraft 26.3 block-sprite-array opaque/cutout + translucent passes.
const SCHEMATIC_PREVIEW_WGSL: &str = r#"
struct SchematicPreviewUniforms {
    mvp: mat4x4<f32>,
    // xyz = camera world position, w = 1.0 when rendering 80x80 thumbnail else 0.0
    camera_pos: vec4<f32>,
    // xyz = normalized warm upper-front-right key light direction
    key_dir: vec4<f32>,
    // xyz = normalized cool soft back-left fill light direction
    fill_dir: vec4<f32>,
    // xy = floor grid center (x, z), z = grid half extent, w = grid alpha multiplier
    grid_params: vec4<f32>,
    // x = sprite_split (layers per array), y = active array count, z/w = reserved
    sprite_params: vec4<u32>,
};

@group(0) @binding(0) var<uniform> u: SchematicPreviewUniforms;
@group(0) @binding(1) var sprites_0: texture_2d_array<f32>;
@group(0) @binding(2) var sprites_1: texture_2d_array<f32>;
@group(0) @binding(3) var sprites_2: texture_2d_array<f32>;
@group(0) @binding(4) var sprites_3: texture_2d_array<f32>;
@group(0) @binding(5) var sprites_4: texture_2d_array<f32>;
@group(0) @binding(6) var sprites_5: texture_2d_array<f32>;
@group(0) @binding(7) var sprites_6: texture_2d_array<f32>;
@group(0) @binding(8) var sprites_7: texture_2d_array<f32>;
@group(0) @binding(9) var samp: sampler;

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
    // Calm Blender-dark studio vignette (#1D1F24 base with soft center lift so both dark
    // deepslate and bright quartz structures pop crisply).
    let centered = (in.uv - vec2<f32>(0.5, 0.46)) * vec2<f32>(1.15, 1.05);
    let radial = clamp(length(centered), 0.0, 1.0);
    let vignette = 1.0 - smoothstep(0.08, 0.95, radial);
    let edge_col = vec3<f32>(0.094, 0.102, 0.122);
    let mid_col = vec3<f32>(0.152, 0.163, 0.192);
    let horizon = smoothstep(0.0, 1.0, 1.0 - abs(in.uv.y - 0.58) * 1.65) * 0.018;
    let rgb = mix(edge_col, mid_col, vignette) + vec3<f32>(horizon * 0.85, horizon * 0.92, horizon * 1.10);
    return vec4<f32>(rgb, 1.0);
}

struct BlockVsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) layer: u32,
    @location(5) flags: u32,
};

struct BlockVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) @interpolate(flat) layer: u32,
    @location(5) @interpolate(flat) flags: u32,
};

@vertex
fn vs_block(in: BlockVsIn) -> BlockVsOut {
    var out: BlockVsOut;
    out.clip_pos = u.mvp * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.world_normal = in.normal;
    out.uv = in.uv;
    out.color = in.color;
    out.layer = in.layer;
    out.flags = in.flags;
    return out;
}

@vertex
fn vs_grid(in: BlockVsIn) -> BlockVsOut {
    var out: BlockVsOut;
    out.clip_pos = u.mvp * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    out.uv = in.uv;
    out.color = in.color;
    out.layer = 0u;
    out.flags = 0u;
    return out;
}

fn sample_block_sprite(uv: vec2<f32>, layer: u32) -> vec4<f32> {
    let split = max(u.sprite_params.x, 1u);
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

fn shade_block(texel: vec4<f32>, in: BlockVsOut) -> vec4<f32> {
    let base_rgb = texel.rgb * in.color.rgb;
    let out_alpha = texel.a * in.color.a;
    let is_emissive = (in.flags & 1u) != 0u;
    let is_unshaded = (in.flags & 2u) != 0u;

    if (is_emissive && is_unshaded) {
        let warm = base_rgb * vec3<f32>(1.08, 1.03, 0.94) + vec3<f32>(0.07, 0.035, 0.008);
        return vec4<f32>(clamp(warm, vec3<f32>(0.0), vec3<f32>(1.0)), out_alpha);
    }

    var n = in.world_normal;
    let n_len_sq = dot(n, n);
    if (n_len_sq < 0.0001) {
        n = vec3<f32>(0.0, 1.0, 0.0);
    } else {
        n = normalize(n);
    }

    let to_cam = u.camera_pos.xyz - in.world_pos;
    let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), normalize(to_cam), dot(to_cam, to_cam) > 1e-8);
    // Double-sided normal flip so thin cutout faces (lantern chains, fences, leaves, flowers,
    // campfires, grass) shade cleanly from both sides and never vanish from behind.
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }

    // Authentic Minecraft directional face shading (top > N/S > E/W > bottom).
    var mc_face_shade = 1.0;
    if (!is_unshaded) {
        let abs_n = abs(n);
        let up_down = select(0.55, 1.00, n.y >= 0.0);
        let horiz = select(0.84, 0.72, abs_n.x > abs_n.z);
        mc_face_shade = mix(horiz, up_down, clamp(abs_n.y, 0.0, 1.0));
    }

    // 2-light warm key / cool fill studio lighting + subtle cool rim matching EntityPreviewPass.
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

    // Safe Fresnel avoiding pow(0.0, y) UB across DX12/Vulkan/Metal backends.
    let f1 = 1.0 - clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = f1 * f1 * sqrt(max(f1, 0.0));
    let rim_light = vec3<f32>(0.74, 0.84, 1.00) * (fresnel * 0.11);

    var shaded = base_rgb * combined_lit + rim_light * (0.24 + 0.76 * base_rgb);

    // Emissive lift on lanterns, glowstone, torches, sea lanterns, shroomlights, campfires
    // (preserves hue so yellow lanterns glow warm gold and soul/sea lanterns glow luminous cyan).
    if (is_emissive) {
        let emissive_base = base_rgb * 1.06;
        shaded = mix(shaded, emissive_base, 0.72) + base_rgb * 0.06;
    }

    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), out_alpha);
}

@fragment
fn fs_block_opaque(in: BlockVsOut) -> @location(0) vec4<f32> {
    let texel = sample_block_sprite(in.uv, in.layer);
    let out_alpha = texel.a * in.color.a;
    if (out_alpha < 0.1) {
        discard;
    }
    let shaded = shade_block(texel, in);
    return vec4<f32>(shaded.rgb, 1.0);
}

@fragment
fn fs_block_translucent(in: BlockVsOut) -> @location(0) vec4<f32> {
    let texel = sample_block_sprite(in.uv, in.layer);
    let out_alpha = texel.a * in.color.a;
    if (out_alpha < 0.02) {
        discard;
    }
    return shade_block(texel, in);
}

@fragment
fn fs_grid(in: BlockVsOut) -> @location(0) vec4<f32> {
    let delta = in.world_pos.xz - u.grid_params.xy;
    let half_ext = max(u.grid_params.z, 0.05);
    let dist_norm = length(delta) / half_ext;
    let radial_fade = 1.0 - smoothstep(0.62, 1.08, dist_norm);
    let alpha = in.color.a * u.grid_params.w * radial_fade;
    if (alpha < 0.01) {
        discard;
    }
    return vec4<f32>(in.color.rgb, alpha);
}
"#;

/// Packed GPU vertex layout matching `BlockVsIn` in [`SCHEMATIC_PREVIEW_WGSL`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SchematicGpuVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub layer: u32,
    pub flags: u32,
}

impl SchematicGpuVertex {
    #[inline]
    fn push_le_bytes(self, out: &mut Vec<u8>) {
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
        out.extend_from_slice(&self.flags.to_le_bytes());
    }
}

/// CPU-extracted real Minecraft 26.3 structure mesh ready for [`SchematicPreviewPass`] upload.
///
/// Every 4 consecutive vertices in `opaque_verts` and `translucent_verts` form one quad.
#[derive(Clone, Debug, Default)]
pub struct SchematicPreviewMesh {
    /// Opaque and alpha-cutout quads (4 vertices per quad).
    pub opaque_verts: Vec<SchematicGpuVertex>,
    /// Translucent quads (stained glass, water, ice, slime, honey; 4 vertices per quad).
    pub translucent_verts: Vec<SchematicGpuVertex>,
    /// Tight world-space minimum corner of emitted geometry.
    pub bounds_min: Vec3,
    /// Tight world-space maximum corner of emitted geometry.
    pub bounds_max: Vec3,
    /// Number of non-air resolved blocks in the schematic.
    pub block_count: usize,
    /// Total number of emitted quads across opaque + translucent passes.
    pub quad_count: usize,
}

impl SchematicPreviewMesh {
    /// Returns `true` when this mesh has no opaque or translucent geometry to draw.
    pub fn is_empty(&self) -> bool {
        self.opaque_verts.is_empty() && self.translucent_verts.is_empty()
    }
}

/// Horizontal auto-connection category for schematic blocks whose connection states were not
/// explicitly specified in the schematic palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NeighborConnectKind {
    None,
    Fence,
    Wall,
    PaneOrBars,
}

pub(crate) struct ParsedPaletteEntry {
    pub(crate) base_name: String,
    pub(crate) props: Vec<(String, String)>,
    pub(crate) base_state_id: BlockStateId,
    pub(crate) is_opaque_full_cube: bool,
    pub(crate) connect_kind: NeighborConnectKind,
    pub(crate) has_explicit_connections: bool,
}

/// Builds an authentic Minecraft 26.3 3D preview mesh from `schem` using Horizon's live
/// [`BlockRegistry`], [`RenderAssets`] (`model_catalog`), and [`MeshTables`].
///
/// Applies `(rotation_steps, flip_x, flip_z)` first so the preview matches placement transforms
/// 1:1, automatically connects fences/walls/panes/bars to adjacent blocks when not explicitly
/// specified, culls hidden interior faces, handles fluids & block-entity-only blocks, applies
/// Overworld Plains biome & fixed tints, and marks emissive light blocks for warm studio glow.
pub fn build_schematic_preview_mesh(
    schem: &Schematic,
    rotation_steps: u8,
    flip_x: bool,
    flip_z: bool,
    registry: &BlockRegistry,
    render_assets: &RenderAssets,
    tables: &MeshTables,
) -> SchematicPreviewMesh {
    let active: Cow<'_, Schematic> = if !rotation_steps.is_multiple_of(4) || flip_x || flip_z {
        Cow::Owned(schem.transformed(rotation_steps, flip_x, flip_z))
    } else {
        Cow::Borrowed(schem)
    };

    // 1. Pre-parse and resolve each palette entry once.
    let parsed_palette: Vec<Option<ParsedPaletteEntry>> = active
        .palette
        .iter()
        .map(|raw| {
            let (base_name, props) = parse_block_state_spec(raw)?;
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
        })
        .collect();

    // 2. Build fast spatial lookup map `(x, y, z) -> (BlockStateId, &ParsedPaletteEntry, palette_idx)`.
    let mut voxel_map: HashMap<(i32, i32, i32), usize> =
        HashMap::with_capacity(active.voxels.len());
    for &[x, y, z, pid] in &active.voxels {
        let pidx = usize::from(pid);
        if parsed_palette.get(pidx).and_then(Option::as_ref).is_some() {
            voxel_map.insert((i32::from(x), i32::from(y), i32::from(z)), pidx);
        }
    }

    let block_count = voxel_map.len();
    if block_count == 0 {
        let sx = active.size[0].max(1) as f32;
        let sy = active.size[1].max(1) as f32;
        let sz = active.size[2].max(1) as f32;
        return SchematicPreviewMesh {
            opaque_verts: Vec::new(),
            translucent_verts: Vec::new(),
            bounds_min: Vec3::ZERO,
            bounds_max: Vec3::new(sx, sy, sz),
            block_count: 0,
            quad_count: 0,
        };
    }

    // Deterministic voxel order `(y, z, x)` for stable vertex generation.
    let mut ordered: Vec<((i32, i32, i32), usize)> =
        voxel_map.iter().map(|(&pos, &pidx)| (pos, pidx)).collect();
    ordered.sort_unstable_by_key(|&((x, y, z), _)| (y, z, x));

    let mut opaque_verts: Vec<SchematicGpuVertex> = Vec::with_capacity(block_count * 12);
    let mut translucent_verts: Vec<SchematicGpuVertex> = Vec::new();
    let mut bounds_min = Vec3::splat(f32::INFINITY);
    let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);

    // Memoize connected `(palette_idx, neighbor_mask)` -> `BlockStateId`.
    let mut connected_cache: HashMap<(usize, u8), BlockStateId> = HashMap::new();

    for ((x, y, z), pidx) in ordered {
        let Some(entry) = parsed_palette[pidx].as_ref() else {
            continue;
        };

        let state_id = resolve_connected_state(
            (x, y, z),
            pidx,
            entry,
            &voxel_map,
            &parsed_palette,
            registry,
            &mut connected_cache,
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
                let alpha = if translucent { 0.78 } else { 1.0 };
                let same_above = voxel_map
                    .get(&(x, y + 1, z))
                    .and_then(|&np| parsed_palette[np].as_ref())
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
                        && let Some(nbr) = parsed_palette[np].as_ref()
                        && (nbr.base_name == entry.base_name || nbr.is_opaque_full_cube)
                    {
                        continue;
                    }
                    emit_box_face(
                        origin,
                        from,
                        to,
                        dir,
                        layer,
                        [tint[0], tint[1], tint[2], alpha],
                        flags,
                        target,
                        &mut bounds_min,
                        &mut bounds_max,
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
                            && let Some(nbr) = parsed_palette[np].as_ref()
                        {
                            let cull_same_glass = (face.translucent || self_glass_like)
                                && nbr.base_name == entry.base_name;
                            if nbr.is_opaque_full_cube || cull_same_glass {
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
                        let world = Vec3::new(
                            base_pos.x + local[0],
                            base_pos.y + local[1],
                            base_pos.z + local[2],
                        );
                        if world.is_finite() {
                            bounds_min = bounds_min.min(world);
                            bounds_max = bounds_max.max(world);
                        }
                        let raw_uv = face.quad.uv[i];
                        let uv = [
                            if raw_uv[0].is_finite() { raw_uv[0] } else { 0.0 },
                            if raw_uv[1].is_finite() { raw_uv[1] } else { 0.0 },
                        ];
                        target.push(SchematicGpuVertex {
                            pos: world.to_array(),
                            normal,
                            uv,
                            color: [tint[0], tint[1], tint[2], 1.0],
                            layer: face.layer,
                            flags,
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
            let boxes = synthetic_block_entity_boxes(&entry.base_name, &entry.props);
            for (from, to) in boxes {
                for dir in Direction::ALL {
                    emit_box_face(
                        origin,
                        from,
                        to,
                        dir,
                        particle_layer,
                        [tint[0], tint[1], tint[2], 1.0],
                        flags,
                        &mut opaque_verts,
                        &mut bounds_min,
                        &mut bounds_max,
                    );
                }
            }
        }
    }

    if !bounds_min.is_finite() || !bounds_max.is_finite() {
        bounds_min = Vec3::ZERO;
        bounds_max = Vec3::new(
            active.size[0].max(1) as f32,
            active.size[1].max(1) as f32,
            active.size[2].max(1) as f32,
        );
    }

    let quad_count = (opaque_verts.len() + translucent_verts.len()) / 4;
    SchematicPreviewMesh {
        opaque_verts,
        translucent_verts,
        bounds_min,
        bounds_max,
        block_count,
        quad_count,
    }
}

/// Owned offscreen color render target plus its `egui::TextureId`.
struct RenderTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    tex_id: egui::TextureId,
    rendered_generation: u64,
}

/// 16-byte-aligned uniform block matching `SchematicPreviewUniforms` in [`SCHEMATIC_PREVIEW_WGSL`].
#[derive(Clone, Copy, Debug)]
struct SchematicPreviewUniforms {
    mvp: [f32; 16],
    camera_pos: [f32; 4],
    key_dir: [f32; 4],
    fill_dir: [f32; 4],
    grid_params: [f32; 4],
    sprite_params: [u32; 4],
}

impl SchematicPreviewUniforms {
    fn to_le_bytes(self) -> [u8; UNIFORM_BYTES] {
        let mut out = [0u8; UNIFORM_BYTES];
        let mut offset = 0usize;
        let float_slices: [&[f32]; 5] = [
            &self.mvp,
            &self.camera_pos,
            &self.key_dir,
            &self.fill_dir,
            &self.grid_params,
        ];
        for slice in float_slices {
            for &f in slice {
                out[offset..offset + 4].copy_from_slice(&f.to_le_bytes());
                offset += 4;
            }
        }
        for u in self.sprite_params {
            out[offset..offset + 4].copy_from_slice(&u.to_le_bytes());
            offset += 4;
        }
        out
    }
}

/// Computed auto-framing orbit camera & turntable grid parameters for a single structure render.
#[derive(Clone, Copy, Debug)]
struct FramingCamera {
    mvp: Mat4,
    eye: Vec3,
    center: Vec3,
    key_dir: Vec3,
    fill_dir: Vec3,
    floor_y: f32,
    grid_half_extent: f32,
}

/// Offscreen GPU renderer turning [`SchematicPreviewMesh`] structures + Horizon's live GPU block
/// sprite arrays into crisp `egui::TextureId` interactive previews (`320×240`) and cached library
/// thumbnails (`80×80`).
pub struct SchematicPreviewPass {
    primary_target: RenderTarget,
    _primary_depth_tex: wgpu::Texture,
    primary_depth_view: wgpu::TextureView,
    _thumb_depth_tex: wgpu::Texture,
    thumb_depth_view: wgpu::TextureView,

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
    opaque_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,

    opaque_vertex_buf: wgpu::Buffer,
    opaque_vertex_buf_cap: u64,
    translucent_vertex_buf: wgpu::Buffer,
    translucent_vertex_buf_cap: u64,
    index_buf: wgpu::Buffer,
    index_quad_cap: usize,
    grid_vertex_buf: wgpu::Buffer,

    scratch_opaque_bytes: Vec<u8>,
    scratch_translucent_bytes: Vec<u8>,
    scratch_translucent_order: Vec<(usize, f32)>,
    scratch_grid_bytes: Vec<u8>,

    thumbnails: BTreeMap<String, RenderTarget>,
}

impl SchematicPreviewPass {
    /// Initializes the GPU structure preview pass on Horizon's shared `wgpu::Device` & `egui-wgpu`
    /// renderer using Horizon's live block sprite array views.
    ///
    /// Accepts `block_sprite_sampler` for caller parity with Horizon's `Renderer`; internally
    /// binds a nearest-neighbor mip-0 sampler so Minecraft pixel-art texels stay razor-sharp
    /// without linear cutout fringes.
    pub fn new(
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        block_sprite_views: &[wgpu::TextureView],
        _block_sprite_sampler: &wgpu::Sampler,
        sprite_split: u32,
        sprite_views_generation: u64,
    ) -> Self {
        let primary_target = create_color_target(
            device,
            egui_renderer,
            PRIMARY_WIDTH,
            PRIMARY_HEIGHT,
            "studio_schematic_preview_primary",
            sprite_views_generation,
        );
        let (primary_depth_tex, primary_depth_view) = create_depth_target(
            device,
            PRIMARY_WIDTH,
            PRIMARY_HEIGHT,
            "studio_schematic_preview_primary_depth",
        );
        let (thumb_depth_tex, thumb_depth_view) = create_depth_target(
            device,
            THUMBNAIL_SIZE,
            THUMBNAIL_SIZE,
            "studio_schematic_preview_thumb_depth",
        );

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("studio_schematic_preview_nearest_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_schematic_preview_uniforms"),
            size: UNIFORM_BYTES as u64,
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
            label: Some("studio_schematic_preview_shader"),
            source: wgpu::ShaderSource::Wgsl(SCHEMATIC_PREVIEW_WGSL.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("studio_schematic_preview_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let bg_pipeline = create_backdrop_pipeline(device, &pipeline_layout, &shader);
        let opaque_pipeline = create_opaque_block_pipeline(device, &pipeline_layout, &shader);
        let translucent_pipeline =
            create_translucent_block_pipeline(device, &pipeline_layout, &shader);
        let grid_pipeline = create_grid_pipeline(device, &pipeline_layout, &shader);

        let opaque_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_schematic_preview_opaque_verts"),
            size: INITIAL_VERTEX_BUF_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let translucent_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_schematic_preview_translucent_verts"),
            size: INITIAL_TRANSLUCENT_BUF_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let index_buf = create_quad_index_buffer(device, INITIAL_INDEX_QUAD_CAP);
        let grid_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_schematic_preview_grid_verts"),
            size: (GRID_VERTEX_COUNT * SCHEMATIC_VERTEX_STRIDE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            primary_target,
            _primary_depth_tex: primary_depth_tex,
            primary_depth_view,
            _thumb_depth_tex: thumb_depth_tex,
            thumb_depth_view,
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
            opaque_pipeline,
            translucent_pipeline,
            grid_pipeline,
            opaque_vertex_buf,
            opaque_vertex_buf_cap: INITIAL_VERTEX_BUF_BYTES,
            translucent_vertex_buf,
            translucent_vertex_buf_cap: INITIAL_TRANSLUCENT_BUF_BYTES,
            index_buf,
            index_quad_cap: INITIAL_INDEX_QUAD_CAP,
            grid_vertex_buf,
            scratch_opaque_bytes: Vec::with_capacity(INITIAL_VERTEX_BUF_BYTES as usize),
            scratch_translucent_bytes: Vec::with_capacity(INITIAL_TRANSLUCENT_BUF_BYTES as usize),
            scratch_translucent_order: Vec::new(),
            scratch_grid_bytes: Vec::with_capacity(
                GRID_VERTEX_COUNT * SCHEMATIC_VERTEX_STRIDE_BYTES,
            ),
            thumbnails: BTreeMap::new(),
        }
    }

    /// Rebuilds the sprite bind group if Horizon's `sprite_views_generation` or `sprite_split`
    /// changed (for example after a resource-pack reload or mipmap setting change).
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

    /// Returns the registered `egui::TextureId` of the primary `320×240` interactive orbit target.
    pub fn primary_texture_id(&self) -> egui::TextureId {
        self.primary_target.tex_id
    }

    /// Looks up a previously rendered `80×80` library thumbnail `egui::TextureId` by key.
    pub fn thumbnail_texture_id(&self, key: &str) -> Option<egui::TextureId> {
        self.thumbnails.get(key).map(|t| t.tex_id)
    }

    /// Cleanly frees all cached library thumbnail textures from `egui_renderer` and GPU memory
    /// (for example on resource-pack reload).
    pub fn clear_thumbnails(&mut self, egui_renderer: &mut egui_wgpu::Renderer) {
        for (_, target) in std::mem::take(&mut self.thumbnails) {
            egui_renderer.free_texture(&target.tex_id);
        }
    }

    /// Renders `mesh` into the primary `320×240` interactive orbit preview target at
    /// `(yaw, pitch, zoom)`.
    pub fn render_primary(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &SchematicPreviewMesh,
        yaw: f32,
        pitch: f32,
        zoom: f32,
    ) {
        self.render_into_slot(
            device,
            queue,
            TargetSlot::Primary,
            mesh,
            yaw,
            pitch,
            zoom,
            PRIMARY_WIDTH as f32 / PRIMARY_HEIGHT as f32,
            false,
        );
    }

    /// Renders and caches an `80×80` 3D library thumbnail for `key`, returning its registered
    /// `egui::TextureId`. Re-renders in place if Horizon's sprite generation changed since the
    /// thumbnail was last baked.
    pub fn render_thumbnail(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        egui_renderer: &mut egui_wgpu::Renderer,
        key: &str,
        mesh: &SchematicPreviewMesh,
    ) -> egui::TextureId {
        if let Some(existing) = self.thumbnails.get(key)
            && existing.rendered_generation == self.sprite_views_generation
        {
            return existing.tex_id;
        }

        let tex_id = if let Some(existing) = self.thumbnails.get_mut(key) {
            existing.rendered_generation = self.sprite_views_generation;
            existing.tex_id
        } else {
            let target = create_color_target(
                device,
                egui_renderer,
                THUMBNAIL_SIZE,
                THUMBNAIL_SIZE,
                "studio_schematic_thumb_color",
                self.sprite_views_generation,
            );
            let tid = target.tex_id;
            self.thumbnails.insert(key.to_owned(), target);
            tid
        };

        self.render_into_slot(
            device,
            queue,
            TargetSlot::Thumbnail(key),
            mesh,
            THUMBNAIL_YAW_RAD,
            THUMBNAIL_PITCH_RAD,
            1.0,
            1.0,
            true,
        );
        tex_id
    }

    fn render_into_slot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot: TargetSlot<'_>,
        mesh: &SchematicPreviewMesh,
        yaw: f32,
        pitch: f32,
        zoom: f32,
        aspect: f32,
        is_thumbnail: bool,
    ) {
        let cam = compute_auto_frame_camera(
            mesh.bounds_min,
            mesh.bounds_max,
            yaw,
            pitch,
            zoom,
            aspect,
        );

        let grid_alpha = if is_thumbnail { 0.26 } else { 0.68 };
        let uniforms = SchematicPreviewUniforms {
            mvp: cam.mvp.to_cols_array(),
            camera_pos: [
                cam.eye.x,
                cam.eye.y,
                cam.eye.z,
                if is_thumbnail { 1.0 } else { 0.0 },
            ],
            key_dir: [cam.key_dir.x, cam.key_dir.y, cam.key_dir.z, 0.0],
            fill_dir: [cam.fill_dir.x, cam.fill_dir.y, cam.fill_dir.z, 0.0],
            grid_params: [cam.center.x, cam.center.z, cam.grid_half_extent, grid_alpha],
            sprite_params: [self.sprite_split, self.sprite_array_count, 0, 0],
        };
        queue.write_buffer(&self.uniform_buffer, 0, &uniforms.to_le_bytes());

        // Pack opaque/cutout quads
        let opaque_quads = pack_vertices(&mesh.opaque_verts, &mut self.scratch_opaque_bytes);
        if opaque_quads > 0 {
            let needed = self.scratch_opaque_bytes.len() as u64;
            if needed > self.opaque_vertex_buf_cap {
                let new_cap = needed.next_power_of_two().max(INITIAL_VERTEX_BUF_BYTES);
                self.opaque_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_schematic_preview_opaque_verts"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.opaque_vertex_buf_cap = new_cap;
            }
            queue.write_buffer(&self.opaque_vertex_buf, 0, &self.scratch_opaque_bytes);
        }

        // Pack translucent quads sorted back-to-front relative to camera eye
        let translucent_quads = pack_translucent_sorted(
            &mesh.translucent_verts,
            cam.eye,
            &mut self.scratch_translucent_order,
            &mut self.scratch_translucent_bytes,
        );
        if translucent_quads > 0 {
            let needed = self.scratch_translucent_bytes.len() as u64;
            if needed > self.translucent_vertex_buf_cap {
                let new_cap = needed
                    .next_power_of_two()
                    .max(INITIAL_TRANSLUCENT_BUF_BYTES);
                self.translucent_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_schematic_preview_translucent_verts"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.translucent_vertex_buf_cap = new_cap;
            }
            queue.write_buffer(
                &self.translucent_vertex_buf,
                0,
                &self.scratch_translucent_bytes,
            );
        }

        let max_quads = opaque_quads.max(translucent_quads);
        if max_quads > self.index_quad_cap {
            let new_quad_cap = max_quads.next_power_of_two().max(INITIAL_INDEX_QUAD_CAP);
            self.index_buf = create_quad_index_buffer(device, new_quad_cap);
            self.index_quad_cap = new_quad_cap;
        }

        // Pack studio turntable floor grid right beneath `bounds_min.y`
        pack_floor_grid_vertices(
            [cam.center.x, cam.center.z],
            cam.floor_y,
            cam.grid_half_extent,
            &mut self.scratch_grid_bytes,
        );
        queue.write_buffer(&self.grid_vertex_buf, 0, &self.scratch_grid_bytes);

        let (color_view, depth_view) = match slot {
            TargetSlot::Primary => (&self.primary_target.view, &self.primary_depth_view),
            TargetSlot::Thumbnail(key) => {
                let Some(thumb) = self.thumbnails.get(key) else {
                    return;
                };
                (&thumb.view, &self.thumb_depth_view)
            }
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("studio_schematic_preview_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_schematic_preview_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 29.0 / 255.0,
                            g: 31.0 / 255.0,
                            b: 36.0 / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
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

            // 1. Studio vignette backdrop (depth write disabled, always passes).
            pass.set_pipeline(&self.bg_pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);

            // 2. Opaque & alpha-cutout Minecraft 26.3 blocks (depth test & depth write enabled).
            if opaque_quads > 0 {
                let index_count = (opaque_quads * 6) as u32;
                pass.set_pipeline(&self.opaque_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, self.opaque_vertex_buf.slice(..));
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..index_count, 0, 0..1);
            }

            // 3. Subtle 6x6 studio turntable floor grid beneath the structure (depth-tested).
            pass.set_pipeline(&self.grid_pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_vertex_buffer(0, self.grid_vertex_buf.slice(..));
            pass.draw(0..GRID_VERTEX_COUNT as u32, 0..1);

            // 4. Back-to-front sorted translucent blocks (stained glass, water, ice; depth write off).
            if translucent_quads > 0 {
                let index_count = (translucent_quads * 6) as u32;
                pass.set_pipeline(&self.translucent_pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, self.translucent_vertex_buf.slice(..));
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..index_count, 0, 0..1);
            }
        }

        queue.submit(Some(encoder.finish()));
    }
}

enum TargetSlot<'a> {
    Primary,
    Thumbnail(&'a str),
}

// ============================================================================
// BlockState Parsing, Auto-Connection & Minecraft 26.3 Geometry Helpers
// ============================================================================

/// Strips an optional namespace prefix (e.g. `"minecraft:oak_fence"` -> `"oak_fence"`).
#[inline]
fn strip_namespace(id: &str) -> &str {
    id.rsplit_once(':').map_or(id, |(_, name)| name)
}

/// Parses a Minecraft BlockState string like `"minecraft:lantern[hanging=true]"` or `"stone_bricks"`
/// into `(canonical_block_name, properties)`. Returns `None` for air and technical invisible blocks.
pub(crate) fn parse_block_state_spec(raw: &str) -> Option<(String, Vec<(String, String)>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (raw_name, raw_props) = match trimmed.find('[') {
        Some(idx) => {
            let name_part = trimmed[..idx].trim();
            let rest = trimmed[idx + 1..].trim();
            let inner = rest.strip_suffix(']').unwrap_or(rest);
            (name_part, inner)
        }
        None => (trimmed, ""),
    };

    if raw_name.is_empty() {
        return None;
    }

    let lower_name = raw_name.to_ascii_lowercase();
    let canonical_name = if lower_name.contains(':') {
        lower_name
    } else {
        format!("minecraft:{lower_name}")
    };

    if is_air_or_invisible(&canonical_name) {
        return None;
    }

    let mut props = Vec::new();
    if !raw_props.is_empty() {
        for pair in raw_props.split(',') {
            let pair = pair.trim();
            if let Some((k, v)) = pair.split_once('=') {
                let kt = k.trim().to_ascii_lowercase();
                let vt = v.trim().to_ascii_lowercase();
                if !kt.is_empty() && !vt.is_empty() {
                    if let Some(existing) = props.iter_mut().find(|(ek, _)| *ek == kt) {
                        existing.1 = vt;
                    } else {
                        props.push((kt, vt));
                    }
                }
            }
        }
    }

    Some((canonical_name, props))
}

#[inline]
fn is_air_or_invisible(canonical_name: &str) -> bool {
    matches!(
        strip_namespace(canonical_name),
        "air"
            | "cave_air"
            | "void_air"
            | "structure_void"
            | "barrier"
            | "light"
            | "moving_piston"
    )
}

/// Resolves `(canonical_name, props)` against Horizon's [`BlockRegistry`], gracefully ignoring
/// unknown or invalid property keys/values and falling back to `default_state` when needed.
pub(crate) fn resolve_block_state(
    registry: &BlockRegistry,
    canonical_name: &str,
    props: &[(&str, &str)],
) -> Option<BlockStateId> {
    if props.is_empty() {
        return registry.default_state(canonical_name);
    }
    registry
        .tolerant_state_id(canonical_name, props)
        .or_else(|| registry.default_state(canonical_name))
}

#[inline]
pub(crate) fn classify_connect_kind(base_name: &str) -> NeighborConnectKind {
    let short = strip_namespace(base_name);
    if short.ends_with("_fence") {
        NeighborConnectKind::Fence
    } else if short.ends_with("_wall") {
        NeighborConnectKind::Wall
    } else if short.ends_with("_pane") || short == "iron_bars" || short.ends_with("_bars") {
        NeighborConnectKind::PaneOrBars
    } else {
        NeighborConnectKind::None
    }
}

#[inline]
pub(crate) fn has_explicit_horizontal_connections(props: &[(String, String)]) -> bool {
    props.iter().any(|(k, v)| {
        matches!(k.as_str(), "north" | "south" | "east" | "west")
            && !matches!(v.as_str(), "false" | "none")
    })
}

/// Determines whether a connectable block (`*_fence`, `*_wall`, `*_pane`, `*_bars`) should
/// auto-connect horizontally to `neighbor_name`.
pub(crate) fn should_connect_neighbor(
    self_name: &str,
    neighbor_name: &str,
    neighbor_opaque_full_cube: bool,
) -> bool {
    let kind = classify_connect_kind(self_name);
    if kind == NeighborConnectKind::None {
        return false;
    }
    let self_short = strip_namespace(self_name);
    let nbr_short = strip_namespace(neighbor_name);

    // Vanilla excludes leaves, pumpkins/melons, and barriers from fence/pane connections even if solid.
    let solid_connectable = neighbor_opaque_full_cube
        && !nbr_short.ends_with("_leaves")
        && !matches!(
            nbr_short,
            "barrier" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "pumpkin"
        );

    match kind {
        NeighborConnectKind::Fence => {
            if solid_connectable || nbr_short.ends_with("_fence_gate") {
                return true;
            }
            if nbr_short.ends_with("_fence") {
                let self_nether = self_short == "nether_brick_fence";
                let nbr_nether = nbr_short == "nether_brick_fence";
                return self_nether == nbr_nether;
            }
            false
        }
        NeighborConnectKind::Wall => {
            solid_connectable
                || nbr_short.ends_with("_wall")
                || nbr_short.ends_with("_fence_gate")
                || nbr_short.ends_with("_pane")
                || nbr_short == "iron_bars"
                || nbr_short.ends_with("_bars")
        }
        NeighborConnectKind::PaneOrBars => {
            solid_connectable
                || nbr_short.ends_with("_pane")
                || nbr_short == "iron_bars"
                || nbr_short.ends_with("_bars")
                || nbr_short.ends_with("_wall")
                || nbr_short == "glass"
                || nbr_short == "tinted_glass"
                || nbr_short.ends_with("_stained_glass")
        }
        NeighborConnectKind::None => false,
    }
}

pub(crate) fn resolve_connected_state(
    pos: (i32, i32, i32),
    pidx: usize,
    entry: &ParsedPaletteEntry,
    voxel_map: &HashMap<(i32, i32, i32), usize>,
    parsed_palette: &[Option<ParsedPaletteEntry>],
    registry: &BlockRegistry,
    cache: &mut HashMap<(usize, u8), BlockStateId>,
) -> BlockStateId {
    if entry.connect_kind == NeighborConnectKind::None || entry.has_explicit_connections {
        return entry.base_state_id;
    }

    let (x, y, z) = pos;
    let check_dir = |dx: i32, dz: i32| -> bool {
        voxel_map
            .get(&(x + dx, y, z + dz))
            .and_then(|&np| parsed_palette[np].as_ref())
            .is_some_and(|nbr| {
                should_connect_neighbor(&entry.base_name, &nbr.base_name, nbr.is_opaque_full_cube)
            })
    };

    let north = check_dir(0, -1);
    let south = check_dir(0, 1);
    let east = check_dir(1, 0);
    let west = check_dir(-1, 0);

    let above_solid = if entry.connect_kind == NeighborConnectKind::Wall {
        voxel_map
            .get(&(x, y + 1, z))
            .and_then(|&np| parsed_palette[np].as_ref())
            .is_some_and(|nbr| {
                nbr.is_opaque_full_cube || strip_namespace(&nbr.base_name).ends_with("_wall")
            })
    } else {
        false
    };

    let mask = u8::from(north)
        | (u8::from(south) << 1)
        | (u8::from(east) << 2)
        | (u8::from(west) << 3)
        | (u8::from(above_solid) << 4);

    if let Some(&cached) = cache.get(&(pidx, mask)) {
        return cached;
    }

    let mut props: Vec<(&str, &str)> = Vec::with_capacity(entry.props.len() + 5);
    for (k, v) in &entry.props {
        if !matches!(k.as_str(), "north" | "south" | "east" | "west" | "up") {
            props.push((k.as_str(), v.as_str()));
        }
    }

    match entry.connect_kind {
        NeighborConnectKind::Fence | NeighborConnectKind::PaneOrBars => {
            props.push(("north", if north { "true" } else { "false" }));
            props.push(("south", if south { "true" } else { "false" }));
            props.push(("east", if east { "true" } else { "false" }));
            props.push(("west", if west { "true" } else { "false" }));
        }
        NeighborConnectKind::Wall => {
            let side_val = |connected: bool| {
                if !connected {
                    "none"
                } else if above_solid {
                    "tall"
                } else {
                    "low"
                }
            };
            let straight = (north && south && !east && !west) || (east && west && !north && !south);
            let up = !straight || above_solid;
            props.push(("north", side_val(north)));
            props.push(("south", side_val(south)));
            props.push(("east", side_val(east)));
            props.push(("west", side_val(west)));
            props.push(("up", if up { "true" } else { "false" }));
        }
        NeighborConnectKind::None => {}
    }

    let resolved = resolve_block_state(registry, &entry.base_name, &props)
        .unwrap_or(entry.base_state_id);
    cache.insert((pidx, mask), resolved);
    resolved
}

/// Returns `true` when `block_name` + `props` represents an emissive light source that should
/// glow warmly in the studio preview (`FLAG_EMISSIVE`).
pub(crate) fn is_emissive_block(block_name: &str, props: &[(String, String)]) -> bool {
    let short = strip_namespace(block_name);
    let prop_is = |key: &str, expected: &str| {
        props
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case(key) && v.eq_ignore_ascii_case(expected))
    };

    match short {
        "lantern"
        | "soul_lantern"
        | "glowstone"
        | "sea_lantern"
        | "shroomlight"
        | "torch"
        | "wall_torch"
        | "soul_torch"
        | "soul_wall_torch"
        | "lava"
        | "jack_o_lantern"
        | "end_rod"
        | "magma_block"
        | "beacon"
        | "ochre_froglight"
        | "verdant_froglight"
        | "pearlescent_froglight"
        | "fire"
        | "soul_fire"
        | "crying_obsidian"
        | "conduit" => true,
        "campfire" | "soul_campfire" => !prop_is("lit", "false"),
        "redstone_lamp"
        | "furnace"
        | "blast_furnace"
        | "smoker"
        | "copper_bulb"
        | "exposed_copper_bulb"
        | "weathered_copper_bulb"
        | "oxidized_copper_bulb"
        | "waxed_copper_bulb"
        | "waxed_exposed_copper_bulb"
        | "waxed_weathered_copper_bulb"
        | "waxed_oxidized_copper_bulb" => prop_is("lit", "true"),
        "redstone_torch" | "redstone_wall_torch" => !prop_is("lit", "false"),
        "respawn_anchor" => !prop_is("charges", "0") && props.iter().any(|(k, _)| k == "charges"),
        _ => short.ends_with("_lantern"),
    }
}

#[inline]
pub(crate) fn is_glass_like(canonical_name: &str) -> bool {
    let short = strip_namespace(canonical_name);
    short == "glass"
        || short == "tinted_glass"
        || short == "ice"
        || short.ends_with("_stained_glass")
        || short.ends_with("_glass_pane")
        || short == "glass_pane"
}

/// Converts a Horizon [`TintSource`] into lush Minecraft Overworld Plains `[r, g, b]` multipliers.
pub(crate) fn tint_rgb(tint: Option<TintSource>) -> [f32; 3] {
    match tint {
        Some(TintSource::Grass) => [0.486, 0.741, 0.420], // #7CBD6B Plains grass
        Some(TintSource::Foliage) => [0.349, 0.682, 0.188], // #59AE30 Plains foliage
        Some(TintSource::DryFoliage) => [0.639, 0.573, 0.322],
        Some(TintSource::Water) => [0.247, 0.463, 0.894], // #3F76E4 Plains water
        Some(TintSource::Fixed(rgb)) => [
            f32::from(((rgb >> 16) & 0xFF) as u8) / 255.0,
            f32::from(((rgb >> 8) & 0xFF) as u8) / 255.0,
            f32::from((rgb & 0xFF) as u8) / 255.0,
        ],
        _ => [1.0, 1.0, 1.0],
    }
}

#[inline]
pub(crate) fn find_sprite_layer(render_assets: &RenderAssets, name: &str) -> Option<u32> {
    render_assets
        .sprite_layers
        .get(name)
        .or_else(|| render_assets.sprite_layers.get(&format!("minecraft:{name}")))
        .copied()
}

#[inline]
pub(crate) fn direction_offset(dir: Direction) -> (i32, i32, i32) {
    match dir {
        Direction::Down => (0, -1, 0),
        Direction::Up => (0, 1, 0),
        Direction::North => (0, 0, -1),
        Direction::South => (0, 0, 1),
        Direction::West => (-1, 0, 0),
        Direction::East => (1, 0, 0),
    }
}

#[inline]
pub(crate) fn direction_normal(dir: Direction) -> Vec3 {
    match dir {
        Direction::Down => Vec3::NEG_Y,
        Direction::Up => Vec3::Y,
        Direction::North => Vec3::NEG_Z,
        Direction::South => Vec3::Z,
        Direction::West => Vec3::NEG_X,
        Direction::East => Vec3::X,
    }
}

#[inline]
pub(crate) fn quad_normal_from_positions(positions: &[[f32; 3]; 4], fallback: Direction) -> Vec3 {
    let p0 = Vec3::from_array(positions[0]);
    let p1 = Vec3::from_array(positions[1]);
    let p2 = Vec3::from_array(positions[2]);
    let n012 = (p1 - p0).cross(p2 - p0);
    if n012.length_squared() > 1e-10 {
        return n012.normalize_or(direction_normal(fallback));
    }
    let p3 = Vec3::from_array(positions[3]);
    let n023 = (p2 - p0).cross(p3 - p0);
    if n023.length_squared() > 1e-10 {
        return n023.normalize_or(direction_normal(fallback));
    }
    direction_normal(fallback)
}

/// Returns clean synthetic box proportions `(from, to)` in block-local `[0..1]^3` space for
/// block-entity-only blocks whose static `model_catalog` contains 0 baked faces.
pub(crate) fn synthetic_block_entity_boxes(
    base_name: &str,
    props: &[(String, String)],
) -> Vec<([f32; 3], [f32; 3])> {
    let short = strip_namespace(base_name);
    let facing = props
        .iter()
        .find(|(k, _)| k == "facing")
        .map(|(_, v)| v.as_str())
        .unwrap_or("north");

    if short.contains("chest") || short.ends_with("shulker_box") {
        // Authentic 14×14×14 px Minecraft chest
        vec![([1.0 / 16.0, 0.0, 1.0 / 16.0], [15.0 / 16.0, 14.0 / 16.0, 15.0 / 16.0])]
    } else if short.ends_with("_bed") {
        // Authentic 9/16 height Minecraft bed slab
        vec![([0.0, 0.0, 0.0], [1.0, 9.0 / 16.0, 1.0])]
    } else if short.ends_with("_head") || short.ends_with("_skull") {
        // Authentic 8×8×8 px Minecraft skull/head
        vec![([4.0 / 16.0, 0.0, 4.0 / 16.0], [12.0 / 16.0, 8.0 / 16.0, 12.0 / 16.0])]
    } else if short.ends_with("_wall_sign") {
        let box_coords = match facing {
            "south" => ([1.0 / 16.0, 4.5 / 16.0, 0.0], [15.0 / 16.0, 12.5 / 16.0, 1.5 / 16.0]),
            "east" => ([0.0, 4.5 / 16.0, 1.0 / 16.0], [1.5 / 16.0, 12.5 / 16.0, 15.0 / 16.0]),
            "west" => (
                [14.5 / 16.0, 4.5 / 16.0, 1.0 / 16.0],
                [1.0, 12.5 / 16.0, 15.0 / 16.0],
            ),
            _ => (
                [1.0 / 16.0, 4.5 / 16.0, 14.5 / 16.0],
                [15.0 / 16.0, 12.5 / 16.0, 1.0],
            ),
        };
        vec![box_coords]
    } else if short.ends_with("_sign") {
        // Standing sign post + board
        vec![
            ([7.0 / 16.0, 0.0, 7.0 / 16.0], [9.0 / 16.0, 9.0 / 16.0, 9.0 / 16.0]),
            ([1.0 / 16.0, 9.0 / 16.0, 7.0 / 16.0], [15.0 / 16.0, 1.0, 9.0 / 16.0]),
        ]
    } else if short.ends_with("_wall_banner") {
        let box_coords = match facing {
            "south" => ([2.0 / 16.0, 0.0, 0.0], [14.0 / 16.0, 1.0, 1.5 / 16.0]),
            "east" => ([0.0, 0.0, 2.0 / 16.0], [1.5 / 16.0, 1.0, 14.0 / 16.0]),
            "west" => ([14.5 / 16.0, 0.0, 2.0 / 16.0], [1.0, 1.0, 14.0 / 16.0]),
            _ => ([2.0 / 16.0, 0.0, 14.5 / 16.0], [14.0 / 16.0, 1.0, 1.0]),
        };
        vec![box_coords]
    } else if short.ends_with("_banner") {
        vec![
            ([7.0 / 16.0, 0.0, 7.0 / 16.0], [9.0 / 16.0, 1.0, 9.0 / 16.0]),
            ([2.0 / 16.0, 2.0 / 16.0, 7.0 / 16.0], [14.0 / 16.0, 1.0, 9.0 / 16.0]),
        ]
    } else {
        // Clean inset cube fallback (decorated pots, bells, conduits, modded BEs)
        vec![([2.0 / 16.0, 0.0, 2.0 / 16.0], [14.0 / 16.0, 14.0 / 16.0, 14.0 / 16.0])]
    }
}

/// Computes outward-facing quad `(world_positions, uvs, normal)` for one face of axis-aligned
/// box `[from, to]` in block-local `[0..1]^3` space offset by `origin`.
pub(crate) fn box_face_quad(
    origin: Vec3,
    from: [f32; 3],
    to: [f32; 3],
    dir: Direction,
) -> ([[f32; 3]; 4], [[f32; 2]; 4], [f32; 3]) {
    let selectors = match dir {
        Direction::Down => [[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]],
        Direction::Up => [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
        Direction::North => [[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]],
        Direction::South => [[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]],
        Direction::West => [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]],
        Direction::East => [[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]],
    };
    let [u0, v0, u1, v1] = match dir {
        Direction::Down => [from[0], 1.0 - to[2], to[0], 1.0 - from[2]],
        Direction::Up => [from[0], from[2], to[0], to[2]],
        Direction::North => [1.0 - to[0], 1.0 - to[1], 1.0 - from[0], 1.0 - from[1]],
        Direction::South => [from[0], 1.0 - to[1], to[0], 1.0 - from[1]],
        Direction::West => [from[2], 1.0 - to[1], to[2], 1.0 - from[1]],
        Direction::East => [1.0 - to[2], 1.0 - to[1], 1.0 - from[2], 1.0 - from[1]],
    };
    let uvs = [[u0, v0], [u0, v1], [u1, v1], [u1, v0]];
    let normal = direction_normal(dir).to_array();
    let mut positions = [[0.0f32; 3]; 4];
    for i in 0..4 {
        let sel = selectors[i];
        positions[i] = [
            origin.x + if sel[0] == 0 { from[0] } else { to[0] },
            origin.y + if sel[1] == 0 { from[1] } else { to[1] },
            origin.z + if sel[2] == 0 { from[2] } else { to[2] },
        ];
    }
    (positions, uvs, normal)
}

/// Emits one outward-facing quad of axis-aligned box `[from, to]` in block-local `[0..1]^3` space.
#[allow(clippy::too_many_arguments)]
fn emit_box_face(
    origin: Vec3,
    from: [f32; 3],
    to: [f32; 3],
    dir: Direction,
    layer: u32,
    color: [f32; 4],
    flags: u32,
    out: &mut Vec<SchematicGpuVertex>,
    bounds_min: &mut Vec3,
    bounds_max: &mut Vec3,
) {
    let (positions, uvs, normal) = box_face_quad(origin, from, to, dir);
    for i in 0..4 {
        let world = Vec3::from_array(positions[i]);
        *bounds_min = bounds_min.min(world);
        *bounds_max = bounds_max.max(world);
        out.push(SchematicGpuVertex {
            pos: positions[i],
            normal,
            uv: uvs[i],
            color,
            layer,
            flags,
        });
    }
}

// ============================================================================
// Camera Auto-Framing, Buffer Packing & wgpu Pipeline Setup
// ============================================================================

/// Sanitizes structure bounds to ensure valid, non-degenerate finite extents.
fn sanitized_bounds(bounds_min: Vec3, bounds_max: Vec3) -> (Vec3, Vec3) {
    if bounds_min.is_finite()
        && bounds_max.is_finite()
        && bounds_min.x <= bounds_max.x
        && bounds_min.y <= bounds_max.y
        && bounds_min.z <= bounds_max.z
        && (bounds_max - bounds_min).length_squared() > 1e-6
    {
        (bounds_min, bounds_max)
    } else {
        (Vec3::ZERO, Vec3::ONE)
    }
}

/// Computes a rotation-invariant auto-framed perspective camera centered on `(bounds_min + bounds_max) * 0.5`
/// so tall, wide, and square structures fill ~78% of the preview cleanly without clipping or
/// wobbling during 360° orbit.
fn compute_auto_frame_camera(
    bounds_min: Vec3,
    bounds_max: Vec3,
    yaw_rad: f32,
    pitch_rad: f32,
    zoom: f32,
    aspect: f32,
) -> FramingCamera {
    let (min_v, max_v) = sanitized_bounds(bounds_min, bounds_max);
    let center = (min_v + max_v) * 0.5;
    let extents = (max_v - min_v).max(Vec3::splat(0.25));
    let half_ext = extents * 0.5;
    let sphere_radius = half_ext.length().max(0.5);

    let yaw = if yaw_rad.is_finite() { yaw_rad } else { 0.65 };
    let pitch = if pitch_rad.is_finite() {
        pitch_rad.clamp(-1.38, 1.38)
    } else {
        0.38
    };
    let zoom_safe = if zoom.is_finite() {
        zoom.clamp(0.35, 3.5)
    } else {
        1.0
    };
    let aspect_safe = if aspect.is_finite() && aspect > 0.1 {
        aspect
    } else {
        1.0
    };

    // Yaw-invariant cylinder/box framing so 360° orbit stays smooth without zooming in/out,
    // while tightly framing tall watchtowers, wide archways, and square shrines alike (~78% fill).
    let horiz_r = half_ext.x.hypot(half_ext.z);
    let cos_p = pitch.cos();
    let sin_p = pitch.sin();
    let max_proj_y = half_ext.y * cos_p.abs() + horiz_r * sin_p.abs();
    let max_proj_x = horiz_r;
    let max_proj_z = half_ext.y * sin_p.abs() + horiz_r * cos_p.abs();

    let fov_rad = CAMERA_FOV_DEG.to_radians();
    let tan_half_y = (fov_rad * 0.5).tan();
    let tan_half_x = tan_half_y * aspect_safe;
    let fill = 0.78;

    let dist_y = max_proj_y / (tan_half_y * fill) + max_proj_z * 0.45;
    let dist_x = max_proj_x / (tan_half_x * fill) + max_proj_z * 0.45;
    let base_dist = dist_y.max(dist_x).max(sphere_radius * 1.45);
    let dist = (base_dist / zoom_safe).max(0.6);

    let eye_dir = Vec3::new(yaw.sin() * cos_p, sin_p, yaw.cos() * cos_p).normalize_or(Vec3::Z);
    let eye = center + eye_dir * dist;

    let near = (dist * 0.02).clamp(0.05, 1.0);
    let far = (dist + sphere_radius * 4.0 + 32.0).max(near + 20.0);
    let view = Mat4::look_at_rh(eye, center, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_rad, aspect_safe, near, far);
    let mvp = proj * view;

    // Camera-relative warm key & cool fill light rig matching EntityPreviewPass.
    let cam_to_eye = (eye - center).normalize_or(Vec3::Z);
    let cam_right = Vec3::Y.cross(cam_to_eye).normalize_or(Vec3::X);
    let cam_up = cam_to_eye.cross(cam_right).normalize_or(Vec3::Y);
    let key_dir = (cam_right * 0.48 + cam_up * 0.78 + cam_to_eye * 0.62).normalize_or(Vec3::Y);
    let fill_dir = (-cam_right * 0.65 + cam_up * 0.35 - cam_to_eye * 0.45).normalize_or(Vec3::Y);

    let grid_half_extent = (extents.x.max(extents.z) * 0.78)
        .max(1.5)
        .clamp(1.2, 64.0);

    FramingCamera {
        mvp,
        eye,
        center,
        key_dir,
        fill_dir,
        floor_y: min_v.y - 0.004,
        grid_half_extent,
    }
}

/// Packs all valid 4-vertex quads from `verts` into little-endian bytes for a GPU vertex buffer.
fn pack_vertices(verts: &[SchematicGpuVertex], out: &mut Vec<u8>) -> usize {
    out.clear();
    let max_quads = verts.len() / 4;
    if max_quads == 0 {
        return 0;
    }
    out.reserve(max_quads * 4 * SCHEMATIC_VERTEX_STRIDE_BYTES);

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

/// Sorts translucent quads back-to-front relative to `camera_eye` and packs them into `out`.
fn pack_translucent_sorted(
    verts: &[SchematicGpuVertex],
    camera_eye: Vec3,
    order_scratch: &mut Vec<(usize, f32)>,
    out: &mut Vec<u8>,
) -> usize {
    out.clear();
    order_scratch.clear();
    let max_quads = verts.len() / 4;
    if max_quads == 0 {
        return 0;
    }

    order_scratch.reserve(max_quads);
    for (q, chunk) in verts.chunks_exact(4).enumerate() {
        if !chunk
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite())
        {
            continue;
        }
        let c = (Vec3::from_array(chunk[0].pos)
            + Vec3::from_array(chunk[1].pos)
            + Vec3::from_array(chunk[2].pos)
            + Vec3::from_array(chunk[3].pos))
            * 0.25;
        let dist_sq = (c - camera_eye).length_squared();
        order_scratch.push((q, dist_sq));
    }

    // Farthest quad first so alpha blending layers cleanly toward the camera.
    order_scratch.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));

    out.reserve(order_scratch.len() * 4 * SCHEMATIC_VERTEX_STRIDE_BYTES);
    for &(q, _) in order_scratch.iter() {
        let base = q * 4;
        for &v in &verts[base..base + 4] {
            v.push_le_bytes(out);
        }
    }
    order_scratch.len()
}

/// Builds a `6×6` matte studio turntable floor grid centered beneath the structure at `floor_y`.
fn pack_floor_grid_vertices(
    center_xz: [f32; 2],
    floor_y: f32,
    half_extent: f32,
    out: &mut Vec<u8>,
) {
    out.clear();
    out.reserve(GRID_VERTEX_COUNT * SCHEMATIC_VERTEX_STRIDE_BYTES);

    let cx = center_xz[0];
    let cz = center_xz[1];
    let step = (half_extent * 2.0) / GRID_CELLS as f32;
    let center_idx = GRID_CELLS / 2;

    for i in 0..=GRID_CELLS {
        let offset = -half_extent + step * i as f32;
        let is_axis = i == center_idx;
        let x_line_col = if is_axis {
            [0.44, 0.34, 0.36, 0.72]
        } else {
            [0.34, 0.37, 0.44, 0.48]
        };
        let z_line_col = if is_axis {
            [0.34, 0.42, 0.56, 0.72]
        } else {
            [0.34, 0.37, 0.44, 0.48]
        };

        // Parallel to X axis
        SchematicGpuVertex {
            pos: [cx - half_extent, floor_y, cz + offset],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            color: x_line_col,
            layer: 0,
            flags: 0,
        }
        .push_le_bytes(out);
        SchematicGpuVertex {
            pos: [cx + half_extent, floor_y, cz + offset],
            normal: [0.0, 1.0, 0.0],
            uv: [1.0, 0.0],
            color: x_line_col,
            layer: 0,
            flags: 0,
        }
        .push_le_bytes(out);

        // Parallel to Z axis
        SchematicGpuVertex {
            pos: [cx + offset, floor_y, cz - half_extent],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
            color: z_line_col,
            layer: 0,
            flags: 0,
        }
        .push_le_bytes(out);
        SchematicGpuVertex {
            pos: [cx + offset, floor_y, cz + half_extent],
            normal: [0.0, 1.0, 0.0],
            uv: [1.0, 0.0],
            color: z_line_col,
            layer: 0,
            flags: 0,
        }
        .push_le_bytes(out);
    }
}

fn create_color_target(
    device: &wgpu::Device,
    egui_renderer: &mut egui_wgpu::Renderer,
    width: u32,
    height: u32,
    label: &str,
    generation: u64,
) -> RenderTarget {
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
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let tex_id = egui_renderer.register_native_texture(device, &view, wgpu::FilterMode::Linear);
    RenderTarget {
        _texture: texture,
        view,
        tex_id,
        rendered_generation: generation,
    }
}

pub(crate) fn create_depth_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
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
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

pub(crate) fn create_fallback_sprite_array(
    device: &wgpu::Device,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_schematic_preview_fallback_sprite_array"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: COLOR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    (texture, view)
}

pub(crate) fn create_quad_index_buffer(device: &wgpu::Device, quad_count: usize) -> wgpu::Buffer {
    let index_count = quad_count * 6;
    let mut bytes = Vec::with_capacity(index_count * 4);
    for q in 0..quad_count {
        let base = (q * 4) as u32;
        for idx in [base, base + 1, base + 2, base, base + 2, base + 3] {
            bytes.extend_from_slice(&idx.to_le_bytes());
        }
    }
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("studio_schematic_preview_indices"),
        contents: &bytes,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
    })
}

pub(crate) fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let mut entries: Vec<wgpu::BindGroupLayoutEntry> = Vec::with_capacity(MAX_SPRITE_ARRAYS + 2);
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    });
    for i in 0..MAX_SPRITE_ARRAYS {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: (i + 1) as u32,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: (MAX_SPRITE_ARRAYS + 1) as u32,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("studio_schematic_preview_bgl"),
        entries: &entries,
    })
}

pub(crate) fn create_sprite_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buffer: &wgpu::Buffer,
    views: &[wgpu::TextureView],
    fallback_view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let mut entries: Vec<wgpu::BindGroupEntry<'_>> = Vec::with_capacity(MAX_SPRITE_ARRAYS + 2);
    entries.push(wgpu::BindGroupEntry {
        binding: 0,
        resource: uniform_buffer.as_entire_binding(),
    });
    for i in 0..MAX_SPRITE_ARRAYS {
        let view = if views.is_empty() {
            fallback_view
        } else {
            &views[i.min(views.len() - 1)]
        };
        entries.push(wgpu::BindGroupEntry {
            binding: (i + 1) as u32,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    entries.push(wgpu::BindGroupEntry {
        binding: (MAX_SPRITE_ARRAYS + 1) as u32,
        resource: wgpu::BindingResource::Sampler(sampler),
    });

    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("studio_schematic_preview_bg"),
        layout,
        entries: &entries,
    })
}

const SCHEMATIC_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x3,
    2 => Float32x2,
    3 => Float32x4,
    4 => Uint32,
    5 => Uint32,
];

fn schematic_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: SCHEMATIC_VERTEX_STRIDE_BYTES as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &SCHEMATIC_VERTEX_ATTRIBUTES,
    }
}

/// Alpha blend that preserves opaque destination alpha (`a = 1.0`) so `egui_wgpu` composites
/// the offscreen preview cleanly while translucent glass, water, and grid lines blend smoothly.
pub(crate) fn opaque_target_alpha_blend() -> wgpu::BlendState {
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
        label: Some("studio_schematic_preview_backdrop_pipeline"),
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

fn create_opaque_block_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_preview_opaque_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_block"),
            compilation_options: Default::default(),
            buffers: &[Some(schematic_vertex_buffer_layout())],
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

fn create_translucent_block_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_preview_translucent_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_block"),
            compilation_options: Default::default(),
            buffers: &[Some(schematic_vertex_buffer_layout())],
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

fn create_grid_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_schematic_preview_grid_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_grid"),
            compilation_options: Default::default(),
            buffers: &[Some(schematic_vertex_buffer_layout())],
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
            topology: wgpu::PrimitiveTopology::LineList,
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

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_and_uniform_byte_layouts_match_wgsl() {
        let mut bytes = Vec::new();
        SchematicGpuVertex {
            pos: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            uv: [0.25, 0.75],
            color: [1.0, 0.8, 0.6, 1.0],
            layer: 42,
            flags: FLAG_EMISSIVE,
        }
        .push_le_bytes(&mut bytes);
        assert_eq!(bytes.len(), SCHEMATIC_VERTEX_STRIDE_BYTES);
        assert_eq!(SCHEMATIC_VERTEX_STRIDE_BYTES % 4, 0);

        let last_attr = SCHEMATIC_VERTEX_ATTRIBUTES
            .last()
            .expect("vertex attributes non-empty");
        assert_eq!(
            last_attr.offset + last_attr.format.size(),
            SCHEMATIC_VERTEX_STRIDE_BYTES as u64
        );

        let uniforms = SchematicPreviewUniforms {
            mvp: Mat4::IDENTITY.to_cols_array(),
            camera_pos: [0.0, 5.0, 10.0, 0.0],
            key_dir: [0.5, 0.8, 0.4, 0.0],
            fill_dir: [-0.6, 0.3, -0.5, 0.0],
            grid_params: [0.0, 0.0, 4.0, 0.7],
            sprite_params: [2048, 1, 0, 0],
        };
        assert_eq!(uniforms.to_le_bytes().len(), UNIFORM_BYTES);
        assert_eq!(UNIFORM_BYTES % 16, 0);
    }

    #[test]
    fn parse_block_state_spec_handles_defaults_properties_and_air() {
        assert_eq!(parse_block_state_spec(""), None);
        assert_eq!(parse_block_state_spec("minecraft:air"), None);
        assert_eq!(parse_block_state_spec("air"), None);
        assert_eq!(parse_block_state_spec("minecraft:cave_air"), None);
        assert_eq!(parse_block_state_spec("minecraft:void_air"), None);

        let (name, props) = parse_block_state_spec("stone_bricks").expect("valid block");
        assert_eq!(name, "minecraft:stone_bricks");
        assert!(props.is_empty());

        let (name, props) =
            parse_block_state_spec("minecraft:lantern[hanging=true]").expect("lantern");
        assert_eq!(name, "minecraft:lantern");
        assert_eq!(props, vec![("hanging".to_string(), "true".to_string())]);

        let (name, props) =
            parse_block_state_spec("  Oak_Stairs[Facing = NORTH, half = top] ")
                .expect("normalized stairs");
        assert_eq!(name, "minecraft:oak_stairs");
        assert_eq!(
            props,
            vec![
                ("facing".to_string(), "north".to_string()),
                ("half".to_string(), "top".to_string()),
            ]
        );
    }

    #[test]
    fn neighbor_auto_connection_rules_match_minecraft() {
        // Oak fence connects to oak logs, other wooden fences, and fence gates, but not nether brick fence or leaves.
        assert!(should_connect_neighbor(
            "minecraft:oak_fence",
            "minecraft:oak_log",
            true
        ));
        assert!(should_connect_neighbor(
            "minecraft:oak_fence",
            "minecraft:spruce_fence",
            false
        ));
        assert!(should_connect_neighbor(
            "minecraft:oak_fence",
            "minecraft:oak_fence_gate",
            false
        ));
        assert!(!should_connect_neighbor(
            "minecraft:oak_fence",
            "minecraft:nether_brick_fence",
            false
        ));
        assert!(!should_connect_neighbor(
            "minecraft:oak_fence",
            "minecraft:oak_leaves",
            true
        ));
        assert!(should_connect_neighbor(
            "minecraft:nether_brick_fence",
            "minecraft:nether_brick_fence",
            false
        ));

        // Walls connect to solid cubes, other walls, panes, bars, and fence gates.
        assert!(should_connect_neighbor(
            "minecraft:cobblestone_wall",
            "minecraft:stone_bricks",
            true
        ));
        assert!(should_connect_neighbor(
            "minecraft:cobblestone_wall",
            "minecraft:stone_brick_wall",
            false
        ));
        assert!(should_connect_neighbor(
            "minecraft:cobblestone_wall",
            "minecraft:iron_bars",
            false
        ));

        // Glass panes & iron bars connect to solid cubes, glass, panes, bars, and walls.
        assert!(should_connect_neighbor(
            "minecraft:glass_pane",
            "minecraft:glass",
            false
        ));
        assert!(should_connect_neighbor(
            "minecraft:blue_stained_glass_pane",
            "minecraft:blue_stained_glass",
            false
        ));
        assert!(should_connect_neighbor(
            "minecraft:iron_bars",
            "minecraft:stone_bricks",
            true
        ));
        assert!(!should_connect_neighbor(
            "minecraft:stone_bricks",
            "minecraft:stone_bricks",
            true
        ));
    }

    #[test]
    fn emissive_block_classification_matches_light_sources() {
        assert!(is_emissive_block("minecraft:lantern", &[]));
        assert!(is_emissive_block(
            "minecraft:lantern",
            &[("hanging".to_string(), "true".to_string())]
        ));
        assert!(is_emissive_block("minecraft:soul_lantern", &[]));
        assert!(is_emissive_block("minecraft:glowstone", &[]));
        assert!(is_emissive_block("minecraft:sea_lantern", &[]));
        assert!(is_emissive_block("minecraft:shroomlight", &[]));
        assert!(is_emissive_block("minecraft:torch", &[]));
        assert!(is_emissive_block("minecraft:soul_torch", &[]));
        assert!(is_emissive_block("minecraft:lava", &[]));
        assert!(is_emissive_block("minecraft:jack_o_lantern", &[]));
        assert!(is_emissive_block("minecraft:end_rod", &[]));
        assert!(is_emissive_block("minecraft:magma_block", &[]));

        // Conditional lit properties
        assert!(is_emissive_block("minecraft:campfire", &[]));
        assert!(!is_emissive_block(
            "minecraft:campfire",
            &[("lit".to_string(), "false".to_string())]
        ));
        assert!(!is_emissive_block("minecraft:redstone_lamp", &[]));
        assert!(is_emissive_block(
            "minecraft:redstone_lamp",
            &[("lit".to_string(), "true".to_string())]
        ));
        assert!(!is_emissive_block("minecraft:stone_bricks", &[]));
        assert!(!is_emissive_block("minecraft:oak_planks", &[]));
    }

    #[test]
    fn auto_frame_camera_fits_tall_wide_and_square_structures_without_clipping() {
        let cases = [
            // Wooden Watchtower (5x10x5)
            ("watchtower", Vec3::ZERO, Vec3::new(5.0, 10.0, 5.0)),
            // Stone Archway (7x6x3)
            ("archway", Vec3::ZERO, Vec3::new(7.0, 6.0, 3.0)),
            // Campfire Shrine (7x5x7)
            ("shrine", Vec3::ZERO, Vec3::new(7.0, 5.0, 7.0)),
        ];

        for (label, min_v, max_v) in cases {
            for aspect in [PRIMARY_WIDTH as f32 / PRIMARY_HEIGHT as f32, 1.0] {
                let cam = compute_auto_frame_camera(min_v, max_v, 0.65, 0.38, 1.0, aspect);
                assert!(cam.eye.is_finite(), "{label} eye must be finite");
                assert!(cam.floor_y < min_v.y, "{label} floor must sit under bounds_min.y");

                // Every corner of the structure's AABB must project cleanly inside NDC [-1, 1]^2 and z in [0, 1].
                let mut max_abs_x = 0.0f32;
                let mut max_abs_y = 0.0f32;
                for ix in [min_v.x, max_v.x] {
                    for iy in [min_v.y, max_v.y] {
                        for iz in [min_v.z, max_v.z] {
                            let clip = cam.mvp * Vec3::new(ix, iy, iz).extend(1.0);
                            assert!(clip.w > 0.0, "{label} corner behind camera");
                            let ndc = clip.truncate() / clip.w;
                            assert!(
                                ndc.x.abs() <= 0.98 && ndc.y.abs() <= 0.98,
                                "{label} (aspect={aspect}) corner clipped: ndc={ndc:?}"
                            );
                            assert!(
                                (0.0..=1.0).contains(&ndc.z),
                                "{label} depth out of range: z={}",
                                ndc.z
                            );
                            max_abs_x = max_abs_x.max(ndc.x.abs());
                            max_abs_y = max_abs_y.max(ndc.y.abs());
                        }
                    }
                }
                assert!(
                    max_abs_x.max(max_abs_y) >= 0.55,
                    "{label} (aspect={aspect}) under-filled preview: max_ndc=({max_abs_x:.2}, {max_abs_y:.2})"
                );
            }
        }

        // Zoom in moves camera closer; zoom out moves farther.
        let cam_default =
            compute_auto_frame_camera(Vec3::ZERO, Vec3::splat(6.0), 0.65, 0.38, 1.0, 4.0 / 3.0);
        let cam_in =
            compute_auto_frame_camera(Vec3::ZERO, Vec3::splat(6.0), 0.65, 0.38, 2.0, 4.0 / 3.0);
        let cam_out =
            compute_auto_frame_camera(Vec3::ZERO, Vec3::splat(6.0), 0.65, 0.38, 0.5, 4.0 / 3.0);
        let d_def = (cam_default.eye - cam_default.center).length();
        let d_in = (cam_in.eye - cam_in.center).length();
        let d_out = (cam_out.eye - cam_out.center).length();
        assert!(d_in < d_def && d_def < d_out);
    }

    #[test]
    fn translucent_sorting_orders_farthest_quad_first() {
        let make_quad = |z: f32, layer: u32| {
            [
                SchematicGpuVertex {
                    pos: [0.0, 0.0, z],
                    normal: [0.0, 0.0, 1.0],
                    uv: [0.0, 0.0],
                    color: [1.0; 4],
                    layer,
                    flags: 0,
                };
                4
            ]
        };
        let mut verts = Vec::new();
        verts.extend_from_slice(&make_quad(8.0, 10)); // near camera at z = 10
        verts.extend_from_slice(&make_quad(1.0, 20)); // farthest from camera at z = 10
        verts.extend_from_slice(&make_quad(5.0, 30)); // middle

        let mut scratch_order = Vec::new();
        let mut out = Vec::new();
        let count = pack_translucent_sorted(
            &verts,
            Vec3::new(0.0, 0.0, 10.0),
            &mut scratch_order,
            &mut out,
        );
        assert_eq!(count, 3);
        assert_eq!(out.len(), 3 * 4 * SCHEMATIC_VERTEX_STRIDE_BYTES);

        // Read back layer field (offset 48) of vertex 0 of each sorted quad.
        let read_layer = |quad_idx: usize| -> u32 {
            let off = quad_idx * 4 * SCHEMATIC_VERTEX_STRIDE_BYTES + 48;
            u32::from_le_bytes(out[off..off + 4].try_into().expect("4 bytes"))
        };
        assert_eq!(read_layer(0), 20); // farthest (z = 1.0)
        assert_eq!(read_layer(1), 30); // middle (z = 5.0)
        assert_eq!(read_layer(2), 10); // nearest (z = 8.0)
    }

    #[test]
    fn synthetic_box_faces_have_outward_normals_and_valid_uvs() {
        let mut verts = Vec::new();
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let boxes = synthetic_block_entity_boxes("minecraft:chest", &[]);
        assert_eq!(boxes.len(), 1);
        let (from, to) = boxes[0];
        for dir in Direction::ALL {
            emit_box_face(
                Vec3::new(2.0, 3.0, 4.0),
                from,
                to,
                dir,
                7,
                [1.0; 4],
                0,
                &mut verts,
                &mut lo,
                &mut hi,
            );
        }
        assert_eq!(verts.len(), 24);
        assert!((lo - Vec3::new(2.0 + 1.0 / 16.0, 3.0, 4.0 + 1.0 / 16.0)).length() < 1e-5);
        assert!(
            (hi - Vec3::new(2.0 + 15.0 / 16.0, 3.0 + 14.0 / 16.0, 4.0 + 15.0 / 16.0)).length()
                < 1e-5
        );
        for (dir, quad) in Direction::ALL.into_iter().zip(verts.chunks_exact(4)) {
            let p0 = Vec3::from_array(quad[0].pos);
            let p1 = Vec3::from_array(quad[1].pos);
            let p2 = Vec3::from_array(quad[2].pos);
            let geom_n = (p1 - p0).cross(p2 - p0).normalize();
            let expected_n = direction_normal(dir);
            assert!(
                geom_n.dot(expected_n) > 0.99,
                "face {dir:?} winding mismatch: geom={geom_n:?}, expected={expected_n:?}"
            );
            for v in quad {
                assert!((0.0..=1.0).contains(&v.uv[0]) && (0.0..=1.0).contains(&v.uv[1]));
            }
        }
    }

    #[test]
    fn wgsl_shader_source_contains_expected_entrypoints_and_bindings() {
        for needle in [
            "fn vs_backdrop",
            "fn fs_backdrop",
            "fn vs_block",
            "fn fs_block_opaque",
            "fn fs_block_translucent",
            "fn vs_grid",
            "fn fs_grid",
            "@binding(0) var<uniform> u: SchematicPreviewUniforms;",
            "@binding(1) var sprites_0: texture_2d_array<f32>;",
            "@binding(8) var sprites_7: texture_2d_array<f32>;",
            "@binding(9) var samp: sampler;",
            "@interpolate(flat) layer: u32",
            "@interpolate(flat) flags: u32",
            "textureSampleLevel(sprites_0, samp, uv, local_layer, 0.0)",
        ] {
            assert!(
                SCHEMATIC_PREVIEW_WGSL.contains(needle),
                "missing WGSL symbol: {needle}"
            );
        }
    }
}
