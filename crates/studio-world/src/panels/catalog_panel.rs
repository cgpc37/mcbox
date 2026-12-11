//! Reference-inspired Minecraft Block Catalog panel (`egui 0.38`) with:
//! - Header (`"Block: <Display Name>"` + live ranked search + grid/list toggle)
//! - Virtualized responsive 4-column isometric icon grid (`ScrollArea::show_rows`)
//! - Drag-and-drop payload (`BlockStateSpec`) for hotbar assignment + right-click slot assignment
//! - Live BlockState property inspector (checkbox / combo / slider)
//! - Pinned 3×2 category button bar (`Building | Colored | Natural / Functional | Redstone | All`)
//! - Reusable [`paint_block_icon`] helper with deterministic shaded isometric cube & plant glyph fallbacks

use crate::catalog::{
    BlockCatalog, BlockCategory, BlockEntry, BlockStateSpec, PropertyKind, canonical_block_id,
    display_name, is_plant_or_flat_sprite, strip_namespace,
};
use egui::{
    Align, Color32, CornerRadius, Key, Layout, Order, Painter, Pos2, Rect, RichText, ScrollArea,
    Sense, Shape, Stroke, StrokeKind, TextureId, Ui, Vec2,
};
use studio_ui_kit::icons::{paint_grid, paint_list};
use studio_ui_kit::tokens::{
    ACCENT_GREEN as KIT_ACCENT_GREEN, ACCENT_GREEN_FILL, ACCENT_GREEN_SOLID_BG, BG_HOVER,
    BG_OVERLAY_PILL, BG_SURFACE, BG_VOID, BORDER_SUBTLE, CHIP_RADIUS_U8, CORNER_RADIUS_U8,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use studio_ui_kit::widgets::{
    PillTone, card_frame, icon_button, property_row, property_slider_i32, search_filter_bar,
    status_pill,
};

/// Minecraft-inspired Studio brand accent green (unified with `studio_ui_kit::tokens::ACCENT_GREEN`).
pub const ACCENT_GREEN: Color32 = KIT_ACCENT_GREEN;

/// Persistent UI state for [`catalog_panel`].
#[derive(Clone, Debug)]
pub struct CatalogPanelState {
    pub search: String,
    /// `None` represents the `"All"` category tab.
    pub category: Option<BlockCategory>,
    pub selected_id: String,
    pub current_state: BlockStateSpec,
    /// Persisted vertical scroll hint (in pixels).
    pub scroll_offset: f32,
    /// Toggle between 4-column icon grid (`false`, default) and compact list rows (`true`).
    pub compact_list_view: bool,
}

impl Default for CatalogPanelState {
    fn default() -> Self {
        let default_spec = BlockStateSpec::new("minecraft:stone");
        Self {
            search: String::new(),
            category: None,
            selected_id: default_spec.id.clone(),
            current_state: default_spec,
            scroll_offset: 0.0,
            compact_list_view: false,
        }
    }
}

impl CatalogPanelState {
    /// Selects a catalog entry and resets [`Self::current_state`] to its default BlockState.
    pub fn select_entry(&mut self, entry: &BlockEntry) {
        self.selected_id = entry.id.clone();
        self.current_state = entry.default_state.clone();
    }

    /// Synchronizes panel selection and property values from an external [`BlockStateSpec`]
    /// (for example, after an eyedropper pick or hotbar click).
    pub fn sync_from_state(&mut self, catalog: &BlockCatalog, state: BlockStateSpec) {
        self.selected_id = state.id.clone();
        if let Some(entry) = catalog.get(&state.id) {
            let mut merged = entry.default_state.clone();
            for (k, v) in state.props {
                if merged.props.contains_key(&k) {
                    merged.props.insert(k, v);
                }
            }
            self.current_state = merged;
        } else {
            self.current_state = state;
        }
    }
}

/// Actions emitted by [`catalog_panel`] during a frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CatalogResponse {
    /// Emitted when the user picks a block or modifies any property on the selected block.
    pub picked: Option<BlockStateSpec>,
    /// Emitted when the user assigns a block directly to a 0-based hotbar slot (`0..9`).
    pub assign_to_hotbar: Option<(usize, BlockStateSpec)>,
}

