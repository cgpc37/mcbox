//! Play-in-Editor (PIE) isolation: project snapshot capture/restore and a
//! world-change journal that tracks gameplay block edits, summoned entities,
//! gamerule mutations, and time changes so pressing Stop leaves the authored
//! project and world untouched.

use glam::{IVec3, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use studio_timeline::Sequence;

/// Minecraft entity tag applied to entities summoned during Play-in-Editor so
/// `/kill @e[tag=mcstudio_play]` cleanly removes all playtest spawns on Stop.
pub const PLAY_SUMMON_TAG: &str = "mcstudio_play";

/// Records every world-side mutation issued during a Play-in-Editor session so
/// the host can revert blocks, kill summoned entities, and restore gamerules/time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldChangeJournal {
    /// Original pre-play block states keyed by `[x, y, z]` (first-touch wins).
    originals: BTreeMap<[i32; 3], String>,
    /// Entity tags summoned during the play session (length = summoned entity count).
    summoned: Vec<String>,
    /// Original gamerule values recorded on first mutation during play (first-touch wins).
    gamerules: BTreeMap<String, String>,
    /// Original world time ticks captured on first time mutation during play.
    time_ticks: Option<i64>,
}

impl WorldChangeJournal {
    /// Records the pre-edit block state at `pos`. First-touch wins so repeated edits to
    /// the same voxel always revert back to the true pre-play block state.
    pub fn record_block(&mut self, pos: IVec3, old_state: &str) {
        self.originals
            .entry([pos.x, pos.y, pos.z])
            .or_insert_with(|| old_state.to_string());
    }

    /// Records a summoned entity tag (e.g. [`PLAY_SUMMON_TAG`] or a custom tag).
    pub fn record_summon(&mut self, tag: impl Into<String>) {
        let tag = tag.into();
        let trimmed = tag.trim();
        if !trimmed.is_empty() {
            self.summoned.push(trimmed.to_string());
        }
    }

    /// Records the original value of a gamerule before play mutated it. First-touch wins.
    pub fn record_gamerule(&mut self, rule: impl Into<String>, old_value: impl Into<String>) {
        let rule = rule.into();
        let trimmed = rule.trim();
        if !trimmed.is_empty() {
            self.gamerules
                .entry(trimmed.to_string())
                .or_insert_with(|| old_value.into());
        }
    }

    /// Captures the original world time ticks if not already recorded during this play session.
    pub fn record_time_if_unset(&mut self, ticks: i64) {
        if self.time_ticks.is_none() {
            self.time_ticks = Some(ticks);
        }
    }

    /// Number of distinct block coordinates touched during play.
    pub fn block_count(&self) -> usize {
        self.originals.len()
    }

    /// Number of entity summons recorded during play.
    pub fn summoned_count(&self) -> usize {
        self.summoned.len()
    }

    /// Number of distinct gamerules modified during play.
    pub fn gamerule_count(&self) -> usize {
        self.gamerules.len()
    }

    /// Original world time ticks recorded on first time mutation, if any.
    pub fn recorded_time_ticks(&self) -> Option<i64> {
        self.time_ticks
    }

    /// Returns `true` when no blocks, summons, gamerules, or time changes were recorded.
    pub fn is_empty(&self) -> bool {
        self.originals.is_empty()
            && self.summoned.is_empty()
            && self.gamerules.is_empty()
            && self.time_ticks.is_none()
    }

    /// Clears all journaled entries.
    pub fn clear(&mut self) {
        self.originals.clear();
        self.summoned.clear();
        self.gamerules.clear();
        self.time_ticks = None;
    }

    /// Returns all `(pos, original_block_state)` pairs needed to restore modified blocks
    /// via `StudioCommand::BulkVoxelApply`.
    pub fn revert_block_edits(&self) -> Vec<(IVec3, String)> {
        self.originals
            .iter()
            .map(|(&[x, y, z], state)| (IVec3::new(x, y, z), state.clone()))
            .collect()
    }

    /// Generates Minecraft slash commands to clean up summoned entities, restore modified
    /// gamerules, and restore world time ticks.
    ///
    /// Always includes `/kill @e[tag=mcstudio_play]` (deduplicated with any recorded tags),
    /// followed by any custom recorded tags, `/gamerule <rule> <old>`, and `/time set <ticks>`.
    pub fn revert_commands(&self) -> Vec<String> {
        let mut cmds = Vec::new();
        let mut seen_tags = BTreeSet::new();

        seen_tags.insert(PLAY_SUMMON_TAG.to_string());
        cmds.push(format!("/kill @e[tag={PLAY_SUMMON_TAG}]"));

        for tag in &self.summoned {
            if seen_tags.insert(tag.clone()) {
                cmds.push(format!("/kill @e[tag={tag}]"));
            }
        }

        for (rule, old_value) in &self.gamerules {
            cmds.push(format!("/gamerule {rule} {old_value}"));
        }

        if let Some(ticks) = self.time_ticks {
            cmds.push(format!("/time set {ticks}"));
        }

        cmds
    }
}

/// Complete pre-Play snapshot captured when entering `StudioRuntimeMode::PlayInHorizon`
/// and restored when returning to `StudioRuntimeMode::Editor`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySessionSnapshot {
    /// Serialized pre-play [`Sequence`] JSON (including all `extensions`).
    pub doc_json: String,
    /// Player world position before entering Play mode.
    pub player_pos: Vec3,
    /// Player yaw (degrees) before entering Play mode.
    pub player_yaw: f32,
    /// World time ticks before entering Play mode.
    pub time_ticks: i64,
    /// Live journal of block, entity, gamerule, and time changes made during Play.
    pub journal: WorldChangeJournal,
    /// Host frame index when Play began.
    pub started_at_frame: u64,
}

