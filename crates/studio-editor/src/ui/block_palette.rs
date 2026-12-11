//! Real Minecraft 26.3 Block Catalog panel backed by `studio_world::catalog_panel`.
//!
//! Renders the full searchable block grid with baked Horizon textures (or shaded isometric
//! cube fallbacks), live BlockState property inspector, drag-and-drop `BlockStateSpec`
//! payloads onto the viewport hotbar, and 3x2 category tabs.

use super::theme;
use super::{StudioCommand, StudioState};
use crate::voxel_edit::VoxelEditTool;
use egui::RichText;
use studio_world::catalog::BlockCategory;
use studio_world::catalog_panel;

pub fn draw_block_palette(state: &mut StudioState, ui: &mut egui::Ui) {
    // Compact Java Mod (.jar) Tier-1 importer & status strip
    ui.horizontal(|ui| {
        if ui
            .small_button("+ Import .jar")
            .on_hover_text(
                "Import a local Fabric / NeoForge mod .jar (Tier-1 blocks, models, textures, shapes & sounds via Horizon [[jar]])",
            )
            .clicked()
        {
            state.pending_commands.push(StudioCommand::BrowseJavaModJar);
        }
        if !state.imported_mods.is_empty()
            && ui
                .small_button("Subsystems")
                .on_hover_text(
                    "Open Fase 3 Mod Subsystems & Horizon API 0.2 WASM Porting Assistant",
                )
                .clicked()
        {
            state.mod_subsystems_open = true;
            state
                .pending_commands
                .push(StudioCommand::RefreshModSubsystems { mod_id: None });
        }

        let live_modded_blocks = state
            .block_catalog
            .entries
            .iter()
            .filter(|e| e.category == BlockCategory::Modded)
            .count();
        if !state.imported_mods.is_empty() || live_modded_blocks > 0 {
            let enabled_count = state.imported_mods.iter().filter(|m| m.enabled).count();
            let summary = if live_modded_blocks > 0 {
                format!("{enabled_count} mod(s) · {live_modded_blocks} blocks live")
            } else {
                format!("{enabled_count} mod(s) staged (restart to mount)")
            };
            let label_resp = ui.small(
                RichText::new(summary).color(if live_modded_blocks > 0 {
                    theme::ACCENT_GREEN
                } else {
                    theme::AMBER
                }),
            );
            if !state.imported_mods.is_empty() {
                label_resp.on_hover_ui(|ui| {
                    ui.strong("Imported Local Java Mods ([[jar]] layer)");
                    for m in &state.imported_mods {
                        ui.small(format!(
                            "• {} ({} v{}, {}) — {} blocks, {} items, {} sounds | Tier-2: {} classes",
                            m.name,
                            m.mod_id,
                            m.version,
                            m.loader,
                            m.blocks_registered,
                            m.standalone_items,
                            m.sounds,
                            m.java_classes,
                        ));
                    }
                });
            }
        }
    });
    if let Some(note) = &state.java_mod_import_status {
        ui.small(RichText::new(note).color(theme::TEXT_MUTED));
    }
    ui.add_space(3.0);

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
