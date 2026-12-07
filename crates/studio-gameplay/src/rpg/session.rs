//! Persisted [`RpgProject`] document (`extensions["rpg"]`), starter fantasy RPG content,
//! validation, and pure runtime [`RpgSession`] simulation.

use crate::rpg::items::{
    Inventory, ItemDef, ItemStack, ItemUse, LootEntry, LootTable, ShopDef, ShopOffer, splitmix64,
};
use crate::rpg::npc_fsm::{FsmAgent, FsmConfig, FsmOutput, FsmPerception, FsmState};
use crate::rpg::prefab::{PrefabDef, PrefabVisual, SpawnerDef};
use crate::rpg::quests::{
    ObjectiveDef, ObjectiveKind, QuestDef, QuestOutcome, QuestSignal, QuestStage, QuestTracker,
    Reward,
};
use crate::rpg::stats::{
    LevelCurve, StatBlock, StatChange, StatDef, StatDelta, StatHud, StatModifier, StatusEffectDef,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Key used inside `Sequence.extensions` when persisting [`RpgProject`].
pub const RPG_EXTENSION_KEY: &str = "rpg";

/// Complete data-driven RPG project authored by creators without writing Rust.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RpgProject {
    pub stats: Vec<StatDef>,
    pub status_effects: Vec<StatusEffectDef>,
    pub level_curve: LevelCurve,
    pub items: Vec<ItemDef>,
    pub loot_tables: Vec<LootTable>,
    pub shops: Vec<ShopDef>,
    pub quests: Vec<QuestDef>,
    pub prefabs: Vec<PrefabDef>,
    pub spawners: Vec<SpawnerDef>,
    pub player_inventory_capacity: usize,
}

impl Default for RpgProject {
    fn default() -> Self {
        Self {
            stats: Vec::new(),
            status_effects: Vec::new(),
            level_curve: LevelCurve::default(),
            items: Vec::new(),
            loot_tables: Vec::new(),
            shops: Vec::new(),
            quests: Vec::new(),
            prefabs: Vec::new(),
            spawners: Vec::new(),
            player_inventory_capacity: 27,
        }
    }
}

impl RpgProject {
    /// Loads [`RpgProject`] from `Sequence.extensions`, returning defaults if absent or invalid.
    pub fn from_extensions(extensions: &BTreeMap<String, serde_json::Value>) -> Self {
        extensions
            .get(RPG_EXTENSION_KEY)
            .and_then(|v| serde_json::from_value::<Self>(v.clone()).ok())
            .unwrap_or_default()
    }

    /// Persists this [`RpgProject`] into `Sequence.extensions` under [`RPG_EXTENSION_KEY`].
    pub fn write_extensions(&self, extensions: &mut BTreeMap<String, serde_json::Value>) {
        if let Ok(val) = serde_json::to_value(self) {
            extensions.insert(RPG_EXTENSION_KEY.to_string(), val);
        }
    }

    pub fn stat(&self, id: &str) -> Option<&StatDef> {
        self.stats.iter().find(|s| s.id == id)
    }

    pub fn status_effect(&self, id: &str) -> Option<&StatusEffectDef> {
        self.status_effects.iter().find(|e| e.id == id)
    }

    pub fn item(&self, id: &str) -> Option<&ItemDef> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn loot_table(&self, id: &str) -> Option<&LootTable> {
        self.loot_tables.iter().find(|l| l.id == id)
    }

    pub fn shop(&self, id: &str) -> Option<&ShopDef> {
        self.shops.iter().find(|s| s.id == id)
    }

    pub fn quest(&self, id: &str) -> Option<&QuestDef> {
        self.quests.iter().find(|q| q.id == id)
    }

    pub fn prefab(&self, id: &str) -> Option<&PrefabDef> {
        self.prefabs.iter().find(|p| p.id == id)
    }

    /// Validates all cross-references (stats, status effects, items, loot tables, shops, quests,
    /// prefabs, spawners) and returns human-readable error strings. Empty means valid.
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();

        let stat_ids = collect_unique_ids(
            self.stats.iter().map(|s| s.id.as_str()),
            "Stat",
            &mut errors,
        );
        let fx_ids = collect_unique_ids(
            self.status_effects.iter().map(|e| e.id.as_str()),
            "StatusEffect",
            &mut errors,
        );
        let item_ids = collect_unique_ids(
            self.items.iter().map(|i| i.id.as_str()),
            "Item",
            &mut errors,
        );
        let loot_ids = collect_unique_ids(
            self.loot_tables.iter().map(|l| l.id.as_str()),
            "LootTable",
            &mut errors,
        );
        let _shop_ids = collect_unique_ids(
            self.shops.iter().map(|s| s.id.as_str()),
            "Shop",
            &mut errors,
        );
        let quest_ids = collect_unique_ids(
            self.quests.iter().map(|q| q.id.as_str()),
            "Quest",
            &mut errors,
        );
        let prefab_ids = collect_unique_ids(
            self.prefabs.iter().map(|p| p.id.as_str()),
            "Prefab",
            &mut errors,
        );
        let _spawner_ids = collect_unique_ids(
            self.spawners.iter().map(|s| s.id.as_str()),
            "Spawner",
            &mut errors,
        );

        // Level curve stats (only checked if the project defines stats)
        if !self.stats.is_empty() {
            if !self.level_curve.xp_stat.is_empty()
                && !stat_ids.contains(self.level_curve.xp_stat.as_str())
            {
                errors.push(format!(
                    "LevelCurve references missing xp_stat '{}'",
                    self.level_curve.xp_stat
                ));
            }
            if !self.level_curve.level_stat.is_empty()
                && !stat_ids.contains(self.level_curve.level_stat.as_str())
            {
                errors.push(format!(
                    "LevelCurve references missing level_stat '{}'",
                    self.level_curve.level_stat
                ));
            }
        }

        for fx in &self.status_effects {
            for m in &fx.modifiers {
                if !stat_ids.contains(m.stat.as_str()) {
                    errors.push(format!(
                        "StatusEffect '{}' modifier references missing stat '{}'",
                        fx.id, m.stat
                    ));
                }
            }
            for t in &fx.tick {
                if !stat_ids.contains(t.stat.as_str()) {
                    errors.push(format!(
                        "StatusEffect '{}' tick references missing stat '{}'",
                        fx.id, t.stat
                    ));
                }
            }
        }

