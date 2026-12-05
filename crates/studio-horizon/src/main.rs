//! MC Rust Studio — Real Minecraft 26.3 Horizon (MIT) Engine Integration.
//!
//! Full Studio host combining:
//! - Horizon MIT `horizon-client-render::gfx::Renderer` (Minecraft 26.3 vanilla assets, mesher,
//!   Overworld Environment sky, `.mca` world loading, and async Iris/OptiFine shader packs)
//! - Zero-copy GPU offscreen texture embedded inside `egui_dock` (`studio-editor`)
//! - Multi-actor hierarchical rigs + Blockbench `.bbmodel` custom models (`studio-rigging`)
//! - Continuous-time Sequencer + Graph Editor + Narrative Triggers/Dialogues (`studio-timeline`)
//! - Deterministic offline PNG sequence & FFmpeg MP4 video export!

mod block_catalog_bridge;
mod procgen_bridge;
mod shader_bridge;
mod world_loader;

use glam::{DVec3, IVec3, Mat4, Vec3};
use horizon_assets::resource_source::{ResourceRoot, ResourceSource};
use horizon_client_render::{
    assets::{Assets, RenderAssets},
    biome::Biomes,
    blocks::BlockFacts,
    chunk::Chunk,
    collisions,
    environment::{Environment, Sample as EnvSample},
    fast_hash::FxHashMap,
    gfx::{Frame, PreparedTextures, Renderer, ScreenshotRequest, panorama::Faces},
    graphics::{Graphics, GraphicsApi},
    hud::HudBatch,
    mesher::{MeshTables, Vertex},
    models,
};
use horizon_world::block_collision::BlockCollisionRegistry;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::Instant;
use studio_editor::audio_waveform::{AudioWaveform, generate_demo_wav};
use studio_editor::ui::{PlacedModel, StudioCommand, StudioState, Workspace, apply_theme};
use studio_editor::voxel_edit::{VoxelEditTool, VoxelHit, VoxelTransaction, raycast_voxels};
use studio_gameplay::Fluid;
use studio_rigging::{CustomModel, skin::SkinAtlas};
use studio_timeline::{
    AudioTrackClip, BoneId, CameraPose, EvaluatedBone, EvaluatedMeshPart, Interpolation, Sequence,
};
use studio_world::{
    SceneDescriptor, SceneKind, WorldGenParams, WorldPreset, generate_chunk, seed_from_text,
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

struct CliOptions {
    resources: PathBuf,
    world: Option<PathBuf>,
    generate_world: Option<WorldGenParams>,
    shader_pack: Option<PathBuf>,
    bbmodel: Option<PathBuf>,
    smoke: bool,
    play_mode: bool,
    demo_dialogue: bool,
    open_inventory: bool,
    voxel_smoke: bool,
    advanced_smoke: bool,
    screenshot: Option<PathBuf>,
    ui_screenshot: Option<PathBuf>,
    workspace: Option<Workspace>,
    export_dir: Option<PathBuf>,
    export_frames: Option<u32>,
    export_mp4: bool,
}

fn parse_generate_world_arg(spec: &str) -> Option<WorldGenParams> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (preset_str, seed_str) = match trimmed.split_once(':') {
        Some((p, s)) => (p.trim(), Some(s.trim())),
        None => (trimmed, None),
    };
    let preset = match preset_str.to_ascii_lowercase().as_str() {
        "plains_meadow" | "plains" | "meadow" => WorldPreset::PlainsMeadow,
        "rolling_hills_river" | "rolling_hills" | "hills" | "river" => {
            WorldPreset::RollingHillsRiver
        }
        "floating_sky_islands" | "sky_islands" | "floating_islands" | "islands" => {
            WorldPreset::FloatingSkyIslands
        }
        "desert_ruins" | "desert" | "ruins" => WorldPreset::DesertRuins,
        "forest_clearing" | "forest" | "clearing" => WorldPreset::ForestClearing,
        "flat_creative" | "flat" | "flat_canvas" => WorldPreset::FlatCreative,
        _ => return None,
    };
    let seed = seed_str.map(seed_from_text).unwrap_or(42);
    Some(WorldGenParams {
        seed,
        preset,
        radius_chunks: 3,
        sea_level: 62,
    })
}

impl CliOptions {
    fn parse() -> Self {
        let mut opts = Self {
            resources: PathBuf::from(".local/prepared-26.3"),
            world: None,
            generate_world: None,
            shader_pack: None,
            bbmodel: None,
            smoke: false,
            play_mode: false,
            demo_dialogue: false,
            open_inventory: false,
            voxel_smoke: false,
            advanced_smoke: false,
            screenshot: None,
            ui_screenshot: None,
            workspace: None,
            export_dir: None,
            export_frames: None,
            export_mp4: true,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--smoke" => opts.smoke = true,
                "--play" => opts.play_mode = true,
                "--demo-dialogue" => opts.demo_dialogue = true,
                "--open-inventory" => opts.open_inventory = true,
                "--voxel-smoke" => opts.voxel_smoke = true,
                "--advanced-smoke" => opts.advanced_smoke = true,
                "--no-mp4" => opts.export_mp4 = false,
                "--resources" => {
                    if let Some(p) = args.next() {
                        opts.resources = PathBuf::from(p);
                    }
                }
                "--world" => {
                    if let Some(p) = args.next() {
                        opts.world = Some(PathBuf::from(p));
                    }
                }
                "--generate-world" => {
                    if let Some(spec) = args.next() {
                        opts.generate_world = parse_generate_world_arg(&spec);
                    }
                }
                "--shader-pack" => {
                    if let Some(p) = args.next() {
                        opts.shader_pack = Some(PathBuf::from(p));
                    }
                }
                "--bbmodel" => {
                    if let Some(p) = args.next() {
                        opts.bbmodel = Some(PathBuf::from(p));
                    }
                }
                "--screenshot" => {
                    if let Some(p) = args.next() {
                        opts.screenshot = Some(PathBuf::from(p));
                    }
                }
                "--ui-screenshot" => {
                    if let Some(p) = args.next() {
                        opts.ui_screenshot = Some(PathBuf::from(p));
                    }
                }
                "--workspace" => {
                    if let Some(w) = args.next() {
                        opts.workspace = Workspace::from_cli(&w);
                    }
                }
                "--export-dir" => {
                    if let Some(p) = args.next() {
                        opts.export_dir = Some(PathBuf::from(p));
                    }
                }
                "--export-frames" => {
                    if let Some(v) = args.next()
                        && let Ok(n) = v.parse::<u32>()
                    {
                        opts.export_frames = Some(n.max(1));
                    }
                }
                _ => {}
            }
        }
        opts
    }
}

/// Async procedural world generation worker state.
struct WorldGenJob {
    params: WorldGenParams,
    started: Instant,
    done_chunks: Arc<AtomicUsize>,
    total_chunks: usize,
    rx: mpsc::Receiver<FxHashMap<(i32, i32), Chunk>>,
}

/// Deterministic offline frame-by-frame export job (PNG sequence + optional FFmpeg MP4).
struct ExportJob {
    output_dir: PathBuf,
    fps: u32,
    total_frames: u32,
    next_frame: u32,
    waiting_readback: bool,
    encode_mp4: bool,
    was_playing: bool,
    was_director: bool,
}

struct HorizonStudioApp {
    window: Arc<Window>,
    renderer: Renderer,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    viewport_tex_id: egui::TextureId,
    viewport_size: [u32; 2],

    // Retained Minecraft 26.3 resource context for live world / shader pack reloading & physics
    assets: Assets,
    render_assets: RenderAssets,
    source: ResourceRoot,
    tables: MeshTables,
    facts: BlockFacts,
    collisions: Option<BlockCollisionRegistry<'static>>,
    biomes: Biomes,
    environment: Environment,
    skin_atlas: SkinAtlas,
    _icon_atlas_handle: egui::TextureHandle,
    world_chunks: FxHashMap<(i32, i32), Chunk>,
    loaded_world_save: Option<PathBuf>,
    shader_pack_active: bool,
    world_gen_job: Option<WorldGenJob>,

    state: StudioState,
    world_revision: u64,
    pending_ui_screenshot: Option<PathBuf>,
    export_job: Option<ExportJob>,
    last_frame: Instant,
    elapsed_seconds: f32,
    tick_counter: u64,
}

impl HorizonStudioApp {
    fn new(
        event_loop: &ActiveEventLoop,
        opts: &CliOptions,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let resources_root = &opts.resources;
        if !resources_root.exists() {
            return Err(format!(
                "Prepared Minecraft 26.3 resources not found at {}. Run horizon-prepare first.",
                resources_root.display()
            )
            .into());
        }

        let started = Instant::now();
        println!(
            "[studio-horizon] Loading Minecraft 26.3 resources from {}...",
            resources_root.display()
        );

        let assets = Assets::load(resources_root)?;
        let source = ResourceRoot::directory(resources_root.to_path_buf());
        let env_source = ResourceSource::directory(resources_root.to_path_buf());
        let render_assets = assets.reload(&source)?;
        let environment = Environment::load(&env_source)?;
        let biomes = Biomes::load(&source)?;
        let facts = BlockFacts::load(resources_root, assets.registry)?;
        let collisions = match collisions::load(resources_root, assets.registry) {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("[studio-horizon] Note: collision table unavailable ({e}); using BlockFacts fallback");
                None
            }
        };
        let visibility = models::load_visibility(resources_root, assets.registry)?;
        let tables = MeshTables::new(&assets, &render_assets, &facts, visibility, None)?;

