//! Twine-inspired visual branching dialogue tree subsystem with card-graph editor and runtime.
//!
//! Features:
//! - Serializable [`DialogueTree`], [`DialoguePassage`], [`DialogueTreeChoice`], and
//!   [`NarrativeAction`] (MC commands, Rhai snippets, variables, locked/free-camera cutscenes,
//!   PostFX transitions, accelerated time-of-day transitions, sounds, objectives, overlays).
//! - Deterministic [`DialogueTreeRuntime`] with char-accurate typewriter stepping, variable
//!   condition filtering, `auto_next_passage_id` continuation, and action draining.
//! - Interactive `egui 0.38` Twine-style pan-and-zoom card-graph editor
//!   ([`draw_dialogue_tree_editor`]) with draggable passage cards, cubic Bézier choice connectors
//!   with directional arrowheads, and an integrated passage inspector.

use egui::{
    Align2, Color32, CornerRadius, FontId, Key, PointerButton, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use studio_ui_kit::icons::{paint_close_x, paint_play};
use studio_ui_kit::tokens::{
    ACCENT_BLUE, ACCENT_GREEN, ACCENT_GREEN_BRIGHT, ACCENT_GREEN_FILL, ACCENT_GREEN_SOLID_BG,
    AMBER, AMBER_FILL, BG_HOVER, BG_PANEL, BG_SURFACE, BG_VOID, BORDER_STRONG, BORDER_SUBTLE,
    CHIP_RADIUS_U8, CORNER_RADIUS_U8, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use studio_ui_kit::widgets::{
    ButtonRole, PillTone, collapsible_section, empty_state_card, icon_button, status_pill,
    styled_button,
};

/// Key used inside `Sequence.extensions` when persisting a [`DialogueTree`].
pub const DIALOGUE_TREE_EXTENSION_KEY: &str = "dialogue_tree";

const MIN_ZOOM: f32 = 0.35;
const MAX_ZOOM: f32 = 2.0;
const DEFAULT_ZOOM: f32 = 0.90;
const CARD_WIDTH: f32 = 236.0;
const HEADER_HEIGHT: f32 = 28.0;
const CHOICE_ROW_HEIGHT: f32 = 22.0;

const CHOICE_WIRE_PALETTE: [Color32; 5] = [
    Color32::from_rgb(92, 186, 250),
    Color32::from_rgb(248, 178, 74),
    Color32::from_rgb(196, 128, 248),
    Color32::from_rgb(98, 224, 184),
    Color32::from_rgb(246, 118, 142),
];

fn default_next_id() -> u64 {
    1
}

fn default_true() -> bool {
    true
}

fn default_duration_s() -> f32 {
    3.0
}

fn default_transition_s() -> f32 {
    2.0
}

/// Side-effecting narrative/world action attached to passage entry or a player choice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum NarrativeAction {
    RunMcCommand {
        #[serde(default)]
        command: String,
    },
    RunRhai {
        #[serde(default)]
        snippet: String,
    },
    SetVariable {
        #[serde(default)]
        key: String,
        #[serde(default)]
        value: String,
    },
    PlayCutscene {
        #[serde(default)]
        name: String,
        #[serde(default = "default_true")]
        lock_camera: bool,
        #[serde(default = "default_duration_s")]
        duration_s: f32,
    },
    TransitionPostFx {
        #[serde(default)]
        preset: String,
        #[serde(default = "default_transition_s")]
        duration_s: f32,
    },
    TransitionTimeOfDay {
        #[serde(default)]
        target_ticks: i64,
        #[serde(default = "default_transition_s")]
        duration_s: f32,
    },
    PlaySound {
        #[serde(default)]
        sound: String,
    },
    SetObjective {
        #[serde(default)]
        text: String,
    },
    ShowOverlayText {
        #[serde(default)]
        text: String,
        #[serde(default = "default_duration_s")]
        duration_s: f32,
    },
}

impl NarrativeAction {
    /// Human-readable category label for editor menus and badges.
    pub fn label(&self) -> &'static str {
        match self {
            Self::RunMcCommand { .. } => "MC Command",
            Self::RunRhai { .. } => "Rhai Script",
            Self::SetVariable { .. } => "Set Variable",
            Self::PlayCutscene {
                lock_camera: true, ..
            } => "Cutscene (Locked Cam)",
            Self::PlayCutscene {
                lock_camera: false, ..
            } => "Cutscene (Free Cam)",
            Self::TransitionPostFx { .. } => "PostFX Transition",
            Self::TransitionTimeOfDay { .. } => "Time of Day Transition",
            Self::PlaySound { .. } => "Play Sound",
            Self::SetObjective { .. } => "Set Objective",
            Self::ShowOverlayText { .. } => "Show Overlay Text",
        }
    }

    /// Short compact summary suitable for card chips and inspector headers.
    pub fn summary(&self) -> String {
        match self {
            Self::RunMcCommand { command } => format!("CMD: {}", truncate_chars(command, 26)),
            Self::RunRhai { snippet } => format!("Rhai: {}", truncate_chars(snippet, 24)),
            Self::SetVariable { key, value } => format!("{key} = {value}"),
            Self::PlayCutscene {
                name,
                lock_camera,
                duration_s,
            } => format!(
                "{} ({}, {:.1}s)",
                truncate_chars(name, 20),
                if *lock_camera { "Locked" } else { "Free" },
                duration_s
            ),
            Self::TransitionPostFx { preset, duration_s } => {
                format!("FX '{preset}' ({duration_s:.1}s)")
            }
            Self::TransitionTimeOfDay {
                target_ticks,
                duration_s,
            } => format!("Time -> {target_ticks} ({duration_s:.1}s)"),
            Self::PlaySound { sound } => format!("SFX: {}", truncate_chars(sound, 22)),
            Self::SetObjective { text } => format!("Obj: {}", truncate_chars(text, 24)),
            Self::ShowOverlayText { text, duration_s } => {
                format!("Overlay: {} ({duration_s:.1}s)", truncate_chars(text, 18))
            }
        }
    }
}

/// A single branching choice link exiting a [`DialoguePassage`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DialogueTreeChoice {
    pub id: u64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub target_passage_id: Option<u64>,
    #[serde(default)]
    pub condition_var: String,
    #[serde(default)]
    pub condition_equals: String,
    #[serde(default)]
    pub actions: Vec<NarrativeAction>,
}

impl DialogueTreeChoice {
    /// Returns `true` if this choice's variable condition is satisfied (or has no condition).
    pub fn is_available(&self, variables: &BTreeMap<String, String>) -> bool {
        let key = self.condition_var.trim();
        if key.is_empty() {
            return true;
        }
        let actual = variables.get(key).map(String::as_str).unwrap_or("");
        actual == self.condition_equals.trim()
    }

    /// Returns `true` when this choice guards visibility on a variable condition.
    pub fn has_condition(&self) -> bool {
        !self.condition_var.trim().is_empty()
    }
}

/// A single Twine-style dialogue passage card inside a [`DialogueTree`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DialoguePassage {
    pub id: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub speaker: String,
    #[serde(default)]
    pub portrait_skin: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub pos: [f32; 2],
    #[serde(default)]
    pub choices: Vec<DialogueTreeChoice>,
    #[serde(default)]
    pub on_enter_actions: Vec<NarrativeAction>,
    #[serde(default)]
    pub auto_next_passage_id: Option<u64>,
    #[serde(default)]
    pub text_preset_override: Option<String>,
}

/// Serializable Twine-style branching dialogue tree persisted in `Sequence.extensions["dialogue_tree"]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DialogueTree {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub entry_passage_id: u64,
    #[serde(default)]
    pub passages: Vec<DialoguePassage>,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
}

impl Default for DialogueTree {
    fn default() -> Self {
        Self::new("Untitled Dialogue")
    }
}