        for item in &self.items {
            match &item.on_use {
                ItemUse::ModifyStat { stat, .. } => {
                    if !stat_ids.contains(stat.as_str()) {
                        errors.push(format!(
                            "Item '{}' on_use references missing stat '{}'",
                            item.id, stat
                        ));
                    }
                }
                ItemUse::ApplyEffect(fx) => {
                    if !fx_ids.contains(fx.as_str()) {
                        errors.push(format!(
                            "Item '{}' on_use references missing status effect '{}'",
                            item.id, fx
                        ));
                    }
                }
                ItemUse::None | ItemUse::EmitEvent(_) | ItemUse::RunRhai(_) => {}
            }
        }

        for table in &self.loot_tables {
            for entry in &table.entries {
                if !item_ids.contains(entry.item.as_str()) {
                    errors.push(format!(
                        "LootTable '{}' references missing item '{}'",
                        table.id, entry.item
                    ));
                }
            }
        }

        for shop in &self.shops {
            if !stat_ids.contains(shop.currency_stat.as_str()) {
                errors.push(format!(
                    "Shop '{}' references missing currency stat '{}'",
                    shop.id, shop.currency_stat
                ));
            }
            for offer in &shop.offers {
                if !item_ids.contains(offer.item.as_str()) {
                    errors.push(format!(
                        "Shop '{}' offer references missing item '{}'",
                        shop.id, offer.item
                    ));
                }
            }
        }

        for quest in &self.quests {
            for pre in &quest.prerequisites {
                if !quest_ids.contains(pre.as_str()) {
                    errors.push(format!(
                        "Quest '{}' references missing prerequisite quest '{}'",
                        quest.id, pre
                    ));
                }
            }
            for stage in &quest.stages {
                for obj in &stage.objectives {
                    if let ObjectiveKind::Collect { item, .. } = &obj.kind
                        && !item_ids.contains(item.as_str())
                    {
                        errors.push(format!(
                            "Quest '{}' objective '{}' references missing item '{}'",
                            quest.id, obj.id, item
                        ));
                    }
                }
            }
            for reward in &quest.rewards {
                match reward {
                    Reward::Item { item, .. } => {
                        if !item_ids.contains(item.as_str()) {
                            errors.push(format!(
                                "Quest '{}' reward references missing item '{}'",
                                quest.id, item
                            ));
                        }
                    }
                    Reward::Stat { stat, .. } => {
                        if !stat_ids.contains(stat.as_str()) {
                            errors.push(format!(
                                "Quest '{}' reward references missing stat '{}'",
                                quest.id, stat
                            ));
                        }
                    }
                    Reward::Event(_) => {}
                }
            }
        }

        for prefab in &self.prefabs {
            if let Some(lt) = &prefab.loot_table
                && !lt.is_empty()
                && !loot_ids.contains(lt.as_str())
            {
                errors.push(format!(
                    "Prefab '{}' references missing loot table '{}'",
                    prefab.id, lt
                ));
            }
            for stat_key in prefab.stats.keys() {
                if !stat_ids.contains(stat_key.as_str()) {
                    errors.push(format!(
                        "Prefab '{}' stat override references missing stat '{}'",
                        prefab.id, stat_key
                    ));
                }
            }
        }

        for spawner in &self.spawners {
            if !prefab_ids.contains(spawner.prefab.as_str()) {
                errors.push(format!(
                    "Spawner '{}' references missing prefab '{}'",
                    spawner.id, spawner.prefab
                ));
            }
        }

