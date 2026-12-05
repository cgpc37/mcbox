//! Offscreen wgpu 30 3D Viewport Renderer for the Studio PoC.
//!
//! Renders a Minecraft-style voxel stage, an articulated humanoid rig driven by `studio-timeline`,
//! and 3D world-space gizmos (grid, bone skeleton, camera motion curve & frustum, pivot axes)
//! directly into an offscreen `wgpu::Texture` registered with `egui-wgpu` (zero CPU copy).
//!
//! Architectural bridge note: Horizon's `horizon-client-render::gfx::Renderer::offscreen_frame()`
//! produces the exact same `wgpu 30` offscreen texture on the same `wgpu::Device`, so this
//! backend can be swapped for a full Minecraft 26.3 world + Iris shader pack viewport.

use crate::ui::PlacedModel;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;
use studio_timeline::{BoneId, CameraPose, EvaluatedBone, EvaluatedMeshPart, Sequence};
use wgpu::util::DeviceExt;

const SHADER_WGSL: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

struct MeshIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

struct MeshOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vs_mesh(v: MeshIn) -> MeshOut {
    var out: MeshOut;
    out.clip_pos = u.view_proj * vec4<f32>(v.pos, 1.0);
    out.normal = v.normal;
    out.color = v.color;
    return out;
}

@fragment
fn fs_mesh(in: MeshOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let sun = normalize(u.sun_dir.xyz);
    let ndl = max(dot(n, sun), 0.0);
    // Crisp Minecraft-style cardinal face shading + warm sun + cool sky ambient
    let sky_fill = 0.35 + 0.15 * max(n.y, 0.0);
    let shade = sky_fill + 0.65 * ndl;
    let rgb = in.color * shade;
    return vec4<f32>(rgb, 1.0);
}

struct LineIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec3<f32>,
};

struct LineOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_line(v: LineIn) -> LineOut {
    var out: LineOut;
    out.clip_pos = u.view_proj * vec4<f32>(v.pos, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    sun_dir: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MeshVertex {
    pos: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineVertex {
    pos: [f32; 3],
    color: [f32; 3],
}

/// Interactive editor orbit camera (Blender-style navigation).
#[derive(Clone, Copy, Debug)]
pub struct EditorCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_degrees: f32,
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 1.2, 0.0),
            yaw: 0.72,
            pitch: 0.36,
            distance: 9.0,
            fov_degrees: 50.0,
        }
    }
}

impl EditorCamera {
    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cos_p * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * cos_p * self.yaw.cos(),
        );
        self.target + offset
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.48, 1.48);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.distance * 0.0018;
        self.target -= right * (dx * scale);
        self.target += up * (dy * scale);
    }

    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * (1.0 - delta * 0.12)).clamp(1.5, 45.0);
    }

    /// Computes orthonormal right, up, forward basis vectors for this camera.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let right = if right.length_squared() < 1e-5 {
            Vec3::X
        } else {
            right
        };
        let up = right.cross(forward).normalize_or_zero();
        (right, up, forward)
    }

    /// Rotates camera orientation around the eye position (First-Person look).
    pub fn first_person_look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye_position();
        self.yaw -= dx * 0.0055;
        self.pitch = (self.pitch + dy * 0.0055).clamp(-1.45, 1.45);
        let cos_p = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cos_p * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            self.distance * cos_p * self.yaw.cos(),
        );
        self.target = eye - offset;
    }

    /// Translates the camera along its horizontal forward/right and world-up axes.
    pub fn first_person_move(&mut self, forward_amt: f32, right_amt: f32, up_amt: f32) {
        let (right, _, forward) = self.basis();
        let flat_fwd = Vec3::new(forward.x, 0.0, forward.z).normalize_or_zero();
        let flat_right = Vec3::new(right.x, 0.0, right.z).normalize_or_zero();
        self.target += flat_fwd * forward_amt + flat_right * right_amt + Vec3::Y * up_amt;
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y);
        let proj = Mat4::perspective_rh(self.fov_degrees.to_radians(), aspect.max(0.01), 0.05, 160.0);
        proj * view
    }
}

