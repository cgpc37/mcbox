//! Data-driven stats, status effects, and XP level curves for the V8 RPG core.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How a [`StatDef`] is presented on the in-game HUD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatHud {
    Hidden,
    #[default]
    Bar,
    Counter,
}

impl StatHud {
    pub const ALL: [Self; 3] = [Self::Hidden, Self::Bar, Self::Counter];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hidden => "Hidden",
            Self::Bar => "Bar",
            Self::Counter => "Counter",
        }
    }
}

/// Creator-authored definition of a numeric RPG stat (e.g. HP, Mana, Stamina, Gold, XP, Level).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatDef {
    pub id: String,
    pub display_name: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub regen_per_s: f64,
    pub color_rgb: [u8; 3],
    pub hud: StatHud,
}

impl Default for StatDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            min: 0.0,
            max: 100.0,
            default: 100.0,
            regen_per_s: 0.0,
            color_rgb: [220, 64, 64],
            hud: StatHud::Bar,
        }
    }
}

/// Stat cap/regen modifier applied while a [`StatusEffectDef`] is active.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatModifier {
    pub stat: String,
    /// Flat bonus added to the stat's effective maximum (may be negative).
    pub flat_max: f64,
    /// Fractional multiplier applied to effective maximum (`0.2` = +20%, `-0.25` = -25%).
    pub mult_max: f64,
    /// Bonus regeneration per second added while active.
    pub regen_bonus: f64,
}

/// Per-second stat change ticked while a [`StatusEffectDef`] is active (e.g. poison or regen).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatDelta {
    pub stat: String,
    pub per_s: f64,
}

/// Creator-authored status effect definition (buffs, debuffs, damage-over-time, HoTs).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusEffectDef {
    pub id: String,
    pub display_name: String,
    pub duration_s: f32,
    pub modifiers: Vec<StatModifier>,
    pub tick: Vec<StatDelta>,
}

impl Default for StatusEffectDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            duration_s: 5.0,
            modifiers: Vec::new(),
            tick: Vec::new(),
        }
    }
}

/// Live instance of a status effect ticking on a [`StatBlock`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActiveEffect {
    pub id: String,
    pub display_name: String,
    pub remaining_s: f32,
    pub modifiers: Vec<StatModifier>,
    pub tick: Vec<StatDelta>,
}

/// Observable delta produced when a stat value changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatChange {
    pub stat: String,
    pub old: f64,
    pub new: f64,
    pub delta: f64,
}

/// Runtime stat values and active status effects for the player or an entity prefab instance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatBlock {
    pub values: BTreeMap<String, f64>,
    pub effects: Vec<ActiveEffect>,
}

impl StatBlock {
    /// Creates a new [`StatBlock`] initialized to every [`StatDef`]'s clamped default value.
    pub fn new(defs: &[StatDef]) -> Self {
        let mut values = BTreeMap::new();
        for def in defs {
            let lo = def.min.min(def.max);
            let hi = def.min.max(def.max);
            values.insert(def.id.clone(), def.default.clamp(lo, hi));
        }
        Self {
            values,
            effects: Vec::new(),
        }
    }

    /// Reads a stat value, returning `0.0` if absent.
    pub fn get(&self, id: &str) -> f64 {
        self.values.get(id).copied().unwrap_or(0.0)
    }

    /// Computes the effective maximum for `id` taking all active [`StatModifier`]s into account.
    pub fn effective_max(&self, defs: &[StatDef], id: &str) -> f64 {
        let Some(def) = defs.iter().find(|d| d.id == id) else {
            return 0.0;
        };
        let mut flat = 0.0;
        let mut mult = 0.0;
        for fx in &self.effects {
            for m in &fx.modifiers {
                if m.stat == id {
                    flat += m.flat_max;
                    mult += m.mult_max;
                }
            }
        }
        let scale = (1.0 + mult).max(0.0);
        ((def.max + flat) * scale).max(def.min)
    }

    /// Sets `id` to `value`, clamping to `[min, effective_max]` when `id` is defined in `defs`.
    pub fn set(&mut self, defs: &[StatDef], id: &str, value: f64) -> StatChange {
        let old = self.get(id);
        let clamped = if let Some(def) = defs.iter().find(|d| d.id == id) {
            let hi = self.effective_max(defs, id);
            let lo = def.min.min(hi);
            value.clamp(lo, hi)
        } else {
            value
        };
        self.values.insert(id.to_string(), clamped);
        StatChange {
            stat: id.to_string(),
            old,
            new: clamped,
            delta: clamped - old,
        }
    }

