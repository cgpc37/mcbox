//! Universal Undo/Redo history for MC Rust Studio.
//!
//! Combines serialized document snapshots of [`Sequence`] (including all `Sequence.extensions`
//! while excluding `world_edits`, which are tracked separately by [`crate::voxel_edit::VoxelHistory`])
//! with interleaved voxel-edit markers in a single bounded stack.

use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use studio_timeline::{
    AudioSource, AudioTrack, AudioTrackClip, CameraTrack, NamedSequence, NarrativeTrigger,
    RigTrack, Sequence,
};

/// Default maximum number of entries kept in [`EditHistory`].
pub const DEFAULT_MAX_ENTRIES: usize = 128;

/// Default maximum approximate memory budget (64 MiB) for stored document snapshots.
pub const DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;

/// A single entry in the unified undo/redo stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryEntry {
    /// Document-level snapshot delta covering `Sequence` + `extensions` (excluding `world_edits`).
    Doc {
        label: String,
        before: Arc<String>,
        after: Arc<String>,
    },
    /// Interleaved marker indicating a live voxel transaction stored in [`crate::voxel_edit::VoxelHistory`].
    Voxel { label: String },
}

impl HistoryEntry {
    /// Human-readable description of this history step.
    pub fn label(&self) -> &str {
        match self {
            Self::Doc { label, .. } | Self::Voxel { label } => label.as_str(),
        }
    }

    fn approx_bytes(&self) -> usize {
        match self {
            Self::Doc {
                label,
                before,
                after,
            } => label.len() + before.len() + after.len(),
            Self::Voxel { label } => label.len(),
        }
    }
}

/// Kind of undo/redo step executed by [`EditHistory::undo`] or [`EditHistory::redo`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoKind {
    /// A document snapshot was restored directly onto the provided [`Sequence`].
    Doc(String),
    /// A voxel edit marker was popped; caller should dispatch `VoxelUndo` / `VoxelRedo`.
    Voxel(String),
}

/// Edit transaction boundary detected from an [`egui::Response`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditBoundary {
    /// No boundary transition occurred on this frame (idle or mid-drag/mid-type).
    None,
    /// An interactive edit started (drag began or widget gained keyboard focus).
    Began,
    /// An interactive edit finished (drag stopped or widget lost keyboard focus).
    Committed,
    /// A single-frame discrete change occurred (checkbox toggle, one-frame click, etc.).
    Instant,
}

/// Classifies an [`egui::Response`] into an [`EditBoundary`] for clean undo grouping.
pub fn edit_boundary(resp: &egui::Response) -> EditBoundary {
    let started = resp.drag_started() || resp.gained_focus();
    let stopped = resp.drag_stopped() || resp.lost_focus();
    if started && stopped {
        return if resp.changed() {
            EditBoundary::Instant
        } else {
            EditBoundary::None
        };
    }
    if started {
        return EditBoundary::Began;
    }
    if stopped {
        return EditBoundary::Committed;
    }
    if resp.changed() && !resp.dragged() && !resp.has_focus() {
        return EditBoundary::Instant;
    }
    EditBoundary::None
}

/// Zero-copy borrowing view of [`Sequence`] excluding `world_edits` so document undo snapshots
/// stay lean even on large edited worlds (block edits are owned by `VoxelHistory`).
#[derive(Serialize)]
struct SequenceSnapshotRef<'a> {
    name: &'a str,
    fps: f64,
    duration: f64,
    current_time: f64,
    playing: bool,
    looping: bool,
    time_scale: f64,
    camera: &'a CameraTrack,
    actors: &'a [RigTrack],
    trigger: &'a NarrativeTrigger,
    audio_tracks: &'a [AudioTrack],
    audio_clips: &'a [AudioTrackClip],
    audio_overrides: &'a BTreeMap<String, AudioSource>,
    extra_sequences: &'a [NamedSequence],
    extensions: &'a BTreeMap<String, serde_json::Value>,
}

/// Serializes `doc` into a JSON snapshot omitting `world_edits` (which has `#[serde(default)]`).
pub fn snapshot_doc(doc: &Sequence) -> Result<String, serde_json::Error> {
    let view = SequenceSnapshotRef {
        name: &doc.name,
        fps: doc.fps,
        duration: doc.duration,
        current_time: doc.current_time,
        playing: doc.playing,
        looping: doc.looping,
        time_scale: doc.time_scale,
        camera: &doc.camera,
        actors: &doc.actors,
        trigger: &doc.trigger,
        audio_tracks: &doc.audio_tracks,
        audio_clips: &doc.audio_clips,
        audio_overrides: &doc.audio_overrides,
        extra_sequences: &doc.extra_sequences,
        extensions: &doc.extensions,
    };
    serde_json::to_string(&view)
}

