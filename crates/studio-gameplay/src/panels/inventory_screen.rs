//! Minecraft-style centered modal inventory screen (9×3 storage + 1×9 hotbar, drag-and-drop swap).

use crate::inventory::{HOTBAR_SIZE, INVENTORY_SIZE, Inventory};
use crate::panels::{
    ACCENT_GREEN, FallbackIconPainter, IconLookup, draw_item_icon, draw_stack_count,
};
use egui::{
    Align2, Color32, Context, CornerRadius, FontId, Id, Key, LayerId, Order, PointerButton, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

const SLOT_SIZE: f32 = 44.0;
const SLOT_GAP: f32 = 4.0;

/// Persistent drag/selection state for [`inventory_screen`].
#[derive(Clone, Debug, Default)]
pub struct InventoryScreenState {
    /// Slot currently being dragged or picked up for swap/merge.
    pub dragging_slot: Option<usize>,
    /// True if `dragging_slot` started via pointer drag (release drops), false if click-picked.
    pub drag_active: bool,
}

/// Output returned by [`inventory_screen`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InventoryScreenResponse {
    pub changed: bool,
    pub closed: bool,
}

/// Displays the centered Minecraft-style 9×3 + hotbar inventory modal over a dark translucent backdrop.
pub fn inventory_screen(
    ctx: &Context,
    inventory: &mut Inventory,
    state: &mut InventoryScreenState,
    icons: IconLookup<'_>,
    fallback: Option<FallbackIconPainter<'_>>,
) -> InventoryScreenResponse {
    let mut changed = false;
    let mut closed = false;

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.dragging_slot = None;
        state.drag_active = false;
        closed = true;
    }

    let screen_rect = ctx.content_rect();

    // Dark translucent backdrop
    let backdrop_painter = ctx.layer_painter(LayerId::new(
        Order::Middle,
        Id::unique("studio_gameplay_inventory_backdrop"),
    ));
    backdrop_painter.rect_filled(screen_rect, CornerRadius::ZERO, Color32::from_black_alpha(165));

    let mut hovered_slot: Option<usize> = None;
    let mut clicked_slot: Option<usize> = None;
    let mut drag_started_slot: Option<usize> = None;
    let mut modal_rect = Rect::NOTHING;

    let area_resp = egui::Area::new(Id::unique("studio_gameplay_inventory_modal"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let frame_resp = egui::Frame::NONE
                .fill(Color32::from_rgb(38, 41, 49))
                .stroke(Stroke::new(2.0, Color32::from_rgb(20, 22, 27)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    // Header row
                    ui.horizontal(|ui| {
                        ui.strong(RichText::new("Inventory").size(16.0).color(Color32::WHITE));
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("Drag or click slots to rearrange · Esc to close")
                                .small()
                                .color(Color32::from_rgb(160, 168, 184)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").on_hover_text("Close (Esc)").clicked() {
                                closed = true;
                            }
                        });
                    });
                    ui.add_space(8.0);

                    // 9×3 main storage grid (slots 9..36)
                    for row in 0..3 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = SLOT_GAP;
                            for col in 0..9 {
                                let slot_idx = HOTBAR_SIZE + row * 9 + col;
                                let (hov, clk, dstart) = draw_inventory_slot(
                                    ui,
                                    inventory,
                                    slot_idx,
                                    false,
                                    state.dragging_slot == Some(slot_idx),
                                    icons,
                                    fallback,
                                );
                                if hov {
                                    hovered_slot = Some(slot_idx);
                                }
                                if clk {
                                    clicked_slot = Some(slot_idx);
                                }
                                if dstart {
                                    drag_started_slot = Some(slot_idx);
                                }
                            }
                        });
                        ui.add_space(SLOT_GAP);
                    }

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Hotbar (1–9)")
                            .small()
                            .color(Color32::from_rgb(175, 184, 200)),
                    );
                    ui.add_space(4.0);

                    // 1×9 hotbar row (slots 0..9)
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = SLOT_GAP;
                        for slot_idx in 0..HOTBAR_SIZE {
                            let is_selected = inventory.selected_hotbar == slot_idx;
                            let (hov, clk, dstart) = draw_inventory_slot(
                                ui,
                                inventory,
                                slot_idx,
                                is_selected,
                                state.dragging_slot == Some(slot_idx),
                                icons,
                                fallback,
                            );
                            if hov {
                                hovered_slot = Some(slot_idx);
                            }
                            if clk {
                                clicked_slot = Some(slot_idx);
                            }
                            if dstart {
                                drag_started_slot = Some(slot_idx);
                            }
                        }
                    });
                });

            // Classic crisp inner bevel around modal container
            let r = frame_resp.response.rect;
            modal_rect = r;
            let p = ui.painter();
            let light = Stroke::new(1.5, Color32::from_rgb(76, 82, 98));
            let dark = Stroke::new(1.5, Color32::from_rgb(22, 24, 30));
            p.line_segment(
                [Pos2::new(r.left() + 4.0, r.top() + 2.0), Pos2::new(r.right() - 4.0, r.top() + 2.0)],
                light,
            );
            p.line_segment(
                [Pos2::new(r.left() + 2.0, r.top() + 4.0), Pos2::new(r.left() + 2.0, r.bottom() - 4.0)],
                light,
            );
            p.line_segment(
                [Pos2::new(r.left() + 4.0, r.bottom() - 2.0), Pos2::new(r.right() - 4.0, r.bottom() - 2.0)],
                dark,
            );
            p.line_segment(
                [Pos2::new(r.right() - 2.0, r.top() + 4.0), Pos2::new(r.right() - 2.0, r.bottom() - 4.0)],
                dark,
            );
        });

    // Interaction logic: drag-and-drop AND click-to-pick/swap
    if let Some(slot) = drag_started_slot
        && slot < INVENTORY_SIZE
        && inventory.slots[slot].is_some()
    {
        state.dragging_slot = Some(slot);
        state.drag_active = true;
    }

    if let Some(slot) = clicked_slot {
        if let Some(from) = state.dragging_slot {
            if from != slot && inventory.move_or_swap(from, slot) {
                changed = true;
            }
            state.dragging_slot = None;
            state.drag_active = false;
        } else if inventory.slots[slot].is_some() {
            state.dragging_slot = Some(slot);
            state.drag_active = false;
        } else if slot < HOTBAR_SIZE {
            inventory.select_hotbar(slot);
            changed = true;
        }
    }

    let (pointer_pos, lmb_released, lmb_pressed) = ctx.input(|i| {
        (
            i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
            i.pointer.button_released(PointerButton::Primary),
            i.pointer.button_pressed(PointerButton::Primary),
        )
    });

    if state.drag_active && lmb_released {
        if let (Some(from), Some(to)) = (state.dragging_slot, hovered_slot)
            && from != to
            && inventory.move_or_swap(from, to)
        {
            changed = true;
        }
        state.dragging_slot = None;
        state.drag_active = false;
    }

    // Click outside modal closes it (if nothing is being dragged)
    if lmb_pressed
        && state.dragging_slot.is_none()
        && let Some(p) = pointer_pos
        && !area_resp.response.rect.contains(p)
        && !modal_rect.contains(p)
    {
        closed = true;
    }

    // Floating dragged item preview under cursor
    if let Some(src_idx) = state.dragging_slot
        && let Some(stack) = &inventory.slots[src_idx]
        && let Some(cursor) = pointer_pos
    {
        let drag_painter = ctx.layer_painter(LayerId::new(
            Order::Tooltip,
            Id::unique("studio_gameplay_inventory_drag_preview"),
        ));
        let preview_rect = Rect::from_center_size(cursor, Vec2::splat(SLOT_SIZE - 4.0));
        draw_item_icon(&drag_painter, preview_rect, stack, icons, fallback);
        draw_stack_count(&drag_painter, preview_rect, stack.count);
    }

    InventoryScreenResponse { changed, closed }
}