/// Renders the Block Catalog panel inside `ui`.
///
/// Icons are queried via `icons(block_id)`. When `icons` returns `None`, a deterministic
/// shaded isometric cube (or flat plant glyph for cross/plant blocks) is painted instead.
pub fn catalog_panel(
    ui: &mut Ui,
    catalog: &BlockCatalog,
    state: &mut CatalogPanelState,
    icons: &dyn Fn(&str) -> Option<(TextureId, Rect)>,
) -> CatalogResponse {
    let mut response = CatalogResponse::default();

    // Ensure selected_id points to a valid entry when the catalog is non-empty
    let selected_entry = catalog
        .get(&state.selected_id)
        .or_else(|| catalog.entries.first());
    if let Some(entry) = selected_entry
        && state.selected_id != entry.id
    {
        state.select_entry(entry);
    }

    let selected_display = selected_entry
        .map(|e| e.display_name.clone())
        .unwrap_or_else(|| display_name(&state.selected_id));

    // --- 1. Top Header: "Block: <name>" + Status Pill + Search Bar + Vector Grid/List Toggle ---
    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
    let matching = catalog.search_indices(&state.search, state.category);

    ui.horizontal(|ui| {
        let pill_reserve = 76.0;
        let label_w = (ui.available_width() - pill_reserve).max(60.0);
        ui.allocate_ui_with_layout(
            Vec2::new(label_w, 20.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Block: {selected_display}"))
                            .strong()
                            .size(12.5)
                            .color(TEXT_PRIMARY),
                    )
                    .truncate(),
                );
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !state.search.is_empty() {
                status_pill(ui, &format!("{} found", matching.len()), PillTone::Info);
            } else if let Some(entry) = selected_entry {
                status_pill(ui, entry.category.label(), PillTone::Neutral);
            }
        });
    });

    ui.horizontal(|ui| {
        let toggle_size = 24.0;
        let search_w = (ui.available_width() - toggle_size - 6.0).max(90.0);
        ui.allocate_ui_with_layout(
            Vec2::new(search_w, toggle_size),
            Layout::left_to_right(Align::Center),
            |ui| {
                let _ = search_filter_bar(ui, &mut state.search, "Search blocks...");
            },
        );

        let view_tip = if state.compact_list_view {
            "Switch to 4-column icon grid"
        } else {
            "Switch to compact list view"
        };
        let toggle_resp = if state.compact_list_view {
            icon_button(ui, toggle_size, true, true, view_tip, paint_grid)
        } else {
            icon_button(ui, toggle_size, false, true, view_tip, paint_list)
        };
        if toggle_resp.clicked() {
            state.compact_list_view = !state.compact_list_view;
        }
    });

    let search_has_focus = ui.ctx().egui_wants_keyboard_input();
    if search_has_focus && !state.search.is_empty() && ui.input(|i| i.key_pressed(Key::Escape)) {
        state.search.clear();
    }

    // Reserve exact space at the bottom so the BlockState inspector and 3x2 category bar
    // stay pinned and never scroll out of view.
    let prop_count = selected_entry.map_or(0, |e| e.properties.len());
    let inspector_height = if prop_count == 0 {
        0.0
    } else {
        let rows_h = (prop_count.min(4) as f32) * 25.0 + 18.0;
        rows_h.min(126.0)
    };
    let has_modded_blocks = catalog
        .entries
        .iter()
        .any(|e| e.category == BlockCategory::Modded);
    let category_bar_height = if has_modded_blocks { 88.0 } else { 60.0 };
    let footer_reserved = inspector_height + category_bar_height + 16.0;
    let grid_height = (ui.available_height() - footer_reserved).max(96.0);

    // --- 2. Virtualized Scrollable Grid / List ---
    let mut dragged_icon_id: Option<String> = None;

    egui::Frame::new()
        .fill(BG_VOID)
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_height(grid_height);
            ui.set_max_height(grid_height);

            if matching.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new("No blocks match filter").color(TEXT_MUTED));
                });
                return;
            }

            let avail_w = (ui.available_width() - 12.0).max(80.0);
            let spacing = 6.0;

            if state.compact_list_view {
                let row_h = 32.0;
                let scroll_out = ScrollArea::vertical()
                    .id_salt("studio_world_catalog_list")
                    .auto_shrink([false, false])
                    .max_height((grid_height - 12.0).max(64.0))
                    .show_rows(ui, row_h, matching.len(), |ui, row_range| {
                        for row_idx in row_range {
                            let entry_idx = matching[row_idx];
                            let entry = &catalog.entries[entry_idx];
                            let is_selected = entry.id == state.selected_id;
                            let (rect, tile_resp) = ui.allocate_exact_size(
                                Vec2::new(avail_w, row_h - 2.0),
                                Sense::click_and_drag(),
                            );
                            paint_list_row(
                                ui.painter(),
                                rect,
                                entry,
                                is_selected,
                                tile_resp.hovered(),
                                icons,
                            );
                            handle_tile_interaction(
                                ui,
                                entry,
                                &tile_resp,
                                state,
                                &mut response,
                                search_has_focus,
                                &mut dragged_icon_id,
                            );
                        }
                    });
                state.scroll_offset = scroll_out.state.clamped_offset().y;
            } else {
                // Responsive column count: targets 4 columns at standard ~260-340 px pane widths
                let cols = ((avail_w + spacing) / 68.0).round().clamp(2.0, 8.0) as usize;
                let cell_size =
                    ((avail_w - spacing * (cols.saturating_sub(1) as f32)) / cols as f32)
                        .clamp(40.0, 76.0);
                let row_count = matching.len().div_ceil(cols);

                let scroll_out = ScrollArea::vertical()
                    .id_salt("studio_world_catalog_grid")
                    .auto_shrink([false, false])
                    .max_height((grid_height - 12.0).max(64.0))
                    .show_rows(ui, cell_size + spacing, row_count, |ui, row_range| {
                        for row_idx in row_range {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = spacing;
                                let start = row_idx * cols;
                                let end = (start + cols).min(matching.len());
                                for &entry_idx in &matching[start..end] {
                                    let entry = &catalog.entries[entry_idx];
                                    let is_selected = entry.id == state.selected_id;
                                    let (rect, tile_resp) = ui.allocate_exact_size(
                                        Vec2::splat(cell_size),
                                        Sense::click_and_drag(),
                                    );
                                    paint_grid_tile(
                                        ui.painter(),
                                        rect,
                                        entry,
                                        is_selected,
                                        tile_resp.hovered(),
                                        icons,
                                    );
                                    handle_tile_interaction(
                                        ui,
                                        entry,
                                        &tile_resp,
                                        state,
                                        &mut response,
                                        search_has_focus,
                                        &mut dragged_icon_id,
                                    );
                                }
                            });
                        }
                    });
                state.scroll_offset = scroll_out.state.clamped_offset().y;
            }
        });

    // Paint floating drag preview icon under cursor while dragging a block to the hotbar
    if let Some(drag_id) = dragged_icon_id
        && let Some(pointer) = ui.ctx().pointer_interact_pos()
    {
        let layer = egui::LayerId::new(
            Order::Tooltip,
            ui.make_persistent_id("studio_world_block_drag_ghost"),
        );
        let painter = ui.ctx().layer_painter(layer);
        let ghost = Rect::from_center_size(pointer + Vec2::new(16.0, 16.0), Vec2::splat(44.0));
        painter.rect(
            ghost,
            CornerRadius::same(CORNER_RADIUS_U8),
            BG_OVERLAY_PILL,
            Stroke::new(1.5, ACCENT_GREEN),
            StrokeKind::Inside,
        );
        paint_block_icon(&painter, ghost.shrink(5.0), &drag_id, icons);
    }

    // --- 3. BlockState Property Inspector (compact & non-overflowing via property_row/slider) ---
    if let Some(entry) = selected_entry
        && !entry.properties.is_empty()
    {
        card_frame()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let mut changed = false;
                let max_prop_h = (inspector_height - 12.0).max(28.0);
                ScrollArea::vertical()
                    .id_salt("studio_world_prop_inspector")
                    .max_height(max_prop_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for schema in &entry.properties {
                            let label = display_name(&schema.name);
                            let current_val = state
                                .current_state
                                .props
                                .get(&schema.name)
                                .cloned()
                                .or_else(|| entry.default_state.props.get(&schema.name).cloned())
                                .unwrap_or_else(|| schema.kind.default_value());

                            match &schema.kind {
                                PropertyKind::Bool => {
                                    property_row(ui, &label, None, |ui, _| {
                                        let mut b = current_val == "true";
                                        if ui.checkbox(&mut b, "").changed() {
                                            state.current_state.props.insert(
                                                schema.name.clone(),
                                                if b { "true" } else { "false" }.to_owned(),
                                            );
                                            changed = true;
                                        }
                                    });
                                }
                                PropertyKind::Enum(values) => {
                                    property_row(ui, &label, None, |ui, control_w| {
                                        let mut chosen = current_val.clone();
                                        let mut enum_changed = false;
                                        egui::ComboBox::from_id_salt((
                                            "studio_world_prop",
                                            &entry.id,
                                            &schema.name,
                                        ))
                                        .selected_text(display_name(&chosen))
                                        .width((control_w - 4.0).max(60.0))
                                        .show_ui(ui, |ui| {
                                            for opt in values {
                                                if ui
                                                    .selectable_value(
                                                        &mut chosen,
                                                        opt.clone(),
                                                        display_name(opt),
                                                    )
                                                    .changed()
                                                {
                                                    enum_changed = true;
                                                }
                                            }
                                        });
                                        if enum_changed && chosen != current_val {
                                            state
                                                .current_state
                                                .props
                                                .insert(schema.name.clone(), chosen);
                                            changed = true;
                                        }
                                    });
                                }
                                PropertyKind::Int { min, max } => {
                                    let mut num = current_val
                                        .parse::<i32>()
                                        .unwrap_or(*min)
                                        .clamp(*min, *max);
                                    if property_slider_i32(
                                        ui,
                                        &label,
                                        &mut num,
                                        *min..=*max,
                                        "",
                                        None,
                                    )
                                    .changed()
                                    {
                                        state
                                            .current_state
                                            .props
                                            .insert(schema.name.clone(), num.to_string());
                                        changed = true;
                                    }
                                }
                            }
                        }
                    });

                if changed {
                    state.current_state.id = entry.id.clone();
                    response.picked = Some(state.current_state.clone());
                }
            });
    }

    // --- 4. Pinned Category Buttons at Bottom (+ dedicated Modded pill when mod blocks exist) ---
    let modded_count = catalog
        .entries
        .iter()
        .filter(|e| e.category == BlockCategory::Modded)
        .count();
    if modded_count > 0 {
        let active = state.category == Some(BlockCategory::Modded);
        let fill = if active {
            ACCENT_GREEN_SOLID_BG
        } else {
            BG_SURFACE
        };
        let stroke = if active {
            Stroke::new(1.2, ACCENT_GREEN)
        } else {
            Stroke::new(1.0, BORDER_SUBTLE)
        };
        let label = format!("Modded ({modded_count})");
        let text = if active {
            RichText::new(label)
                .strong()
                .color(Color32::WHITE)
                .size(11.5)
        } else {
            RichText::new(label).color(ACCENT_GREEN).size(11.5)
        };
        let btn = egui::Button::new(text)
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(CORNER_RADIUS_U8));
        if ui
            .add_sized(Vec2::new(ui.available_width().max(64.0), 24.0), btn)
            .clicked()
        {
            state.category = if active {
                None
            } else {
                Some(BlockCategory::Modded)
            };
        }
        ui.add_space(3.0);
    }

    let rows: [[(&str, Option<BlockCategory>); 3]; 2] = [
        [
            ("Building", Some(BlockCategory::Building)),
            ("Colored", Some(BlockCategory::Colored)),
            ("Natural", Some(BlockCategory::Natural)),
        ],
        [
            ("Functional", Some(BlockCategory::Functional)),
            ("Redstone", Some(BlockCategory::Redstone)),
            ("All", None),
        ],
    ];

    let gap = 4.0;
    let btn_w = ((ui.available_width() - gap * 2.0) / 3.0).max(48.0);
    let btn_h = 25.0;

    ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
    for row in rows {
        ui.horizontal(|ui| {
            for (label, cat) in row {
                let active = state.category == cat;
                let fill = if active {
                    ACCENT_GREEN_SOLID_BG
                } else {
                    BG_SURFACE
                };
                let stroke = if active {
                    Stroke::new(1.2, ACCENT_GREEN)
                } else {
                    Stroke::new(1.0, BORDER_SUBTLE)
                };
                let text = if active {
                    RichText::new(label)
                        .strong()
                        .color(Color32::WHITE)
                        .size(11.5)
                } else {
                    RichText::new(label).color(TEXT_SECONDARY).size(11.5)
                };
                let btn = egui::Button::new(text)
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_U8));
                if ui.add_sized(Vec2::new(btn_w, btn_h), btn).clicked() {
                    state.category = cat;
                }
            }
        });
    }

    response
}

