//! Embedded Rhai scripting runtime for MC Rust Studio experiences.
//!
//! Enables instant hot-reloadable narrative logic, NPC triggers, quest state variables,
//! cutscene transitions, lighting changes, and custom experience rules without recompiling Rust.

use rhai::{AST, Dynamic, Engine, Map, Scope};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// Engine side-effect emitted by a Rhai script during lifecycle hooks (`on_start`, `on_update`,
/// `on_trigger_enter`, `on_dialogue_action`, `on_block_break`, `on_block_place`,
/// `on_entity_interact`) or inline snippets.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptEffect {
    Log(String),
    SetTimeOfDay(f32),
    PlayCutscene,
    StopCutscene,
    ShowDialogue(usize),
    SetActorPos {
        actor: usize,
        x: f32,
        y: f32,
        z: f32,
    },
    SetActorYaw {
        actor: usize,
        yaw_deg: f32,
    },
    /// Runs a real Minecraft 26.3 server command via Horizon's integrated server.
    RunMcCommand(String),
    /// Mutates a real block in Horizon's live Minecraft 26.3 world (with lighting & `.mca` save).
    SetBlock {
        pos: [i32; 3],
        block_state: String,
    },
    /// Pastes a schematic from the library at `origin` with rotation/flip and air-skip options.
    PasteSchematic {
        schematic: String,
        origin: [i32; 3],
        rotation: u8,
        flip_x: bool,
        flip_z: bool,
        skip_air: bool,
    },
    /// Summons a real Minecraft 26.3 mob/entity in Horizon's live world.
    SummonEntity {
        kind: String,
        pos: [f32; 3],
        custom_name: String,
    },
    /// Mutates a real Minecraft 26.3 gamerule live.
    SetGamerule {
        rule: String,
        value: String,
    },
    /// Toggles any of Horizon's 15 vanilla HUD layers (or `"all"`).
    SetVanillaHudVisible {
        layer: String,
        visible: bool,
    },
    /// Switches the GPU PostFX preset stack (e.g. `"Cinema 35mm"`, `"VHS 1994"`, `"Clean"`).
    SetPostFx(String),
    /// Emits a named signal onto the unified V8 event bus.
    Emit {
        name: String,
        args: BTreeMap<String, String>,
    },
    /// Modifies a numeric RPG stat on `target` (e.g. `"player"`).
    ModifyStat {
        target: String,
        stat: String,
        delta: f64,
    },
    /// Starts an RPG quest by id.
    StartQuest(String),
    /// Advances a specific quest objective by `amount`.
    AdvanceObjective {
        quest: String,
        objective: String,
        amount: u32,
    },
    /// Gives a custom RPG item (or vanilla item) to the player.
    GiveItem {
        item: String,
        count: u32,
    },
    /// Spawns a creator-defined prefab at `pos`.
    SpawnPrefab {
        prefab: String,
        pos: [f32; 3],
    },
    /// Transitions to an in-project scene/region at the named spawn point.
    LoadScene {
        scene: String,
        spawn: String,
    },
    /// Saves the current RPG session and blackboard into `slot`.
    SaveGame(u8),
    /// Loads the RPG session and blackboard from `slot`.
    LoadGame(u8),
    /// Plays an animation clip on `actor` with cross-fade blend duration and looping flag.
    PlayAnimation {
        actor: String,
        clip: String,
        blend_in: f32,
        looping: bool,
    },
    /// Triggers a named Moveset combat/action step on `actor`.
    TriggerAction {
        actor: String,
        action: String,
    },
    /// Assigns a named Moveset asset to `actor`.
    SetMoveset {
        actor: String,
        moveset: String,
    },
    /// Applies a combat hitbox hit (`damage` + 3D `knockback` vector) to `target`.
    ApplyCombatHit {
        target: String,
        damage: f32,
        knockback: [f32; 3],
    },
}

fn dynamic_to_f64(val: Dynamic) -> f64 {
    if let Ok(f) = val.as_float() {
        f
    } else if let Ok(i) = val.as_int() {
        i as f64
    } else if let Ok(s) = val.into_string() {
        s.trim().parse::<f64>().unwrap_or(0.0)
    } else {
        0.0
    }
}

fn dynamic_to_f32(val: Dynamic) -> f32 {
    dynamic_to_f64(val) as f32
}

fn format_number(n: f64) -> String {
    if n.is_finite() && n.fract().abs() < 1e-9 && n.abs() < (i64::MAX as f64) {
        format!("{}", n as i64)
    } else {
        n.to_string()
    }
}