        // Build full Minecraft 26.3 BlockCatalog & bake isometric icon atlas BEFORE render_assets.pixels.pack()
        let cat_started = Instant::now();
        let block_catalog = block_catalog_bridge::build_block_catalog(assets.registry);
        let icon_atlas = block_catalog_bridge::bake_block_icons(
            &block_catalog,
            &assets,
            &render_assets,
            &tables,
            48,
        );
        println!(
            "[studio-horizon] BlockCatalog ({} blocks) + {} icons ({}x{}) baked in {:.2}s",
            block_catalog.len(),
            icon_atlas.uv.len(),
            icon_atlas.width,
            icon_atlas.height,
            cat_started.elapsed().as_secs_f32()
        );

        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("MC Rust Studio — Horizon (MIT) Real Minecraft 26.3 Engine")
                    .with_inner_size(winit::dpi::LogicalSize::new(1440.0, 860.0)),
            )?,
        );

        // Build 256x256 entity skin atlas packed with all vanilla Minecraft 26.3 skins (Steve, Alex, Kai, Ari, etc.)
        let mut skin_atlas = SkinAtlas::new();
        let skins_loaded = skin_atlas.load_vanilla_skins(resources_root);
        println!("[studio-horizon] Loaded {skins_loaded} vanilla Minecraft 26.3 skins into entity atlas");

        let zero = [0u8; 4];
        let pixels = render_assets.pixels.get();
        let prepared = PreparedTextures::new(
            &pixels,
            render_assets.sprite_size,
            render_assets.texture_layers,
            &render_assets.sprite_mips,
            (&zero[..], 1),
        )
        .with_pbr(
            &render_assets.pbr_normals,
            &render_assets.pbr_specular,
            render_assets.pbr_size,
            render_assets.texture_layers,
        );

        let mut renderer = pollster::block_on(Renderer::new(
            window.clone(),
            true,
            &pixels,
            render_assets.sprite_size,
            render_assets.sprite_minimum_size,
            render_assets.texture_layers,
            &render_assets.sprite_mips,
            &render_assets.animations,
            (&skin_atlas.pixels, skin_atlas.width, skin_atlas.height),
            (&zero[..], 1, 1),
            (&zero[..], 1, 1),
            (&zero[..], 1),
            Arc::new(Faces::colour([0, 0, 0, 255])),
            Some(prepared),
            None,
            GraphicsApi::Auto,
            true,
            (false, false),
            &Graphics::default(),
            Default::default(),
            Default::default(),
        ))?;
        drop(pixels);
        render_assets.pixels.pack();

        let initial_vp = [960, 540];
        renderer.resize(initial_vp[0], initial_vp[1]);
        renderer.animated_textures = true;
        renderer.set_mipmap_levels(4);

        let mut state = StudioState::default();
        let skin_names = skin_atlas.skin_names();
        if !skin_names.is_empty() {
            state.available_skins = skin_names;
        }
        state.editor_camera.target = Vec3::new(0.5, 1.4, -0.5);
        state.editor_camera.distance = 10.5;
        state.editor_camera.yaw = 0.65;
        state.editor_camera.pitch = 0.34;
        state.time_of_day = 0.18;

        // Load either a requested procedural world, a .mca save, OR the default Minecraft 26.3 studio courtyard
        let (sections_uploaded, world_chunks) = if let Some(params) = &opts.generate_world {
            let gen_started = Instant::now();
            let biome_id = biome_for_preset(&biomes, params.preset);
            let chunks = procgen_bridge::generate_world_map(params, assets.registry, biome_id);
            let n = world_loader::remesh_all_chunks(
                &mut renderer,
                &chunks,
                &assets,
                &render_assets,
                &tables,
                &biomes,
                false,
            );
            let spawn = world_loader::find_spawn_surface_near_origin(
                &chunks,
                assets.registry,
                &facts,
                collisions.as_ref(),
            );
            state.world_spawn = spawn;
            state.editor_camera.target = spawn + Vec3::new(0.0, 2.0, 0.0);
            state.editor_camera.distance = 22.0;
            state.editor_camera.yaw = 0.68;
            state.editor_camera.pitch = 0.38;
            let scene_name = format!("{} #{}", params.preset.label(), params.seed % 10_000);
            let idx = state.scene_manager.add_scene(SceneDescriptor::new(
                scene_name,
                SceneKind::Procedural(params.clone()),
            ));
            state.scene_manager.select(idx);
            state.sync_extensions_to_sequence();
            state.status_message = format!(
                "Generated {} (seed {}, {n} sections in {:.2}s)",
                params.preset.label(),
                params.seed,
                gen_started.elapsed().as_secs_f32()
            );
            println!("[studio-horizon] {}", state.status_message);
            (n, chunks)
        } else if let Some(save_dir) = &opts.world {
            state.world_save_input = save_dir.display().to_string();
            let (n, focus, chunks) = world_loader::load_and_upload_mca_world(
                save_dir,
                3,
                &mut renderer,
                &assets,
                &render_assets,
                &tables,
                &biomes,
                false,
            )?;
            state.world_spawn = focus;
            state.editor_camera.target = focus;
            state.status_message = format!("Mundo cargado: {} ({n} secciones)", save_dir.display());
            (n, chunks)
        } else {
            world_loader::build_and_upload_studio_set(
                &mut renderer,
                &assets,
                &render_assets,
                &tables,
                &biomes,
                false,
            )
        };

        // Optional CLI Blockbench .bbmodel
        if let Some(bb_path) = &opts.bbmodel {
            let model = CustomModel::load_bbmodel(bb_path)?;
            state.bbmodel_path_input = bb_path.display().to_string();
            state.custom_models.push(PlacedModel {
                model,
                position: Vec3::new(-1.8, 0.0, -1.8),
                rotation_deg: Vec3::ZERO,
                texture_slot: None,
            });
        }

        if let Some(ws) = opts.workspace {
            state.set_workspace(ws);
            state.forced_workspace = Some(ws);
        }
        if opts.play_mode
            || (opts.smoke && opts.workspace == Some(Workspace::Playtest))
            || opts.demo_dialogue
            || opts.open_inventory
        {
            state.enter_play_mode();
        }
        if opts.demo_dialogue {
            state.trigger_demo_dialogue();
        }
        if opts.open_inventory {
            state.inventory_open = true;
        }

        // Optional CLI Iris/OptiFine Shader Pack
        if let Some(sp_path) = &opts.shader_pack {
            state.shader_pack_input = sp_path.display().to_string();
            match shader_bridge::start_shader_pack(
                &mut renderer,
                sp_path,
                &assets,
                &render_assets,
                &biomes,
                &source,
            ) {
                Ok(label) => {
                    state.active_shader_label = format!("Compilando {label}...");
                    state.status_message = format!("Compilando shader pack {label}...");
                }
                Err(e) => {
                    state.status_message = e;
                }
            }
        }

        let (surface, surface_config) = renderer.create_studio_surface(window.clone())?;
        let egui_ctx = egui::Context::default();
        apply_theme(&egui_ctx);

        // Upload baked Minecraft 26.3 block icon atlas to egui (NEAREST keeps pixel-art crisp!)
        let icon_atlas_handle = egui_ctx.load_texture(
            "studio_block_icon_atlas",
            icon_atlas.to_color_image(),
            egui::TextureOptions::NEAREST,
        );
        state.block_catalog = block_catalog;
        state.block_icons = icon_atlas.icon_map(icon_atlas_handle.id());
        if let Some(first_spec) = state.hotbar[state.selected_hotbar].clone() {
            state
                .catalog_state
                .sync_from_state(&state.block_catalog, first_spec);
        }
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let mut egui_renderer = egui_wgpu::Renderer::new(
            &renderer.device,
            surface_config.format,
            egui_wgpu::RendererOptions::default(),
        );

        let offscreen_view = renderer
            .offscreen_frame()
            .ok_or("Horizon renderer did not create an offscreen frame")?
            .create_view(&Default::default());
        let viewport_tex_id = egui_renderer.register_native_texture(
            &renderer.device,
            &offscreen_view,
            wgpu::FilterMode::Linear,
        );

        println!(
            "[studio-horizon] Ready in {:.2}s | GPU: {} | {} Minecraft 26.3 sections meshed & uploaded",
            started.elapsed().as_secs_f32(),
            renderer.info.name,
            sections_uploaded
        );

        let mut app = Self {
            window,
            renderer,
            surface,
            surface_config,
            egui_ctx,
            egui_state,
            egui_renderer,
            viewport_tex_id,
            viewport_size: initial_vp,
            assets,
            render_assets,
            source,
            tables,
            facts,
            collisions,
            biomes,
            environment,
            skin_atlas,
            _icon_atlas_handle: icon_atlas_handle,
            world_chunks,
            loaded_world_save: opts.world.clone(),
            shader_pack_active: false,
            world_gen_job: None,
            state,
            world_revision: 0,
            pending_ui_screenshot: None,
            export_job: None,
            last_frame: Instant::now(),
            elapsed_seconds: 0.0,
            tick_counter: 0,
        };

        // Upload any CLI .bbmodel embedded textures to the GPU entity atlas
        for idx in 0..app.state.custom_models.len() {
            app.upload_bbmodel_texture(idx);
        }

        if opts.voxel_smoke {
            app.run_voxel_smoke_demo();
        }
        if opts.advanced_smoke {
            app.run_advanced_smoke_demo();
        }

        if let Some(dir) = &opts.export_dir {
            let frames = opts
                .export_frames
                .unwrap_or_else(|| app.state.sequence.total_frames());
            app.begin_export(dir.clone(), app.state.export_fps, frames, opts.export_mp4);
        }

        Ok(app)
    }

    /// Demonstrates & verifies live voxel placement, instant incremental re-meshing, and Undo/Redo.
    fn run_voxel_smoke_demo(&mut self) {
        let gold = world_loader::resolve_block_state(self.assets.registry, "minecraft:gold_block")
            .unwrap_or(1);
        let diamond =
            world_loader::resolve_block_state(self.assets.registry, "minecraft:diamond_block")
                .unwrap_or(1);
        let lantern = world_loader::resolve_block_state(self.assets.registry, "minecraft:lantern")
            .unwrap_or(1);
        let sea_lantern =
            world_loader::resolve_block_state(self.assets.registry, "minecraft:sea_lantern")
                .unwrap_or(1);

        // Build a scenic glowing monument right beside the stone path in real time
        let monument = vec![
            (IVec3::new(-1, 0, 2), gold),
            (IVec3::new(0, 0, 2), diamond),
            (IVec3::new(1, 0, 2), gold),
            (IVec3::new(0, 1, 2), sea_lantern),
            (IVec3::new(0, 2, 2), lantern),
        ];
        let (deltas, sections) = world_loader::apply_voxel_changes_and_remesh(
            &monument,
            &mut self.world_chunks,
            &mut self.renderer,
            &self.assets,
            &self.render_assets,
            &self.tables,
            &self.biomes,
            self.shader_pack_active,
        );
        assert_eq!(deltas.len(), 5, "all 5 monument blocks should mutate cleanly");
        self.state.voxel.history.push(VoxelTransaction {
            label: "Voxel Smoke Monument".into(),
            deltas,
        });
        self.world_revision += 1;

        // Verify live Undo + Redo roundtrip restores and re-applies cleanly
        let undo_tx = self.state.voxel.history.pop_undo().expect("undo tx");
        let undo_changes: Vec<(IVec3, u32)> =
            undo_tx.deltas.iter().map(|d| (d.pos, d.old_state)).collect();
        world_loader::apply_voxel_changes_and_remesh(
            &undo_changes,
            &mut self.world_chunks,
            &mut self.renderer,
            &self.assets,
            &self.render_assets,
            &self.tables,
            &self.biomes,
            self.shader_pack_active,
        );
        assert_eq!(
            world_loader::get_block_state(&self.world_chunks, IVec3::new(0, 1, 2)),
            0,
            "undo should restore air at (0, 1, 2)"
        );

        let redo_tx = self.state.voxel.history.pop_redo().expect("redo tx");
        let redo_changes: Vec<(IVec3, u32)> =
            redo_tx.deltas.iter().map(|d| (d.pos, d.new_state)).collect();
        let (_, redo_sections) = world_loader::apply_voxel_changes_and_remesh(
            &redo_changes,
            &mut self.world_chunks,
            &mut self.renderer,
            &self.assets,
            &self.render_assets,
            &self.tables,
            &self.biomes,
            self.shader_pack_active,
        );
        assert_eq!(
            world_loader::get_block_state(&self.world_chunks, IVec3::new(0, 1, 2)),
            sea_lantern,
            "redo should restore sea_lantern at (0, 1, 2)"
        );
        self.world_revision += 1;

        // Enable Block Editor hover preview on the monument so the screenshot shows the live wireframe too
        self.state.voxel.enabled = true;
        self.state.voxel.tool = VoxelEditTool::Place;
        self.state.voxel.active_block_id = "minecraft:gold_block".to_string();
        self.state.voxel.hovered = Some(VoxelHit {
            block: IVec3::new(1, 0, 2),
            normal: IVec3::Y,
            adjacent: IVec3::new(1, 1, 2),
        });
        println!(
            "[studio-horizon] Voxel Block Editor smoke OK: 5 blocks placed + Undo/Redo verified ({sections}/{redo_sections} sections remeshed)"
        );
    }

    /// End-to-end verification of Phase 3D (Onion Skinning 3D, Bezier handles, WAV waveform) +
    /// World Edit Persistence (Save `.mcstudio.json` -> Reset World -> Reload & Restore blocks).
    fn run_advanced_smoke_demo(&mut self) {
        // 1. Place live voxel monument & record into sequence.world_edits
        let edits = [
            (IVec3::new(-1, 0, 2), "minecraft:gold_block"),
            (IVec3::new(0, 0, 2), "minecraft:diamond_block"),
            (IVec3::new(1, 0, 2), "minecraft:gold_block"),
            (IVec3::new(0, 1, 2), "minecraft:sea_lantern"),
        ];
        let mut raw_changes = Vec::new();
        for (pos, name) in edits {
            if let Some(id) = world_loader::resolve_block_state(self.assets.registry, name) {
                raw_changes.push((pos, id));
                self.state
                    .sequence
                    .upsert_world_edit(pos.x, pos.y, pos.z, name.to_string());
            }
        }
        world_loader::apply_voxel_changes_and_remesh(
            &raw_changes,
            &mut self.world_chunks,
            &mut self.renderer,
            &self.assets,
            &self.render_assets,
            &self.tables,
            &self.biomes,
            self.shader_pack_active,
        );

        // 2. Convert hero's RightArm track to Bezier with expressive tangent handles
        if let Some(hero) = self.state.sequence.actors.first_mut()
            && let Some(tr) = hero.bone_rotations_deg.get_mut(&BoneId::RightArm)
        {
            for k in &mut tr.x.keys {
                k.interpolation = Interpolation::Bezier;
                k.out_tangent = [0.35, 18.0];
            }
        }

        // 3. Generate & attach demo WAV soundtrack
        let wav_path = PathBuf::from(".local/demo_beat.wav");
        if generate_demo_wav(&wav_path, self.state.sequence.duration as f32).is_ok()
            && let Ok(wf) = AudioWaveform::load_wav(&wav_path, 256)
        {
            let key = wav_path.display().to_string();
            self.state.cached_waveforms.insert(key.clone(), wf);
            self.state.sequence.audio_clips = vec![AudioTrackClip {
                name: "demo_beat.wav".to_string(),
                path: key,
                start_time: 0.0,
                volume: 1.0,
            }];
        }

        // 4. Save project (.mcstudio.json), reset courtyard (verify cleared), then Reload & verify blocks restored!
        let proj_path = PathBuf::from(".local/smoke_project.mcstudio.json");
        self.state
            .sequence
            .save_json(&proj_path)
            .expect("save smoke project");

        let (_, clean_chunks) = world_loader::build_and_upload_studio_set(
            &mut self.renderer,
            &self.assets,
            &self.render_assets,
            &self.tables,
            &self.biomes,
            self.shader_pack_active,
        );
        self.world_chunks = clean_chunks;
        assert_eq!(
            world_loader::get_block_state(&self.world_chunks, IVec3::new(0, 1, 2)),
            0,
            "fresh stage should not have sea_lantern before reload"
        );

        let restored = self
            .load_project_with_world_edits(&proj_path)
            .expect("reload smoke project with world edits");
        assert_eq!(restored, 4, "all 4 persisted voxel edits must restore on load");
        let sea_id =
            world_loader::resolve_block_state(self.assets.registry, "minecraft:sea_lantern")
                .unwrap_or(1);
        assert_eq!(
            world_loader::get_block_state(&self.world_chunks, IVec3::new(0, 1, 2)),
            sea_id,
            "reloaded world must contain sea_lantern at (0, 1, 2)"
        );

        // 5. Pause mid-walk at t = 1.6s and turn on 3D Onion Skinning (cyan past + orange future ghosts!)
        self.state.sequence.playing = false;
        self.state.sequence.current_time = 1.6;
        self.state.overlays.onion_skin_enabled = true;
        self.state.overlays.onion_skin_prev = 2;
        self.state.overlays.onion_skin_next = 2;
        self.state.overlays.onion_skin_step_frames = 8;

        println!(
            "[studio-horizon] Advanced Phase 3D + World Persistence smoke OK: saved/reset/reloaded {restored} blocks, Bezier curves + WAV waveform + 3D Onion Skinning active!"
        );
    }

    fn upload_bbmodel_texture(&mut self, idx: usize) {
        let Some(placed) = self.state.custom_models.get_mut(idx) else {
            return;
        };
        let Some(tex) = &placed.model.embedded_texture else {
            return;
        };
        let slot_name = format!("bbmodel_{idx}_{}", tex.name);
        if let Ok((_slot, sx, sy)) =
            self.skin_atlas
                .insert_rgba(&slot_name, tex.width, tex.height, &tex.rgba)
        {
            let mut patch = vec![0u8; (64 * 64 * 4) as usize];
            for y in 0..64u32 {
                let src_off = (((sy + y) * self.skin_atlas.width + sx) * 4) as usize;
                let dst_off = (y * 64 * 4) as usize;
                patch[dst_off..dst_off + 64 * 4]
                    .copy_from_slice(&self.skin_atlas.pixels[src_off..src_off + 64 * 4]);
            }
            self.renderer.upload_entity_atlas_rect(sx, sy, 64, 64, &patch);
            placed.texture_slot = Some(slot_name);
        }
    }

    fn record_deltas_to_sequence(&mut self, deltas: &[studio_editor::voxel_edit::VoxelDelta], use_new: bool) {
        for d in deltas {
            let state_id = if use_new { d.new_state } else { d.old_state };
            let full_state = world_loader::format_block_state_id(self.assets.registry, state_id);
            self.state
                .sequence
                .upsert_world_edit(d.pos.x, d.pos.y, d.pos.z, full_state);
        }
    }

    fn start_generate_world(&mut self, params: WorldGenParams) {
        let r = i32::from(params.radius_chunks.min(16));
        let side = (r * 2 + 1) as usize;
        let total_chunks = side * side;
        let done_chunks = Arc::new(AtomicUsize::new(0));
        let done_bg = Arc::clone(&done_chunks);
        let registry: &'static horizon_world::registry::BlockRegistry = self.assets.registry;
        let biome_id = biome_for_preset(&self.biomes, params.preset);
        let bg_params = params.clone();
        let (tx, rx) = mpsc::channel();

        std::thread::Builder::new()
            .name("studio-world-gen".to_string())
            .spawn(move || {
                let mut map = FxHashMap::default();
                for cx in -r..=r {
                    for cz in -r..=r {
                        let generated = generate_chunk(&bg_params, cx, cz);
                        let chunk = procgen_bridge::generated_to_horizon_chunk_with_biome(
                            &generated, registry, biome_id,
                        );
                        map.insert((cx, cz), chunk);
                        done_bg.fetch_add(1, Ordering::Relaxed);
                    }
                }
                let _ = tx.send(map);
            })
            .expect("spawn world generator thread");

        let label = params.preset.label();
        self.state.world_gen_progress = Some(format!("Generating {label}: 0/{total_chunks} chunks"));
        self.state.status_message = format!("Generating {label} (seed {})...", params.seed);
        self.world_gen_job = Some(WorldGenJob {
            params,
            started: Instant::now(),
            done_chunks,
            total_chunks,
            rx,
        });
    }

    fn poll_world_gen(&mut self) {
        let Some(job) = self.world_gen_job.as_ref() else {
            return;
        };
        let done = job.done_chunks.load(Ordering::Relaxed);
        let total = job.total_chunks.max(1);
        self.state.world_gen_progress = Some(format!(
            "Generating {}: {done}/{total} chunks",
            job.params.preset.label()
        ));

        match job.rx.try_recv() {
            Ok(chunks) => {
                let finished = self.world_gen_job.take().unwrap();
                self.state.world_gen_progress = None;
                self.loaded_world_save = None;
                self.world_chunks = chunks;
                let sections = world_loader::remesh_all_chunks(
                    &mut self.renderer,
                    &self.world_chunks,
                    &self.assets,
                    &self.render_assets,
                    &self.tables,
                    &self.biomes,
                    self.shader_pack_active,
                );
                let spawn = world_loader::find_spawn_surface_near_origin(
                    &self.world_chunks,
                    self.assets.registry,
                    &self.facts,
                    self.collisions.as_ref(),
                );
                self.state.world_spawn = spawn;
                self.state.editor_camera.target = spawn + Vec3::new(0.0, 2.0, 0.0);
                self.state.editor_camera.distance = 22.0;
                self.state.editor_camera.yaw = 0.68;
                self.state.editor_camera.pitch = 0.38;
                if let Some(session) = &mut self.state.play_session {
                    session.controller.position = spawn;
                    session.controller.velocity = Vec3::ZERO;
                    session.controller.fall_distance = 0.0;
                }
                self.state.voxel.history.clear();
                self.state.voxel.box_anchor = None;
                self.world_revision += 1;
                let secs = finished.started.elapsed().as_secs_f32();
                self.state.status_message = format!(
                    "Generated {} (seed {}, {sections} sections in {secs:.2}s)",
                    finished.params.preset.label(),
                    finished.params.seed
                );
                println!("[studio-horizon] {}", self.state.status_message);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.world_gen_job = None;
                self.state.world_gen_progress = None;
                self.state.status_message = "World generation failed unexpectedly".to_string();
            }
        }
    }

    fn load_project_with_world_edits(&mut self, path: &Path) -> Result<usize, String> {
        let seq = Sequence::load_json(path)?;
        self.state.sequence = seq;
        self.state.sync_extensions_from_sequence();
        self.state.voxel.history.clear();
        self.state.voxel.box_anchor = None;

        // Rebuild base world matching the active scene (or active .mca save / courtyard) before replaying edits
        let active_kind = self
            .state
            .scene_manager
            .active_scene()
            .map(|s| s.kind.clone())
            .unwrap_or(SceneKind::CourtyardStudio);
        match active_kind {
            SceneKind::Procedural(params) => {
                let biome_id = biome_for_preset(&self.biomes, params.preset);
                self.world_chunks =
                    procgen_bridge::generate_world_map(&params, self.assets.registry, biome_id);
                self.remesh_active_world();
                let spawn = world_loader::find_spawn_surface_near_origin(
                    &self.world_chunks,
                    self.assets.registry,
                    &self.facts,
                    self.collisions.as_ref(),
                );
                self.state.world_spawn = spawn;
                self.state.editor_camera.target = spawn + Vec3::new(0.0, 2.0, 0.0);
            }
            SceneKind::FlatCanvas => {
                let params = WorldGenParams {
                    seed: 0,
                    preset: WorldPreset::FlatCreative,
                    radius_chunks: 3,
                    sea_level: 62,
                };
                let biome_id = biome_for_preset(&self.biomes, params.preset);
                self.world_chunks =
                    procgen_bridge::generate_world_map(&params, self.assets.registry, biome_id);
                self.remesh_active_world();
                let spawn = world_loader::find_spawn_surface_near_origin(
                    &self.world_chunks,
                    self.assets.registry,
                    &self.facts,
                    self.collisions.as_ref(),
                );
                self.state.world_spawn = spawn;
                self.state.editor_camera.target = spawn + Vec3::new(0.0, 2.0, 0.0);
            }
            SceneKind::McaSave(save) => {
                if let Ok((_, focus, chunks)) = world_loader::load_and_upload_mca_world(
                    &save,
                    3,
                    &mut self.renderer,
                    &self.assets,
                    &self.render_assets,
                    &self.tables,
                    &self.biomes,
                    self.shader_pack_active,
                ) {
                    self.world_chunks = chunks;
                    self.loaded_world_save = Some(save);
                    self.state.world_spawn = focus;
                    self.state.editor_camera.target = focus;
                }
            }
            SceneKind::CourtyardStudio => {
                if let Some(save) = self.loaded_world_save.clone() {
                    if let Ok((_, _, chunks)) = world_loader::load_and_upload_mca_world(
                        &save,
                        3,
                        &mut self.renderer,
                        &self.assets,
                        &self.render_assets,
                        &self.tables,
                        &self.biomes,
                        self.shader_pack_active,
                    ) {
                        self.world_chunks = chunks;
                    }
                } else {
                    let (_, chunks) = world_loader::build_and_upload_studio_set(
                        &mut self.renderer,
                        &self.assets,
                        &self.render_assets,
                        &self.tables,
                        &self.biomes,
                        self.shader_pack_active,
                    );
                    self.world_chunks = chunks;
                }
            }
        }

        let mut changes = Vec::with_capacity(self.state.sequence.world_edits.len());
        for patch in &self.state.sequence.world_edits {
            if let Some(id) =
                procgen_bridge::resolve_state_string(self.assets.registry, &patch.block_id)
            {
                changes.push((IVec3::new(patch.x, patch.y, patch.z), id));
            }
        }
        let applied = if !changes.is_empty() {
            let (deltas, _) = world_loader::apply_voxel_changes_and_remesh(
                &changes,
                &mut self.world_chunks,
                &mut self.renderer,
                &self.assets,
                &self.render_assets,
                &self.tables,
                &self.biomes,
                self.shader_pack_active,
            );
            deltas.len()
        } else {
            0
        };
        self.world_revision += 1;
        Ok(applied)
    }

    fn begin_export(&mut self, output_dir: PathBuf, fps: u32, total_frames: u32, encode_mp4: bool) {
        if let Err(e) = std::fs::create_dir_all(&output_dir) {
            self.state.status_message = format!("Error creando carpeta de exportación: {e}");
            return;
        }
        let was_playing = self.state.sequence.playing;
        let was_director = self.state.use_director_camera;
        self.state.sequence.playing = false;
        self.state.use_director_camera = true;
        self.state.export_progress = Some((0, total_frames));
        self.state.status_message = format!(
            "Exportando {total_frames} frames deterministas a {} ({fps} FPS)...",
            output_dir.display()
        );
        self.export_job = Some(ExportJob {
            output_dir,
            fps: fps.max(1),
            total_frames: total_frames.max(1),
            next_frame: 0,
            waiting_readback: false,
            encode_mp4,
            was_playing,
            was_director,
        });
    }

    fn process_commands(&mut self) {
        for cmd in self.state.take_commands() {
            match cmd {
                StudioCommand::LoadWorldSave(path) => {
                    match world_loader::load_and_upload_mca_world(
                        &path,
                        3,
                        &mut self.renderer,
                        &self.assets,
                        &self.render_assets,
                        &self.tables,
                        &self.biomes,
                        self.shader_pack_active,
                    ) {
                        Ok((n, focus, chunks)) => {
                            self.world_chunks = chunks;
                            self.loaded_world_save = Some(path.clone());
                            self.state.voxel.history.clear();
                            self.state.voxel.box_anchor = None;
                            self.world_revision += 1;
                            self.state.world_spawn = focus;
                            self.state.editor_camera.target = focus;
                            self.state.status_message =
                                format!("Mundo cargado: {} ({n} secciones)", path.display());
                        }
                        Err(e) => {
                            self.state.status_message = format!("Error al cargar mundo: {e}");
                        }
                    }
                }
                StudioCommand::ResetStudioStage => {
                    self.loaded_world_save = None;
                    let (n, chunks) = world_loader::build_and_upload_studio_set(
                        &mut self.renderer,
                        &self.assets,
                        &self.render_assets,
                        &self.tables,
                        &self.biomes,
                        self.shader_pack_active,
                    );
                    self.world_chunks = chunks;
                    self.state.voxel.history.clear();
                    self.state.voxel.box_anchor = None;
                    self.world_revision += 1;
                    self.state.world_spawn = Vec3::new(-2.4, 0.0, 2.2);
                    self.state.editor_camera.target = Vec3::new(0.5, 1.4, -0.5);
                    self.state.editor_camera.distance = 10.5;
                    self.state.status_message =
                        format!("Escenario Studio restaurado ({n} secciones)");
                }
                StudioCommand::GenerateWorld(params) => {
                    self.start_generate_world(params);
                }
                StudioCommand::SwitchScene(idx) => {
                    if let Some(scene) = self.state.scene_manager.scenes.get(idx).cloned() {
                        match scene.kind {
                            SceneKind::CourtyardStudio => {
                                self.loaded_world_save = None;
                                let (n, chunks) = world_loader::build_and_upload_studio_set(
                                    &mut self.renderer,
                                    &self.assets,
                                    &self.render_assets,
                                    &self.tables,
                                    &self.biomes,
                                    self.shader_pack_active,
                                );
                                self.world_chunks = chunks;
                                self.state.voxel.history.clear();
                                self.state.voxel.box_anchor = None;
                                self.world_revision += 1;
                                self.state.world_spawn = Vec3::new(-2.4, 0.0, 2.2);
                                self.state.editor_camera.target = Vec3::new(0.5, 1.4, -0.5);
                                self.state.editor_camera.distance = 10.5;
                                self.state.status_message = format!(
                                    "Scene '{}' active ({n} sections)",
                                    scene.name
                                );
                            }
                            SceneKind::FlatCanvas => {
                                self.start_generate_world(WorldGenParams {
                                    seed: 0,
                                    preset: WorldPreset::FlatCreative,
                                    radius_chunks: 3,
                                    sea_level: 62,
                                });
                            }
                            SceneKind::Procedural(params) => {
                                self.start_generate_world(params);
                            }
                            SceneKind::McaSave(path) => {
                                match world_loader::load_and_upload_mca_world(
                                    &path,
                                    3,
                                    &mut self.renderer,
                                    &self.assets,
                                    &self.render_assets,
                                    &self.tables,
                                    &self.biomes,
                                    self.shader_pack_active,
                                ) {
                                    Ok((n, focus, chunks)) => {
                                        self.world_chunks = chunks;
                                        self.loaded_world_save = Some(path.clone());
                                        self.state.voxel.history.clear();
                                        self.state.voxel.box_anchor = None;
                                        self.world_revision += 1;
                                        self.state.world_spawn = focus;
                                        self.state.editor_camera.target = focus;
                                        self.state.status_message = format!(
                                            "Loaded scene '{}': {} ({n} sections)",
                                            scene.name,
                                            path.display()
                                        );
                                    }
                                    Err(e) => {
                                        self.state.status_message =
                                            format!("Error loading scene '{}': {e}", scene.name);
                                    }
                                }
                            }
                        }
                    }
                }
                StudioCommand::LoadShaderPack(Some(path)) => {
                    match shader_bridge::start_shader_pack(
                        &mut self.renderer,
                        &path,
                        &self.assets,
                        &self.render_assets,
                        &self.biomes,
                        &self.source,
                    ) {
                        Ok(label) => {
                            self.state.active_shader_label = format!("Compilando {label}...");
                            self.state.status_message =
                                format!("Compilando shader pack {label} en segundo plano...");
                        }
                        Err(e) => {
                            self.state.status_message = e;
                        }
                    }
                }
                StudioCommand::LoadShaderPack(None) => {
                    shader_bridge::disable_shader_pack(&mut self.renderer);
                    self.shader_pack_active = false;
                    self.remesh_active_world();
                    self.state.active_shader_label = "Vanilla (None)".to_string();
                    self.state.status_message = "Shader pack desactivado (Vanilla)".to_string();
                }
                StudioCommand::LoadCustomSkin { actor, path } => {
                    let skin_name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "custom_skin".to_string());
                    match self.skin_atlas.insert_png_file(&skin_name, &path) {
                        Ok((_slot, sx, sy)) => {
                            // Extract the 64x64 slot pixels and hot-upload into Horizon's GPU entity atlas
                            let mut patch = vec![0u8; (64 * 64 * 4) as usize];
                            for y in 0..64u32 {
                                let src_off = (((sy + y) * self.skin_atlas.width + sx) * 4) as usize;
                                let dst_off = (y * 64 * 4) as usize;
                                patch[dst_off..dst_off + 64 * 4]
                                    .copy_from_slice(&self.skin_atlas.pixels[src_off..src_off + 64 * 4]);
                            }
                            self.renderer.upload_entity_atlas_rect(sx, sy, 64, 64, &patch);
                            if !self.state.available_skins.contains(&skin_name) {
                                self.state.available_skins.push(skin_name.clone());
                            }
                            if let Some(rig) = self.state.sequence.actors.get_mut(actor) {
                                rig.skin_name = skin_name.clone();
                            }
                            self.state.status_message =
                                format!("Skin personalizada '{skin_name}' cargada en GPU");
                        }
                        Err(e) => {
                            self.state.status_message = format!("Error cargando skin: {e}");
                        }
                    }
                }
                StudioCommand::ExportSequence {
                    output_dir,
                    fps,
                    encode_mp4,
                } => {
                    let total = ((self.state.sequence.duration * fps as f64).round().max(1.0)) as u32;
                    self.begin_export(output_dir, fps, total, encode_mp4);
                }
                StudioCommand::VoxelApply {
                    cells,
                    block_id,
                    state,
                    label,
                } => {
                    let Some(state_id) =
                        procgen_bridge::resolve_state_string(self.assets.registry, &state)
                            .or_else(|| {
                                procgen_bridge::resolve_state_string(
                                    self.assets.registry,
                                    &block_id,
                                )
                            })
                    else {
                        self.state.status_message =
                            format!("Unknown Minecraft 26.3 block state: '{state}'");
                        continue;
                    };
                    let changes: Vec<(IVec3, u32)> =
                        cells.into_iter().map(|p| (p, state_id)).collect();
                    let (deltas, sections) = world_loader::apply_voxel_changes_and_remesh(
                        &changes,
                        &mut self.world_chunks,
                        &mut self.renderer,
                        &self.assets,
                        &self.render_assets,
                        &self.tables,
                        &self.biomes,
                        self.shader_pack_active,
                    );
                    if !deltas.is_empty() {
                        let count = deltas.len();
                        let play_events: Vec<(IVec3, u32, u32)> =
                            if self.state.is_playing_experience() && label.starts_with("Play ") {
                                deltas
                                    .iter()
                                    .map(|d| (d.pos, d.old_state, d.new_state))
                                    .collect()
                            } else {
                                Vec::new()
                            };
                        self.record_deltas_to_sequence(&deltas, true);
                        self.state.voxel.history.push(VoxelTransaction {
                            label: label.clone(),
                            deltas,
                        });
                        self.world_revision += 1;
                        let summary = format!(
                            "{label}: {count} blocks updated ({sections} sections remeshed)"
                        );
                        self.state.voxel.last_edit_summary = summary.clone();
                        self.state.status_message = summary;

                        for (pos, old_id, new_id) in play_events {
                            if new_id == 0 && old_id != 0 {
                                let old_s =
                                    world_loader::format_block_state_id(self.assets.registry, old_id);
                                self.state.on_play_block_broken(pos, old_s);
                            } else if new_id != 0 && new_id != old_id {
                                let new_s =
                                    world_loader::format_block_state_id(self.assets.registry, new_id);
                                self.state.on_play_block_placed(pos, new_s);
                            }
                        }
                    }
                }
                StudioCommand::VoxelEyedrop(pos) => {
                    if let Some(spec) = world_loader::block_state_spec_at(
                        &self.world_chunks,
                        self.assets.registry,
                        pos,
                    ) {
                        let full = spec.to_state_string();
                        self.state.set_active_block_spec(spec);
                        self.state.voxel.last_edit_summary = format!("Eyedrop: {full}");
                        self.state.status_message = format!("Sampled block: {full}");
                    }
                }
                StudioCommand::VoxelUndo => {
                    if let Some(tx) = self.state.voxel.history.pop_undo() {
                        let changes: Vec<(IVec3, u32)> =
                            tx.deltas.iter().map(|d| (d.pos, d.old_state)).collect();
                        let (_, sections) = world_loader::apply_voxel_changes_and_remesh(
                            &changes,
                            &mut self.world_chunks,
                            &mut self.renderer,
                            &self.assets,
                            &self.render_assets,
                            &self.tables,
                            &self.biomes,
                            self.shader_pack_active,
                        );
                        self.record_deltas_to_sequence(&tx.deltas, false);
                        self.world_revision += 1;
                        let msg = format!(
                            "↩ Undo '{}' ({} bloques, {sections} secciones)",
                            tx.label,
                            tx.deltas.len()
                        );
                        self.state.voxel.last_edit_summary = msg.clone();
                        self.state.status_message = msg;
                    }
                }
                StudioCommand::VoxelRedo => {
                    if let Some(tx) = self.state.voxel.history.pop_redo() {
                        let changes: Vec<(IVec3, u32)> =
                            tx.deltas.iter().map(|d| (d.pos, d.new_state)).collect();
                        let (_, sections) = world_loader::apply_voxel_changes_and_remesh(
                            &changes,
                            &mut self.world_chunks,
                            &mut self.renderer,
                            &self.assets,
                            &self.render_assets,
                            &self.tables,
                            &self.biomes,
                            self.shader_pack_active,
                        );
                        self.record_deltas_to_sequence(&tx.deltas, true);
                        self.world_revision += 1;
                        let msg = format!(
                            "↪ Redo '{}' ({} bloques, {sections} secciones)",
                            tx.label,
                            tx.deltas.len()
                        );
                        self.state.voxel.last_edit_summary = msg.clone();
                        self.state.status_message = msg;
                    }
                }
                StudioCommand::SaveProject(path) => {
                    self.state.sync_extensions_to_sequence();
                    match self.state.sequence.save_json(&path) {
                        Ok(()) => {
                            self.state.status_message = format!(
                                "💾 Proyecto guardado en {} ({} bloques editados persistidos)",
                                path.display(),
                                self.state.sequence.world_edits.len()
                            );
                        }
                        Err(e) => {
                            self.state.status_message = format!("Error al guardar: {e}");
                        }
                    }
                }
                StudioCommand::LoadProject(path) => {
                    match self.load_project_with_world_edits(&path) {
                        Ok(restored) => {
                            self.state.status_message = format!(
                                "📂 Proyecto cargado: {} ({restored} bloques restaurados)",
                                path.display()
                            );
                        }
                        Err(e) => {
                            self.state.status_message = format!("Error al cargar: {e}");
                        }
                    }
                }
                StudioCommand::UploadBbModelTexture(idx) => {
                    self.upload_bbmodel_texture(idx);
                }
            }
        }
    }

    fn remesh_active_world(&mut self) {
        world_loader::remesh_all_chunks(
            &mut self.renderer,
            &self.world_chunks,
            &self.assets,
            &self.render_assets,
            &self.tables,
            &self.biomes,
            self.shader_pack_active,
        );
    }

    fn poll_async_shader_pack(&mut self) {
        if let Some((_dim, label, started, report)) = self.renderer.poll_shader_pack() {
            match report {
                Ok(Some((programs, notes))) => {
                    let secs = started.elapsed().as_secs_f32();
                    self.shader_pack_active = true;
                    self.remesh_active_world();
                    self.state.active_shader_label = label.clone();
                    self.state.status_message = format!(
                        "Shader pack '{label}' active ({} programs, {:.1}s)",
                        programs.len(),
                        secs
                    );
                    println!(
                        "[studio-horizon] {} [programs: {}]",
                        self.state.status_message,
                        programs.join(", ")
                    );
                    for n in notes.iter().take(5) {
                        println!("[studio-horizon] shader note: {n}");
                    }
                }
                Ok(None) => {
                    self.shader_pack_active = false;
                    self.state.active_shader_label = "Vanilla (None)".to_string();
                }
                Err(refused) => {
                    self.shader_pack_active = false;
                    self.state.active_shader_label = "Vanilla (Refused)".to_string();
                    self.state.status_message =
                        format!("Shader pack '{label}' rechazado: {}", refused.reason);
                    eprintln!("[studio-horizon] {}", self.state.status_message);
                }
            }
        }
    }

    fn resize_window(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.surface_config.width = width;
            self.surface_config.height = height;
            self.surface
                .configure(&self.renderer.device, &self.surface_config);
        }
    }

    fn ensure_viewport_size(&mut self, width: u32, height: u32) {
        let w = width.clamp(64, 4096);
        let h = height.clamp(64, 4096);
        if self.viewport_size == [w, h] {
            return;
        }
        self.renderer.resize(w, h);
        if let Some(tex) = self.renderer.offscreen_frame() {
            let view = tex.create_view(&Default::default());
            self.egui_renderer.update_egui_texture_from_wgpu_texture(
                &self.renderer.device,
                &view,
                wgpu::FilterMode::Linear,
                self.viewport_tex_id,
            );
            self.viewport_size = [w, h];
        }
    }

    fn render_frame(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        self.process_commands();
        self.poll_async_shader_pack();
        self.poll_world_gen();
        if self.renderer.take_dropped_sections() {
            self.remesh_active_world();
        }

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f64().clamp(0.0001, 0.1);
        self.last_frame = now;
        self.state.last_fps = self.state.last_fps * 0.9 + (1.0 / dt as f32) * 0.1;

        // Deterministic export clock overrides live wall-clock playback
        if let Some(job) = &mut self.export_job {
            if job.waiting_readback
                && let Some(res) = self.renderer.screenshot_result.take()
            {
                if let Err(e) = res.and_then(|p| p.save().map_err(|err| err.to_string())) {
                    eprintln!("[studio-horizon] Export frame save error: {e}");
                }
                job.waiting_readback = false;
                job.next_frame += 1;
                self.state.export_progress = Some((job.next_frame, job.total_frames));
            }
            if job.next_frame >= job.total_frames {
                let finished = self.export_job.take().unwrap();
                self.state.export_progress = None;
                self.state.sequence.playing = finished.was_playing;
                self.state.use_director_camera = finished.was_director;
                if finished.encode_mp4 {
                    let audio_path = self
                        .state
                        .sequence
                        .audio_clips
                        .first()
                        .map(|c| PathBuf::from(&c.path))
                        .filter(|p| p.is_file());
                    match encode_mp4_with_ffmpeg(
                        &finished.output_dir,
                        finished.fps,
                        audio_path.as_deref(),
                    ) {
                        Ok(mp4) => {
                            self.state.status_message = format!(
                                "Exportación completa: {} ({} frames @ {} FPS)",
                                mp4.display(),
                                finished.total_frames,
                                finished.fps
                            );
                        }
                        Err(e) => {
                            self.state.status_message = format!(
                                "PNGs guardados en {}, pero FFmpeg falló: {e}",
                                finished.output_dir.display()
                            );
                        }
                    }
                } else {
                    self.state.status_message = format!(
                        "Secuencia PNG exportada: {} ({} frames)",
                        finished.output_dir.display(),
                        finished.total_frames
                    );
                }
                println!("[studio-horizon] {}", self.state.status_message);
            } else if !job.waiting_readback {
                let t = (job.next_frame as f64 / job.fps as f64).min(self.state.sequence.duration);
                self.state.sequence.current_time = t;
                self.elapsed_seconds = t as f32;
                self.tick_counter = (t * 20.0) as u64;
                let frame_path = job
                    .output_dir
                    .join(format!("frame_{:04}.png", job.next_frame));
                self.renderer.screenshot_result = None;
                self.renderer.screenshot = Some(ScreenshotRequest {
                    path: frame_path,
                    size: None,
                    scaled: false,
                    background: false,
                });
                job.waiting_readback = true;
            }
        } else {
            self.elapsed_seconds += dt as f32;
            self.tick_counter = (self.elapsed_seconds * 20.0) as u64;
            if self.state.is_playing_experience() {
                let query = world_loader::HorizonVoxelQuery {
                    chunks: &self.world_chunks,
                    registry: self.assets.registry,
                    facts: &self.facts,
                    collisions: self.collisions.as_ref(),
                };
                self.state.step_play_mode(dt, &query);
            }
            self.state.advance_playback(dt);
        }

        // Resize Horizon's offscreen target dynamically to match the egui Viewport panel
        let [vw, vh] = self.state.viewport_desired_size;
        self.ensure_viewport_size(vw, vh);

        // 1. Evaluate camera (Play Mode, Director Timeline Camera, or Free Orbit)
        let director_pose = self
            .state
            .sequence
            .camera
            .sample(self.state.sequence.current_time);
        let in_play = self.state.is_playing_experience();
        let (cam_pos, cam_target, fov_deg, roll_deg) = if self.state.use_director_camera {
            (
                director_pose.position,
                director_pose.target,
                director_pose.fov_degrees,
                director_pose.roll_degrees,
            )
        } else if let Some(session) = &self.state.play_session {
            let (p, tgt, fov) = session.camera_view();
            (p, tgt, fov, 0.0)
        } else {
            (
                self.state.editor_camera.eye_position(),
                self.state.editor_camera.target,
                self.state.editor_camera.fov_degrees,
                0.0,
            )
        };
        let (yaw, pitch) = look_at_to_mc_yaw_pitch(cam_pos, cam_target);
        let camera_d = DVec3::new(cam_pos.x as f64, cam_pos.y as f64, cam_pos.z as f64);

        // 2. Sample real Minecraft 26.3 Overworld sky from Environment
        let day_time = (self.state.time_of_day * 24000.0) as i64;
        let mut sky = self.environment.sample(&EnvSample {
            day_time,
            rain: 0.0,
            thunder: 0.0,
            blend: None,
            biome: None,
            post_blend: None,
            post_biome: None,
        });
        if sky.fog_end <= 1.0 {
            sky.fog_start = 128.0;
            sky.fog_end = 256.0;
        }

        // 3. Evaluate all actors (bendable limbs + 2-Bone IK + 64x64 Minecraft skins) & .bbmodel props
        let mut entity_verts = Vec::with_capacity(1024);
        let mut glowing_verts = Vec::with_capacity(256);
        let selected_ab = self.state.selected_actor_bone();

        let evaluated_actors: Vec<(String, Vec<EvaluatedMeshPart>, Vec<EvaluatedBone>)> = self
            .state
            .sequence
            .actors
            .iter()
            .map(|a| {
                let (parts, bones) = a.evaluate_full(self.state.sequence.current_time);
                (a.skin_name.clone(), parts, bones)
            })
            .collect();

        let white_uv = self.skin_atlas.white_uv_rect();
        let show_rig_selection = !in_play
            && matches!(self.state.workspace, Workspace::Animate | Workspace::Logic);
        for (actor_idx, (skin_name, parts, _)) in evaluated_actors.iter().enumerate() {
            let sel = if !show_rig_selection {
                None
            } else {
                selected_ab
                    .filter(|(a, _)| *a == actor_idx)
                    .map(|(_, b)| b)
            };
            build_skinned_actor_vertices(
                &mut entity_verts,
                &mut glowing_verts,
                parts,
                skin_name,
                &self.skin_atlas,
                sel,
                cam_pos,
            );
        }

        // Draw playable Alex avatar when in Third-Person Play-in-Editor mode!
        if let Some(session) = &self.state.play_session
            && (session.third_person || self.state.use_director_camera)
        {
            let avatar = session.build_player_avatar_rig();
            let (parts, _) = avatar.evaluate_full(0.0);
            build_skinned_actor_vertices(
                &mut entity_verts,
                &mut glowing_verts,
                &parts,
                &avatar.skin_name,
                &self.skin_atlas,
                None,
                cam_pos,
            );
        }

        let no_overrides = BTreeMap::new();
        let full_light: u32 = (15 << 4) | ((15 << 4) << 8);
        let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
        for placed in &self.state.custom_models {
            for cube in placed
                .model
                .evaluate(placed.position, placed.rotation_deg, &no_overrides)
            {
                let (face_uvs, rgba) = if let (Some(slot), Some(uvs)) =
                    (&placed.texture_slot, cube.face_uvs)
                {
                    let mapped = uvs.map(|r| {
                        self.skin_atlas
                            .map_normalized_uv(slot, r)
                            .unwrap_or(white_uv)
                    });
                    (mapped, white_rgba)
                } else {
                    ([white_uv; 6], pack_rgba8(cube.color[0], cube.color[1], cube.color[2], 1.0))
                };
                push_entity_box_uv(
                    &mut entity_verts,
                    cube.world_matrix,
                    cube.size,
                    cam_pos,
                    face_uvs,
                    rgba,
                    full_light,
                );
            }
        }

        // 4. Build 3D Studio Gizmos (skipped during clean offline cinematic export or Play Mode!)
        let mut debug_lines = Vec::with_capacity(512);
        let mut debug_lines_on_top = Vec::with_capacity(256);
        let exporting = self.export_job.is_some();
        if !exporting && !in_play {
            let is_animate = self.state.workspace == Workspace::Animate;
            let is_logic = self.state.workspace == Workspace::Logic;
            if self.state.overlays.show_grid && self.state.workspace != Workspace::Playtest {
                push_world_grid(&mut debug_lines, cam_pos, 8);
            }
            if self.state.overlays.show_camera_path
                && !self.state.use_director_camera
                && is_animate
            {
                push_camera_path(&mut debug_lines, &self.state.sequence, cam_pos);
                push_camera_frustum(&mut debug_lines, director_pose, cam_pos);
            }
            if self.state.overlays.show_trigger_zone && (is_animate || is_logic) {
                push_wire_box(
                    &mut debug_lines,
                    self.state.sequence.trigger.center,
                    self.state.sequence.trigger.size,
                    cam_pos,
                    0xFF40EB98,
                    2.0,
                );
            }
            if self.state.overlays.show_skeleton && is_animate {
                for (actor_idx, (_, _, bones)) in evaluated_actors.iter().enumerate() {
                    let sel = selected_ab
                        .filter(|(a, _)| *a == actor_idx)
                        .map(|(_, b)| b);
                    push_skeleton_gizmos(&mut debug_lines_on_top, bones, sel, cam_pos);
                }
            }

            // 3D Onion Skinning (BBS 2 / Blender ghost frames before = cyan, after = orange)
            if self.state.overlays.onion_skin_enabled {
                let target_actor = selected_ab.map(|(a, _)| a).unwrap_or(0);
                if let Some(rig) = self.state.sequence.actors.get(target_actor) {
                    let step_s = self.state.overlays.onion_skin_step_frames.max(1) as f64
                        / self.state.sequence.fps.max(1.0);
                    let cur = self.state.sequence.current_time;
                    let dur = self.state.sequence.duration;
                    for k in 1..=self.state.overlays.onion_skin_prev {
                        let gt = cur - k as f64 * step_s;
                        if gt >= 0.0 {
                            let alpha = ((215u32).saturating_sub(k * 42)).max(70);
                            let col = (alpha << 24) | 0x0030E8FF; // cool cyan past ghost
                            let (parts, _) = rig.evaluate_full(gt);
                            push_onion_skin_ghost(&mut debug_lines, &parts, cam_pos, col);
                        }
                    }
                    for k in 1..=self.state.overlays.onion_skin_next {
                        let gt = cur + k as f64 * step_s;
                        if gt <= dur {
                            let alpha = ((215u32).saturating_sub(k * 42)).max(70);
                            let col = (alpha << 24) | 0x00FF8830; // warm orange future ghost
                            let (parts, _) = rig.evaluate_full(gt);
                            push_onion_skin_ghost(&mut debug_lines, &parts, cam_pos, col);
                        }
                    }
                }
            }

            // Live Voxel Block Editor 3D raycast & wireframe previews
            if self.state.voxel.enabled {
                if let Some((orig, dir)) = self.state.viewport_hover_ray {
                    let chunks_ref = &self.world_chunks;
                    let registry = self.assets.registry;
                    self.state.voxel.hovered = raycast_voxels(orig, dir, 64.0, |p| {
                        world_loader::is_pickable_voxel(chunks_ref, registry, p)
                    });
                }

                if let Some(hit) = self.state.voxel.hovered {
                    let block_center = hit.block.as_vec3() + Vec3::splat(0.5);
                    let adj_center = hit.adjacent.as_vec3() + Vec3::splat(0.5);
                    match self.state.voxel.tool {
                        VoxelEditTool::Place => {
                            push_wire_box(
                                &mut debug_lines,
                                block_center,
                                Vec3::splat(1.006),
                                cam_pos,
                                0x80FFFFFF,
                                1.4,
                            );
                            // Accent-green ghost preview of the block to be placed at the hovered cell
                            push_wire_box(
                                &mut debug_lines,
                                adj_center,
                                Vec3::splat(1.016),
                                cam_pos,
                                0xFF5BC236,
                                2.6,
                            );
                            push_wire_box(
                                &mut debug_lines,
                                adj_center,
                                Vec3::splat(0.92),
                                cam_pos,
                                0xA882E660,
                                1.4,
                            );
                        }
                        VoxelEditTool::Break => {
                            push_wire_box(
                                &mut debug_lines,
                                block_center,
                                Vec3::splat(1.022),
                                cam_pos,
                                0xFFE84E4E,
                                2.8,
                            );
                            push_wire_box(
                                &mut debug_lines,
                                block_center,
                                Vec3::splat(0.92),
                                cam_pos,
                                0xA0FF6A6A,
                                1.5,
                            );
                        }
                        VoxelEditTool::Paint | VoxelEditTool::Eyedropper => {
                            push_wire_box(
                                &mut debug_lines,
                                block_center,
                                Vec3::splat(1.02),
                                cam_pos,
                                0xFFFFCC45,
                                2.4,
                            );
                        }
                        VoxelEditTool::BrushSphere => {
                            let d = (self.state.voxel.brush_radius * 2 - 1).max(1) as f32;
                            push_wire_box(
                                &mut debug_lines,
                                adj_center,
                                Vec3::splat(d + 0.04),
                                cam_pos,
                                0xFFFFAA35,
                                2.2,
                            );
                        }
                        VoxelEditTool::BoxFill => {
                            if let Some(a) = self.state.voxel.box_anchor {
                                let min = a.min(hit.adjacent).as_vec3();
                                let max = (a.max(hit.adjacent) + IVec3::ONE).as_vec3();
                                push_wire_box(
                                    &mut debug_lines,
                                    (min + max) * 0.5,
                                    (max - min) + Vec3::splat(0.02),
                                    cam_pos,
                                    0xFF35F0FF,
                                    2.5,
                                );
                            } else {
                                push_wire_box(
                                    &mut debug_lines,
                                    adj_center,
                                    Vec3::splat(1.02),
                                    cam_pos,
                                    0xFF35F0FF,
                                    2.2,
                                );
                            }
                        }
                    }
                } else if let Some(a) = self.state.voxel.box_anchor {
                    push_wire_box(
                        &mut debug_lines,
                        a.as_vec3() + Vec3::splat(0.5),
                        Vec3::splat(1.03),
                        cam_pos,
                        0xFF35F0FF,
                        2.5,
                    );
                }
            }
        } else if !exporting
            && in_play
            && let Some(hit) = self.state.play_session.as_ref().and_then(|s| s.hovered_block)
        {
            let center = hit.cell.as_vec3() + Vec3::splat(0.5);
            push_wire_box(
                &mut debug_lines,
                center,
                Vec3::splat(1.008),
                cam_pos,
                0xD8FFFFFF,
                1.8,
            );
        }

        let underwater = self
            .state
            .play_session
            .as_ref()
            .is_some_and(|s| s.controller.head_in_fluid == Fluid::Water);

        let spin = if roll_deg.abs() > 1e-4 {
            Mat4::from_rotation_z(roll_deg.to_radians())
        } else {
            Mat4::IDENTITY
        };

        let hud = HudBatch::scratch(self.viewport_size);
        let frame = Frame {
            camera: camera_d,
            yaw,
            pitch,
            fov_degrees: fov_deg,
            eye: camera_d,
            eye_rotation: [yaw, pitch],
            first_person: false,
            bob: Mat4::IDENTITY,
            spin,
            sky,
            shadow_scene_revision: (self.world_revision, 0),
            shadow_cache: false,
            distance: 192.0,
            detail_distance: 192.0,
            depth_far: 384.0,
            underwater,
            water_plane: None,
            cave_culling: false,
            title: false,
            sky_blocked: false,
            skybox: true,
            end_sky: false,
            end_sky_sprite: None,
            boss_world_fog: false,
            environment_fog: None,
            water_fog: [0.02, 0.05, 0.12],
            fog: Some(horizon_client_render::fog::FogData {
                color: [sky.fog_color[0], sky.fog_color[1], sky.fog_color[2], 1.0],
                environmental_start: 140.0,
                environmental_end: 256.0,
                render_distance_start: 160.0,
                render_distance_end: 256.0,
                sky_end: 256.0,
                cloud_end: 256.0,
            }),
            dark_disc: false,
            outline: Vec::new(),
            outline_after_terrain: false,
            outline_high_contrast: false,
            pvp: Default::default(),
            debug_lines: &debug_lines,
            debug_lines_on_top: &debug_lines_on_top,
            debug_crosshair: &[],
            hud: &hud,
            glint_alpha: 0.75,
            glint_ticks: self.elapsed_seconds * 20.0,
            nether_lighting: false,
            entities: &entity_verts,
            static_block_entities: &[],
            visible_static_block_entity_sections: &[],
            static_block_entity_stats: Default::default(),
            entity_motion: &[],
            entity_motion_posed: &[],
            entity_spans: &[],
            skin: None,
            glowing: if exporting { &[] } else { &glowing_verts },
            weather: &[],
            weather_time: horizon_client_render::weather::Time::new(self.tick_counter as i64, 0.0),
            dynamic_lights: &[],
            colored_lights: &[],
            emissive_layers: &[],
            clouds: None,
            lightning: Default::default(),
            additive: &[],
            see_through: &[],
            world_primitives: Default::default(),
            shadow_only: &[],
            celestial: &[],
            stars: None,
            hand: &[],
            hand_items: &[],
            hand_fov_degrees: 70.0,
            screen: &[],
            pack: horizon_client_render::gfx::pack_uniforms::PackInputs {
                day_time,
                eye_light: [0, 15],
                brightness: 1.0,
                biome: i32::from(self.biomes.id("minecraft:plains")),
                temperature: 0.8,
                rainfall: 0.4,
                biome_known: true,
                right_handed: true,
                min_y: -64,
                height: 384,
                logical_height: 384,
                has_skylight: true,
                cloud_height: 192.0,
                cloud_time: self.elapsed_seconds * 0.6,
                ..Default::default()
            },
            border: None,
            game_time: self.elapsed_seconds * 20.0,
            shader_game_time: (day_time as f32 % 24000.0) / 24000.0,
            end_portal_sprites: [[0.0; 4]; 2],
            crumbling_sprite: [0.0; 4],
            ticks: self.tick_counter,
            darkness: (0.0, 0.0),
            night_vision: 0.0,
            block_flicker: 0.0,
            boss_darken: 0.0,
            menu_blur: None,
            chunk_fade: 0.0,
            post_effects: horizon_client_render::post_chain::Request::none(),
        };

        // 5. Render full Minecraft 26.3 world into Horizon's offscreen texture
        self.renderer.render(&frame)?;

        // 6. Composite Studio egui UI onto window swapchain sampling Horizon's texture (zero copy!)
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface
                    .configure(&self.renderer.device, &self.surface_config);
                return Ok(false);
            }
            _ => return Ok(false),
        };
        let swapchain_view = output.texture.create_view(&Default::default());

        let raw_input = self.egui_state.take_egui_input(&self.window);
        let full_output = self.egui_ctx.run_ui(raw_input, |ui| {
            self.state.draw_ui(ui, self.viewport_tex_id);
        });
        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.surface_config.width, self.surface_config.height],
            pixels_per_point: self.window.scale_factor() as f32,
        };
        let tris = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        let mut encoder =
            self.renderer
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("studio_horizon_ui_encoder"),
                });

        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                self.egui_renderer.update_texture(
                    &self.renderer.device,
                    &self.renderer.queue,
                    *id,
                    delta,
                );
            }
        }
        self.egui_renderer.update_buffers(
            &self.renderer.device,
            &self.renderer.queue,
            &mut encoder,
            &tris,
            &screen_desc,
        );

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("studio_horizon_egui_pass"),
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

        // Optional full-window UI screenshot readback (verifies egui fonts, panels & 3D viewport together)
        if let Some(ui_path) = self.pending_ui_screenshot.take() {
            let w = self.surface_config.width.max(1);
            let h = self.surface_config.height.max(1);
            let fmt = self.surface_config.format;
            let cap_tex = self.renderer.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("studio_ui_capture_tex"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: fmt,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let cap_view = cap_tex.create_view(&Default::default());
            {
                let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("studio_ui_capture_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &cap_view,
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
            let padded_bpr = (w * 4).div_ceil(256) * 256;
            let read_buf = self.renderer.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("studio_ui_capture_buf"),
                size: (padded_bpr as u64) * (h as u64),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &cap_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &read_buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
            self.renderer.queue.submit(Some(encoder.finish()));
            self.renderer.queue.present(output);

            let slice = read_buf.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            let _ = self.renderer.device.poll(wgpu::PollType::wait_indefinitely());
            if rx.recv().ok().and_then(Result::ok).is_some()
                && let Ok(data) = slice.get_mapped_range()
            {
                let is_bgra = matches!(
                    fmt,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                );
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for y in 0..h as usize {
                    let src_row = &data[y * padded_bpr as usize..y * padded_bpr as usize + (w as usize) * 4];
                    let dst_row = &mut rgba[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
                    if is_bgra {
                        for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                            d[0] = s[2];
                            d[1] = s[1];
                            d[2] = s[0];
                            d[3] = 255;
                        }
                    } else {
                        dst_row.copy_from_slice(src_row);
                    }
                }
                drop(data);
                read_buf.unmap();
                if let Err(e) = studio_rigging::skin::write_png_rgba(&ui_path, w, h, &rgba) {
                    eprintln!("[studio-horizon] UI screenshot error: {e}");
                } else {
                    println!("[studio-horizon] Saved full UI screenshot: {}", ui_path.display());
                }
            }
            return Ok(true);
        }

        self.renderer.queue.submit(Some(encoder.finish()));
        self.renderer.queue.present(output);
        Ok(true)
    }
}

fn encode_mp4_with_ffmpeg(
    output_dir: &Path,
    fps: u32,
    audio_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let mp4_path = output_dir.join("render.mp4");
    let pattern = output_dir.join("frame_%04d.png");
    let fps_str = fps.to_string();
    let pat_str = pattern.to_string_lossy().into_owned();
    let mp4_str = mp4_path.to_string_lossy().into_owned();
    let audio_str = audio_path.map(|p| p.to_string_lossy().into_owned());

    let mut args = vec![
        "-y".to_string(),
        "-framerate".to_string(),
        fps_str,
        "-i".to_string(),
        pat_str,
    ];
    if let Some(ref a) = audio_str {
        args.push("-i".to_string());
        args.push(a.clone());
    }
    args.extend([
        "-vf".to_string(),
        "pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string(),
        "-c:v".to_string(),
        "libx264".to_string(),
        "-pix_fmt".to_string(),
        "yuv420p".to_string(),
        "-crf".to_string(),
        "18".to_string(),
    ]);
    if audio_str.is_some() {
        args.extend([
            "-c:a".to_string(),
            "aac".to_string(),
            "-shortest".to_string(),
        ]);
    }
    args.push(mp4_str);

    let status = Command::new("ffmpeg")
        .args(&args)
        .output()
        .map_err(|e| format!("Could not run ffmpeg: {e}"))?;

    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        return Err(stderr.lines().last().unwrap_or("ffmpeg failed").to_string());
    }
    Ok(mp4_path)
}

