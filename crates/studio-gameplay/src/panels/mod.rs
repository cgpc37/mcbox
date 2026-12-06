//! Reusable, renderer-agnostic `egui 0.38` UI panels for `studio-gameplay`.

pub mod behaviors_panel;
pub mod rules_panel;
pub mod ui_menu_editor;

pub use crate::overrides::engine_overrides_panel;
pub use behaviors_panel::{BehaviorsPanelState, behaviors_panel};
pub use rules_panel::rules_panel;
pub use ui_menu_editor::ui_menu_editor_panel;

use egui::Color32;

pub(crate) const ACCENT_GREEN: Color32 = Color32::from_rgb(91, 194, 54);