impl DialogueTree {
    /// Creates an empty [`DialogueTree`] with a given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            entry_passage_id: 0,
            passages: Vec::new(),
            next_id: 1,
            variables: BTreeMap::new(),
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let max_existing = self
            .passages
            .iter()
            .flat_map(|p| std::iter::once(p.id).chain(p.choices.iter().map(|c| c.id)))
            .max()
            .unwrap_or(0);
        if self.next_id <= max_existing {
            self.next_id = max_existing + 1;
        }
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    /// Builds a rich 6-passage branching Twine demo story showcasing `/commands`, locked vs
    /// free-camera cutscenes, Noir B&W PostFX transitions, conditional choices, and an
    /// accelerated sunset-to-night time-of-day transition.
    pub fn demo_twine_story() -> Self {
        let mut tree = Self::new("Whispering Cave — Twine Branching Demo");
        tree.variables
            .insert("has_lantern".to_string(), "false".to_string());
        tree.variables
            .insert("waited_night".to_string(), "false".to_string());

        let p1 = tree.add_passage(
            "Ridge Arrival",
            "Chloe",
            "All right, this is here. The Whispering Cave sits right below the ridge — how do you want to approach it?",
            [40.0, 170.0],
        );
        let p2 = tree.add_passage(
            "Lantern Provision",
            "Chloe",
            "Smart call. That lantern will slice through the deep slate fog once we step past the waterfall.",
            [350.0, 20.0],
        );
        let p3 = tree.add_passage(
            "Accelerated Twilight",
            "Chloe",
            "Watch the horizon... the sun drops fast out here. By midnight the sculk lanterns wake up on their own.",
            [350.0, 220.0],
        );
        let p4 = tree.add_passage(
            "Noir Detective Descent",
            "Narrator",
            "Color drains from the valley as cold monochrome shadows stretch across the ancient cavern stones.",
            [350.0, 420.0],
        );
        let p5 = tree.add_passage(
            "Locked Cavern Sweep",
            "Chloe",
            "Hold still — listen to that low echo sweeping out of the archway. Something down there knows we arrived.",
            [680.0, 120.0],
        );
        let p6 = tree.add_passage(
            "Free-Cam Exploration",
            "Chloe",
            "Lead the way whenever you are ready. You have full camera control — I will stay right behind you.",
            [680.0, 350.0],
        );

        tree.entry_passage_id = p1;

        // Configure skins, overrides, and on-enter actions
        if let Some(pass) = tree.passage_mut(p1) {
            pass.portrait_skin = "chloe".to_string();
            pass.on_enter_actions = vec![
                NarrativeAction::SetObjective {
                    text: "Speak with Chloe at the ridge".to_string(),
                },
                NarrativeAction::PlaySound {
                    sound: "ambient.cave_wind".to_string(),
                },
            ];
        }
        if let Some(pass) = tree.passage_mut(p2) {
            pass.portrait_skin = "chloe".to_string();
            pass.on_enter_actions = vec![
                NarrativeAction::ShowOverlayText {
                    text: "Lantern Equipped".to_string(),
                    duration_s: 2.5,
                },
                NarrativeAction::RunRhai {
                    snippet: "log(\"Player claimed lantern from Chloe\");".to_string(),
                },
            ];
        }
        if let Some(pass) = tree.passage_mut(p3) {
            pass.portrait_skin = "chloe".to_string();
            pass.on_enter_actions = vec![
                NarrativeAction::ShowOverlayText {
                    text: "Sunset accelerates into midnight...".to_string(),
                    duration_s: 3.2,
                },
                NarrativeAction::PlaySound {
                    sound: "entity.warden.heartbeat".to_string(),
                },
            ];
        }
        if let Some(pass) = tree.passage_mut(p4) {
            pass.portrait_skin = "steve".to_string();
            pass.text_preset_override = Some("CinematicTypewriter".to_string());
            pass.on_enter_actions = vec![
                NarrativeAction::PlayCutscene {
                    name: "Noir_Cave_Reveal".to_string(),
                    lock_camera: true,
                    duration_s: 4.0,
                },
                NarrativeAction::SetObjective {
                    text: "Investigate the Monochrome Cavern".to_string(),
                },
            ];
        }
        if let Some(pass) = tree.passage_mut(p5) {
            pass.portrait_skin = "chloe".to_string();
            pass.auto_next_passage_id = Some(p6);
            pass.on_enter_actions = vec![
                NarrativeAction::PlayCutscene {
                    name: "Cavern_Dramatic_Sweep".to_string(),
                    lock_camera: true,
                    duration_s: 4.5,
                },
                NarrativeAction::RunMcCommand {
                    command: "/weather rain".to_string(),
                },
            ];
        }
        if let Some(pass) = tree.passage_mut(p6) {
            pass.portrait_skin = "chloe".to_string();
            pass.on_enter_actions = vec![
                NarrativeAction::PlayCutscene {
                    name: "Cave_Approach_FreeCam".to_string(),
                    lock_camera: false,
                    duration_s: 4.0,
                },
                NarrativeAction::SetObjective {
                    text: "Explore the Whispering Cave".to_string(),
                },
            ];
        }

        // Branching choices on Passage 1
        if let Some(cid) = tree.add_choice(p1, "Take a lantern (/give)", Some(p2))
            && let Some(c) = tree.choice_mut(p1, cid)
        {
            c.actions = vec![
                NarrativeAction::RunMcCommand {
                    command: "/give @p minecraft:lantern 1".to_string(),
                },
                NarrativeAction::SetVariable {
                    key: "has_lantern".to_string(),
                    value: "true".to_string(),
                },
            ];
        }
        if let Some(cid) = tree.add_choice(p1, "Fast-forward sunset to night", Some(p3))
            && let Some(c) = tree.choice_mut(p1, cid)
        {
            c.actions = vec![
                NarrativeAction::TransitionTimeOfDay {
                    target_ticks: 18000,
                    duration_s: 3.5,
                },
                NarrativeAction::SetVariable {
                    key: "waited_night".to_string(),
                    value: "true".to_string(),
                },
            ];
        }
        if let Some(cid) = tree.add_choice(p1, "Shift into Noir B&W mood", Some(p4))
            && let Some(c) = tree.choice_mut(p1, cid)
        {
            c.actions = vec![NarrativeAction::TransitionPostFx {
                preset: "noir".to_string(),
                duration_s: 1.8,
            }];
        }

        // Choices on Passage 2
        tree.add_choice(p2, "Watch locked-camera cave reveal", Some(p5));
        tree.add_choice(p2, "Walk in with free camera", Some(p6));

        // Choices on Passage 3
        if let Some(cid) = tree.add_choice(p3, "Layer Noir filter over midnight", Some(p4))
            && let Some(c) = tree.choice_mut(p3, cid)
        {
            c.actions = vec![NarrativeAction::TransitionPostFx {
                preset: "noir".to_string(),
                duration_s: 1.5,
            }];
        }
        tree.add_choice(p3, "Start locked-camera cavern sweep", Some(p5));
        tree.add_choice(p3, "Descend with free camera", Some(p6));

        // Choices on Passage 4
        if let Some(cid) = tree.add_choice(p4, "Restore color & explore freely", Some(p6))
            && let Some(c) = tree.choice_mut(p4, cid)
        {
            c.actions = vec![NarrativeAction::TransitionPostFx {
                preset: "clean".to_string(),
                duration_s: 1.2,
            }];
        }
        tree.add_choice(p4, "Keep Noir for the cavern sweep", Some(p5));

        // Choices on Passage 6 (including conditional choice unlocked when has_lantern == true)
        if let Some(cid) = tree.add_choice(p6, "Raise lantern to ignite sparks", None)
            && let Some(c) = tree.choice_mut(p6, cid)
        {
            c.condition_var = "has_lantern".to_string();
            c.condition_equals = "true".to_string();
            c.actions = vec![
                NarrativeAction::RunMcCommand {
                    command: "/particle minecraft:flame ~ ~1.5 ~ 0.3 0.3 0.3 0.01 16".to_string(),
                },
                NarrativeAction::PlaySound {
                    sound: "item.flintandsteel.use".to_string(),
                },
            ];
        }
        tree.add_choice(p6, "Head into the cave (End)", None);

        tree
    }

    /// Adds a new passage at `pos` and returns its unique passage ID.
    pub fn add_passage(
        &mut self,
        title: impl Into<String>,
        speaker: impl Into<String>,
        text: impl Into<String>,
        pos: [f32; 2],
    ) -> u64 {
        let id = self.alloc_id();
        self.passages.push(DialoguePassage {
            id,
            title: title.into(),
            speaker: speaker.into(),
            portrait_skin: "steve".to_string(),
            text: text.into(),
            pos,
            choices: Vec::new(),
            on_enter_actions: Vec::new(),
            auto_next_passage_id: None,
            text_preset_override: None,
        });
        if self.entry_passage_id == 0 || self.passages.len() == 1 {
            self.entry_passage_id = id;
        }
        id
    }

    /// Removes passage `id`, clears any dangling choice/auto-next links to it, and updates
    /// [`Self::entry_passage_id`] if needed. Returns `true` if a passage was removed.
    pub fn remove_passage(&mut self, id: u64) -> bool {
        let before = self.passages.len();
        self.passages.retain(|p| p.id != id);
        if self.passages.len() == before {
            return false;
        }
        for passage in &mut self.passages {
            if passage.auto_next_passage_id == Some(id) {
                passage.auto_next_passage_id = None;
            }
            for choice in &mut passage.choices {
                if choice.target_passage_id == Some(id) {
                    choice.target_passage_id = None;
                }
            }
        }
        if self.entry_passage_id == id {
            self.entry_passage_id = self.passages.first().map(|p| p.id).unwrap_or(0);
        }
        true
    }

    /// Appends a branching choice to passage `passage_id` and returns the new choice ID.
    pub fn add_choice(
        &mut self,
        passage_id: u64,
        label: impl Into<String>,
        target_passage_id: Option<u64>,
    ) -> Option<u64> {
        if !self.passages.iter().any(|p| p.id == passage_id) {
            return None;
        }
        let cid = self.alloc_id();
        if let Some(passage) = self.passage_mut(passage_id) {
            passage.choices.push(DialogueTreeChoice {
                id: cid,
                label: label.into(),
                target_passage_id,
                condition_var: String::new(),
                condition_equals: String::new(),
                actions: Vec::new(),
            });
            Some(cid)
        } else {
            None
        }
    }

    /// Immutable lookup of a passage by ID.
    pub fn passage(&self, id: u64) -> Option<&DialoguePassage> {
        self.passages.iter().find(|p| p.id == id)
    }

    /// Mutable lookup of a passage by ID.
    pub fn passage_mut(&mut self, id: u64) -> Option<&mut DialoguePassage> {
        self.passages.iter_mut().find(|p| p.id == id)
    }

    /// Case-insensitive lookup of a passage by title (useful for trigger zone jumps).
    pub fn passage_by_title(&self, title: &str) -> Option<&DialoguePassage> {
        let needle = title.trim();
        if needle.is_empty() {
            return None;
        }
        self.passages
            .iter()
            .find(|p| p.title.trim().eq_ignore_ascii_case(needle))
    }

    /// Mutable lookup of a specific choice inside a passage.
    pub fn choice_mut(&mut self, passage_id: u64, choice_id: u64) -> Option<&mut DialogueTreeChoice> {
        self.passage_mut(passage_id)?
            .choices
            .iter_mut()
            .find(|c| c.id == choice_id)
    }

    /// Arranges all passages cleanly left-to-right by BFS depth from [`Self::entry_passage_id`].
    pub fn auto_layout(&mut self) {
        if self.passages.is_empty() {
            return;
        }
        let mut depth: BTreeMap<u64, usize> = BTreeMap::new();
        let mut queue: VecDeque<u64> = VecDeque::new();
        let start = if self.passage(self.entry_passage_id).is_some() {
            self.entry_passage_id
        } else {
            self.passages[0].id
        };
        depth.insert(start, 0);
        queue.push_back(start);

        while let Some(pid) = queue.pop_front() {
            let d = depth[&pid];
            let mut next_ids: Vec<u64> = Vec::new();
            if let Some(p) = self.passage(pid) {
                for c in &p.choices {
                    if let Some(tid) = c.target_passage_id {
                        next_ids.push(tid);
                    }
                }
                if let Some(tid) = p.auto_next_passage_id {
                    next_ids.push(tid);
                }
            }
            for tid in next_ids {
                if !depth.contains_key(&tid) && self.passage(tid).is_some() {
                    depth.insert(tid, d + 1);
                    queue.push_back(tid);
                }
            }
        }

        // Place unreachable islands in an extra column to the right
        let max_depth = depth.values().copied().max().unwrap_or(0);
        for p in &self.passages {
            depth.entry(p.id).or_insert(max_depth + 1);
        }

        let mut cols: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
        for p in &self.passages {
            let col = depth[&p.id];
            cols.entry(col).or_default().push(p.id);
        }

        let col_spacing = CARD_WIDTH + 84.0;
        let row_spacing = 210.0;
        for (col_idx, ids) in cols {
            let x = 40.0 + col_idx as f32 * col_spacing;
            let count = ids.len();
            let total_h = (count.saturating_sub(1)) as f32 * row_spacing;
            let start_y = (220.0 - total_h * 0.5).max(32.0);
            for (row_idx, pid) in ids.into_iter().enumerate() {
                if let Some(p) = self.passage_mut(pid) {
                    p.pos = [x, start_y + row_idx as f32 * row_spacing];
                }
            }
        }
    }

    /// Serializes this [`DialogueTree`] to a `serde_json::Value` for `Sequence.extensions`.
    pub fn to_extension_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Deserializes a [`DialogueTree`] from a `serde_json::Value`.
    pub fn from_extension_value(value: &serde_json::Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }
}

/// Pure deterministic runtime executing a [`DialogueTree`] with typewriter stepping and actions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DialogueTreeRuntime {
    pub active_passage_id: Option<u64>,
    pub revealed_chars: f32,
    pub line_complete: bool,
    pub pending_actions: Vec<NarrativeAction>,
    /// Live runtime variables seeded from [`DialogueTree::variables`] on [`Self::start`] and
    /// updated immediately by [`NarrativeAction::SetVariable`].
    pub variables: BTreeMap<String, String>,
    active_text_len: usize,
}