fn biome_for_preset(biomes: &Biomes, preset: WorldPreset) -> u32 {
    let key = match preset {
        WorldPreset::DesertRuins => "minecraft:desert",
        WorldPreset::ForestClearing => "minecraft:forest",
        WorldPreset::RollingHillsRiver => "minecraft:meadow",
        WorldPreset::PlainsMeadow | WorldPreset::FloatingSkyIslands | WorldPreset::FlatCreative => {
            "minecraft:plains"
        }
    };
    u32::from(biomes.id(key))
}

fn look_at_to_mc_yaw_pitch(eye: Vec3, target: Vec3) -> (f32, f32) {
    let d = (target - eye).normalize_or_zero();
    let horiz = (d.x * d.x + d.z * d.z).sqrt().max(1e-6);
    let yaw = (-d.x).atan2(d.z).to_degrees();
    let pitch = (-d.y).atan2(horiz).to_degrees().clamp(-89.9, 89.9);
    (yaw, pitch)
}

fn build_skinned_actor_vertices(
    out: &mut Vec<Vertex>,
    glowing_out: &mut Vec<Vertex>,
    parts: &[EvaluatedMeshPart],
    skin_name: &str,
    atlas: &SkinAtlas,
    selected_bone: Option<BoneId>,
    cam_pos: Vec3,
) {
    let full_light: u32 = (15 << 4) | ((15 << 4) << 8);
    let white_uv = atlas.white_uv_rect();
    let white_rgba = pack_rgba8(1.0, 1.0, 1.0, 1.0);
    let gold_rgba = pack_rgba8(1.0, 0.85, 0.2, 1.0);

    for part in parts {
        let px_uvs = part.skin_part.face_uvs();
        let mut has_skin = true;
        let face_uvs = px_uvs.faces.map(|rect| {
            atlas.map_skin_uv(skin_name, rect).unwrap_or_else(|| {
                has_skin = false;
                white_uv
            })
        });
        let color = if has_skin {
            white_rgba
        } else {
            pack_rgba8(
                part.fallback_color[0],
                part.fallback_color[1],
                part.fallback_color[2],
                1.0,
            )
        };
        push_entity_box_uv(
            out,
            part.world_matrix,
            part.size,
            cam_pos,
            face_uvs,
            color,
            full_light,
        );

        if selected_bone == Some(part.bone) && !part.is_overlay {
            push_entity_box_uv(
                glowing_out,
                part.world_matrix,
                part.size,
                cam_pos,
                [white_uv; 6],
                gold_rgba,
                full_light,
            );
        }
    }
}

