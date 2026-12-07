//! Data-driven multi-stage quest definitions, objective tracking, rewards, and HUD lines.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Condition required to satisfy a quest [`ObjectiveDef`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ObjectiveKind {
    Collect { item: String, count: u32 },
    Kill { entity_or_prefab: String, count: u32 },
    TalkTo { npc: String },
    Reach { zone: String },
    Event { name: String, count: u32 },
    VarAtLeast { var: String, value: f64 },
}

impl Default for ObjectiveKind {
    fn default() -> Self {
        Self::Event {
            name: String::new(),
            count: 1,
        }
    }
}

impl ObjectiveKind {
    pub fn target_count(&self) -> u32 {
        match self {
            Self::Collect { count, .. }
            | Self::Kill { count, .. }
            | Self::Event { count, .. } => (*count).max(1),
            Self::TalkTo { .. } | Self::Reach { .. } => 1,
            Self::VarAtLeast { value, .. } => value.ceil().max(1.0) as u32,
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Collect { .. } => "Collect",
            Self::Kill { .. } => "Kill",
            Self::TalkTo { .. } => "Talk To",
            Self::Reach { .. } => "Reach Zone",
            Self::Event { .. } => "Event",
            Self::VarAtLeast { .. } => "Var At Least",
        }
    }
}

/// One trackable objective within a [`QuestStage`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObjectiveDef {
    pub id: String,
    pub text: String,
    pub kind: ObjectiveKind,
    pub optional: bool,
}

/// One sequential stage inside a [`QuestDef`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestStage {
    pub id: String,
    pub text: String,
    pub objectives: Vec<ObjectiveDef>,
}

/// Reward granted when a [`QuestDef`] reaches [`QuestStatus::Completed`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reward {
    Item { item: String, count: u32 },
    Stat { stat: String, delta: f64 },
    Event(String),
}

impl Default for Reward {
    fn default() -> Self {
        Self::Stat {
            stat: "xp".to_string(),
            delta: 50.0,
        }
    }
}

impl Reward {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Item { .. } => "Item",
            Self::Stat { .. } => "Stat",
            Self::Event(_) => "Event",
        }
    }
}

/// Creator-authored quest definition with prerequisites, stages, and completion rewards.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestDef {
    pub id: String,
    pub title: String,
    pub description: String,
    pub prerequisites: Vec<String>,
    pub stages: Vec<QuestStage>,
    pub rewards: Vec<Reward>,
    pub auto_start: bool,
}

/// Lifecycle state of a quest in [`QuestTracker`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QuestStatus {
    #[default]
    NotStarted,
    Active,
    Completed,
    Failed,
}

impl QuestStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotStarted => "not_started",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// Runtime progress snapshot for a single quest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestProgress {
    pub status: QuestStatus,
    pub stage_index: usize,
    pub objective_progress: BTreeMap<String, u32>,
}

/// Pure data signal mirrored from `studio-logic::GameSignal` to advance quests without crate coupling.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestSignal {
    pub name: String,
    pub subject: String,
    pub amount: u32,
}

impl QuestSignal {
    pub fn new(name: impl Into<String>, subject: impl Into<String>, amount: u32) -> Self {
        Self {
            name: name.into(),
            subject: subject.into(),
            amount,
        }
    }

    pub fn kill(entity_or_prefab: impl Into<String>, count: u32) -> Self {
        Self::new("entity.died", entity_or_prefab, count)
    }

    pub fn collect(item: impl Into<String>, count: u32) -> Self {
        Self::new("item.picked_up", item, count)
    }

    pub fn talk_to(npc: impl Into<String>) -> Self {
        Self::new("entity.interact", npc, 1)
    }

    pub fn reach(zone: impl Into<String>) -> Self {
        Self::new("zone.enter", zone, 1)
    }

    pub fn var(var: impl Into<String>, value: u32) -> Self {
        Self::new("var.changed", var, value)
    }

    pub fn custom(name: impl Into<String>, amount: u32) -> Self {
        Self::new(name, "", amount)
    }
}

/// Observable quest state transition emitted by [`QuestTracker`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum QuestOutcome {
    Started {
        quest: String,
    },
    ObjectiveProgress {
        quest: String,
        stage: String,
        objective: String,
        current: u32,
        target: u32,
    },
    StageAdvanced {
        quest: String,
        stage: String,
    },
    Completed {
        quest: String,
        rewards: Vec<Reward>,
    },
    Failed {
        quest: String,
    },
}

/// Pre-formatted line item rendered by the RPG quest tracker HUD.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudQuestLine {
    pub quest_id: String,
    pub quest_title: String,
    pub stage_text: String,
    pub objective_text: String,
    pub current: u32,
    pub target: u32,
    pub completed: bool,
    pub optional: bool,
}

