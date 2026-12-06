# MC Rust Studio V4 — Horizon-Native Engine Architecture & Codebase Triage

> **Architectural Pivot Decision (Swarm Audit Synthesis):** Stop building a parallel Minecraft clone on top of `horizon-client-render`. Instead, run the **real `horizon-client` Minecraft 26.3 engine (MIT) in-process** at the center of a fresh **`studio-engine`** host, wrap it with `egui_dock` + native **Multi-Viewport (`WorldViews`)**, make **every Minecraft world a Studio Project**, and plug our already-built pure Studio libraries (Node Graph, Ink Narrative, Cinema 4D Lights/PostFX, Timeline/IK, Rhai, `.bbmodel`, `.hmod`) directly into Horizon's native engine hooks.

---

## 1. Core Findings from `vendor/horizon` Code-Level Audit

### 1.1 Real `horizon-client` Can Be Embedded In-Process (Zero Copy, Same `wgpu::Device`)
- Horizon's own splitscreen architecture (`vendor/horizon/crates/horizon-client/src/game/runtime/split/mod.rs`) already runs `Game` with `options.offscreen = true`, `split_window = true`, `options.paced_by_split = true`, and `renderer.paced_elsewhere = true`, rendering into an offscreen `wgpu::Texture` while a host compositor presents to the visible OS window on the **exact same `wgpu::Device`/`Queue`**.
- Our root `Cargo.toml` already aligns `wgpu = "=30.0.1"`, `winit = "0.30.13"`, `glam = "0.30"`, `egui = "0.38"`, `egui-wgpu = "0.38"`, `egui_dock = "0.23"`, and Horizon's patched `wgpu-hal`/`naga`/`libmimalloc-sys`.
- **No external process / IPC (`--control`) needed:** In-process embedding gives `0 ms` zero-copy GPU viewport textures, direct access to `Depth32Float`, `120+ FPS` 3D gizmos, seamless **Editor Mode ↔ Real Minecraft Play Mode (`F5`)** input routing, and real world pausing (`Integrated::set_paused(true)` freezes physics/AI while `Integrated::call` still allows live block/entity editing!).