impl DialogueTreeRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts execution at `tree.entry_passage_id` (falling back to the first passage if unset).
    ///
    /// Queues the entry passage's `on_enter_actions` into [`Self::pending_actions`].
    pub fn start(&mut self, tree: &DialogueTree) {
        self.variables = tree.variables.clone();
        self.pending_actions.clear();
        let start_id = if tree.passage(tree.entry_passage_id).is_some() {
            Some(tree.entry_passage_id)
        } else {
            tree.passages.first().map(|p| p.id)
        };
        if let Some(pid) = start_id {
            let actions = self.enter_passage(tree, pid);
            self.pending_actions.extend(actions);
        } else {
            self.stop();
        }
    }

    /// Starts execution directly at a specific `passage_id`.
    ///
    /// Queues the entered passage's `on_enter_actions` into [`Self::pending_actions`].
    pub fn start_at(&mut self, tree: &DialogueTree, passage_id: u64) {
        for (k, v) in &tree.variables {
            self.variables.entry(k.clone()).or_insert_with(|| v.clone());
        }
        self.pending_actions.clear();
        let actions = self.enter_passage(tree, passage_id);
        self.pending_actions.extend(actions);
    }

    /// Starts execution at the passage matching `passage_title` (case-insensitive), falling back
    /// to [`Self::start`] when `passage_title` is empty.
    pub fn start_by_title(&mut self, tree: &DialogueTree, passage_title: &str) -> bool {
        if passage_title.trim().is_empty() {
            self.start(tree);
            return self.active_passage_id.is_some();
        }
        if let Some(pass) = tree.passage_by_title(passage_title) {
            self.start_at(tree, pass.id);
            true
        } else {
            false
        }
    }

    /// Stops any active dialogue session.
    pub fn stop(&mut self) {
        self.active_passage_id = None;
        self.revealed_chars = 0.0;
        self.line_complete = false;
        self.active_text_len = 0;
    }

    /// Advances the typewriter reveal by `dt` seconds at `chars_per_sec`.
    ///
    /// Returns `true` whenever at least one new character was just revealed so the host can play
    /// a soft typewriter blip sound.
    pub fn tick(&mut self, dt: f32, chars_per_sec: f32) -> bool {
        if self.active_passage_id.is_none() || self.line_complete {
            return false;
        }
        let dt = dt.max(0.0);
        if dt <= 0.0 {
            return false;
        }
        let total = self.active_text_len;
        let prev_shown = (self.revealed_chars.floor().max(0.0) as usize).min(total);
        if prev_shown >= total {
            self.line_complete = true;
            return false;
        }
        let speed = chars_per_sec.max(1.0);
        self.revealed_chars = (self.revealed_chars + speed * dt).min(total as f32);
        let now_shown = (self.revealed_chars.floor().max(0.0) as usize).min(total);
        if now_shown >= total {
            self.line_complete = true;
        }
        now_shown > prev_shown
    }

    /// If the current line is still typing, reveals it completely immediately.
    ///
    /// If the line is already complete and there are no available branching choices, advances to
    /// `auto_next_passage_id` (queuing its `on_enter_actions` into [`Self::pending_actions`]) or
    /// finishes the conversation if none is set.
    pub fn advance_or_finish(&mut self, tree: &DialogueTree) {
        let Some(pid) = self.active_passage_id else {
            return;
        };
        if !self.line_complete {
            self.revealed_chars = self.active_text_len as f32;
            self.line_complete = true;
            return;
        }
        let Some(passage) = tree.passage(pid) else {
            self.stop();
            return;
        };
        // If there are available choices, keep dialogue open until the player selects one.
        let has_choices = passage
            .choices
            .iter()
            .any(|c| c.is_available(&self.variables));
        if has_choices {
            return;
        }
        if let Some(next_id) = passage.auto_next_passage_id {
            let actions = self.enter_passage(tree, next_id);
            self.pending_actions.extend(actions);
        } else {
            self.stop();
        }
    }

    /// Selects the `choice_idx`-th *available* choice on the active passage.
    ///
    /// Executes any `SetVariable` actions against [`Self::variables`], transitions to the choice's
    /// target passage (or ends the conversation when `target_passage_id` is `None`), and returns
    /// all triggered choice + entered-passage [`NarrativeAction`]s.
    pub fn choose(&mut self, tree: &DialogueTree, choice_idx: usize) -> Vec<NarrativeAction> {
        let Some(pid) = self.active_passage_id else {
            return Vec::new();
        };
        let Some(passage) = tree.passage(pid) else {
            self.stop();
            return Vec::new();
        };
        let visible: Vec<&DialogueTreeChoice> = passage
            .choices
            .iter()
            .filter(|c| c.is_available(&self.variables))
            .collect();
        let Some(choice) = visible.get(choice_idx).copied() else {
            return Vec::new();
        };

        let mut emitted = Vec::new();
        for action in &choice.actions {
            self.apply_action_side_effects(action);
            emitted.push(action.clone());
        }

        if let Some(target_id) = choice.target_passage_id {
            let enter_actions = self.enter_passage(tree, target_id);
            emitted.extend(enter_actions);
        } else {
            self.stop();
        }

        emitted
    }

    /// Drains and returns all queued [`NarrativeAction`]s accumulated from [`Self::start`],
    /// [`Self::start_at`], or [`Self::advance_or_finish`].
    pub fn drain_actions(&mut self) -> Vec<NarrativeAction> {
        std::mem::take(&mut self.pending_actions)
    }

    /// Returns the currently active [`DialoguePassage`], if a conversation is running.
    pub fn active_passage<'a>(&self, tree: &'a DialogueTree) -> Option<&'a DialoguePassage> {
        self.active_passage_id.and_then(|id| tree.passage(id))
    }

    /// Returns all currently available (condition-passing) choices on the active passage.
    pub fn available_choices<'a>(&self, tree: &'a DialogueTree) -> Vec<&'a DialogueTreeChoice> {
        let Some(passage) = self.active_passage(tree) else {
            return Vec::new();
        };
        passage
            .choices
            .iter()
            .filter(|c| c.is_available(&self.variables))
            .collect()
    }

    /// Returns the number of characters currently revealed by the typewriter.
    pub fn revealed_char_count(&self) -> usize {
        self.revealed_chars.floor().max(0.0) as usize
    }

    /// Returns the currently visible UTF-8-safe prefix of the active passage's text.
    pub fn visible_text(&self, tree: &DialogueTree) -> String {
        let Some(passage) = self.active_passage(tree) else {
            return String::new();
        };
        passage
            .text
            .chars()
            .take(self.revealed_char_count())
            .collect()
    }

    fn enter_passage(&mut self, tree: &DialogueTree, passage_id: u64) -> Vec<NarrativeAction> {
        let Some(passage) = tree.passage(passage_id) else {
            self.stop();
            return Vec::new();
        };
        self.active_passage_id = Some(passage.id);
        self.revealed_chars = 0.0;
        self.active_text_len = passage.text.chars().count();
        self.line_complete = self.active_text_len == 0;

        let mut emitted = Vec::new();
        for action in &passage.on_enter_actions {
            self.apply_action_side_effects(action);
            emitted.push(action.clone());
        }
        emitted
    }

    fn apply_action_side_effects(&mut self, action: &NarrativeAction) {
        if let NarrativeAction::SetVariable { key, value } = action {
            let trimmed = key.trim();
            if !trimmed.is_empty() {
                self.variables.insert(trimmed.to_string(), value.clone());
            }
        }
    }
}

/// Persistent UI state for [`draw_dialogue_tree_editor`].
#[derive(Clone, Debug)]
pub struct DialogueTreeEditorState {
    pub pan: Vec2,
    pub zoom: f32,
    pub selected_passage_id: Option<u64>,
    pub show_inspector: bool,
    pub inspector_width: f32,
    pub new_var_key: String,
    pub new_var_value: String,
    dragging_passage_id: Option<u64>,
    panning: bool,
    needs_frame_all: bool,
    card_heights: BTreeMap<u64, f32>,
}

impl Default for DialogueTreeEditorState {
    fn default() -> Self {
        Self {
            pan: Vec2::new(36.0, 52.0),
            zoom: DEFAULT_ZOOM,
            selected_passage_id: None,
            show_inspector: true,
            inspector_width: 332.0,
            new_var_key: String::new(),
            new_var_value: String::new(),
            dragging_passage_id: None,
            panning: false,
            needs_frame_all: true,
            card_heights: BTreeMap::new(),
        }
    }
}

impl DialogueTreeEditorState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests fitting all passage cards cleanly inside the viewport on the next render.
    pub fn request_frame_all(&mut self) {
        self.needs_frame_all = true;
    }

    fn graph_to_screen(&self, canvas_min: Pos2, pos: [f32; 2]) -> Pos2 {
        Pos2::new(
            canvas_min.x + self.pan.x + pos[0] * self.zoom,
            canvas_min.y + self.pan.y + pos[1] * self.zoom,
        )
    }

    fn screen_to_graph(&self, canvas_min: Pos2, p: Pos2) -> [f32; 2] {
        [
            (p.x - canvas_min.x - self.pan.x) / self.zoom,
            (p.y - canvas_min.y - self.pan.y) / self.zoom,
        ]
    }

    fn frame_all(&mut self, tree: &DialogueTree, canvas_rect: Rect) {
        if tree.passages.is_empty() || canvas_rect.width() < 40.0 || canvas_rect.height() < 40.0 {
            self.pan = Vec2::new(36.0, 52.0);
            self.zoom = DEFAULT_ZOOM;
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for p in &tree.passages {
            let h = self
                .card_heights
                .get(&p.id)
                .copied()
                .unwrap_or_else(|| estimate_card_height(p));
            min_x = min_x.min(p.pos[0]);
            min_y = min_y.min(p.pos[1]);
            max_x = max_x.max(p.pos[0] + CARD_WIDTH);
            max_y = max_y.max(p.pos[1] + h);
        }
        let bw = (max_x - min_x).max(160.0);
        let bh = (max_y - min_y).max(120.0);
        let pad = 36.0;
        let avail_w = (canvas_rect.width() - pad * 2.0).max(80.0);
        let avail_h = (canvas_rect.height() - pad * 2.0).max(80.0);
        let zoom = (avail_w / bw).min(avail_h / bh).clamp(0.55, 1.15);
        self.zoom = zoom;

        let cx = 0.5 * (min_x + max_x);
        let cy = 0.5 * (min_y + max_y);
        self.pan = Vec2::new(
            canvas_rect.width() * 0.5 - cx * zoom,
            canvas_rect.height() * 0.5 - cy * zoom,
        );
    }
}

