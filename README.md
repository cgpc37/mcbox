<p align="center">
  <img src="assets/branding/mcbox_banner.svg" alt="MCBOX — Open-Source Real-Time Voxel Animation, Cinematics & Game Studio in Rust" width="100%" />
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-10b981.svg?style=flat-square" alt="License: MIT" /></a>
  <img src="https://img.shields.io/badge/Rust-Edition%202024-ea580c.svg?style=flat-square&logo=rust" alt="Rust Edition 2024" />
  <img src="https://img.shields.io/badge/Renderer-wgpu%20%2B%20Horizon-38bdf8.svg?style=flat-square" alt="wgpu + Horizon" />
  <img src="https://img.shields.io/badge/UI-egui__dock%200.23-6366f1.svg?style=flat-square" alt="egui_dock" />
  <img src="https://img.shields.io/badge/AI%20Bridge-ACP%20%2F%20MCP%20(37%20tools)-a78bfa.svg?style=flat-square" alt="ACP / MCP 37 Tools" />
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-475569.svg?style=flat-square" alt="Windows x64" />
</p>

<p align="center">
  <a href="#built-with-mcbox--live-showcase-gallery">Showcase Gallery</a> ·
  <a href="#key-features">Features</a> ·
  <a href="#workspace-architecture">Architecture</a> ·
  <a href="#getting-started">Getting Started</a> ·
  <a href="#controls--shortcuts">Controls</a> ·
  <a href="#live-acp--mcp-ai-integration">ACP / MCP AI</a> ·
  <a href="#legal-minecraft-assets--third-party-mod-policy">Legal &amp; License</a>
</p>

---

