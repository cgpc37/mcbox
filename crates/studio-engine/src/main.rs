//! MC Rust Studio V4 — Unified Horizon-Native Minecraft 26.3 Game & Animation Engine.
//!
//! Embeds the real `horizon-client` Minecraft 26.3 engine in-process inside an `egui_dock 0.23`
//! Multi-Viewport IDE sharing a single `winit 0.30.13` window and `wgpu 30.0.1` device/queue,
//! with zero duplicate Minecraft clones and zero Mojang assets bundled in the repository.

#![forbid(unsafe_code)]

mod acp_bridge;
mod acp_harness;
pub mod animation_stage_pass;
mod audio_decoder;
mod audio_engine;
mod block_catalog_bridge;
mod entity_preview_pass;
mod ffmpeg_export;
mod hooks;
mod host;
mod mc_sound_prepare;
mod mod_native_assets;
mod overlay_geometry;
mod postfx_pass;
pub mod schematic_preview_pass;
pub mod schematic_stage_pass;
mod standalone_export;
mod world_project;

use crate::hooks::{StudioHooks, new_event_queue};
use crate::host::{
    McRustStudioHost, StudioLaunchConfig, parse_animate_stage_mode, parse_schematic_layer_mode,
    parse_voxel_coord_u32, parse_voxel_subarea_u32,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use studio_cinematics::PostFxPreset;
use studio_editor::ui::{StudioShowcaseKind, ViewportLayoutPreset, Workspace};
use studio_world::seed_from_text;

static GAME_IDENTITY: [u8; horizon_mod_package::game_identity::MARK.len()] =
    horizon_mod_package::game_identity::MARK;

fn main() {
    // Line 1: Horizon requires its guest stack policy (136 MiB stack configured in build.rs).
    horizon_guest_stack::prepare_main();
    std::hint::black_box(&GAME_IDENTITY);

    // Ensure double-clicking `target/fast/studio-engine.exe` in Explorer finds `.local/prepared-26.3`
    ensure_project_root_cwd();

    // Automatically prune stale Horizon mod-content overlays (>1 copy) and old ACP snapshots (>12)
    // so repeated rebuilds never silently accumulate hundreds of MB in `.local/`.
    prune_stale_local_caches();

    // Fast-path headless ACP/MCP CLI modes (never opens a GPU window or loads Mojang assets)
    maybe_run_headless_acp_cli();

    let (studio_cfg, horizon_args, resources_dir) = match parse_cli_arguments() {
        Ok(parsed) => parsed,
        Err(err) => {
            fatal_exit(&err);
        }
    };

    if !resources_dir.join("assets").join("minecraft").is_dir() {
        fatal_exit(&format!(
            "Prepared Minecraft 26.3 assets not found at `{}`.\n\
             MC Rust Studio never bundles Mojang assets.\n\
             Pass `--resources <path-to-prepared-26.3>` or run the Studio asset preparation step first.",
            resources_dir.display()
        ));
    }

    let startup = horizon_client::entry::prepare_with_args(horizon_args);
    std::hint::black_box(&horizon_mod_package::holder::CAPABILITY);

    if let Err(error) = mod_api::__private::initialize() {
        fatal_exit(&format!(
            "Refusing startup because Horizon mod instrumentation is unavailable: {error}"
        ));
    }
    if let Err(error) = horizon_engine_slots::install_platform(horizon_engine_slots::Platform {
        install_packages: mod_api::__private::install_packages,
        install_registration_data: mod_api::__private::install_registration_data,
        install_parts: mod_api::__private::install_parts,
        profiler_is_enabled: mod_api::__private::profiler::is_enabled,
        profiler_start: mod_api::__private::profiler::start,
        profiler_stop: mod_api::__private::profiler::stop,
        profiler_summary: mod_api::__private::profiler::summary,
        profiler_firefox_profile: mod_api::__private::profiler::firefox_profile,
        profiler_rotate: mod_api::__private::profiler::rotate,
        profiler_trace_set: mod_api::__private::profiler::trace_set,
        profiler_trace_take: mod_api::__private::profiler::trace_take,
        profiler_set_turn: mod_api::__private::profiler::set_turn,
    }) {
        fatal_exit(&format!("Failed to install Horizon engine platform: {error}"));
    }

    let native = std::env::current_exe()
        .map_err(|e| e.to_string())
        .and_then(|exe| {
            horizon_mod_package::runtime::Runtime::load(&exe, &[]).map_err(|e| e.to_string())
        })
        .unwrap_or_else(|error| fatal_exit(&format!("Failed to load Horizon native runtime: {error}")));

    mod_render::render::install();

    let event_queue = new_event_queue();
    let hooks_queue = event_queue.clone();
    let studio_host = Box::new(McRustStudioHost::new(studio_cfg, event_queue));

    horizon_client::entry::start_with_studio_host(
        native,
        move |_native, launch| {
            // Load any installed sandboxed Horizon WebAssembly (`mod.wasm`) mods alongside
            // MC Rust Studio's in-process `StudioHooks` bridge.
            let (mut wasm, packages) =
                horizon_mod_wasm::load_installed(launch, &horizon_client::logging::player_dir());
            let mut mods: Vec<mod_api::ModEntry> = Vec::with_capacity(1 + wasm.mods.len());
            mods.push(mod_api::ModEntry::new(
                "mc_rust_studio",
                Box::new(StudioHooks::new(hooks_queue)),
            ));
            mods.extend(std::mem::take(&mut wasm.mods));

            mod_api::__private::install(mods.into());
            (packages, wasm)
        },
        horizon_client::entry::CodeRuntime {
            initialize: horizon_mod_wasm::initialize,
            refusal: |id| horizon_mod_wasm::refusal(id).map(|reason| reason.to_string()),
            startup_refused: |id| {
                horizon_mod_wasm::refused()
                    .iter()
                    .any(|(owner, _)| owner == id)
            },
        },
        startup,
        studio_host,
    );
}

/// Walks upward from the running executable's directory so launching `target/fast/studio-engine.exe`
/// directly from Windows Explorer still resolves `.local/prepared-26.3` and `.local/studio-worlds`.
fn ensure_project_root_cwd() {
    let cwd = std::env::current_dir().unwrap_or_default();
    if is_project_root(&cwd) {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1) {
            if is_project_root(ancestor) {
                let _ = std::env::set_current_dir(ancestor);
                return;
            }
        }
    }
}

