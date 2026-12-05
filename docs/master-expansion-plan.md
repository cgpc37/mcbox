# MC Rust Studio — Master Expansion Plan

> Native Rust Minecraft 26.3 cinematic, animation & interactive-narrative studio on **Horizon (MIT)** + `wgpu 30.0.1` + `egui 0.38` + `egui_dock 0.23` + `rhai 1.27`.
> Design north star: **as approachable as the reference build tool, as deep as Blender, as cinematic as Flashback / BBS 2, as playable as vanilla Minecraft.**

---

## 1. Diagnosis of the current prototype

| Area | Today (`.local/horizon-full-ui-check.png`) | Problem |
|---|---|---|
| Layout | One dock with every tab visible at once (Outliner, Block Palette, Viewport, Inspector, Timeline, F-Curves, Rhai) | Cognitive overload; nothing tells a newcomer *what to do first* |
| Toolbar | ~25 controls in one row (gizmo, snap, blocks, transport, camera, play, 6 overlay toggles, save/load) | Mixes building, animating and playing concerns |
| Blocks | ~20 hardcoded entries in `voxel_edit.rs` | Not the real 26.3 registry, no icons, no BlockState properties |
| Viewport | Text hint pill only | No in-viewport tool rail, hotbar or orientation gizmo (reference frames ref_01–07 show all three) |
| Play mode | Ground-height function, no inventory, no collision box, no rules | Not "real Minecraft" |
| Narrative | Linear `DialogueNode` list in `studio-timeline` | No visual graph, no conditions/variables/triggers |
| Worlds | Courtyard stage or a loaded `.mca` | No scene list, no procedural generation |

What already works and **must be preserved**: OBB bone picking, Move/Rotate gizmos + snap, 2-bone IK, bendable limbs, 64×64 skins, 3D onion skinning, Bézier F-curves, WAV waveforms, Rhai sandbox, Flashback recorder → timeline bake, Iris shader packs, FFmpeg MP4 export, `.mcstudio.json` persistence.

## 2. UX architecture — Workspaces (Blender-style)

The top bar becomes **`[logo]  Build | Animate | Logic | Playtest   …context tools…   ▶ Play (F5) | Save | Load | FPS`**.
Each workspace is a *preset dock layout + a context toolbar*; the user may still rearrange tabs, and each workspace remembers its own `DockState`.

| Workspace | Left | Center | Right | Bottom | Context toolbar |
|---|---|---|---|---|---|
| **Build** | Scenes & Worlds | Viewport (tool rail + hotbar + axis gizmo) | **Block Catalog** (search · grid · BlockState inspector · category tabs) | — (collapsed) | Tool, brush size, snap, undo/redo |
| **Animate** | Outliner | Viewport (bone gizmos, onion) | Inspector + **Pose Library** | **Dope Sheet** · Graph Editor · Audio | Move/Rotate, snap, ● Auto-Key, transport, range Start/End, Director cam |
| **Logic** | Outliner (NPCs, zones, variables) | **Node Graph** | Node Inspector · Rhai Scripts · Behaviors | Viewport (small preview) | Validate graph, Narrative Preview |
| **Playtest** | Game Rules | Viewport (first/third person, HUD) | Live variables / event log | — | ▶ Play, record Flashback clip, bake to timeline |

Viewport overlays (always floating, never docked, drawn with `egui::Area` inside the viewport rect):
- **Tool rail** (left, vertical pill): Place · Break · Paint/Replace · Brush · Box Fill · Eyedropper · First-Person (`F`).
- **Hotbar** (bottom-center): 9 slots, keys `1`–`9`, mouse wheel cycles, click to select, drag from catalog to assign, real block icons.
- **Axis orientation gizmo** (top-right): projected X/Y/Z circles (red/green/blue, negative axes muted); click → snap view along that axis; drag → orbit.
- **Status pill** (top-left): workspace hint, e.g. "Press Esc or F to leave first-person".

Visual craft rules: one theme module (`studio-editor/src/ui/theme.rs`), 8-px spacing grid, 2 font sizes for body / 1 heading size, accent green `#5BC236` (Minecraft-like, matches reference selection), dark charcoal panels, rounded 6-px corners, no panel overlap, no truncated labels at 1440×860.

## 3. Crate architecture

