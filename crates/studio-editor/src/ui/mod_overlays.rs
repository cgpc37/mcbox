//! Fase 3 — 1:1 Native Mod GUI Renderer & Mod Subsystems WASM Porting Modal.
//!
//! Renders authentic Minecraft / mod container screens using the **exact original `.png` GUI
//! texture sheets & pixel-art item sprites** extracted strictly at runtime from the user's
//! locally cached mod `.jar` (`assets/<ns>/textures/gui/container/*.png`, `widgets.png`,
//! `program_icons.png`, `textures/item/*.png`) and the user's legal local Minecraft 26.3
//! resources (`assets/minecraft/textures/gui/container/generic_54.png`, `textures/item/*.png`).
//!
//! Zero copyrighted assets are ever bundled in this repository; zero invented UI cards are
//! drawn when the native `.png` sheets are present.

use super::theme;
use super::{StudioCommand, StudioState};
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, TextureId, Vec2, pos2, vec2,
};

/// Lightweight item stack rendered inside a native mod container or appliance slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOverlayItemView {
    pub item_id: String,
    pub display_name: String,
    pub count: u8,
}

/// Real custom recipe parsed from the imported mod `.jar` for native appliance cooking.
#[derive(Clone, Debug, PartialEq)]
pub struct ModApplianceRecipeView {
    pub id: String,
    pub appliance_kind: String,
    pub ingredient_id: String,
    pub ingredients_label: String,
    pub result_id: String,
    pub result_name: String,
    pub duration_s: f32,
}

/// Nearby interactive modded device discovered in the world for Generator / Computer panels.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSmartDeviceView {
    pub cell: [i32; 3],
    pub block_id: String,
    pub label: String,
    pub is_on: bool,
    pub distance_m: f32,
}

/// Active Play Mode native GUI screen opened by right-clicking a modded functional block.
#[derive(Clone, Debug, PartialEq)]
pub enum ActiveModOverlay {
    Container {
        cell: [i32; 3],
        block_id: String,
        title: String,
        slot_count: usize,
        slots: Vec<Option<ModOverlayItemView>>,
    },
    Appliance {
        cell: [i32; 3],
        block_id: String,
        title: String,
        appliance_kind: String,
        powered: bool,
        active_ingredient_id: Option<String>,
        active_recipe_label: Option<String>,
        progress_01: f32,
        remaining_s: f32,
        ready_output: Option<ModOverlayItemView>,
        recipes: Vec<ModApplianceRecipeView>,
    },
    Generator {
        cell: [i32; 3],
        block_id: String,
        title: String,
        active: bool,
        fuel_percent: f32,
        radius_blocks: i32,
        powered_devices: Vec<ModSmartDeviceView>,
    },
    Computer {
        cell: [i32; 3],
        block_id: String,
        title: String,
        devices: Vec<ModSmartDeviceView>,
        mail_count: usize,
    },
}

impl ActiveModOverlay {
    pub fn cell(&self) -> [i32; 3] {
        match self {
            Self::Container { cell, .. }
            | Self::Appliance { cell, .. }
            | Self::Generator { cell, .. }
            | Self::Computer { cell, .. } => *cell,
        }
    }
}

/// Subsystem row rendered in the Editor-only Mod Subsystems & WASM Porting modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSubsystemRowView {
    pub kind_id: String,
    pub title: String,
    pub status_label: String,
    pub blocks: usize,
    pub block_entities: usize,
    pub screens: usize,
    pub recipes: usize,
    pub capabilities: Vec<String>,
}

/// Imported mod subsystem porting overview rendered in the Mod Subsystems modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSubsystemPlanView {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    pub total_blocks: usize,
    pub total_java_classes: usize,
    pub total_custom_recipes: usize,
    pub cooking_recipes_count: usize,
    pub wasm_project_dir: Option<String>,
    pub subsystems: Vec<ModSubsystemRowView>,
}

/// Pixel-art Minecraft GUI drawing context anchored at `origin` with crisp integer pixel `scale`.
struct NativeGuiCanvas<'a> {
    origin: Pos2,
    scale: f32,
    painter: egui::Painter,
    textures: &'a std::collections::BTreeMap<String, (TextureId, [u32; 2])>,
}

impl<'a> NativeGuiCanvas<'a> {
    fn rect_px(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(
            pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale),
            vec2(w * self.scale, h * self.scale),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn blit(&self, tex_key: &str, src_x: f32, src_y: f32, w: f32, h: f32, dst_x: f32, dst_y: f32) -> bool {
        let Some(&(tex_id, [tw, th])) = self.textures.get(tex_key) else {
            return false;
        };
        let fw = (tw.max(1)) as f32;
        let fh = (th.max(1)) as f32;
        let uv = Rect::from_min_max(
            pos2(src_x / fw, src_y / fh),
            pos2((src_x + w) / fw, (src_y + h) / fh),
        );
        let dst = self.rect_px(dst_x, dst_y, w, h);
        self.painter.image(tex_id, dst, uv, Color32::WHITE);
        true
    }

    fn draw_mc_title(&self, x: f32, y: f32, text: &str, color: Color32) {
        self.painter.text(
            pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale),
            Align2::LEFT_TOP,
            text,
            FontId::proportional((7.5 * self.scale).clamp(11.0, 22.0)),
            color,
        );
    }

