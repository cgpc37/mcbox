//! Reusable `egui` panels for the Build workspace: Block Catalog and Horizon World Projects.

pub mod catalog_panel;
pub mod scenes_panel;

pub use catalog_panel::{
    ACCENT_GREEN, CatalogPanelState, CatalogResponse, catalog_panel, paint_block_icon,
};
pub use scenes_panel::{NewWorldProjectDraft, WorldProjectAction, world_projects_panel};