/// Renders the interactive Twine-style visual branching dialogue editor and passage inspector.
///
/// Returns `Some(passage_id)` on the frame the user clicks **Test Play** (or a passage's quick-play
/// button) so the host can launch [`DialogueTreeRuntime::start_at`] immediately.
pub fn draw_dialogue_tree_editor(
    tree: &mut DialogueTree,
    editor: &mut DialogueTreeEditorState,
    ui: &mut Ui,
) -> Option<u64> {
    let mut test_play_passage: Option<u64> = None;

    // Ensure selection stays valid
    if let Some(sel) = editor.selected_passage_id
        && tree.passage(sel).is_none()
    {
        editor.selected_passage_id = None;
    }
    if editor.selected_passage_id.is_none() && !tree.passages.is_empty() {
        editor.selected_passage_id = if tree.passage(tree.entry_passage_id).is_some() {
            Some(tree.entry_passage_id)
        } else {
            Some(tree.passages[0].id)
        };
    }

    // ── Top Toolbar ──────────────────────────────────────────────────────────
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Twine Story")
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add(
            egui::TextEdit::singleline(&mut tree.name)
                .desired_width(136.0)
                .hint_text("Story title..."),
        );
        ui.separator();

        if styled_button(ui, "+ Passage", ButtonRole::Secondary).clicked() {
            let pos = next_new_passage_pos(tree, editor.selected_passage_id);
            let n = tree.passages.len() + 1;
            let pid = tree.add_passage(
                format!("Passage {n}"),
                "Chloe",
                "Write dialogue text here...",
                pos,
            );
            editor.selected_passage_id = Some(pid);
        }

        if styled_button(ui, "Auto-Layout", ButtonRole::Secondary).clicked() {
            tree.auto_layout();
            editor.request_frame_all();
        }

        if styled_button(ui, "Frame", ButtonRole::Secondary).clicked() {
            editor.request_frame_all();
        }

        if styled_button(ui, "Demo", ButtonRole::Ghost).clicked() {
            *tree = DialogueTree::demo_twine_story();
            editor.selected_passage_id = Some(tree.entry_passage_id);
            editor.request_frame_all();
        }

        let play_target = editor
            .selected_passage_id
            .or_else(|| (tree.entry_passage_id != 0).then_some(tree.entry_passage_id))
            .or_else(|| tree.passages.first().map(|p| p.id));

        ui.add_enabled_ui(play_target.is_some(), |ui| {
            if draw_play_button(ui, "Test Play", true).clicked() {
                test_play_passage = play_target;
            }
        });

        ui.separator();
        ui.label(
            RichText::new(format!(
                "{} passages · {}%",
                tree.passages.len(),
                (editor.zoom * 100.0).round() as i32
            ))
            .small()
            .monospace()
            .color(TEXT_SECONDARY),
        );
        let insp_label = if editor.show_inspector {
            "Hide Inspector"
        } else {
            "Show Inspector"
        };
        if ui
            .selectable_label(editor.show_inspector, insp_label)
            .clicked()
        {
            editor.show_inspector = !editor.show_inspector;
        }
    });
    ui.separator();

    // ── Split Canvas + Right Passage Inspector ──────────────────────────────
    let total_avail = ui.available_size().max(Vec2::new(360.0, 260.0));
    let inspector_w = if editor.show_inspector && total_avail.x >= 520.0 {
        editor.inspector_width.clamp(250.0, total_avail.x * 0.45)
    } else {
        0.0
    };
    let canvas_w = if inspector_w > 0.0 {
        (total_avail.x - inspector_w - 10.0).max(220.0)
    } else {
        total_avail.x
    };

    ui.horizontal_top(|ui| {
        // Left/Center Pan & Zoom Card Canvas
        let (canvas_rect, _canvas_resp) =
            ui.allocate_exact_size(Vec2::new(canvas_w, total_avail.y), Sense::click_and_drag());
        if let Some(pid) = draw_twine_canvas(ui, canvas_rect, tree, editor) {
            test_play_passage = Some(pid);
        }

        // Right Passage Inspector
        if inspector_w > 0.0 {
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(
                Vec2::new(inspector_w, total_avail.y),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    egui::Frame::group(ui.style())
                        .fill(BG_PANEL)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            if let Some(pid) = draw_passage_inspector(ui, tree, editor) {
                                test_play_passage = Some(pid);
                            }
                        });
                },
            );
        }
    });

    test_play_passage
}

/// Paints a crisp button with a vector play triangle icon (zero tofu glyphs).
fn draw_play_button(ui: &mut Ui, label: &str, primary: bool) -> egui::Response {
    let fg = if primary {
        Color32::WHITE
    } else {
        ACCENT_GREEN_BRIGHT
    };
    let font = FontId::proportional(11.5);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let icon_w = 11.0;
    let pad = Vec2::new(8.0, 4.0);
    let desired = Vec2::new(icon_w + 4.0 + galley.size().x + pad.x * 2.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let (fill, stroke) = if primary {
            (
                if hovered {
                    ACCENT_GREEN
                } else {
                    ACCENT_GREEN_SOLID_BG
                },
                Stroke::new(1.0, ACCENT_GREEN),
            )
        } else {
            (
                if hovered { BG_HOVER } else { BG_SURFACE },
                Stroke::new(1.0, if hovered { BORDER_STRONG } else { BORDER_SUBTLE }),
            )
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(CORNER_RADIUS_U8),
            fill,
            stroke,
            StrokeKind::Inside,
        );
        let tri_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad.x + icon_w * 0.5, rect.center().y),
            Vec2::splat(icon_w),
        );
        paint_play(painter, tri_rect, fg);
        painter.galley(
            Pos2::new(
                tri_rect.right() + 4.0,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }

    response
}

fn next_new_passage_pos(tree: &DialogueTree, selected: Option<u64>) -> [f32; 2] {
    if let Some(sel_id) = selected
        && let Some(p) = tree.passage(sel_id)
    {
        return [p.pos[0] + CARD_WIDTH + 68.0, p.pos[1] + 28.0];
    }
    let idx = tree.passages.len();
    [
        40.0 + (idx % 4) as f32 * (CARD_WIDTH + 56.0),
        40.0 + (idx / 4) as f32 * 210.0,
    ]
}

fn estimate_card_height(passage: &DialoguePassage) -> f32 {
    let base = HEADER_HEIGHT + 24.0 + 54.0;
    let choice_h = if passage.choices.is_empty() {
        if passage.auto_next_passage_id.is_some() {
            CHOICE_ROW_HEIGHT + 8.0
        } else {
            10.0
        }
    } else {
        passage.choices.len() as f32 * CHOICE_ROW_HEIGHT + 12.0
    };
    base + choice_h
}

