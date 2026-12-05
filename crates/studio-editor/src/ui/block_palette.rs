//! Real Minecraft 26.3 Block Catalog panel backed by `studio_world::catalog_panel`.
//!
//! Renders the full searchable block grid with baked Horizon textures (or shaded isometric
//! cube fallbacks), live BlockState property inspector, drag-and-drop `BlockStateSpec`
//! payloads onto the viewport hotbar, and 3x2 category tabs.

use super::theme;
use super::StudioState;
use crate::voxel_edit::VoxelEditTool;
use egui::RichText;
use studio_world::catalog_panel;

pub fn draw_block_palette(state: &mut StudioState, ui: &mut egui::Ui) {
    // Show compact context controls for Brush / BoxFill right above the catalog when active
    if state.voxel.tool == VoxelEditTool::BrushSphere {
        ui.horizontal(|ui| {
            ui.add(
                egui::Slider::new(&mut state.voxel.brush_radius, 1..=5).text("Brush Radius"),
            );
        });
        ui.add_space(4.0);
    } else if state.voxel.tool == VoxelEditTool::BoxFill {
        ui.horizontal(|ui| {
            ui.checkbox(&mut state.voxel.box_hollow, "Hollow Box");
            if let Some(a) = state.voxel.box_anchor {
                ui.small(
                    RichText::new(format!("A:({},{},{})", a.x, a.y, a.z)).color(theme::CYAN),
                );
                if ui.small_button("Cancel").clicked() {
                    state.voxel.box_anchor = None;
                }
            }
        });
        ui.add_space(4.0);
    }

    let icons_map = &state.block_icons;
    let icon_lookup = |id: &str| -> Option<(egui::TextureId, egui::Rect)> {
        let bare = id.split('[').next().unwrap_or(id);
        icons_map
            .get(id)
            .or_else(|| icons_map.get(bare))
            .copied()
    };

    let resp = catalog_panel(
        ui,
        &state.block_catalog,
        &mut state.catalog_state,
        &icon_lookup,
    );

    if let Some(spec) = resp.picked {
        state.set_active_block_spec(spec);
        state.voxel.enabled = true;
    }
    if let Some((slot, spec)) = resp.assign_to_hotbar {
        state.assign_hotbar_slot(slot, spec);
        state.select_hotbar_slot(slot);
        state.voxel.enabled = true;
    }
}