```mermaid
flowchart TD
    timeline["studio-timeline (Sequence, rigs, curves, extensions map)"]
    rigging["studio-rigging (.bbmodel, skins, IK)"]
    scripting["studio-scripting (Rhai sandbox)"]
    world["studio-world NEW (block catalog, BlockState schema, procgen, scenes, catalog+scenes panels)"]
    logic["studio-logic NEW (node graph model, runtime, node editor widget)"]
    gameplay["studio-gameplay NEW (rules, inventory, stats, AABB controller, behaviors, inventory+rules panels)"]
    editor["studio-editor (workspaces, viewport overlays, dope sheet, pose library, integration)"]
    horizon["studio-horizon (Horizon renderer, registry bridge, icon baker, procgen to Chunk, app)"]
    rigging --> timeline
    timeline --> editor
    scripting --> editor
    world --> editor
    logic --> editor
    gameplay --> editor
    editor --> horizon
    world --> horizon
```

Rules:
- New crates are **renderer-agnostic** (no Horizon, no wgpu). They may depend on `egui` for their reusable panel widgets, `glam`, `serde`, `serde_json`.
- Only `studio-horizon` touches Horizon types (`BlockRegistry`, `Chunk`, atlas).
- Persistence: `Sequence.extensions: BTreeMap<String, serde_json::Value>` (added) with keys `logic_graph`, `game_rules`, `behaviors`, `scenes`, `pose_library`, `markers`. Every new type implements `Serialize + Deserialize + Default` and `#[serde(default)]` on fields for forward compatibility.
- Communication UI → backend stays via `StudioCommand` (extended in Phase B: `GenerateWorld(WorldGenParams)`, `SwitchScene(usize)`, `SetBlockState{cell, state}` …).

### 3.1 `studio-world`
- `catalog.rs` — `BlockCatalog { entries: Vec<BlockEntry> }`, `BlockEntry { id, display_name, category: BlockCategory, properties: Vec<PropertySchema>, default_state }`, `BlockCategory { Building, Colored, Natural, Functional, Redstone }` with a deterministic name-based classifier (`*_wool|*_concrete|*_terracotta|*_glass` → Colored, `redstone|repeater|comparator|piston|lever|*_button|*_pressure_plate|observer|hopper|rail` → Redstone, …), `search(query, category)` ranked (prefix > word > substring). `PropertySchema { name, kind: Bool | Enum(Vec<String>) | Int{min,max} }`. `BlockStateSpec { id, props: BTreeMap<String,String> }` with `to_state_string()` → `minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]` and `parse()`.
- `procgen.rs` — deterministic seeded gradient/value noise (in-crate, no external dep), fBm, `WorldPreset { PlainsMeadow, RollingHillsRiver, FloatingSkyIslands, DesertRuins, ForestClearing, FlatCreative }`, `WorldGenParams { seed, preset, radius_chunks, sea_level }`, `generate_chunk(params, cx, cz) -> GeneratedChunk { cx, cz, min_y, height, palette: Vec<BlockStateSpec>, blocks: Vec<u16> }` (16×16×height, YZX order) with strata (grass/dirt/stone/deepslate), water/sand at sea level, ores by depth, trees (oak/birch), flowers, tall grass, ruins/cactus for desert, islands via 3D density.
- `scenes.rs` — `SceneManager { scenes: Vec<SceneDescriptor>, active }`, `SceneKind { CourtyardStudio, FlatCanvas, McaSave(PathBuf), Procedural(WorldGenParams) }`.
- `panels/catalog_panel.rs` — reference-style panel: header "Block: <name>" + search, 4-column icon grid with selection highlight, BlockState inspector (checkbox for bool, combo for enums, slider for ints), category tabs as a 3×2 button grid at the bottom. Returns `CatalogResponse { picked: Option<BlockStateSpec>, assign_to_hotbar: Option<(usize, BlockStateSpec)> }`. Icons come from a host-provided `&dyn Fn(&str) -> Option<(egui::TextureId, egui::Rect)>`; fallback = colored isometric cube painted with egui.
- `panels/scenes_panel.rs` — scene list + "New Procedural World" form (seed, preset, radius, sea level, *Randomize seed*), returns `SceneAction`.