fn draw_twine_canvas(
    ui: &mut Ui,
    canvas_rect: Rect,
    tree: &mut DialogueTree,
    editor: &mut DialogueTreeEditorState,
) -> Option<u64> {
    if editor.needs_frame_all {
        editor.frame_all(tree, canvas_rect);
        editor.needs_frame_all = false;
    }

    let canvas_min = canvas_rect.min;
    let painter = ui.painter().with_clip_rect(canvas_rect);

    // 1. Dark studio canvas backdrop + zoom-aware grid
    painter.rect_filled(canvas_rect, CornerRadius::same(CORNER_RADIUS_U8), BG_VOID);
    draw_canvas_grid(&painter, canvas_rect, editor.pan, editor.zoom);

    // Capture pointer snapshot outside any locks
    let (
        pointer_pos,
        pointer_delta,
        lmb_pressed,
        lmb_down,
        lmb_double_clicked,
        mmb_down,
        rmb_down,
        space_down,
        scroll_y,
        zoom_gesture,
    ) = ui.input(|i| {
        (
            i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
            i.pointer.delta(),
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Primary),
            i.pointer.button_double_clicked(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Middle),
            i.pointer.button_down(PointerButton::Secondary),
            i.key_down(Key::Space),
            i.smooth_scroll_delta.y,
            i.zoom_delta(),
        )
    });
    let pointer_in_canvas = pointer_pos.is_some_and(|p| canvas_rect.contains(p));

    // 2. Cursor-anchored wheel zoom
    if pointer_in_canvas {
        let mut factor = zoom_gesture;
        if scroll_y.abs() > 0.1 {
            factor *= (1.0 + scroll_y * 0.0018).clamp(0.80, 1.25);
        }
        if (factor - 1.0).abs() > 1e-4
            && let Some(cursor) = pointer_pos
        {
            let new_zoom = (editor.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            let graph_pt = editor.screen_to_graph(canvas_min, cursor);
            editor.zoom = new_zoom;
            editor.pan = Vec2::new(
                cursor.x - canvas_min.x - graph_pt[0] * new_zoom,
                cursor.y - canvas_min.y - graph_pt[1] * new_zoom,
            );
        }
    }

    // 3. Precompute card rects and connector port coordinates
    let zoom = editor.zoom;
    let mut card_rects: BTreeMap<u64, Rect> = BTreeMap::new();
    let mut input_ports: BTreeMap<u64, Pos2> = BTreeMap::new();
    let mut choice_ports: BTreeMap<(u64, usize), Pos2> = BTreeMap::new();
    let mut auto_next_ports: BTreeMap<u64, Pos2> = BTreeMap::new();

    for passage in &tree.passages {
        let h = estimate_card_height(passage);
        editor.card_heights.insert(passage.id, h);
        let top_left = editor.graph_to_screen(canvas_min, passage.pos);
        let rect = Rect::from_min_size(top_left, Vec2::new(CARD_WIDTH * zoom, h * zoom));
        card_rects.insert(passage.id, rect);
        input_ports.insert(
            passage.id,
            Pos2::new(rect.left(), rect.top() + HEADER_HEIGHT * zoom * 0.5),
        );

        let choices_top = rect.top() + (HEADER_HEIGHT + 24.0 + 54.0) * zoom;
        for (c_idx, _) in passage.choices.iter().enumerate() {
            let cy = choices_top + (c_idx as f32 + 0.5) * CHOICE_ROW_HEIGHT * zoom;
            choice_ports.insert((passage.id, c_idx), Pos2::new(rect.right(), cy));
        }
        if passage.auto_next_passage_id.is_some() {
            let ay = if passage.choices.is_empty() {
                choices_top + 0.5 * CHOICE_ROW_HEIGHT * zoom
            } else {
                rect.bottom() - 8.0 * zoom
            };
            auto_next_ports.insert(passage.id, Pos2::new(rect.right(), ay));
        }
    }

    // Collect connected target passages for port-fill state
    let mut has_incoming: BTreeSet<u64> = BTreeSet::new();
    for passage in &tree.passages {
        if let Some(tid) = passage.auto_next_passage_id {
            has_incoming.insert(tid);
        }
        for c in &passage.choices {
            if let Some(tid) = c.target_passage_id {
                has_incoming.insert(tid);
            }
        }
    }

    // 4. Draw smooth cubic Bézier connectors with directional arrowheads
    for passage in &tree.passages {
        let from_selected = editor.selected_passage_id == Some(passage.id);

        for (c_idx, choice) in passage.choices.iter().enumerate() {
            let Some(target_id) = choice.target_passage_id else {
                continue;
            };
            let (Some(&p0), Some(&p3)) =
                (choice_ports.get(&(passage.id, c_idx)), input_ports.get(&target_id))
            else {
                continue;
            };
            let base_col = CHOICE_WIRE_PALETTE[c_idx % CHOICE_WIRE_PALETTE.len()];
            let wire_col = if from_selected || editor.selected_passage_id == Some(target_id) {
                brighten(base_col, 28)
            } else {
                base_col
            };
            let width = (if from_selected { 2.6 } else { 2.0 }) * zoom.clamp(0.6, 1.5);
            draw_bezier_connector(&painter, p0, p3, zoom, wire_col, width);

            if zoom >= 0.72 && !choice.label.trim().is_empty() {
                let mid = cubic_bezier_midpoint(p0, p3, zoom);
                let pill_text = if choice.has_condition() {
                    format!("? {}", truncate_chars(&choice.label, 18))
                } else {
                    truncate_chars(&choice.label, 20)
                };
                let font = FontId::proportional((9.5 * zoom).clamp(8.0, 12.0));
                let galley = painter.layout_no_wrap(pill_text, font, Color32::WHITE);
                let pill_rect = Rect::from_center_size(
                    mid,
                    galley.size() + Vec2::new(10.0 * zoom, 5.0 * zoom),
                );
                painter.rect_filled(
                    pill_rect,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(16, 20, 28, 224),
                );
                painter.rect_stroke(
                    pill_rect,
                    CornerRadius::same(4),
                    Stroke::new(1.0, wire_col),
                    StrokeKind::Inside,
                );
                painter.galley(
                    Pos2::new(
                        pill_rect.center().x - galley.size().x * 0.5,
                        pill_rect.center().y - galley.size().y * 0.5,
                    ),
                    galley,
                    Color32::WHITE,
                );
            }
        }

        if let Some(target_id) = passage.auto_next_passage_id
            && let (Some(&p0), Some(&p3)) =
                (auto_next_ports.get(&passage.id), input_ports.get(&target_id))
        {
            let width = 2.2 * zoom.clamp(0.6, 1.5);
            draw_bezier_connector(&painter, p0, p3, zoom, ACCENT_GREEN_BRIGHT, width);
        }
    }

    // 5. Render Passage Cards & collect hit-test targets
    let mut clicked_card: Option<u64> = None;
    let mut play_clicked_card: Option<u64> = None;

    for passage in &tree.passages {
        let Some(&card_rect) = card_rects.get(&passage.id) else {
            continue;
        };
        if !card_rect.expand(32.0).intersects(canvas_rect) {
            continue;
        }
        let is_entry = passage.id == tree.entry_passage_id;
        let is_selected = editor.selected_passage_id == Some(passage.id);
        let rounding = CornerRadius::same((7.0 * zoom).clamp(3.0, 10.0) as u8);

        // Card drop shadow
        painter.rect_filled(
            card_rect.translate(Vec2::new(3.0, 4.0) * zoom),
            rounding,
            Color32::from_black_alpha(110),
        );

        // Card body
        painter.rect_filled(card_rect, rounding, BG_SURFACE);

        // Header bar
        let header_h = HEADER_HEIGHT * zoom;
        let header_rect =
            Rect::from_min_size(card_rect.min, Vec2::new(card_rect.width(), header_h));
        let header_color = if is_entry {
            ACCENT_GREEN_SOLID_BG
        } else {
            ACCENT_BLUE
        };
        painter.rect_filled(
            header_rect,
            CornerRadius {
                nw: rounding.nw,
                ne: rounding.ne,
                sw: 0,
                se: 0,
            },
            header_color,
        );

        // Header title + ENTRY green pill + quick-play trigger
        let title_font = FontId::proportional((12.0 * zoom).clamp(8.0, 17.0));
        let display_title = if passage.title.trim().is_empty() {
            format!("Passage #{}", passage.id)
        } else {
            truncate_chars(&passage.title, 20)
        };
        painter.text(
            Pos2::new(header_rect.left() + 10.0 * zoom, header_rect.center().y),
            Align2::LEFT_CENTER,
            display_title,
            title_font,
            Color32::WHITE,
        );

        let mut right_cursor = header_rect.right() - 7.0 * zoom;

        // Small vector play button inside header (zero tofu glyph!)
        let play_r = 8.5 * zoom;
        let play_rect = Rect::from_center_size(
            Pos2::new(right_cursor - play_r, header_rect.center().y),
            Vec2::splat(play_r * 2.0),
        );
        let play_hovered = pointer_pos.is_some_and(|p| play_rect.contains(p));
        painter.circle_filled(
            play_rect.center(),
            play_r,
            if play_hovered {
                ACCENT_GREEN
            } else {
                Color32::from_rgba_unmultiplied(12, 16, 22, 140)
            },
        );
        paint_play(&painter, play_rect.shrink(play_r * 0.34), Color32::WHITE);
        if lmb_pressed && play_hovered {
            play_clicked_card = Some(passage.id);
        }
        right_cursor = play_rect.left() - 5.0 * zoom;

        // Green ENTRY pill
        if is_entry {
            let pill_font = FontId::monospace((8.8 * zoom).clamp(6.5, 12.0));
            let pill_galley = painter.layout_no_wrap(
                "ENTRY".to_string(),
                pill_font,
                Color32::from_rgb(10, 24, 14),
            );
            let pill_w = pill_galley.size().x + 10.0 * zoom;
            let pill_h = (15.0 * zoom).clamp(10.0, 20.0);
            let pill_rect = Rect::from_min_size(
                Pos2::new(right_cursor - pill_w, header_rect.center().y - pill_h * 0.5),
                Vec2::new(pill_w, pill_h),
            );
            painter.rect_filled(pill_rect, CornerRadius::same(8), ACCENT_GREEN);
            painter.galley(
                Pos2::new(
                    pill_rect.center().x - pill_galley.size().x * 0.5,
                    pill_rect.center().y - pill_galley.size().y * 0.5,
                ),
                pill_galley,
                Color32::from_rgb(10, 24, 14),
            );
        }

        // Speaker badge & action count pill row
        let meta_y = header_rect.bottom() + 12.0 * zoom;
        let speaker_label = if passage.speaker.trim().is_empty() {
            "Narrator"
        } else {
            passage.speaker.trim()
        };
        let spk_font = FontId::monospace((9.5 * zoom).clamp(7.0, 13.0));
        let spk_galley = painter.layout_no_wrap(
            truncate_chars(speaker_label, 16),
            spk_font.clone(),
            ACCENT_GREEN_BRIGHT,
        );
        let spk_rect = Rect::from_min_size(
            Pos2::new(card_rect.left() + 9.0 * zoom, meta_y - 7.5 * zoom),
            Vec2::new(spk_galley.size().x + 10.0 * zoom, 15.0 * zoom),
        );
        painter.rect_filled(spk_rect, CornerRadius::same(CHIP_RADIUS_U8), ACCENT_GREEN_FILL);
        painter.galley(
            Pos2::new(
                spk_rect.left() + 5.0 * zoom,
                spk_rect.center().y - spk_galley.size().y * 0.5,
            ),
            spk_galley,
            ACCENT_GREEN_BRIGHT,
        );

        if !passage.on_enter_actions.is_empty() {
            let badge = format!("{} act", passage.on_enter_actions.len());
            let act_galley = painter.layout_no_wrap(badge, spk_font, AMBER);
            let dot_space = 10.0 * zoom;
            let act_w = dot_space + act_galley.size().x + 9.0 * zoom;
            let act_rect = Rect::from_min_size(
                Pos2::new(card_rect.right() - act_w - 8.0 * zoom, meta_y - 7.5 * zoom),
                Vec2::new(act_w, 15.0 * zoom),
            );
            painter.rect_filled(act_rect, CornerRadius::same(CHIP_RADIUS_U8), AMBER_FILL);
            painter.circle_filled(
                Pos2::new(act_rect.left() + 6.5 * zoom, act_rect.center().y),
                (2.6 * zoom).clamp(1.8, 4.0),
                AMBER,
            );
            painter.galley(
                Pos2::new(
                    act_rect.left() + dot_space + 2.5 * zoom,
                    act_rect.center().y - act_galley.size().y * 0.5,
                ),
                act_galley,
                AMBER,
            );
        }

        // Wrapped text preview
        let text_top = header_rect.bottom() + 24.0 * zoom;
        let preview = truncate_chars(&passage.text, 92);
        let body_font = FontId::proportional((10.5 * zoom).clamp(7.0, 15.0));
        let body_galley = painter.layout(
            preview,
            body_font,
            TEXT_PRIMARY,
            (CARD_WIDTH - 20.0) * zoom,
        );
        let text_clip = Rect::from_min_size(
            Pos2::new(card_rect.left() + 9.0 * zoom, text_top),
            Vec2::new((CARD_WIDTH - 18.0) * zoom, 48.0 * zoom),
        )
        .intersect(canvas_rect);
        painter.with_clip_rect(text_clip).galley(
            Pos2::new(card_rect.left() + 9.0 * zoom, text_top),
            body_galley,
            TEXT_PRIMARY,
        );

        // Choice rows & right-side output port circles
        let choices_top = card_rect.top() + (HEADER_HEIGHT + 24.0 + 54.0) * zoom;
        if !passage.choices.is_empty() {
            painter.line_segment(
                [
                    Pos2::new(card_rect.left() + 8.0 * zoom, choices_top - 4.0 * zoom),
                    Pos2::new(card_rect.right() - 8.0 * zoom, choices_top - 4.0 * zoom),
                ],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
            );
            for (c_idx, choice) in passage.choices.iter().enumerate() {
                let row_y = choices_top + c_idx as f32 * CHOICE_ROW_HEIGHT * zoom;
                let row_rect = Rect::from_min_size(
                    Pos2::new(card_rect.left() + 8.0 * zoom, row_y + 2.0 * zoom),
                    Vec2::new((CARD_WIDTH - 16.0) * zoom, (CHOICE_ROW_HEIGHT - 4.0) * zoom),
                );
                painter.rect_filled(
                    row_rect,
                    CornerRadius::same(3),
                    Color32::from_rgba_unmultiplied(17, 19, 23, 185),
                );
                let col = CHOICE_WIRE_PALETTE[c_idx % CHOICE_WIRE_PALETTE.len()];
                let label_prefix = if choice.has_condition() { "?" } else { ">" };
                let choice_text = format!(
                    "{label_prefix} {}",
                    truncate_chars(
                        if choice.label.trim().is_empty() {
                            "(Untitled Choice)"
                        } else {
                            choice.label.trim()
                        },
                        25
                    )
                );
                painter.text(
                    Pos2::new(row_rect.left() + 6.0 * zoom, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    choice_text,
                    FontId::proportional((9.5 * zoom).clamp(6.8, 13.5)),
                    TEXT_PRIMARY,
                );

                // Output port dot on right edge
                if let Some(&port_pos) = choice_ports.get(&(passage.id, c_idx)) {
                    let r = (4.8 * zoom).clamp(3.0, 7.0);
                    if choice.target_passage_id.is_some() {
                        painter.circle_filled(port_pos, r, col);
                        painter.circle_stroke(port_pos, r, Stroke::new(1.2, Color32::BLACK));
                    } else {
                        painter.circle_filled(port_pos, r, BG_SURFACE);
                        painter.circle_stroke(port_pos, r, Stroke::new(1.5, col));
                    }
                }
            }
        } else if let Some(auto_id) = passage.auto_next_passage_id {
            let auto_label = tree
                .passage(auto_id)
                .map(|p| format!("AUTO -> {}", truncate_chars(&p.title, 20)))
                .unwrap_or_else(|| format!("AUTO -> #{auto_id}"));
            painter.text(
                Pos2::new(
                    card_rect.left() + 10.0 * zoom,
                    choices_top + 0.5 * CHOICE_ROW_HEIGHT * zoom,
                ),
                Align2::LEFT_CENTER,
                auto_label,
                FontId::monospace((9.2 * zoom).clamp(6.8, 13.0)),
                ACCENT_GREEN_BRIGHT,
            );
            if let Some(&port_pos) = auto_next_ports.get(&passage.id) {
                let r = (4.8 * zoom).clamp(3.0, 7.0);
                painter.circle_filled(port_pos, r, ACCENT_GREEN_BRIGHT);
                painter.circle_stroke(port_pos, r, Stroke::new(1.2, Color32::BLACK));
            }
        }

        // Left-edge entry port circle
        if let Some(&in_pos) = input_ports.get(&passage.id) {
            let r = (4.8 * zoom).clamp(3.0, 7.0);
            let port_col = if is_entry {
                ACCENT_GREEN
            } else {
                TEXT_PRIMARY
            };
            if has_incoming.contains(&passage.id) || is_entry {
                painter.circle_filled(in_pos, r, port_col);
                painter.circle_stroke(in_pos, r, Stroke::new(1.2, Color32::BLACK));
            } else {
                painter.circle_filled(in_pos, r, BG_SURFACE);
                painter.circle_stroke(in_pos, r, Stroke::new(1.4, port_col));
            }
        }

        // Outer border (amber when selected, green tint when entry)
        let border_stroke = if is_selected {
            Stroke::new(2.2, AMBER)
        } else if is_entry {
            Stroke::new(1.6, ACCENT_GREEN)
        } else {
            Stroke::new(1.0, BORDER_SUBTLE)
        };
        painter.rect_stroke(card_rect, rounding, border_stroke, StrokeKind::Inside);

        if let Some(p) = pointer_pos
            && pointer_in_canvas
            && card_rect.contains(p)
        {
            clicked_card = Some(passage.id);
        }
    }

    // 6. Drag / pan interaction state machine
    if let Some(pid) = play_clicked_card {
        editor.selected_passage_id = Some(pid);
        return Some(pid);
    }

    if lmb_double_clicked
        && let Some(pid) = clicked_card
    {
        editor.selected_passage_id = Some(pid);
        return Some(pid);
    }

    if (mmb_down || rmb_down) && pointer_in_canvas {
        editor.pan += pointer_delta;
    }

    if lmb_pressed && pointer_in_canvas {
        if space_down {
            editor.panning = true;
            editor.dragging_passage_id = None;
        } else if let Some(pid) = clicked_card {
            editor.selected_passage_id = Some(pid);
            editor.dragging_passage_id = Some(pid);
            editor.panning = false;
        } else {
            editor.panning = true;
            editor.dragging_passage_id = None;
        }
    }

    if lmb_down {
        if editor.panning {
            editor.pan += pointer_delta;
        } else if let Some(pid) = editor.dragging_passage_id {
            let delta_graph = pointer_delta / editor.zoom;
            if delta_graph.length_sq() > 1e-6
                && let Some(pass) = tree.passage_mut(pid)
            {
                pass.pos[0] += delta_graph.x;
                pass.pos[1] += delta_graph.y;
            }
        }
    } else {
        editor.panning = false;
        editor.dragging_passage_id = None;
    }

    // Subtle canvas hint watermark
    painter.text(
        Pos2::new(canvas_rect.left() + 10.0, canvas_rect.bottom() - 8.0),
        Align2::LEFT_BOTTOM,
        "Drag cards to arrange · Drag background / RMB to pan · Scroll to zoom · Double-click card to Test Play",
        FontId::proportional(10.5),
        Color32::from_rgba_unmultiplied(150, 160, 178, 155),
    );

    None
}

fn draw_canvas_grid(painter: &egui::Painter, rect: Rect, pan: Vec2, zoom: f32) {
    let step = (28.0 * zoom).clamp(12.0, 96.0);
    let major_step = step * 4.0;
    let minor_col = Color32::from_rgba_unmultiplied(255, 255, 255, 11);
    let major_col = Color32::from_rgba_unmultiplied(255, 255, 255, 24);

    let start_x = rect.left() + pan.x.rem_euclid(step);
    let mut x = start_x;
    while x <= rect.right() {
        let gx = (x - rect.left() - pan.x).abs();
        let is_major = (gx % major_step) < 1.5 || (major_step - (gx % major_step)) < 1.5;
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0, if is_major { major_col } else { minor_col }),
        );
        x += step;
    }

    let start_y = rect.top() + pan.y.rem_euclid(step);
    let mut y = start_y;
    while y <= rect.bottom() {
        let gy = (y - rect.top() - pan.y).abs();
        let is_major = (gy % major_step) < 1.5 || (major_step - (gy % major_step)) < 1.5;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, if is_major { major_col } else { minor_col }),
        );
        y += step;
    }
}