fn is_project_root(dir: &Path) -> bool {
    dir.join(".local").join("prepared-26.3").is_dir() || dir.join("Cargo.toml").is_file()
}

/// Keeps `.local/` lean on every startup without touching `.local/prepared-26.3` or world saves:
/// - Prunes obsolete hashed overlays in `.local/studio-worlds/.horizon-cache/mod-content/`
///   (each ~142 MB) keeping only the newest unlocked copy.
/// - Caps `.local/acp_snapshots/` at the 12 most recent PNGs.
fn prune_stale_local_caches() {
    let mod_cache_dir = PathBuf::from(".local")
        .join("studio-worlds")
        .join(".horizon-cache")
        .join("mod-content");
    if let Ok(rd) = std::fs::read_dir(&mod_cache_dir) {
        let mut dirs: Vec<(std::time::SystemTime, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                if !path.is_dir() {
                    return None;
                }
                let modified = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                Some((modified, path))
            })
            .collect();
        dirs.sort_by_key(|b| std::cmp::Reverse(b.0));
        for (_, stale_dir) in dirs.into_iter().skip(1) {
            let lock_file = stale_dir.with_extension("lock");
            if !lock_file.exists() {
                let _ = std::fs::remove_dir_all(&stale_dir);
            }
        }
    }

    let snap_dir = PathBuf::from(".local").join("acp_snapshots");
    if let Ok(rd) = std::fs::read_dir(&snap_dir) {
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                if !path.is_file() {
                    return None;
                }
                let modified = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                Some((modified, path))
            })
            .collect();
        files.sort_by_key(|b| std::cmp::Reverse(b.0));
        for (_, stale_png) in files.into_iter().skip(12) {
            let _ = std::fs::remove_file(&stale_png);
        }
    }
}