### 3.2 `studio-logic`
- `graph.rs` — `NodeGraph { nodes, links, variables, next_id }`, `Node { id, pos: [f32;2], kind: NodeKind }`, typed `PortKind { Exec, Bool, Number, Text, Entity }`. `NodeKind` families:
  - Events: `OnStart`, `OnTriggerEnter{zone}`, `OnNpcInteract{npc}`, `OnBlockPlaced{block}`, `OnItemUsed{item}`, `OnTimer{seconds, repeat}`
  - Dialogue: `Dialogue{speaker, portrait_skin, text}`, `Choice{prompt, options: Vec<String>}` (one exec output per option)
  - Flow/data: `GetVar`, `SetVar{name, value}`, `CompareVar{name, op, value}`, `HasItem{item, count}`, `Branch`, `Wait{seconds}`
  - Actions: `PlayCutscene{sequence}`, `SwitchCamera{camera}`, `MoveNpc{npc, target}`, `PlayAnimation{actor, clip}`, `SetTimeOfDay`, `GiveItem`, `PlaceBlock{pos, state}`, `RunRhaiScript{source}`, `ShowSubtitle{text, seconds}`
  - `NodeKind::schema()` → ports, title, category color — single source of truth for UI, validation and AI generation.
- `runtime.rs` — `GraphRuntime::new(&graph)`, `fire(LogicEvent)`, `tick(dt)`, `choose(option_idx)`, `vars`, `active_nodes()` (for live highlight); returns `Vec<LogicEffect>` the host executes (pure, deterministic, unit-tested).
- `editor.rs` — `NodeEditorState` + `node_editor(ui, &mut NodeGraph, &mut NodeEditorState, highlight: &[NodeId])`: pan (MMB/RMB drag), zoom (wheel, 0.3–2.5×), grid, draggable node cards with category header color, typed port dots, bezier wires, drag-from-port to connect (type-checked), right-click palette with search to add nodes, `Del` deletes selection, box select, minimap optional.
- `demo_graph()` — Guardian NPC interaction: OnNpcInteract → Dialogue → Choice(“Tell me more” / “Bye”) → SetVar/GiveItem/PlayCutscene.

### 3.3 `studio-gameplay`
- `rules.rs` — `GameRules { gravity, walk_speed, sprint_speed, jump_height, fall_damage, fall_damage_threshold, reach, can_break, can_place, day_length_seconds, max_health, max_hunger, hunger_drain_per_minute, keep_inventory, … }` + `GameRules::fields() -> &[RuleField]` (key, label, group, min, max, step, tooltip) so the inspector UI and AI tools are schema-driven.
- `inventory.rs` — `ItemStack { id, count, state }`, `Inventory { slots: [Option<ItemStack>; 36], selected_hotbar }` (0–8 hotbar), add/remove/merge/swap, `HasItem` queries.
- `stats.rs` — health, hunger, saturation, air, custom `BTreeMap<String,f32>`.
- `physics.rs` — `trait VoxelQuery { fn solid(&self, IVec3) -> bool; fn fluid(&self, IVec3) -> Fluid; }`, `PlayerController` (0.6×1.8 AABB, eye 1.62, per-axis sweep with step-up 0.6, gravity, jump, sprint, swim/lava buoyancy & drag, ground detection, fall distance → damage), deterministic & unit-tested.
- `behavior.rs` — declarative `BehaviorDef { id, trigger: GameEventKind, conditions: Vec<Condition>, actions: Vec<Action>, rhai_hook: Option<String> }`, `BehaviorRegistry::dispatch(&GameEvent) -> Vec<Action>`; `GameEvent` bus enum (BlockPlaced, BlockBroken, ItemUsed, NpcInteract, EnterZone, Tick, Damage).
- `panels/` — `rules_panel` (auto-generated from `fields()`), `inventory_screen` (Minecraft-style 9×3 + hotbar overlay, drag swap), `hud` (hearts, hunger, hotbar, crosshair) drawing helpers.

### 3.4 `studio-editor` (workspace + animation workbench)
- `ui.rs` split into `ui/mod.rs` (state + dispatch), `ui/theme.rs`, `ui/workspace.rs`, `ui/viewport_overlays.rs` (tool rail, hotbar, axis gizmo), `ui/dope_sheet.rs`, `ui/pose_library.rs`, `ui/camera_inspector.rs` plus the existing panels moved out of the monolith.
- Dope sheet: per-actor/per-bone rows, click/shift/box selection of keys, drag to retime (snap to frame), `Ctrl+C/V`, `Del`, playback range Start/End (Blender orange shading outside range), named markers (`M`).
- Pose library: built-ins Idle, Walk (2-key cycle), Wave, Sit, Hero, T-Pose, Reset; *Save current pose*; apply = keys inserted at playhead when Auto-Key is on.
- Auto-Key (`● Auto-Key`): gizmo/inspector edits write keys automatically.
- Camera bookmarks + smooth path inspector: list of camera keys, FOV/Roll/Speed mini-curves, “jump to”, “insert from viewport”.
- `StudioState.block_icons: BTreeMap<String, (egui::TextureId, egui::Rect)>` filled by the backend.

