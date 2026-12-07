//! Multi-object selection set built over [`crate::ui::Selection`].

use crate::ui::Selection;

/// Ordered multi-selection with an optional primary (active) selection target.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionSet {
    pub items: Vec<Selection>,
    pub primary: Option<Selection>,
}

impl SelectionSet {
    /// Creates an empty [`SelectionSet`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the entire selection with a single item and makes it primary.
    pub fn set_only(&mut self, sel: Selection) {
        self.items.clear();
        self.items.push(sel);
        self.primary = Some(sel);
    }

    /// Adds `sel` if not already present and sets it as the primary selection.
    pub fn add(&mut self, sel: Selection) {
        if !self.items.contains(&sel) {
            self.items.push(sel);
        }
        self.primary = Some(sel);
    }

    /// Toggles membership of `sel` (Ctrl+click semantics).
    ///
    /// - If `sel` was not selected, it is appended and becomes primary.
    /// - If `sel` was selected, it is removed; if it was primary, primary falls back to
    ///   the most recently selected remaining item (or `None` when empty).
    pub fn toggle(&mut self, sel: Selection) {
        if let Some(pos) = self.items.iter().position(|&item| item == sel) {
            self.items.remove(pos);
            if self.primary == Some(sel) {
                self.primary = self.items.last().copied();
            }
        } else {
            self.items.push(sel);
            self.primary = Some(sel);
        }
    }

    /// Extends the selection with all items from `iter` without removing existing items
    /// (Shift+click range semantics). The last inserted/touched item becomes primary.
    pub fn extend<I: IntoIterator<Item = Selection>>(&mut self, iter: I) {
        for sel in iter {
            self.add(sel);
        }
    }

    /// Returns `true` if `sel` is currently selected.
    pub fn contains(&self, sel: Selection) -> bool {
        self.items.contains(&sel)
    }

    /// Clears all selected items and resets `primary` to `None`.
    pub fn clear(&mut self) {
        self.items.clear();
        self.primary = None;
    }

    /// Returns `true` when no items are selected.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Number of currently selected items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` when two or more items are selected simultaneously.
    pub fn is_multi(&self) -> bool {
        self.items.len() > 1
    }

    /// Returns the primary selection if set, otherwise the first selected item.
    pub fn primary_or_first(&self) -> Option<Selection> {
        self.primary.or_else(|| self.items.first().copied())
    }

    /// Synchronizes this set with a single external selection (for example after 3D viewport
    /// picking) when the set is empty or holds a single stale item.
    pub fn sync_from_single(&mut self, sel: Selection) {
        if self.is_empty() || (!self.is_multi() && self.primary != Some(sel)) {
            self.set_only(sel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_timeline::BoneId;

    #[test]
    fn selection_set_toggle_extend() {
        let mut set = SelectionSet::new();
        assert!(set.is_empty());
        assert_eq!(set.len(), 0);
        assert!(!set.is_multi());
        assert_eq!(set.primary_or_first(), None);

        let a = Selection::SceneLight(0);
        let b = Selection::SceneLight(1);
        let c = Selection::ActorBone {
            actor: 0,
            bone: BoneId::Root,
        };
        let d = Selection::Interaction(0);

        // Single select
        set.set_only(a);
        assert_eq!(set.len(), 1);
        assert!(set.contains(a));
        assert!(!set.is_multi());
        assert_eq!(set.primary_or_first(), Some(a));

        // Toggle adds b
        set.toggle(b);
        assert_eq!(set.len(), 2);
        assert!(set.is_multi());
        assert!(set.contains(a) && set.contains(b));
        assert_eq!(set.primary_or_first(), Some(b));

        // Extend adds c and d (deduplicating b)
        set.extend([b, c, d]);
        assert_eq!(set.len(), 4);
        assert!(set.contains(c) && set.contains(d));
        assert_eq!(set.primary_or_first(), Some(d));

        // Toggle removes primary d, falling back to last remaining (c)
        set.toggle(d);
        assert_eq!(set.len(), 3);
        assert!(!set.contains(d));
        assert_eq!(set.primary_or_first(), Some(c));

        // Clear resets everything
        set.clear();
        assert!(set.is_empty());
        assert_eq!(set.primary, None);
    }
}