fn pack_rgba8(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    f(r) | (f(g) << 8) | (f(b) << 16) | (f(a) << 24)
}

fn push_entity_box_uv(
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
        ([Vec3::new(-h.x, -h.y, h.z), Vec3::new(h.x, -h.y, h.z), Vec3::new(h.x, h.y, h.z), Vec3::new(-h.x, h.y, h.z)], Vec3::Z),
        // 1: -Z Back
        ([Vec3::new(h.x, -h.y, -h.z), Vec3::new(-h.x, -h.y, -h.z), Vec3::new(-h.x, h.y, -h.z), Vec3::new(h.x, h.y, -h.z)], Vec3::NEG_Z),
        // 2: +X Left
        ([Vec3::new(h.x, -h.y, h.z), Vec3::new(h.x, -h.y, -h.z), Vec3::new(h.x, h.y, -h.z), Vec3::new(h.x, h.y, h.z)], Vec3::X),
        // 3: -X Right
        ([Vec3::new(-h.x, -h.y, -h.z), Vec3::new(-h.x, -h.y, h.z), Vec3::new(-h.x, h.y, h.z), Vec3::new(-h.x, h.y, -h.z)], Vec3::NEG_X),
        // 4: +Y Top
        ([Vec3::new(-h.x, h.y, h.z), Vec3::new(h.x, h.y, h.z), Vec3::new(h.x, h.y, -h.z), Vec3::new(-h.x, h.y, -h.z)], Vec3::Y),
        // 5: -Y Bottom
        ([Vec3::new(-h.x, -h.y, -h.z), Vec3::new(h.x, -h.y, -h.z), Vec3::new(h.x, -h.y, h.z), Vec3::new(-h.x, -h.y, h.z)], Vec3::NEG_Y),
    ];
    let normal_mat = glam::Mat3::from_mat4(transform);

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

