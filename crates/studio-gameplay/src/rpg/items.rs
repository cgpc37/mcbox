//! Data-driven items, slot inventories, deterministic SplitMix64 loot tables, and shops.

use crate::rpg::stats::{StatBlock, StatDef};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Deterministic SplitMix64 PRNG step used for reproducible loot rolls and spawner offsets.
#[inline]
pub(crate) fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[inline]
fn next_unit_f64(state: &mut u64) -> f64 {
    let bits = splitmix64(state) >> 11;
    (bits as f64) * (1.0 / ((1u64 << 53) as f64))
}

/// Side effect triggered when a player uses an [`ItemDef`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum ItemUse {
    #[default]
    None,
    ModifyStat {
        stat: String,
        delta: f64,
    },
    ApplyEffect(String),
    EmitEvent(String),
    RunRhai(String),
}

impl ItemUse {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::None => "None",
            Self::ModifyStat { .. } => "Modify Stat",
            Self::ApplyEffect(_) => "Apply Status Effect",
            Self::EmitEvent(_) => "Emit Event",
            Self::RunRhai(_) => "Run Rhai",
        }
    }
}

/// Creator-authored RPG item definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemDef {
    pub id: String,
    pub display_name: String,
    /// Minecraft item ID used for icon theming/bridging (e.g. `"minecraft:potion"`).
    pub icon_mc_item: String,
    pub stackable: bool,
    pub max_stack: u32,
    pub value: u32,
    pub on_use: ItemUse,
    pub consumable: bool,
    pub tags: Vec<String>,
}

impl Default for ItemDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            icon_mc_item: "minecraft:apple".to_string(),
            stackable: true,
            max_stack: 64,
            value: 10,
            on_use: ItemUse::None,
            consumable: false,
            tags: Vec::new(),
        }
    }
}

impl ItemDef {
    pub fn effective_max_stack(&self) -> u32 {
        if self.stackable {
            self.max_stack.max(1)
        } else {
            1
        }
    }
}

/// Stack of identical items inside an [`Inventory`] or loot drop.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemStack {
    pub item: String,
    pub count: u32,
}

/// Slot-limited RPG inventory supporting stacking and overflow reporting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Inventory {
    pub slots: Vec<ItemStack>,
    pub capacity: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            capacity: 27,
        }
    }
}

impl Inventory {
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: Vec::new(),
            capacity,
        }
    }

    /// Adds up to `count` of `item` respecting stack limits from `defs` and `self.capacity`.
    /// Returns the overflow count that could not fit (`0` when all items fit).
    pub fn add(&mut self, defs: &[ItemDef], item: &str, count: u32) -> u32 {
        if count == 0 {
            return 0;
        }
        let max_stack = defs
            .iter()
            .find(|d| d.id == item)
            .map(ItemDef::effective_max_stack)
            .unwrap_or(64);

        let mut remaining = count;

        // 1. Fill existing stacks of the same item
        for slot in &mut self.slots {
            if slot.item == item && slot.count < max_stack {
                let space = max_stack - slot.count;
                let take = remaining.min(space);
                slot.count += take;
                remaining -= take;
                if remaining == 0 {
                    return 0;
                }
            }
        }

        // 2. Allocate new slots up to capacity
        while remaining > 0 && self.slots.len() < self.capacity {
            let take = remaining.min(max_stack);
            self.slots.push(ItemStack {
                item: item.to_string(),
                count: take,
            });
            remaining -= take;
        }

        remaining
    }

    /// Checks whether `count` units of `item` can fit without mutating the inventory.
    pub fn can_fit(&self, defs: &[ItemDef], item: &str, count: u32) -> bool {
        if count == 0 {
            return true;
        }
        let max_stack = defs
            .iter()
            .find(|d| d.id == item)
            .map(ItemDef::effective_max_stack)
            .unwrap_or(64);
        let mut free: u64 = 0;
        for slot in &self.slots {
            if slot.item == item && slot.count < max_stack {
                free += u64::from(max_stack - slot.count);
            }
        }
        let open_slots = self.capacity.saturating_sub(self.slots.len());
        free += (open_slots as u64).saturating_mul(u64::from(max_stack));
        free >= u64::from(count)
    }

    /// Removes `count` units of `item`. Returns `false` (without mutating) if insufficient quantity.
    pub fn remove(&mut self, item: &str, count: u32) -> bool {
        if count == 0 {
            return true;
        }
        if self.count(item) < count {
            return false;
        }
        let mut remaining = count;
        let mut idx = self.slots.len();
        while idx > 0 && remaining > 0 {
            idx -= 1;
            if self.slots[idx].item == item {
                let take = remaining.min(self.slots[idx].count);
                self.slots[idx].count -= take;
                remaining -= take;
                if self.slots[idx].count == 0 {
                    self.slots.remove(idx);
                }
            }
        }
        true
    }

    /// Total count of `item` across all slots.
    pub fn count(&self, item: &str) -> u32 {
        self.slots
            .iter()
            .filter(|s| s.item == item)
            .map(|s| s.count)
            .fold(0u32, u32::saturating_add)
    }

    /// Returns `true` if the inventory holds at least `count` units of `item`.
    pub fn has(&self, item: &str, count: u32) -> bool {
        self.count(item) >= count
    }

    /// Empties all slots while keeping `capacity`.
    pub fn clear(&mut self) {
        self.slots.clear();
    }
}

/// One weighted drop entry inside a [`LootTable`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LootEntry {
    pub item: String,
    pub weight: f32,
    pub min: u32,
    pub max: u32,
}

impl Default for LootEntry {
    fn default() -> Self {
        Self {
            item: String::new(),
            weight: 1.0,
            min: 1,
            max: 1,
        }
    }
}

