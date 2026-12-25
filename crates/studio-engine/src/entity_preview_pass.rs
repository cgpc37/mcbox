#![forbid(unsafe_code)]
#![allow(dead_code)]
//! Real GPU Offscreen Minecraft 26.3 Entity Preview & Thumbnail render pass (`wgpu 30.0.1` +
//! `egui_wgpu 0.38`).
//!
//! Renders real Minecraft 26.3 `horizon_client_render::mesher::Vertex` meshes (living mobs from
//! `StudioGameBridge::entity_preview_mesh`, skinned humanoids from `SkinAtlas`, and custom
//! `.bbmodel` rigs) into hardware depth-buffered `Rgba8Unorm` offscreen targets registered
//! directly with `egui_wgpu::Renderer`:
//! - Primary interactive orbit preview (`256×256`, registered once in [`EntityPreviewPass::new`])
//! - Secondary interactive orbit preview (`256×256`, registered once in [`EntityPreviewPass::new`])
//! - Per-entity cached library thumbnails (`64×64`, rendered on demand and cached by entity ID)

use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

/// Side length in pixels of the primary and secondary interactive orbit preview textures.
const PREVIEW_SIZE: u32 = 256;
/// Side length in pixels of the live 3D active Sim pop-out HUD bust texture.
const SIMS_BUST_ACTIVE_SIZE: u32 = 256;
/// Side length in pixels of the live 3D household switcher Sim bust textures.
const SIMS_BUST_MEMBER_SIZE: u32 = 128;
/// Vertical field of view (degrees) for the stable chest-up 3D Sim bust camera.
const SIMS_BUST_FOV_DEG: f32 = 31.0;
/// Side length in pixels of cached entity library thumbnail textures.
const THUMBNAIL_SIZE: u32 = 64;
/// Canonical front-3/4 orbit yaw (radians) used for cached entity thumbnails.
const THUMBNAIL_YAW_RAD: f32 = 0.52;
/// Canonical front-3/4 orbit pitch (radians) used for cached entity thumbnails.
const THUMBNAIL_PITCH_RAD: f32 = 0.28;
/// Canonical hero-angle orbit yaw (radians) used for cached 3D item thumbnails.
const ITEM_THUMBNAIL_YAW_RAD: f32 = 0.44;
/// Canonical hero-angle orbit pitch (radians) used for cached 3D item thumbnails.
const ITEM_THUMBNAIL_PITCH_RAD: f32 = 0.22;
/// Vertical field of view (degrees) for auto-framed perspective preview cameras.
const CAMERA_FOV_DEG: f32 = 34.0;
/// `egui_wgpu::Renderer::register_native_texture` expects gamma-encoded `Rgba8Unorm` textures.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Hardware 32-bit floating-point depth buffer format.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// `PreviewGpuVertex` byte stride: `pos(12) + normal(12) + uv(8) + color(16) = 48` bytes.
const VERTEX_STRIDE_BYTES: usize = 48;
/// `PreviewUniforms` byte size: `2 × mat4x4(128) + 4 × vec4(64) = 192` bytes.
const UNIFORM_BYTES: usize = 192;
/// Number of cells per axis on the studio turntable floor grid (`6×6` cells = 7 lines per axis).
const GRID_CELLS: usize = 6;
/// Total line vertices in the `6×6` turntable floor grid: `(7 + 7) lines × 2 verts = 28`.
const GRID_VERTEX_COUNT: usize = (GRID_CELLS + 1) * 4;
/// Initial reusable GPU vertex buffer capacity in bytes (1,365 vertices ≈ 341 quads).
const INITIAL_VERTEX_BUF_BYTES: u64 = (VERTEX_STRIDE_BYTES * 2048) as u64;
/// Initial reusable GPU quad index capacity (in quads; 6 `u32` indices per quad).
const INITIAL_INDEX_QUAD_CAP: usize = 512;

/// Inline WGSL shaders for the studio backdrop vignette, Minecraft `ENTITY_IN_UI` hardware-depth
/// entity renderer, and circularly-faded turntable floor grid.
const ENTITY_PREVIEW_WGSL: &str = r#"
struct PreviewUniforms {
    mvp: mat4x4<f32>,
    model_mat: mat4x4<f32>,
    // xyz = camera world position, w = 1.0 when rendering 64x64 thumbnail else 0.0
    camera_pos: vec4<f32>,
    // xyz = normalized warm upper-front-right key light direction
    key_dir: vec4<f32>,
    // xyz = normalized cool soft back-left fill light direction
    fill_dir: vec4<f32>,
    // xy = floor grid center (x, z), z = grid half extent, w = grid alpha multiplier
    grid_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: PreviewUniforms;
@group(0) @binding(1)
var tex: texture_2d<f32>;
@group(0) @binding(2)
var samp: sampler;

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
    // Calm Blender-dark studio vignette (#1D1F24 base with soft center lift so dark mobs pop).
    let centered = (in.uv - vec2<f32>(0.5, 0.46)) * vec2<f32>(1.15, 1.05);
    let radial = clamp(length(centered), 0.0, 1.0);
    let vignette = 1.0 - smoothstep(0.08, 0.95, radial);
    let edge_col = vec3<f32>(0.094, 0.102, 0.122);
    let mid_col = vec3<f32>(0.152, 0.163, 0.192);
    let horizon = smoothstep(0.0, 1.0, 1.0 - abs(in.uv.y - 0.58) * 1.65) * 0.018;
    let rgb = mix(edge_col, mid_col, vignette) + vec3<f32>(horizon * 0.85, horizon * 0.92, horizon * 1.10);
    return vec4<f32>(rgb, 1.0);
}

