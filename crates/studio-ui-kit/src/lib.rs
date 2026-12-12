//! Shared Godot/UE5-grade dark neutral design tokens, responsive property widgets,
//! and zero-tofu vector icons for MC Rust Studio.

#![forbid(unsafe_code)]

pub mod icons;
pub mod mc_font;
pub mod tokens;
pub mod widgets;

pub use icons::*;
pub use mc_font::*;
pub use tokens::*;
pub use widgets::*;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, RawInput, Rect, Vec2};

    #[test]
    fn apply_studio_theme_sets_expected_tokens_and_typography() {
        let ctx = egui::Context::default();
        apply_studio_theme(&ctx);
        let style = ctx.style_of(egui::Theme::Dark);
        assert_eq!(style.visuals.panel_fill, BG_PANEL);
        assert_eq!(style.visuals.window_fill, BG_SURFACE);
        assert_eq!(style.visuals.extreme_bg_color, BG_VOID);
        assert_eq!(style.visuals.selection.bg_fill, ACCENT_BLUE);
        assert_eq!(CORNER_RADIUS_U8, 3);
        assert_eq!(style.spacing.interact_size.y, 22.0);
        assert_eq!(style.spacing.slider_width, 120.0);
        assert_eq!(style.spacing.combo_width, 110.0);
    }

    #[test]
    fn all_vector_icons_paint_cleanly_at_multiple_sizes() {
        let ctx = egui::Context::default();
        apply_studio_theme(&ctx);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 480.0))),
            ..Default::default()
        };

        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let painter = ui.painter();
                for (row_idx, &size) in [10.0f32, 14.0, 20.0, 28.0].iter().enumerate() {
                    let y = 16.0 + row_idx as f32 * 36.0;
                    let rect_at = |col: usize| {
                        Rect::from_min_size(Pos2::new(16.0 + col as f32 * 34.0, y), Vec2::splat(size))
                    };

                    // Original 14 icons (15 states with eye open/closed)
                    paint_chevron_down(painter, rect_at(0), TEXT_PRIMARY);
                    paint_chevron_right(painter, rect_at(1), TEXT_SECONDARY);
                    paint_eye(painter, rect_at(2), true, ACCENT_GREEN);
                    paint_eye(painter, rect_at(3), false, TEXT_MUTED);
                    paint_grid(painter, rect_at(4), TEXT_PRIMARY);
                    paint_list(painter, rect_at(5), TEXT_PRIMARY);
                    paint_play(painter, rect_at(6), ACCENT_GREEN);
                    paint_stop(painter, rect_at(7), DANGER_RED);
                    paint_undo(painter, rect_at(8), TEXT_PRIMARY);
                    paint_redo(painter, rect_at(9), TEXT_PRIMARY);
                    paint_search(painter, rect_at(10), TEXT_SECONDARY);
                    paint_external_window(painter, rect_at(11), CYAN);
                    paint_star_dot(painter, rect_at(12), AMBER);
                    paint_plus(painter, rect_at(13), ACCENT_GREEN_BRIGHT);
                    paint_close_x(painter, rect_at(14), TEXT_MUTED);

                    // New 9 Blender-grade tool icons (total 23 vector icon functions)
                    paint_cursor_select(painter, rect_at(15), TEXT_PRIMARY);
                    paint_move_arrows(painter, rect_at(16), ACCENT_BLUE);
                    paint_rotate_rings(painter, rect_at(17), ACCENT_BLUE);
                    paint_scale_box(painter, rect_at(18), ACCENT_BLUE);
                    paint_extrude(painter, rect_at(19), ACCENT_BLUE);
                    paint_wall_line(painter, rect_at(20), TEXT_PRIMARY);
                    paint_schematic(painter, rect_at(21), CYAN);
                    paint_trigger_volume(painter, rect_at(22), AMBER);
                    paint_mirror(painter, rect_at(23), TEXT_PRIMARY);
                }
            });
        });

        assert!(
            !output.shapes.is_empty(),
            "all 23 vector icon painters should emit clipped shapes"
        );
        output.textures_delta.clear();
    }

    #[test]
    fn all_widgets_render_headlessly_without_narrow_dock_overflow() {
        let ctx = egui::Context::default();
        apply_studio_theme(&ctx);
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 900.0))),
            ..Default::default()
        };

        let mut f32_val = 12.5f32;
        let mut f64_val = 3.25f64;
        let mut u32_val = 4u32;
        let mut i32_val = -2i32;
        let mut query = String::from("emerald");
        let mut checked = true;

        let mut slider_rights = Vec::new();
        let mut panel_right = 260.0f32;

        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                panel_right = ui.max_rect().right();

                let _ = search_filter_bar(ui, &mut query, "Search panels...");

                card_frame().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let _ = styled_button(ui, "Primary", ButtonRole::Primary);
                        let _ = styled_button(ui, "Secondary", ButtonRole::Secondary);
                        let _ = styled_button(ui, "Ghost", ButtonRole::Ghost);
                        let _ = styled_button(ui, "Danger", ButtonRole::Danger);
                    });
                    ui.horizontal(|ui| {
                        let _ = icon_button(ui, 22.0, true, true, "Grid View", paint_grid);
                        let _ = icon_button(ui, 22.0, false, true, "List View", paint_list);
                        let _ = icon_button(ui, 22.0, false, false, "Disabled Undo", paint_undo);
                    });
                    ui.horizontal_wrapped(|ui| {
                        let _ = status_pill(ui, "Neutral", PillTone::Neutral);
                        let _ = status_pill(ui, "Success", PillTone::Success);
                        let _ = status_pill(ui, "Warn", PillTone::Warn);
                        let _ = status_pill(ui, "Danger", PillTone::Danger);
                        let _ = status_pill(ui, "Info", PillTone::Info);
                    });
                });

                overlay_pill_frame().show(ui, |ui| {
                    ui.label("Floating Viewport Pill");
                });

                let opened = collapsible_section(
                    ui,
                    "narrow_dock_section",
                    "Camera & Optics Properties",
                    Some(("4 Mod", PillTone::Warn)),
                    true,
                    |ui| {
                        let r1 = property_slider(
                            ui,
                            "Ortho Zoom (Height)",
                            &mut f32_val,
                            2.0..=32.0,
                            " bl",
                            Some("Orthographic frustum half-height in blocks"),
                        );
                        let r2 = property_slider_f64(
                            ui,
                            "Sequence Duration",
                            &mut f64_val,
                            0.5..=60.0,
                            "s",
                            None,
                        );
                        let r3 = property_slider_u32(
                            ui,
                            "Brush Radius",
                            &mut u32_val,
                            1..=5,
                            "",
                            Some("Sphere sculpting radius"),
                        );
                        let r4 = property_slider_i32(
                            ui,
                            "Layer Offset",
                            &mut i32_val,
                            -16..=16,
                            "px",
                            None,
                        );
                        slider_rights.extend([
                            r1.rect.right(),
                            r2.rect.right(),
                            r3.rect.right(),
                            r4.rect.right(),
                        ]);

                        property_row(ui, "Very Long Property Label That Truncates", None, |ui, _w| {
                            ui.checkbox(&mut checked, "Active");
                        });
                    },
                );
                assert!(opened.is_some());

                let closed = collapsible_section(
                    ui,
                    "closed_section",
                    "Advanced Settings",
                    None,
                    false,
                    |ui| {
                        ui.label("Hidden by default");
                    },
                );
                assert!(closed.is_none());

                let cta_clicked = empty_state_card(
                    ui,
                    "No Logic Nodes Yet",
                    "Create a starting node to script NPC dialogue or triggers.",
                    Some("+ Add On Start Node"),
                );
                assert!(!cta_clicked);
            });
        });

        for right in slider_rights {
            assert!(
                right <= panel_right + 2.0,
                "property slider overflowed 260px dock: slider_right={right:.1} > panel_right={panel_right:.1}"
            );
        }
        output.textures_delta.clear();
    }

    #[test]
    fn blender_slider_scrubs_on_horizontal_drag_and_supports_shift_fine_precision() {
        let ctx = egui::Context::default();
        apply_studio_theme(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 200.0));

        let mut val = 50.0f32;
        let mut slider_rect = Rect::NOTHING;

        // Frame 1: measure slider rect
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let r = property_slider(ui, "Intensity", &mut val, 0.0..=100.0, "%", None);
                    slider_rect = r.rect;
                });
            },
        );
        out.textures_delta.clear();
        assert!(slider_rect.width() > 80.0);

        // Frame 2: pointer down at center of slider
        let c = slider_rect.center();
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(c),
                    egui::Event::PointerButton {
                        pos: c,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = property_slider(ui, "Intensity", &mut val, 0.0..=100.0, "%", None);
                });
            },
        );
        out.textures_delta.clear();

        // Frame 3: drag right by 25% of slider width -> value should increase noticeably
        let drag_dx = slider_rect.width() * 0.25;
        let next_pos = Pos2::new(c.x + drag_dx, c.y);
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(next_pos)],
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let resp = property_slider(ui, "Intensity", &mut val, 0.0..=100.0, "%", None);
                    assert!(resp.changed(), "dragging slider should mark response changed");
                });
            },
        );
        out.textures_delta.clear();
        let after_normal = val;
        assert!(
            (after_normal - 75.0).abs() < 2.0,
            "25% width drag across 0..=100 should move 50 -> ~75, got {after_normal}"
        );

        // Frame 4: Shift+drag right by same 25% width -> fine 0.15x precision (~+3.75 instead of +25)
        let fine_pos = Pos2::new(next_pos.x + drag_dx, c.y);
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(fine_pos)],
                ..Default::default()
            },
            |ui| {
                ui.ctx().input_mut(|i| i.modifiers.shift = true);
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = property_slider(ui, "Intensity", &mut val, 0.0..=100.0, "%", None);
                });
            },
        );
        out.textures_delta.clear();
        let fine_delta = val - after_normal;
        assert!(
            fine_delta > 1.0 && fine_delta < 6.0,
            "Shift+drag should apply fine precision (~3.75), got {fine_delta}"
        );
    }
}