impl PlaySessionSnapshot {
    /// Captures a snapshot of `doc` and live player/world telemetry at play start.
    pub fn capture(
        doc: &Sequence,
        telemetry_pos: Vec3,
        yaw: f32,
        time_ticks: i64,
        started_at_frame: u64,
    ) -> Self {
        let doc_json = serde_json::to_string(doc).unwrap_or_default();
        Self {
            doc_json,
            player_pos: telemetry_pos,
            player_yaw: yaw,
            time_ticks,
            journal: WorldChangeJournal::default(),
            started_at_frame,
        }
    }

    /// Deserializes the captured pre-play [`Sequence`] bit-for-bit from `doc_json`.
    pub fn restore_doc(&self) -> Result<Sequence, String> {
        serde_json::from_str::<Sequence>(&self.doc_json)
            .map_err(|e| format!("Failed to restore Play-in-Editor snapshot: {e}"))
    }

    /// Formats a concise status-bar summary of what the session restore reverted.
    pub fn summary(&self) -> String {
        let blocks = self.journal.block_count();
        let entities = self.journal.summoned_count();
        let rules = self.journal.gamerule_count();
        if rules > 0 {
            format!(
                "Play session ended — {blocks} blocks, {entities} entities, {rules} gamerules restored"
            )
        } else {
            format!("Play session ended — {blocks} blocks, {entities} entities restored")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_first_touch_wins() {
        let mut journal = WorldChangeJournal::default();
        let pos = IVec3::new(4, 65, -8);

        journal.record_block(pos, "minecraft:grass_block");
        journal.record_block(pos, "minecraft:stone");
        journal.record_block(pos, "minecraft:air");

        assert_eq!(journal.block_count(), 1);
        assert_eq!(
            journal.revert_block_edits(),
            vec![(pos, "minecraft:grass_block".to_string())]
        );

        journal.record_gamerule("doMobSpawning", "true");
        journal.record_gamerule("doMobSpawning", "false");
        journal.record_time_if_unset(6000);
        journal.record_time_if_unset(18000);

        assert_eq!(journal.gamerule_count(), 1);
        assert_eq!(journal.recorded_time_ticks(), Some(6000));
        let cmds = journal.revert_commands();
        assert!(cmds.contains(&"/gamerule doMobSpawning true".to_string()));
        assert!(cmds.contains(&"/time set 6000".to_string()));
    }

    #[test]
    fn journal_revert_edits_restore_originals() {
        let mut journal = WorldChangeJournal::default();
        let p1 = IVec3::new(0, 64, 0);
        let p2 = IVec3::new(1, 64, 0);
        let p3 = IVec3::new(-2, 63, 5);

        journal.record_block(p1, "minecraft:dirt");
        journal.record_block(p2, "minecraft:oak_planks");
        journal.record_block(p3, "minecraft:lantern[hanging=true]");
        // Mutating p2 again keeps original oak_planks
        journal.record_block(p2, "minecraft:diamond_block");

        let edits = journal.revert_block_edits();
        assert_eq!(edits.len(), 3);
        assert!(edits.contains(&(p1, "minecraft:dirt".to_string())));
        assert!(edits.contains(&(p2, "minecraft:oak_planks".to_string())));
        assert!(edits.contains(&(p3, "minecraft:lantern[hanging=true]".to_string())));
    }

    #[test]
    fn journal_revert_commands_kill_tagged_and_restore_time() {
        let mut journal = WorldChangeJournal::default();
        journal.record_summon(PLAY_SUMMON_TAG);
        journal.record_summon(PLAY_SUMMON_TAG);
        journal.record_summon("crypt_guardian");
        journal.record_gamerule("doDaylightCycle", "true");
        journal.record_time_if_unset(1000);

        assert_eq!(journal.summoned_count(), 3);

        let cmds = journal.revert_commands();
        assert_eq!(
            cmds,
            vec![
                "/kill @e[tag=mcstudio_play]".to_string(),
                "/kill @e[tag=crypt_guardian]".to_string(),
                "/gamerule doDaylightCycle true".to_string(),
                "/time set 1000".to_string(),
            ]
        );
    }

    #[test]
    fn snapshot_restore_doc_bit_exact() {
        let mut doc = Sequence::demo();
        doc.extensions.insert(
            "rpg".to_string(),
            serde_json::json!({ "gold": 42, "quest": "crypt" }),
        );
        let original_json = serde_json::to_string(&doc).expect("serialize original");

        let mut snap = PlaySessionSnapshot::capture(
            &doc,
            Vec3::new(10.0, 64.0, -5.0),
            90.0,
            6000,
            120,
        );
        snap.journal
            .record_block(IVec3::new(10, 64, -5), "minecraft:air");
        snap.journal.record_summon(PLAY_SUMMON_TAG);

        // Mutate the live document heavily as gameplay would
        doc.name = "Corrupted during play".to_string();
        doc.actors.clear();
        doc.extensions.clear();

        let restored = snap.restore_doc().expect("restore doc");
        let restored_json = serde_json::to_string(&restored).expect("serialize restored");
        assert_eq!(restored_json, original_json);
        assert_eq!(snap.started_at_frame, 120);
        assert_eq!(
            snap.summary(),
            "Play session ended — 1 blocks, 1 entities restored"
        );
    }
}