pub fn director_view_proj(pose: CameraPose, aspect: f32) -> Mat4 {
    let forward = (pose.target - pose.position).normalize_or_zero();
    let base_up = if forward.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let roll_quat = glam::Quat::from_axis_angle(forward, pose.roll_degrees.to_radians());
    let up = roll_quat * base_up;
    let view = Mat4::look_at_rh(pose.position, pose.target, up);
    let proj = Mat4::perspective_rh(pose.fov_degrees.to_radians(), aspect.max(0.01), 0.05, 160.0);
    proj * view
}

/// Visual overlay toggles for the 3D viewport.
#[derive(Clone, Copy, Debug)]
pub struct ViewportOverlays {
    pub show_stage: bool,
    pub show_grid: bool,
    pub show_skeleton: bool,
    pub show_camera_path: bool,
    pub show_trigger_zone: bool,
    /// 3D Onion Skinning (ghost frames before/after current time, BBS 2 / Blender style).
    pub onion_skin_enabled: bool,
    pub onion_skin_prev: u32,
    pub onion_skin_next: u32,
    pub onion_skin_step_frames: u32,
}

impl Default for ViewportOverlays {
    fn default() -> Self {
        Self {
            show_stage: true,
            show_grid: true,
            show_skeleton: true,
            show_camera_path: true,
            show_trigger_zone: true,
            onion_skin_enabled: false,
            onion_skin_prev: 2,
            onion_skin_next: 2,
            onion_skin_step_frames: 6,
        }
    }
}

pub struct OffscreenViewport {
    color_format: wgpu::TextureFormat,
    size: [u32; 2],
    color_texture: wgpu::Texture,
    color_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    egui_texture_id: egui::TextureId,
    mesh_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    line_through_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    stage_vertices: Vec<MeshVertex>,
}