        errors
    }

    /// Built-in starter fantasy RPG template ("Emerald Vale"):
    /// HP/Mana/Stamina/Gold/XP/Level, 3 status effects, 8 items, 2 loot tables, 1 shop,
    /// 2 quests, 3 prefabs (`zombie_grunt`, `skeleton_archer`, `villager_quest_giver`), and 2 spawners.
    pub fn starter_fantasy() -> Self {
        let stats = vec![
            StatDef {
                id: "hp".to_string(),
                display_name: "Health".to_string(),
                min: 0.0,
                max: 100.0,
                default: 100.0,
                regen_per_s: 0.5,
                color_rgb: [224, 58, 58],
                hud: StatHud::Bar,
            },
            StatDef {
                id: "mana".to_string(),
                display_name: "Mana".to_string(),
                min: 0.0,
                max: 50.0,
                default: 50.0,
                regen_per_s: 2.0,
                color_rgb: [62, 144, 238],
                hud: StatHud::Bar,
            },
            StatDef {
                id: "stamina".to_string(),
                display_name: "Stamina".to_string(),
                min: 0.0,
                max: 100.0,
                default: 100.0,
                regen_per_s: 8.0,
                color_rgb: [76, 206, 92],
                hud: StatHud::Bar,
            },
            StatDef {
                id: "gold".to_string(),
                display_name: "Gold".to_string(),
                min: 0.0,
                max: 999_999.0,
                default: 25.0,
                regen_per_s: 0.0,
                color_rgb: [248, 208, 62],
                hud: StatHud::Counter,
            },
            StatDef {
                id: "xp".to_string(),
                display_name: "XP".to_string(),
                min: 0.0,
                max: 999_999.0,
                default: 0.0,
                regen_per_s: 0.0,
                color_rgb: [138, 234, 72],
                hud: StatHud::Counter,
            },
            StatDef {
                id: "level".to_string(),
                display_name: "Level".to_string(),
                min: 1.0,
                max: 99.0,
                default: 1.0,
                regen_per_s: 0.0,
                color_rgb: [82, 224, 236],
                hud: StatHud::Counter,
            },
        ];

        let status_effects = vec![
            StatusEffectDef {
                id: "regeneration".to_string(),
                display_name: "Regeneration".to_string(),
                duration_s: 6.0,
                modifiers: Vec::new(),
                tick: vec![StatDelta {
                    stat: "hp".to_string(),
                    per_s: 4.0,
                }],
            },
            StatusEffectDef {
                id: "poison".to_string(),
                display_name: "Crypt Poison".to_string(),
                duration_s: 5.0,
                modifiers: Vec::new(),
                tick: vec![StatDelta {
                    stat: "hp".to_string(),
                    per_s: -3.0,
                }],
            },
            StatusEffectDef {
                id: "iron_skin".to_string(),
                display_name: "Iron Skin".to_string(),
                duration_s: 15.0,
                modifiers: vec![StatModifier {
                    stat: "hp".to_string(),
                    flat_max: 25.0,
                    mult_max: 0.0,
                    regen_bonus: 1.0,
                }],
                tick: Vec::new(),
            },
        ];

        let items = vec![
            ItemDef {
                id: "health_potion".to_string(),
                display_name: "Health Potion".to_string(),
                icon_mc_item: "minecraft:potion".to_string(),
                stackable: true,
                max_stack: 16,
                value: 20,
                on_use: ItemUse::ModifyStat {
                    stat: "hp".to_string(),
                    delta: 35.0,
                },
                consumable: true,
                tags: vec!["potion".to_string(), "consumable".to_string()],
            },
            ItemDef {
                id: "mana_elixir".to_string(),
                display_name: "Mana Elixir".to_string(),
                icon_mc_item: "minecraft:honey_bottle".to_string(),
                stackable: true,
                max_stack: 16,
                value: 25,
                on_use: ItemUse::ModifyStat {
                    stat: "mana".to_string(),
                    delta: 30.0,
                },
                consumable: true,
                tags: vec!["potion".to_string(), "consumable".to_string()],
            },
            ItemDef {
                id: "regen_stew".to_string(),
                display_name: "Hearty Stew".to_string(),
                icon_mc_item: "minecraft:mushroom_stew".to_string(),
                stackable: true,
                max_stack: 8,
                value: 30,
                on_use: ItemUse::ApplyEffect("regeneration".to_string()),
                consumable: true,
                tags: vec!["food".to_string(), "consumable".to_string()],
            },
            ItemDef {
                id: "iron_sword".to_string(),
                display_name: "Iron Broadsword".to_string(),
                icon_mc_item: "minecraft:iron_sword".to_string(),
                stackable: false,
                max_stack: 1,
                value: 60,
                on_use: ItemUse::EmitEvent("weapon.swing".to_string()),
                consumable: false,
                tags: vec!["weapon".to_string(), "melee".to_string()],
            },
            ItemDef {
                id: "hunter_bow".to_string(),
                display_name: "Hunter's Bow".to_string(),
                icon_mc_item: "minecraft:bow".to_string(),
                stackable: false,
                max_stack: 1,
                value: 75,
                on_use: ItemUse::EmitEvent("weapon.shoot".to_string()),
                consumable: false,
                tags: vec!["weapon".to_string(), "ranged".to_string()],
            },
            ItemDef {
                id: "ancient_relic".to_string(),
                display_name: "Ancient Relic".to_string(),
                icon_mc_item: "minecraft:nether_star".to_string(),
                stackable: true,
                max_stack: 16,
                value: 150,
                on_use: ItemUse::EmitEvent("relic.inspect".to_string()),
                consumable: false,
                tags: vec!["quest".to_string(), "relic".to_string()],
            },
            ItemDef {
                id: "rotten_fang".to_string(),
                display_name: "Crypt Fang".to_string(),
                icon_mc_item: "minecraft:bone".to_string(),
                stackable: true,
                max_stack: 64,
                value: 8,
                on_use: ItemUse::None,
                consumable: false,
                tags: vec!["loot".to_string(), "trophy".to_string()],
            },
            ItemDef {
                id: "emerald_key".to_string(),
                display_name: "Emerald Crypt Key".to_string(),
                icon_mc_item: "minecraft:emerald".to_string(),
                stackable: true,
                max_stack: 16,
                value: 45,
                on_use: ItemUse::EmitEvent("crypt.unlock".to_string()),
                consumable: false,
                tags: vec!["key".to_string(), "quest".to_string()],
            },
        ];

        let loot_tables = vec![
            LootTable {
                id: "zombie_loot".to_string(),
                rolls: 2,
                entries: vec![
                    LootEntry {
                        item: "rotten_fang".to_string(),
                        weight: 5.0,
                        min: 1,
                        max: 2,
                    },
                    LootEntry {
                        item: "health_potion".to_string(),
                        weight: 2.0,
                        min: 1,
                        max: 1,
                    },
                    LootEntry {
                        item: "ancient_relic".to_string(),
                        weight: 1.0,
                        min: 1,
                        max: 1,
                    },
                ],
            },
            LootTable {
                id: "skeleton_loot".to_string(),
                rolls: 2,
                entries: vec![
                    LootEntry {
                        item: "rotten_fang".to_string(),
                        weight: 4.0,
                        min: 1,
                        max: 3,
                    },
                    LootEntry {
                        item: "mana_elixir".to_string(),
                        weight: 2.0,
                        min: 1,
                        max: 1,
                    },
                    LootEntry {
                        item: "emerald_key".to_string(),
                        weight: 1.0,
                        min: 1,
                        max: 1,
                    },
                ],
            },
        ];

        let shops = vec![ShopDef {
            id: "village_elder_shop".to_string(),
            display_name: "Emerald Vale Apothecary".to_string(),
            currency_stat: "gold".to_string(),
            offers: vec![
                ShopOffer {
                    item: "health_potion".to_string(),
                    buy_price: 20,
                    sell_price: 10,
                    stock: None,
                },
                ShopOffer {
                    item: "mana_elixir".to_string(),
                    buy_price: 25,
                    sell_price: 12,
                    stock: None,
                },
                ShopOffer {
                    item: "regen_stew".to_string(),
                    buy_price: 30,
                    sell_price: 15,
                    stock: Some(5),
                },
                ShopOffer {
                    item: "iron_sword".to_string(),
                    buy_price: 60,
                    sell_price: 30,
                    stock: Some(2),
                },
                ShopOffer {
                    item: "rotten_fang".to_string(),
                    buy_price: 15,
                    sell_price: 8,
                    stock: None,
                },
            ],
        }];

        let quests = vec![
            QuestDef {
                id: "restless_crypt".to_string(),
                title: "The Restless Crypt".to_string(),
                description:
                    "Undead stir beneath Emerald Vale. Speak with the Village Elder and purge the crypt."
                        .to_string(),
                prerequisites: Vec::new(),
                stages: vec![
                    QuestStage {
                        id: "talk_elder".to_string(),
                        text: "Consult the Village Elder".to_string(),
                        objectives: vec![ObjectiveDef {
                            id: "speak_elder".to_string(),
                            text: "Speak with the Village Elder".to_string(),
                            kind: ObjectiveKind::TalkTo {
                                npc: "villager_quest_giver".to_string(),
                            },
                            optional: false,
                        }],
                    },
                    QuestStage {
                        id: "clear_crypt".to_string(),
                        text: "Cleanse the Emerald Crypt".to_string(),
                        objectives: vec![
                            ObjectiveDef {
                                id: "slay_zombies".to_string(),
                                text: "Slay Crypt Zombies".to_string(),
                                kind: ObjectiveKind::Kill {
                                    entity_or_prefab: "zombie_grunt".to_string(),
                                    count: 3,
                                },
                                optional: false,
                            },
                            ObjectiveDef {
                                id: "find_relic".to_string(),
                                text: "Recover an Ancient Relic".to_string(),
                                kind: ObjectiveKind::Collect {
                                    item: "ancient_relic".to_string(),
                                    count: 1,
                                },
                                optional: false,
                            },
                        ],
                    },
                    QuestStage {
                        id: "return_elder".to_string(),
                        text: "Report back to the Village Elder".to_string(),
                        objectives: vec![ObjectiveDef {
                            id: "turn_in_elder".to_string(),
                            text: "Return to the Village Elder".to_string(),
                            kind: ObjectiveKind::TalkTo {
                                npc: "villager_quest_giver".to_string(),
                            },
                            optional: false,
                        }],
                    },
                ],
                rewards: vec![
                    Reward::Stat {
                        stat: "gold".to_string(),
                        delta: 50.0,
                    },
                    Reward::Stat {
                        stat: "xp".to_string(),
                        delta: 100.0,
                    },
                    Reward::Item {
                        item: "emerald_key".to_string(),
                        count: 1,
                    },
                    Reward::Event("quest.restless_crypt.done".to_string()),
                ],
                auto_start: true,
            },
            QuestDef {
                id: "archers_ridge".to_string(),
                title: "Skeletons on the Ridge".to_string(),
                description:
                    "Skeleton archers watch the northern cliffs. Clear them out to secure the road."
                        .to_string(),
                prerequisites: vec!["restless_crypt".to_string()],
                stages: vec![QuestStage {
                    id: "hunt_archers".to_string(),
                    text: "Eliminate the ridge archers".to_string(),
                    objectives: vec![ObjectiveDef {
                        id: "slay_archers".to_string(),
                        text: "Defeat Skeleton Archers".to_string(),
                        kind: ObjectiveKind::Kill {
                            entity_or_prefab: "skeleton_archer".to_string(),
                            count: 2,
                        },
                        optional: false,
                    }],
                }],
                rewards: vec![
                    Reward::Stat {
                        stat: "gold".to_string(),
                        delta: 80.0,
                    },
                    Reward::Stat {
                        stat: "xp".to_string(),
                        delta: 150.0,
                    },
                    Reward::Item {
                        item: "hunter_bow".to_string(),
                        count: 1,
                    },
                ],
                auto_start: false,
            },
        ];

        let mut zombie_stats = BTreeMap::new();
        zombie_stats.insert("hp".to_string(), 30.0);

        let mut skeleton_stats = BTreeMap::new();
        skeleton_stats.insert("hp".to_string(), 25.0);

        let mut elder_stats = BTreeMap::new();
        elder_stats.insert("hp".to_string(), 100.0);

        let prefabs = vec![
            PrefabDef {
                id: "zombie_grunt".to_string(),
                display_name: "Crypt Zombie".to_string(),
                visual: PrefabVisual::McEntity {
                    kind: "minecraft:zombie".to_string(),
                },
                stats: zombie_stats,
                fsm: Some(FsmConfig {
                    aggro_radius: 10.0,
                    leash_radius: 18.0,
                    attack_range: 2.2,
                    attack_cooldown_s: 1.1,
                    attack_damage: 6.0,
                    flee_below_hp_frac: 0.0,
                    move_speed: 3.2,
                    patrol: vec![[16.0, 64.0, 20.0], [22.0, 64.0, 24.0]],
                }),
                loot_table: Some("zombie_loot".to_string()),
                dialogue: None,
                on_interact_event: None,
                on_death_event: Some("zombie.slain".to_string()),
                respawn_s: Some(25.0),
            },
            PrefabDef {
                id: "skeleton_archer".to_string(),
                display_name: "Skeleton Archer".to_string(),
                visual: PrefabVisual::McEntity {
                    kind: "minecraft:skeleton".to_string(),
                },
                stats: skeleton_stats,
                fsm: Some(FsmConfig {
                    aggro_radius: 14.0,
                    leash_radius: 22.0,
                    attack_range: 7.0,
                    attack_cooldown_s: 1.6,
                    attack_damage: 5.0,
                    flee_below_hp_frac: 0.25,
                    move_speed: 3.6,
                    patrol: vec![[-12.0, 66.0, 28.0], [-4.0, 66.0, 32.0]],
                }),
                loot_table: Some("skeleton_loot".to_string()),
                dialogue: None,
                on_interact_event: None,
                on_death_event: Some("skeleton.slain".to_string()),
                respawn_s: Some(30.0),
            },
            PrefabDef {
                id: "villager_quest_giver".to_string(),
                display_name: "Village Elder".to_string(),
                visual: PrefabVisual::McEntity {
                    kind: "minecraft:villager".to_string(),
                },
                stats: elder_stats,
                fsm: None,
                loot_table: None,
                dialogue: Some("elder_intro".to_string()),
                on_interact_event: Some("elder.talk".to_string()),
                on_death_event: None,
                respawn_s: None,
            },
        ];

        let spawners = vec![
            SpawnerDef {
                id: "crypt_zombie_spawner".to_string(),
                prefab: "zombie_grunt".to_string(),
                pos: [18.0, 64.0, 22.0],
                count: 3,
                radius: 5.0,
            },
            SpawnerDef {
                id: "village_elder_spawner".to_string(),
                prefab: "villager_quest_giver".to_string(),
                pos: [4.0, 64.0, 4.0],
                count: 1,
                radius: 0.0,
            },
        ];

        Self {
            stats,
            status_effects,
            level_curve: LevelCurve::default(),
            items,
            loot_tables,
            shops,
            quests,
            prefabs,
            spawners,
            player_inventory_capacity: 27,
        }
    }
}