fn bezier_control_points(p0: Pos2, p3: Pos2, zoom: f32) -> (Pos2, Pos2) {
    let dx = (p3.x - p0.x).abs();
    let offset = (dx * 0.48).clamp(42.0 * zoom, 180.0 * zoom);
    (Pos2::new(p0.x + offset, p0.y), Pos2::new(p3.x - offset, p3.y))
}

fn eval_cubic_bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    Pos2::new(
        uuu * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + ttt * p3.x,
        uuu * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + ttt * p3.y,
    )
}

fn cubic_bezier_midpoint(p0: Pos2, p3: Pos2, zoom: f32) -> Pos2 {
    let (p1, p2) = bezier_control_points(p0, p3, zoom);
    eval_cubic_bezier(p0, p1, p2, p3, 0.5)
}

fn draw_bezier_connector(
    painter: &egui::Painter,
    p0: Pos2,
    p3: Pos2,
    zoom: f32,
    color: Color32,
    width: f32,
) {
    let (p1, p2) = bezier_control_points(p0, p3, zoom);
    let segments = 24usize;
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        pts.push(eval_cubic_bezier(p0, p1, p2, p3, t));
    }

    // Dark contrast casing underneath
    painter.add(Shape::line(
        pts.clone(),
        Stroke::new(width + 2.0, Color32::from_black_alpha(120)),
    ));
    painter.add(Shape::line(pts.clone(), Stroke::new(width, color)));

    // Directional arrowhead aligned with the final tangent entering `p3`
    let prev = pts[pts.len().saturating_sub(2)];
    let dir_v = p3 - prev;
    let len = dir_v.length().max(1e-4);
    let dir = dir_v / len;
    let perp = Vec2::new(-dir.y, dir.x);
    let arrow_len = (10.5 * zoom).clamp(6.5, 14.0);
    let arrow_half_w = (5.0 * zoom).clamp(3.2, 7.0);
    let tip = p3 - dir * (4.5 * zoom);
    let base = tip - dir * arrow_len;
    let tri = vec![tip, base + perp * arrow_half_w, base - perp * arrow_half_w];
    painter.add(Shape::convex_polygon(
        tri,
        color,
        Stroke::new(0.8, Color32::from_black_alpha(160)),
    ));
}