fn push_line(out: &mut Vec<[f32; 8]>, a: Vec3, b: Vec3, cam_pos: Vec3, argb: u32, width: f32) {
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

fn push_world_grid(out: &mut Vec<[f32; 8]>, cam_pos: Vec3, half: i32) {
    let y = 0.012;
    for i in -half..=half {
        let f = i as f32;
        let col = if i == 0 { 0xB0FFFFFF } else { 0x608899AA };
        push_line(out, Vec3::new(f, y, -half as f32), Vec3::new(f, y, half as f32), cam_pos, col, 1.2);
        push_line(out, Vec3::new(-half as f32, y, f), Vec3::new(half as f32, y, f), cam_pos, col, 1.2);
    }
    push_line(out, Vec3::new(0.0, y + 0.01, 0.0), Vec3::new(2.0, y + 0.01, 0.0), cam_pos, 0xFFFF3838, 2.5);
    push_line(out, Vec3::new(0.0, y + 0.01, 0.0), Vec3::new(0.0, y + 0.01, 2.0), cam_pos, 0xFF3888FF, 2.5);
}

fn push_camera_path(out: &mut Vec<[f32; 8]>, sequence: &Sequence, cam_pos: Vec3) {
    let steps = 64;
    let mut prev = sequence.camera.sample(0.0).position;
    for i in 1..=steps {
        let t = (i as f64 / steps as f64) * sequence.duration;
        let curr = sequence.camera.sample(t).position;
        push_line(out, prev, curr, cam_pos, 0xFFFAB832, 2.2);
        prev = curr;
    }
}

fn push_camera_frustum(out: &mut Vec<[f32; 8]>, pose: CameraPose, cam_pos: Vec3) {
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

    for corner in [tl, tr, br, bl] {
        push_line(out, pose.position, corner, cam_pos, 0xFFFFD840, 2.0);
    }
    push_line(out, tl, tr, cam_pos, 0xFFFFD840, 2.0);
    push_line(out, tr, br, cam_pos, 0xFFFFD840, 2.0);
    push_line(out, br, bl, cam_pos, 0xFFFFD840, 2.0);
    push_line(out, bl, tl, cam_pos, 0xFFFFD840, 2.0);
    push_line(out, pose.position, pose.target, cam_pos, 0xCCDD8822, 1.5);
}

fn push_wire_box(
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
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ] {
        push_line(out, c[a], c[b], cam_pos, argb, width);
    }
}