fn collect_unique_ids<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &str,
    errors: &mut Vec<String>,
) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.trim().is_empty() {
            errors.push(format!("{kind} has an empty id"));
        } else if !seen.insert(id) {
            errors.push(format!("Duplicate {kind} id '{id}'"));
        }
    }
    seen
}

/// Live spawned entity instance tracked inside [`RpgSession`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrefabInstance {
    pub id: String,
    pub prefab: String,
    pub stats: StatBlock,
    pub fsm: Option<FsmAgent>,
    pub pos: [f32; 3],
    pub alive: bool,
    pub respawn_timer_s: Option<f32>,
}

/// Serializable snapshot of an [`RpgSession`] stored inside [`crate::rpg::save_game::SaveSlot`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RpgSessionSnapshot {
    pub player: StatBlock,
    pub inventory: Inventory,
    pub quests: QuestTracker,
    pub agents: BTreeMap<String, PrefabInstance>,
    pub shop_stocks: BTreeMap<String, Vec<Option<u32>>>,
    pub rng_seed: u64,
    pub next_agent_seq: u64,
}

/// Input command executed against [`RpgSession::apply`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RpgCommand {
    ModifyStat {
        target: String,
        stat: String,
        delta: f64,
    },
    ApplyStatusEffect {
        target: String,
        effect: String,
    },
    GiveItem {
        item: String,
        count: u32,
    },
    RemoveItem {
        item: String,
        count: u32,
    },
    UseItem {
        item: String,
    },
    StartQuest(String),
    AdvanceObjective {
        quest: String,
        objective: String,
        amount: u32,
    },
    Signal(QuestSignal),
    SpawnPrefab {
        prefab: String,
        pos: [f32; 3],
    },
    DamageAgent {
        id: String,
        amount: f64,
    },
    Buy {
        shop: String,
        offer: usize,
    },
    Sell {
        shop: String,
        offer: usize,
    },
}

