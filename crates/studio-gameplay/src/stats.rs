//! Player survival statistics: health, hunger, saturation, air, and extensible custom stats.

use crate::rules::GameRules;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum air supply in bubbles (10.0 = 10 full bubbles, ~15 seconds underwater).
pub const MAX_AIR: f32 = 10.0;

/// Live player vitals and custom numeric attributes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerStats {
    pub health: f32,
    pub hunger: f32,
    pub saturation: f32,
    pub air: f32,
    #[serde(default)]
    pub custom: BTreeMap<String, f32>,
}

impl Default for PlayerStats {
    fn default() -> Self {
        Self {
            health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            air: MAX_AIR,
            custom: BTreeMap::new(),
        }
    }
}

impl PlayerStats {
    /// Initializes full health, hunger, saturation, and air from `rules`.
    pub fn new(rules: &GameRules) -> Self {
        Self {
            health: rules.max_health,
            hunger: rules.max_hunger,
            saturation: (rules.max_hunger * 0.25).min(5.0),
            air: MAX_AIR,
            custom: BTreeMap::new(),
        }
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    /// Applies `amount` damage (clamped >= 0). Returns the actual health lost.
    pub fn damage(&mut self, amount: f32) -> f32 {
        let amt = amount.max(0.0);
        let prev = self.health;
        self.health = (self.health - amt).max(0.0);
        prev - self.health
    }

    /// Restores up to `amount` health capped at `rules.max_health`. Returns actual health gained.
    pub fn heal(&mut self, amount: f32, rules: &GameRules) -> f32 {
        if self.is_dead() {
            return 0.0;
        }
        let amt = amount.max(0.0);
        let prev = self.health;
        self.health = (self.health + amt).min(rules.max_health);
        self.health - prev
    }

    /// Consumes food restoring `hunger_points` and `saturation_points` (saturation capped at hunger).
    pub fn eat(&mut self, hunger_points: f32, saturation_points: f32, rules: &GameRules) {
        self.hunger = (self.hunger + hunger_points.max(0.0)).min(rules.max_hunger);
        self.saturation = (self.saturation + saturation_points.max(0.0)).min(self.hunger);
    }

    pub fn set_custom(&mut self, key: impl Into<String>, value: f32) {
        self.custom.insert(key.into(), value);
    }

    pub fn get_custom(&self, key: &str) -> f32 {
        self.custom.get(key).copied().unwrap_or(0.0)
    }

    /// Advances hunger drain, natural health regeneration, and starvation over `dt` seconds.
    pub fn tick(&mut self, dt: f32, rules: &GameRules, sprinting: bool) {
        let dt = dt.max(0.0);
        if dt == 0.0 {
            return;
        }
        self.health = self.health.clamp(0.0, rules.max_health);
        self.hunger = self.hunger.clamp(0.0, rules.max_hunger);
        self.saturation = self.saturation.clamp(0.0, self.hunger);

        if self.is_dead() {
            return;
        }

        // 1. Hunger & saturation drain
        if rules.hunger_drain_per_minute > 0.0 {
            let sprint_mult = if sprinting { 2.5 } else { 1.0 };
            let drain = (rules.hunger_drain_per_minute / 60.0) * sprint_mult * dt;
            if self.saturation >= drain {
                self.saturation -= drain;
            } else {
                let rem = drain - self.saturation;
                self.saturation = 0.0;
                self.hunger = (self.hunger - rem).max(0.0);
            }
        }

        // 2. Natural regeneration when well-fed (>= 90% hunger, vanilla 18/20)
        if rules.natural_regen
            && self.health < rules.max_health
            && self.hunger >= rules.max_hunger * 0.9
        {
            let regen = (0.5 * dt).min(rules.max_health - self.health);
            self.health += regen;
            if rules.hunger_drain_per_minute > 0.0 {
                let cost = regen * 0.6;
                if self.saturation >= cost {
                    self.saturation -= cost;
                } else {
                    let rem = cost - self.saturation;
                    self.saturation = 0.0;
                    self.hunger = (self.hunger - rem).max(0.0);
                }
            }
        }

        // 3. Starvation at 0 hunger (drains down to 1.0 HP on Normal, 0 on Hard)
        if self.hunger <= 0.0 && rules.hunger_drain_per_minute > 0.0 && rules.difficulty >= 1 {
            let floor = match rules.difficulty {
                1 => (rules.max_health * 0.5).min(10.0),
                2 => 1.0,
                _ => 0.0,
            };
            if self.health > floor {
                self.health = (self.health - 0.25 * dt).max(floor);
            }
        }
    }

    /// Extended tick that also updates underwater air supply and returns any drowning damage taken.
    pub fn tick_with_submerged(
        &mut self,
        dt: f32,
        rules: &GameRules,
        sprinting: bool,
        head_submerged: bool,
    ) -> f32 {
        self.tick(dt, rules, sprinting);
        let dt = dt.max(0.0);
        if head_submerged {
            self.air = (self.air - (MAX_AIR / 15.0) * dt).max(0.0);
            if self.air <= 0.0 && !self.is_dead() {
                return self.damage(2.0 * dt);
            }
        } else {
            self.air = (self.air + 4.0 * dt).min(MAX_AIR);
        }
        0.0
    }
}