fn draw_passage_inspector(
    ui: &mut Ui,
    tree: &mut DialogueTree,
    editor: &mut DialogueTreeEditorState,
) -> Option<u64> {
    let mut test_play: Option<u64> = None;

    let passage_summaries: Vec<(u64, String)> = tree
        .passages
        .iter()
        .map(|p| {
            let t = if p.title.trim().is_empty() {
                format!("Passage #{}", p.id)
            } else {
                p.title.clone()
            };
            (p.id, format!("#{} {}", p.id, t))
        })
        .collect();

    let Some(sel_id) = editor.selected_passage_id else {
        empty_state_card(
            ui,
            "No Passage Selected",
            "Click a passage card on the canvas to edit its dialogue text, choices, and narrative actions.",
            None,
        );
        return None;
    };

    if tree.passage(sel_id).is_none() {
        empty_state_card(
            ui,
            "No Passage Selected",
            "Create a passage or click one on the canvas to inspect it.",
            None,
        );
        return None;
    }

    let mut delete_selected = false;
    let mut create_linked_for_choice: Option<usize> = None;

    egui::ScrollArea::vertical()
        .id_salt(("twine_inspector_scroll", sel_id))
        .show(ui, |ui| {
            // Top passage actions row (painted circle + vector play triangle — zero tofu glyphs!)
            let is_entry = tree.entry_passage_id == sel_id;
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Passage #{sel_id}"))
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                if is_entry {
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.0, ACCENT_GREEN);
                    status_pill(ui, "ENTRY", PillTone::Success);
                } else if styled_button(ui, "Set Entry", ButtonRole::Secondary).clicked() {
                    tree.entry_passage_id = sel_id;
                }

                if draw_play_button(ui, "Play", false).clicked() {
                    test_play = Some(sel_id);
                }
                if styled_button(ui, "Delete", ButtonRole::Danger).clicked() {
                    delete_selected = true;
                }
            });
            ui.separator();

            if let Some(passage) = tree.passage_mut(sel_id) {
                // Title / Speaker / Portrait Skin
                egui::Grid::new(("twine_pass_meta", sel_id))
                    .num_columns(2)
                    .spacing([6.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Title");
                        ui.add(
                            egui::TextEdit::singleline(&mut passage.title)
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();

                        ui.label("Speaker");
                        ui.add(
                            egui::TextEdit::singleline(&mut passage.speaker)
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();

                        ui.label("Portrait");
                        ui.add(
                            egui::TextEdit::singleline(&mut passage.portrait_skin)
                                .hint_text("steve / alex / chloe / kai")
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();

                        ui.label("Text Style");
                        let current_preset = passage
                            .text_preset_override
                            .as_deref()
                            .unwrap_or("Project Default");
                        egui::ComboBox::from_id_salt(("twine_preset_override", sel_id))
                            .selected_text(current_preset)
                            .width(175.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        passage.text_preset_override.is_none(),
                                        "Project Default",
                                    )
                                    .clicked()
                                {
                                    passage.text_preset_override = None;
                                }
                                for preset in [
                                    "CinematicTypewriter",
                                    "ClassicRpgBox",
                                    "MinimalSubtitle",
                                    "EpicTitleCard",
                                    "NeonArcade",
                                ] {
                                    let selected =
                                        passage.text_preset_override.as_deref() == Some(preset);
                                    if ui.selectable_label(selected, preset).clicked() {
                                        passage.text_preset_override = Some(preset.to_string());
                                    }
                                }
                            });
                        ui.end_row();

                        ui.label("Auto-Next");
                        let auto_label = passage
                            .auto_next_passage_id
                            .and_then(|tid| {
                                passage_summaries
                                    .iter()
                                    .find(|(id, _)| *id == tid)
                                    .map(|(_, s)| s.as_str())
                            })
                            .unwrap_or("None (Wait / End)");
                        egui::ComboBox::from_id_salt(("twine_auto_next", sel_id))
                            .selected_text(auto_label)
                            .width(175.0)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        passage.auto_next_passage_id.is_none(),
                                        "None (Wait / End)",
                                    )
                                    .clicked()
                                {
                                    passage.auto_next_passage_id = None;
                                }
                                for (pid, label) in &passage_summaries {
                                    if *pid == sel_id {
                                        continue;
                                    }
                                    if ui
                                        .selectable_label(
                                            passage.auto_next_passage_id == Some(*pid),
                                            label,
                                        )
                                        .clicked()
                                    {
                                        passage.auto_next_passage_id = Some(*pid);
                                    }
                                }
                            });
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.label(RichText::new("Dialogue Text").small().strong());
                ui.add(
                    egui::TextEdit::multiline(&mut passage.text)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY),
                );

                // ── On-Enter Actions ─────────────────────────────────────────
                ui.add_space(8.0);
                let enter_count = passage.on_enter_actions.len().to_string();
                let enter_badge = (!passage.on_enter_actions.is_empty())
                    .then_some((enter_count.as_str(), PillTone::Warn));
                collapsible_section(
                    ui,
                    ("twine_enter_actions", sel_id),
                    "On-Enter Actions",
                    enter_badge,
                    true,
                    |ui| {
                        draw_action_list_editor(
                            ui,
                            ("enter_act", sel_id),
                            &mut passage.on_enter_actions,
                        );
                    },
                );

                // ── Branching Choices ────────────────────────────────────────
                ui.add_space(8.0);
                let choices_count = passage.choices.len().to_string();
                let choices_badge = (!passage.choices.is_empty())
                    .then_some((choices_count.as_str(), PillTone::Info));
                collapsible_section(
                    ui,
                    ("twine_choices", sel_id),
                    "Branching Choices",
                    choices_badge,
                    true,
                    |ui| {
                        let mut remove_choice_idx: Option<usize> = None;
                        for (c_idx, choice) in passage.choices.iter_mut().enumerate() {
                            ui.push_id(("choice_card", sel_id, choice.id, c_idx), |ui| {
                                egui::Frame::group(ui.style())
                                    .fill(BG_SURFACE)
                                    .stroke(Stroke::new(
                                        1.0,
                                        CHOICE_WIRE_PALETTE[c_idx % CHOICE_WIRE_PALETTE.len()],
                                    ))
                                    .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                                    .inner_margin(6.0)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("[{}]", c_idx + 1))
                                                    .monospace()
                                                    .strong()
                                                    .color(TEXT_SECONDARY),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(&mut choice.label)
                                                    .hint_text("Choice label...")
                                                    .desired_width(ui.available_width() - 28.0),
                                            );
                                            if icon_button(
                                                ui,
                                                20.0,
                                                false,
                                                true,
                                                "Remove choice",
                                                paint_close_x,
                                            )
                                            .clicked()
                                            {
                                                remove_choice_idx = Some(c_idx);
                                            }
                                        });

                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Target")
                                                    .small()
                                                    .color(TEXT_SECONDARY),
                                            );
                                            let target_text = choice
                                                .target_passage_id
                                                .and_then(|tid| {
                                                    passage_summaries
                                                        .iter()
                                                        .find(|(id, _)| *id == tid)
                                                        .map(|(_, s)| s.as_str())
                                                })
                                                .unwrap_or("(End Dialogue)");
                                            egui::ComboBox::from_id_salt((
                                                "choice_target",
                                                sel_id,
                                                choice.id,
                                            ))
                                            .selected_text(target_text)
                                            .width(156.0)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        choice.target_passage_id.is_none(),
                                                        "(End Dialogue)",
                                                    )
                                                    .clicked()
                                                {
                                                    choice.target_passage_id = None;
                                                }
                                                for (pid, label) in &passage_summaries {
                                                    if ui
                                                        .selectable_label(
                                                            choice.target_passage_id == Some(*pid),
                                                            label,
                                                        )
                                                        .clicked()
                                                    {
                                                        choice.target_passage_id = Some(*pid);
                                                    }
                                                }
                                            });
                                            if ui
                                                .small_button("+ New")
                                                .on_hover_text("Create & link a new passage")
                                                .clicked()
                                            {
                                                create_linked_for_choice = Some(c_idx);
                                            }
                                        });

                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("If").small().color(TEXT_MUTED),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut choice.condition_var,
                                                )
                                                .hint_text("var_name")
                                                .desired_width(92.0),
                                            );
                                            ui.label(RichText::new("==").small().monospace());
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut choice.condition_equals,
                                                )
                                                .hint_text("value")
                                                .desired_width(f32::INFINITY),
                                            );
                                        });

                                        let c_act_count = choice.actions.len().to_string();
                                        let c_act_badge = (!choice.actions.is_empty())
                                            .then_some((c_act_count.as_str(), PillTone::Warn));
                                        collapsible_section(
                                            ui,
                                            ("choice_acts", sel_id, choice.id),
                                            "Choice Actions",
                                            c_act_badge,
                                            !choice.actions.is_empty(),
                                            |ui| {
                                                draw_action_list_editor(
                                                    ui,
                                                    ("c_act", sel_id, choice.id),
                                                    &mut choice.actions,
                                                );
                                            },
                                        );
                                    });
                                ui.add_space(3.0);
                            });
                        }
                        if let Some(rm) = remove_choice_idx {
                            passage.choices.remove(rm);
                        }
                    },
                );
            }

            // `+ Add Choice` button outside the `passage_mut` borrow so `tree.add_choice` can allocate an ID
            ui.add_space(4.0);
            if styled_button(ui, "+ Add Choice", ButtonRole::Secondary).clicked() {
                let idx = tree
                    .passage(sel_id)
                    .map(|p| p.choices.len() + 1)
                    .unwrap_or(1);
                tree.add_choice(sel_id, format!("Option {idx}"), None);
            }

            // ── Story Variables ──────────────────────────────────────────────
            ui.add_space(8.0);
            let vars_count = tree.variables.len().to_string();
            let vars_badge = (!tree.variables.is_empty())
                .then_some((vars_count.as_str(), PillTone::Neutral));
            collapsible_section(
                ui,
                "twine_story_variables",
                "Story Variables",
                vars_badge,
                false,
                |ui| {
                    let mut remove_key: Option<String> = None;
                    for (k, v) in &mut tree.variables {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(k.as_str())
                                    .monospace()
                                    .small()
                                    .color(TEXT_SECONDARY),
                            );
                            ui.label("=");
                            ui.add(
                                egui::TextEdit::singleline(v)
                                    .desired_width(ui.available_width() - 26.0),
                            );
                            if icon_button(
                                ui,
                                18.0,
                                false,
                                true,
                                "Remove variable",
                                paint_close_x,
                            )
                            .clicked()
                            {
                                remove_key = Some(k.clone());
                            }
                        });
                    }
                    if let Some(k) = remove_key {
                        tree.variables.remove(&k);
                    }
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.new_var_key)
                                .hint_text("key")
                                .desired_width(90.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.new_var_value)
                                .hint_text("value")
                                .desired_width(90.0),
                        );
                        if styled_button(ui, "+ Add", ButtonRole::Secondary).clicked() {
                            let k = editor.new_var_key.trim().to_string();
                            if !k.is_empty() {
                                tree.variables
                                    .insert(k, editor.new_var_value.trim().to_string());
                                editor.new_var_key.clear();
                                editor.new_var_value.clear();
                            }
                        }
                    });
                },
            );
        });

    if let Some(c_idx) = create_linked_for_choice {
        let base_pos = tree.passage(sel_id).map(|p| p.pos).unwrap_or([40.0, 40.0]);
        let choice_label = tree
            .passage(sel_id)
            .and_then(|p| p.choices.get(c_idx))
            .map(|c| c.label.clone())
            .unwrap_or_default();
        let new_title = if choice_label.trim().is_empty() {
            format!("Branch {}", tree.passages.len() + 1)
        } else {
            truncate_chars(&choice_label, 24)
        };
        let new_pid = tree.add_passage(
            new_title,
            "Chloe",
            "Continue the story here...",
            [
                base_pos[0] + CARD_WIDTH + 80.0,
                base_pos[1] + c_idx as f32 * 140.0,
            ],
        );
        if let Some(pass) = tree.passage_mut(sel_id)
            && let Some(c) = pass.choices.get_mut(c_idx)
        {
            c.target_passage_id = Some(new_pid);
        }
    }

    if delete_selected {
        tree.remove_passage(sel_id);
        editor.selected_passage_id = tree.passages.first().map(|p| p.id);
    }

    test_play
}