**MCBOX** is an open-source, GPU-native **voxel animation, cinematics, world-building, and interactive game studio** written in **Rust**. It embeds the real-time [Horizon](https://github.com/horizon-rust/horizon) Minecraft 26.3 engine directly in-process inside a Blender-inspired `egui_dock` multi-viewport IDE sharing a single `winit` window and `wgpu` device — delivering 120+ FPS editing, instant **Play-in-Editor (`F5`)**, articulated **Blockbench `.bbmodel`** rigging, and a live **37-tool ACP/MCP JSON-RPC bridge** for AI-assisted scene creation.

> **Legal & Clean-Room Notice:** MCBOX is an independent open-source project. **NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.** Zero Mojang code/assets and zero third-party mod `.jar`s/code/assets are ever bundled in this repository — see [Legal, Minecraft Assets & Third-Party Mod Policy](#legal-minecraft-assets--third-party-mod-policy).

---

## Built with MCBOX — Live Showcase Gallery

Every screenshot below was captured **live in-engine at 120 FPS** on Horizon (`wgpu`/Vulkan) inside MCBOX — showcasing custom gameplay runtimes, per-pixel GPU `.bbmodel` textures, articulated 64×64 characters, WGSL PostFX, and custom reactive HUDs:

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/media/showcase_wheelie.jpg"><img src="docs/media/showcase_wheelie.jpg" alt="MCBOX Wheelie — Sky Balance" width="100%" /></a>
      <br />
      <strong>MCBOX Wheelie — Sky Balance</strong> (<code>--showcase wheelie --standalone</code>)<br />
      <sub>Inverted-pendulum wheel-balance physics above volumetric clouds with curved bridges, counter-rotating turntable discs, swinging oak barrel-log pendulums, per-pixel <code>.bbmodel</code> wheel, and curved balance HUD.</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/media/showcase_blocksims.jpg"><img src="docs/media/showcase_blocksims.jpg" alt="BlockSims — Suburban Life" width="100%" /></a>
      <br />
      <strong>BlockSims — Suburban Life</strong> (<code>--showcase sims --standalone</code>)<br />
      <sub>2-story suburban life-sim with free isometric camera, dynamic 1F/2F/Roof cutaway walls, 48 per-pixel <code>.bbmodel</code> furniture props, live 3D HUD character busts, A* collision pathing, and 2-Sim social interactions.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="docs/media/showcase_survivors.jpg"><img src="docs/media/showcase_survivors.jpg" alt="MCBOX Survivors — Overworld Horde" width="100%" /></a>
      <br />
      <strong>MCBOX Survivors — Overworld Horde</strong> (<code>--showcase survivors --standalone</code>)<br />
      <sub>Wave-survival incremental roguelite featuring 10 auto-weapons, Wind Charge Mace air-slams, reactive 3-card Level-Up drafts, treasure chests, pixel-art minimap, and Warden Champion boss fights.</sub>
    </td>
    <td width="50%" valign="top">
      <a href="docs/media/showcase_pine_hollow.jpg"><img src="docs/media/showcase_pine_hollow.jpg" alt="Pine Hollow — First-Person Forest Horror" width="100%" /></a>
      <br />
      <strong>Pine Hollow — Forest Horror</strong> (<code>--showcase pine_hollow --standalone</code>)<br />
      <sub>First-person psychological horror adventure set in a 2-story woodland house &amp; attic with custom Blockbench car/boxes/furniture props, 1st-person carry viewmodels, tactical flashlight, and dynamic PostFX.</sub>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center" valign="top">
      <a href="docs/media/showcase_tunnel_horror.jpg"><img src="docs/media/showcase_tunnel_horror.jpg" alt="Túnel Km. 14 — Cinta #04 Found-Footage POV Horror" width="76%" /></a>
      <br />
      <strong>Túnel Km. 14 — Cinta #04 (Found-Footage POV Horror)</strong><br />
      <sub>1st-person VHS found-footage experience built with MCBOX's live ACP/MCP AI bridge, directional GPU Tactical Flashlight viewmodel, dynamic colored beacons, custom WGSL VHS/CRT PostFX, and locked POV reveal sequences.</sub>
    </td>
  </tr>
</table>

---

## Key Features

### Multi-Viewport Real-Time GPU IDE
- **7 Blender-style Workspaces** (`Build`, `Animate`, `Logic`, `UI`, `Game`, `Playtest`, `AI Chat`) with remembered dock layouts.
- **Zero-Copy Multi-Viewport Rendering** supporting `Single`, `Dual`, `Top + 3D`, and `Quad` camera views (Perspective, Director Cam, Live Player, Top/Front/Right Orthographic).
- **Smart Context-Aware Auto-Snap** for placing props, lights, entities, 3D Minecraft items, paintings, and schematics directly onto real block surfaces.

### Animation, Clip Studio, Movesets & Blockbench `.bbmodel`
- **Continuous-Time Keyframe Sequencer** (`60/120+ FPS`, `Constant` / `Linear` / `SmoothStep` / `Catmull-Rom` / `Bezier` F-curves, Dope Sheet, Graph Editor, Onion Skinning, and Dynamic Parenting).
- **Isolated GPU Clip Studio & NLA Override** with native Blockbench `.bbmodel` animation import and reusable clip libraries.
- **Fighting Moveset Kit & Test Dummy** with frame-accurate hitbox windows, combo edges, and real authoritative combat hits in Play Mode.
- **Articulated Blockbench `.bbmodel` Support** with embedded PNG per-face shading, emissive glow parts, and full per-bone TRS animation (`position`, `rotation_deg`, non-uniform `scale`).

### Schematic & Blueprint Studio
- **Isolated 3D GPU Blueprint Stage** with live horizontal/vertical layer slicer, material highlighter, BlockState inspector, and sub-area editing.
- **Real GPU Minecraft 26.3 Structure Previews** and a lazy browser indexing vanilla `.nbt` structures alongside Global & Project schematic libraries.

### Cinematics, Lighting, PostFX & Audio
- **Dynamic Volumetric Spotlights, Point Lights & Particle Emitters** plus a real-time directional GPU **Tactical Flashlight** (`[T]`) with native first-person held viewmodel rendering.
- **Real-Time WGSL PostFX Stack** (`Clean`, `Cinema`, `Noir`, `VHS / Found Footage`, `Retro CRT`, custom live-editable WGSL shaders) and offline **FFmpeg MP4** video + stereo audio mixdown export.
- **Multi-Track Audio Sequencer** (`SFX`, `Dialogue`, `Music`, `Ambience`) with Symphonia decoding (`.wav`, `.ogg`, `.mp3`, `.flac`) and a legal local Minecraft sound importer.

### Interactive Logic, Narrative & Play Mode (`F5`)
- **Visual Node Logic Graph**, **Twine-style Branching Dialogue Trees**, spatial **Trigger Volumes**, **Embedded Rhai Scripting**, and **1st-Person POV Found-Footage Runtime** (locked in-POV reveals, procedural VHS static transitions, and endings).
- **Instant Play-in-Editor (`F5`)** with non-destructive session journaling (world edits revert automatically on stop) plus **Standalone Export**.
- **Java Mod Importer & Horizon WASM Scaffold** (`studio-hmod`) for clean-room runtime compatibility with user-supplied Java mod `.jar`s downloaded from their official sources (zero third-party mod code or assets redistributed).

### Live ACP & MCP AI Co-Creation Bridge
- Built-in localhost **HTTP/1.1 + NDJSON JSON-RPC 2.0 server** (`127.0.0.1:47321`, discovery file `.local/studio_acp.json`) exposing **37 creator tools** to external AI agents (Claude Code, Codex, Antigravity, Gemini CLI, or custom scripts) plus a standard **MCP stdio bridge** (`--mcp-bridge`) and one-shot CLI (`--acp-call`).

---

## Workspace Architecture

MCBOX is structured as a modular **11-crate Rust workspace** (`edition = "2024"`, `#![forbid(unsafe_code)]` across core crates):

| Crate | Responsibility |
| :--- | :--- |
| [`studio-engine`](crates/studio-engine) | Main binary host embedding `horizon-client`, `wgpu`/`winit` loop, live ACP/MCP control server, GPU preview passes, audio & FFmpeg export |
| [`studio-editor`](crates/studio-editor) | `egui_dock` IDE workspaces, 3D viewport overlays, Outliner, Inspector, Dope Sheet, Graph Editor, Clip Studio, Schematic Studio & Entity Library |
| [`studio-timeline`](crates/studio-timeline) | Continuous-time keyframe channels, Bezier F-curves, NLA clips, fighting movesets, parenting constraints, camera tracks & audio lanes |
| [`studio-rigging`](crates/studio-rigging) | Humanoid skeletal rigs, 2-bone IK solver, Blockbench `.bbmodel` parser, embedded PNG atlas extraction & per-bone TRS evaluation |
| [`studio-world`](crates/studio-world) | World project manager, voxel block catalog, `.nbt` / `.mcschem` schematic loader & Minecraft 26.3 vanilla structure scanner |
| [`studio-cinematics`](crates/studio-cinematics) | Dynamic lighting rig, particle emitters, camera lens presets, PostFX stack & time-of-day transitions |
| [`studio-gameplay`](crates/studio-gameplay) | Game rules, NPC AI & spatial triggers, Play Mode overrides, RPG systems, custom HUDs & showcase runtimes |
| [`studio-logic`](crates/studio-logic) | Visual node-graph editor/runtime, Twine-style dialogue trees, event signal bus & blackboard state |
| [`studio-scripting`](crates/studio-scripting) | Sandboxed embedded Rhai scripting runtime for live trigger and gameplay scripting |
| [`studio-hmod`](crates/studio-hmod) | Java mod `.jar` analyzer/importer, declarative block behavior rules, appliance overlays & Horizon WASM mod scaffolder |
| [`studio-ui-kit`](crates/studio-ui-kit) | Shared dark/light theme tokens, reusable widgets & studio typography helpers |

Additional deep-dive architecture documents are available in [`docs/`](docs/):
- [V4 Horizon-Native Studio Architecture](docs/v4-horizon-native-studio-architecture.md)
- [Horizon 1:1 & Modding Architecture](docs/horizon-1to1-and-modding-architecture.md)
- [Extended V2 Architecture](docs/extended-v2-architecture.md)

---

## Getting Started

### Prerequisites

- **OS:** Windows 10 / 11 (x64) with a **Vulkan** or **DirectX 12** capable GPU.
- **Rust:** Stable Rust toolchain (`1.95+` / Edition 2024) with the **Visual Studio C++ Build Tools (MSVC)** workload.
- **Git (with submodules):** Required to fetch the companion [`cgpc37/mcbox-horizon`](https://github.com/cgpc37/mcbox-horizon) engine submodule at `vendor/horizon/`.
- **Legally Owned Minecraft 26.3 Client Assets:** MCBOX never redistributes Mojang code or assets. Point `--resources` to your locally prepared Minecraft 26.3 assets folder extracted from your own legal Minecraft installation (default path: `.local/prepared-26.3/`).
- **Third-Party Mods (Optional):** If you use MCBOX's mod compatibility tools, you must download the original base mod `.jar` legally from its official source (Modrinth, CurseForge, or the author's official release) and import it locally.
- **Optional:** `ffmpeg` on `PATH` for offline `.mp4` video export.

### Clone & Build

```bash
# 1. Clone MCBOX together with the companion mcbox-horizon submodule
git clone --recursive https://github.com/cgpc37/mcbox.git
cd mcbox

# (If you already cloned without --recursive, initialize the submodule with:)
# git submodule update --init --recursive

# 2. Build with the optimized incremental `fast` profile (recommended)
cargo build --profile fast --ignore-rust-version -p studio-engine --bin studio-engine
```

> **Why `--ignore-rust-version`?** A transitive dev-dependency (`wasmtime`) may declare a newer MSRV than stable `1.95`/`1.96`; passing `--ignore-rust-version` ensures smooth compilation on current stable toolchains.
>
> **Why `--profile fast`?** It compiles with optimizations enabled and minimal debug info (`debug = 0`), delivering 120+ FPS performance and ~1-minute incremental rebuilds without generating tens of gigabytes in `target/debug/`.

### Run

Double-click [`Launch_MCBOX.bat`](Launch_MCBOX.bat), or launch from your terminal:

```bash
# Default launch (reads prepared assets from .local/prepared-26.3)
./target/fast/studio-engine.exe

# Custom prepared Minecraft 26.3 resources path
./target/fast/studio-engine.exe --resources "C:/path/to/prepared-26.3"

# Import legal local Minecraft sound assets for the audio sequencer
./target/fast/studio-engine.exe --import-mc-sounds
```

---

## Controls & Shortcuts

| Context | Input | Action |
| :--- | :--- | :--- |
| **3D Viewport (Editor)** | `RMB` drag / `MMB` drag | Orbit camera / Pan |
| **3D Viewport (Editor)** | `RMB` + `W A S D Q E` | Free-fly navigation |
| **3D Viewport (Editor)** | `RMB` click (no drag) | Context menu (*Insert at surface*) |
| **3D Viewport (Editor)** | `Shift + A` | Open Creation Workbench drawer |
| **Gizmos & Framing** | `W` / `E` / `R` · `F` | Translate / Rotate / Scale · Focus selected |
| **Timeline** | `Space` · `I` | Play / Pause sequence · Insert keyframe |
| **Play Mode** | `F5` / `Shift + F5` | Enter / Exit live Play-in-Editor |
| **Play Mode (Horror / POV)** | `T` · `E` · `R` | Toggle GPU Flashlight · Interact · Restart tape |
| **Play Mode (Movesets)** | `J` / `K` / `L` · `G` · `U` | Light / Heavy / Special attack · Guard · Dodge |
| **Global** | `Ctrl + K` · `Ctrl + Z/Y` | Command Palette · Universal Undo / Redo |

---

## Live ACP & MCP AI Integration

While MCBOX is running, it automatically starts a local JSON-RPC 2.0 / HTTP control bridge on **`127.0.0.1:47321`** (writing its active port and PID to `.local/studio_acp.json`).

### 1. Connect any MCP-compatible AI Agent (Stdio)

Register MCBOX as an MCP server in your AI client:

```json
{
  "mcpServers": {
    "mcbox": {
      "command": "C:/path/to/mcbox/target/fast/studio-engine.exe",
      "args": ["--mcp-bridge"]
    }
  }
}
```

### 2. Call Studio Tools Directly via CLI or HTTP

```bash
# Check live health & inspect all 37 tools
curl http://127.0.0.1:47321/health

# One-shot CLI RPC invocation
./target/fast/studio-engine.exe --acp-call studio.get_state "{}"

# Place a Blockbench .bbmodel live in the running 3D viewport
./target/fast/studio-engine.exe --acp-call studio.import_bbmodel "{\"path\":\"assets/branding/bbmodel/mcbox_logo_grass_grid.bbmodel\",\"position\":[0,64,0]}"
```

Available tool categories across the **37 ACP/MCP tools**:
- **World & Schematics:** `studio.create_world`, `studio.set_blocks`, `studio.fill_box`, `studio.list_schematics`, `studio.capture_schematic`, `studio.paste_schematic`
- **Models, Actors & Animation:** `studio.import_bbmodel`, `studio.keyframe_bbmodel`, `studio.spawn_actor`, `studio.keyframe_actor`, `studio.keyframe_camera`, `studio.spawn_entity`
- **Atmosphere & Audio:** `studio.set_environment`, `studio.add_light`, `studio.add_particle_emitter`, `studio.list_sounds`, `studio.add_audio_clip`, `studio.override_sfx`
- **Gameplay & Narrative:** `studio.add_trigger`, `studio.add_dialogue`, `studio.configure_gameplay`, `studio.add_timeline_event`, `studio.playback`, `studio.save_project`
- **Inspection & Mods:** `studio.get_state`, `studio.capture_viewport`, `studio.post_chat_update`, `studio.import_java_mod`, `studio.attach_mod_behavior`, `studio.scaffold_wasm_mod`

---

## Repository Structure

```text
mcbox/
├── assets/
│   ├── icon.svg                    # Official MCBOX vector emblem
│   ├── favicon.svg / favicon.ico   # Crisp 16–256px browser & Windows favicons
│   ├── branding/                   # README banner, social preview & 3D .bbmodel emblem
│   └── models/                     # Original Blockbench (.bbmodel) props & horror assets
├── crates/                         # 11-crate Rust workspace (studio-*)
├── docs/                           # Architecture & design specifications
├── examples/experiences/           # Sample narrative & scene configurations
├── vendor/horizon/                 # Git submodule -> cgpc37/mcbox-horizon (LGPL-3.0)
├── Cargo.toml                      # Workspace manifest & fast build profile
├── Launch_MCBOX.bat                # One-click Windows build & launch helper
├── CONTRIBUTING.md                 # Contribution guidelines
└── LICENSE                         # MIT License (MCBOX crates)
```

---

## Roadmap

- [x] Publish companion [`cgpc37/mcbox-horizon`](https://github.com/cgpc37/mcbox-horizon) fork as a first-class Git submodule for one-command `git clone --recursive` builds.
- [ ] Cross-platform Linux & macOS verification (`wgpu` Vulkan / Metal).
- [ ] Built-in `.bbmodel` bone keyframe inspector & timeline tracks directly in the Dope Sheet.
- [ ] Expanded standalone game packaging and one-click distribution templates.

---

## Contributing

Contributions, bug reports, and ideas are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a Pull Request.

---

## Legal, Minecraft Assets & Third-Party Mod Policy

MCBOX is built under a strict **clean-room, zero-redistribution policy**:

1. **Minecraft Assets & Code (Mojang Compliance):**
   - This repository contains **zero Mojang source code, `.jar` files, textures, models, structures, sounds, or other copyrighted Minecraft assets**.
   - To render vanilla blocks, mobs, structures, fonts, or sounds, users **must legally own Minecraft: Java Edition (26.3)** and supply their own locally prepared Minecraft client assets on their machine (read strictly at runtime via `--resources` / `.local/prepared-26.3/`).
   - Exported standalone experiences and `.hmod` packages never copy or redistribute Mojang files.

2. **Third-Party Mod Compatibility (Original Source Required):**
   - This repository contains **zero third-party mod source code, decompiled Java bytecode, textures, GUI sheets, models, sounds, or `.jar` archives**.
   - Every mod compatibility feature in MCBOX (`studio-hmod`, native JAR GUI/flipbook loaders, declarative block behaviors, and WASM scaffolds) works exclusively as a **clean-room runtime adapter** reading passive metadata/assets locally.
   - To make any third-party mod compatible or usable inside MCBOX, the user **must download the original base mod `.jar` legally from its official source** (e.g., Modrinth, CurseForge, or the author's official repository/release page) and load it locally on their machine while respecting the original mod author's license and terms.

3. **Open-Source Licenses & Attribution:**
   - **MCBOX** (`crates/studio-*`, original `assets/`, `examples/`, and documentation) is licensed under the **[MIT License](LICENSE)**.
   - **Companion Engine Submodule (`vendor/horizon` → [`cgpc37/mcbox-horizon`](https://github.com/cgpc37/mcbox-horizon))** is based on [`horizon-rust/horizon`](https://github.com/horizon-rust/horizon) and is licensed under the **GNU Lesser General Public License v3.0 (LGPL-3.0)** (`vendor/horizon/LICENSE`).
   - **Minecraft** is a trademark of Mojang Synergies AB / Microsoft Corporation. MCBOX is an independent open-source project and is **not** affiliated with, endorsed by, or associated with Mojang or Microsoft.