/// Runtime tracker managing active, completed, and failed quests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuestTracker {
    pub states: BTreeMap<String, QuestProgress>,
}

impl QuestTracker {
    /// Returns the [`QuestStatus`] of `id` (`NotStarted` if never started).
    pub fn status(&self, id: &str) -> QuestStatus {
        self.states
            .get(id)
            .map(|p| p.status)
            .unwrap_or(QuestStatus::NotStarted)
    }

    /// Exports all tracked quest states as lowercase strings for [`crate::behavior::BehaviorContext`].
    pub fn status_map(&self) -> BTreeMap<String, String> {
        self.states
            .iter()
            .map(|(k, v)| (k.clone(), v.status.as_str().to_string()))
            .collect()
    }

    /// Starts quest `id` if it exists, is `NotStarted`, and all prerequisites are `Completed`.
    pub fn start(&mut self, defs: &[QuestDef], id: &str) -> Vec<QuestOutcome> {
        let Some(def) = defs.iter().find(|q| q.id == id) else {
            return Vec::new();
        };
        if self.status(id) != QuestStatus::NotStarted {
            return Vec::new();
        }
        if !def
            .prerequisites
            .iter()
            .all(|pre| self.status(pre) == QuestStatus::Completed)
        {
            return Vec::new();
        }

        self.states.insert(
            def.id.clone(),
            QuestProgress {
                status: QuestStatus::Active,
                stage_index: 0,
                objective_progress: BTreeMap::new(),
            },
        );
        let mut outcomes = vec![QuestOutcome::Started {
            quest: def.id.clone(),
        }];

        if def.stages.is_empty() {
            if let Some(p) = self.states.get_mut(&def.id) {
                p.status = QuestStatus::Completed;
            }
            outcomes.push(QuestOutcome::Completed {
                quest: def.id.clone(),
                rewards: def.rewards.clone(),
            });
        }

        outcomes
    }

    /// Marks an active quest as [`QuestStatus::Failed`].
    pub fn fail(&mut self, id: &str) -> Vec<QuestOutcome> {
        if let Some(prog) = self.states.get_mut(id)
            && prog.status == QuestStatus::Active
        {
            prog.status = QuestStatus::Failed;
            return vec![QuestOutcome::Failed {
                quest: id.to_string(),
            }];
        }
        Vec::new()
    }

    /// Explicitly increments objective `objective_id` on active quest `quest_id` by `amount`.
    pub fn advance_objective(
        &mut self,
        defs: &[QuestDef],
        quest_id: &str,
        objective_id: &str,
        amount: u32,
    ) -> Vec<QuestOutcome> {
        let Some(def) = defs.iter().find(|q| q.id == quest_id) else {
            return Vec::new();
        };
        let Some(prog) = self.states.get_mut(quest_id) else {
            return Vec::new();
        };
        if prog.status != QuestStatus::Active {
            return Vec::new();
        }
        let Some(stage) = def.stages.get(prog.stage_index) else {
            return Vec::new();
        };
        let Some(obj) = stage.objectives.iter().find(|o| o.id == objective_id) else {
            return Vec::new();
        };

        let target = obj.kind.target_count();
        let entry = prog
            .objective_progress
            .entry(obj.id.clone())
            .or_insert(0);
        let prev = *entry;
        *entry = (*entry).saturating_add(amount.max(1)).min(target);
        if *entry == prev {
            return Vec::new();
        }

        let mut outcomes = vec![QuestOutcome::ObjectiveProgress {
            quest: def.id.clone(),
            stage: stage.id.clone(),
            objective: obj.id.clone(),
            current: *entry,
            target,
        }];
        Self::check_stage_completion(def, prog, &mut outcomes);
        outcomes
    }