/// Deserializes a snapshot produced by [`snapshot_doc`] onto `doc` while preserving `doc.world_edits`.
pub fn restore_doc_preserving_world_edits(
    doc: &mut Sequence,
    snapshot_json: &str,
) -> Result<(), String> {
    let mut restored: Sequence = serde_json::from_str(snapshot_json)
        .map_err(|e| format!("Failed to deserialize undo snapshot: {e}"))?;
    restored.world_edits = std::mem::take(&mut doc.world_edits);
    *doc = restored;
    Ok(())
}

/// Unified bounded Undo/Redo stack covering both authored document changes and voxel edits.
#[derive(Clone, Debug)]
pub struct EditHistory {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
    pending: Option<(String, Arc<String>)>,
    pub max_entries: usize,
    pub max_bytes: usize,
}

impl Default for EditHistory {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            max_entries: DEFAULT_MAX_ENTRIES,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }
}

impl EditHistory {
    /// Creates an empty [`EditHistory`] bounded to `max_entries` with the default 64 MiB cap.
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            ..Self::default()
        }
    }

    /// Creates an empty [`EditHistory`] with explicit entry-count and approximate byte limits.
    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            max_entries,
            max_bytes,
            ..Self::default()
        }
    }

    /// Captures the pre-edit snapshot of `doc` under `label`.
    /// Call [`Self::commit`] when the edit finishes, or [`Self::cancel_pending`] to discard.
    pub fn begin(&mut self, label: impl Into<String>, doc: &Sequence) {
        if let Ok(json) = snapshot_doc(doc) {
            let before = match self.undo.last() {
                Some(HistoryEntry::Doc { after, .. }) if **after == json => Arc::clone(after),
                _ => Arc::new(json),
            };
            self.pending = Some((label.into(), before));
        }
    }

    /// Completes the pending transaction started by [`Self::begin`].
    ///
    /// Returns `false` (no-op, preserving redo stack) if no transaction was pending or if
    /// `doc` did not change relative to the captured pre-edit snapshot.
    pub fn commit(&mut self, doc: &Sequence) -> bool {
        let Some((label, before)) = self.pending.take() else {
            return false;
        };
        let Ok(after_json) = snapshot_doc(doc) else {
            return false;
        };
        if *before == after_json {
            return false;
        }
        self.redo.clear();
        self.undo.push(HistoryEntry::Doc {
            label,
            before,
            after: Arc::new(after_json),
        });
        self.enforce_limits();
        true
    }

    /// Discards any in-progress pending snapshot captured by [`Self::begin`].
    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }

    /// Returns `true` if a [`Self::begin`] transaction is awaiting [`Self::commit`].
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Records a voxel transaction in the unified stack (clearing redo) so Ctrl+Z/Ctrl+Y
    /// interleaves document edits and live voxel edits in exact chronological order.
    pub fn record_voxel(&mut self, label: impl Into<String>) {
        self.redo.clear();
        self.undo.push(HistoryEntry::Voxel {
            label: label.into(),
        });
        self.enforce_limits();
    }

    /// Undoes the most recent entry.
    ///
    /// For [`UndoKind::Doc`], `doc` is restored in-place (preserving `doc.world_edits`).
    /// For [`UndoKind::Voxel`], the caller should dispatch `StudioCommand::VoxelUndo`.
    pub fn undo(&mut self, doc: &mut Sequence) -> Option<UndoKind> {
        self.pending = None;
        let entry = self.undo.pop()?;
        match entry {
            HistoryEntry::Doc {
                label,
                before,
                after,
            } => {
                if restore_doc_preserving_world_edits(doc, &before).is_err() {
                    return None;
                }
                let out_label = label.clone();
                self.redo.push(HistoryEntry::Doc {
                    label,
                    before,
                    after,
                });
                Some(UndoKind::Doc(out_label))
            }
            HistoryEntry::Voxel { label } => {
                let out_label = label.clone();
                self.redo.push(HistoryEntry::Voxel { label });
                Some(UndoKind::Voxel(out_label))
            }
        }
    }

    /// Redoes the most recently undone entry.
    ///
    /// For [`UndoKind::Doc`], `doc` is restored in-place (preserving `doc.world_edits`).
    /// For [`UndoKind::Voxel`], the caller should dispatch `StudioCommand::VoxelRedo`.
    pub fn redo(&mut self, doc: &mut Sequence) -> Option<UndoKind> {
        self.pending = None;
        let entry = self.redo.pop()?;
        match entry {
            HistoryEntry::Doc {
                label,
                before,
                after,
            } => {
                if restore_doc_preserving_world_edits(doc, &after).is_err() {
                    return None;
                }
                let out_label = label.clone();
                self.undo.push(HistoryEntry::Doc {
                    label,
                    before,
                    after,
                });
                self.enforce_limits();
                Some(UndoKind::Doc(out_label))
            }
            HistoryEntry::Voxel { label } => {
                let out_label = label.clone();
                self.undo.push(HistoryEntry::Voxel { label });
                self.enforce_limits();
                Some(UndoKind::Voxel(out_label))
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(HistoryEntry::label)
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(HistoryEntry::label)
    }

    /// Returns undo entry labels ordered from most recent to oldest.
    pub fn undo_entries(&self) -> Vec<String> {
        self.undo
            .iter()
            .rev()
            .map(|e| e.label().to_string())
            .collect()
    }

    /// Returns redo entry labels ordered from next-to-redo to oldest.
    pub fn redo_entries(&self) -> Vec<String> {
        self.redo
            .iter()
            .rev()
            .map(|e| e.label().to_string())
            .collect()
    }

    /// Approximate byte size of all retained snapshot strings across undo and redo stacks.
    pub fn estimated_bytes(&self) -> usize {
        self.undo
            .iter()
            .chain(self.redo.iter())
            .map(HistoryEntry::approx_bytes)
            .sum()
    }

    /// Clears all undo, redo, and pending entries.
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
    }

    fn enforce_limits(&mut self) {
        while self.undo.len() > self.max_entries {
            self.undo.remove(0);
        }
        if self.max_bytes > 0 {
            while self.undo.len() > 1 && self.estimated_bytes() > self.max_bytes {
                self.undo.remove(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use studio_timeline::{BoneId, Interpolation, VoxelBlockPatch};

    #[test]
    fn history_begin_commit_noop_when_unchanged() {
        let mut history = EditHistory::default();
        let doc = Sequence::demo();

        history.begin("No-op edit", &doc);
        assert!(history.has_pending());
        assert!(!history.commit(&doc));
        assert!(!history.has_pending());
        assert!(!history.can_undo());
        assert_eq!(history.undo_len(), 0);
        assert_eq!(history.undo_label(), None);

        // Committing without begin is also a no-op
        assert!(!history.commit(&doc));
    }

    #[test]
    fn history_undo_redo_restores_actor_keyframes() {
        let mut history = EditHistory::default();
        let mut doc = Sequence::demo();

        let t = 1.5;
        let original_pos = doc.actors[0].root_position.sample(t, Vec3::ZERO);
        let original_rot = doc.actors[0].bone_rotation_at(BoneId::Head, t);
        let edited_pos = Vec3::new(12.5, 4.0, -7.25);
        let edited_rot = Vec3::new(25.0, -40.0, 10.0);

        history.begin("Move & Rotate Actor", &doc);
        doc.actors[0]
            .root_position
            .set_key(t, edited_pos, Interpolation::Linear);
        doc.actors[0].set_bone_rotation(BoneId::Head, t, edited_rot, Interpolation::Linear);
        assert!(history.commit(&doc));

        assert!(history.can_undo());
        assert!(!history.can_redo());
        assert_eq!(history.undo_label(), Some("Move & Rotate Actor"));

        let undone = history.undo(&mut doc);
        assert_eq!(undone, Some(UndoKind::Doc("Move & Rotate Actor".to_string())));
        assert!(!history.can_undo());
        assert!(history.can_redo());
        assert_eq!(history.redo_label(), Some("Move & Rotate Actor"));
        assert!(
            (doc.actors[0].root_position.sample(t, Vec3::ZERO) - original_pos).length() < 1e-4
        );
        assert!(
            (doc.actors[0].bone_rotation_at(BoneId::Head, t) - original_rot).length() < 1e-4
        );

        let redone = history.redo(&mut doc);
        assert_eq!(redone, Some(UndoKind::Doc("Move & Rotate Actor".to_string())));
        assert!(history.can_undo());
        assert!(!history.can_redo());
        assert!(
            (doc.actors[0].root_position.sample(t, Vec3::ZERO) - edited_pos).length() < 1e-4
        );
        assert!(
            (doc.actors[0].bone_rotation_at(BoneId::Head, t) - edited_rot).length() < 1e-4
        );
    }

    #[test]
    fn history_redo_cleared_on_new_commit() {
        let mut history = EditHistory::default();
        let mut doc = Sequence::demo();

        history.begin("Rename 1", &doc);
        doc.name = "Scene A".to_string();
        assert!(history.commit(&doc));

        history.begin("Rename 2", &doc);
        doc.name = "Scene B".to_string();
        assert!(history.commit(&doc));

        assert_eq!(
            history.undo(&mut doc),
            Some(UndoKind::Doc("Rename 2".to_string()))
        );
        assert!(history.can_redo());
        assert_eq!(history.redo_label(), Some("Rename 2"));

        // A no-op commit must NOT clear redo
        history.begin("Unchanged", &doc);
        assert!(!history.commit(&doc));
        assert!(history.can_redo());

        // A real new commit clears redo
        history.begin("Rename 3", &doc);
        doc.name = "Scene C".to_string();
        assert!(history.commit(&doc));
        assert!(!history.can_redo());
        assert_eq!(history.redo_entries(), Vec::<String>::new());
        assert_eq!(
            history.undo_entries(),
            vec!["Rename 3".to_string(), "Rename 1".to_string()]
        );
    }

    #[test]
    fn history_bounded_drops_oldest() {
        let mut history = EditHistory::new(3);
        let mut doc = Sequence::demo();

        for i in 1..=5 {
            history.begin(format!("Step {i}"), &doc);
            doc.name = format!("Name {i}");
            assert!(history.commit(&doc));
        }

        assert_eq!(history.undo_len(), 3);
        assert_eq!(
            history.undo_entries(),
            vec![
                "Step 5".to_string(),
                "Step 4".to_string(),
                "Step 3".to_string(),
            ]
        );
    }

    #[test]
    fn history_interleaves_voxel_entries() {
        let mut history = EditHistory::default();
        let mut doc = Sequence::demo();
        let initial_name = doc.name.clone();

        history.begin("Rename project", &doc);
        doc.name = "Voxel Castle".to_string();
        assert!(history.commit(&doc));

        history.record_voxel("Place stone_bricks");

        history.begin("Adjust duration", &doc);
        doc.duration = 12.0;
        assert!(history.commit(&doc));

        assert_eq!(
            history.undo_entries(),
            vec![
                "Adjust duration".to_string(),
                "Place stone_bricks".to_string(),
                "Rename project".to_string(),
            ]
        );

        assert_eq!(
            history.undo(&mut doc),
            Some(UndoKind::Doc("Adjust duration".to_string()))
        );
        assert!((doc.duration - 6.0).abs() < 1e-6);

        assert_eq!(
            history.undo(&mut doc),
            Some(UndoKind::Voxel("Place stone_bricks".to_string()))
        );
        // Voxel undo marker leaves Sequence untouched
        assert_eq!(doc.name, "Voxel Castle");

        assert_eq!(
            history.undo(&mut doc),
            Some(UndoKind::Doc("Rename project".to_string()))
        );
        assert_eq!(doc.name, initial_name);

        // Redo replays in reverse order
        assert_eq!(
            history.redo(&mut doc),
            Some(UndoKind::Doc("Rename project".to_string()))
        );
        assert_eq!(doc.name, "Voxel Castle");

        assert_eq!(
            history.redo(&mut doc),
            Some(UndoKind::Voxel("Place stone_bricks".to_string()))
        );
        assert_eq!(
            history.redo(&mut doc),
            Some(UndoKind::Doc("Adjust duration".to_string()))
        );
        assert!((doc.duration - 12.0).abs() < 1e-6);
    }

    #[test]
    fn history_preserves_world_edits_on_doc_undo_redo() {
        let mut history = EditHistory::default();
        let mut doc = Sequence::demo();

        history.begin("Rename", &doc);
        doc.name = "After Rename".to_string();
        assert!(history.commit(&doc));

        // Simulate voxel edits added independently of doc history
        let patch = VoxelBlockPatch {
            x: 10,
            y: 64,
            z: -3,
            block_id: "minecraft:gold_block".to_string(),
        };
        doc.world_edits.push(patch.clone());

        assert_eq!(
            history.undo(&mut doc),
            Some(UndoKind::Doc("Rename".to_string()))
        );
        assert_eq!(doc.world_edits, vec![patch.clone()]);

        assert_eq!(
            history.redo(&mut doc),
            Some(UndoKind::Doc("Rename".to_string()))
        );
        assert_eq!(doc.world_edits, vec![patch]);
    }

    #[test]
    fn history_max_bytes_drops_oldest() {
        let mut doc = Sequence::demo();
        let one_snap_bytes = snapshot_doc(&doc).expect("snapshot").len();
        // Allow roughly 1-2 doc entries worth of bytes
        let mut history = EditHistory::with_limits(128, one_snap_bytes * 3);

        for i in 1..=5 {
            history.begin(format!("Edit {i}"), &doc);
            doc.name = format!("Project {i}");
            assert!(history.commit(&doc));
        }

        assert!(
            history.undo_len() < 5,
            "byte limit should have evicted older snapshots (len={})",
            history.undo_len()
        );
        assert_eq!(history.undo_label(), Some("Edit 5"));
    }
}