/// Output event/side-effect emitted by [`RpgSession::apply`] and [`RpgSession::tick`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RpgOutcome {
    StatChanged {
        target: String,
        change: StatChange,
    },
    LevelUp {
        level: u32,
    },
    ItemAdded {
        item: String,
        count: u32,
        overflow: u32,
    },
    ItemUsed {
        item: String,
        effects: Vec<String>,
    },
    Quest(QuestOutcome),
    AgentSpawned {
        id: String,
        prefab: String,
        pos: [f32; 3],
        visual: PrefabVisual,
    },
    AgentMoved {
        id: String,
        pos: [f32; 3],
    },
    AgentAttack {
        id: String,
        damage: f32,
    },
    AgentDied {
        id: String,
        prefab: String,
        loot: Vec<ItemStack>,
    },
    EmitEvent(String),
    RunRhai(String),
    Toast(String),
}

/// Pure, play-mode-only RPG runtime session (never written back into authored `Sequence` data).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RpgSession {
    pub player: StatBlock,
    pub inventory: Inventory,
    pub quests: QuestTracker,
    pub agents: BTreeMap<String, PrefabInstance>,
    pub shop_stocks: BTreeMap<String, Vec<Option<u32>>>,
    pub rng_seed: u64,
    pub next_agent_seq: u64,
}

impl RpgSession {
    /// Initializes a clean runtime session from `project` (auto-starting `auto_start` quests).
    pub fn new(project: &RpgProject) -> Self {
        let mut shop_stocks = BTreeMap::new();
        for shop in &project.shops {
            shop_stocks.insert(
                shop.id.clone(),
                shop.offers.iter().map(|o| o.stock).collect(),
            );
        }
        let mut session = Self {
            player: StatBlock::new(&project.stats),
            inventory: Inventory::new(project.player_inventory_capacity.max(1)),
            quests: QuestTracker::default(),
            agents: BTreeMap::new(),
            shop_stocks,
            rng_seed: 0x5EED_CAFE_1234_5678,
            next_agent_seq: 1,
        };
        for q in &project.quests {
            if q.auto_start {
                let _ = session.quests.start(&project.quests, &q.id);
            }
        }
        session
    }

    /// Captures a serializable snapshot for [`crate::rpg::save_game::SaveSlot`].
    pub fn snapshot(&self) -> RpgSessionSnapshot {
        RpgSessionSnapshot {
            player: self.player.clone(),
            inventory: self.inventory.clone(),
            quests: self.quests.clone(),
            agents: self.agents.clone(),
            shop_stocks: self.shop_stocks.clone(),
            rng_seed: self.rng_seed,
            next_agent_seq: self.next_agent_seq,
        }
    }

    /// Restores live runtime state from a previously captured [`RpgSessionSnapshot`].
    pub fn restore(&mut self, snap: RpgSessionSnapshot) {
        self.player = snap.player;
        self.inventory = snap.inventory;
        self.quests = snap.quests;
        self.agents = snap.agents;
        self.shop_stocks = snap.shop_stocks;
        self.rng_seed = snap.rng_seed;
        self.next_agent_seq = snap.next_agent_seq;
    }

    /// Returns a clone of `shop_id` populated with this session's remaining live stock counts.
    pub fn shop_with_live_stock(&self, project: &RpgProject, shop_id: &str) -> Option<ShopDef> {
        let mut shop = project.shop(shop_id)?.clone();
        if let Some(stocks) = self.shop_stocks.get(shop_id) {
            for (offer, &stock) in shop.offers.iter_mut().zip(stocks.iter()) {
                offer.stock = stock;
            }
        }
        Some(shop)
    }