    /// Feeds a [`QuestSignal`] to all currently active quests, advancing objectives/stages as matched.
    pub fn on_signal(&mut self, defs: &[QuestDef], signal: &QuestSignal) -> Vec<QuestOutcome> {
        let mut outcomes = Vec::new();

        for def in defs {
            let Some(prog) = self.states.get_mut(&def.id) else {
                continue;
            };
            if prog.status != QuestStatus::Active {
                continue;
            }
            let Some(stage) = def.stages.get(prog.stage_index) else {
                continue;
            };

            let mut any_changed = false;
            for obj in &stage.objectives {
                let target = obj.kind.target_count();
                let current_before = prog.objective_progress.get(&obj.id).copied().unwrap_or(0);
                if current_before >= target {
                    continue;
                }

                let next_val = match &obj.kind {
                    ObjectiveKind::Collect { item, .. } => {
                        if matches!(
                            signal.name.as_str(),
                            "item.picked_up" | "item.collected" | "collect"
                        ) && signal.subject == *item
                        {
                            Some(
                                current_before
                                    .saturating_add(signal.amount.max(1))
                                    .min(target),
                            )
                        } else {
                            None
                        }
                    }
                    ObjectiveKind::Kill {
                        entity_or_prefab, ..
                    } => {
                        if matches!(signal.name.as_str(), "entity.died" | "kill")
                            && signal.subject == *entity_or_prefab
                        {
                            Some(
                                current_before
                                    .saturating_add(signal.amount.max(1))
                                    .min(target),
                            )
                        } else {
                            None
                        }
                    }
                    ObjectiveKind::TalkTo { npc } => {
                        if matches!(
                            signal.name.as_str(),
                            "entity.interact" | "npc.interact" | "talk_to"
                        ) && signal.subject == *npc
                        {
                            Some(1)
                        } else {
                            None
                        }
                    }
                    ObjectiveKind::Reach { zone } => {
                        if matches!(signal.name.as_str(), "zone.enter" | "reach")
                            && signal.subject == *zone
                        {
                            Some(1)
                        } else {
                            None
                        }
                    }
                    ObjectiveKind::Event { name, .. } => {
                        if signal.name == *name
                            || (signal.name == "event" && signal.subject == *name)
                        {
                            Some(
                                current_before
                                    .saturating_add(signal.amount.max(1))
                                    .min(target),
                            )
                        } else {
                            None
                        }
                    }
                    ObjectiveKind::VarAtLeast { var, .. } => {
                        if matches!(signal.name.as_str(), "var.changed" | "var")
                            && signal.subject == *var
                        {
                            Some(signal.amount.min(target))
                        } else {
                            None
                        }
                    }
                };

                if let Some(new_val) = next_val
                    && new_val > current_before
                {
                    prog.objective_progress.insert(obj.id.clone(), new_val);
                    outcomes.push(QuestOutcome::ObjectiveProgress {
                        quest: def.id.clone(),
                        stage: stage.id.clone(),
                        objective: obj.id.clone(),
                        current: new_val,
                        target,
                    });
                    any_changed = true;
                }
            }

            if any_changed {
                Self::check_stage_completion(def, prog, &mut outcomes);
            }
        }

        outcomes
    }

    fn check_stage_completion(
        def: &QuestDef,
        prog: &mut QuestProgress,
        outcomes: &mut Vec<QuestOutcome>,
    ) {
        let Some(stage) = def.stages.get(prog.stage_index) else {
            return;
        };
        let all_required_done = stage
            .objectives
            .iter()
            .filter(|o| !o.optional)
            .all(|o| {
                prog.objective_progress.get(&o.id).copied().unwrap_or(0) >= o.kind.target_count()
            });

        if !all_required_done {
            return;
        }

        if prog.stage_index + 1 < def.stages.len() {
            prog.stage_index += 1;
            prog.objective_progress.clear();
            let next_stage = &def.stages[prog.stage_index];
            outcomes.push(QuestOutcome::StageAdvanced {
                quest: def.id.clone(),
                stage: next_stage.id.clone(),
            });
        } else {
            prog.status = QuestStatus::Completed;
            outcomes.push(QuestOutcome::Completed {
                quest: def.id.clone(),
                rewards: def.rewards.clone(),
            });
        }
    }

    /// Builds HUD-ready lines for all currently active quests.
    pub fn tracked_hud_lines(&self, defs: &[QuestDef]) -> Vec<HudQuestLine> {
        let mut lines = Vec::new();
        for def in defs {
            let Some(prog) = self.states.get(&def.id) else {
                continue;
            };
            if prog.status != QuestStatus::Active {
                continue;
            }
            let Some(stage) = def.stages.get(prog.stage_index) else {
                continue;
            };
            let title = if def.title.is_empty() {
                def.id.clone()
            } else {
                def.title.clone()
            };
            if stage.objectives.is_empty() {
                lines.push(HudQuestLine {
                    quest_id: def.id.clone(),
                    quest_title: title,
                    stage_text: stage.text.clone(),
                    objective_text: stage.text.clone(),
                    current: 0,
                    target: 1,
                    completed: false,
                    optional: false,
                });
            } else {
                for obj in &stage.objectives {
                    let target = obj.kind.target_count();
                    let current = prog.objective_progress.get(&obj.id).copied().unwrap_or(0);
                    lines.push(HudQuestLine {
                        quest_id: def.id.clone(),
                        quest_title: title.clone(),
                        stage_text: stage.text.clone(),
                        objective_text: if obj.text.is_empty() {
                            obj.id.clone()
                        } else {
                            obj.text.clone()
                        },
                        current,
                        target,
                        completed: current >= target,
                        optional: obj.optional,
                    });
                }
            }
        }
        lines
    }
}