fn paint_grid_tile(
    painter: &Painter,
    rect: Rect,
    entry: &BlockEntry,
    is_selected: bool,
    hovered: bool,
    icons: &dyn Fn(&str) -> Option<(TextureId, Rect)>,
) {
    let fill = if is_selected {
        ACCENT_GREEN_FILL
    } else if hovered {
        BG_HOVER
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if is_selected {
        Stroke::new(1.5, ACCENT_GREEN)
    } else if hovered {
        Stroke::new(1.0, BORDER_SUBTLE)
    } else {
        Stroke::NONE
    };
    if fill != Color32::TRANSPARENT || stroke != Stroke::NONE {
        painter.rect(
            rect,
            CornerRadius::same(CORNER_RADIUS_U8),
            fill,
            stroke,
            StrokeKind::Inside,
        );
    }
    paint_block_icon(painter, rect.shrink(5.0), &entry.id, icons);
}

fn paint_list_row(
    painter: &Painter,
    rect: Rect,
    entry: &BlockEntry,
    is_selected: bool,
    hovered: bool,
    icons: &dyn Fn(&str) -> Option<(TextureId, Rect)>,
) {
    let fill = if is_selected {
        ACCENT_GREEN_FILL
    } else if hovered {
        BG_HOVER
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if is_selected {
        Stroke::new(1.2, ACCENT_GREEN)
    } else {
        Stroke::NONE
    };
    painter.rect(
        rect,
        CornerRadius::same(CHIP_RADIUS_U8),
        fill,
        stroke,
        StrokeKind::Inside,
    );

    let icon_size = (rect.height() - 6.0).max(16.0);
    let icon_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - icon_size * 0.5),
        Vec2::splat(icon_size),
    );
    paint_block_icon(painter, icon_rect, &entry.id, icons);

    painter.text(
        Pos2::new(icon_rect.right() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &entry.display_name,
        egui::FontId::proportional(12.0),
        TEXT_PRIMARY,
    );
}

fn handle_tile_interaction(
    ui: &Ui,
    entry: &BlockEntry,
    tile_resp: &egui::Response,
    state: &mut CatalogPanelState,
    response: &mut CatalogResponse,
    search_has_focus: bool,
    dragged_icon_id: &mut Option<String>,
) {
    // Active state for this tile: if currently selected, carry edited properties; otherwise default
    let tile_spec = if entry.id == state.selected_id {
        state.current_state.clone()
    } else {
        entry.default_state.clone()
    };

    if tile_resp.clicked() {
        state.select_entry(entry);
        response.picked = Some(state.current_state.clone());
    }

    if tile_resp.drag_started() {
        tile_resp.dnd_set_drag_payload(tile_spec.clone());
    }
    if tile_resp.dragged() {
        *dragged_icon_id = Some(entry.id.clone());
    }

    // Hover shortcut: pressing 1..9 assigns hovered block directly to that hotbar slot
    if tile_resp.hovered() && !search_has_focus {
        const DIGIT_KEYS: [Key; 9] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (slot, key) in DIGIT_KEYS.iter().enumerate() {
            if ui.input(|i| i.key_pressed(*key)) {
                response.assign_to_hotbar = Some((slot, tile_spec.clone()));
            }
        }
    }

    // Right-click menu to assign to any hotbar slot 1..9
    tile_resp.context_menu(|ui| {
        ui.label(RichText::new(&entry.display_name).strong());
        ui.separator();
        ui.menu_button("Assign to Hotbar", |ui| {
            for slot in 0..9usize {
                if ui.button(format!("Slot {}", slot + 1)).clicked() {
                    response.assign_to_hotbar = Some((slot, tile_spec.clone()));
                    ui.close();
                }
            }
        });
    });

    tile_resp.clone().on_hover_ui(|ui| {
        ui.label(RichText::new(&entry.display_name).strong());
        ui.label(RichText::new(&entry.id).small().color(TEXT_MUTED));
        ui.label(
            RichText::new(format!(
                "{} · Drag to hotbar or press 1-9",
                entry.category.label()
            ))
            .small()
            .color(TEXT_MUTED),
        );
    });
}

/// Paints a block icon inside `rect`, reusing a baked Horizon texture when available
/// or falling back to a shaded isometric cube / flat plant sprite glyph.
///
/// Exported so viewport hotbars and inspectors can render identical block thumbnails.
pub fn paint_block_icon(
    painter: &Painter,
    rect: Rect,
    id: &str,
    icons: &dyn Fn(&str) -> Option<(TextureId, Rect)>,
) {
    let lookup = icons(id)
        .or_else(|| icons(&canonical_block_id(id)))
        .or_else(|| icons(strip_namespace(id)));

    if let Some((tex_id, uv)) = lookup {
        // Keep aspect ratio square centered inside rect
        let side = rect.width().min(rect.height());
        let target = Rect::from_center_size(rect.center(), Vec2::splat(side));
        painter.image(tex_id, target, uv, Color32::WHITE);
        return;
    }

    let (top, side_color) = representative_block_colors(id);
    if is_plant_or_flat_sprite(id) {
        paint_fallback_plant_glyph(painter, rect, id, top, side_color);
    } else {
        paint_fallback_isometric_cube(painter, rect, top, side_color);
    }
}

/// Paints a crisp shaded isometric cube using `top` for the top diamond and shaded
/// `side` for the left (0.80×) and right (0.60×) faces.
fn paint_fallback_isometric_cube(painter: &Painter, rect: Rect, top: Color32, side: Color32) {
    let s = rect.width().min(rect.height()) * 0.46;
    let c = rect.center();
    let dx = s * 0.866;
    let dy = s * 0.48;

    let p_top = Pos2::new(c.x, c.y - s);
    let p_left = Pos2::new(c.x - dx, c.y - s + dy);
    let p_right = Pos2::new(c.x + dx, c.y - s + dy);
    let p_mid = Pos2::new(c.x, c.y - s + dy * 2.0);
    let p_bot_left = Pos2::new(c.x - dx, c.y + s - dy);
    let p_bot_right = Pos2::new(c.x + dx, c.y + s - dy);
    let p_bot = Pos2::new(c.x, c.y + s);

    let left_col = scale_color(side, 0.82);
    let right_col = scale_color(side, 0.62);
    let outline = Stroke::new(0.8, Color32::from_rgba_unmultiplied(0, 0, 0, 95));

    painter.add(Shape::convex_polygon(
        vec![p_top, p_right, p_mid, p_left],
        top,
        outline,
    ));
    painter.add(Shape::convex_polygon(
        vec![p_left, p_mid, p_bot, p_bot_left],
        left_col,
        outline,
    ));
    painter.add(Shape::convex_polygon(
        vec![p_mid, p_right, p_bot_right, p_bot],
        right_col,
        outline,
    ));
}

/// Paints a stylized flat sprite glyph for plants, flowers, torches, rails, etc.
fn paint_fallback_plant_glyph(
    painter: &Painter,
    rect: Rect,
    id: &str,
    accent: Color32,
    stem: Color32,
) {
    let s = strip_namespace(id).to_ascii_lowercase();
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.42;

    if s.contains("torch") || s == "lever" {
        let shaft = Rect::from_center_size(
            Pos2::new(c.x, c.y + r * 0.25),
            Vec2::new(r * 0.28, r * 1.15),
        );
        painter.rect_filled(shaft, CornerRadius::same(1), Color32::from_rgb(0x8D, 0x67, 0x3A));
        let tip = Rect::from_center_size(
            Pos2::new(c.x, c.y - r * 0.45),
            Vec2::new(r * 0.42, r * 0.42),
        );
        painter.rect_filled(tip, CornerRadius::same(2), accent);
        return;
    }

    if s.contains("rail") || s == "ladder" {
        let rail_col = accent;
        let left_x = c.x - r * 0.42;
        let right_x = c.x + r * 0.42;
        painter.line_segment(
            [Pos2::new(left_x, c.y - r * 0.8), Pos2::new(left_x, c.y + r * 0.8)],
            Stroke::new(2.5, rail_col),
        );
        painter.line_segment(
            [Pos2::new(right_x, c.y - r * 0.8), Pos2::new(right_x, c.y + r * 0.8)],
            Stroke::new(2.5, rail_col),
        );
        for i in -1..=1 {
            let y = c.y + (i as f32) * r * 0.45;
            painter.line_segment(
                [Pos2::new(left_x, y), Pos2::new(right_x, y)],
                Stroke::new(2.0, stem),
            );
        }
        return;
    }

    // Plant / flower / grass tuft glyph
    let stem_w = (r * 0.22).max(2.0);
    painter.line_segment(
        [Pos2::new(c.x, c.y + r * 0.8), Pos2::new(c.x, c.y - r * 0.15)],
        Stroke::new(stem_w, stem),
    );
    painter.line_segment(
        [
            Pos2::new(c.x, c.y + r * 0.35),
            Pos2::new(c.x - r * 0.45, c.y + r * 0.05),
        ],
        Stroke::new(stem_w * 0.85, stem),
    );
    painter.line_segment(
        [
            Pos2::new(c.x, c.y + r * 0.2),
            Pos2::new(c.x + r * 0.45, c.y - r * 0.05),
        ],
        Stroke::new(stem_w * 0.85, stem),
    );
    // Blossom / foliage crown
    let head = Rect::from_center_size(Pos2::new(c.x, c.y - r * 0.35), Vec2::splat(r * 0.68));
    painter.rect_filled(head, CornerRadius::same(3), accent);
}

#[inline]
fn scale_color(c: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        ((f32::from(c.r()) * factor).clamp(0.0, 255.0)) as u8,
        ((f32::from(c.g()) * factor).clamp(0.0, 255.0)) as u8,
        ((f32::from(c.b()) * factor).clamp(0.0, 255.0)) as u8,
        c.a(),
    )
}