### 3.5 `studio-horizon`
- `block_catalog_bridge.rs` — enumerate Horizon `BlockRegistry` (all 26.3 blocks + property sets) → `BlockCatalog`; bake **isometric icons** (top + two shaded sides from the real block textures; cross-plants as flat sprite) into one RGBA icon atlas → registered egui texture → `StudioState.block_icons`.
- `procgen_bridge.rs` — `GeneratedChunk` → Horizon `Chunk` using `world_loader::resolve_block_state`, then remesh.
- App wiring (Phase B): scenes switching, `GenerateWorld`, block-state placement, play-mode voxel queries (`VoxelQuery` over loaded chunks), logic runtime effects, screenshot CLI `--workspace build|animate|logic|play`.

## 4. AI Extension Guide (Concrete Recipes)

Every subsystem is schema-driven and persisted inside `Sequence.extensions` with `#[serde(tag = "type")]` enums and `#[serde(default)]` fields so AI assistants or human authors can extend mechanics with minimal, localized edits.

### 4.1 Add a new Logic `NodeKind`
Files:
- `crates/studio-logic/src/graph.rs` — add enum variant + `NodeKind::schema()` arm + `NodeKind::palette_entries()` entry.
- `crates/studio-logic/src/runtime.rs` — add execution arm in `GraphRuntime::exec_node()` (emitting a new or existing `LogicEffect`).
- `crates/studio-logic/src/editor.rs` — add inspector controls in `node_inspector()`.
- `crates/studio-editor/src/ui/mod.rs` — if a new `LogicEffect` was added, handle it in `StudioState::apply_logic_effects()`.

```rust
// 1. crates/studio-logic/src/graph.rs
pub enum NodeKind {
    // ...
    PlaySound {
        #[serde(default)]
        sound: String,
        #[serde(default = "default_one_f32")]
        volume: f32,
    },
}

// Inside NodeKind::schema(&self):
Self::PlaySound { .. } => make(
    "Play Sound",
    NodeCategory::Action,
    "S",
    vec![PortSpec::new("exec", PortKind::Exec)],
    vec![PortSpec::new("exec", PortKind::Exec)],
),

// 2. crates/studio-logic/src/runtime.rs (inside exec_node):
NodeKind::PlaySound { sound, volume } => {
    effects.push(LogicEffect::ShowSubtitle {
        text: format!("[sfx:{sound} @{volume:.1}]"),
        seconds: 1.5,
    });
    self.enqueue_exec_out(node.id, 0, queue);
}
```
Serialization, right-click node palette, port validation, undo-safe wiring, and JSON persistence inside `sequence.extensions["logic_graph"]` update automatically.

### 4.2 Add a new `GameRules` field
File: `crates/studio-gameplay/src/rules.rs` (single file; `rules_panel` UI and `sequence.extensions["game_rules"]` update automatically).

```rust
// 1. Add field to GameRules with #[serde(default = "...")]:
#[serde(default = "def_step_height")]
pub step_height: f32,

// 2. Add one row to RULE_FIELDS:
RuleField {
    key: "step_height",
    label: "Step-Up Height",
    group: "Movement",
    kind: RuleFieldKind::Float { min: 0.0, max: 2.0, step: 0.1 },
    tooltip: "Maximum ledge height player automatically steps onto (vanilla 0.6).",
},

// 3. Match "step_height" in GameRules::get() and GameRules::set().
```

### 4.3 Add a declarative `BehaviorDef` (JSON or Rhai hook)
Stored in `sequence.extensions["behaviors"]` (schema in `crates/studio-gameplay/src/behavior.rs`, live editable in the **Behaviors** panel inside Logic workspace):

```json
{
  "id": "lantern_night_bonus",
  "description": "Placing a hanging lantern restores 4 HP and whispers a subtitle.",
  "trigger": { "type": "BlockPlaced" },
  "conditions": [
    { "type": "BlockStateContains", "pattern": "lantern[hanging=true" }
  ],
  "actions": [
    { "type": "HealPlayer", "amount": 4.0 },
    { "type": "ShowMessage", "text": "Warm lantern light steadies your nerves.", "seconds": 3.0 },
    { "type": "RunRhaiHook", "hook": "on_lantern_placed" }
  ],
  "enabled": true
}
```
Optionally define `fn on_lantern_placed() { ... }` in the project's Rhai script (`Scripting` tab) — `studio-editor` dispatches `BehaviorAction::RunRhaiHook` through `ScriptRuntime::call_hook`.

