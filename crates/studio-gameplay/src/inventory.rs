//! Minecraft-style 36-slot player [`Inventory`] (slots `0..9` hotbar, `9..36` main storage).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Total number of slots in a Minecraft player inventory (9 hotbar + 27 main storage).
pub const INVENTORY_SIZE: usize = 36;
/// Number of hotbar slots (`0..9`).
pub const HOTBAR_SIZE: usize = 9;
/// Maximum item count per stack.
pub const MAX_STACK_SIZE: u32 = 64;

/// A stack of identical items in a single inventory slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStack {
    pub id: String,
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

impl ItemStack {
    pub fn new(id: impl Into<String>, count: u32) -> Self {
        Self {
            id: id.into(),
            count,
            state: None,
        }
    }

    pub fn with_state(id: impl Into<String>, count: u32, state: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            count,
            state: Some(state.into()),
        }
    }

    /// Returns true if two stacks share the same `id` and `state` and can merge.
    pub fn can_stack_with(&self, other: &Self) -> bool {
        self.id == other.id && self.state == other.state
    }

    /// Human-friendly display label derived from the namespaced Minecraft id (e.g. `"minecraft:oak_planks"` → `"Oak Planks"`).
    pub fn display_name(&self) -> String {
        let bare = self.id.split(':').next_back().unwrap_or(&self.id);
        bare.split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => {
                        let mut s = first.to_uppercase().to_string();
                        s.push_str(chars.as_str());
                        s
                    }
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

mod slots_serde {
    use super::{INVENTORY_SIZE, ItemStack};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S>(slots: &[Option<ItemStack>; INVENTORY_SIZE], s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        slots.as_slice().serialize(s)
    }

    pub fn deserialize<'de, D>(d: D) -> Result<[Option<ItemStack>; INVENTORY_SIZE], D::Error>
    where
        D: Deserializer<'de>,
    {
        let vec = Vec::<Option<ItemStack>>::deserialize(d)?;
        let mut arr: [Option<ItemStack>; INVENTORY_SIZE] = std::array::from_fn(|_| None);
        for (dst, src) in arr.iter_mut().zip(vec) {
            *dst = src;
        }
        Ok(arr)
    }
}

fn empty_slots() -> [Option<ItemStack>; INVENTORY_SIZE] {
    std::array::from_fn(|_| None)
}

/// 36-slot player inventory: slots `0..9` form the hotbar, `9..36` form the 9×3 main storage grid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inventory {
    #[serde(default = "empty_slots", with = "slots_serde")]
    pub slots: [Option<ItemStack>; INVENTORY_SIZE],
    #[serde(default)]
    pub selected_hotbar: usize,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new()
    }
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            slots: empty_slots(),
            selected_hotbar: 0,
        }
    }

    /// Starter building & exploration kit for playtest demos.
    pub fn demo() -> Self {
        let mut inv = Self::new();
        let starter = [
            ("minecraft:oak_planks", 64),
            ("minecraft:stone_bricks", 64),
            ("minecraft:cobblestone", 64),
            ("minecraft:glass", 32),
            ("minecraft:lantern", 16),
            ("minecraft:torch", 32),
            ("minecraft:oak_log", 32),
            ("minecraft:grass_block", 64),
            ("minecraft:bread", 12),
        ];
        for (slot, (id, count)) in starter.into_iter().enumerate() {
            inv.slots[slot] = Some(ItemStack::new(id, count));
        }
        inv
    }

    /// Currently highlighted hotbar item (`slots[selected_hotbar]`).
    pub fn selected_item(&self) -> Option<&ItemStack> {
        self.slots
            .get(self.selected_hotbar.min(HOTBAR_SIZE - 1))
            .and_then(|s| s.as_ref())
    }

    pub fn selected_item_mut(&mut self) -> Option<&mut ItemStack> {
        let idx = self.selected_hotbar.min(HOTBAR_SIZE - 1);
        self.slots.get_mut(idx).and_then(|s| s.as_mut())
    }

    pub fn select_hotbar(&mut self, slot: usize) {
        self.selected_hotbar = slot % HOTBAR_SIZE;
    }

    pub fn select_next(&mut self) {
        self.selected_hotbar = (self.selected_hotbar + 1) % HOTBAR_SIZE;
    }

    pub fn select_prev(&mut self) {
        self.selected_hotbar = (self.selected_hotbar + HOTBAR_SIZE - 1) % HOTBAR_SIZE;
    }

    /// Adds `stack` into the inventory, merging into matching stacks up to [`MAX_STACK_SIZE`] (64)
    /// before occupying empty slots (hotbar first, then main storage).
    ///
    /// Returns the leftover item count that could not fit (`0` if everything fit).
    pub fn add(&mut self, stack: ItemStack) -> u32 {
        let mut remaining = stack.count;
        if remaining == 0 {
            return 0;
        }

        // Pass 1: merge into existing matching partial stacks
        for existing in self.slots.iter_mut().flatten() {
            if remaining == 0 {
                break;
            }
            if existing.can_stack_with(&stack) && existing.count < MAX_STACK_SIZE {
                let space = MAX_STACK_SIZE - existing.count;
                let take = remaining.min(space);
                existing.count += take;
                remaining -= take;
            }
        }

        // Pass 2: fill empty slots (hotbar 0..9 first, then 9..36)
        for slot in &mut self.slots {
            if remaining == 0 {
                break;
            }
            if slot.is_none() {
                let take = remaining.min(MAX_STACK_SIZE);
                *slot = Some(ItemStack {
                    id: stack.id.clone(),
                    count: take,
                    state: stack.state.clone(),
                });
                remaining -= take;
            }
        }

        remaining
    }

    /// Convenience wrapper for [`Self::add`] with `state: None`.
    pub fn add_item(&mut self, id: impl Into<String>, count: u32) -> u32 {
        self.add(ItemStack::new(id, count))
    }

    /// Removes up to `count` items matching `id` across all slots.
    /// Returns the number of items actually removed.
    pub fn remove(&mut self, id: &str, count: u32) -> u32 {
        let mut to_remove = count;
        let mut removed = 0u32;
        for slot in &mut self.slots {
            if to_remove == 0 {
                break;
            }
            let empty_after = if let Some(stack) = slot.as_mut()
                && stack.id == id
            {
                let take = stack.count.min(to_remove);
                stack.count -= take;
                to_remove -= take;
                removed += take;
                stack.count == 0
            } else {
                false
            };
            if empty_after {
                *slot = None;
            }
        }
        removed
    }

    /// Total number of items with matching `id` across all 36 slots.
    pub fn count(&self, id: &str) -> u32 {
        self.slots
            .iter()
            .flatten()
            .filter(|s| s.id == id)
            .map(|s| s.count)
            .sum()
    }

    /// Returns true if the inventory contains at least `count` of `id`.
    pub fn has_item(&self, id: &str, count: u32) -> bool {
        self.count(id) >= count
    }

    /// Swaps the contents of slots `a` and `b`. Returns false if either index is out of bounds.
    pub fn swap(&mut self, a: usize, b: usize) -> bool {
        if a >= INVENTORY_SIZE || b >= INVENTORY_SIZE {
            return false;
        }
        if a != b {
            self.slots.swap(a, b);
        }
        true
    }

    /// Moves `from` into `to`: merges stacks if they share `id` + `state`, otherwise swaps them.
    pub fn move_or_swap(&mut self, from: usize, to: usize) -> bool {
        if from >= INVENTORY_SIZE || to >= INVENTORY_SIZE || from == to {
            return false;
        }
        let can_merge = match (&self.slots[from], &self.slots[to]) {
            (Some(a), Some(b)) => a.can_stack_with(b) && b.count < MAX_STACK_SIZE,
            _ => false,
        };
        if can_merge {
            let src_count = self.slots[from].as_ref().map(|s| s.count).unwrap_or(0);
            let dst_count = self.slots[to].as_ref().map(|s| s.count).unwrap_or(0);
            let transfer = src_count.min(MAX_STACK_SIZE - dst_count);
            if let Some(dst) = self.slots[to].as_mut() {
                dst.count += transfer;
            }
            if let Some(src) = self.slots[from].as_mut() {
                src.count -= transfer;
                if src.count == 0 {
                    self.slots[from] = None;
                }
            }
            true
        } else {
            self.slots.swap(from, to);
            true
        }
    }

    /// Clears all 36 inventory slots.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
    }

    /// Aggregates item counts into a `BTreeMap<String, u32>` suitable for logic-graph snapshots.
    pub fn to_count_map(&self) -> BTreeMap<String, u32> {
        let mut counts = BTreeMap::new();
        for stack in self.slots.iter().flatten() {
            *counts.entry(stack.id.clone()).or_insert(0) += stack.count;
        }
        counts
    }
}