    /// Spawns every [`SpawnerDef`] configured in `project` deterministically around its origin.
    pub fn spawn_initial_spawners(&mut self, project: &RpgProject) -> Vec<RpgOutcome> {
        let mut outcomes = Vec::new();
        for spawner in &project.spawners {
            let count = spawner.count;
            for idx in 0..count {
                let pos = if count <= 1 || spawner.radius <= 0.0 {
                    spawner.pos
                } else {
                    let angle = (idx as f32 / count as f32) * std::f32::consts::TAU;
                    let r = spawner.radius * 0.65;
                    [
                        spawner.pos[0] + angle.cos() * r,
                        spawner.pos[1],
                        spawner.pos[2] + angle.sin() * r,
                    ]
                };
                outcomes.extend(self.apply(
                    project,
                    RpgCommand::SpawnPrefab {
                        prefab: spawner.prefab.clone(),
                        pos,
                    },
                ));
            }
        }
        outcomes
    }

    /// Executes a single [`RpgCommand`] and returns every resulting [`RpgOutcome`].
    pub fn apply(&mut self, project: &RpgProject, cmd: RpgCommand) -> Vec<RpgOutcome> {
        let mut outcomes = Vec::new();
        match cmd {
            RpgCommand::ModifyStat {
                target,
                stat,
                delta,
            } => {
                self.apply_modify_stat(project, &target, &stat, delta, &mut outcomes);
            }
            RpgCommand::ApplyStatusEffect { target, effect } => {
                if let Some(fx) = project.status_effect(&effect) {
                    if target.is_empty() || target == "player" {
                        self.player.apply_effect(fx);
                        outcomes.push(RpgOutcome::Toast(format!(
                            "Status: {}",
                            if fx.display_name.is_empty() {
                                &fx.id
                            } else {
                                &fx.display_name
                            }
                        )));
                    } else if let Some(agent) = self.agents.get_mut(&target) {
                        agent.stats.apply_effect(fx);
                    }
                }
            }
            RpgCommand::GiveItem { item, count } => {
                self.apply_give_item(project, &item, count, &mut outcomes);
            }
            RpgCommand::RemoveItem { item, count } => {
                let _ = self.inventory.remove(&item, count);
            }
            RpgCommand::UseItem { item } => {
                let Some(def) = project.item(&item) else {
                    return outcomes;
                };
                if !self.inventory.has(&item, 1) {
                    return outcomes;
                }
                let mut effects = Vec::new();
                match &def.on_use {
                    ItemUse::None => {}
                    ItemUse::ModifyStat { stat, delta } => {
                        self.apply_modify_stat(project, "player", stat, *delta, &mut outcomes);
                        effects.push(format!("{stat} {delta:+.0}"));
                    }
                    ItemUse::ApplyEffect(fx_id) => {
                        if let Some(fx) = project.status_effect(fx_id) {
                            self.player.apply_effect(fx);
                            effects.push(format!("effect:{fx_id}"));
                        }
                    }
                    ItemUse::EmitEvent(ev) => {
                        outcomes.push(RpgOutcome::EmitEvent(ev.clone()));
                        effects.push(format!("event:{ev}"));
                    }
                    ItemUse::RunRhai(script) => {
                        outcomes.push(RpgOutcome::RunRhai(script.clone()));
                        effects.push(format!("rhai:{script}"));
                    }
                }
                if def.consumable {
                    let _ = self.inventory.remove(&item, 1);
                }
                outcomes.push(RpgOutcome::ItemUsed { item, effects });
            }
            RpgCommand::StartQuest(id) => {
                let q_outs = self.quests.start(&project.quests, &id);
                self.process_quest_outcomes(project, q_outs, &mut outcomes);
            }
            RpgCommand::AdvanceObjective {
                quest,
                objective,
                amount,
            } => {
                let q_outs =
                    self.quests
                        .advance_objective(&project.quests, &quest, &objective, amount);
                self.process_quest_outcomes(project, q_outs, &mut outcomes);
            }
            RpgCommand::Signal(sig) => {
                let q_outs = self.quests.on_signal(&project.quests, &sig);
                self.process_quest_outcomes(project, q_outs, &mut outcomes);
            }
            RpgCommand::SpawnPrefab { prefab, pos } => {
                let Some(def) = project.prefab(&prefab) else {
                    return outcomes;
                };
                let seq = self.next_agent_seq;
                self.next_agent_seq = self.next_agent_seq.saturating_add(1);
                let id = format!("{}_{seq}", def.id);
                let mut stats = StatBlock::new(&project.stats);
                for (k, &v) in &def.stats {
                    stats.values.insert(k.clone(), v);
                }
                let fsm = def.fsm.as_ref().map(|_| FsmAgent::new(pos));
                self.agents.insert(
                    id.clone(),
                    PrefabInstance {
                        id: id.clone(),
                        prefab: def.id.clone(),
                        stats,
                        fsm,
                        pos,
                        alive: true,
                        respawn_timer_s: None,
                    },
                );
                outcomes.push(RpgOutcome::AgentSpawned {
                    id,
                    prefab: def.id.clone(),
                    pos,
                    visual: def.visual.clone(),
                });
            }
            RpgCommand::DamageAgent { id, amount } => {
                if amount <= 0.0 {
                    return outcomes;
                }
                self.apply_damage_agent(project, &id, amount, &mut outcomes);
            }
            RpgCommand::Buy { shop, offer } => {
                if let Some(mut live_shop) = self.shop_with_live_stock(project, &shop) {
                    match live_shop.buy(
                        offer,
                        &project.items,
                        &project.stats,
                        &mut self.inventory,
                        &mut self.player,
                    ) {
                        Ok(()) => {
                            let stocks: Vec<Option<u32>> =
                                live_shop.offers.iter().map(|o| o.stock).collect();
                            self.shop_stocks.insert(shop.clone(), stocks);
                            if let Some(off) = live_shop.offers.get(offer) {
                                outcomes.push(RpgOutcome::ItemAdded {
                                    item: off.item.clone(),
                                    count: 1,
                                    overflow: 0,
                                });
                                let item_label = project
                                    .item(&off.item)
                                    .map(|i| i.display_name.as_str())
                                    .unwrap_or(off.item.as_str());
                                outcomes.push(RpgOutcome::Toast(format!(
                                    "Purchased {item_label} (-{} {})",
                                    off.buy_price, live_shop.currency_stat
                                )));
                                let q_outs = self
                                    .quests
                                    .on_signal(&project.quests, &QuestSignal::collect(&off.item, 1));
                                self.process_quest_outcomes(project, q_outs, &mut outcomes);
                            }
                        }
                        Err(err) => {
                            outcomes.push(RpgOutcome::Toast(err.to_string()));
                        }
                    }
                }
            }
            RpgCommand::Sell { shop, offer } => {
                if let Some(mut live_shop) = self.shop_with_live_stock(project, &shop) {
                    match live_shop.sell(offer, &project.stats, &mut self.inventory, &mut self.player)
                    {
                        Ok(()) => {
                            let stocks: Vec<Option<u32>> =
                                live_shop.offers.iter().map(|o| o.stock).collect();
                            self.shop_stocks.insert(shop.clone(), stocks);
                            if let Some(off) = live_shop.offers.get(offer) {
                                let item_label = project
                                    .item(&off.item)
                                    .map(|i| i.display_name.as_str())
                                    .unwrap_or(off.item.as_str());
                                outcomes.push(RpgOutcome::Toast(format!(
                                    "Sold {item_label} (+{} {})",
                                    off.sell_price, live_shop.currency_stat
                                )));
                            }
                        }
                        Err(err) => {
                            outcomes.push(RpgOutcome::Toast(err.to_string()));
                        }
                    }
                }
            }
        }
        outcomes
    }