### 4.4 Add a new procedural `WorldPreset`
Files:
- `crates/studio-world/src/procgen.rs` — add variant to `WorldPreset`, include it in `WorldPreset::ALL`, add `label()` + `description()`, and add one arm in `column_profile()`.
- `crates/studio-horizon/src/main.rs` — add CLI alias in `parse_generate_world_arg()` and biome mapping in `biome_for_preset()`.

```rust
// crates/studio-world/src/procgen.rs
WorldPreset::SnowyTaiga => {
    let h = f64::from(sea) + 8.0 + noise.fbm2(x * 0.015, z * 0.015, 4, 2.0, 0.5) * 18.0;
    ColumnProfile {
        surface_y: h.round() as i32,
        top_block: "minecraft:snow_block",
        filler_block: "minecraft:dirt",
        filler_depth: 3,
        tree_chance: 0.35,
        birch_ratio: 0.0,
        grass_chance: 0.05,
        flower_chance: 0.0,
        is_desert: false,
    }
}
```

### 4.5 Add or adjust a Block Catalog category rule
File: `crates/studio-world/src/catalog.rs` — single deterministic classifier `pub fn classify(block_id: &str) -> BlockCategory`.

```rust
// crates/studio-world/src/catalog.rs (inside pub fn classify)
if s.ends_with("_copper_bulb") || s == "crafter" {
    return BlockCategory::Redstone;
}
```
Run `cargo test -p studio-world` to verify classifier invariants. All icons bake automatically from Minecraft 26.3 assets in `crates/studio-horizon/src/block_catalog_bridge.rs`.

## 5. Execution plan & ownership (swarm)

Workers: **Gemini 4 Neon @ `xhigh`**, shared workspace, strict disjoint file ownership.

| Phase | Worker | Owns (exclusive write) | Deliverable |
|---|---|---|---|
| A | **W1 World & Blocks** | `crates/studio-world/**`, `crates/studio-horizon/src/block_catalog_bridge.rs`, `crates/studio-horizon/src/procgen_bridge.rs` (+ the two `mod` lines in `studio-horizon/src/main.rs`), root `Cargo.toml` member line for its crate | §3.1 + §3.5 bridges, tests |
| A | **W2 Logic & Gameplay** | `crates/studio-logic/**`, `crates/studio-gameplay/**`, root `Cargo.toml` member lines for its crates | §3.2 + §3.3, tests |
| A | **W3 UI & Animation** | `crates/studio-editor/**`, `crates/studio-horizon/src/main.rs` (except W1's mod lines) | §2 + §3.4 |
| B | **W4 Integrator** | all of `studio-editor` + `studio-horizon` | wire W1/W2 crates into workspaces, play mode, persistence, screenshots |
| C | Architect (Opus) | review, verification, report | tests 0 warnings, smoke + screenshots |

## 6. Verification gates
- `cargo test -p studio-scripting -p studio-rigging -p studio-timeline -p studio-editor -p studio-world -p studio-logic -p studio-gameplay` → 100 % pass, **0 warnings**.
- `cargo run --profile fast -p studio-horizon -- --smoke --shader-pack "<Complementary r5.5.1>" --ui-screenshot .local/horizon-redesigned-ui.png` → 0 warnings, screenshots per workspace inspected.
- Never commit `.local/`, `vendor/`, `.jar`, saves.

## 7. Milestone log
- [x] M0 — `Sequence.extensions` persistence hook added (architect).
- [x] M1 — Phase A crates (`studio-world`, `studio-logic`, `studio-gameplay`), Horizon bridges (`block_catalog_bridge.rs`, `procgen_bridge.rs`), and W3 Blender-style workspaces / animation workbench redesign.
- [x] M2 — Phase B full integration: live 26.3 Block Catalog + 48 px isometric icon atlas, full `BlockStateSpec` hotbar/placement/eyedropper, background-threaded procedural worlds & scene switching, visual Node Graph + runtime + all `LogicEffect`s + narrative dialogue overlay, Play Mode `PlayerController` + real Horizon `BlockCollisionRegistry`/`BlockFacts` `VoxelQuery` + Inventory/HUD/Stats/Rules/Behaviors, all 6 `Sequence.extensions` keys persisted, CLI flags (`--workspace`, `--generate-world`, `--demo-dialogue`, `--open-inventory`).
- [x] M3 — Verification & visual inspection of all workspace/feature screenshots (71/71 unit & bridge tests passing with 0 compiler warnings, 0 new clippy warnings, all 8 UI screenshots visually verified).