/// Fast-path headless CLI dispatcher for `--mcp-bridge` (standard MCP stdio bridge) and
/// `--acp-call <METHOD> [JSON_PARAMS]` (one-shot JSON-RPC call against a live Studio window).
fn maybe_run_headless_acp_cli() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if !raw.iter().any(|a| {
        a == "--mcp-bridge"
            || a == "--acp-call"
            || a == "--import-mc-sounds"
            || a == "--import-java-mod"
    }) {
        return;
    }

    let mut mcp_bridge = false;
    let mut acp_call: Option<(String, String)> = None;
    let mut explicit_port: Option<u16> = None;

    let mut i = 0usize;
    while i < raw.len() {
        match raw[i].as_str() {
            "--import-java-mod" => {
                let Some(jar_str) = raw.get(i + 1).filter(|s| !s.starts_with("--")) else {
                    eprintln!("[MC Rust Studio] ERROR: Missing <JAR_PATH> for --import-java-mod");
                    std::process::exit(1);
                };
                let imported_root = PathBuf::from(".local").join("imported-mods");
                let jar_store = PathBuf::from(".local").join("horizon-home").join("jars");
                match studio_hmod::java_import::import_java_mod_jar(
                    Path::new(jar_str),
                    &imported_root,
                    &jar_store,
                ) {
                    Ok(report) => {
                        println!("[MC Rust Studio] {}", report.summary_line());
                        println!("  Dev mod dir: {}", report.dev_mod_dir.display());
                        println!("  Jar cache:   {}", report.jar_cache_path.display());
                        println!(
                            "  Sample blocks: {}",
                            report
                                .sample_blocks
                                .iter()
                                .take(10)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                        if !report.warnings.is_empty() {
                            println!("  Warnings ({}):", report.warnings.len());
                            for w in report.warnings.iter().take(10) {
                                println!("    - {w}");
                            }
                        }
                        std::process::exit(0);
                    }
                    Err(err) => {
                        eprintln!("[MC Rust Studio] ERROR: {err}");
                        std::process::exit(1);
                    }
                }
            }
            "--import-mc-sounds" => {
                let resources = PathBuf::from(".local").join("prepared-26.3");
                let custom = raw
                    .get(i + 1)
                    .filter(|s| !s.starts_with("--"))
                    .map(PathBuf::from);
                match mc_sound_prepare::import_local_mc_sounds(
                    &resources,
                    custom.as_deref(),
                    |_copied, _skipped, _total, _detail| {},
                ) {
                    Ok((_, summary)) => {
                        println!("[MC Rust Studio] {summary}");
                        std::process::exit(0);
                    }
                    Err(err) => {
                        eprintln!("[MC Rust Studio] ERROR: {err}");
                        std::process::exit(1);
                    }
                }
            }
            "--mcp-bridge" => {
                mcp_bridge = true;
            }
            "--acp-port" => {
                let Some(val) = raw.get(i + 1) else {
                    eprintln!("[MC Rust Studio] ERROR: Missing value for --acp-port");
                    std::process::exit(1);
                };
                match val.parse::<u16>() {
                    Ok(p) => explicit_port = Some(p),
                    Err(_) => {
                        eprintln!("[MC Rust Studio] ERROR: Invalid --acp-port value `{val}`");
                        std::process::exit(1);
                    }
                }
                i += 1;
            }
            "--acp-call" => {
                let Some(method) = raw.get(i + 1) else {
                    eprintln!("[MC Rust Studio] ERROR: Missing <METHOD> for --acp-call");
                    std::process::exit(1);
                };
                let params_json = if let Some(next_arg) = raw.get(i + 2)
                    && !next_arg.starts_with("--")
                {
                    i += 2;
                    next_arg.clone()
                } else {
                    i += 1;
                    "{}".to_owned()
                };
                acp_call = Some((method.clone(), params_json));
            }
            _ => {}
        }
        i += 1;
    }

    if mcp_bridge {
        if let Err(err) = acp_bridge::run_mcp_stdio_bridge(explicit_port) {
            eprintln!("[MC Rust Studio] MCP bridge error: {err}");
            std::process::exit(1);
        }
        std::process::exit(0);
    }

    if let Some((method, params_json)) = acp_call {
        match acp_bridge::run_acp_cli_call(explicit_port, &method, &params_json) {
            Ok(json_out) => {
                println!("{json_out}");
                std::process::exit(0);
            }
            Err(err) => {
                eprintln!("[MC Rust Studio] ACP RPC error: {err}");
                std::process::exit(1);
            }
        }
    }
}