struct EntityVsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct EntityVsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_entity(in: EntityVsIn) -> EntityVsOut {
    var out: EntityVsOut;
    let wp = u.model_mat * vec4<f32>(in.pos, 1.0);
    out.clip_pos = u.mvp * vec4<f32>(in.pos, 1.0);
    out.world_pos = wp.xyz;
    out.world_normal = (u.model_mat * vec4<f32>(in.normal, 0.0)).xyz;
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

@fragment
fn fs_entity(in: EntityVsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(tex, samp, in.uv);
    let c = texel * in.color;
    if (c.a < 0.1) {
        discard;
    }

    // Zero normal encodes full-bright emissive overlays (Enderman/Spider/Phantom/Breeze eyes).
    let n_len_sq = dot(in.world_normal, in.world_normal);
    if (n_len_sq < 0.0001) {
        return vec4<f32>(clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
    }

    var n = normalize(in.world_normal);
    let to_cam = u.camera_pos.xyz - in.world_pos;
    let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), normalize(to_cam), dot(to_cam, to_cam) > 1e-8);
    // Double-sided shading for thin Minecraft planes (wings, robes, outer skin layers).
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }

    let key_l = normalize(u.key_dir.xyz);
    let fill_l = normalize(u.fill_dir.xyz);

    // Authentic Minecraft ENTITY_IN_UI two-light directional shading + soft floor bounce + rim.
    let ndl_key = max(dot(n, key_l), 0.0);
    let ndl_fill = max(dot(n, fill_l), 0.0);
    let hemi = n.y * 0.5 + 0.5;
    let ambient = mix(vec3<f32>(0.36, 0.38, 0.44), vec3<f32>(0.46, 0.47, 0.50), hemi);

    let key_light = vec3<f32>(1.04, 1.01, 0.96) * (ndl_key * 0.56);
    let fill_light = vec3<f32>(0.84, 0.91, 1.05) * (ndl_fill * 0.28);

    // Subtle cool studio rim highlight keeps pitch-dark mobs (Enderman, Wither, Warden) sculpted.
    // Avoids pow(0.0, y) UB across DX12/Vulkan/Metal backends by computing f^2.5 via sqrt.
    let f1 = 1.0 - clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = f1 * f1 * sqrt(max(f1, 0.0));
    let rim_light = vec3<f32>(0.76, 0.85, 1.00) * (fresnel * 0.14);

    let lit = min(ambient + key_light + fill_light, vec3<f32>(1.10));
    let shaded = c.rgb * lit + rim_light * (0.28 + 0.72 * c.rgb);
    return vec4<f32>(clamp(shaded, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
}

@fragment
fn fs_entity_premult(in: EntityVsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(tex, samp, in.uv);
    let c = texel * in.color;
    if (c.a < 0.1) {
        discard;
    }

    // Zero normal encodes full-bright emissive overlays (eyes/accents).
    let n_len_sq = dot(in.world_normal, in.world_normal);
    if (n_len_sq < 0.0001) {
        let rgb = clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(rgb * c.a, c.a);
    }

    var n = normalize(in.world_normal);
    let to_cam = u.camera_pos.xyz - in.world_pos;
    let view_dir = select(vec3<f32>(0.0, 0.0, 1.0), normalize(to_cam), dot(to_cam, to_cam) > 1e-8);
    // Double-sided shading for thin outer skin layers (hair, jacket, sleeves) & open book pages.
    if (dot(n, view_dir) < 0.0) {
        n = -n;
    }

    let key_l = normalize(u.key_dir.xyz);
    let fill_l = normalize(u.fill_dir.xyz);
    // For Sims bust passes, `u.grid_params.xyz` carries the Sim's emotion rim RGB tint.
    let rim_col = clamp(u.grid_params.xyz, vec3<f32>(0.0), vec3<f32>(1.0));

    let ndl_key = max(dot(n, key_l), 0.0);
    let ndl_fill = max(dot(n, fill_l), 0.0);
    let hemi = n.y * 0.5 + 0.5;
    let ambient = mix(vec3<f32>(0.42, 0.44, 0.49), vec3<f32>(0.54, 0.54, 0.57), hemi);

    // Warm front-right studio key light + emotion-kissed back-left fill light.
    let key_light = vec3<f32>(1.08, 1.03, 0.95) * (ndl_key * 0.56);
    let fill_tint = mix(vec3<f32>(0.86, 0.92, 1.04), rim_col, 0.38);
    let fill_light = fill_tint * (ndl_fill * 0.28);

    // Vibrant silhouette Fresnel rim tinted by the Sim's live emotion so the bust gleams cleanly
    // inside the frosted pearl-white Sims HUD card.
    let f1 = 1.0 - clamp(dot(n, view_dir), 0.0, 1.0);
    let fresnel = f1 * f1 * sqrt(max(f1, 0.0));
    let rim_light = mix(vec3<f32>(0.88, 0.94, 1.00), rim_col, 0.72) * (fresnel * 0.28);

    let lit = min(ambient + key_light + fill_light, vec3<f32>(1.14));
    let shaded = clamp(c.rgb * lit + rim_light * (0.32 + 0.68 * c.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(shaded * c.a, c.a);
}

@fragment
fn fs_grid(in: EntityVsOut) -> @location(0) vec4<f32> {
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

/// Target offscreen texture slot for real-time hardware GPU 3D upper-body Sims HUD portraits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SimsBustSlot {
    /// Primary `256×256` active Sim pop-out hero bust (`"sims:portrait_active"`).
    Active,
    /// Secondary `128×128` household switcher tile bust (`"sims:portrait_sim_{idx}"`, `idx < 2`).
    Member(usize),
}

/// CPU-extracted real Minecraft 26.3 entity vertex mesh and tight world-space bounding box
/// obtained from `StudioGameBridge::entity_preview_mesh`.
#[derive(Clone, Debug)]
pub struct EntityPreviewMesh {
    pub verts: Vec<horizon_client_render::mesher::Vertex>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

/// Owned offscreen color render target plus its `egui::TextureId`.
struct RenderTarget {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    tex_id: egui::TextureId,
}

/// Reusable scratch texture for `override_rgba` (real `SkinAtlas` PNGs and `.bbmodel` textures).
struct OverrideTexture {
    texture: wgpu::Texture,
    _view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    size: [u32; 2],
}

/// Packed GPU vertex layout matching `EntityVsIn` in [`ENTITY_PREVIEW_WGSL`].
#[derive(Clone, Copy, Debug)]
struct PreviewGpuVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

impl PreviewGpuVertex {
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
    }
}

/// 16-byte-aligned uniform block matching `PreviewUniforms` in [`ENTITY_PREVIEW_WGSL`].
#[derive(Clone, Copy, Debug)]
struct PreviewUniforms {
    mvp: [f32; 16],
    model_mat: [f32; 16],
    camera_pos: [f32; 4],
    key_dir: [f32; 4],
    fill_dir: [f32; 4],
    grid_params: [f32; 4],
}

impl PreviewUniforms {
    fn to_le_bytes(self) -> [u8; UNIFORM_BYTES] {
        let mut out = [0u8; UNIFORM_BYTES];
        let mut offset = 0usize;
        let slices: [&[f32]; 6] = [
            &self.mvp,
            &self.model_mat,
            &self.camera_pos,
            &self.key_dir,
            &self.fill_dir,
            &self.grid_params,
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

/// Computed auto-framing orbit camera & turntable grid parameters for a single draw.
struct FramingRig {
    uniforms: PreviewUniforms,
    floor_y: f32,
    center_xz: [f32; 2],
    grid_half_extent: f32,
}

/// Shared offscreen GPU renderer turning [`EntityPreviewMesh`] meshes + Horizon's entity atlas
/// texture into crisp `egui::TextureId` interactive previews and cached library thumbnails.
pub struct EntityPreviewPass {
    primary_target: RenderTarget,
    secondary_target: RenderTarget,
    item_primary_target: RenderTarget,
    sims_bust_active: RenderTarget,
    sims_bust_members: [RenderTarget; 2],
    _preview_depth_tex: wgpu::Texture,
    preview_depth_view: wgpu::TextureView,
    _bust_member_depth_tex: wgpu::Texture,
    bust_member_depth_view: wgpu::TextureView,
    _thumb_depth_tex: wgpu::Texture,
    thumb_depth_view: wgpu::TextureView,

    bind_group_layout: wgpu::BindGroupLayout,
    nearest_sampler: wgpu::Sampler,
    uniform_buffer: wgpu::Buffer,
    _atlas_view: wgpu::TextureView,
    atlas_bind_group: wgpu::BindGroup,
    _white_tex: wgpu::Texture,
    _white_view: wgpu::TextureView,
    white_bind_group: wgpu::BindGroup,
    override_tex: Option<OverrideTexture>,

    bg_pipeline: wgpu::RenderPipeline,
    entity_pipeline: wgpu::RenderPipeline,
    bust_entity_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,

    vertex_buf: wgpu::Buffer,
    vertex_buf_cap: u64,
    index_buf: wgpu::Buffer,
    index_quad_cap: usize,
    grid_vertex_buf: wgpu::Buffer,
    scratch_vertex_bytes: Vec<u8>,
    scratch_grid_bytes: Vec<u8>,

    preview_tex_id: Option<egui::TextureId>,
    secondary_tex_id: Option<egui::TextureId>,
    item_primary_tex_id: Option<egui::TextureId>,
    sims_bust_active_tex_id: Option<egui::TextureId>,
    sims_bust_member_tex_ids: [Option<egui::TextureId>; 2],
    thumbnails: BTreeMap<String, RenderTarget>,
    item_thumbnails: BTreeMap<String, RenderTarget>,
}

impl EntityPreviewPass {
    /// Initializes the GPU entity preview pass on Horizon's shared `wgpu::Device` & `egui-wgpu`
    /// renderer using Horizon's live entity atlas texture.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas_texture: &wgpu::Texture,
        egui_renderer: &mut egui_wgpu::Renderer,
    ) -> Self {
        let primary_target = create_color_target(
            device,
            egui_renderer,
            PREVIEW_SIZE,
            "studio_entity_preview_primary",
        );
        let secondary_target = create_color_target(
            device,
            egui_renderer,
            PREVIEW_SIZE,
            "studio_entity_preview_secondary",
        );
        let item_primary_target = create_color_target(
            device,
            egui_renderer,
            PREVIEW_SIZE,
            "studio_item_preview_primary",
        );
        let sims_bust_active = create_color_target(
            device,
            egui_renderer,
            SIMS_BUST_ACTIVE_SIZE,
            "studio_sims_bust_active",
        );
        let sims_bust_member_0 = create_color_target(
            device,
            egui_renderer,
            SIMS_BUST_MEMBER_SIZE,
            "studio_sims_bust_member_0",
        );
        let sims_bust_member_1 = create_color_target(
            device,
            egui_renderer,
            SIMS_BUST_MEMBER_SIZE,
            "studio_sims_bust_member_1",
        );
        let preview_tex_id = Some(primary_target.tex_id);
        let secondary_tex_id = Some(secondary_target.tex_id);
        let item_primary_tex_id = Some(item_primary_target.tex_id);
        let sims_bust_active_tex_id = Some(sims_bust_active.tex_id);
        let sims_bust_member_tex_ids = [
            Some(sims_bust_member_0.tex_id),
            Some(sims_bust_member_1.tex_id),
        ];

        let (preview_depth_tex, preview_depth_view) =
            create_depth_target(device, PREVIEW_SIZE, "studio_entity_preview_depth");
        let (bust_member_depth_tex, bust_member_depth_view) = create_depth_target(
            device,
            SIMS_BUST_MEMBER_SIZE,
            "studio_sims_bust_member_depth",
        );
        let (thumb_depth_tex, thumb_depth_view) =
            create_depth_target(device, THUMBNAIL_SIZE, "studio_entity_thumb_depth");

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("studio_entity_preview_nearest_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_entity_preview_uniforms"),
            size: UNIFORM_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group_layout = create_bind_group_layout(device);

        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let atlas_bind_group = create_texture_bind_group(
            device,
            &bind_group_layout,
            &uniform_buffer,
            &atlas_view,
            &nearest_sampler,
            "studio_entity_preview_atlas_bg",
        );

        let (white_tex, white_view) = create_solid_white_texture(device, queue);
        let white_bind_group = create_texture_bind_group(
            device,
            &bind_group_layout,
            &uniform_buffer,
            &white_view,
            &nearest_sampler,
            "studio_entity_preview_white_bg",
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio_entity_preview_shader"),
            source: wgpu::ShaderSource::Wgsl(ENTITY_PREVIEW_WGSL.into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("studio_entity_preview_pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let bg_pipeline = create_backdrop_pipeline(device, &pipeline_layout, &shader);
        let entity_pipeline = create_entity_pipeline(device, &pipeline_layout, &shader);
        let bust_entity_pipeline = create_bust_entity_pipeline(device, &pipeline_layout, &shader);
        let grid_pipeline = create_grid_pipeline(device, &pipeline_layout, &shader);

        let vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_entity_preview_vertices"),
            size: INITIAL_VERTEX_BUF_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let index_buf = create_quad_index_buffer(device, queue, INITIAL_INDEX_QUAD_CAP);

        let grid_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("studio_entity_preview_grid_vertices"),
            size: (GRID_VERTEX_COUNT * VERTEX_STRIDE_BYTES) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            primary_target,
            secondary_target,
            item_primary_target,
            sims_bust_active,
            sims_bust_members: [sims_bust_member_0, sims_bust_member_1],
            _preview_depth_tex: preview_depth_tex,
            preview_depth_view,
            _bust_member_depth_tex: bust_member_depth_tex,
            bust_member_depth_view,
            _thumb_depth_tex: thumb_depth_tex,
            thumb_depth_view,
            bind_group_layout,
            nearest_sampler,
            uniform_buffer,
            _atlas_view: atlas_view,
            atlas_bind_group,
            _white_tex: white_tex,
            _white_view: white_view,
            white_bind_group,
            override_tex: None,
            bg_pipeline,
            entity_pipeline,
            bust_entity_pipeline,
            grid_pipeline,
            vertex_buf,
            vertex_buf_cap: INITIAL_VERTEX_BUF_BYTES,
            index_buf,
            index_quad_cap: INITIAL_INDEX_QUAD_CAP,
            grid_vertex_buf,
            scratch_vertex_bytes: Vec::with_capacity(INITIAL_VERTEX_BUF_BYTES as usize),
            scratch_grid_bytes: Vec::with_capacity(GRID_VERTEX_COUNT * VERTEX_STRIDE_BYTES),
            preview_tex_id,
            secondary_tex_id,
            item_primary_tex_id,
            sims_bust_active_tex_id,
            sims_bust_member_tex_ids,
            thumbnails: BTreeMap::new(),
            item_thumbnails: BTreeMap::new(),
        }
    }

    /// Renders an interactive orbit preview of `mesh` at `(yaw_rad, pitch_rad)` into the primary
    /// offscreen preview target and returns its registered `egui::TextureId`.
    /// When `override_rgba` is `Some((rgba, w, h))`, samples that texture (e.g. real `SkinAtlas`
    /// PNG or `.bbmodel` texture) instead of Horizon's shared entity atlas.
    pub fn render_preview(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &EntityPreviewMesh,
        yaw_rad: f32,
        pitch_rad: f32,
        override_rgba: Option<(&[u8], u32, u32)>,
    ) -> Option<egui::TextureId> {
        self.render_target_kind(
            device,
            queue,
            TargetSlot::Primary,
            mesh,
            yaw_rad,
            pitch_rad,
            override_rgba,
            false,
            false,
        );
        self.preview_tex_id
    }

    /// Renders the secondary interactive 3D preview target (e.g. Minecraft Dungeons Hero Gear
    /// screen) into its own registered `egui::TextureId` without clobbering Entity Library.
    pub fn render_secondary_preview(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &EntityPreviewMesh,
        yaw_rad: f32,
        pitch_rad: f32,
        override_rgba: Option<(&[u8], u32, u32)>,
    ) -> Option<egui::TextureId> {
        self.render_target_kind(
            device,
            queue,
            TargetSlot::Secondary,
            mesh,
            yaw_rad,
            pitch_rad,
            override_rgba,
            false,
            false,
        );
        self.secondary_tex_id
    }

    /// Renders an interactive 3D item preview (`256×256`) into its dedicated item target without
    /// ever colliding with Character/Entity previews, sampling Horizon's live entity/GUI atlas.
    pub fn render_item_primary(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &EntityPreviewMesh,
        yaw_rad: f32,
        pitch_rad: f32,
    ) -> Option<egui::TextureId> {
        self.render_target_kind(
            device,
            queue,
            TargetSlot::ItemPrimary,
            mesh,
            yaw_rad,
            pitch_rad,
            None,
            false,
            true,
        );
        self.item_primary_tex_id
    }

    /// Renders and caches a dedicated `64×64` 3D item thumbnail for `item_id` (kept separate
    /// from entity thumbnails so IDs like `minecraft:armor_stand` never collide).
    pub fn render_item_thumbnail(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        egui_renderer: &mut egui_wgpu::Renderer,
        item_id: &str,
        mesh: &EntityPreviewMesh,
    ) -> Option<egui::TextureId> {
        if let Some(existing) = self.item_thumbnails.get(item_id) {
            return Some(existing.tex_id);
        }
        if mesh.verts.len() < 4 {
            return None;
        }

        let target = create_color_target(
            device,
            egui_renderer,
            THUMBNAIL_SIZE,
            "studio_item_thumb_color",
        );
        let tex_id = target.tex_id;
        let key = item_id.to_owned();
        self.item_thumbnails.insert(key.clone(), target);

        self.render_target_kind(
            device,
            queue,
            TargetSlot::ItemThumbnail(&key),
            mesh,
            ITEM_THUMBNAIL_YAW_RAD,
            ITEM_THUMBNAIL_PITCH_RAD,
            None,
            true,
            true,
        );
        Some(tex_id)
    }

    /// Rebinds Horizon's shared entity/GUI atlas texture after a resource-pack reload.
    pub fn sync_atlas(&mut self, device: &wgpu::Device, atlas_texture: &wgpu::Texture) {
        let atlas_view = atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let atlas_bind_group = create_texture_bind_group(
            device,
            &self.bind_group_layout,
            &self.uniform_buffer,
            &atlas_view,
            &self.nearest_sampler,
            "studio_entity_preview_atlas_bg",
        );
        self._atlas_view = atlas_view;
        self.atlas_bind_group = atlas_bind_group;
    }

    /// Cleanly frees all cached 3D item thumbnail textures from `egui_renderer` and GPU memory.
    pub fn clear_item_thumbnails(&mut self, egui_renderer: &mut egui_wgpu::Renderer) {
        for (_, target) in std::mem::take(&mut self.item_thumbnails) {
            egui_renderer.free_texture(&target.tex_id);
        }
    }

    /// Renders and caches a square 3D thumbnail for `entity_id` and returns its `egui::TextureId`.
    pub fn render_thumbnail(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        egui_renderer: &mut egui_wgpu::Renderer,
        entity_id: &str,
        mesh: &EntityPreviewMesh,
        override_rgba: Option<(&[u8], u32, u32)>,
    ) -> Option<egui::TextureId> {
        if let Some(existing) = self.thumbnails.get(entity_id) {
            return Some(existing.tex_id);
        }
        if mesh.verts.len() < 4 {
            return None;
        }

        let target = create_color_target(
            device,
            egui_renderer,
            THUMBNAIL_SIZE,
            "studio_entity_thumb_color",
        );
        let tex_id = target.tex_id;
        let key = entity_id.to_owned();
        self.thumbnails.insert(key.clone(), target);

        self.render_target_kind(
            device,
            queue,
            TargetSlot::Thumbnail(&key),
            mesh,
            THUMBNAIL_YAW_RAD,
            THUMBNAIL_PITCH_RAD,
            override_rgba,
            true,
            false,
        );
        Some(tex_id)
    }

    /// Returns the currently registered interactive entity preview `egui::TextureId`, if ready.
    pub fn preview_texture_id(&self) -> Option<egui::TextureId> {
        self.preview_tex_id
    }

    /// Returns the currently registered secondary interactive preview `egui::TextureId`, if ready.
    pub fn secondary_preview_texture_id(&self) -> Option<egui::TextureId> {
        self.secondary_tex_id
    }

    /// Returns the registered `egui::TextureId` for the dedicated `256×256` 3D item preview.
    pub fn item_primary_texture_id(&self) -> Option<egui::TextureId> {
        self.item_primary_tex_id
    }

    /// Looks up a previously rendered entity thumbnail `egui::TextureId` by canonical entity ID.
    pub fn thumbnail_texture_id(&self, entity_id: &str) -> Option<egui::TextureId> {
        self.thumbnails.get(entity_id).map(|t| t.tex_id)
    }

    /// Looks up a previously rendered 3D item thumbnail `egui::TextureId` by canonical item ID.
    pub fn item_thumbnail_texture_id(&self, item_id: &str) -> Option<egui::TextureId> {
        self.item_thumbnails.get(item_id).map(|t| t.tex_id)
    }

    /// Returns the registered `egui::TextureId` for the transparent `256×256` active Sim 3D bust.
    pub fn sims_bust_active_texture_id(&self) -> Option<egui::TextureId> {
        self.sims_bust_active_tex_id
    }

    /// Returns the registered `egui::TextureId` for household member `idx`'s `128×128` 3D bust.
    pub fn sims_bust_member_texture_id(&self, idx: usize) -> Option<egui::TextureId> {
        self.sims_bust_member_tex_ids.get(idx).copied().flatten()
    }

    /// Renders a live hardware-depth 3D upper-body Sim bust with a **100% transparent
    /// premultiplied-alpha background** (zero backdrop vignette, zero floor grid!) directly into
    /// the selected persistent offscreen target (`Active` `256×256` or `Member(idx)` `128×128`)
    /// using Horizon's shared entity atlas texture.
    pub fn render_sims_bust(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot: SimsBustSlot,
        mesh: &EntityPreviewMesh,
        emotion_rim_rgb: [f32; 3],
    ) -> Option<egui::TextureId> {
        if let SimsBustSlot::Member(idx) = slot
            && idx >= self.sims_bust_members.len()
        {
            return None;
        }

        let quad_count = pack_entity_mesh_vertices(&mesh.verts, &mut self.scratch_vertex_bytes);
        let uniforms = build_sims_bust_uniforms(slot, emotion_rim_rgb);
        queue.write_buffer(&self.uniform_buffer, 0, &uniforms.to_le_bytes());

        if quad_count > 0 {
            let needed_vbytes = self.scratch_vertex_bytes.len() as u64;
            if needed_vbytes > self.vertex_buf_cap {
                let new_cap = needed_vbytes.next_power_of_two().max(INITIAL_VERTEX_BUF_BYTES);
                self.vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_entity_preview_vertices"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.vertex_buf_cap = new_cap;
            }
            queue.write_buffer(&self.vertex_buf, 0, &self.scratch_vertex_bytes);

            if quad_count > self.index_quad_cap {
                let new_quad_cap = quad_count.next_power_of_two().max(INITIAL_INDEX_QUAD_CAP);
                self.index_buf = create_quad_index_buffer(device, queue, new_quad_cap);
                self.index_quad_cap = new_quad_cap;
            }
        }

        let (color_view, depth_view, tex_id) = match slot {
            SimsBustSlot::Active => (
                &self.sims_bust_active.view,
                &self.preview_depth_view,
                self.sims_bust_active_tex_id,
            ),
            SimsBustSlot::Member(idx) => (
                &self.sims_bust_members[idx].view,
                &self.bust_member_depth_view,
                self.sims_bust_member_tex_ids[idx],
            ),
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("studio_sims_bust_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_sims_bust_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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

            if quad_count > 0 {
                let index_count = (quad_count * 6) as u32;
                pass.set_pipeline(&self.bust_entity_pipeline);
                pass.set_bind_group(0, &self.atlas_bind_group, &[]);
                pass.set_vertex_buffer(0, self.vertex_buf.slice(..));
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..index_count, 0, 0..1);
            }
        }

        queue.submit(Some(encoder.finish()));
        tex_id
    }

    /// Uploads override RGBA pixels into the reusable scratch texture, recreating it only when
    /// `(width, height)` changes. Returns `true` if the override texture is valid and ready to bind.
    fn prepare_override_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        override_rgba: Option<(&[u8], u32, u32)>,
    ) -> bool {
        let Some((rgba, width, height)) = override_rgba else {
            return false;
        };
        if width == 0 || height == 0 {
            return false;
        }
        let Some(expected_len) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return false;
        };
        if rgba.len() < expected_len {
            return false;
        }

        let needs_recreate = self
            .override_tex
            .as_ref()
            .is_none_or(|t| t.size != [width, height]);
        if needs_recreate {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("studio_entity_preview_override_tex"),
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
            let bind_group = create_texture_bind_group(
                device,
                &self.bind_group_layout,
                &self.uniform_buffer,
                &view,
                &self.nearest_sampler,
                "studio_entity_preview_override_bg",
            );
            self.override_tex = Some(OverrideTexture {
                texture,
                _view: view,
                bind_group,
                size: [width, height],
            });
        }

        if let Some(ov) = &self.override_tex {
            queue.write_texture(
                ov.texture.as_image_copy(),
                &rgba[..expected_len],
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
            true
        } else {
            false
        }
    }

    /// Packs `mesh` quads, uploads uniforms/vertices/floor grid, and executes the hardware-depth
    /// offscreen render pass into the selected color & depth targets.
    #[allow(clippy::too_many_arguments)]
    fn render_target_kind(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot: TargetSlot<'_>,
        mesh: &EntityPreviewMesh,
        yaw_rad: f32,
        pitch_rad: f32,
        override_rgba: Option<(&[u8], u32, u32)>,
        is_thumbnail: bool,
        is_item: bool,
    ) {
        let use_override = self.prepare_override_texture(device, queue, override_rgba);

        let quad_count = pack_entity_mesh_vertices(&mesh.verts, &mut self.scratch_vertex_bytes);
        let rig = build_framing_rig(mesh, yaw_rad, pitch_rad, is_thumbnail, is_item);

        queue.write_buffer(&self.uniform_buffer, 0, &rig.uniforms.to_le_bytes());

        if quad_count > 0 {
            let needed_vbytes = self.scratch_vertex_bytes.len() as u64;
            if needed_vbytes > self.vertex_buf_cap {
                let new_cap = needed_vbytes.next_power_of_two().max(INITIAL_VERTEX_BUF_BYTES);
                self.vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("studio_entity_preview_vertices"),
                    size: new_cap,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.vertex_buf_cap = new_cap;
            }
            queue.write_buffer(&self.vertex_buf, 0, &self.scratch_vertex_bytes);

            if quad_count > self.index_quad_cap {
                let new_quad_cap = quad_count.next_power_of_two().max(INITIAL_INDEX_QUAD_CAP);
                self.index_buf = create_quad_index_buffer(device, queue, new_quad_cap);
                self.index_quad_cap = new_quad_cap;
            }
        }

        pack_floor_grid_vertices(
            rig.center_xz,
            rig.floor_y,
            rig.grid_half_extent,
            &mut self.scratch_grid_bytes,
        );
        queue.write_buffer(&self.grid_vertex_buf, 0, &self.scratch_grid_bytes);

        let (color_view, depth_view) = match slot {
            TargetSlot::Primary => (&self.primary_target.view, &self.preview_depth_view),
            TargetSlot::Secondary => (&self.secondary_target.view, &self.preview_depth_view),
            TargetSlot::ItemPrimary => (&self.item_primary_target.view, &self.preview_depth_view),
            TargetSlot::Thumbnail(key) => {
                let Some(thumb) = self.thumbnails.get(key) else {
                    return;
                };
                (&thumb.view, &self.thumb_depth_view)
            }
            TargetSlot::ItemThumbnail(key) => {
                let Some(thumb) = self.item_thumbnails.get(key) else {
                    return;
                };
                (&thumb.view, &self.thumb_depth_view)
            }
        };

        let entity_bind_group = if use_override {
            self.override_tex
                .as_ref()
                .map(|ov| &ov.bind_group)
                .unwrap_or(&self.atlas_bind_group)
        } else {
            &self.atlas_bind_group
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("studio_entity_preview_encoder"),
        });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_entity_preview_pass"),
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
            pass.set_bind_group(0, &self.white_bind_group, &[]);
            pass.draw(0..3, 0..1);

            // 2. Real hardware depth-buffered Minecraft 26.3 entity geometry.
            if quad_count > 0 {
                let index_count = (quad_count * 6) as u32;
                pass.set_pipeline(&self.entity_pipeline);
                pass.set_bind_group(0, entity_bind_group, &[]);
                pass.set_vertex_buffer(0, self.vertex_buf.slice(..));
                pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..index_count, 0, 0..1);
            }

            // 3. Subtle 6x6 studio turntable floor grid at entity feet (depth-tested against mesh).
            pass.set_pipeline(&self.grid_pipeline);
            pass.set_bind_group(0, &self.white_bind_group, &[]);
            pass.set_vertex_buffer(0, self.grid_vertex_buf.slice(..));
            pass.draw(0..GRID_VERTEX_COUNT as u32, 0..1);
        }

        queue.submit(Some(encoder.finish()));
    }
}

enum TargetSlot<'a> {
    Primary,
    Secondary,
    ItemPrimary,
    Thumbnail(&'a str),
    ItemThumbnail(&'a str),
}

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

/// Decodes Horizon's `RGBA8_SNORM` vertex normal if present, otherwise computes a crisp flat
/// per-quad normal from the quad corners. Preserves zero normal for full-bright emissive layers
/// (e.g. Enderman, Spider, Phantom, Creaking, Copper Golem, and Breeze eyes).
#[inline]
fn quad_normal_for(quad: &[horizon_client_render::mesher::Vertex; 4]) -> Vec3 {
    let v0 = quad[0];
    // Horizon tags full-bright emissive eyes layers with normal = [0; 4] and non-zero HDR tier in layer[16..24].
    if v0.normal == [0; 4] && ((v0.layer >> 16) & 0xFF) != 0 {
        return Vec3::ZERO;
    }

    let vn = Vec3::new(
        f32::from(v0.normal[0]),
        f32::from(v0.normal[1]),
        f32::from(v0.normal[2]),
    );
    if vn.length_squared() > 1.0 {
        return vn.normalize_or(Vec3::Y);
    }

    let p0 = Vec3::from_array(quad[0].pos);
    let p1 = Vec3::from_array(quad[1].pos);
    let p2 = Vec3::from_array(quad[2].pos);
    let n012 = (p1 - p0).cross(p2 - p0);
    if n012.length_squared() > 1e-10 {
        return n012.normalize_or(Vec3::Y);
    }
    let p3 = Vec3::from_array(quad[3].pos);
    (p2 - p0).cross(p3 - p0).normalize_or(Vec3::Y)
}

/// Packs all valid 4-vertex quads from `verts` into little-endian bytes for `vertex_buf`.
/// Returns the number of packed quads.
fn pack_entity_mesh_vertices(
    verts: &[horizon_client_render::mesher::Vertex],
    out: &mut Vec<u8>,
) -> usize {
    out.clear();
    let max_quads = verts.len() / 4;
    if max_quads == 0 {
        return 0;
    }
    out.reserve(max_quads * 4 * VERTEX_STRIDE_BYTES);

    let mut quad_count = 0usize;
    for chunk in verts.chunks_exact(4) {
        let quad = [chunk[0], chunk[1], chunk[2], chunk[3]];
        if !quad
            .iter()
            .all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite())
        {
            continue;
        }
        let normal = quad_normal_for(&quad).to_array();
        for v in quad {
            let uv = [
                if v.uv[0].is_finite() { v.uv[0] } else { 0.0 },
                if v.uv[1].is_finite() { v.uv[1] } else { 0.0 },
            ];
            let gpu_vert = PreviewGpuVertex {
                pos: v.pos,
                normal,
                uv,
                color: unpack_rgba8(v.color),
            };
            gpu_vert.push_le_bytes(out);
        }
        quad_count += 1;
    }
    quad_count
}

/// Computes sanitized tight world-space bounds for `mesh`, falling back to vertex scan if
/// `bounds_min`/`bounds_max` are invalid or collapsed.
fn sanitized_bounds(mesh: &EntityPreviewMesh) -> (Vec3, Vec3) {
    let min_v = Vec3::from_array(mesh.bounds_min);
    let max_v = Vec3::from_array(mesh.bounds_max);
    if min_v.is_finite()
        && max_v.is_finite()
        && min_v.x <= max_v.x
        && min_v.y <= max_v.y
        && min_v.z <= max_v.z
        && (max_v - min_v).length_squared() > 1e-6
    {
        return (min_v, max_v);
    }

    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for v in &mesh.verts {
        let p = Vec3::from_array(v.pos);
        if p.is_finite() {
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    if lo.is_finite() && hi.is_finite() && lo.x <= hi.x && lo.y <= hi.y && lo.z <= hi.z {
        (lo, hi)
    } else {
        (Vec3::new(-0.4, 0.0, -0.4), Vec3::new(0.4, 1.8, 0.4))
    }
}

/// Computes the stable hero chest-up perspective camera (`fov = 31°`) and warm studio key +
/// emotion-tinted rim lighting uniforms for [`EntityPreviewPass::render_sims_bust`].
fn build_sims_bust_uniforms(slot: SimsBustSlot, emotion_rim_rgb: [f32; 3]) -> PreviewUniforms {
    let (eye, target) = match slot {
        SimsBustSlot::Active => (Vec3::new(0.42, 1.48, 2.25), Vec3::new(0.0, 1.34, 0.0)),
        SimsBustSlot::Member(_) => (Vec3::new(0.32, 1.56, 1.82), Vec3::new(0.0, 1.46, 0.0)),
    };

    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    let proj = Mat4::perspective_rh(SIMS_BUST_FOV_DEG.to_radians(), 1.0, 0.05, 24.0);
    let mvp = proj * view;

    let cam_to_eye = (eye - target).normalize_or(Vec3::Z);
    let cam_right = Vec3::Y.cross(cam_to_eye).normalize_or(Vec3::X);
    let cam_up = cam_to_eye.cross(cam_right).normalize_or(Vec3::Y);

    // Warm front-right studio key light + soft back-left fill/rim light.
    let key_dir = (cam_right * 0.52 + cam_up * 0.72 + cam_to_eye * 0.68).normalize_or(Vec3::Y);
    let fill_dir = (-cam_right * 0.68 + cam_up * 0.36 - cam_to_eye * 0.35).normalize_or(Vec3::Y);
    let rim = [
        if emotion_rim_rgb[0].is_finite() {
            emotion_rim_rgb[0].clamp(0.0, 1.0)
        } else {
            0.25
        },
        if emotion_rim_rgb[1].is_finite() {
            emotion_rim_rgb[1].clamp(0.0, 1.0)
        } else {
            0.85
        },
        if emotion_rim_rgb[2].is_finite() {
            emotion_rim_rgb[2].clamp(0.0, 1.0)
        } else {
            0.45
        },
    ];

    PreviewUniforms {
        mvp: mvp.to_cols_array(),
        model_mat: Mat4::IDENTITY.to_cols_array(),
        camera_pos: [eye.x, eye.y, eye.z, 0.0],
        key_dir: [key_dir.x, key_dir.y, key_dir.z, 0.0],
        fill_dir: [fill_dir.x, fill_dir.y, fill_dir.z, 0.0],
        grid_params: [rim[0], rim[1], rim[2], 1.0],
    }
}

/// Computes the auto-framed orbit perspective camera, camera-relative two-light rig, and studio
/// turntable floor grid bounds.
///
/// In Horizon (`body_yaw = 0.0`) and `overlay_geometry.rs`, entities stand upright along `+Y`
/// with their front face looking toward `+Z`. Placing the orbit camera at
/// `(sin(yaw) * cos(pitch), sin(pitch), cos(yaw) * cos(pitch)) * d` keeps the entity facing
/// directly toward the viewer at `yaw = 0` and at a crisp front-3/4 angle around `yaw = 0.52..0.62`.
fn build_framing_rig(
    mesh: &EntityPreviewMesh,
    yaw_rad: f32,
    pitch_rad: f32,
    is_thumbnail: bool,
    is_item: bool,
) -> FramingRig {
    let (min_v, max_v) = sanitized_bounds(mesh);
    let center = (min_v + max_v) * 0.5;
    let extents = (max_v - min_v).max(Vec3::splat(0.05));
    let min_radius = if is_item { 0.16 } else { 0.35 };
    let radius = (extents.length() * 0.5).max(min_radius);

    let yaw = if yaw_rad.is_finite() { yaw_rad } else { 0.55 };
    let pitch = if pitch_rad.is_finite() {
        pitch_rad.clamp(-1.35, 1.35)
    } else {
        0.28
    };

    let half_fov = (CAMERA_FOV_DEG * 0.5).to_radians();
    let pad_mul = if is_item {
        if is_thumbnail { 1.02 } else { 1.06 }
    } else {
        1.12
    };
    let dist = (radius / half_fov.sin()) * pad_mul;

    let cos_p = pitch.cos();
    let eye_dir = Vec3::new(yaw.sin() * cos_p, pitch.sin(), yaw.cos() * cos_p).normalize_or(Vec3::Z);
    let eye = center + eye_dir * dist;

    let view = Mat4::look_at_rh(eye, center, Vec3::Y);
    let proj = Mat4::perspective_rh(CAMERA_FOV_DEG.to_radians(), 1.0, 0.02, dist * 4.0 + 20.0);
    let mvp = proj * view;

    // Derive camera-basis vectors so warm key & cool fill lighting stay sculptural at every orbit angle.
    let cam_to_eye = (eye - center).normalize_or(Vec3::Z);
    let cam_right = Vec3::Y.cross(cam_to_eye).normalize_or(Vec3::X);
    let cam_up = cam_to_eye.cross(cam_right).normalize_or(Vec3::Y);

    let key_dir = (cam_right * 0.48 + cam_up * 0.78 + cam_to_eye * 0.62).normalize_or(Vec3::Y);
    let fill_dir = (-cam_right * 0.65 + cam_up * 0.35 - cam_to_eye * 0.45).normalize_or(Vec3::Y);

    let grid_half_extent = if is_item {
        (extents.x.max(extents.z) * 0.95)
            .max(radius * 0.76)
            .clamp(0.28, 4.0)
    } else {
        (extents.x.max(extents.z) * 0.90)
            .max(radius * 0.72)
            .clamp(0.45, 18.0)
    };
    let grid_alpha = if is_thumbnail {
        if is_item { 0.18 } else { 0.34 }
    } else if is_item {
        0.52
    } else {
        0.72
    };

    let uniforms = PreviewUniforms {
        mvp: mvp.to_cols_array(),
        model_mat: Mat4::IDENTITY.to_cols_array(),
        camera_pos: [eye.x, eye.y, eye.z, if is_thumbnail { 1.0 } else { 0.0 }],
        key_dir: [key_dir.x, key_dir.y, key_dir.z, 0.0],
        fill_dir: [fill_dir.x, fill_dir.y, fill_dir.z, 0.0],
        grid_params: [center.x, center.z, grid_half_extent, grid_alpha],
    };

    FramingRig {
        uniforms,
        floor_y: min_v.y - if is_item { 0.015 } else { 0.002 },
        center_xz: [center.x, center.z],
        grid_half_extent,
    }
}

/// Builds a `6×6` matte studio turntable floor grid centered beneath the entity at `floor_y`.
fn pack_floor_grid_vertices(
    center_xz: [f32; 2],
    floor_y: f32,
    half_extent: f32,
    out: &mut Vec<u8>,
) {
    out.clear();
    out.reserve(GRID_VERTEX_COUNT * VERTEX_STRIDE_BYTES);

    let cx = center_xz[0];
    let cz = center_xz[1];
    let step = (half_extent * 2.0) / GRID_CELLS as f32;
    let center_idx = GRID_CELLS / 2;

    for i in 0..=GRID_CELLS {
        let offset = -half_extent + step * i as f32;
        let is_axis = i == center_idx;
        let x_line_col = if is_axis {
            [0.44, 0.34, 0.36, 0.72] // subtle warm X center axis tint
        } else {
            [0.34, 0.37, 0.44, 0.48]
        };
        let z_line_col = if is_axis {
            [0.34, 0.42, 0.56, 0.72] // subtle cool Z center axis tint
        } else {
            [0.34, 0.37, 0.44, 0.48]
        };

        // Line parallel to X axis (constant Z = cz + offset)
        PreviewGpuVertex {
            pos: [cx - half_extent, floor_y, cz + offset],
            normal: [0.0, 0.0, 0.0],
            uv: [0.0, 0.0],
            color: x_line_col,
        }
        .push_le_bytes(out);
        PreviewGpuVertex {
            pos: [cx + half_extent, floor_y, cz + offset],
            normal: [0.0, 0.0, 0.0],
            uv: [1.0, 0.0],
            color: x_line_col,
        }
        .push_le_bytes(out);

        // Line parallel to Z axis (constant X = cx + offset)
        PreviewGpuVertex {
            pos: [cx + offset, floor_y, cz - half_extent],
            normal: [0.0, 0.0, 0.0],
            uv: [0.0, 0.0],
            color: z_line_col,
        }
        .push_le_bytes(out);
        PreviewGpuVertex {
            pos: [cx + offset, floor_y, cz + half_extent],
            normal: [0.0, 0.0, 0.0],
            uv: [1.0, 0.0],
            color: z_line_col,
        }
        .push_le_bytes(out);
    }
}

fn create_color_target(
    device: &wgpu::Device,
    egui_renderer: &mut egui_wgpu::Renderer,
    size: u32,
    label: &str,
) -> RenderTarget {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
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
    }
}

fn create_depth_target(
    device: &wgpu::Device,
    size: u32,
    label: &str,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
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
        label: Some("studio_entity_preview_white_1x1"),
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
    queue.write_texture(
        texture.as_image_copy(),
        &[255u8, 255, 255, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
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
        label: Some("studio_entity_preview_indices"),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, &bytes);
    buffer
}

fn create_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("studio_entity_preview_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn create_texture_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buffer: &wgpu::Buffer,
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
                resource: uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

const PREVIEW_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3,
    1 => Float32x3,
    2 => Float32x2,
    3 => Float32x4,
];

fn preview_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: VERTEX_STRIDE_BYTES as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &PREVIEW_VERTEX_ATTRIBUTES,
    }
}

/// Premultiplied-safe alpha blend that keeps the offscreen render target opaque (`a = 1.0`)
/// so `egui_wgpu` composites the preview cleanly while translucent entity layers still blend.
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
        label: Some("studio_entity_preview_backdrop_pipeline"),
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

fn create_entity_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_entity_preview_mesh_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_entity"),
            compilation_options: Default::default(),
            buffers: &[Some(preview_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_entity"),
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

fn create_bust_entity_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_sims_bust_premult_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_entity"),
            compilation_options: Default::default(),
            buffers: &[Some(preview_vertex_buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_entity_premult"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: COLOR_FORMAT,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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

fn create_grid_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("studio_entity_preview_grid_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_entity"),
            compilation_options: Default::default(),
            buffers: &[Some(preview_vertex_buffer_layout())],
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sims_bust_uniforms_and_premult_shader_are_well_formed() {
        assert!(ENTITY_PREVIEW_WGSL.contains("fn fs_entity_premult("));
        let active = build_sims_bust_uniforms(SimsBustSlot::Active, [0.18, 0.78, 0.36]);
        let member = build_sims_bust_uniforms(SimsBustSlot::Member(0), [1.4, -0.2, f32::NAN]);

        assert!(active.mvp.iter().all(|v| v.is_finite()));
        assert!(member.mvp.iter().all(|v| v.is_finite()));
        // Active hero bust frames waist-up from further back than Member head-and-shoulders
        assert!(active.camera_pos[2] > member.camera_pos[2]);
        assert!((active.grid_params[0] - 0.18).abs() < 1e-5);
        assert!((member.grid_params[0] - 1.0).abs() < 1e-5);
        assert!((member.grid_params[1] - 0.0).abs() < 1e-5);
        assert!(member.grid_params[2].is_finite());

        // Project waist (y=0.72) and crown (y=1.86) through Active MVP and verify both lie inside NDC
        let mvp = Mat4::from_cols_array(&active.mvp);
        for &y in &[0.72_f32, 1.34, 1.86] {
            let clip = mvp * glam::Vec4::new(0.0, y, 0.0, 1.0);
            assert!(clip.w > 0.0);
            let ndc_y = clip.y / clip.w;
            assert!(
                (-1.02..=1.02).contains(&ndc_y),
                "expected y={y} to stay framed cleanly inside Active bust NDC, got ndc_y={ndc_y}"
            );
        }
    }
}
