//! Embedded Rhai scripting runtime for MC Rust Studio experiences.
//!
//! Enables instant hot-reloadable narrative logic, NPC triggers, quest state variables,
//! cutscene transitions, lighting changes, and custom experience rules without recompiling Rust.

use rhai::{AST, Dynamic, Engine, Scope};
use std::collections::BTreeMap;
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
}

fn dynamic_to_f32(val: Dynamic) -> f32 {
    if let Ok(f) = val.as_float() {
        f as f32
    } else if let Ok(i) = val.as_int() {
        i as f32
    } else {
        0.0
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

        let mut rt = Self {
            engine,
            ast: None,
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
}