### 1.2 Native Single-Device Multi-Viewport (`WorldViews`) Already Exists in Horizon
- `horizon-client-render` already implements `WorldViews` (`render_views.rs`, `gfx/world_views.rs`, `gfx/view_sections.rs`): up to **8 simultaneous cameras per frame** (`4 × 4096 × 4096` pixel budget) sharing the **exact same GPU chunk arena & entity buffers** with **zero chunk VRAM duplication**.
- **Strategy:**
  - **Primary `Renderer` pass** → Active / Hero Viewport (or Director Camera during cinematic preview/FFmpeg export) with 100% Iris/OptiFine shader packs, shadows, TAA, water reflections, and OIT.
  - **Auxiliary `WorldView`s** → 1–3 simultaneous secondary viewports (Director PiP, Bird's-Eye Perspective, Top/Side/Front Orthographic Editor views) with per-viewport 3D gizmos & PostFX via `world_view_drawn`.

### 1.3 NeoForge-Class In-Process Hooks Already Exist (Zero WASM Required)
Inside `horizon_client::entry::start`, our host binary can register a native Rust `impl mod_api::Hooks` via `mod_api::__private::install(...)` plus raw `wgpu` callbacks via `render_slots::install(...)`:
- **Camera & Modes:** `Hooks::camera_pose`, `Hooks::compute_fov`, `Hooks::render_hand`, `Hooks::movement_input`, `ClientHost::set_camera_type`, `HudMode::AllHidden`.
- **World & Bulk Sculpting:** `LevelRef::set_block` (auto-updates real lighting, fluids, redstone, remesh, `.mca` saves) and `ServerHost::edit_blocks` (up to **1,048,576 blocks/call** returning tracked `(pos, old, new)` deltas for Studio Undo/Redo!).
- **Real Entities & NPCs:** `LevelRef::spawn_mob`, `ServerHost::summon`, `EntityRef::{teleport_to, set_rotation, set_custom_name, set_glowing}`, `MobRef::{move_to, move_to_path, look_at, set_ai_paused, add_goal}`, `Hooks::entity_interact` (cancellable to launch Ink dialogues instead of villager trade UI!).
- **Live Game Events → Node Graph / Ink / Rhai:** `Hooks::break_block`, `entity_place`, `use_item`, `living_damage_pre`, `player_died`, `level_tick_post`, `server_tick`, `PlayerRef::{inventory_items, give_stack, set_game_mode}`, `LevelRef::{set_clock_time, set_weather, set_game_rule}`, `EntityRef::run_command`.
- **UI & HUD Overrides:** All 15 vanilla HUD layers are individually cancellable via `Hooks::gui_layer_pre` (`minecraft:crosshair`, `minecraft:hotbar`, `minecraft:player_health`, `minecraft:boss_overlay`, `minecraft:chat`, etc.); `Hooks::gui_render_post` + `ClientHost::project([x, y, z])` render world-space speech bubbles, Title Cards, Quest Trackers, and custom menus even when vanilla HUD is hidden.
- **Cinematics, Lights, Occlusion & Recording:** Async `SectionOcclusionGraph` automatically follows overridden Studio cameras; `Frame::colored_lights` + `Frame::additive` (volumetric cones) + `Frame::debug_lines` / `world_primitives` (3D gizmos); `render_slots::{world_drawn, hand_drawn}` runs our WGSL `PostFxPass`; and Horizon's built-in `.mcpr` packet recorder (`start_studio_recording` / `ReplayDriver`) records 100% of real Minecraft gameplay natively!

### 1.4 Minimal Surgical Patch Boundary in `vendor/horizon` (MIT)
To keep incremental Studio builds fast (**~3–8 seconds** without recompiling `horizon-client`), we freeze one small, clean ~280–350 LOC hook layer in `vendor/horizon`:
1. **`horizon-client-render` (~110 LOC):**
   - Optional orthographic projection (`ortho_half_height`) on `WorldView` + `Renderer::world_view_color(id)` accessor + optional particles/clouds/debug_lines in secondary `WorldView`s.
   - Camera `roll` support on main `Frame` (`camera::view_matrix_rolled`).
   - `post_hud_drawn` slot in `render_slots` (for compositing `egui_dock` cleanly).
2. **`horizon-client` (~200 LOC):**
   - `StudioHost` trait + `StudioGameBridge` (`src/studio_host.rs`) exposing `on_init`, `on_window_event`, `on_device_event`, `on_pre_frame`, `on_post_render` on the single `winit` event loop.
   - `StudioCameraOverride` (cleanly decoupling free/director camera from `.mcpr` replay state) and relaxed dynamic colored light cap for Cinema 4D scene lights.

### 1.5 Every World = A Studio Project (All 5 Templates Native in Horizon)
```text
saves/<ProjectName>/
├── level.dat / session.lock / icon.png
├── data/minecraft/world_gen_settings.dat
├── dimensions/minecraft/overworld/region/*.mca
└── studio/                       # Co-located MC Rust Studio project data (100% vanilla-safe)
    ├── project.mcstudio.json     # Timelines, cameras, actors, extensions
    ├── logic.json / story.ink    # Visual Node Graph & NarrativeCraft scripts
    ├── cinematics.json           # Cinema 4D lights, atmosphere, lenses, PostFX
    ├── ui_overrides.json         # Custom HUD / Main Menu / Speech Bubble configs
    └── scripts/                  # Rhai scripts & .bbmodel assets
```
All 5 starter world templates work natively through Horizon's `write_world_gen_settings_with` + `Game::open_world`:
1. **Vanilla Overworld** (`WorldPreset::Normal`, plus `LargeBiomes` / `Amplified`)
2. **Superflat** (`WorldPreset::Flat` + custom layers & biome)
3. **Empty Void** (`WorldPreset::Flat` with `layers: []` + optional single starter block at `(0, 64, 0)` or vanilla `the_void` 33×33 platform)
4. **Floating Islands** (both native `minecraft:floating_islands` noise settings AND single Studio Sky-Island stamped in Void)
5. **Import Existing `.mca` / World Save** (auto-upgraded by Horizon's DataFixers)

---

## 2. Ruthless Codebase Triage (80 `.rs` Files, 58,367 LOC)

| Bucket | Files | Exact LOC | Share | What Goes Here |
|---|---:|---:|---:|---|
| **KEEP (100% Reuse)** | 30 | **19,367** | **33.2%** | `studio-logic` (Node Graph + Ink), `studio-cinematics` (C4D Lights/Lenses/PostFX) + `postfx_pass.rs` WGSL, `studio-timeline`, `studio-hmod`, `studio-scripting`, `studio-rigging` (`.bbmodel` + 2-Bone IK + 64×64 skin UVs), `studio-world::catalog_panel`, `block_catalog_bridge.rs`, `studio-editor` workbench panels (Dope Sheet, Graph Editor, Pose Library, 3D Gizmos, Camera Inspector, Audio Waveform) |
| **REFACTOR / ADAPT** | 27 | **18,412 → ~15k** | **31.5%** | `studio-editor` (`StudioTab::Viewport(ViewportId)` multi-viewport dock, strip fake play loop), `studio-world::scenes` (World-as-Project templates), slimmed `studio-gameplay` → `studio-overrides` (Custom UI/HUD, non-vanilla camera/input paradigms, gamerule/attribute bindings, narrative NPC waypoints), `studio-horizon-1to1` → seed for new `studio-engine` |
| **DELETE / RETIRE** | 23 | **20,588 (+ ~3k internal)** | **40.4%** | All duplicate Minecraft clones: `studio-gameplay/{mining,mobs,crafting,physics,inventory,stats,panels/inventory_screen,panels/hud}.rs`, `studio-world/src/procgen.rs` + hardcoded fallback catalog, `studio-editor/src/{main,viewport_renderer}.rs`, fake 16×16 mob/item atlas in `skin.rs`, and `crates/studio-horizon` (retire after extracting `postfx_pass.rs`, `block_catalog_bridge.rs`, `standalone_export.rs`, FFmpeg encoder & 3D overlay builders) |

---

## 3. Recommended Phased Execution Roadmap (Path 1: Fresh `studio-engine` Host + Reused Pure Studio Crates)

1. **Phase 0 — Quarantine, Salvage & Cleanup:** Extract `postfx_pass.rs`, `block_catalog_bridge.rs`, `standalone_export.rs`, FFmpeg & 3D gizmo/cone builders; remove the ~23.6k LOC of fake-Minecraft clones so the workspace is razor-clean.
2. **Phase 1 — Horizon-Native `studio-engine` Core + World-as-Project:** Add the surgical ~300 LOC `StudioHost` + `WorldViews` patch in `vendor/horizon`; build `crates/studio-engine` running real `horizon-client` inside `egui_dock` with all 5 World Project templates (Overworld, Superflat, Void, Floating Island, `.mca`) and instant **Editor Mode ↔ Real Minecraft Play Mode (`F5`)**.
3. **Phase 2 — Multi-Viewport Docking & Creative Bird's-Eye Editing:** Upgrade `studio-editor` to `StudioTab::Viewport(ViewportId)` (Single / Dual / Quad / Director PiP layouts) backed by Horizon's `WorldViews` (Perspective + Orthographic Top/Side views) + live Axiom-style creative sculpting (Sphere Brush, Box Fill, Paint, Eyedropper, Undo/Redo) through `ServerHost::edit_blocks`.
4. **Phase 3 — Cinematics, Dynamic Lights, Occlusion/PostFX, Custom Rigs & Replay Timeline:** Wire `studio-cinematics` lights/cones/lenses + WGSL `PostFxPass`, `studio-timeline` + `.bbmodel` rigs/IK, Horizon's `.mcpr` native recorder + Flashback keyframe baking, and FFmpeg MP4 export.
5. **Phase 4 — Live Node Graph, Ink Narrative, Rhai Scripting & Custom UI/HUD Over Real Minecraft:** Connect `studio-logic` + `studio-scripting` + `studio-overrides` directly to Horizon's `mod_api::Hooks` (real block/entity/interact/damage/tick events, real mob/NPC steering, selective cancellation of vanilla HUD layers + custom Menus/Dialogues/Speech Bubbles).
6. **Phase 5 — Dual Export & Showcase Migration:** Export projects as standalone Horizon-powered experiences or native Horizon API 0.2 `.hmod` mods (`--dev-mod`), and migrate the 3 showcase experiences into genuine World Projects.