fn draw_inventory_slot(
    ui: &mut egui::Ui,
    inventory: &Inventory,
    slot_idx: usize,
    is_selected_hotbar: bool,
    is_drag_source: bool,
    icons: IconLookup<'_>,
    fallback: Option<FallbackIconPainter<'_>>,
) -> (bool, bool, bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SLOT_SIZE), Sense::click_and_drag());
    let painter = ui.painter();

    let bg = if resp.hovered() {
        Color32::from_rgb(56, 62, 74)
    } else {
        Color32::from_rgb(26, 29, 35)
    };
    painter.rect_filled(rect, CornerRadius::same(3), bg);

    // Classic Minecraft recessed bevel (dark top-left, lighter bottom-right)
    let bevel_dark = Stroke::new(1.5, Color32::from_rgb(14, 16, 20));
    let bevel_light = Stroke::new(1.5, Color32::from_rgb(68, 74, 88));
    painter.line_segment([rect.left_top(), rect.right_top()], bevel_dark);
    painter.line_segment([rect.left_top(), rect.left_bottom()], bevel_dark);
    painter.line_segment([rect.left_bottom(), rect.right_bottom()], bevel_light);
    painter.line_segment([rect.right_top(), rect.right_bottom()], bevel_light);

    if is_selected_hotbar {
        painter.rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(2.0, ACCENT_GREEN),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        painter.rect_stroke(
            rect,
            CornerRadius::same(3),
            Stroke::new(1.2, Color32::from_rgba_unmultiplied(235, 240, 250, 160)),
            StrokeKind::Inside,
        );
    }

    // Subtle hotbar key number 1..9
    if slot_idx < HOTBAR_SIZE {
        painter.text(
            Pos2::new(rect.left() + 3.0, rect.top() + 2.0),
            Align2::LEFT_TOP,
            format!("{}", slot_idx + 1),
            FontId::monospace(9.0),
            Color32::from_rgb(122, 130, 148),
        );
    }

    if let Some(stack) = &inventory.slots[slot_idx] {
        let icon_rect = rect.shrink(6.0);
        if is_drag_source {
            // Dim original slot while dragged
            painter.rect_filled(
                rect.shrink(2.0),
                CornerRadius::same(2),
                Color32::from_rgba_unmultiplied(91, 194, 54, 30),
            );
        } else {
            draw_item_icon(painter, icon_rect, stack, icons, fallback);
            draw_stack_count(painter, rect, stack.count);
        }
        let tip_name = stack.display_name();
        let tip_id = stack.id.clone();
        let tip_state = stack.state.clone();
        let tip_count = stack.count;
        let _ = resp.clone().on_hover_ui(|ui| {
            ui.strong(&tip_name);
            ui.label(
                RichText::new(format!("{tip_id}  (×{tip_count})"))
                    .monospace()
                    .small()
                    .color(Color32::from_rgb(165, 175, 192)),
            );
            if let Some(st) = &tip_state {
                ui.label(
                    RichText::new(st)
                        .monospace()
                        .small()
                        .color(Color32::from_rgb(120, 195, 245)),
                );
            }
        });
    }

    (
        resp.hovered(),
        resp.clicked(),
        resp.drag_started_by(PointerButton::Primary),
    )
}
