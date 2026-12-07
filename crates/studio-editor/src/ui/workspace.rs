//! Blender-style Studio Workspaces (`Build`, `Animate`, `Logic`, `Game`, `Playtest`).
//!
//! Each workspace owns its own `DockState<StudioTab>` preset that is remembered when switching.

use super::{PRIMARY_VIEWPORT_ID, StudioTab};
use egui_dock::{DockState, NodeIndex};

/// Top-level studio mode matching the Unified UX Master Plan architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Workspace {
    #[default]
    Build,
    Animate,
    Logic,
    Game,
    Playtest,
}

impl Workspace {
    pub const ALL: [Self; 5] = [
        Self::Build,
        Self::Animate,
        Self::Logic,
        Self::Game,
        Self::Playtest,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Build => 0,
            Self::Animate => 1,
            Self::Logic => 2,
            Self::Game => 3,
            Self::Playtest => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Build => "Build",
            Self::Animate => "Animate",
            Self::Logic => "Logic",
            Self::Game => "Game",
            Self::Playtest => "Playtest",
        }
    }

    pub fn shortcut_hint(self) -> &'static str {
        match self {
            Self::Build => "Ctrl+1",
            Self::Animate => "Ctrl+2",
            Self::Logic => "Ctrl+3",
            Self::Game => "Ctrl+4",
            Self::Playtest => "Ctrl+5",
        }
    }

    /// Parses a CLI `--workspace` argument (`build|animate|logic|game|play|playtest`).
    pub fn from_cli(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "build" => Some(Self::Build),
            "animate" | "anim" => Some(Self::Animate),
            "logic" | "narrative" => Some(Self::Logic),
            "game" | "rpg" | "gamedata" => Some(Self::Game),
            "play" | "playtest" => Some(Self::Playtest),
            _ => None,
        }
    }
}

/// Ordered list of all dockable non-viewport Studio panels (used by `Window -> Panels`
/// and the `Ctrl+K` Command Palette).
pub const ALL_DOCKABLE_PANELS: [StudioTab; 21] = [
    StudioTab::Outliner,
    StudioTab::Inspector,
    StudioTab::BlockPalette,
    StudioTab::EntityLibrary,
    StudioTab::Schematics,
    StudioTab::SceneManager,
    StudioTab::Timeline,
    StudioTab::GraphEditor,
    StudioTab::PoseLibrary,
    StudioTab::CameraInspector,
    StudioTab::CinematicsFx,
    StudioTab::NodeGraph,
    StudioTab::DialogueTree,
    StudioTab::StoryScript,
    StudioTab::Scripting,
    StudioTab::GameData,
    StudioTab::Regions,
    StudioTab::GameRules,
    StudioTab::Behaviors,
    StudioTab::UiMenuEditor,
    StudioTab::LiveVariables,
];

/// Returns all dockable non-viewport `StudioTab` panels for menus and command search.
pub fn all_dockable_panels() -> &'static [StudioTab] {
    &ALL_DOCKABLE_PANELS
}

/// Builds the streamlined default `DockState<StudioTab>` preset for a given workspace.
///
/// Note: `egui_dock::Tree::split_*` always returns `[old_node, new_node]`.
pub fn default_dock_for(workspace: Workspace) -> DockState<StudioTab> {
    let primary_vp = StudioTab::Viewport(PRIMARY_VIEWPORT_ID);
    match workspace {
        Workspace::Build => {
            // Left (20%): Outliner · World Projects | Center (58%): Viewport(0)
            // Right (22%): Block Catalog · Entity Library · Schematics
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [left_center, _catalog] = surface.split_right(
                NodeIndex::root(),
                0.78,
                vec![
                    StudioTab::BlockPalette,
                    StudioTab::EntityLibrary,
                    StudioTab::Schematics,
                ],
            );
            let [_viewport, _left] = surface.split_left(
                left_center,
                0.256,
                vec![StudioTab::Outliner, StudioTab::SceneManager],
            );
            dock
        }
        Workspace::Animate => {
            // Left (19%): Outliner | Center: Viewport(0) (top 65%) + Dope Sheet · Graph Editor (bottom 35%)
            // Right (26%): Inspector · Camera · Lighting & FX (top 62%) + Pose Library (bottom 38%)
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [main_col, right_col] = surface.split_right(
                NodeIndex::root(),
                0.74,
                vec![
                    StudioTab::Inspector,
                    StudioTab::CameraInspector,
                    StudioTab::CinematicsFx,
                ],
            );
            let [_inspector_top, _pose_lib] = surface.split_below(
                right_col,
                0.62,
                vec![StudioTab::PoseLibrary, StudioTab::EntityLibrary],
            );
            let [top_row, _bottom] = surface.split_below(
                main_col,
                0.65,
                vec![StudioTab::Timeline, StudioTab::GraphEditor],
            );
            let [_viewport, _outliner] =
                surface.split_left(top_row, 0.256, vec![StudioTab::Outliner]);
            dock
        }
        Workspace::Logic => {
            // Full Left (70%): Node Graph · Dialogue Tree · Story (Ink)
            // Right (30%): Node Inspector · Rhai Scripts · Entity Library (top 64%) + Viewport(0) preview (bottom 36%)
            let mut dock = DockState::new(vec![
                StudioTab::NodeGraph,
                StudioTab::DialogueTree,
                StudioTab::StoryScript,
            ]);
            let surface = dock.main_surface_mut();
            let [_canvas_left, right_col] = surface.split_right(
                NodeIndex::root(),
                0.70,
                vec![
                    StudioTab::Inspector,
                    StudioTab::Scripting,
                    StudioTab::EntityLibrary,
                ],
            );
            let [_right_top, _preview] =
                surface.split_below(right_col, 0.64, vec![primary_vp]);
            dock
        }
        Workspace::Game => {
            // Left (18%): Outliner | Center: Viewport(0) (top 64%) + Regions · Node Graph (bottom 36%)
            // Right (34%): Game Data · Inspector
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [main_col, _right] = surface.split_right(
                NodeIndex::root(),
                0.66,
                vec![StudioTab::GameData, StudioTab::Inspector],
            );
            let [top_row, _bottom] = surface.split_below(
                main_col,
                0.64,
                vec![StudioTab::Regions, StudioTab::NodeGraph],
            );
            let [_viewport, _outliner] =
                surface.split_left(top_row, 0.272, vec![StudioTab::Outliner]);
            dock
        }
        Workspace::Playtest => {
            // Left (25%): Rules & Overrides · UI & Menu | Center (53%): Viewport(0) | Right (22%): Live Telemetry
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [left_center, _vars] =
                surface.split_right(NodeIndex::root(), 0.78, vec![StudioTab::LiveVariables]);
            let [_viewport, _rules] = surface.split_left(
                left_center,
                0.32,
                vec![StudioTab::GameRules, StudioTab::UiMenuEditor],
            );
            dock
        }
    }
}

/// Builds all 5 workspace dock presets indexed by `Workspace::index()`.
pub fn default_workspace_docks() -> [DockState<StudioTab>; 5] {
    [
        default_dock_for(Workspace::Build),
        default_dock_for(Workspace::Animate),
        default_dock_for(Workspace::Logic),
        default_dock_for(Workspace::Game),
        default_dock_for(Workspace::Playtest),
    ]
}