fn clamp_i64_to_i32(v: i64) -> i32 {
    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[derive(Default)]
struct SharedBus {
    effects: Vec<ScriptEffect>,
    vars: BTreeMap<String, String>,
}

/// Default demo experience script showcasing triggers, state variables, and cutscene hooks.
pub const DEFAULT_EXPERIENCE_SCRIPT: &str = r#"// MC Rust Studio — Experience Script (Rhai)
// Hooks: on_start(), on_update(dt), on_trigger_enter(zone), on_dialogue_action(action)

fn on_start() {
    set_var("visits", "0");
    set_var("quest_state", "Explore Courtyard");
    log("Experiencia iniciada! Camina con WASD hacia la zona verde del arco.");
}

fn on_trigger_enter(zone) {
    let v = get_var("visits");
    if v == "0" {
        set_var("visits", "1");
        set_var("quest_state", "Met Guardian NPC");
        log("Trigger activado: " + zone + " -> abriendo dialogo con NPC_Guardian_02");
        show_dialogue(0);
    } else {
        log("Re-entraste a " + zone + " (visita #" + v + ")");
    }
}

fn on_dialogue_action(action) {
    if action == "play_cutscene" {
        set_var("quest_state", "Watching Cutscene");
        play_cutscene();
        log("Script disparo: play_cutscene()");
    } else if action == "set_sunset" {
        set_time_of_day(0.51);
        set_var("mood", "Sunset");
        log("Script cambio cielo a atardecer (0.51)");
    } else if action == "set_day" {
        set_time_of_day(0.18);
        set_var("mood", "Morning");
        log("Script cambio cielo a manana (0.18)");
    }
}

fn on_update(dt) {
    // Runs every frame in Play Mode (F5)
}
"#;

/// Sandboxed, hot-reloadable Rhai script host.
pub struct ScriptRuntime {
    engine: Engine,
    ast: Option<AST>,
    defined_fns: BTreeSet<String>,
    bus: Arc<Mutex<SharedBus>>,
    pub source: String,
    pub last_error: Option<String>,
    pub console_log: Vec<String>,
}

impl Default for ScriptRuntime {
    fn default() -> Self {
        Self::new(DEFAULT_EXPERIENCE_SCRIPT)
    }
}

impl ScriptRuntime {
    pub fn new(initial_source: &str) -> Self {
        let bus = Arc::new(Mutex::new(SharedBus::default()));
        let mut engine = Engine::new();
        // Safety limits so runaway user loops never freeze the Studio editor
        engine.set_max_operations(50_000);
        engine.set_max_call_levels(32);

        {
            let b = bus.clone();
            engine.register_fn("log", move |msg: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::Log(msg.to_string()));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_time_of_day", move |t: f64| {
                if let Ok(mut g) = b.lock() {
                    g.effects
                        .push(ScriptEffect::SetTimeOfDay((t as f32).clamp(0.0, 1.0)));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("play_cutscene", move || {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::PlayCutscene);
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("stop_cutscene", move || {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::StopCutscene);
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("show_dialogue", move |node_idx: i64| {
                if node_idx >= 0
                    && let Ok(mut g) = b.lock()
                {
                    g.effects.push(ScriptEffect::ShowDialogue(node_idx as usize));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_actor_pos", move |actor: i64, x: f64, y: f64, z: f64| {
                if actor >= 0
                    && let Ok(mut g) = b.lock()
                {
                    g.effects.push(ScriptEffect::SetActorPos {
                        actor: actor as usize,
                        x: x as f32,
                        y: y as f32,
                        z: z as f32,
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_actor_yaw", move |actor: i64, yaw_deg: f64| {
                if actor >= 0
                    && let Ok(mut g) = b.lock()
                {
                    g.effects.push(ScriptEffect::SetActorYaw {
                        actor: actor as usize,
                        yaw_deg: yaw_deg as f32,
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_var", move |key: &str, val: &str| {
                if let Ok(mut g) = b.lock() {
                    g.vars.insert(key.to_string(), val.to_string());
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("get_var", move |key: &str| -> String {
                b.lock()
                    .ok()
                    .and_then(|g| g.vars.get(key).cloned())
                    .unwrap_or_default()
            });
        }
        // ── Real Minecraft 26.3 Host Functions ───────────────────────────────
        {
            let b = bus.clone();
            engine.register_fn("run_command", move |cmd: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::RunMcCommand(cmd.to_string()));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_block", move |x: i64, y: i64, z: i64, block_state: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::SetBlock {
                        pos: [clamp_i64_to_i32(x), clamp_i64_to_i32(y), clamp_i64_to_i32(z)],
                        block_state: block_state.to_string(),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "paste_schematic",
                move |name: &str, x: i64, y: i64, z: i64, rotation: i64| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::PasteSchematic {
                            schematic: name.to_string(),
                            origin: [clamp_i64_to_i32(x), clamp_i64_to_i32(y), clamp_i64_to_i32(z)],
                            rotation: rotation.rem_euclid(4) as u8,
                            flip_x: false,
                            flip_z: false,
                            skip_air: true,
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "paste_schematic",
                move |name: &str, x: i64, y: i64, z: i64| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::PasteSchematic {
                            schematic: name.to_string(),
                            origin: [clamp_i64_to_i32(x), clamp_i64_to_i32(y), clamp_i64_to_i32(z)],
                            rotation: 0,
                            flip_x: false,
                            flip_z: false,
                            skip_air: true,
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "paste_schematic",
                move |name: &str,
                      x: i64,
                      y: i64,
                      z: i64,
                      rotation: i64,
                      flip_x: bool,
                      flip_z: bool,
                      skip_air: bool| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::PasteSchematic {
                            schematic: name.to_string(),
                            origin: [clamp_i64_to_i32(x), clamp_i64_to_i32(y), clamp_i64_to_i32(z)],
                            rotation: rotation.rem_euclid(4) as u8,
                            flip_x,
                            flip_z,
                            skip_air,
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "summon",
                move |kind: &str, x: Dynamic, y: Dynamic, z: Dynamic, name: &str| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::SummonEntity {
                            kind: kind.to_string(),
                            pos: [dynamic_to_f32(x), dynamic_to_f32(y), dynamic_to_f32(z)],
                            custom_name: name.to_string(),
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "summon",
                move |kind: &str, x: Dynamic, y: Dynamic, z: Dynamic| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::SummonEntity {
                            kind: kind.to_string(),
                            pos: [dynamic_to_f32(x), dynamic_to_f32(y), dynamic_to_f32(z)],
                            custom_name: String::new(),
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn("set_gamerule", move |rule: &str, value: Dynamic| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::SetGamerule {
                        rule: rule.to_string(),
                        value: value.to_string(),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_hud_layer", move |layer: &str, visible: bool| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::SetVanillaHudVisible {
                        layer: layer.to_string(),
                        visible,
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_postfx", move |preset: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::SetPostFx(preset.to_string()));
                }
            });
        }
        // ── V8 Unified Event Bus, Blackboard, RPG, Scene & Save Host Functions ──
        {
            let b = bus.clone();
            engine.register_fn("emit", move |name: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::Emit {
                        name: name.to_string(),
                        args: BTreeMap::new(),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("emit_with", move |name: &str, map: Map| {
                let args = map
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect();
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::Emit {
                        name: name.to_string(),
                        args,
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("get_num", move |key: &str| -> f64 {
                b.lock()
                    .ok()
                    .and_then(|g| g.vars.get(key).cloned())
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.0)
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_num", move |key: &str, val: Dynamic| {
                let n = dynamic_to_f64(val);
                if let Ok(mut g) = b.lock() {
                    g.vars.insert(key.to_string(), format_number(n));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("add_stat", move |target: &str, stat: &str, delta: Dynamic| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::ModifyStat {
                        target: target.to_string(),
                        stat: stat.to_string(),
                        delta: dynamic_to_f64(delta),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("start_quest", move |id: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::StartQuest(id.to_string()));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "advance_objective",
                move |quest: &str, objective: &str, amount: i64| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::AdvanceObjective {
                            quest: quest.to_string(),
                            objective: objective.to_string(),
                            amount: amount.clamp(0, i64::from(u32::MAX)) as u32,
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn("give_item", move |id: &str, count: i64| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::GiveItem {
                        item: id.to_string(),
                        count: count.clamp(0, i64::from(u32::MAX)) as u32,
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "spawn_prefab",
                move |id: &str, x: Dynamic, y: Dynamic, z: Dynamic| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::SpawnPrefab {
                            prefab: id.to_string(),
                            pos: [dynamic_to_f32(x), dynamic_to_f32(y), dynamic_to_f32(z)],
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn("load_scene", move |scene: &str, spawn: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::LoadScene {
                        scene: scene.to_string(),
                        spawn: spawn.to_string(),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("save_game", move |slot: i64| {
                if let Ok(mut g) = b.lock() {
                    g.effects
                        .push(ScriptEffect::SaveGame(slot.clamp(0, i64::from(u8::MAX)) as u8));
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("load_game", move |slot: i64| {
                if let Ok(mut g) = b.lock() {
                    g.effects
                        .push(ScriptEffect::LoadGame(slot.clamp(0, i64::from(u8::MAX)) as u8));
                }
            });
        }
        // ── Phase 4 Animation, Moveset & Fighting-Game Host Functions ────────
        {
            let b = bus.clone();
            engine.register_fn("play_animation", move |actor: &str, clip: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::PlayAnimation {
                        actor: actor.to_string(),
                        clip: clip.to_string(),
                        blend_in: 0.15,
                        looping: false,
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "play_animation_ex",
                move |actor: &str, clip: &str, blend_in: Dynamic, looping: bool| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::PlayAnimation {
                            actor: actor.to_string(),
                            clip: clip.to_string(),
                            blend_in: dynamic_to_f32(blend_in).max(0.0),
                            looping,
                        });
                    }
                },
            );
        }
        {
            let b = bus.clone();
            engine.register_fn("trigger_action", move |actor: &str, action: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::TriggerAction {
                        actor: actor.to_string(),
                        action: action.to_string(),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn("set_moveset", move |actor: &str, moveset: &str| {
                if let Ok(mut g) = b.lock() {
                    g.effects.push(ScriptEffect::SetMoveset {
                        actor: actor.to_string(),
                        moveset: moveset.to_string(),
                    });
                }
            });
        }
        {
            let b = bus.clone();
            engine.register_fn(
                "apply_combat_hit",
                move |target: &str, damage: Dynamic, kx: Dynamic, ky: Dynamic, kz: Dynamic| {
                    if let Ok(mut g) = b.lock() {
                        g.effects.push(ScriptEffect::ApplyCombatHit {
                            target: target.to_string(),
                            damage: dynamic_to_f32(damage),
                            knockback: [
                                dynamic_to_f32(kx),
                                dynamic_to_f32(ky),
                                dynamic_to_f32(kz),
                            ],
                        });
                    }
                },
            );
        }

        let mut rt = Self {
            engine,
            ast: None,
            defined_fns: BTreeSet::new(),
            bus,
            source: initial_source.to_string(),
            last_error: None,
            console_log: Vec::new(),
        };
        let _ = rt.compile();
        rt
    }

    /// Compiles `self.source` cleanly (hot-reload). Keeps previous valid AST if syntax fails.
    pub fn compile(&mut self) -> Result<(), String> {
        match self.engine.compile(&self.source) {
            Ok(ast) => {
                self.defined_fns = ast.iter_functions().map(|f| f.name.to_string()).collect();
                self.ast = Some(ast);
                self.last_error = None;
                self.push_log("[rhai] Script compiled cleanly (hot-reload ready)".to_string());
                Ok(())
            }
            Err(e) => {
                let msg = format!("Compile error: {e}");
                self.last_error = Some(msg.clone());
                self.push_log(format!("[rhai ERROR] {msg}"));
                Err(msg)
            }
        }
    }

    /// Returns `true` if the compiled Rhai AST defines a function named `fn_name`.
    pub fn has_fn(&self, fn_name: &str) -> bool {
        self.defined_fns.contains(fn_name)
    }

    /// Returns `true` if the compiled script defines any event/lifecycle callback.
    pub fn has_any_event_handler(&self) -> bool {
        self.defined_fns.contains("on_event")
            || self.defined_fns.contains("on_start")
            || self.defined_fns.contains("on_trigger_enter")
            || self.defined_fns.contains("on_block_break")
            || self.defined_fns.contains("on_block_place")
            || self.defined_fns.contains("on_entity_interact")
    }

    pub fn reset_vars(&mut self) {
        if let Ok(mut g) = self.bus.lock() {
            g.vars.clear();
            g.effects.clear();
        }
    }

    pub fn vars_snapshot(&self) -> BTreeMap<String, String> {
        self.bus
            .lock()
            .map(|g| g.vars.clone())
            .unwrap_or_default()
    }

    /// Pushes external stringified blackboard variables into the script runtime's variable store
    /// so `get_var` / `get_num` observe the latest shared values.
    pub fn import_vars(&mut self, vars: &BTreeMap<String, String>) {
        if let Ok(mut g) = self.bus.lock() {
            for (k, v) in vars {
                g.vars.insert(k.clone(), v.clone());
            }
        }
    }

    /// Exports the script runtime's current stringified variable map for syncing back into the
    /// shared `Blackboard`.
    pub fn export_vars(&self) -> BTreeMap<String, String> {
        self.vars_snapshot()
    }

    /// Invokes `on_event(name, args_map)` (or fallback 1-arg `on_event(name)`) for any signal
    /// dispatched on the unified event bus.
    pub fn call_on_event(
        &mut self,
        name: &str,
        args: &BTreeMap<String, String>,
    ) -> Vec<ScriptEffect> {
        if !self.defined_fns.contains("on_event") {
            return Vec::new();
        }
        let Some(ast) = &self.ast else {
            return Vec::new();
        };
        let mut map = Map::new();
        for (k, v) in args {
            map.insert(k.clone().into(), Dynamic::from(v.clone()));
        }
        let mut scope = Scope::new();
        match self
            .engine
            .call_fn::<Dynamic>(&mut scope, ast, "on_event", (name.to_string(), map))
        {
            Ok(_) => {}
            Err(err) if err.to_string().contains("Function not found") => {
                let mut scope2 = Scope::new();
                if let Err(err2) = self
                    .engine
                    .call_fn::<Dynamic>(&mut scope2, ast, "on_event", (name.to_string(),))
                {
                    let err2_str = err2.to_string();
                    if !err2_str.contains("Function not found") {
                        self.last_error = Some(err2_str.clone());
                        self.push_log(format!("[rhai runtime] on_event: {err2_str}"));
                    }
                }
            }
            Err(err) => {
                let err_str = err.to_string();
                self.last_error = Some(err_str.clone());
                self.push_log(format!("[rhai runtime] on_event: {err_str}"));
            }
        }
        self.drain_effects()
    }

    pub fn call_on_start(&mut self) -> Vec<ScriptEffect> {
        self.invoke("on_start", ())
    }

    pub fn call_on_update(&mut self, dt: f64) -> Vec<ScriptEffect> {
        self.invoke("on_update", (dt,))
    }

    pub fn call_on_trigger_enter(&mut self, zone_name: &str) -> Vec<ScriptEffect> {
        self.invoke("on_trigger_enter", (zone_name.to_string(),))
    }

    pub fn call_on_dialogue_action(&mut self, action: &str) -> Vec<ScriptEffect> {
        self.invoke("on_dialogue_action", (action.to_string(),))
    }

    /// Invokes `on_block_break(block_id, x, y, z)` when a block is broken in the live Minecraft 26.3 world.
    pub fn call_on_block_break(
        &mut self,
        block_id: &str,
        x: i32,
        y: i32,
        z: i32,
    ) -> Vec<ScriptEffect> {
        self.invoke(
            "on_block_break",
            (block_id.to_string(), i64::from(x), i64::from(y), i64::from(z)),
        )
    }

    /// Invokes `on_block_place(block_id, x, y, z)` when a block is placed in the live Minecraft 26.3 world.
    pub fn call_on_block_place(
        &mut self,
        block_id: &str,
        x: i32,
        y: i32,
        z: i32,
    ) -> Vec<ScriptEffect> {
        self.invoke(
            "on_block_place",
            (block_id.to_string(), i64::from(x), i64::from(y), i64::from(z)),
        )
    }

    /// Invokes `on_entity_interact(entity_kind, custom_name)` when the player right-clicks a live Minecraft mob/entity.
    pub fn call_on_entity_interact(
        &mut self,
        entity_kind: &str,
        custom_name: &str,
    ) -> Vec<ScriptEffect> {
        self.invoke(
            "on_entity_interact",
            (entity_kind.to_string(), custom_name.to_string()),
        )
    }

    /// Evaluates an arbitrary Rhai snippet (used by `studio-logic` `RunRhaiScript` nodes
    /// and declarative `BehaviorAction::RunRhaiHook`) and returns emitted [`ScriptEffect`]s.
    pub fn eval_snippet(&mut self, snippet: &str) -> Vec<ScriptEffect> {
        let trimmed = snippet.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let mut scope = Scope::new();
        if let Err(err) = self.engine.eval_with_scope::<Dynamic>(&mut scope, trimmed) {
            let err_str = err.to_string();
            self.last_error = Some(err_str.clone());
            self.push_log(format!("[rhai snippet] {err_str}"));
        }
        self.drain_effects()
    }

    /// Invokes an arbitrary zero-argument Rhai function defined in the active experience script.
    pub fn call_hook(&mut self, hook_name: &str) -> Vec<ScriptEffect> {
        let trimmed = hook_name.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        self.invoke(trimmed, ())
    }

    fn drain_effects(&mut self) -> Vec<ScriptEffect> {
        let effects = self
            .bus
            .lock()
            .map(|mut g| std::mem::take(&mut g.effects))
            .unwrap_or_default();
        for eff in &effects {
            if let ScriptEffect::Log(msg) = eff {
                self.push_log(format!("> {msg}"));
            }
        }
        effects
    }

    fn invoke(&mut self, fn_name: &str, args: impl rhai::FuncArgs) -> Vec<ScriptEffect> {
        if !self.defined_fns.contains(fn_name) {
            return Vec::new();
        }
        let Some(ast) = &self.ast else {
            return Vec::new();
        };
        let mut scope = Scope::new();
        if let Err(err) = self
            .engine
            .call_fn::<Dynamic>(&mut scope, ast, fn_name, args)
        {
            let err_str = err.to_string();
            // Ignore missing optional lifecycle hooks quietly
            if !err_str.contains("Function not found") {
                self.last_error = Some(err_str.clone());
                self.push_log(format!("[rhai runtime] {fn_name}: {err_str}"));
            }
        }
        self.drain_effects()
    }

    fn push_log(&mut self, line: String) {
        self.console_log.push(line);
        if self.console_log.len() > 80 {
            let drain = self.console_log.len() - 80;
            self.console_log.drain(0..drain);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_experience_script_triggers_dialogue_and_updates_vars() {
        let mut rt = ScriptRuntime::default();
        assert!(rt.last_error.is_none());

        let start_effects = rt.call_on_start();
        assert!(start_effects
            .iter()
            .any(|e| matches!(e, ScriptEffect::Log(_))));
        assert_eq!(rt.vars_snapshot().get("visits").map(String::as_str), Some("0"));

        let trig = rt.call_on_trigger_enter("Archway_Encounter_Zone");
        assert!(trig.contains(&ScriptEffect::ShowDialogue(0)));
        assert_eq!(rt.vars_snapshot().get("visits").map(String::as_str), Some("1"));

        let act = rt.call_on_dialogue_action("set_sunset");
        assert!(act.contains(&ScriptEffect::SetTimeOfDay(0.51)));
    }

    #[test]
    fn hot_reload_preserves_stability_on_syntax_error() {
        let mut rt = ScriptRuntime {
            source: "fn broken( { !!!".to_string(),
            ..Default::default()
        };
        assert!(rt.compile().is_err());
        assert!(rt.last_error.is_some());

        rt.source = r#"fn on_start() { set_var("ok", "yes"); }"#.to_string();
        assert!(rt.compile().is_ok());
        rt.call_on_start();
        assert_eq!(rt.vars_snapshot().get("ok").map(String::as_str), Some("yes"));
    }

    #[test]
    fn eval_snippet_runs_inline_script_and_emits_effects() {
        let mut rt = ScriptRuntime::default();
        let eff = rt.eval_snippet(r#"set_var("quest", "done"); set_time_of_day(0.75); log("hi");"#);
        assert!(eff.contains(&ScriptEffect::SetTimeOfDay(0.75)));
        assert!(eff.contains(&ScriptEffect::Log("hi".to_string())));
        assert_eq!(rt.vars_snapshot().get("quest").map(String::as_str), Some("done"));
    }

    #[test]
    fn real_mc_26_3_host_functions_emit_exact_effects() {
        let mut rt = ScriptRuntime::default();
        let eff = rt.eval_snippet(
            r#"
            run_command("weather clear");
            set_block(10, 64, -5, "minecraft:diamond_block");
            summon("minecraft:villager", 10.5, 65.0, -4.5, "Blacksmith");
            summon("minecraft:allay", 11, 66, -4);
            set_gamerule("doDaylightCycle", "false");
            set_gamerule("keepInventory", true);
            set_hud_layer("hotbar", false);
            set_postfx("Cinema 35mm");
            "#,
        );
        assert!(rt.last_error.is_none(), "unexpected error: {:?}", rt.last_error);
        assert_eq!(
            eff,
            vec![
                ScriptEffect::RunMcCommand("weather clear".to_string()),
                ScriptEffect::SetBlock {
                    pos: [10, 64, -5],
                    block_state: "minecraft:diamond_block".to_string(),
                },
                ScriptEffect::SummonEntity {
                    kind: "minecraft:villager".to_string(),
                    pos: [10.5, 65.0, -4.5],
                    custom_name: "Blacksmith".to_string(),
                },
                ScriptEffect::SummonEntity {
                    kind: "minecraft:allay".to_string(),
                    pos: [11.0, 66.0, -4.0],
                    custom_name: String::new(),
                },
                ScriptEffect::SetGamerule {
                    rule: "doDaylightCycle".to_string(),
                    value: "false".to_string(),
                },
                ScriptEffect::SetGamerule {
                    rule: "keepInventory".to_string(),
                    value: "true".to_string(),
                },
                ScriptEffect::SetVanillaHudVisible {
                    layer: "hotbar".to_string(),
                    visible: false,
                },
                ScriptEffect::SetPostFx("Cinema 35mm".to_string()),
            ]
        );
    }

    #[test]
    fn real_mc_26_3_block_break_and_entity_interact_hooks_fire_cleanly() {
        let script = r#"
            fn on_block_break(block_id, x, y, z) {
                if block_id == "minecraft:diamond_ore" {
                    set_block(x, y, z, "minecraft:torch");
                    run_command("say Found diamond at " + x + "," + y + "," + z);
                    set_postfx("Moody Cave");
                }
            }

            fn on_entity_interact(entity_kind, custom_name) {
                if entity_kind == "minecraft:villager" {
                    set_hud_layer("all", false);
                    summon("minecraft:iron_golem", 0, 64, 0, "Guard of " + custom_name);
                    set_gamerule("doMobSpawning", false);
                }
            }
        "#;

        let mut rt = ScriptRuntime::new(script);
        assert!(rt.last_error.is_none(), "compile error: {:?}", rt.last_error);

        // Non-matching block does nothing
        assert!(rt.call_on_block_break("minecraft:stone", 1, 60, 2).is_empty());

        // Matching diamond_ore emits exact effects
        let break_eff = rt.call_on_block_break("minecraft:diamond_ore", 4, 12, -9);
        assert_eq!(
            break_eff,
            vec![
                ScriptEffect::SetBlock {
                    pos: [4, 12, -9],
                    block_state: "minecraft:torch".to_string(),
                },
                ScriptEffect::RunMcCommand("say Found diamond at 4,12,-9".to_string()),
                ScriptEffect::SetPostFx("Moody Cave".to_string()),
            ]
        );

        // Entity interact hook passes both entity_kind and custom_name
        let ent_eff = rt.call_on_entity_interact("minecraft:villager", "Oakridge");
        assert_eq!(
            ent_eff,
            vec![
                ScriptEffect::SetVanillaHudVisible {
                    layer: "all".to_string(),
                    visible: false,
                },
                ScriptEffect::SummonEntity {
                    kind: "minecraft:iron_golem".to_string(),
                    pos: [0.0, 64.0, 0.0],
                    custom_name: "Guard of Oakridge".to_string(),
                },
                ScriptEffect::SetGamerule {
                    rule: "doMobSpawning".to_string(),
                    value: "false".to_string(),
                },
            ]
        );
        assert!(rt.last_error.is_none());
    }

    #[test]
    fn rhai_emit_and_on_event_hook() {
        let script = r#"
            fn on_start() {
                emit("quest_ready");
                emit_with("loot_dropped", #{ item: "ancient_relic", qty: 2 });
            }

            fn on_event(name, args) {
                if name == "player.level_up" {
                    log("Reached level " + args["level"]);
                    emit("level_celebration");
                }
            }
        "#;
        let mut rt = ScriptRuntime::new(script);
        assert!(rt.last_error.is_none(), "compile error: {:?}", rt.last_error);

        let start_eff = rt.call_on_start();
        let mut expected_args = BTreeMap::new();
        expected_args.insert("item".to_string(), "ancient_relic".to_string());
        expected_args.insert("qty".to_string(), "2".to_string());
        assert_eq!(
            start_eff,
            vec![
                ScriptEffect::Emit {
                    name: "quest_ready".to_string(),
                    args: BTreeMap::new(),
                },
                ScriptEffect::Emit {
                    name: "loot_dropped".to_string(),
                    args: expected_args,
                },
            ]
        );

        let mut ev_args = BTreeMap::new();
        ev_args.insert("level".to_string(), "5".to_string());
        let ev_eff = rt.call_on_event("player.level_up", &ev_args);
        assert_eq!(
            ev_eff,
            vec![
                ScriptEffect::Log("Reached level 5".to_string()),
                ScriptEffect::Emit {
                    name: "level_celebration".to_string(),
                    args: BTreeMap::new(),
                },
            ]
        );
        assert!(rt.last_error.is_none());
    }

    #[test]
    fn rhai_add_stat_effect() {
        let mut rt = ScriptRuntime::default();
        let eff = rt.eval_snippet(
            r#"
            add_stat("player", "hp", -12.5);
            add_stat("player", "gold", 50);
            start_quest("restless_crypt");
            advance_objective("restless_crypt", "kill_zombies", 1);
            give_item("health_potion", 3);
            spawn_prefab("zombie_grunt", 4.5, 64, -2.5);
            load_scene("crypt", "entry");
            save_game(2);
            load_game(2);
            "#,
        );
        assert!(rt.last_error.is_none(), "unexpected error: {:?}", rt.last_error);
        assert_eq!(
            eff,
            vec![
                ScriptEffect::ModifyStat {
                    target: "player".to_string(),
                    stat: "hp".to_string(),
                    delta: -12.5,
                },
                ScriptEffect::ModifyStat {
                    target: "player".to_string(),
                    stat: "gold".to_string(),
                    delta: 50.0,
                },
                ScriptEffect::StartQuest("restless_crypt".to_string()),
                ScriptEffect::AdvanceObjective {
                    quest: "restless_crypt".to_string(),
                    objective: "kill_zombies".to_string(),
                    amount: 1,
                },
                ScriptEffect::GiveItem {
                    item: "health_potion".to_string(),
                    count: 3,
                },
                ScriptEffect::SpawnPrefab {
                    prefab: "zombie_grunt".to_string(),
                    pos: [4.5, 64.0, -2.5],
                },
                ScriptEffect::LoadScene {
                    scene: "crypt".to_string(),
                    spawn: "entry".to_string(),
                },
                ScriptEffect::SaveGame(2),
                ScriptEffect::LoadGame(2),
            ]
        );
    }

    #[test]
    fn rhai_import_vars_visible_to_get_var() {
        let mut rt = ScriptRuntime::new(
            r#"
            fn on_start() {
                let hero = get_var("hero");
                let g = get_num("gold");
                set_num("gold", g + 25.0);
                log(hero + ":" + get_var("gold"));
            }
            "#,
        );
        assert!(rt.last_error.is_none());

        let mut incoming = BTreeMap::new();
        incoming.insert("hero".to_string(), "Alex".to_string());
        incoming.insert("gold".to_string(), "100".to_string());
        rt.import_vars(&incoming);

        let eff = rt.call_on_start();
        assert_eq!(eff, vec![ScriptEffect::Log("Alex:125".to_string())]);
        let exported = rt.export_vars();
        assert_eq!(exported.get("gold").map(String::as_str), Some("125"));
        assert_eq!(exported.get("hero").map(String::as_str), Some("Alex"));
    }

    #[test]
    fn rhai_paste_schematic_overloads_emit_exact_effects() {
        let mut rt = ScriptRuntime::default();
        let eff = rt.eval_snippet(
            r#"
            paste_schematic("Stone Archway", 4, 64, 8, 1);
            paste_schematic("Campfire Shrine", -3, 65, 12);
            paste_schematic("Wooden Watchtower", 0, 70, 0, -1, true, false, false);
            "#,
        );
        assert!(rt.last_error.is_none(), "unexpected error: {:?}", rt.last_error);
        assert_eq!(
            eff,
            vec![
                ScriptEffect::PasteSchematic {
                    schematic: "Stone Archway".to_string(),
                    origin: [4, 64, 8],
                    rotation: 1,
                    flip_x: false,
                    flip_z: false,
                    skip_air: true,
                },
                ScriptEffect::PasteSchematic {
                    schematic: "Campfire Shrine".to_string(),
                    origin: [-3, 65, 12],
                    rotation: 0,
                    flip_x: false,
                    flip_z: false,
                    skip_air: true,
                },
                ScriptEffect::PasteSchematic {
                    schematic: "Wooden Watchtower".to_string(),
                    origin: [0, 70, 0],
                    rotation: 3,
                    flip_x: true,
                    flip_z: false,
                    skip_air: false,
                },
            ]
        );
    }

    #[test]
    fn rhai_phase4_animation_moveset_and_combat_host_functions() {
        let mut rt = ScriptRuntime::default();
        let eff = rt.eval_snippet(
            r#"
            play_animation("Steve", "slash_01");
            play_animation_ex("Steve", "combat_idle", 0.25, true);
            play_animation_ex("Alex", "parry_pose", 0, false);
            trigger_action("Steve", "heavy_uppercut");
            set_moveset("Steve", "katana_master");
            apply_combat_hit("zombie_01", 18.5, 2.0, 4.5, -3.0);
            apply_combat_hit("dummy", 10, 0, 2, -1);
            "#,
        );
        assert!(rt.last_error.is_none(), "unexpected error: {:?}", rt.last_error);
        assert_eq!(
            eff,
            vec![
                ScriptEffect::PlayAnimation {
                    actor: "Steve".to_string(),
                    clip: "slash_01".to_string(),
                    blend_in: 0.15,
                    looping: false,
                },
                ScriptEffect::PlayAnimation {
                    actor: "Steve".to_string(),
                    clip: "combat_idle".to_string(),
                    blend_in: 0.25,
                    looping: true,
                },
                ScriptEffect::PlayAnimation {
                    actor: "Alex".to_string(),
                    clip: "parry_pose".to_string(),
                    blend_in: 0.0,
                    looping: false,
                },
                ScriptEffect::TriggerAction {
                    actor: "Steve".to_string(),
                    action: "heavy_uppercut".to_string(),
                },
                ScriptEffect::SetMoveset {
                    actor: "Steve".to_string(),
                    moveset: "katana_master".to_string(),
                },
                ScriptEffect::ApplyCombatHit {
                    target: "zombie_01".to_string(),
                    damage: 18.5,
                    knockback: [2.0, 4.5, -3.0],
                },
                ScriptEffect::ApplyCombatHit {
                    target: "dummy".to_string(),
                    damage: 10.0,
                    knockback: [0.0, 2.0, -1.0],
                },
            ]
        );
    }
}