    fn draw_shadow_text(&self, x: f32, y: f32, text: &str, px_size: f32, color: Color32) {
        let font = FontId::proportional((px_size * self.scale).clamp(10.0, 20.0));
        let p = pos2(self.origin.x + x * self.scale, self.origin.y + y * self.scale);
        self.painter.text(
            p + vec2(self.scale * 0.7, self.scale * 0.7),
            Align2::LEFT_TOP,
            text,
            font.clone(),
            Color32::from_rgba_unmultiplied(12, 12, 16, 210),
        );
        self.painter.text(p, Align2::LEFT_TOP, text, font, color);
    }

    /// Draws a pixel-art `16×16` item icon inside a slot (top-left of the `18×18` slot is `slot_x, slot_y`).
    #[allow(clippy::too_many_arguments)]
    fn draw_item_in_slot(
        &self,
        ui: &mut egui::Ui,
        id_salt: &str,
        slot_x: f32,
        slot_y: f32,
        slot_w: f32,
        slot_h: f32,
        item: Option<&ModOverlayItemView>,
        tooltip_hint: Option<&str>,
    ) -> egui::Response {
        let slot_rect = self.rect_px(slot_x, slot_y, slot_w, slot_h);
        let resp = ui.interact(slot_rect, ui.scope_id().with(id_salt), Sense::click());

        if let Some(stack) = item {
            let icon_w = 16.0;
            let icon_x = slot_x + (slot_w - icon_w) * 0.5;
            let icon_y = slot_y + (slot_h - icon_w) * 0.5;
            let icon_rect = self.rect_px(icon_x, icon_y, icon_w, icon_w);

            let key = format!("item:{}", stack.item_id);
            if let Some(&(tex_id, _)) = self.textures.get(&key) {
                self.painter.image(
                    tex_id,
                    icon_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                // Fallback neutral block chip if a custom item has no 2D sprite PNG
                self.painter.rect_filled(
                    icon_rect.shrink(self.scale),
                    CornerRadius::same(2),
                    Color32::from_rgb(108, 124, 148),
                );
                let abbr: String = stack
                    .display_name
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect();
                self.painter.text(
                    icon_rect.center(),
                    Align2::CENTER_CENTER,
                    abbr,
                    FontId::monospace((6.5 * self.scale).clamp(10.0, 18.0)),
                    Color32::WHITE,
                );
            }

            if stack.count > 1 {
                let txt = stack.count.to_string();
                let font = FontId::monospace((7.0 * self.scale).clamp(10.0, 19.0));
                let br = pos2(
                    slot_rect.max.x - self.scale * 1.5,
                    slot_rect.max.y - self.scale * 1.0,
                );
                self.painter.text(
                    br + vec2(self.scale * 0.7, self.scale * 0.7),
                    Align2::RIGHT_BOTTOM,
                    &txt,
                    font.clone(),
                    Color32::from_rgb(35, 35, 35),
                );
                self.painter.text(br, Align2::RIGHT_BOTTOM, &txt, font, Color32::WHITE);
            }
        }

        // Authentic Minecraft white translucent slot hover highlight!
        if resp.hovered() {
            let inner = self.rect_px(slot_x + 1.0, slot_y + 1.0, slot_w - 2.0, slot_h - 2.0);
            self.painter.rect_filled(
                inner,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(255, 255, 255, 92),
            );
            if let Some(stack) = item {
                let mut tip = format!("{} ({})", stack.display_name, stack.item_id);
                if let Some(extra) = tooltip_hint {
                    tip.push('\n');
                    tip.push_str(extra);
                }
                draw_mc_hover_tooltip(ui.ctx(), &tip);
            }
        }

        resp
    }
}

/// Draws an authentic Minecraft dark-purple bordered hover tooltip near the pointer.
fn draw_mc_hover_tooltip(ctx: &egui::Context, text: &str) {
    let Some(ptr) = ctx.pointer_hover_pos() else {
        return;
    };
    egui::Area::new(egui::Id::unique("mc_native_slot_tooltip"))
        .order(egui::Order::Tooltip)
        .fixed_pos(ptr + vec2(14.0, -10.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(Color32::from_rgba_unmultiplied(16, 0, 16, 240))
                .stroke(Stroke::new(2.0, Color32::from_rgb(80, 0, 255)))
                .corner_radius(CornerRadius::same(2))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    for (idx, line) in text.lines().enumerate() {
                        let col = if idx == 0 {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(170, 170, 170)
                        };
                        ui.label(RichText::new(line).size(12.0).color(col));
                    }
                });
        });
}