fn parse_cli_arguments() -> Result<(StudioLaunchConfig, Vec<OsString>, PathBuf), String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = StudioLaunchConfig::default();
    let mut horizon_args: Vec<OsString> = Vec::new();
    let mut resources_dir: Option<PathBuf> = None;
    let mut game_dir: Option<PathBuf> = None;
    let mut home_set = false;
    let mut auto_imported_mods = true;
    let mut explicit_dev_mods: Vec<PathBuf> = Vec::new();
    let mut distance_set = false;
    let mut size_set = false;

    let mut i = 0usize;
    while i < raw.len() {
        let arg = raw[i].as_str();
        let next_val = |idx: &mut usize, flag: &str| -> Result<String, String> {
            *idx += 1;
            raw.get(*idx)
                .cloned()
                .ok_or_else(|| format!("Missing value for {flag}"))
        };

        match arg {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--resources" => {
                let val = next_val(&mut i, "--resources")?;
                resources_dir = Some(PathBuf::from(&val));
                horizon_args.push(OsString::from("--resources"));
                horizon_args.push(OsString::from(val));
            }
            "--game-dir" => {
                let val = next_val(&mut i, "--game-dir")?;
                game_dir = Some(PathBuf::from(&val));
                horizon_args.push(OsString::from("--game-dir"));
                horizon_args.push(OsString::from(val));
            }
            "--home" => {
                let val = next_val(&mut i, "--home")?;
                home_set = true;
                horizon_args.push(OsString::from("--home"));
                horizon_args.push(OsString::from(val));
            }
            "--no-imported-mods" => {
                auto_imported_mods = false;
            }
            "--dev-mod" => {
                let val = next_val(&mut i, "--dev-mod")?;
                explicit_dev_mods.push(PathBuf::from(&val));
                horizon_args.push(OsString::from("--dev-mod"));
                horizon_args.push(OsString::from(val));
            }
            "--distance" | "--render-distance" => {
                let val = next_val(&mut i, arg)?;
                distance_set = true;
                horizon_args.push(OsString::from("--render-distance"));
                horizon_args.push(OsString::from(val));
            }
            "--width" | "--height" => {
                let val = next_val(&mut i, arg)?;
                size_set = true;
                horizon_args.push(OsString::from(arg));
                horizon_args.push(OsString::from(val));
            }
            "--world" => {
                cfg.world_name = Some(next_val(&mut i, "--world")?);
            }
            "--template" => {
                cfg.world_template = next_val(&mut i, "--template")?;
            }
            "--seed" => {
                let val = next_val(&mut i, "--seed")?;
                cfg.world_seed = seed_from_text(&val);
            }
            "--play-project" => {
                cfg.play_project_dir = Some(PathBuf::from(next_val(&mut i, "--play-project")?));
                cfg.start_in_play_mode = true;
            }
            "--showcase" => {
                let val = next_val(&mut i, "--showcase")?;
                cfg.showcase = Some(match val.trim().to_ascii_lowercase().as_str() {
                    "sandbox" | "animation" | "animation_sandbox" | "flat" => {
                        StudioShowcaseKind::AnimationSandbox
                    }
                    "narrative" | "story" | "narrative_adventure" => {
                        StudioShowcaseKind::NarrativeAdventure
                    }
                    "rpg" | "emerald" | "emerald_vale" | "emerald_vale_rpg" => {
                        StudioShowcaseKind::EmeraldValeRpg
                    }
                    "surfer" | "subway" | "minecraft_surfer" | "runner" => {
                        StudioShowcaseKind::MinecraftSurfer
                    }
                    "doom" | "doomcraft" | "fps" | "doomcraft_fps" | "e1m1" => {
                        StudioShowcaseKind::DoomcraftFps
                    }
                    "fishing" | "river" | "stardew" | "riverfront" | "riverfront_fishing" => {
                        StudioShowcaseKind::RiverfrontFishing
                    }
                    "sidescroller" | "mario" | "platformer" | "2d" | "emerald_kingdom"
                    | "sidescroller_2d" => StudioShowcaseKind::SideScroller2D,
                    "dungeons" | "minecraft_dungeons" | "arpg" | "diablo" | "creeper_woods" => {
                        StudioShowcaseKind::MinecraftDungeons
                    }
                    "survivors" | "mcbox_survivors" | "overworld_horde" | "megabonk" => {
                        StudioShowcaseKind::MinecraftSurvivors
                    }
                    "sims" | "blocksims" | "suburban" | "the_sims" | "blocksims_suburban" => {
                        StudioShowcaseKind::BlockSims
                    }
                    "wheelie" | "sky_balance" | "wheelie_sky_balance" | "wheel" => {
                        StudioShowcaseKind::WheelieSkyBalance
                    }
                    "cave_fall" | "sign_in_the_dark" | "cave" | "short" => {
                        StudioShowcaseKind::CaveFallShort
                    }
                    "pine_hollow" | "horror" | "forest_horror" | "attic" => {
                        StudioShowcaseKind::ForestHorror
                    }
                    other => {
                        return Err(format!(
                            "Unknown --showcase `{other}` (expected sandbox|narrative|sidescroller|surfer|doom|fishing|rpg|dungeons|survivors|sims|wheelie|cave_fall|pine_hollow)"
                        ));
                    }
                });
            }
            "--open-context-menu" => {
                cfg.open_context_menu_on_settle = true;
            }
            "--open-entity-library" => {
                cfg.open_entity_library_on_settle = true;
            }
            "--open-dialogue" => {
                cfg.open_dialogue_on_settle = true;
            }
            "--surfer-intro" => {
                cfg.surfer_capture_intro = true;
            }
            "--surfer-autoplay" => {
                let val = next_val(&mut i, "--surfer-autoplay")?;
                cfg.surfer_autoplay_frames = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --surfer-autoplay value `{val}`"))?;
            }
            "--surfer-bust" => {
                cfg.surfer_trigger_bust = true;
            }
            "--doom-autoplay" => {
                let val = next_val(&mut i, "--doom-autoplay")?;
                cfg.doom_autoplay_frames = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --doom-autoplay value `{val}`"))?;
            }
            "--doom-boss" => {
                cfg.doom_capture_boss = true;
            }
            "--fishing-intro" => {
                cfg.fishing_capture_intro = true;
            }
            "--fishing-reel" => {
                cfg.fishing_capture_reel = true;
            }
            "--fishing-catch" => {
                cfg.fishing_capture_catch = true;
            }
            "--open-dialogue-tree" => {
                cfg.open_dialogue_tree_on_settle = true;
            }
            "--open-video-export" => {
                cfg.open_video_export_on_settle = true;
            }
            "--open-command-palette" => {
                cfg.open_command_palette_on_settle = true;
            }
            "--open-world-hub" => {
                cfg.open_world_hub_on_settle = true;
            }
            "--workbench-category" | "--workbench-tab" => {
                let val = next_val(&mut i, arg)?;
                let norm = val.trim().to_ascii_lowercase();
                match norm.as_str() {
                    "blocks" | "decor" | "special" | "special_blocks" | "characters" | "mobs"
                    | "entities" | "equipment" | "armor" | "gear" | "items" | "weapons"
                    | "tools" | "schematics" | "structures" | "props" | "lights" | "particles"
                    | "cameras" | "audio" | "triggers" | "physics" => {
                        cfg.workbench_category = Some(norm);
                    }
                    other => {
                        return Err(format!(
                            "Unknown {arg} `{other}` (expected blocks|decor|characters|equipment|items|schematics|props|lights|particles|cameras|audio|triggers|physics)"
                        ));
                    }
                }
            }
            "--schematic-index" => {
                let val = next_val(&mut i, "--schematic-index")?;
                let idx = val
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --schematic-index value `{val}`"))?;
                cfg.schematic_index = Some(idx);
            }
            "--open-schematic-studio" => {
                cfg.open_schematic_studio_on_settle = true;
            }
            "--schematic-layer-mode" => {
                let val = next_val(&mut i, "--schematic-layer-mode")?;
                let mode = parse_schematic_layer_mode(&val).ok_or_else(|| {
                    format!(
                        "Unknown --schematic-layer-mode `{val}` (expected all|upto|single)"
                    )
                })?;
                cfg.schematic_layer_mode = Some(mode);
            }
            "--schematic-layer" => {
                let val = next_val(&mut i, "--schematic-layer")?;
                let layer = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --schematic-layer value `{val}`"))?;
                cfg.schematic_layer = Some(layer);
            }
            "--schematic-highlight" => {
                let val = next_val(&mut i, "--schematic-highlight")?;
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    return Err("Empty value for --schematic-highlight".to_owned());
                }
                cfg.schematic_highlight = Some(trimmed.to_owned());
            }
            "--schematic-all-layers" => {
                cfg.schematic_all_layers = true;
            }
            "--schematic-select-voxel" => {
                let val = next_val(&mut i, "--schematic-select-voxel")?;
                let voxel = parse_voxel_coord_u32(&val)
                    .map_err(|e| format!("Invalid --schematic-select-voxel: {e}"))?;
                cfg.schematic_select_voxel = Some(voxel);
            }
            "--schematic-subarea" => {
                let val = next_val(&mut i, "--schematic-subarea")?;
                let bounds = parse_voxel_subarea_u32(&val)
                    .map_err(|e| format!("Invalid --schematic-subarea: {e}"))?;
                cfg.schematic_subarea = Some(bounds);
            }
            "--load-vanilla-structure" => {
                let val = next_val(&mut i, "--load-vanilla-structure")?;
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    return Err("Empty value for --load-vanilla-structure".to_owned());
                }
                cfg.load_vanilla_structure = Some(trimmed.to_owned());
            }
            "--animate-mode" => {
                let val = next_val(&mut i, "--animate-mode")?;
                let mode = parse_animate_stage_mode(&val).ok_or_else(|| {
                    format!("Unknown --animate-mode `{val}` (expected scene|clip|moveset)")
                })?;
                cfg.animate_mode = Some(mode);
            }
            "--clip-id" => {
                let val = next_val(&mut i, "--clip-id")?;
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    return Err("Empty value for --clip-id".to_owned());
                }
                cfg.clip_id = Some(trimmed.to_owned());
            }
            "--clip-time" => {
                let val = next_val(&mut i, "--clip-time")?;
                let t = val
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid --clip-time value `{val}`"))?;
                if !t.is_finite() || t < 0.0 {
                    return Err(format!(
                        "Invalid --clip-time value `{val}` (expected finite seconds >= 0)"
                    ));
                }
                cfg.clip_time_s = Some(t);
            }
            "--clip-mob" => {
                let val = next_val(&mut i, "--clip-mob")?;
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    return Err("Empty value for --clip-mob".to_owned());
                }
                cfg.clip_mob_kind = Some(trimmed.to_owned());
            }
            "--moveset-demo-combo" => {
                cfg.moveset_demo_combo = true;
            }
            "--demo-nla-scene" => {
                cfg.demo_nla_scene = true;
            }
            "--phase2-verify-demo" => {
                cfg.phase2_verify_demo = true;
            }
            "--open-workbench-drawer" => {
                cfg.open_workbench_drawer_on_settle = true;
            }
            "--demo-bw-transition" => {
                cfg.demo_bw_transition = true;
            }
            "--demo-physics" => {
                cfg.demo_physics = true;
            }
            "--wheelie-preset" => {
                let val = next_val(&mut i, "--wheelie-preset")?;
                let trimmed = val.trim().to_ascii_lowercase();
                if trimmed.is_empty() {
                    return Err("Empty value for --wheelie-preset".to_owned());
                }
                cfg.wheelie_preset = Some(trimmed);
            }
            "--outliner-filter" => {
                cfg.outliner_filter = Some(next_val(&mut i, "--outliner-filter")?);
            }
            "--rpg-autoplay" => {
                cfg.rpg_autoplay = Some(next_val(&mut i, "--rpg-autoplay")?);
            }
            "--sidescroller-autoplay" => {
                let val = next_val(&mut i, "--sidescroller-autoplay")?;
                cfg.sidescroller_autoplay_frames = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --sidescroller-autoplay value `{val}`"))?;
            }
            "--dungeons-autoplay" => {
                let val = next_val(&mut i, "--dungeons-autoplay")?;
                cfg.dungeons_autoplay_frames = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --dungeons-autoplay value `{val}`"))?;
            }
            "--dungeons-inventory" => {
                cfg.dungeons_open_inventory_on_settle = true;
            }
            "--dungeons-hero-select" => {
                cfg.dungeons_open_hero_select_on_settle = true;
            }
            "--dungeons-hero" => {
                let val = next_val(&mut i, "--dungeons-hero")?;
                cfg.dungeons_hero_skin = Some(val);
            }
            "--dungeons-chest-demo" => {
                cfg.dungeons_chest_demo = true;
            }
            "--survivors-autoplay" => {
                let val = next_val(&mut i, "--survivors-autoplay")?;
                cfg.survivors_autoplay_frames = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --survivors-autoplay value `{val}`"))?;
            }
            "--survivors-levelup" => {
                cfg.survivors_open_levelup_on_settle = true;
            }
            "--survivors-chest" => {
                cfg.survivors_open_chest_on_settle = true;
            }
            "--survivors-warden" => {
                cfg.survivors_spawn_warden_on_settle = true;
            }
            "--sims-floor1" => {
                cfg.sims_floor1_demo = true;
            }
            "--sims-floor2" => {
                cfg.sims_floor2_demo = true;
            }
            "--sims-exterior" => {
                cfg.sims_exterior_demo = true;
            }
            "--sims-reading" => {
                cfg.sims_reading_demo = true;
            }
            "--sims-social" => {
                cfg.sims_social_demo = true;
            }
            "--sims-bed-exit" => {
                cfg.sims_bed_exit_demo = true;
            }
            "--horror-stage" => {
                cfg.horror_stage = Some(next_val(&mut i, "--horror-stage")?);
            }
            "--postfx" => {
                let val = next_val(&mut i, "--postfx")?;
                let preset = PostFxPreset::from_name(&val).ok_or_else(|| {
                    format!(
                        "Unknown --postfx preset `{val}` (expected clean|retro_crt|fisheye|vhs|ps1|gameboy|noir|cinema|moody|glitch|blur|censor)"
                    )
                })?;
                cfg.postfx_preset = Some(preset);
            }
            "--shader-pack" => {
                cfg.shader_pack = Some(PathBuf::from(next_val(&mut i, "--shader-pack")?));
            }
            "--acp-port" => {
                let val = next_val(&mut i, "--acp-port")?;
                cfg.acp_port = val
                    .parse::<u16>()
                    .map_err(|_| format!("Invalid --acp-port value `{val}`"))?;
            }
            "--seek-time" => {
                let val = next_val(&mut i, "--seek-time")?;
                let t = val
                    .parse::<f64>()
                    .map_err(|_| format!("Invalid --seek-time value `{val}`"))?;
                if !t.is_finite() || t < 0.0 {
                    return Err(format!(
                        "Invalid --seek-time value `{val}` (expected finite seconds >= 0)"
                    ));
                }
                cfg.seek_time_s = Some(t);
            }
            "--workspace" => {
                let val = next_val(&mut i, "--workspace")?;
                let ws = Workspace::from_cli(&val).or_else(|| {
                    match val.trim().to_ascii_lowercase().as_str() {
                        "world" => Some(Workspace::Build),
                        "animation" | "timeline" => Some(Workspace::Animate),
                        "nodes" | "story" => Some(Workspace::Logic),
                        "chat" | "ai" | "aichat" | "acp" | "spark" => Some(Workspace::AiChat),
                        _ => None,
                    }
                });
                cfg.workspace = Some(ws.ok_or_else(|| {
                    format!(
                        "Unknown workspace `{val}` (expected build|animate|logic|ui|game|playtest|chat)"
                    )
                })?);
            }
            "--layout" => {
                let val = next_val(&mut i, "--layout")?;
                cfg.layout = Some(match val.trim().to_ascii_lowercase().as_str() {
                    "single" | "1x" => ViewportLayoutPreset::Single,
                    "dual" | "director" | "dual_cam" => ViewportLayoutPreset::DualEditorAndDirector,
                    "top" | "ortho" | "top_3d" => ViewportLayoutPreset::DualEditorAndTopOrtho,
                    "quad" | "2x2" => ViewportLayoutPreset::QuadView,
                    other => {
                        return Err(format!(
                            "Unknown layout `{other}` (expected single|dual|top|quad)"
                        ));
                    }
                });
            }
            "--play" => {
                cfg.start_in_play_mode = true;
            }
            "--standalone" | "--game-window" => {
                cfg.standalone_mode = true;
                cfg.start_in_play_mode = true;
            }
            "--cinematics-fx" => {
                cfg.demo_cinematics = true;
            }
            "--smoke" => {
                cfg.smoke_mode = true;
            }
            "--ui-screenshot" => {
                let raw_path = PathBuf::from(next_val(&mut i, "--ui-screenshot")?);
                let resolved = if raw_path.is_absolute() {
                    raw_path
                } else {
                    std::env::current_dir()
                        .unwrap_or_default()
                        .join(raw_path)
                };
                cfg.ui_screenshot = Some(resolved);
            }
            "--screenshot-frames" => {
                let val = next_val(&mut i, "--screenshot-frames")?;
                cfg.screenshot_settle_frames = val
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --screenshot-frames value `{val}`"))?
                    .max(5);
            }
            other => {
                // Forward native Horizon flags (`--dev-mod`, `--dev-mods`, etc.) unchanged.
                horizon_args.push(OsString::from(other));
            }
        }
        i += 1;
    }

    let resolved_resources = resources_dir.unwrap_or_else(|| {
        let default_res = PathBuf::from(".local").join("prepared-26.3");
        horizon_args.push(OsString::from("--resources"));
        horizon_args.push(default_res.as_os_str().to_os_string());
        default_res
    });

    if game_dir.is_none() {
        let default_game_dir = PathBuf::from(".local").join("studio-worlds");
        let _ = std::fs::create_dir_all(&default_game_dir);
        horizon_args.push(OsString::from("--game-dir"));
        horizon_args.push(default_game_dir.as_os_str().to_os_string());
    }

    if !home_set {
        let default_home = PathBuf::from(".local").join("horizon-home");
        let _ = std::fs::create_dir_all(default_home.join("jars"));
        horizon_args.push(OsString::from("--home"));
        horizon_args.push(default_home.as_os_str().to_os_string());
    }

    if auto_imported_mods {
        let imported_root = PathBuf::from(".local").join("imported-mods");
        for dev_dir in studio_hmod::java_import::enabled_dev_mod_dirs(&imported_root) {
            let already_listed = explicit_dev_mods.iter().any(|p| p == &dev_dir);
            if !already_listed {
                horizon_args.push(OsString::from("--dev-mod"));
                horizon_args.push(dev_dir.into_os_string());
            }
        }
    }

    if !distance_set {
        horizon_args.push(OsString::from("--render-distance"));
        horizon_args.push(OsString::from("10"));
    }

    if !size_set {
        horizon_args.push(OsString::from("--width"));
        horizon_args.push(OsString::from("1600"));
        horizon_args.push(OsString::from("--height"));
        horizon_args.push(OsString::from("920"));
    }

    Ok((cfg, horizon_args, resolved_resources))
}