/// Deterministic weighted loot table rolled with SplitMix64.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LootTable {
    pub id: String,
    pub rolls: u32,
    pub entries: Vec<LootEntry>,
}

impl Default for LootTable {
    fn default() -> Self {
        Self {
            id: String::new(),
            rolls: 1,
            entries: Vec::new(),
        }
    }
}

impl LootTable {
    /// Deterministically rolls `self.rolls` drops from `self.entries` seeded by `seed`.
    pub fn roll(&self, seed: u64) -> Vec<ItemStack> {
        let total_weight: f64 = self
            .entries
            .iter()
            .filter(|e| e.weight > 0.0 && !e.item.is_empty())
            .map(|e| f64::from(e.weight))
            .sum();
        if self.rolls == 0 || total_weight <= 0.0 {
            return Vec::new();
        }

        let mut rng = seed;
        let mut drops: Vec<ItemStack> = Vec::new();

        for _ in 0..self.rolls {
            let mut pick = next_unit_f64(&mut rng) * total_weight;
            let mut chosen: Option<&LootEntry> = None;
            for entry in &self.entries {
                if entry.weight <= 0.0 || entry.item.is_empty() {
                    continue;
                }
                pick -= f64::from(entry.weight);
                if pick < 0.0 {
                    chosen = Some(entry);
                    break;
                }
                chosen = Some(entry);
            }

            if let Some(entry) = chosen {
                let lo = entry.min.min(entry.max);
                let hi = entry.min.max(entry.max);
                let span = u64::from(hi - lo) + 1;
                let qty = lo + (splitmix64(&mut rng) % span) as u32;
                if qty > 0 {
                    if let Some(existing) = drops.iter_mut().find(|d| d.item == entry.item) {
                        existing.count = existing.count.saturating_add(qty);
                    } else {
                        drops.push(ItemStack {
                            item: entry.item.clone(),
                            count: qty,
                        });
                    }
                }
            }
        }

        drops
    }
}

/// One buy/sell trade offer inside a [`ShopDef`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShopOffer {
    pub item: String,
    pub buy_price: u32,
    pub sell_price: u32,
    pub stock: Option<u32>,
}

impl Default for ShopOffer {
    fn default() -> Self {
        Self {
            item: String::new(),
            buy_price: 10,
            sell_price: 5,
            stock: None,
        }
    }
}

/// Errors returned by [`ShopDef::buy`] and [`ShopDef::sell`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShopError {
    InvalidOffer,
    OutOfStock,
    InsufficientFunds { required: u32, available: u32 },
    InventoryFull,
    ItemNotOwned,
    CannotSell,
}

impl fmt::Display for ShopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOffer => write!(f, "Shop offer does not exist"),
            Self::OutOfStock => write!(f, "Item is out of stock"),
            Self::InsufficientFunds {
                required,
                available,
            } => write!(
                f,
                "Insufficient funds (need {required}, have {available})"
            ),
            Self::InventoryFull => write!(f, "Inventory is full"),
            Self::ItemNotOwned => write!(f, "You do not own this item"),
            Self::CannotSell => write!(f, "Merchant will not buy this item"),
        }
    }
}

/// Creator-authored merchant shop definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShopDef {
    pub id: String,
    pub display_name: String,
    pub currency_stat: String,
    pub offers: Vec<ShopOffer>,
}

impl Default for ShopDef {
    fn default() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            currency_stat: "gold".to_string(),
            offers: Vec::new(),
        }
    }
}

impl ShopDef {
    /// Purchases 1 unit of `offers[offer_idx]`, deducting `currency_stat` and decrementing stock.
    pub fn buy(
        &mut self,
        offer_idx: usize,
        item_defs: &[ItemDef],
        stat_defs: &[StatDef],
        inventory: &mut Inventory,
        stats: &mut StatBlock,
    ) -> Result<(), ShopError> {
        let Some(offer) = self.offers.get_mut(offer_idx) else {
            return Err(ShopError::InvalidOffer);
        };
        if offer.stock == Some(0) {
            return Err(ShopError::OutOfStock);
        }
        let available = stats.get(&self.currency_stat).max(0.0).floor() as u32;
        if available < offer.buy_price {
            return Err(ShopError::InsufficientFunds {
                required: offer.buy_price,
                available,
            });
        }
        if !inventory.can_fit(item_defs, &offer.item, 1) {
            return Err(ShopError::InventoryFull);
        }

        let overflow = inventory.add(item_defs, &offer.item, 1);
        debug_assert_eq!(overflow, 0);
        stats.add(stat_defs, &self.currency_stat, -(f64::from(offer.buy_price)));
        if let Some(stock) = &mut offer.stock {
            *stock = stock.saturating_sub(1);
        }
        Ok(())
    }

    /// Sells 1 unit of `offers[offer_idx]` from `inventory`, crediting `currency_stat` and restocking.
    pub fn sell(
        &mut self,
        offer_idx: usize,
        stat_defs: &[StatDef],
        inventory: &mut Inventory,
        stats: &mut StatBlock,
    ) -> Result<(), ShopError> {
        let Some(offer) = self.offers.get_mut(offer_idx) else {
            return Err(ShopError::InvalidOffer);
        };
        if offer.sell_price == 0 {
            return Err(ShopError::CannotSell);
        }
        if !inventory.remove(&offer.item, 1) {
            return Err(ShopError::ItemNotOwned);
        }
        stats.add(stat_defs, &self.currency_stat, f64::from(offer.sell_price));
        if let Some(stock) = &mut offer.stock {
            *stock = stock.saturating_add(1);
        }
        Ok(())
    }
}