    /// Adds `delta` to `id` with clamping and returns the resulting [`StatChange`].
    pub fn add(&mut self, defs: &[StatDef], id: &str, delta: f64) -> StatChange {
        let old = self.get(id);
        self.set(defs, id, old + delta)
    }

    /// Applies (or refreshes) a [`StatusEffectDef`] on this stat block.
    pub fn apply_effect(&mut self, def: &StatusEffectDef) {
        if def.duration_s <= 0.0 {
            return;
        }
        if let Some(existing) = self.effects.iter_mut().find(|e| e.id == def.id) {
            existing.remaining_s = existing.remaining_s.max(def.duration_s);
            existing.display_name = def.display_name.clone();
            existing.modifiers = def.modifiers.clone();
            existing.tick = def.tick.clone();
        } else {
            self.effects.push(ActiveEffect {
                id: def.id.clone(),
                display_name: def.display_name.clone(),
                remaining_s: def.duration_s,
                modifiers: def.modifiers.clone(),
                tick: def.tick.clone(),
            });
        }
    }

    /// Advances passive regeneration, active status effect ticks, and expiration by `dt` seconds.
    pub fn tick(&mut self, defs: &[StatDef], dt: f32) -> Vec<StatChange> {
        if dt <= 0.0 {
            return Vec::new();
        }

        let mut net_deltas: BTreeMap<String, f64> = BTreeMap::new();
        let dt_f64 = f64::from(dt);

        // 1. Base stat passive regen
        for def in defs {
            if def.regen_per_s.abs() > 1e-12 {
                *net_deltas.entry(def.id.clone()).or_insert(0.0) += def.regen_per_s * dt_f64;
            }
        }

        // 2. Active status effects (regen bonus + tick deltas scaled to active portion of dt)
        for fx in &mut self.effects {
            let active_dt = f64::from(dt.min(fx.remaining_s.max(0.0)));
            if active_dt > 0.0 {
                for m in &fx.modifiers {
                    if m.regen_bonus.abs() > 1e-12 {
                        *net_deltas.entry(m.stat.clone()).or_insert(0.0) +=
                            m.regen_bonus * active_dt;
                    }
                }
                for td in &fx.tick {
                    if td.per_s.abs() > 1e-12 {
                        *net_deltas.entry(td.stat.clone()).or_insert(0.0) += td.per_s * active_dt;
                    }
                }
            }
            fx.remaining_s -= dt;
        }

        let mut changes = Vec::new();
        for (stat, delta) in net_deltas {
            let ch = self.add(defs, &stat, delta);
            if ch.delta.abs() > 1e-9 {
                changes.push(ch);
            }
        }

        // 3. Remove expired effects and re-clamp any stats whose effective max shrank
        let before_len = self.effects.len();
        self.effects.retain(|e| e.remaining_s > 0.0);
        if self.effects.len() != before_len {
            for def in defs {
                let cur = self.get(&def.id);
                let hi = self.effective_max(defs, &def.id);
                if cur > hi + 1e-9 {
                    let ch = self.set(defs, &def.id, hi);
                    if ch.delta.abs() > 1e-9 {
                        changes.push(ch);
                    }
                }
            }
        }

        changes
    }
}

/// Exponential XP-to-level progression curve (`level 1` starts at `0 XP`, `level 2` at `base XP`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelCurve {
    pub xp_stat: String,
    pub level_stat: String,
    pub base: f64,
    pub growth: f64,
}

impl Default for LevelCurve {
    fn default() -> Self {
        Self {
            xp_stat: "xp".to_string(),
            level_stat: "level".to_string(),
            base: 100.0,
            growth: 1.5,
        }
    }
}

impl LevelCurve {
    /// Total cumulative XP required to reach `level` (`level <= 1` requires `0.0`).
    pub fn xp_for_level(&self, level: u32) -> f64 {
        if level <= 1 {
            return 0.0;
        }
        let mut total = 0.0;
        let mut step = self.base.max(1.0);
        let growth = self.growth.max(1.0);
        for _ in 1..level {
            total += step;
            step *= growth;
        }
        total
    }

    /// Computes the character level (minimum `1`) corresponding to cumulative `xp`.
    pub fn level_for_xp(&self, xp: f64) -> u32 {
        if !xp.is_finite() || xp < 0.0 {
            return 1;
        }
        let mut level = 1u32;
        let mut needed = 0.0;
        let mut step = self.base.max(1.0);
        let growth = self.growth.max(1.0);
        while level < 999 && xp + 1e-9 >= needed + step {
            needed += step;
            step *= growth;
            level += 1;
        }
        level
    }
}