/// Renders the active Play Mode 1:1 native mod GUI screen (Container / Stove / Microwave / Freezer / Generator / Computer).
pub fn draw_active_mod_overlay(state: &mut StudioState, ctx: &egui::Context) {
    let Some(overlay) = state.active_mod_overlay.clone() else {
        return;
    };

    let screen = ctx.content_rect();
    // Choose a crisp integer Minecraft GUI scale (2x or 3x) that fits comfortably inside the window
    let scale: f32 = if screen.width() >= 1100.0 && screen.height() >= 680.0 {
        3.0
    } else {
        2.0
    };

    // 1. Authentic Minecraft dimmed dark backdrop (click outside GUI closes cleanly!)
    let mut clicked_outside = false;
    egui::Area::new(egui::Id::unique("mc_native_mod_gui_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .default_size(screen.size())
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 138),
            );
            if resp.clicked() {
                clicked_outside = true;
            }
        });

    let (gui_w_px, gui_h_px) = match &overlay {
        ActiveModOverlay::Container { slot_count, .. } => {
            let rows = (*slot_count).div_ceil(9).clamp(1, 3) as f32;
            (176.0, 17.0 + rows * 18.0 + 96.0)
        }
        ActiveModOverlay::Appliance { .. } | ActiveModOverlay::Generator { .. } => (176.0, 166.0),
        ActiveModOverlay::Computer { .. } => (256.0, 150.0),
    };

    let total_size = vec2(gui_w_px * scale, gui_h_px * scale);
    let origin = pos2(
        (screen.center().x - total_size.x * 0.5).round(),
        (screen.center().y - total_size.y * 0.5).round(),
    );
    let gui_rect = Rect::from_min_size(origin, total_size);

    let anim_t = state.mod_gui_anim_time_s;
    let textures = &state.native_mod_textures;
    let mut pending = Vec::new();

    egui::Area::new(egui::Id::unique("mc_native_mod_gui_sheet"))
        .order(egui::Order::Foreground)
        .fixed_pos(gui_rect.min)
        .default_size(gui_rect.size())
        .show(ctx, |ui| {
            let _ = ui.allocate_rect(gui_rect, Sense::hover());
            let painter = ui.painter().clone();
            let canvas = NativeGuiCanvas {
                origin,
                scale,
                painter,
                textures,
            };

            match &overlay {
                ActiveModOverlay::Container {
                    cell,
                    title,
                    slot_count,
                    slots,
                    ..
                } => {
                    let rows = (*slot_count).div_ceil(9).clamp(1, 3);
                    let top_h = 17.0 + (rows as f32) * 18.0;

                    // Slice vanilla `generic_54.png` pixel-for-pixel like Minecraft's ContainerScreen!
                    let ok_top = canvas.blit("minecraft:gui/container/generic_54", 0.0, 0.0, 176.0, top_h, 0.0, 0.0);
                    let ok_bot = canvas.blit("minecraft:gui/container/generic_54", 0.0, 126.0, 176.0, 96.0, 0.0, top_h);
                    if !ok_top || !ok_bot {
                        draw_vanilla_bevel_fallback(&canvas, 176.0, top_h + 96.0);
                    }

                    // Authentic Minecraft `#404040` container & inventory headers
                    let mc_text = Color32::from_rgb(64, 64, 64);
                    canvas.draw_mc_title(8.0, 6.0, title, mc_text);
                    canvas.draw_mc_title(8.0, top_h + 3.0, "Inventory", mc_text);

                    // Container slots (`rows x 9` at `(7, 17)` step `18`)
                    for r in 0..rows {
                        for c in 0..9 {
                            let idx = r * 9 + c;
                            if idx >= *slot_count {
                                break;
                            }
                            let stack = slots.get(idx).and_then(Option::as_ref);
                            let resp = canvas.draw_item_in_slot(
                                ui,
                                &format!("cont_slot_{idx}"),
                                7.0 + (c as f32) * 18.0,
                                17.0 + (r as f32) * 18.0,
                                18.0,
                                18.0,
                                stack,
                                Some("Click to take into player inventory"),
                            );
                            if resp.clicked() && stack.is_some() {
                                pending.push(StudioCommand::ModContainerTakeSlot {
                                    cell: *cell,
                                    slot: idx,
                                });
                            }
                        }
                    }

                    // Player hotbar row (quick-deposit starter pantry items straight into the container!)
                    let hotbar_y = top_h + 72.0;
                    let pantry = [
                        ("minecraft:potato", "Potato", 4u8),
                        ("minecraft:beef", "Raw Beef", 4u8),
                        ("minecraft:bread", "Bread", 4u8),
                        ("minecraft:apple", "Apple", 4u8),
                        ("minecraft:coal", "Coal", 8u8),
                        ("minecraft:packed_ice", "Packed Ice", 4u8),
                        ("minecraft:milk_bucket", "Milk Bucket", 1u8),
                        ("minecraft:writable_book", "Book and Quill", 1u8),
                        ("minecraft:torch", "Torch", 4u8),
                    ];
                    for (c, (id, name, cnt)) in pantry.iter().enumerate() {
                        let sample = ModOverlayItemView {
                            item_id: (*id).to_owned(),
                            display_name: (*name).to_owned(),
                            count: *cnt,
                        };
                        let resp = canvas.draw_item_in_slot(
                            ui,
                            &format!("cont_inv_{c}"),
                            7.0 + (c as f32) * 18.0,
                            hotbar_y,
                            18.0,
                            18.0,
                            Some(&sample),
                            Some("Click to place into container"),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModContainerAddSample {
                                cell: *cell,
                                item_id: (*id).to_owned(),
                                count: *cnt,
                            });
                        }
                    }
                }

                ActiveModOverlay::Appliance {
                    cell,
                    title,
                    appliance_kind,
                    powered,
                    active_ingredient_id,
                    progress_01,
                    ready_output,
                    recipes,
                    ..
                } => {
                    let sheet_key = match appliance_kind.as_str() {
                        "microwave" => "refurbished_furniture:gui/container/microwave",
                        "freezer" => "refurbished_furniture:gui/container/freezer",
                        _ => "refurbished_furniture:gui/container/stove",
                    };
                    if !canvas.blit(sheet_key, 0.0, 0.0, 176.0, 166.0, 0.0, 0.0) {
                        draw_vanilla_bevel_fallback(&canvas, 176.0, 166.0);
                    }
                    let mc_text = Color32::from_rgb(64, 64, 64);
                    canvas.draw_mc_title(8.0, 6.0, title, mc_text);
                    canvas.draw_mc_title(8.0, 72.0, "Inventory", mc_text);

                    let active_in_item = active_ingredient_id.as_ref().map(|id| ModOverlayItemView {
                        item_id: id.clone(),
                        display_name: pretty_name_short(id),
                        count: 1,
                    });

                    match appliance_kind.as_str() {
                        "microwave" => {
                            // Input slot `(47, 34)`
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "mw_in",
                                47.0,
                                34.0,
                                18.0,
                                18.0,
                                active_in_item.as_ref(),
                                Some("Heating in microwave"),
                            );
                            // Animated white microwave waves `(176, 0, 24x17)` over `(71, 35)`
                            let fill_w = (24.0 * progress_01.clamp(0.0, 1.0)).round();
                            if fill_w > 0.0 {
                                canvas.blit(sheet_key, 176.0, 0.0, fill_w, 17.0, 71.0, 35.0);
                            }
                            // Big output slot `(103, 30, 26x26)`
                            let out_resp = canvas.draw_item_in_slot(
                                ui,
                                "mw_out",
                                103.0,
                                30.0,
                                26.0,
                                26.0,
                                ready_output.as_ref(),
                                Some("Click to take cooked item"),
                            );
                            if out_resp.clicked() && ready_output.is_some() {
                                pending.push(StudioCommand::ModApplianceCollectOutput { cell: *cell });
                            }
                        }
                        "freezer" => {
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "frz_in",
                                47.0,
                                34.0,
                                18.0,
                                18.0,
                                active_in_item.as_ref(),
                                Some("Solidifying in freezer"),
                            );
                            let fill_w = (24.0 * progress_01.clamp(0.0, 1.0)).round();
                            if fill_w > 0.0 {
                                canvas.blit(sheet_key, 176.0, 0.0, fill_w, 17.0, 71.0, 35.0);
                            }
                            let out_resp = canvas.draw_item_in_slot(
                                ui,
                                "frz_out",
                                103.0,
                                30.0,
                                26.0,
                                26.0,
                                ready_output.as_ref(),
                                Some("Click to take frozen item"),
                            );
                            if out_resp.clicked() && ready_output.is_some() {
                                pending.push(StudioCommand::ModApplianceCollectOutput { cell: *cell });
                            }
                        }
                        _ => {
                            // Native Stove (`stove.png`):
                            // 1. Real 3-frame animated convection fan at `(32, 23, 40x40)`!
                            let fan_frame = if *powered || active_in_item.is_some() {
                                ((anim_t * 10.0) as usize) % 3
                            } else {
                                0
                            };
                            let fan_v = 16.0 + (fan_frame as f32) * 40.0;
                            canvas.blit(sheet_key, 176.0, fan_v, 40.0, 40.0, 32.0, 23.0);

                            // 2. Three baking input slots `(84, 17)`, `(102, 17)`, `(120, 17)`
                            let _ = canvas.draw_item_in_slot(
                                ui,
                                "stove_in_0",
                                84.0,
                                17.0,
                                18.0,
                                18.0,
                                active_in_item.as_ref(),
                                Some("Baking in oven"),
                            );
                            let _ = canvas.draw_item_in_slot(ui, "stove_in_1", 102.0, 17.0, 18.0, 18.0, None, None);
                            let _ = canvas.draw_item_in_slot(ui, "stove_in_2", 120.0, 17.0, 18.0, 18.0, None, None);

                            // 3. Real white downward baking arrow fill `(190, 0, 17x16)` over `(85, 36)`
                            let fill_h = (16.0 * progress_01.clamp(0.0, 1.0)).round();
                            if fill_h > 0.0 {
                                canvas.blit(sheet_key, 190.0, 0.0, 17.0, fill_h, 85.0, 36.0);
                            }

                            // 4. Three baking output slots `(84, 53)`, `(102, 53)`, `(120, 53)`
                            let out_resp = canvas.draw_item_in_slot(
                                ui,
                                "stove_out_0",
                                84.0,
                                53.0,
                                18.0,
                                18.0,
                                ready_output.as_ref(),
                                Some("Click to collect baked item"),
                            );
                            if out_resp.clicked() && ready_output.is_some() {
                                pending.push(StudioCommand::ModApplianceCollectOutput { cell: *cell });
                            }
                            let _ = canvas.draw_item_in_slot(ui, "stove_out_1", 102.0, 53.0, 18.0, 18.0, None, None);
                            let _ = canvas.draw_item_in_slot(ui, "stove_out_2", 120.0, 53.0, 18.0, 18.0, None, None);
                        }
                    }

                    // Populate the native Minecraft Player Inventory (`(7, 83)`) with the real
                    // JAR recipe ingredients for this appliance — clicking any ingredient places
                    // it straight into the appliance and starts cooking 1:1 like vanilla Minecraft!
                    for (idx, rec) in recipes.iter().take(27).enumerate() {
                        let r = idx / 9;
                        let c = idx % 9;
                        let ing_stack = ModOverlayItemView {
                            item_id: rec.ingredient_id.clone(),
                            display_name: pretty_name_short(&rec.ingredient_id),
                            count: 1,
                        };
                        let hint = format!(
                            "Click to cook -> {} ({:.1}s)",
                            rec.result_name, rec.duration_s
                        );
                        let resp = canvas.draw_item_in_slot(
                            ui,
                            &format!("app_rec_{idx}"),
                            7.0 + (c as f32) * 18.0,
                            83.0 + (r as f32) * 18.0,
                            18.0,
                            18.0,
                            Some(&ing_stack),
                            Some(&hint),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModApplianceStartCook {
                                cell: *cell,
                                recipe_id: rec.id.clone(),
                            });
                        }
                    }
                }

                ActiveModOverlay::Generator {
                    cell,
                    title,
                    active,
                    fuel_percent,
                    powered_devices,
                    ..
                } => {
                    let sheet_key = "refurbished_furniture:gui/container/electricity_generator";
                    if !canvas.blit(sheet_key, 0.0, 0.0, 176.0, 166.0, 0.0, 0.0) {
                        draw_vanilla_bevel_fallback(&canvas, 176.0, 166.0);
                    }
                    let mc_text = Color32::from_rgb(64, 64, 64);
                    canvas.draw_mc_title(8.0, 6.0, title, mc_text);
                    canvas.draw_mc_title(8.0, 72.0, "Inventory", mc_text);

                    // Real fuel slot `(25, 41)` with Coal sprite when fuel > 0
                    let fuel_item = (*fuel_percent > 0.5).then(|| ModOverlayItemView {
                        item_id: "minecraft:coal".to_owned(),
                        display_name: "Coal".to_owned(),
                        count: ((fuel_percent / 12.5).ceil() as u8).clamp(1, 8),
                    });
                    let _ = canvas.draw_item_in_slot(
                        ui,
                        "gen_fuel",
                        25.0,
                        41.0,
                        18.0,
                        18.0,
                        fuel_item.as_ref(),
                        Some("Generator Fuel Reserve"),
                    );

                    // Real orange burning flame sprite `(176, 0, 14x14)` rising at `(27, 24)`
                    if *active && *fuel_percent > 0.0 {
                        let frac = (*fuel_percent / 100.0).clamp(0.0, 1.0);
                        let h = (14.0 * frac).ceil().clamp(1.0, 14.0);
                        let src_y = 14.0 - h;
                        canvas.blit(sheet_key, 176.0, src_y, 14.0, h, 27.0, 24.0 + src_y);
                    }

                    // Dark LED status screen `(59, 23, 92x40)`: status text + real `widgets.png` toggle switch!
                    let status_col = if *active {
                        Color32::from_rgb(112, 230, 82)
                    } else {
                        Color32::from_rgb(232, 82, 82)
                    };
                    canvas.draw_shadow_text(
                        64.0,
                        27.0,
                        if *active { "Powered" } else { "Stopped" },
                        6.2,
                        status_col,
                    );
                    canvas.draw_shadow_text(
                        64.0,
                        46.0,
                        &format!("Nodes: {}/16  {:.0}%", powered_devices.len(), fuel_percent),
                        5.6,
                        Color32::from_rgb(220, 224, 230),
                    );

                    // Exact native ON/OFF switch sprite from `widgets.png` (`22x12`) inside top-right of LED box!
                    let sw_x = 124.0;
                    let sw_y = 26.0;
                    let sw_v = if *active { 12.0 } else { 0.0 };
                    let sw_rect = canvas.rect_px(sw_x, sw_y, 22.0, 12.0);
                    if !canvas.blit("refurbished_furniture:gui/widgets", 0.0, sw_v, 22.0, 12.0, sw_x, sw_y) {
                        canvas.painter.rect_filled(sw_rect, CornerRadius::same(2), status_col);
                    }
                    let sw_resp = ui.interact(sw_rect, ui.scope_id().with("gen_native_switch"), Sense::click());
                    if sw_resp.hovered() {
                        draw_mc_hover_tooltip(
                            ui.ctx(),
                            if *active {
                                "Click to turn Generator OFF"
                            } else {
                                "Click to turn Generator ON"
                            },
                        );
                    }
                    if sw_resp.clicked() {
                        pending.push(StudioCommand::ModGeneratorSetActive {
                            cell: *cell,
                            active: !*active,
                        });
                    }

                    // Clickable Coal / Charcoal fuel items in player inventory row `(7, 83)` to refuel!
                    for (c, (id, name, cnt)) in [
                        ("minecraft:coal", "Coal", 8u8),
                        ("minecraft:charcoal", "Charcoal", 8u8),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let fuel_stack = ModOverlayItemView {
                            item_id: (*id).to_owned(),
                            display_name: (*name).to_owned(),
                            count: *cnt,
                        };
                        let resp = canvas.draw_item_in_slot(
                            ui,
                            &format!("gen_inv_fuel_{c}"),
                            7.0 + (c as f32) * 18.0,
                            83.0,
                            18.0,
                            18.0,
                            Some(&fuel_stack),
                            Some("Click to add fuel to Generator (100%)"),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModGeneratorRefuel { cell: *cell });
                        }
                    }
                }

                ActiveModOverlay::Computer {
                    devices,
                    mail_count,
                    ..
                } => {
                    // Exact `computer.png` CRT monitor bezel (`256x150`)!
                    if !canvas.blit("refurbished_furniture:gui/container/computer", 0.0, 0.0, 256.0, 150.0, 0.0, 0.0) {
                        draw_vanilla_bevel_fallback(&canvas, 256.0, 150.0);
                    }

                    // Authentic MrCrayfish Computer desktop screen inside the CRT bezel `(10, 10, 236x130)`
                    let desktop_rect = canvas.rect_px(10.0, 10.0, 236.0, 130.0);
                    canvas.painter.rect_filled(
                        desktop_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(56, 118, 158),
                    );
                    // Bottom retro taskbar inside CRT screen
                    let taskbar_rect = canvas.rect_px(10.0, 127.0, 236.0, 13.0);
                    canvas.painter.rect_filled(
                        taskbar_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(198, 198, 198),
                    );
                    canvas.painter.line_segment(
                        [taskbar_rect.left_top(), taskbar_rect.right_top()],
                        Stroke::new(scale * 0.8, Color32::WHITE),
                    );
                    canvas.draw_mc_title(
                        15.0,
                        129.5,
                        &format!("Home Control  |  Mailbox: {mail_count}"),
                        Color32::from_rgb(48, 48, 48),
                    );

                    // Left desktop icon column using the EXACT 4 native 16x16 icons from `program_icons.png`!
                    for (idx, label) in ["Paddle", "Home", "Market", "Tools"].iter().enumerate() {
                        let iy = 16.0 + (idx as f32) * 26.0;
                        let icon_rect = canvas.rect_px(16.0, iy, 16.0, 16.0);
                        canvas.blit(
                            "refurbished_furniture:gui/program_icons",
                            (idx as f32) * 16.0,
                            0.0,
                            16.0,
                            16.0,
                            16.0,
                            iy,
                        );
                        canvas.draw_shadow_text(13.0, iy + 17.0, label, 4.6, Color32::WHITE);
                        let _ = ui.interact(icon_rect, ui.scope_id().with(format!("pc_icon_{idx}")), Sense::hover());
                    }

                    // Native beveled OS inner window `(46, 16, 192x106)` for Home Control
                    let win_rect = canvas.rect_px(46.0, 16.0, 192.0, 106.0);
                    canvas.painter.rect_filled(
                        win_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(198, 198, 198),
                    );
                    canvas.painter.rect_stroke(
                        win_rect,
                        CornerRadius::ZERO,
                        Stroke::new(scale, Color32::from_rgb(55, 55, 55)),
                        StrokeKind::Inside,
                    );
                    // Classic blue OS title bar inside the window
                    let bar_rect = canvas.rect_px(48.0, 18.0, 188.0, 13.0);
                    canvas.painter.rect_filled(
                        bar_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(44, 88, 152),
                    );
                    canvas.draw_shadow_text(
                        52.0,
                        20.0,
                        &format!("Home Control ({} devices)", devices.len()),
                        5.8,
                        Color32::WHITE,
                    );
                    // Native window close `[X]` button
                    let close_rect = canvas.rect_px(224.0, 19.5, 10.0, 10.0);
                    canvas.painter.rect_filled(
                        close_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(192, 62, 62),
                    );
                    canvas.painter.text(
                        close_rect.center(),
                        Align2::CENTER_CENTER,
                        "X",
                        FontId::monospace((5.5 * scale).clamp(9.0, 16.0)),
                        Color32::WHITE,
                    );
                    if ui
                        .interact(close_rect, ui.scope_id().with("pc_win_close"), Sense::click())
                        .clicked()
                    {
                        pending.push(StudioCommand::CloseModOverlay);
                    }

                    // Device rows with EXACT `widgets.png` Red/Green toggle switches (`22x12`)!
                    let list_rect = canvas.rect_px(50.0, 34.0, 184.0, 84.0);
                    canvas.painter.rect_filled(
                        list_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgb(139, 139, 139),
                    );
                    for (idx, dev) in devices.iter().take(5).enumerate() {
                        let ry = 36.0 + (idx as f32) * 16.0;
                        let row_rect = canvas.rect_px(52.0, ry, 180.0, 14.5);
                        canvas.painter.rect_filled(
                            row_rect,
                            CornerRadius::ZERO,
                            Color32::from_rgb(168, 168, 168),
                        );
                        canvas.draw_mc_title(
                            55.0,
                            ry + 3.0,
                            &format!("{} ({:.0}m)", dev.label, dev.distance_m),
                            Color32::from_rgb(38, 38, 38),
                        );
                        let sw_x = 207.0;
                        let sw_y = ry + 1.2;
                        let sw_v = if dev.is_on { 12.0 } else { 0.0 };
                        let sw_rect = canvas.rect_px(sw_x, sw_y, 22.0, 12.0);
                        canvas.blit(
                            "refurbished_furniture:gui/widgets",
                            0.0,
                            sw_v,
                            22.0,
                            12.0,
                            sw_x,
                            sw_y,
                        );
                        let resp = ui.interact(
                            sw_rect,
                            ui.scope_id().with(format!("pc_dev_sw_{idx}")),
                            Sense::click(),
                        );
                        if resp.clicked() {
                            pending.push(StudioCommand::ModSmartHomeToggleDevice { cell: dev.cell });
                        }
                    }
                }
            }
        });

    if clicked_outside {
        pending.push(StudioCommand::CloseModOverlay);
    }
    state.pending_commands.extend(pending);
}

