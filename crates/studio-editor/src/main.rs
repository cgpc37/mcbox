//! MC Rust Studio — Phase 1 Proof-of-Concept.
//!
//! Demonstrates a native `wgpu 30` + `winit 0.30` + `egui 0.38` + `egui_dock 0.23` editor
//! embedding an offscreen 3D viewport texture with zero CPU copies, matching Horizon's exact
//! GPU/window stack (`wgpu 30.0.1`, `winit 0.30.13`, `glam 0.30`).
//!
//! Run interactively: `cargo run --profile fast -p studio-editor`
//! Run smoke test:    `cargo run --profile fast -p studio-editor -- --smoke`

use std::sync::Arc;
use std::time::Instant;
use studio_editor::{ui::StudioState, viewport_renderer::OffscreenViewport};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

struct GpuApp {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface_config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    viewport: OffscreenViewport,
    state: StudioState,
    last_frame: Instant,
}

impl GpuApp {
    fn new(event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn std::error::Error>> {
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("MC Rust Studio — Phase 1 Viewport & Animation PoC")
                    .with_inner_size(winit::dpi::LogicalSize::new(1440.0, 860.0)),
            )?,
        );

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(window.clone()),
        ));
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::default(),
        };
        surface.configure(&device, &surface_config);

        let egui_ctx = egui::Context::default();
        studio_editor::ui::apply_theme(&egui_ctx);
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let mut egui_renderer = egui_wgpu::Renderer::new(
            &device,
            format,
            egui_wgpu::RendererOptions::default(),
        );

        let viewport = OffscreenViewport::new(&device, &mut egui_renderer, 960, 540);

        Ok(Self {
            window,
            surface,
            device,
            queue,
            surface_config,
            egui_ctx,
            egui_state,
            egui_renderer,
            viewport,
            state: StudioState::default(),
            last_frame: Instant::now(),
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.surface_config.width = width;
            self.surface_config.height = height;
            self.surface.configure(&self.device, &self.surface_config);
        }
    }

    fn render_frame(&mut self) -> bool {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().clamp(0.0001, 0.1);
        self.last_frame = now;
        self.state.last_fps = self.state.last_fps * 0.9 + (1.0 / dt as f32) * 0.1;
        if self.state.is_playing_experience() {
            let flat = studio_editor::play_mode::FlatFloorVoxelQuery::default();
            self.state.step_play_mode(dt, &flat);
        }
        self.state.advance_playback(dt);

        // Resize offscreen 3D viewport to match egui panel's physical dimensions
        let [vw, vh] = self.state.viewport_desired_size;
        self.viewport
            .ensure_size(&self.device, &mut self.egui_renderer, vw, vh);

        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.surface_config);
                return false;
            }
            _ => return false,
        };
        let swapchain_view = output.texture.create_view(&Default::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("studio_frame_encoder"),
            });

        // Pass 1: Render 3D world/rig/gizmos to offscreen GPU texture
        self.viewport.render(
            &self.device,
            &self.queue,
            &mut encoder,
            &self.state.sequence,
            &self.state.custom_models,
            &self.state.editor_camera,
            self.state.use_director_camera,
            self.state.selected_actor_bone(),
            &self.state.overlays,
            self.state.time_of_day,
        );

        // Pass 2: Build egui Studio UI referencing that exact GPU texture (zero copy)
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            self.state.draw_ui(ui, self.viewport.texture_id());
        });
        for cmd in self.state.take_commands() {
            match cmd {
                studio_editor::ui::StudioCommand::SaveProject(p) => {
                    self.state.sync_extensions_to_sequence();
                    match self.state.sequence.save_json(&p) {
                        Ok(()) => self.state.status_message = format!("Saved to {}", p.display()),
                        Err(e) => self.state.status_message = format!("Save error: {e}"),
                    }
                }
                studio_editor::ui::StudioCommand::LoadProject(p) => {
                    match studio_timeline::Sequence::load_json(&p) {
                        Ok(seq) => {
                            self.state.sequence = seq;
                            self.state.sync_extensions_from_sequence();
                            self.state.status_message = format!("Loaded {}", p.display());
                        }
                        Err(e) => self.state.status_message = format!("Load error: {e}"),
                    }
                }
                _ => {}
            }
        }
        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.surface_config.width, self.surface_config.height],
            pixels_per_point: self.window.scale_factor() as f32,
        };
        let tris = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                self.egui_renderer
                    .update_texture(&self.device, &self.queue, *id, delta);
            }
        }
        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &tris,
            &screen_desc,
        );

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_egui_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &swapchain_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.08,
                            g: 0.09,
                            b: 0.11,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass = pass.forget_lifetime();
            self.egui_renderer.render(&mut pass, &tris, &screen_desc);
        }

        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        self.queue.submit(Some(encoder.finish()));
        self.queue.present(output);
        true
    }
}

#[derive(Default)]
struct Runner {
    app: Option<GpuApp>,
    error: Option<String>,
    smoke: bool,
    frames: usize,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_none() {
            match GpuApp::new(event_loop) {
                Ok(app) => self.app = Some(app),
                Err(e) => {
                    self.error = Some(e.to_string());
                    event_loop.exit();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(app) = &mut self.app else { return };
        let resp = app.egui_state.on_window_event(&app.window, &event);
        if resp.repaint {
            app.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => app.resize(size.width, size.height),
            WindowEvent::RedrawRequested => {
                if app.render_frame() {
                    self.frames += 1;
                    if self.smoke && self.frames >= 12 {
                        let [vw, vh] = app.viewport.size();
                        println!(
                            "studio-editor smoke passed: {} frames rendered, offscreen viewport {}x{}",
                            self.frames, vw, vh
                        );
                        event_loop.exit();
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(app) = &self.app {
            app.window.request_redraw();
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut runner = Runner {
        smoke: std::env::args().any(|a| a == "--smoke"),
        ..Default::default()
    };
    EventLoop::new()?.run_app(&mut runner)?;
    if let Some(err) = runner.error {
        return Err(err.into());
    }
    if runner.smoke && runner.frames < 12 {
        return Err("studio-editor smoke exited before rendering 12 frames".into());
    }
    Ok(())
}