impl OffscreenViewport {
    pub fn new(
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        width: u32,
        height: u32,
    ) -> Self {
        let width = width.max(64);
        let height = height.max(64);
        let color_format = wgpu::TextureFormat::Rgba8Unorm;

        let (color_texture, color_view, depth_view) =
            create_targets(device, color_format, width, height);
        let egui_texture_id = egui_renderer.register_native_texture(
            device,
            &color_view,
            wgpu::FilterMode::Linear,
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("studio_viewport_shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
        });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("studio_viewport_uniforms"),
            contents: bytemuck::bytes_of(&Uniforms {
                view_proj: Mat4::IDENTITY.to_cols_array_2d(),
                sun_dir: [0.45, 0.85, 0.35, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("studio_viewport_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("studio_viewport_bg"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("studio_viewport_pl"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("studio_mesh_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_mesh"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MeshVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x3
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_mesh"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let make_line_pipeline = |label: &str, depth_test: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_line"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<LineVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3,
                            1 => Float32x3
                        ],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_line"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(if depth_test {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let line_pipeline = make_line_pipeline("studio_line_depth", true);
        let line_through_pipeline = make_line_pipeline("studio_line_through", false);

        Self {
            color_format,
            size: [width, height],
            color_texture,
            color_view,
            depth_view,
            egui_texture_id,
            mesh_pipeline,
            line_pipeline,
            line_through_pipeline,
            uniform_buffer,
            uniform_bind_group,
            stage_vertices: build_minecraft_stage(),
        }
    }

    pub fn texture_id(&self) -> egui::TextureId {
        self.egui_texture_id
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }

    pub fn ensure_size(
        &mut self,
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
        width: u32,
        height: u32,
    ) {
        let width = width.clamp(64, 4096);
        let height = height.clamp(64, 4096);
        if self.size == [width, height] {
            return;
        }
        let (color_texture, color_view, depth_view) =
            create_targets(device, self.color_format, width, height);
        egui_renderer.update_egui_texture_from_wgpu_texture(
            device,
            &color_view,
            wgpu::FilterMode::Linear,
            self.egui_texture_id,
        );
        self.color_texture = color_texture;
        self.color_view = color_view;
        self.depth_view = depth_view;
        self.size = [width, height];
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        sequence: &Sequence,
        custom_models: &[PlacedModel],
        editor_camera: &EditorCamera,
        use_director_camera: bool,
        selected_actor_bone: Option<(usize, BoneId)>,
        overlays: &ViewportOverlays,
        time_of_day: f32,
    ) {
        let aspect = self.size[0] as f32 / self.size[1].max(1) as f32;
        let director_pose = sequence.camera.sample(sequence.current_time);
        let view_proj = if use_director_camera {
            director_view_proj(director_pose, aspect)
        } else {
            editor_camera.view_proj(aspect)
        };

        let sun_angle = (time_of_day * std::f32::consts::TAU) - 0.5;
        let sun_dir = Vec3::new(sun_angle.cos() * 0.6, sun_angle.sin().max(0.18), 0.35).normalize();

        queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms {
                view_proj: view_proj.to_cols_array_2d(),
                sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, 0.0],
            }),
        );

        let evaluated_actors: Vec<(Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>)> = sequence
            .actors
            .iter()
            .map(|a| a.evaluate_full(sequence.current_time))
            .collect();

        // Assemble dynamic meshes (stage + articulated bendable rigs + imported Blockbench models)
        let mut meshes = Vec::with_capacity(self.stage_vertices.len() + 1024);
        if overlays.show_stage {
            meshes.extend_from_slice(&self.stage_vertices);
        }
        for (actor_idx, (parts, _)) in evaluated_actors.iter().enumerate() {
            let sel = selected_actor_bone
                .filter(|(a, _)| *a == actor_idx)
                .map(|(_, b)| b);
            append_rig_parts(&mut meshes, parts, sel);
        }
        let no_overrides = BTreeMap::new();
        for placed in custom_models {
            for cube in placed
                .model
                .evaluate(placed.position, placed.rotation_deg, &no_overrides)
            {
                push_box(&mut meshes, cube.world_matrix, cube.size, cube.color);
            }
        }

        // Assemble depth-tested lines (world grid, camera path, trigger zone)
        let mut lines_depth = Vec::with_capacity(512);
        if overlays.show_grid {
            append_world_grid(&mut lines_depth, 8);
        }
        if overlays.show_camera_path && !use_director_camera {
            append_camera_path(&mut lines_depth, sequence);
            append_camera_frustum(&mut lines_depth, director_pose);
        }
        if overlays.show_trigger_zone {
            append_wire_box(
                &mut lines_depth,
                sequence.trigger.center,
                sequence.trigger.size,
                [0.25, 0.92, 0.65],
            );
        }

        // Assemble see-through gizmo lines (skeleton bones + pivot axes)
        let mut lines_through = Vec::with_capacity(256);
        if overlays.show_skeleton {
            for (actor_idx, (_, bones)) in evaluated_actors.iter().enumerate() {
                let sel = selected_actor_bone
                    .filter(|(a, _)| *a == actor_idx)
                    .map(|(_, b)| b);
                append_skeleton_gizmo(&mut lines_through, bones, sel);
            }
        }

        let mesh_buf = (!meshes.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("studio_mesh_vb"),
                contents: bytemuck::cast_slice(&meshes),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let line_depth_buf = (!lines_depth.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("studio_line_depth_vb"),
                contents: bytemuck::cast_slice(&lines_depth),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });
        let line_through_buf = (!lines_through.is_empty()).then(|| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("studio_line_through_vb"),
                contents: bytemuck::cast_slice(&lines_through),
                usage: wgpu::BufferUsages::VERTEX,
            })
        });

        // Sky color responds smoothly to time_of_day
        let daylight = sun_dir.y.clamp(0.15, 1.0) as f64;
        let sky_color = wgpu::Color {
            r: 0.14 + 0.34 * daylight,
            g: 0.22 + 0.48 * daylight,
            b: 0.34 + 0.56 * daylight,
            a: 1.0,
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("studio_offscreen_viewport_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(sky_color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_bind_group(0, &self.uniform_bind_group, &[]);

        if let Some(buf) = &mesh_buf {
            pass.set_pipeline(&self.mesh_pipeline);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..meshes.len() as u32, 0..1);
        }
        if let Some(buf) = &line_depth_buf {
            pass.set_pipeline(&self.line_pipeline);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..lines_depth.len() as u32, 0..1);
        }
        if let Some(buf) = &line_through_buf {
            pass.set_pipeline(&self.line_through_pipeline);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(0..lines_through.len() as u32, 0..1);
        }
    }
}