fn draw_vanilla_bevel_fallback(canvas: &NativeGuiCanvas<'_>, w: f32, h: f32) {
    let r = canvas.rect_px(0.0, 0.0, w, h);
    canvas
        .painter
        .rect_filled(r, CornerRadius::same(3), Color32::from_rgb(198, 198, 198));
    canvas.painter.rect_stroke(
        r,
        CornerRadius::same(3),
        Stroke::new(canvas.scale, Color32::from_rgb(55, 55, 55)),
        StrokeKind::Inside,
    );
}

fn pretty_name_short(id: &str) -> String {
    let bare = id.split('[').next().unwrap_or(id);
    let stem = bare.split_once(':').map_or(bare, |(_, p)| p);
    stem.split(['_', '/', '-'])
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(f) => format!("{}{}", f.to_ascii_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Renders the Editor-only Mod Subsystems & Horizon API `0.2` WASM Porting Assistant modal.
pub fn draw_mod_subsystems_modal(state: &mut StudioState, ctx: &egui::Context) {
    if !state.mod_subsystems_open {
        return;
    }

    let mut open = state.mod_subsystems_open;
    let frame = Frame::new()
        .fill(Color32::from_rgba_unmultiplied(26, 28, 34, 248))
        .stroke(Stroke::new(1.5, theme::ACCENT_BLUE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14));

    egui::Window::new(
        RichText::new("Java Mod Subsystems & Horizon WASM Porting (Fase 3)")
            .strong()
            .color(theme::TEXT_PRIMARY),
    )
    .id(egui::Id::unique("studio_mod_subsystems_modal"))
    .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
    .collapsible(false)
    .resizable(true)
    .default_size(Vec2::new(680.0, 480.0))
    .frame(frame)
    .open(&mut open)
    .show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.small(
                RichText::new(
                    "Cleanroom mod decomposition into live Studio Runtime & Horizon API 0.2 WASM crates.",
                )
                .color(theme::TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Re-Analyze").clicked() {
                    state
                        .pending_commands
                        .push(StudioCommand::RefreshModSubsystems { mod_id: None });
                }
            });
        });
        ui.add_space(8.0);

        if state.mod_subsystem_plans.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(
                        "No imported Java mod subsystem plans loaded yet. Click '+ Import .jar' or 'Re-Analyze'.",
                    )
                    .color(theme::TEXT_MUTED),
                );
            });
            return;
        }

        let plans = state.mod_subsystem_plans.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for plan in plans {
                Frame::group(ui.style())
                    .fill(Color32::from_rgb(31, 34, 42))
                    .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(
                                RichText::new(format!(
                                    "{} (v{} · {})",
                                    plan.name, plan.version, plan.loader
                                ))
                                .color(theme::TEXT_PRIMARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Scaffold Horizon WASM Crate")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(theme::ACCENT_BLUE),
                                    )
                                    .clicked()
                                {
                                    state.pending_commands.push(StudioCommand::ScaffoldModWasm {
                                        mod_id: plan.mod_id.clone(),
                                        subsystems: vec![],
                                    });
                                }
                            });
                        });
                        ui.small(
                            RichText::new(format!(
                                "id: {} · {} blocks · {} Java classes audited · {} custom recipes ({} live cooking recipes)",
                                plan.mod_id,
                                plan.total_blocks,
                                plan.total_java_classes,
                                plan.total_custom_recipes,
                                plan.cooking_recipes_count
                            ))
                            .color(theme::TEXT_MUTED),
                        );
                        if let Some(dir) = &plan.wasm_project_dir {
                            ui.small(
                                RichText::new(format!("WASM Crate: {dir}"))
                                    .monospace()
                                    .color(theme::ACCENT_GREEN),
                            );
                        }
                        ui.add_space(6.0);

                        for row in &plan.subsystems {
                            let badge_color = match row.status_label.as_str() {
                                "WASM Compiled" => theme::ACCENT_GREEN,
                                "WASM Scaffolded" => theme::ACCENT_BLUE,
                                "Runtime Active" => Color32::from_rgb(66, 178, 120),
                                _ => theme::TEXT_MUTED,
                            };
                            Frame::group(ui.style())
                                .fill(Color32::from_rgb(25, 28, 35))
                                .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.strong(&row.title);
                                        ui.label(
                                            RichText::new(format!("[{}]", row.status_label))
                                                .small()
                                                .strong()
                                                .color(badge_color),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.small(
                                                    RichText::new(format!(
                                                        "{} blk · {} BE · {} UI · {} rec",
                                                        row.blocks,
                                                        row.block_entities,
                                                        row.screens,
                                                        row.recipes
                                                    ))
                                                    .color(theme::TEXT_MUTED),
                                                );
                                            },
                                        );
                                    });
                                    for cap in &row.capabilities {
                                        ui.small(
                                            RichText::new(format!("  • {cap}"))
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    });
                ui.add_space(8.0);
            }
        });
    });

    state.mod_subsystems_open = open;
}

/// Renders a brief translucent bottom-center OSD pill (TV channel name, lightswitch, etc.).
pub fn draw_mod_overlay_toast(state: &StudioState, ctx: &egui::Context) {
    if state.active_mod_overlay.is_some() {
        return;
    }
    let Some((text, remaining)) = &state.mod_overlay_toast else {
        return;
    };
    if *remaining <= 0.0 || text.is_empty() {
        return;
    }
    let alpha = ((*remaining).clamp(0.0, 0.45) / 0.45 * 235.0) as u8;
    egui::Area::new(egui::Id::unique("studio_mod_overlay_toast"))
        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -112.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(18, 20, 26, alpha))
                .stroke(Stroke::new(
                    1.0,
                    Color32::from_rgba_unmultiplied(91, 194, 54, alpha),
                ))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text).strong().color(
                                Color32::from_rgba_unmultiplied(240, 244, 248, alpha),
                            ),
                        )
                        .extend(),
                    );
                });
        });
}