fn push_oriented_wire_box(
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
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ] {
        push_line(out, c[a], c[b], cam_pos, argb, width);
    }
}

fn push_onion_skin_ghost(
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

fn push_skeleton_gizmos(
    out: &mut Vec<[f32; 8]>,
    bones: &[EvaluatedBone],
    selected_bone: Option<BoneId>,
    cam_pos: Vec3,
) {
    for bone in bones {
        let col = if selected_bone == Some(bone.id) {
            0xFFFFE026
        } else {
            0xFF40D8FF
        };
        if let Some(parent_pivot) = bone.parent_pivot {
            push_line(out, parent_pivot, bone.world_pivot, cam_pos, col, 2.2);
        }
        // Draw articulated 2-bone elbow/knee segments when limb is bendable!
        if let (Some(mid), Some(end)) = (bone.mid_joint, bone.end_effector) {
            push_line(out, bone.world_pivot, mid, cam_pos, col, 2.4);
            push_line(out, mid, end, cam_pos, col, 2.4);
        }
    }
}

struct Runner {
    opts: CliOptions,
    app: Option<HorizonStudioApp>,
    error: Option<String>,
    frames: usize,
    screenshot_saved: bool,
    ui_screenshot_saved: bool,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_none() {
            match HorizonStudioApp::new(event_loop, &self.opts) {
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
            WindowEvent::Resized(size) => app.resize_window(size.width, size.height),
            WindowEvent::RedrawRequested => {
                let shader_ready = !app.renderer.shader_pack_loading() && app.world_gen_job.is_none();
                if self.frames >= 5
                    && shader_ready
                    && !self.screenshot_saved
                    && app.renderer.screenshot.is_none()
                    && app.export_job.is_none()
                    && let Some(path) = &self.opts.screenshot
                {
                    app.renderer.screenshot_result = None;
                    app.renderer.screenshot = Some(ScreenshotRequest {
                        path: path.clone(),
                        size: None,
                        scaled: false,
                        background: false,
                    });
                }

                if self.frames >= 8
                    && shader_ready
                    && !self.ui_screenshot_saved
                    && app.export_job.is_none()
                    && let Some(ui_path) = &self.opts.ui_screenshot
                {
                    app.pending_ui_screenshot = Some(ui_path.clone());
                    self.ui_screenshot_saved = true;
                }

                match app.render_frame() {
                    Ok(true) => {
                        self.frames += 1;
                        if !self.screenshot_saved
                            && app.export_job.is_none()
                            && let Some(res) = app.renderer.screenshot_result.take()
                        {
                            match res.and_then(|pending| pending.save().map_err(|e| e.to_string()))
                            {
                                Ok(_) => {
                                    self.screenshot_saved = true;
                                    if let Some(p) = &self.opts.screenshot {
                                        println!(
                                            "[studio-horizon] Saved viewport screenshot: {}",
                                            p.display()
                                        );
                                    }
                                }
                                Err(e) => eprintln!("[studio-horizon] Screenshot failed: {e}"),
                            }
                        }

                        // Exit cleanly once CLI smoke or CLI export finishes
                        let export_done = app.export_job.is_none();
                        let wait_shader = (self.opts.shader_pack.is_some()
                            && app.renderer.shader_pack_loading()
                            && self.frames < 600)
                            || app.world_gen_job.is_some();
                        let done_screenshot = (self.opts.screenshot.is_none() || self.screenshot_saved)
                            && (self.opts.ui_screenshot.is_none() || self.ui_screenshot_saved);

                        if self.opts.smoke
                            && export_done
                            && !wait_shader
                            && self.frames >= 12
                            && (done_screenshot || self.frames >= 48)
                        {
                            let [vw, vh] = app.viewport_size;
                            println!(
                                "studio-horizon smoke passed: {} frames rendered, viewport {}x{}, shader: {}, GPU: {}",
                                self.frames,
                                vw,
                                vh,
                                app.state.active_shader_label,
                                app.renderer.info.name
                            );
                            event_loop.exit();
                        }
                    }
                    Ok(false) => {}
                    Err(e) => {
                        self.error = Some(e.to_string());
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
    let opts = CliOptions::parse();
    let smoke = opts.smoke;
    let mut runner = Runner {
        opts,
        app: None,
        error: None,
        frames: 0,
        screenshot_saved: false,
        ui_screenshot_saved: false,
    };
    EventLoop::new()?.run_app(&mut runner)?;
    if let Some(err) = runner.error {
        return Err(err.into());
    }
    if smoke && runner.frames < 12 {
        return Err("studio-horizon smoke exited before rendering 12 frames".into());
    }
    Ok(())
}