/// Deterministic representative `(top_color, side_color)` table for fallback icon rendering.
fn representative_block_colors(id: &str) -> (Color32, Color32) {
    let s = strip_namespace(id).to_ascii_lowercase();
    let s = s.as_str();

    // Distinct top/side blocks
    if s == "grass_block" {
        return (
            Color32::from_rgb(0x6D, 0xB0, 0x45),
            Color32::from_rgb(0x8B, 0x61, 0x3D),
        );
    }
    if s == "podzol" {
        return (
            Color32::from_rgb(0x6B, 0x49, 0x26),
            Color32::from_rgb(0x86, 0x5C, 0x3A),
        );
    }
    if s == "mycelium" {
        return (
            Color32::from_rgb(0x7B, 0x6B, 0x78),
            Color32::from_rgb(0x86, 0x5C, 0x3A),
        );
    }
    if s == "crafting_table" {
        return (
            Color32::from_rgb(0xB4, 0x86, 0x52),
            Color32::from_rgb(0x91, 0x5E, 0x35),
        );
    }
    if s == "tnt" {
        return (
            Color32::from_rgb(0xD8, 0xD2, 0xC8),
            Color32::from_rgb(0xD2, 0x3B, 0x2B),
        );
    }

    // Standard 16 Minecraft dye colors
    const DYES: [(&str, Color32); 16] = [
        ("light_gray", Color32::from_rgb(0x9D, 0x9D, 0x97)),
        ("light_blue", Color32::from_rgb(0x3A, 0xB3, 0xDA)),
        ("white", Color32::from_rgb(0xEB, 0xEC, 0xEE)),
        ("orange", Color32::from_rgb(0xF0, 0x76, 0x13)),
        ("magenta", Color32::from_rgb(0xBD, 0x44, 0xB3)),
        ("yellow", Color32::from_rgb(0xF8, 0xC6, 0x27)),
        ("lime", Color32::from_rgb(0x70, 0xB9, 0x19)),
        ("pink", Color32::from_rgb(0xED, 0x8D, 0xAC)),
        ("gray", Color32::from_rgb(0x47, 0x4F, 0x52)),
        ("cyan", Color32::from_rgb(0x15, 0x89, 0x91)),
        ("purple", Color32::from_rgb(0x79, 0x2A, 0xAC)),
        ("blue", Color32::from_rgb(0x35, 0x39, 0x9D)),
        ("brown", Color32::from_rgb(0x72, 0x47, 0x28)),
        ("green", Color32::from_rgb(0x54, 0x6D, 0x1B)),
        ("red", Color32::from_rgb(0xA1, 0x27, 0x22)),
        ("black", Color32::from_rgb(0x1E, 0x1F, 0x24)),
    ];
    for (prefix, col) in DYES {
        if s.starts_with(prefix) && s.as_bytes().get(prefix.len()) == Some(&b'_') {
            let c = if s.contains("glass") {
                Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 170)
            } else {
                col
            };
            return (c, c);
        }
    }

    // Woods
    if s.contains("spruce") {
        let c = Color32::from_rgb(0x73, 0x55, 0x31);
        return (c, c);
    }
    if s.contains("birch") {
        if s.contains("log") {
            return (
                Color32::from_rgb(0xC9, 0xB8, 0x87),
                Color32::from_rgb(0xE2, 0xE1, 0xDC),
            );
        }
        let c = Color32::from_rgb(0xC8, 0xB7, 0x7A);
        return (c, c);
    }
    if s.contains("dark_oak") {
        let c = Color32::from_rgb(0x49, 0x2F, 0x17);
        return (c, c);
    }
    if s.contains("jungle") {
        let c = Color32::from_rgb(0xA8, 0x78, 0x55);
        return (c, c);
    }
    if s.contains("acacia") {
        let c = Color32::from_rgb(0xBA, 0x63, 0x37);
        return (c, c);
    }
    if s.contains("cherry") {
        let c = if s.contains("leaves") {
            Color32::from_rgb(0xF2, 0xA8, 0xC4)
        } else {
            Color32::from_rgb(0xE5, 0xB5, 0xAE)
        };
        return (c, c);
    }
    if s.contains("mangrove") {
        let c = Color32::from_rgb(0x7A, 0x36, 0x32);
        return (c, c);
    }
    if s.contains("crimson") {
        let c = Color32::from_rgb(0x7E, 0x3A, 0x56);
        return (c, c);
    }
    if s.contains("warped") {
        let c = Color32::from_rgb(0x2B, 0x69, 0x63);
        return (c, c);
    }
    if s.contains("bamboo") {
        let c = Color32::from_rgb(0xC2, 0xB1, 0x4F);
        return (c, c);
    }
    if s.contains("oak") {
        if s.contains("leaves") {
            let c = Color32::from_rgb(0x4F, 0x94, 0x2D);
            return (c, c);
        }
        if s.contains("log") && !s.contains("stripped") {
            return (
                Color32::from_rgb(0xA2, 0x82, 0x4E),
                Color32::from_rgb(0x6C, 0x55, 0x34),
            );
        }
        let c = Color32::from_rgb(0xAF, 0x8D, 0x55);
        return (c, c);
    }

    // Specific materials
    let single = match s {
        "water" | "bubble_column" => Color32::from_rgba_unmultiplied(0x3F, 0x76, 0xE4, 210),
        "lava" | "magma_block" => Color32::from_rgb(0xF5, 0x6A, 0x16),
        "sand" | "sandstone" | "smooth_sandstone" | "cut_sandstone" | "chiseled_sandstone"
        | "end_stone" | "end_stone_bricks" => Color32::from_rgb(0xDF, 0xD3, 0x9D),
        "red_sand" | "red_sandstone" => Color32::from_rgb(0xBC, 0x65, 0x24),
        "dirt" | "coarse_dirt" | "rooted_dirt" | "farmland" | "dirt_path" => {
            Color32::from_rgb(0x8B, 0x61, 0x3D)
        }
        "gravel" | "clay" => Color32::from_rgb(0x98, 0x9B, 0xA2),
        "bedrock" => Color32::from_rgb(0x4A, 0x4A, 0x4A),
        "obsidian" | "crying_obsidian" | "blackstone" | "polished_blackstone_bricks" => {
            Color32::from_rgb(0x28, 0x20, 0x35)
        }
        "netherrack" | "nether_bricks" | "bricks" | "brick_stairs" | "brick_slab" => {
            Color32::from_rgb(0x9A, 0x4C, 0x42)
        }
        "quartz_block" | "smooth_quartz" | "quartz_pillar" | "quartz_stairs" | "quartz_slab"
        | "snow_block" | "snow" | "calcite" => Color32::from_rgb(0xEC, 0xE9, 0xE2),
        "ice" | "packed_ice" | "blue_ice" => Color32::from_rgb(0x86, 0xB8, 0xF5),
        "glass" | "glass_pane" => Color32::from_rgba_unmultiplied(0xC8, 0xE4, 0xEC, 165),
        "tinted_glass" => Color32::from_rgba_unmultiplied(0x4A, 0x46, 0x58, 190),
        "glowstone" | "torch" | "lantern" | "gold_block" | "gold_ore" | "dandelion"
        | "sunflower" | "hay_block" => Color32::from_rgb(0xF2, 0xC8, 0x4B),
        "soul_torch" | "soul_lantern" | "diamond_block" | "diamond_ore" | "deepslate_diamond_ore"
        | "sea_lantern" | "prismarine" | "dark_prismarine" | "beacon" => {
            Color32::from_rgb(0x52, 0xD2, 0xCA)
        }
        "emerald_block" | "emerald_ore" | "slime_block" | "moss_block" | "cactus"
        | "short_grass" | "tall_grass" | "fern" | "lily_pad" | "vine" | "sugar_cane" => {
            Color32::from_rgb(0x56, 0xB0, 0x48)
        }
        "poppy" | "red_tulip" | "rose_bush" | "redstone_block" | "redstone_wire"
        | "redstone_torch" | "redstone_ore" | "deepslate_redstone_ore" => {
            Color32::from_rgb(0xDC, 0x33, 0x2B)
        }
        "cornflower" | "blue_orchid" | "lapis_ore" => Color32::from_rgb(0x4A, 0x7A, 0xE6),
        "amethyst_block" | "purpur_block" | "allium" => Color32::from_rgb(0xA6, 0x6A, 0xC8),
        "iron_block" | "iron_door" | "iron_trapdoor" | "iron_bars" => {
            Color32::from_rgb(0xD4, 0xD7, 0xDC)
        }
        "copper_block" | "cut_copper" | "copper_ore" | "terracotta" | "pumpkin" => {
            Color32::from_rgb(0xC9, 0x73, 0x4B)
        }
        "oxidized_copper" => Color32::from_rgb(0x55, 0xA4, 0x8A),
        "netherite_block" | "anvil" => Color32::from_rgb(0x44, 0x41, 0x46),
        _ if s.contains("deepslate") => Color32::from_rgb(0x56, 0x59, 0x61),
        _ if s.contains("leaves") => Color32::from_rgb(0x4E, 0x91, 0x2C),
        _ if s.contains("stone") || s.contains("cobble") || s.contains("andesite")
            || s.contains("diorite") || s.contains("granite") || s.contains("tuff") =>
        {
            Color32::from_rgb(0x88, 0x8C, 0x94)
        }
        _ if s.contains("sandstone") => Color32::from_rgb(0xDC, 0xCF, 0x99),
        _ if s.contains("redstone") || s.contains("repeater") || s.contains("comparator") => {
            Color32::from_rgb(0xC8, 0x48, 0x40)
        }
        _ => {
            // Deterministic pleasant fallback color derived from block name hash
            let mut h: u32 = 2166136261;
            for b in s.as_bytes() {
                h ^= u32::from(*b);
                h = h.wrapping_mul(16777619);
            }
            let r = 85 + ((h & 0x7F) as u8);
            let g = 85 + (((h >> 8) & 0x7F) as u8);
            let b = 85 + (((h >> 16) & 0x7F) as u8);
            Color32::from_rgb(r, g, b)
        }
    };

    if is_plant_or_flat_sprite(id) {
        (single, Color32::from_rgb(0x4E, 0x8E, 0x35))
    } else {
        (single, single)
    }
}
