//! MC Rust Studio V4 — Unified Horizon-Native Minecraft 26.3 Game & Animation Engine.
//!
//! Embeds the real `horizon-client` Minecraft 26.3 engine in-process inside an `egui_dock 0.23`
//! Multi-Viewport IDE sharing a single `winit 0.30.13` window and `wgpu 30.0.1` device/queue,
//! with zero duplicate Minecraft clones and zero Mojang assets bundled in the repository.

#![forbid(unsafe_code)]

mod audio_engine;
mod block_catalog_bridge;
mod ffmpeg_export;
mod hooks;
mod host;
mod overlay_geometry;
mod postfx_pass;
mod standalone_export;
mod world_project;

use crate::hooks::{StudioHooks, new_event_queue};
use crate::host::{McRustStudioHost, StudioLaunchConfig};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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

    horizon_engine_slots::install_seal(mod_points::__private::seal)
        .expect("engine seal provider must be installed once before startup");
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
        move |_native, _launch| {
            // Install our in-process `mod_api::Hooks` listener so real Minecraft 26.3
            // break_block / entity_place / entity_interact events stream live to Studio Logic/Rhai.
            let mods: mod_api::Mods = Arc::from([mod_api::ModEntry::new(
                "mc_rust_studio",
                Box::new(StudioHooks::new(hooks_queue)),
            )]);
            mod_api::__private::install(mods);
            (vec!["mc_rust_studio"], ())
        },
        horizon_client::entry::CodeRuntime {
            initialize: |_| {},
            refusal: |_| None,
            startup_refused: |_| false,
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

fn parse_cli_arguments() -> Result<(StudioLaunchConfig, Vec<OsString>, PathBuf), String> {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = StudioLaunchConfig::default();
    let mut horizon_args: Vec<OsString> = Vec::new();
    let mut resources_dir: Option<PathBuf> = None;
    let mut game_dir: Option<PathBuf> = None;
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
                    other => {
                        return Err(format!(
                            "Unknown --showcase `{other}` (expected sandbox|narrative|sidescroller|surfer|doom|fishing|rpg)"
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
            "--demo-bw-transition" => {
                cfg.demo_bw_transition = true;
            }
            "--demo-physics" => {
                cfg.demo_physics = true;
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
            "--workspace" => {
                let val = next_val(&mut i, "--workspace")?;
                cfg.workspace = Some(match val.trim().to_ascii_lowercase().as_str() {
                    "build" | "world" => Workspace::Build,
                    "animate" | "animation" | "timeline" => Workspace::Animate,
                    "logic" | "nodes" | "story" => Workspace::Logic,
                    "play" | "playtest" => Workspace::Playtest,
                    "game" | "rpg" | "gamedata" => Workspace::Game,
                    other => {
                        return Err(format!(
                            "Unknown workspace `{other}` (expected build|animate|logic|game|playtest)"
                        ));
                    }
                });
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
                cfg.ui_screenshot = Some(PathBuf::from(next_val(&mut i, "--ui-screenshot")?));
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
           --workspace <NAME>         build | animate | logic | game | playtest\n\
           --layout <PRESET>          single | dual | top | quad\n\
           --play                     Boot directly into live Minecraft Play Mode (F5)\n\
           --standalone               Launch fullscreen Standalone Game Window (zero Studio Editor UI)\n\
           --play-project <WORLD_DIR> Run a standalone exported World Project in Play Mode\n\
           --cinematics-fx            Enable Cinema 4D dynamic lights & 35mm PostFX preset\n\
           --open-command-palette     Open the Ctrl+K Command Palette once the world settles\n\
           --open-world-hub           Open the 3-tab Project & Showcase Hub once the world settles\n\
           --smoke                    Automated GPU boot + multi-viewport smoke verification\n\
           --ui-screenshot <PNG>      Capture full Studio GPU window to PNG and exit cleanly\n\
           --screenshot-frames <N>    Frames to settle in-world before screenshot (default: 90)\n\
           --dev-mod <DIR>            Load a Horizon API 0.2 .hmod dev folder natively"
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