fn print_help() {
    println!(
        "MC Rust Studio V4 (Horizon-Native Minecraft 26.3 Engine)\n\
         \n\
         USAGE:\n\
           studio-engine [OPTIONS]\n\
         \n\
         STUDIO OPTIONS:\n\
           --resources <DIR>          Prepared Minecraft 26.3 assets dir (default: .local/prepared-26.3)\n\
           --game-dir <DIR>           Studio worlds directory (default: .local/studio-worlds)\n\
           --world <NAME>             Open or create a Minecraft 26.3 world project\n\
           --template <KIND>          overworld | flat | void | floating | skyisland\n\
           --seed <SEED>              Numeric or text world seed\n\
           --shader-pack <PATH>       Load an Iris/OptiFine shader pack (.zip or folder)\n\
           --workspace <NAME>         build | animate | logic | ui | game | playtest | chat\n\
           --layout <PRESET>          single | dual | top | quad\n\
           --play                     Boot directly into live Minecraft Play Mode (F5)\n\
           --standalone               Launch fullscreen Standalone Game Window (zero Studio Editor UI)\n\
           --play-project <WORLD_DIR> Run a standalone exported World Project in Play Mode\n\
           --showcase <NAME>          sandbox | narrative | sidescroller | surfer | doom | fishing | rpg | dungeons | survivors | sims | wheelie | cave_fall | pine_hollow\n\
           --seek-time <SECONDS>      Seek timeline to exact timestamp & bind Director camera on settle\n\
           --acp-port <PORT>          Localhost port for the live ACP/MCP Control Server (default: 47321)\n\
           --mcp-bridge               Run headless stdio MCP bridge forwarding to live Studio window\n\
           --acp-call <METHOD> [JSON] Execute one-shot JSON-RPC tool call against live Studio window\n\
           --dungeons-autoplay <N>    Run deterministic Minecraft Dungeons combat autoplay for N frames\n\
           --dungeons-inventory       Open the Minecraft Dungeons Gear Inventory (with 3D Hero preview) on settle\n\
           --dungeons-hero-select     Open the Minecraft Dungeons Hero Select screen (with 3D Hero preview) on settle\n\
           --survivors-autoplay <N>   Run deterministic MCBOX Survivors horde autoplay for N frames\n\
           --survivors-levelup        Trigger MCBOX Survivors 3-card Level-Up modal on settle\n\
           --survivors-chest          Open a nearby MCBOX Survivors treasure chest modal on settle\n\
           --survivors-warden         Spawn a Warden Champion boss fight in MCBOX Survivors on settle\n\
           --sims-floor1              Start BlockSims on Floor 1 Cutaway with Kitchen Fridge Pie Menu open\n\
           --sims-floor2              Start BlockSims on Floor 2 Cutaway with Steve walking upstairs\n\
           --sims-exterior            Start BlockSims showing Full House with Roof & suburban front yard\n\
           --sims-reading             Start BlockSims Floor 1 Cutaway close-mid hero shot with Steve reading a 3D book\n\
           --sims-social              Start BlockSims Floor 1 Cutaway close-mid Living Room shot with Steve & Alex chatting\n\
           --sims-bed-exit            Start BlockSims Floor 2 Cutaway close-mid Master Bedroom shot with Steve morning stretch\n\
           --wheelie-preset <STAGE>   Stage MCBOX Wheelie at a showcase spot (start|curve|discs|pendulums|victory)\n\
           --cinematics-fx            Enable Cinema 4D dynamic lights & 35mm PostFX preset\n\
           --open-command-palette     Open the Ctrl+K Command Palette once the world settles\n\
           --open-world-hub           Open the 3-tab Project & Showcase Hub once the world settles\n\
           --workbench-category <CAT> Select Creation Workbench category on settle (blocks|decor|characters|equipment|items|schematics|props|lights|particles|cameras|audio|triggers|physics; alias --workbench-tab)\n\
           --schematic-index <N>      Select schematic library index N at startup for GPU structure preview\n\
           --open-schematic-studio    Open & focus the dedicated Schematic & Blueprint Studio tab on settle\n\
           --schematic-layer-mode <M> Set Blueprint layer slicer mode on settle (all|upto|single)\n\
           --schematic-layer <Y>      Set active Blueprint Y-layer index (clamped to schematic height)\n\
           --schematic-highlight <ID> Highlight matching blocks in 3D Schematic Studio (e.g. oak_planks)\n\
           --schematic-all-layers     Open the All Layers floor overview modal inside Schematic Studio\n\
           --schematic-select-voxel <X,Y,Z> Select voxel (X,Y,Z) in Schematic Studio Block Inspector\n\
           --schematic-subarea <X0,Y0,Z0:X1,Y1,Z1> Select a 3D W×H×D sub-area in Schematic Studio\n\
           --load-vanilla-structure <Q> Load first matching MC 26.3 Vanilla structure by id/name substring\n\
           --animate-mode <MODE>      Switch to Animate workspace sub-mode (scene | clip | moveset)\n\
           --clip-id <ID>             Select animation clip ID in Clip Studio on settle\n\
           --clip-time <SECONDS>      Seek Clip Studio playhead to exact time (paused for inspection)\n\
           --clip-mob <KIND>          Preview a live posed MC 26.3 mob inside Clip Studio (e.g. minecraft:warden)\n\
           --moveset-demo-combo       Trigger deterministic 2-hit cancel-chained combo on Moveset Test Dummy\n\
           --demo-nla-scene           Stage 2 overlapping NLA strips (walk_cycle + UpperBody light_jab) in Scene mode\n\
           --phase2-verify-demo       Stage Phase 2 equipment, armor stand, painting, glow item frame & hand-parenting demo in-world\n\
           --open-workbench-drawer    Open the floating Shift+A Creation Workbench drawer on settle\n\
           --smoke                    Automated GPU boot + multi-viewport smoke verification\n\
           --ui-screenshot <PNG>      Capture full Studio GPU window to PNG and exit cleanly\n\
           --screenshot-frames <N>    Frames to settle in-world before screenshot (default: 90)\n\
           --dev-mod <DIR>            Load a Horizon API 0.2 .hmod dev folder natively\n\
           --import-java-mod <JAR>    Import a local Fabric/NeoForge .jar into .local/imported-mods/ ([[jar]] layer)\n\
           --no-imported-mods         Boot vanilla-only without auto-loading .local/imported-mods/"
    );
}

fn fatal_exit(message: &str) -> ! {
    eprintln!("[MC Rust Studio] ERROR:\n{message}");
    #[cfg(windows)]
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        eprintln!("\nPress Enter to close...");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    std::process::exit(1);
}