fn draw_action_list_editor(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + Copy + std::fmt::Debug,
    actions: &mut Vec<NarrativeAction>,
) {
    let mut remove_idx: Option<usize> = None;
    for (idx, action) in actions.iter_mut().enumerate() {
        ui.push_id((id_salt, idx), |ui| {
            egui::Frame::group(ui.style())
                .fill(BG_VOID)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                .inner_margin(5.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(action.label())
                                .small()
                                .strong()
                                .color(AMBER),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(ui, 18.0, false, true, "Remove action", paint_close_x)
                                .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                        });
                    });

                    match action {
                        NarrativeAction::RunMcCommand { command } => {
                            ui.add(
                                egui::TextEdit::singleline(command)
                                    .hint_text("/give @p minecraft:lantern 1")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        NarrativeAction::RunRhai { snippet } => {
                            ui.add(
                                egui::TextEdit::singleline(snippet)
                                    .hint_text("log(\"hello\");")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        NarrativeAction::SetVariable { key, value } => {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(key)
                                        .hint_text("key")
                                        .desired_width(96.0),
                                );
                                ui.label("=");
                                ui.add(
                                    egui::TextEdit::singleline(value)
                                        .hint_text("value")
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        }
                        NarrativeAction::PlayCutscene {
                            name,
                            lock_camera,
                            duration_s,
                        } => {
                            ui.add(
                                egui::TextEdit::singleline(name)
                                    .hint_text("Cutscene name")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.horizontal(|ui| {
                                ui.checkbox(lock_camera, "Lock Camera");
                                ui.label("Dur");
                                ui.add(
                                    egui::DragValue::new(duration_s)
                                        .speed(0.1)
                                        .range(0.2..=60.0)
                                        .suffix("s"),
                                );
                            });
                        }
                        NarrativeAction::TransitionPostFx { preset, duration_s } => {
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt(("fx_preset", id_salt, idx))
                                    .selected_text(if preset.is_empty() {
                                        "noir"
                                    } else {
                                        preset.as_str()
                                    })
                                    .width(105.0)
                                    .show_ui(ui, |ui| {
                                        for p in ["noir", "vhs", "glitch", "blur", "clean"] {
                                            if ui.selectable_label(preset == p, p).clicked() {
                                                *preset = p.to_string();
                                            }
                                        }
                                    });
                                ui.add(
                                    egui::DragValue::new(duration_s)
                                        .speed(0.1)
                                        .range(0.1..=30.0)
                                        .suffix("s"),
                                );
                            });
                        }
                        NarrativeAction::TransitionTimeOfDay {
                            target_ticks,
                            duration_s,
                        } => {
                            ui.horizontal(|ui| {
                                ui.label("Ticks");
                                ui.add(
                                    egui::DragValue::new(target_ticks)
                                        .speed(100)
                                        .range(0..=24000),
                                );
                                ui.label("Over");
                                ui.add(
                                    egui::DragValue::new(duration_s)
                                        .speed(0.1)
                                        .range(0.1..=30.0)
                                        .suffix("s"),
                                );
                            });
                        }
                        NarrativeAction::PlaySound { sound } => {
                            ui.add(
                                egui::TextEdit::singleline(sound)
                                    .hint_text("ambient.cave_wind")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        NarrativeAction::SetObjective { text } => {
                            ui.add(
                                egui::TextEdit::singleline(text)
                                    .hint_text("Objective description...")
                                    .desired_width(f32::INFINITY),
                            );
                        }
                        NarrativeAction::ShowOverlayText { text, duration_s } => {
                            ui.add(
                                egui::TextEdit::singleline(text)
                                    .hint_text("Overlay text...")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.horizontal(|ui| {
                                ui.label("Duration");
                                ui.add(
                                    egui::DragValue::new(duration_s)
                                        .speed(0.1)
                                        .range(0.2..=30.0)
                                        .suffix("s"),
                                );
                            });
                        }
                    }
                });
        });
    }
    if let Some(rm) = remove_idx {
        actions.remove(rm);
    }

    // `+ Add Action` dropdown
    ui.menu_button(RichText::new("+ Add Action").color(ACCENT_GREEN), |ui| {
        if ui.button("MC Command (/cmd)").clicked() {
            actions.push(NarrativeAction::RunMcCommand {
                command: "/time set night".to_string(),
            });
            ui.close();
        }
        if ui.button("Rhai Script").clicked() {
            actions.push(NarrativeAction::RunRhai {
                snippet: "log(\"Dialogue triggered\");".to_string(),
            });
            ui.close();
        }
        if ui.button("Set Variable").clicked() {
            actions.push(NarrativeAction::SetVariable {
                key: "flag".to_string(),
                value: "true".to_string(),
            });
            ui.close();
        }
        if ui.button("Cutscene (Locked Camera)").clicked() {
            actions.push(NarrativeAction::PlayCutscene {
                name: "Cutscene_Locked".to_string(),
                lock_camera: true,
                duration_s: 4.0,
            });
            ui.close();
        }
        if ui.button("Cutscene (Free Camera)").clicked() {
            actions.push(NarrativeAction::PlayCutscene {
                name: "Cutscene_FreeCam".to_string(),
                lock_camera: false,
                duration_s: 4.0,
            });
            ui.close();
        }
        if ui.button("PostFX Transition (Noir / VHS / Clean)").clicked() {
            actions.push(NarrativeAction::TransitionPostFx {
                preset: "noir".to_string(),
                duration_s: 1.8,
            });
            ui.close();
        }
        if ui.button("Fast Day/Night Transition (Sunset -> Night)").clicked() {
            actions.push(NarrativeAction::TransitionTimeOfDay {
                target_ticks: 18000,
                duration_s: 3.5,
            });
            ui.close();
        }
        if ui.button("Play Sound").clicked() {
            actions.push(NarrativeAction::PlaySound {
                sound: "ambient.cave_wind".to_string(),
            });
            ui.close();
        }
        if ui.button("Set Objective").clicked() {
            actions.push(NarrativeAction::SetObjective {
                text: "Explore the area".to_string(),
            });
            ui.close();
        }
        if ui.button("Show Overlay Text").clicked() {
            actions.push(NarrativeAction::ShowOverlayText {
                text: "Chapter I".to_string(),
                duration_s: 3.0,
            });
            ui.close();
        }
    });
}

fn brighten(c: Color32, delta: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        c.r().saturating_add(delta),
        c.g().saturating_add(delta),
        c.b().saturating_add(delta),
        c.a(),
    )
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_story_json_roundtrip_and_crud_operations() {
        let mut tree = DialogueTree::demo_twine_story();
        assert_eq!(tree.passages.len(), 6);
        assert!(tree.passage(tree.entry_passage_id).is_some());

        // Verify JSON extension roundtrip
        let val = tree.to_extension_value();
        let back = DialogueTree::from_extension_value(&val).expect("roundtrip DialogueTree");
        assert_eq!(back, tree);

        // Add passage + choice, then remove passage and confirm dangling references are cleaned
        let p_extra = tree.add_passage("Secret Room", "Narrator", "You found a vault!", [900.0, 0.0]);
        assert!(tree.passage(p_extra).is_some());
        let entry = tree.entry_passage_id;
        let c_id = tree
            .add_choice(entry, "Enter secret room", Some(p_extra))
            .expect("choice added");
        assert!(tree.choice_mut(entry, c_id).is_some());

        assert!(tree.remove_passage(p_extra));
        assert!(tree.passage(p_extra).is_none());
        let cleaned = tree
            .passage(entry)
            .unwrap()
            .choices
            .iter()
            .find(|c| c.id == c_id)
            .unwrap();
        assert_eq!(cleaned.target_passage_id, None);
    }

    #[test]
    fn runtime_branching_variable_conditions_auto_next_and_typewriter_stepping() {
        let tree = DialogueTree::demo_twine_story();
        let mut rt = DialogueTreeRuntime::new();

        rt.start(&tree);
        assert_eq!(rt.active_passage_id, Some(tree.entry_passage_id));
        assert!(!rt.line_complete);
        let enter_actions = rt.drain_actions();
        assert!(enter_actions
            .iter()
            .any(|a| matches!(a, NarrativeAction::SetObjective { .. })));
        assert!(rt.drain_actions().is_empty());

        // Typewriter char stepping returns true when revealing new chars and false once complete
        let mut blips = 0usize;
        for _ in 0..400 {
            if rt.tick(0.025, 34.0) {
                blips += 1;
            }
            if rt.line_complete {
                break;
            }
        }
        assert!(rt.line_complete);
        assert!(blips > 10);
        assert!(!rt.tick(0.05, 34.0));
        assert_eq!(rt.visible_text(&tree), rt.active_passage(&tree).unwrap().text);

        // Choose option 0 ("Take a lantern (/give)") -> sets has_lantern = true & moves to passage 2
        let choice0_actions = rt.choose(&tree, 0);
        assert!(choice0_actions.iter().any(|a| matches!(
            a,
            NarrativeAction::RunMcCommand { command } if command.contains("minecraft:lantern")
        )));
        assert_eq!(rt.variables.get("has_lantern").map(String::as_str), Some("true"));
        assert_eq!(rt.active_passage(&tree).unwrap().title, "Lantern Provision");

        // Advance finishes line reveal first, does not skip choices
        assert!(!rt.line_complete);
        rt.advance_or_finish(&tree);
        assert!(rt.line_complete);
        let pid_before = rt.active_passage_id;
        rt.advance_or_finish(&tree);
        assert_eq!(rt.active_passage_id, pid_before);

        // Choose option 0 ("Watch locked-camera cave reveal") -> passage 5 (auto_next -> passage 6)
        let locked_actions = rt.choose(&tree, 0);
        assert!(locked_actions.iter().any(|a| matches!(
            a,
            NarrativeAction::PlayCutscene {
                lock_camera: true,
                ..
            }
        )));
        assert_eq!(rt.active_passage(&tree).unwrap().title, "Locked Cavern Sweep");

        // Complete typing then advance -> auto_next jumps into passage 6 (Free-Cam Exploration)
        rt.advance_or_finish(&tree);
        assert!(rt.line_complete);
        rt.advance_or_finish(&tree);
        assert_eq!(rt.active_passage(&tree).unwrap().title, "Free-Cam Exploration");
        let free_cam_actions = rt.drain_actions();
        assert!(free_cam_actions.iter().any(|a| matches!(
            a,
            NarrativeAction::PlayCutscene {
                lock_camera: false,
                ..
            }
        )));

        // Because has_lantern == "true", the conditional lantern choice is available!
        let avail = rt.available_choices(&tree);
        assert_eq!(avail.len(), 2);
        assert!(avail[0].label.contains("lantern"));

        // Verify that if has_lantern == "false", the conditional choice is filtered out
        let mut rt2 = DialogueTreeRuntime::new();
        rt2.start_by_title(&tree, "Free-Cam Exploration");
        let avail2 = rt2.available_choices(&tree);
        assert_eq!(avail2.len(), 1);
        assert!(avail2[0].label.contains("End"));

        // Picking terminal choice ends the dialogue cleanly
        let _ = rt2.choose(&tree, 0);
        assert_eq!(rt2.active_passage_id, None);
    }

    #[test]
    fn runtime_sunset_to_night_and_noir_postfx_branches() {
        let tree = DialogueTree::demo_twine_story();
        let mut rt = DialogueTreeRuntime::new();
        rt.start(&tree);

        // Option 1: Fast-forward sunset to night (18000 over 3.5s)
        let night_actions = rt.choose(&tree, 1);
        assert!(night_actions.iter().any(|a| matches!(
            a,
            NarrativeAction::TransitionTimeOfDay {
                target_ticks: 18000,
                duration_s
            } if (*duration_s - 3.5).abs() < 1e-4
        )));
        assert_eq!(rt.active_passage(&tree).unwrap().title, "Accelerated Twilight");

        // Option 0 from Accelerated Twilight -> Noir B&W PostFX transition
        let noir_actions = rt.choose(&tree, 0);
        assert!(noir_actions.iter().any(|a| matches!(
            a,
            NarrativeAction::TransitionPostFx { preset, .. } if preset == "noir"
        )));
        assert_eq!(
            rt.active_passage(&tree).unwrap().title,
            "Noir Detective Descent"
        );
    }

    #[test]
    fn headless_egui_twine_editor_renders_cleanly_and_auto_layouts() {
        let ctx = egui::Context::default();
        let mut tree = DialogueTree::demo_twine_story();
        tree.auto_layout();
        let mut editor = DialogueTreeEditorState {
            selected_passage_id: Some(tree.entry_passage_id),
            ..Default::default()
        };

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(1280.0, 760.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let played = draw_dialogue_tree_editor(&mut tree, &mut editor, ui);
                assert_eq!(played, None);
            });
        });
        out.textures_delta.clear();
    }
}