fn create_targets(
    device: &wgpu::Device,
    color_format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::TextureView) {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let color_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_viewport_color"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: color_format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_texture.create_view(&Default::default());

    let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("studio_viewport_depth"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_texture.create_view(&Default::default());

    (color_texture, color_view, depth_view)
}

fn build_minecraft_stage() -> Vec<MeshVertex> {
    let mut verts = Vec::new();
    // 11x11 grass/dirt platform with stone path & small stylized Minecraft oak tree
    for gx in -5i32..=5i32 {
        for gz in -5i32..=5i32 {
            let is_path = gz == 0 && (-3..=3).contains(&gx);
            let top_color = if is_path {
                [0.54, 0.55, 0.56] // stone path
            } else if (gx + gz).rem_euclid(2) == 0 {
                [0.34, 0.64, 0.25] // grass light
            } else {
                [0.30, 0.58, 0.22] // grass subtle checker
            };
            push_box(
                &mut verts,
                Mat4::from_translation(Vec3::new(gx as f32, -0.5, gz as f32)),
                Vec3::ONE,
                top_color,
            );
        }
    }

    // Oak tree prop at (-3, 0, -3)
    for y in 0..4 {
        push_box(
            &mut verts,
            Mat4::from_translation(Vec3::new(-3.0, y as f32 + 0.5, -3.0)),
            Vec3::ONE,
            [0.44, 0.30, 0.17],
        );
    }
    for lx in -1..=1 {
        for lz in -1..=1 {
            for ly in 3..=4 {
                if lx == 0 && lz == 0 && ly == 3 {
                    continue;
                }
                push_box(
                    &mut verts,
                    Mat4::from_translation(Vec3::new(
                        -3.0 + lx as f32,
                        ly as f32 + 0.5,
                        -3.0 + lz as f32,
                    )),
                    Vec3::ONE,
                    [0.20, 0.48, 0.18],
                );
            }
        }
    }
    push_box(
        &mut verts,
        Mat4::from_translation(Vec3::new(-3.0, 5.5, -3.0)),
        Vec3::ONE,
        [0.24, 0.54, 0.21],
    );

    // Stone pillar + glowing lantern prop at (3, 0, -2)
    push_box(
        &mut verts,
        Mat4::from_translation(Vec3::new(3.0, 0.5, -2.0)),
        Vec3::new(1.0, 1.0, 1.0),
        [0.48, 0.49, 0.52],
    );
    push_box(
        &mut verts,
        Mat4::from_translation(Vec3::new(3.0, 1.35, -2.0)),
        Vec3::new(0.45, 0.6, 0.45),
        [0.98, 0.78, 0.28],
    );

    verts
}

fn append_rig_parts(
    out: &mut Vec<MeshVertex>,
    parts: &[EvaluatedMeshPart],
    selected_bone: Option<BoneId>,
) {
    for part in parts {
        if part.is_overlay {
            continue;
        }
        let mut color = part.fallback_color;
        if selected_bone == Some(part.bone) {
            color = [
                (color[0] * 0.55 + 0.45).min(1.0),
                (color[1] * 0.55 + 0.40).min(1.0),
                (color[2] * 0.45 + 0.08).min(1.0),
            ];
        }
        push_box(out, part.world_matrix, part.size, color);
    }
}

fn push_box(out: &mut Vec<MeshVertex>, transform: Mat4, size: Vec3, color: [f32; 3]) {
    let h = size * 0.5;
    let faces: [([Vec3; 4], Vec3); 6] = [
        // +Z
        (
            [
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
            ],
            Vec3::Z,
        ),
        // -Z
        (
            [
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
            ],
            Vec3::NEG_Z,
        ),
        // +X
        (
            [
                Vec3::new(h.x, -h.y, h.z),
                Vec3::new(h.x, -h.y, -h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(h.x, h.y, h.z),
            ],
            Vec3::X,
        ),
        // -X
        (
            [
                Vec3::new(-h.x, -h.y, -h.z),
                Vec3::new(-h.x, -h.y, h.z),
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::NEG_X,
        ),
        // +Y
        (
            [
                Vec3::new(-h.x, h.y, h.z),
                Vec3::new(h.x, h.y, h.z),
                Vec3::new(h.x, h.y, -h.z),
                Vec3::new(-h.x, h.y, -h.z),
            ],
            Vec3::Y,
        ),
        // -Y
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

    let normal_mat = glam::Mat3::from_mat4(transform);
    for (corners, local_n) in faces {
        let n = (normal_mat * local_n).normalize_or_zero().to_array();
        let p = corners.map(|c| transform.transform_point3(c).to_array());
        for idx in [0, 1, 2, 0, 2, 3] {
            out.push(MeshVertex {
                pos: p[idx],
                normal: n,
                color,
            });
        }
    }
}

fn push_line(out: &mut Vec<LineVertex>, a: Vec3, b: Vec3, color: [f32; 3]) {
    out.push(LineVertex {
        pos: a.to_array(),
        color,
    });
    out.push(LineVertex {
        pos: b.to_array(),
        color,
    });
}

fn append_world_grid(out: &mut Vec<LineVertex>, half: i32) {
    let y = 0.004;
    for i in -half..=half {
        let f = i as f32;
        let c = if i == 0 {
            [0.45, 0.45, 0.48]
        } else {
            [0.24, 0.26, 0.30]
        };
        push_line(out, Vec3::new(f, y, -half as f32), Vec3::new(f, y, half as f32), c);
        push_line(out, Vec3::new(-half as f32, y, f), Vec3::new(half as f32, y, f), c);
    }
    // World origin X (red) and Z (blue)
    push_line(out, Vec3::new(0.0, y + 0.01, 0.0), Vec3::new(2.0, y + 0.01, 0.0), [0.95, 0.25, 0.25]);
    push_line(out, Vec3::new(0.0, y + 0.01, 0.0), Vec3::new(0.0, y + 0.01, 2.0), [0.25, 0.55, 0.95]);
}

fn append_camera_path(out: &mut Vec<LineVertex>, sequence: &Sequence) {
    let steps = 64;
    let mut prev = sequence.camera.sample(0.0).position;
    for i in 1..=steps {
        let t = (i as f64 / steps as f64) * sequence.duration;
        let curr = sequence.camera.sample(t).position;
        push_line(out, prev, curr, [0.98, 0.72, 0.20]);
        prev = curr;
    }
}

fn append_camera_frustum(out: &mut Vec<LineVertex>, pose: CameraPose) {
    let forward = (pose.target - pose.position).normalize_or_zero();
    let base_up = if forward.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let roll_q = glam::Quat::from_axis_angle(forward, pose.roll_degrees.to_radians());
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

    let col = [1.0, 0.85, 0.28];
    for corner in [tl, tr, br, bl] {
        push_line(out, pose.position, corner, col);
    }
    push_line(out, tl, tr, col);
    push_line(out, tr, br, col);
    push_line(out, br, bl, col);
    push_line(out, bl, tl, col);
    // Look-at ray
    push_line(out, pose.position, pose.target, [0.85, 0.55, 0.15]);
}

fn append_wire_box(out: &mut Vec<LineVertex>, center: Vec3, size: Vec3, color: [f32; 3]) {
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
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ] {
        push_line(out, c[a], c[b], color);
    }
}

fn append_skeleton_gizmo(
    out: &mut Vec<LineVertex>,
    bones: &[EvaluatedBone],
    selected_bone: Option<BoneId>,
) {
    for bone in bones {
        if let Some(parent_pivot) = bone.parent_pivot {
            let col = if selected_bone == Some(bone.id) {
                [1.0, 0.88, 0.15]
            } else {
                [0.25, 0.85, 1.0]
            };
            push_line(out, parent_pivot, bone.world_pivot, col);
        }
        if selected_bone == Some(bone.id) {
            // Local XYZ axis gizmo at selected bone pivot
            let o = bone.world_pivot;
            let rot = glam::Mat3::from_mat4(bone.world_matrix);
            let len = 0.55;
            push_line(out, o, o + rot * Vec3::X * len, [1.0, 0.2, 0.2]);
            push_line(out, o, o + rot * Vec3::Y * len, [0.2, 1.0, 0.2]);
            push_line(out, o, o + rot * Vec3::Z * len, [0.2, 0.5, 1.0]);
        }
    }
}