    /// Advances stats, status effects, agent FSMs, and agent respawn timers by `dt` seconds.
    pub fn tick(
        &mut self,
        project: &RpgProject,
        player_pos: [f32; 3],
        dt: f32,
    ) -> Vec<RpgOutcome> {
        let mut outcomes = Vec::new();
        if dt <= 0.0 {
            return outcomes;
        }

        // 1. Player stat regen & status effect ticks
        for ch in self.player.tick(&project.stats, dt) {
            outcomes.push(RpgOutcome::StatChanged {
                target: "player".to_string(),
                change: ch,
            });
        }

        let player_alive = project
            .stat("hp")
            .map(|_| self.player.get("hp") > 0.0)
            .unwrap_or(true);

        // 2. Agents: respawn timers, stat ticks, and FSM perception
        let agent_ids: Vec<String> = self.agents.keys().cloned().collect();
        for id in agent_ids {
            let Some(prefab_id) = self.agents.get(&id).map(|a| a.prefab.clone()) else {
                continue;
            };
            let Some(prefab_def) = project.prefab(&prefab_id) else {
                continue;
            };

            let is_alive = self.agents.get(&id).is_some_and(|a| a.alive);
            if !is_alive {
                if let Some(agent) = self.agents.get_mut(&id)
                    && let Some(timer) = &mut agent.respawn_timer_s
                {
                    *timer -= dt;
                    if *timer <= 0.0 {
                        let home = agent.fsm.as_ref().map(|f| f.home_pos).unwrap_or(agent.pos);
                        let mut fresh_stats = StatBlock::new(&project.stats);
                        for (k, &v) in &prefab_def.stats {
                            fresh_stats.values.insert(k.clone(), v);
                        }
                        agent.stats = fresh_stats;
                        agent.pos = home;
                        agent.fsm = prefab_def.fsm.as_ref().map(|_| FsmAgent::new(home));
                        agent.alive = true;
                        agent.respawn_timer_s = None;
                        outcomes.push(RpgOutcome::AgentSpawned {
                            id: id.clone(),
                            prefab: prefab_def.id.clone(),
                            pos: home,
                            visual: prefab_def.visual.clone(),
                        });
                    }
                }
                continue;
            }

            let max_hp = prefab_def
                .stats
                .get("hp")
                .copied()
                .or_else(|| project.stat("hp").map(|s| s.max))
                .unwrap_or(100.0)
                .max(1.0);

            if let Some(agent) = self.agents.get_mut(&id) {
                for ch in agent.stats.tick(&project.stats, dt) {
                    outcomes.push(RpgOutcome::StatChanged {
                        target: id.clone(),
                        change: ch,
                    });
                }

                let hp_frac = (agent.stats.get("hp") / max_hp).clamp(0.0, 1.0) as f32;
                if let (Some(fsm_agent), Some(fsm_cfg)) = (&mut agent.fsm, &prefab_def.fsm) {
                    let perception = FsmPerception {
                        player_pos,
                        self_hp_frac: hp_frac,
                        player_alive,
                    };
                    let fsm_outs = fsm_agent.tick(fsm_cfg, &perception, dt);
                    for fout in fsm_outs {
                        match fout {
                            FsmOutput::MoveTo(pos) => {
                                agent.pos = pos;
                                outcomes.push(RpgOutcome::AgentMoved {
                                    id: id.clone(),
                                    pos,
                                });
                            }
                            FsmOutput::AttackPlayer { damage } => {
                                outcomes.push(RpgOutcome::AgentAttack {
                                    id: id.clone(),
                                    damage,
                                });
                            }
                            FsmOutput::StateChanged { .. } => {}
                            FsmOutput::Died => {
                                // Handled below if HP reached 0 via DoT
                            }
                        }
                    }
                }
            }

            // Handle agent death from status effect DoT ticks
            if self
                .agents
                .get(&id)
                .is_some_and(|a| a.alive && a.stats.get("hp") <= 0.0)
            {
                self.finalize_agent_death(project, &id, &mut outcomes);
            }
        }

        outcomes
    }

