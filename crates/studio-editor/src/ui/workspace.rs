//! Blender-style Studio Workspaces (`Build`, `Animate`, `Logic`, `Playtest`).
//!
//! Each workspace owns its own `DockState<StudioTab>` preset that is remembered when switching.

use super::{PRIMARY_VIEWPORT_ID, StudioTab};
use egui_dock::{DockState, NodeIndex};

/// Top-level studio mode matching the master expansion UX architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Workspace {
    #[default]
    Build,
    Animate,
    Logic,
    Playtest,
}

impl Workspace {
    pub const ALL: [Self; 4] = [Self::Build, Self::Animate, Self::Logic, Self::Playtest];

    pub fn index(self) -> usize {
        match self {
            Self::Build => 0,
            Self::Animate => 1,
            Self::Logic => 2,
            Self::Playtest => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Build => "Build",
            Self::Animate => "Animate",
            Self::Logic => "Logic",
            Self::Playtest => "Playtest",
        }
    }

    pub fn shortcut_hint(self) -> &'static str {
        match self {
            Self::Build => "Ctrl+1",
            Self::Animate => "Ctrl+2",
            Self::Logic => "Ctrl+3",
            Self::Playtest => "Ctrl+4",
        }
    }

    /// Parses a CLI `--workspace` argument (`build|animate|logic|play|playtest`).
    pub fn from_cli(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "build" => Some(Self::Build),
            "animate" | "anim" => Some(Self::Animate),
            "logic" | "narrative" => Some(Self::Logic),
            "play" | "playtest" => Some(Self::Playtest),
            _ => None,
        }
    }
}

/// Builds the default `DockState<StudioTab>` preset for a given workspace.
pub fn default_dock_for(workspace: Workspace) -> DockState<StudioTab> {
    let primary_vp = StudioTab::Viewport(PRIMARY_VIEWPORT_ID);
    match workspace {
        Workspace::Build => {
            // Left: World Projects | Center: Viewport(0) | Right: Block Catalog · Entity Library · Lighting & FX
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [left_center, _catalog] = surface.split_right(
                NodeIndex::root(),
                0.77,
                vec![
                    StudioTab::BlockPalette,
                    StudioTab::EntityLibrary,
                    StudioTab::CinematicsFx,
                ],
            );
            let [_scenes, _viewport] =
                surface.split_left(left_center, 0.22, vec![StudioTab::SceneManager]);
            dock
        }
        Workspace::Animate => {
            // Left: Outliner | Center: Viewport(0) | Bottom: Dope Sheet · Graph Editor
            // Right (full height): top Inspector · Lighting & FX · Camera, bottom Pose Library · Entity Library
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [main_col, right_col] = surface.split_right(
                NodeIndex::root(),
                0.74,
                vec![
                    StudioTab::Inspector,
                    StudioTab::CinematicsFx,
                    StudioTab::CameraInspector,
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
            let [_outliner, _viewport] =
                surface.split_left(top_row, 0.21, vec![StudioTab::Outliner]);
            dock
        }
        Workspace::Logic => {
            // Left: Outliner | Center: Node Graph · Story (Ink) (top) + small Viewport(0) preview (bottom)
            // Right: Node Inspector · Entity Library · UI & Menu · Rhai Scripts · Behaviors
            // Note: egui_dock split_* always returns [old_node, new_node].
            let mut dock = DockState::new(vec![StudioTab::NodeGraph, StudioTab::StoryScript]);
            let surface = dock.main_surface_mut();
            let [left_center, _right] = surface.split_right(
                NodeIndex::root(),
                0.73,
                vec![
                    StudioTab::Inspector,
                    StudioTab::EntityLibrary,
                    StudioTab::UiMenuEditor,
                    StudioTab::Scripting,
                    StudioTab::Behaviors,
                ],
            );
            let [center_col, _outliner] =
                surface.split_left(left_center, 0.22, vec![StudioTab::Outliner]);
            let [_graph, _preview] = surface.split_below(center_col, 0.66, vec![primary_vp]);
            dock
        }
        Workspace::Playtest => {
            // Left: Game Rules & Overrides · UI & Menu | Center: Viewport(0) | Right: Live Variables / Telemetry
            let mut dock = DockState::new(vec![primary_vp]);
            let surface = dock.main_surface_mut();
            let [left_center, _vars] =
                surface.split_right(NodeIndex::root(), 0.78, vec![StudioTab::LiveVariables]);
            let [_rules, _viewport] = surface.split_left(
                left_center,
                0.26,
                vec![StudioTab::GameRules, StudioTab::UiMenuEditor],
            );
            dock
        }
    }
}

/// Builds all 4 workspace dock presets indexed by `Workspace::index()`.
pub fn default_workspace_docks() -> [DockState<StudioTab>; 4] {
    [
        default_dock_for(Workspace::Build),
        default_dock_for(Workspace::Animate),
        default_dock_for(Workspace::Logic),
        default_dock_for(Workspace::Playtest),
    ]
}
