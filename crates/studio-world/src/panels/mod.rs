//! Reusable `egui` panels for the Build & Game workspaces: Block Catalog, Horizon World Projects,
//! and In-Project Scenes/Regions.

pub mod catalog_panel;
pub mod regions_panel;
pub mod scenes_panel;

pub use catalog_panel::{
    ACCENT_GREEN, CatalogPanelState, CatalogResponse, catalog_panel, paint_block_icon,
};
pub use regions_panel::{RegionsPanelAction, regions_panel};
pub use scenes_panel::{NewWorldProjectDraft, WorldProjectAction, world_projects_panel};