    fn apply_modify_stat(
        &mut self,
        project: &RpgProject,
        target: &str,
        stat: &str,
        delta: f64,
        outcomes: &mut Vec<RpgOutcome>,
    ) {
        if target.is_empty() || target == "player" {
            let change = self.player.add(&project.stats, stat, delta);
            if change.delta.abs() > 1e-9 {
                outcomes.push(RpgOutcome::StatChanged {
                    target: "player".to_string(),
                    change: change.clone(),
                });
            }
            if stat == project.level_curve.xp_stat && !project.level_curve.level_stat.is_empty() {
                let new_level = project.level_curve.level_for_xp(change.new);
                let cur_level = self.player.get(&project.level_curve.level_stat).floor() as u32;
                if new_level > cur_level {
                    let lvl_ch = self.player.set(
                        &project.stats,
                        &project.level_curve.level_stat,
                        f64::from(new_level),
                    );
                    outcomes.push(RpgOutcome::StatChanged {
                        target: "player".to_string(),
                        change: lvl_ch,
                    });
                    outcomes.push(RpgOutcome::LevelUp { level: new_level });
                    outcomes.push(RpgOutcome::Toast(format!("Level Up! Level {new_level}")));
                }
            }
        } else if self.agents.contains_key(target) {
            if stat == "hp" && delta < 0.0 {
                self.apply_damage_agent(project, target, -delta, outcomes);
            } else if let Some(agent) = self.agents.get_mut(target) {
                let change = agent.stats.add(&project.stats, stat, delta);
                if change.delta.abs() > 1e-9 {
                    outcomes.push(RpgOutcome::StatChanged {
                        target: target.to_string(),
                        change,
                    });
                }
            }
        }
    }

    fn apply_give_item(
        &mut self,
        project: &RpgProject,
        item: &str,
        count: u32,
        outcomes: &mut Vec<RpgOutcome>,
    ) {
        let overflow = self.inventory.add(&project.items, item, count);
        let added = count.saturating_sub(overflow);
        outcomes.push(RpgOutcome::ItemAdded {
            item: item.to_string(),
            count,
            overflow,
        });
        if added > 0 {
            let q_outs = self
                .quests
                .on_signal(&project.quests, &QuestSignal::collect(item, added));
            self.process_quest_outcomes(project, q_outs, outcomes);
        }
    }

    fn apply_damage_agent(
        &mut self,
        project: &RpgProject,
        id: &str,
        amount: f64,
        outcomes: &mut Vec<RpgOutcome>,
    ) {
        let alive = self.agents.get(id).is_some_and(|a| a.alive);
        if !alive {
            return;
        }
        let change = if let Some(agent) = self.agents.get_mut(id) {
            let old = agent.stats.get("hp");
            let new = (old - amount).max(0.0);
            agent.stats.values.insert("hp".to_string(), new);
            StatChange {
                stat: "hp".to_string(),
                old,
                new,
                delta: new - old,
            }
        } else {
            return;
        };

        if change.delta.abs() > 1e-9 {
            outcomes.push(RpgOutcome::StatChanged {
                target: id.to_string(),
                change: change.clone(),
            });
        }
        if change.new <= 0.0 {
            self.finalize_agent_death(project, id, outcomes);
        }
    }

    fn finalize_agent_death(
        &mut self,
        project: &RpgProject,
        id: &str,
        outcomes: &mut Vec<RpgOutcome>,
    ) {
        let Some(prefab_id) = self.agents.get(id).map(|a| a.prefab.clone()) else {
            return;
        };
        let prefab_def = project.prefab(&prefab_id);

        if let Some(agent) = self.agents.get_mut(id) {
            agent.alive = false;
            if let Some(fsm) = &mut agent.fsm {
                fsm.state = FsmState::Dead;
                fsm.target = None;
            }
            agent.respawn_timer_s = prefab_def.and_then(|p| p.respawn_s);
        }

        let loot = if let Some(lt_id) = prefab_def.and_then(|p| p.loot_table.as_deref())
            && let Some(table) = project.loot_table(lt_id)
        {
            let seed = splitmix64(&mut self.rng_seed);
            table.roll(seed)
        } else {
            Vec::new()
        };

        outcomes.push(RpgOutcome::AgentDied {
            id: id.to_string(),
            prefab: prefab_id.clone(),
            loot,
        });

        if let Some(ev) = prefab_def.and_then(|p| p.on_death_event.as_deref())
            && !ev.trim().is_empty()
        {
            outcomes.push(RpgOutcome::EmitEvent(ev.to_string()));
        }

        // Advance active Kill quests targeting this prefab
        let q_outs = self
            .quests
            .on_signal(&project.quests, &QuestSignal::kill(&prefab_id, 1));
        self.process_quest_outcomes(project, q_outs, outcomes);
    }

    fn process_quest_outcomes(
        &mut self,
        project: &RpgProject,
        quest_outcomes: Vec<QuestOutcome>,
        outcomes: &mut Vec<RpgOutcome>,
    ) {
        for qout in quest_outcomes {
            match &qout {
                QuestOutcome::Started { quest } => {
                    let title = project
                        .quest(quest)
                        .map(|q| q.title.as_str())
                        .filter(|t| !t.is_empty())
                        .unwrap_or(quest.as_str());
                    outcomes.push(RpgOutcome::Quest(qout.clone()));
                    outcomes.push(RpgOutcome::Toast(format!("Quest Started: {title}")));
                }
                QuestOutcome::Completed { quest, rewards } => {
                    let title = project
                        .quest(quest)
                        .map(|q| q.title.as_str())
                        .filter(|t| !t.is_empty())
                        .unwrap_or(quest.as_str());
                    let rewards_cloned = rewards.clone();
                    outcomes.push(RpgOutcome::Quest(qout.clone()));
                    outcomes.push(RpgOutcome::Toast(format!("Quest Complete: {title}")));
                    for reward in rewards_cloned {
                        match reward {
                            Reward::Item { item, count } => {
                                self.apply_give_item(project, &item, count, outcomes);
                            }
                            Reward::Stat { stat, delta } => {
                                self.apply_modify_stat(project, "player", &stat, delta, outcomes);
                            }
                            Reward::Event(ev) => {
                                outcomes.push(RpgOutcome::EmitEvent(ev));
                            }
                        }
                    }
                }
                QuestOutcome::ObjectiveProgress { .. }
                | QuestOutcome::StageAdvanced { .. }
                | QuestOutcome::Failed { .. } => {
                    outcomes.push(RpgOutcome::Quest(qout));
                }
            }
        }
    }
}
