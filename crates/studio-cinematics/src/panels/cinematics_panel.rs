//! Cinema 4D / Unreal-inspired Cinematics inspector panel:
//! - `Lights`: light hierarchy, Coord/Type inspector, interactive HSV Color Wheel + Kelvin gradient bar, volumetric cones
//! - `Atmosphere & FX`: mood presets, fog/haze controls, 3D particle emitters
//! - `Lens & Post-FX`: camera lens & DoF controls, GPU Post-FX presets/sliders, multi-camera cut clips
//! - `Actor FX`: per-actor opacity, tint, glitch jitter, emissive boost, and scale overrides

use crate::lights::{
    AtmosphereConfig, AtmospherePreset, LightKind, ParticleKind, SceneLight, kelvin_to_rgb,
};
use crate::postfx::{
    ActorVisualFx, AspectRatioGuide, CameraCutClip, CinematicsState, DEFAULT_CUSTOM_WGSL_SNIPPET,
    LensPreset, PostFxPreset, PostFxStack,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Margin, Mesh, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
};
use glam::Vec3;
use std::f32::consts::TAU;
use studio_ui_kit::icons::paint_close_x;
use studio_ui_kit::tokens::{
    ACCENT_GREEN, ACCENT_GREEN_SOLID_BG, AXIS_X, AXIS_Y, AXIS_Z, BG_ELEVATED, BG_VOID,
    BORDER_SUBTLE, CHIP_RADIUS_U8, CORNER_RADIUS_U8, DANGER_RED, DANGER_RED_FILL, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use studio_ui_kit::widgets::{
    ButtonRole, PillTone, card_frame, collapsible_section, empty_state_card, icon_button,
    property_row, property_slider, status_pill, styled_button,
};

/// Active sub-tab inside [`cinematics_panel`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CinematicsTab {
    #[default]
    Lights,
    AtmosphereFx,
    LensPostFx,
    ActorFx,
}

impl CinematicsTab {
    const ALL: &'static [Self] = &[
        Self::Lights,
        Self::AtmosphereFx,
        Self::LensPostFx,
        Self::ActorFx,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Lights => "Lights",
            Self::AtmosphereFx => "Atmosphere & FX",
            Self::LensPostFx => "Lens & Post-FX",
            Self::ActorFx => "Actor FX",
        }
    }
}

/// Live runtime actions emitted by [`cinematics_panel_with_actions`] for the host engine.
#[derive(Clone, Debug, PartialEq)]
pub enum CinematicsPanelAction {
    /// Smoothly interpolates the active [`PostFxStack`] toward `preset` over `duration_s` seconds.
    StartPostFxTransition {
        preset: PostFxPreset,
        duration_s: f32,
    },
    /// Smoothly advances the Minecraft world time-of-day toward `target_ticks` over `duration_s`.
    StartTimeTransition { target_ticks: i64, duration_s: f32 },
    /// Hot-reloads the GPU PostFX fragment shader with the user's custom WGSL snippet.
    ApplyCustomWgsl(String),
    /// Resets the GPU PostFX fragment shader back to the built-in pipeline without custom WGSL.
    ResetCustomWgsl,
}

/// Renders the Cinema 4D-style Cinematics inspector panel for lighting, atmosphere, particles,
/// camera lens/DoF, GPU Post-FX stack, and per-actor visual FX.
pub fn cinematics_panel(ui: &mut egui::Ui, state: &mut CinematicsState, actor_names: &[String]) {
    let _ = cinematics_panel_with_actions(ui, state, actor_names, None);
}

/// Renders the upgraded Cinematics inspector panel and returns any live runtime actions triggered
/// this frame (real-time transitions and live custom WGSL hot-reload).
pub fn cinematics_panel_with_actions(
    ui: &mut egui::Ui,
    state: &mut CinematicsState,
    actor_names: &[String],
    shader_error: Option<&str>,
) -> Vec<CinematicsPanelAction> {
    let mut actions = Vec::new();
    let tab_id = ui.scope_id().with("cinematics_active_tab");
    let mut active_tab = ui
        .data(|d| d.get_temp::<CinematicsTab>(tab_id))
        .unwrap_or_else(|| {
            if state.postfx.enabled && state.postfx.grayscale_mix > 0.5 {
                CinematicsTab::LensPostFx
            } else {
                CinematicsTab::default()
            }
        });

    // Studio segmented top tab bar
    egui::Frame::new()
        .fill(BG_VOID)
        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.columns(CinematicsTab::ALL.len(), |cols| {
                for (i, &tab) in CinematicsTab::ALL.iter().enumerate() {
                    let selected = active_tab == tab;
                    let fill = if selected {
                        ACCENT_GREEN_SOLID_BG
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        Stroke::new(1.0, ACCENT_GREEN)
                    } else {
                        Stroke::NONE
                    };
                    let mut text = RichText::new(tab.label()).size(11.5).color(if selected {
                        Color32::WHITE
                    } else {
                        TEXT_SECONDARY
                    });
                    if selected {
                        text = text.strong();
                    }
                    let btn = egui::Button::new(text)
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                        .min_size(Vec2::new(cols[i].available_width(), 22.0));
                    if cols[i].add(btn).clicked() {
                        active_tab = tab;
                    }
                }
            });
        });

    ui.data_mut(|d| d.insert_temp(tab_id, active_tab));
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .id_salt(("cinematics_scroll", active_tab))
        .auto_shrink([false, false])
        .show(ui, |ui| match active_tab {
            CinematicsTab::Lights => draw_lights_tab(ui, state),
            CinematicsTab::AtmosphereFx => draw_atmosphere_tab(ui, state),
            CinematicsTab::LensPostFx => {
                draw_lens_postfx_tab(ui, state, actor_names, shader_error, &mut actions);
            }
            CinematicsTab::ActorFx => draw_actor_fx_tab(ui, state, actor_names),
        });

    actions
}

fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(11.0).strong().color(TEXT_MUTED));
    ui.add_space(3.0);
}

fn rgb_to_color32(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

fn draw_vec3_row(ui: &mut egui::Ui, label: &str, v: &mut Vec3, speed: f64) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized(
            [64.0, 18.0],
            egui::Label::new(RichText::new(label).color(TEXT_SECONDARY).size(11.5)),
        );
        ui.label(RichText::new("X").color(AXIS_X).strong().size(11.0));
        changed |= ui
            .add(egui::DragValue::new(&mut v.x).speed(speed).max_decimals(2))
            .changed();
        ui.label(RichText::new("Y").color(AXIS_Y).strong().size(11.0));
        changed |= ui
            .add(egui::DragValue::new(&mut v.y).speed(speed).max_decimals(2))
            .changed();
        ui.label(RichText::new("Z").color(AXIS_Z).strong().size(11.0));
        changed |= ui
            .add(egui::DragValue::new(&mut v.z).speed(speed).max_decimals(2))
            .changed();
    });
    changed
}

// ---------------------------------------------------------------------------
// Tab 1: Lights (Hierarchy + Coord + Interactive HSV Wheel & Kelvin Bar + Volume)
// ---------------------------------------------------------------------------

fn draw_lights_tab(ui: &mut egui::Ui, state: &mut CinematicsState) {
    // Creation & Delete toolbar
    ui.horizontal_wrapped(|ui| {
        if styled_button(ui, "+ Point", ButtonRole::Secondary).clicked() {
            state
                .lighting
                .add_light(LightKind::Point, Vec3::new(0.0, 3.0, 0.0));
        }
        if styled_button(ui, "+ Spot", ButtonRole::Secondary).clicked() {
            state
                .lighting
                .add_light(LightKind::default_spot(), Vec3::new(0.0, 5.0, 3.0));
        }
        if styled_button(ui, "+ Area", ButtonRole::Secondary).clicked() {
            state
                .lighting
                .add_light(LightKind::default_area(), Vec3::new(2.0, 4.0, 2.0));
        }
        if styled_button(ui, "+ Sun", ButtonRole::Secondary).clicked() {
            state
                .lighting
                .add_light(LightKind::default_sun_override(), Vec3::new(0.0, 16.0, 0.0));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let can_delete =
                state.lighting.selected_light.is_some() && !state.lighting.lights.is_empty();
            if ui
                .add_enabled_ui(can_delete, |ui| {
                    styled_button(ui, "Delete", ButtonRole::Danger)
                })
                .inner
                .clicked()
                && let Some(idx) = state.lighting.selected_light
            {
                state.lighting.remove_light(idx);
            }
        });
    });

    ui.add_space(6.0);

    // Light Objects list card
    card_frame().show(ui, |ui| {
        section_header(
            ui,
            &format!("SCENE LIGHTS ({})", state.lighting.lights.len()),
        );
        if state.lighting.lights.is_empty() {
            if empty_state_card(
                ui,
                "No Scene Lights",
                "Add a Point, Spot, Area, or Sun light above to illuminate your scene.",
                Some("+ Add Point Light"),
            ) {
                state
                    .lighting
                    .add_light(LightKind::Point, Vec3::new(0.0, 3.0, 0.0));
            }
        } else {
            let mut next_selected = state.lighting.selected_light;
            for (idx, light) in state.lighting.lights.iter_mut().enumerate() {
                let is_sel = next_selected == Some(idx);
                let fill = if is_sel {
                    ACCENT_GREEN_SOLID_BG
                } else {
                    BG_VOID
                };
                let stroke = if is_sel {
                    Stroke::new(1.0, ACCENT_GREEN)
                } else {
                    Stroke::new(1.0, Color32::TRANSPARENT)
                };
                egui::Frame::new()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Color indicator dot
                            let dot_color = if light.enabled {
                                rgb_to_color32(light.effective_rgb())
                            } else {
                                TEXT_MUTED
                            };
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter()
                                .circle_filled(dot_rect.center(), 4.5, dot_color);
                            ui.painter().circle_stroke(
                                dot_rect.center(),
                                4.5,
                                Stroke::new(1.0, Color32::from_white_alpha(60)),
                            );

                            // Kind badge
                            egui::Frame::new()
                                .fill(BG_ELEVATED)
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(Margin::symmetric(4, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(light.kind.short_badge())
                                            .monospace()
                                            .size(10.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                });

                            let name_resp = ui.selectable_label(
                                is_sel,
                                RichText::new(&light.name).color(if light.enabled {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                }),
                            );
                            if name_resp.clicked() {
                                next_selected = Some(idx);
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.checkbox(&mut light.enabled, "");
                                    ui.label(
                                        RichText::new(format!("{:.1}x", light.intensity))
                                            .monospace()
                                            .size(10.5)
                                            .color(TEXT_MUTED),
                                    );
                                },
                            );
                        });
                    });
                ui.add_space(2.0);
            }
            state.lighting.selected_light = next_selected;
        }
    });

    ui.add_space(6.0);

    // Selected Light Attributes Inspector
    if let Some(light) = state.lighting.selected_light_mut() {
        draw_selected_light_inspector(ui, light);
    }
}

fn draw_selected_light_inspector(ui: &mut egui::Ui, light: &mut SceneLight) {
    card_frame().show(ui, |ui| {
        section_header(ui, "LIGHT ATTRIBUTES");

        // Name + Enabled + Type selector
        property_row(ui, "Name", None, |ui, control_w| {
            let edit_w = (control_w - 46.0).max(64.0);
            ui.add(egui::TextEdit::singleline(&mut light.name).desired_width(edit_w));
            ui.checkbox(&mut light.enabled, "On");
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Type").color(TEXT_SECONDARY).size(11.5));
            let is_point = matches!(light.kind, LightKind::Point);
            let is_spot = matches!(light.kind, LightKind::Spot { .. });
            let is_area = matches!(light.kind, LightKind::Area { .. });
            let is_sun = matches!(light.kind, LightKind::SunOverride { .. });

            if ui.selectable_label(is_point, "Point").clicked() && !is_point {
                light.kind = LightKind::Point;
            }
            if ui.selectable_label(is_spot, "Spot").clicked() && !is_spot {
                light.kind = LightKind::default_spot();
            }
            if ui.selectable_label(is_area, "Area").clicked() && !is_area {
                light.kind = LightKind::default_area();
            }
            if ui.selectable_label(is_sun, "Sun").clicked() && !is_sun {
                light.kind = LightKind::default_sun_override();
            }
        });

        ui.separator();

        // Coord & Direction section
        section_header(ui, "COORD");
        draw_vec3_row(ui, "Position", &mut light.position, 0.1);

        match &mut light.kind {
            LightKind::Point => {}
            LightKind::Spot {
                direction,
                inner_angle_deg,
                outer_angle_deg,
            } => {
                if draw_vec3_row(ui, "Direction", direction, 0.02)
                    && direction.length_squared() > 1e-6
                {
                    *direction = direction.normalize();
                }
                property_slider(
                    ui,
                    "Inner Cone",
                    inner_angle_deg,
                    1.0..=85.0,
                    "°",
                    Some("Inner spotlight cone angle"),
                );
                if *outer_angle_deg < *inner_angle_deg + 1.0 {
                    *outer_angle_deg = (*inner_angle_deg + 1.0).min(120.0);
                }
                property_slider(
                    ui,
                    "Outer Cone",
                    outer_angle_deg,
                    2.0..=120.0,
                    "°",
                    Some("Outer spotlight falloff angle"),
                );
                if *inner_angle_deg > *outer_angle_deg - 1.0 {
                    *inner_angle_deg = (*outer_angle_deg - 1.0).max(1.0);
                }
            }
            LightKind::Area { size, direction } => {
                if draw_vec3_row(ui, "Direction", direction, 0.02)
                    && direction.length_squared() > 1e-6
                {
                    *direction = direction.normalize();
                }
                property_row(ui, "Size", None, |ui, _| {
                    ui.add(
                        egui::DragValue::new(&mut size[0])
                            .speed(0.1)
                            .range(0.2..=24.0)
                            .prefix("W: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut size[1])
                            .speed(0.1)
                            .range(0.2..=24.0)
                            .prefix("H: "),
                    );
                });
            }
            LightKind::SunOverride {
                azimuth_deg,
                elevation_deg,
            } => {
                property_slider(ui, "Azimuth", azimuth_deg, 0.0..=360.0, "°", None);
                property_slider(ui, "Elevation", elevation_deg, -15.0..=90.0, "°", None);
            }
        }

        ui.separator();

        // Color & Blackbody Kelvin Temperature section (compact inline bar + swatch)
        section_header(ui, "COLOR & TEMPERATURE");
        ui.horizontal(|ui| {
            ui.checkbox(&mut light.use_kelvin, "Use Kelvin");
            let mut swatch = light.effective_rgb();
            if egui::color_picker::color_edit_button_rgb(ui, &mut swatch).changed() {
                light.color_rgb = swatch;
                light.use_kelvin = false;
            }
            let packed = light.effective_rgb_u32();
            ui.label(
                RichText::new(format!("#{packed:06X}"))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
        });

        ui.add_space(4.0);

        // Interactive Blackbody Kelvin gradient bar (1000K..12000K) stays open inline
        if draw_kelvin_gradient_bar(ui, &mut light.kelvin) {
            light.use_kelvin = true;
            light.color_rgb = kelvin_to_rgb(light.kelvin);
        }
        if property_slider(
            ui,
            "Kelvin",
            &mut light.kelvin,
            1000.0..=12000.0,
            " K",
            Some("Blackbody color temperature"),
        )
        .changed()
        {
            light.use_kelvin = true;
            light.color_rgb = kelvin_to_rgb(light.kelvin);
        }

        ui.add_space(4.0);

        // Fold bulky HSV Color Wheel & Presets so light inspector stays compact and scannable
        collapsible_section(
            ui,
            "cinematics_color_wheel_presets",
            "Color Wheel & Presets",
            None,
            false,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (label, k) in [
                        ("Candle", 1900.0),
                        ("Lantern", 2800.0),
                        ("Daylight", 6500.0),
                        ("Moon", 9500.0),
                    ] {
                        if ui.small_button(label).clicked() {
                            light.kelvin = k;
                            light.use_kelvin = true;
                            light.color_rgb = kelvin_to_rgb(k);
                        }
                    }
                });
                ui.add_space(6.0);
                let mut active_rgb = light.effective_rgb();
                if draw_hsv_color_wheel(ui, &mut active_rgb) {
                    light.color_rgb = active_rgb;
                    light.use_kelvin = false;
                }
            },
        );

        ui.separator();

        // Power & Volumetric Cone section
        section_header(ui, "POWER & VOLUME");
        property_slider(ui, "Intensity", &mut light.intensity, 0.0..=10.0, "", None);
        property_slider(ui, "Range", &mut light.range, 1.0..=64.0, " blk", None);
        ui.horizontal(|ui| {
            ui.checkbox(&mut light.volumetric_cone, "Volumetric Cone");
        });
        if light.volumetric_cone {
            property_slider(
                ui,
                "Cone Opacity",
                &mut light.volumetric_opacity,
                0.0..=1.0,
                "",
                None,
            );
        }
    });
}

/// Interactive blackbody Kelvin temperature spectrum bar (`1000K..=12000K`).
fn draw_kelvin_gradient_bar(ui: &mut egui::Ui, kelvin: &mut f32) -> bool {
    let width = ui.available_width().max(120.0);
    let height = 16.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());

    let mut changed = false;
    if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
        *kelvin = 1000.0 + t * 11000.0;
        changed = true;
    }

    let painter = ui.painter();
    let segments = 24usize;
    let mut mesh = Mesh::default();
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let x = rect.left() + t * rect.width();
        let col = rgb_to_color32(kelvin_to_rgb(1000.0 + t * 11000.0));
        mesh.colored_vertex(Pos2::new(x, rect.top()), col);
        mesh.colored_vertex(Pos2::new(x, rect.bottom()), col);
    }
    for i in 0..segments {
        let base = (i * 2) as u32;
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base + 1, base + 3, base + 2);
    }
    painter.add(Shape::mesh(mesh));
    painter.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    // Needle indicator
    let norm = ((*kelvin - 1000.0) / 11000.0).clamp(0.0, 1.0);
    let nx = rect.left() + norm * rect.width();
    painter.line_segment(
        [Pos2::new(nx, rect.top()), Pos2::new(nx, rect.bottom())],
        Stroke::new(2.5, Color32::BLACK),
    );
    painter.line_segment(
        [
            Pos2::new(nx, rect.top() + 1.0),
            Pos2::new(nx, rect.bottom() - 1.0),
        ],
        Stroke::new(1.5, Color32::WHITE),
    );

    changed
}

/// Converts normalized RGB `[0..=1]` to `(hue [0..1], sat [0..1], val [0..1])`.
fn rgb_to_hsv(rgb: [f32; 3]) -> (f32, f32, f32) {
    let r = rgb[0].clamp(0.0, 1.0);
    let g = rgb[1].clamp(0.0, 1.0);
    let b = rgb[2].clamp(0.0, 1.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;

    let h = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        (((g - b) / delta) % 6.0 + 6.0) % 6.0 / 6.0
    } else if (max - g).abs() <= 1e-6 {
        ((b - r) / delta + 2.0) / 6.0
    } else {
        ((r - g) / delta + 4.0) / 6.0
    };
    let s = if max <= 1e-6 { 0.0 } else { delta / max };
    (h.clamp(0.0, 1.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

/// Converts `(hue [0..1], sat [0..1], val [0..1])` to normalized RGB `[0..=1]`.
fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let sector = h6.floor() as i32;
    let f = h6 - sector as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match sector.rem_euclid(6) {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// Custom painted interactive HSV Color Wheel + vertical Value slider + Cinema 4D-style H/S/V readout.
fn draw_hsv_color_wheel(ui: &mut egui::Ui, rgb: &mut [f32; 3]) -> bool {
    let (mut h, mut s, mut v) = rgb_to_hsv(*rgb);
    let mut changed = false;

    ui.horizontal(|ui| {
        // 1. Polar HSV Wheel (radius 50px)
        let wheel_diam = 104.0;
        let (wheel_rect, wheel_resp) =
            ui.allocate_exact_size(Vec2::splat(wheel_diam), Sense::click_and_drag());
        let center = wheel_rect.center();
        let radius = wheel_diam * 0.5 - 3.0;

        if (wheel_resp.clicked() || wheel_resp.dragged())
            && let Some(pos) = wheel_resp.interact_pointer_pos()
        {
            let delta = pos - center;
            let dist = (delta.length() / radius.max(1.0)).clamp(0.0, 1.0);
            let angle = delta.y.atan2(delta.x).rem_euclid(TAU);
            h = angle / TAU;
            s = dist;
            if v < 0.05 {
                v = 1.0;
            }
            changed = true;
        }

        {
            let painter = ui.painter();
            let segments = 48usize;
            let center_color = rgb_to_color32([v, v, v]);
            let mut wheel_mesh = Mesh::default();
            wheel_mesh.colored_vertex(center, center_color);
            for i in 0..=segments {
                let frac = i as f32 / segments as f32;
                let angle = frac * TAU;
                let p = center + Vec2::new(angle.cos(), angle.sin()) * radius;
                let c = rgb_to_color32(hsv_to_rgb(frac, 1.0, v.max(0.15)));
                wheel_mesh.colored_vertex(p, c);
            }
            for i in 0..segments {
                wheel_mesh.add_triangle(0, (i + 1) as u32, (i + 2) as u32);
            }
            painter.add(Shape::mesh(wheel_mesh));
            painter.circle_stroke(center, radius, Stroke::new(1.2, BORDER_SUBTLE));

            // Active handle on wheel
            let handle_angle = h * TAU;
            let handle_pos =
                center + Vec2::new(handle_angle.cos(), handle_angle.sin()) * (s * radius);
            painter.circle_stroke(handle_pos, 5.0, Stroke::new(2.0, Color32::BLACK));
            painter.circle_stroke(handle_pos, 4.0, Stroke::new(1.5, Color32::WHITE));
        }

        ui.add_space(6.0);

        // 2. Vertical Value (Brightness) gradient bar
        let (val_rect, val_resp) =
            ui.allocate_exact_size(Vec2::new(18.0, wheel_diam), Sense::click_and_drag());
        if (val_resp.clicked() || val_resp.dragged())
            && let Some(pos) = val_resp.interact_pointer_pos()
        {
            v = (1.0 - (pos.y - val_rect.top()) / val_rect.height().max(1.0)).clamp(0.0, 1.0);
            changed = true;
        }

        {
            let painter = ui.painter();
            let top_col = rgb_to_color32(hsv_to_rgb(h, s, 1.0));
            let mut val_mesh = Mesh::default();
            val_mesh.colored_vertex(val_rect.left_top(), top_col);
            val_mesh.colored_vertex(val_rect.right_top(), top_col);
            val_mesh.colored_vertex(val_rect.left_bottom(), Color32::BLACK);
            val_mesh.colored_vertex(val_rect.right_bottom(), Color32::BLACK);
            val_mesh.add_triangle(0, 1, 2);
            val_mesh.add_triangle(1, 3, 2);
            painter.add(Shape::mesh(val_mesh));
            painter.rect_stroke(
                val_rect,
                3.0,
                Stroke::new(1.0, BORDER_SUBTLE),
                StrokeKind::Inside,
            );
            let vy = val_rect.top() + (1.0 - v) * val_rect.height();
            painter.line_segment(
                [
                    Pos2::new(val_rect.left(), vy),
                    Pos2::new(val_rect.right(), vy),
                ],
                Stroke::new(2.0, Color32::WHITE),
            );
        }

        ui.add_space(6.0);

        // 3. Compact C4D-style H / S / V readout & direct preview swatch
        ui.vertical(|ui| {
            let preview_col = rgb_to_color32(hsv_to_rgb(h, s, v));
            let (sw_rect, _) = ui.allocate_exact_size(Vec2::new(72.0, 22.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(sw_rect, 4.0, preview_col);
            painter.rect_stroke(
                sw_rect,
                4.0,
                Stroke::new(1.0, BORDER_SUBTLE),
                StrokeKind::Inside,
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("H: {:>3.0}°", h * 360.0))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_SECONDARY),
            );
            ui.label(
                RichText::new(format!("S: {:>3.0}%", s * 100.0))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_SECONDARY),
            );
            ui.label(
                RichText::new(format!("V: {:>3.0}", v * 255.0))
                    .monospace()
                    .size(11.0)
                    .color(TEXT_SECONDARY),
            );
        });
    });

    if changed {
        *rgb = hsv_to_rgb(h, s, v);
    }
    changed
}

// ---------------------------------------------------------------------------
// Tab 2: Atmosphere & FX (Presets, Fog/Haze, Particle Emitters)
// ---------------------------------------------------------------------------

fn draw_atmosphere_tab(ui: &mut egui::Ui, state: &mut CinematicsState) {
    // Atmosphere Presets
    card_frame().show(ui, |ui| {
        section_header(ui, "ATMOSPHERE PRESETS");
        ui.horizontal_wrapped(|ui| {
            for &preset in AtmospherePreset::PRESETS {
                let selected = state.lighting.atmosphere.preset == preset;
                if ui.selectable_label(selected, preset.label()).clicked() {
                    state.lighting.atmosphere = AtmosphereConfig::from_preset(preset);
                }
            }
        });
    });

    ui.add_space(6.0);

    // Fog & Haze controls
    card_frame().show(ui, |ui| {
        section_header(ui, "FOG & AERIAL HAZE");
        let atmo = &mut state.lighting.atmosphere;
        let mut edited = false;

        edited |= ui.checkbox(&mut atmo.fog_enabled, "Fog Enabled").changed();

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Fog Color").color(TEXT_SECONDARY).size(11.5));
            edited |= egui::color_picker::color_edit_button_rgb(ui, &mut atmo.fog_color).changed();
            ui.add_space(8.0);
            ui.label(
                RichText::new("Ambient Tint")
                    .color(TEXT_SECONDARY)
                    .size(11.5),
            );
            edited |=
                egui::color_picker::color_edit_button_rgb(ui, &mut atmo.ambient_tint).changed();
        });

        edited |= property_slider(ui, "Fog Start", &mut atmo.fog_start, 0.0..=200.0, " blk", None)
            .changed();
        if atmo.fog_end < atmo.fog_start + 1.0 {
            atmo.fog_end = (atmo.fog_start + 1.0).min(400.0);
        }
        edited |= property_slider(ui, "Fog End", &mut atmo.fog_end, 1.0..=400.0, " blk", None)
            .changed();
        edited |= property_slider(
            ui,
            "Haze Intensity",
            &mut atmo.haze_intensity,
            0.0..=1.0,
            "",
            None,
        )
        .changed();

        if edited {
            atmo.preset = AtmospherePreset::Custom;
        }
    });

    ui.add_space(6.0);

    // Particle Emitters
    card_frame().show(ui, |ui| {
        section_header(
            ui,
            &format!("PARTICLE EMITTERS ({})", state.lighting.emitters.len()),
        );
        ui.horizontal_wrapped(|ui| {
            for kind in [
                ParticleKind::Fire,
                ParticleKind::Smoke,
                ParticleKind::Magic,
                ParticleKind::Embers,
                ParticleKind::Dust,
                ParticleKind::Snow,
            ] {
                if ui.small_button(format!("+ {}", kind.label())).clicked() {
                    state.lighting.add_emitter(kind, Vec3::new(0.0, 1.0, 0.0));
                }
            }
        });

        ui.add_space(6.0);

        if state.lighting.emitters.is_empty() {
            if empty_state_card(
                ui,
                "No Particle Emitters",
                "Add Fire, Smoke, Magic, or Embers above to bring motion to the scene.",
                Some("+ Add Magic Emitter"),
            ) {
                state
                    .lighting
                    .add_emitter(ParticleKind::Magic, Vec3::new(0.0, 1.0, 0.0));
            }
        } else {
            let mut remove_idx = None;
            for (idx, emitter) in state.lighting.emitters.iter_mut().enumerate() {
                egui::Frame::new()
                    .fill(BG_VOID)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut emitter.enabled, "");
                            egui::color_picker::color_edit_button_rgb(ui, &mut emitter.color_rgb);
                            let name_w = (ui.available_width() - 84.0).max(60.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut emitter.name).desired_width(name_w),
                            );
                            status_pill(ui, emitter.kind.label(), PillTone::Neutral);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(
                                        ui,
                                        20.0,
                                        false,
                                        true,
                                        "Delete emitter",
                                        paint_close_x,
                                    )
                                    .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                },
                            );
                        });
                        draw_vec3_row(ui, "Position", &mut emitter.position, 0.1);
                        property_slider(ui, "Rate", &mut emitter.rate, 1.0..=120.0, "/s", None);
                        property_slider(ui, "Size", &mut emitter.size, 0.05..=2.5, "", None);
                        property_slider(ui, "Spread", &mut emitter.spread, 0.0..=8.0, "", None);
                        property_slider(
                            ui,
                            "Rise Speed",
                            &mut emitter.rise_speed,
                            -5.0..=8.0,
                            "",
                            None,
                        );
                    });
                ui.add_space(4.0);
            }
            if let Some(idx) = remove_idx {
                state.lighting.remove_emitter(idx);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Tab 3: Lens & Post-FX (Lens Presets, DoF, GPU Post-FX Stack, Camera Cuts)
// ---------------------------------------------------------------------------

fn draw_lens_postfx_tab(
    ui: &mut egui::Ui,
    state: &mut CinematicsState,
    actor_names: &[String],
    shader_error: Option<&str>,
    actions: &mut Vec<CinematicsPanelAction>,
) {
    // 1. Camera Lens & DoF (essential compact card)
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, "CAMERA LENS & DOF");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                status_pill(
                    ui,
                    &format!("vFOV {:.1}°", state.lens.effective_vertical_fov_deg()),
                    PillTone::Success,
                );
            });
        });

        ui.horizontal_wrapped(|ui| {
            for &preset in LensPreset::ALL {
                let selected = state.lens.preset == preset;
                if ui
                    .selectable_label(selected, preset.short_label())
                    .on_hover_text(preset.label())
                    .clicked()
                {
                    state.lens.apply_preset(preset);
                    let lb = preset.letterbox_aspect();
                    if lb > 0.01 {
                        state.postfx.letterbox_aspect = lb;
                    }
                }
            }
        });

        ui.add_space(4.0);
        property_slider(
            ui,
            "Focal Length",
            &mut state.lens.focal_length_mm,
            12.0..=200.0,
            " mm",
            Some("35mm full-frame equivalent focal length"),
        );
        property_slider(
            ui,
            "Aperture (f/)",
            &mut state.lens.aperture_fstop,
            1.4..=16.0,
            "",
            Some("Lower f-stop creates stronger Depth of Field blur"),
        );

        ui.add_space(2.0);
        ui.checkbox(&mut state.lens.dof_enabled, "Depth of Field (DoF)");
        if state.lens.dof_enabled {
            property_slider(
                ui,
                "Focus Distance",
                &mut state.lens.focus_distance,
                0.5..=120.0,
                " blk",
                None,
            );
            property_slider(
                ui,
                "DoF Strength",
                &mut state.lens.dof_strength,
                0.0..=2.0,
                "",
                None,
            );
            property_row(ui, "Auto-Focus", None, |ui, control_w| {
                let cur_label = state
                    .lens
                    .auto_focus_actor
                    .and_then(|i| actor_names.get(i))
                    .map(String::as_str)
                    .unwrap_or("Manual Distance");
                egui::ComboBox::from_id_salt("cinematics_autofocus_actor")
                    .selected_text(cur_label)
                    .width((control_w - 4.0).max(80.0))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut state.lens.auto_focus_actor,
                            None,
                            "Manual Distance",
                        );
                        for (idx, name) in actor_names.iter().enumerate() {
                            ui.selectable_value(
                                &mut state.lens.auto_focus_actor,
                                Some(idx),
                                name.as_str(),
                            );
                        }
                    });
            });
        }
    });

    ui.add_space(6.0);

    // 2. GPU Post-FX Stack (Enable + Presets on top, 4 collapsible slider groups below)
    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            section_header(ui, "POST-FX STACK");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if styled_button(ui, "Reset", ButtonRole::Ghost).clicked() {
                    state.postfx = PostFxStack::from_preset(PostFxPreset::Clean);
                }
                ui.checkbox(&mut state.postfx.enabled, "Enabled");
            });
        });

        // Quick Post-FX preset chips
        ui.horizontal_wrapped(|ui| {
            for &preset in PostFxPreset::PRESETS {
                let selected = state.postfx.preset == preset;
                if ui.selectable_label(selected, preset.label()).clicked() {
                    state.postfx = PostFxStack::from_preset(preset);
                }
            }
        });

        ui.add_space(4.0);

        // Custom Saved Presets bar
        let draft_id = ui.scope_id().with("cinematics_custom_preset_draft");
        let mut preset_draft = ui
            .data(|d| d.get_temp::<String>(draft_id))
            .unwrap_or_default();
        ui.horizontal(|ui| {
            let edit_w = (ui.available_width() - 96.0).max(80.0);
            ui.add(
                egui::TextEdit::singleline(&mut preset_draft)
                    .hint_text("Custom preset name...")
                    .desired_width(edit_w),
            );
            let can_save = !preset_draft.trim().is_empty();
            if ui
                .add_enabled_ui(can_save, |ui| {
                    styled_button(ui, "Save Preset", ButtonRole::Secondary)
                })
                .inner
                .clicked()
            {
                let mut saved_stack = state.postfx.clone();
                saved_stack.preset = PostFxPreset::Custom;
                if state.save_custom_preset(preset_draft.clone(), saved_stack) {
                    preset_draft.clear();
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(draft_id, preset_draft));

        if !state.custom_presets.is_empty() {
            ui.add_space(3.0);
            let mut apply_idx: Option<usize> = None;
            let mut delete_idx: Option<usize> = None;
            ui.horizontal_wrapped(|ui| {
                for (idx, preset) in state.custom_presets.iter().enumerate() {
                    egui::Frame::new()
                        .fill(BG_VOID)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                        .inner_margin(Margin::symmetric(5, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(&preset.name)
                                                .size(11.0)
                                                .color(TEXT_PRIMARY),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Apply custom FX preset")
                                    .clicked()
                                {
                                    apply_idx = Some(idx);
                                }
                                if icon_button(
                                    ui,
                                    16.0,
                                    false,
                                    true,
                                    "Remove custom preset",
                                    paint_close_x,
                                )
                                .clicked()
                                {
                                    delete_idx = Some(idx);
                                }
                            });
                        });
                }
            });
            if let Some(idx) = apply_idx
                && let Some(preset) = state.custom_presets.get(idx)
            {
                state.postfx = preset.stack.clone();
            }
            if let Some(idx) = delete_idx {
                state.remove_custom_preset(idx);
            }
        }

        ui.add_space(6.0);
        let mut edited = false;

        // Group 1: Color Grading (default_open: true)
        collapsible_section(
            ui,
            "cinematics_pfx_color_grading",
            "Color Grading",
            None,
            true,
            |ui| {
                let p = &mut state.postfx;
                edited |=
                    property_slider(ui, "Exposure", &mut p.exposure, -2.0..=2.0, " EV", None)
                        .changed();
                edited |=
                    property_slider(ui, "Contrast", &mut p.contrast, 0.2..=2.0, "", None).changed();
                edited |= property_slider(ui, "Saturation", &mut p.saturation, 0.0..=2.0, "", None)
                    .changed();
                edited |=
                    property_slider(ui, "Temperature", &mut p.temperature, -1.0..=1.0, "", None)
                        .changed();
                edited |= property_slider(ui, "Tint", &mut p.tint, -1.0..=1.0, "", None).changed();
                edited |= property_slider(
                    ui,
                    "Grayscale",
                    &mut p.grayscale_mix,
                    0.0..=1.0,
                    "",
                    Some("Grayscale B&W Mix"),
                )
                .changed();
            },
        );

        ui.add_space(4.0);

        // Group 2: Optics, Blur & Bloom (default_open: false)
        let optics_active = state.postfx.vignette > 0.01
            || state.postfx.bloom_glow > 0.01
            || state.postfx.chromatic_aberration > 0.01
            || state.postfx.film_grain > 0.01
            || state.postfx.blur_strength > 0.01
            || state.postfx.radial_blur > 0.01
            || state.postfx.static_noise > 0.01
            || state.postfx.invert_mix > 0.01;
        collapsible_section(
            ui,
            "cinematics_pfx_optics_blur",
            "Optics, Blur & Bloom",
            optics_active.then_some(("Active", PillTone::Info)),
            false,
            |ui| {
                let p = &mut state.postfx;
                edited |=
                    property_slider(ui, "Vignette", &mut p.vignette, 0.0..=1.0, "", None).changed();
                edited |= property_slider(ui, "Bloom Glow", &mut p.bloom_glow, 0.0..=1.0, "", None)
                    .changed();
                edited |= property_slider(
                    ui,
                    "Chromatic Ab.",
                    &mut p.chromatic_aberration,
                    0.0..=1.0,
                    "",
                    Some("Chromatic Aberration"),
                )
                .changed();
                edited |= property_slider(ui, "Film Grain", &mut p.film_grain, 0.0..=1.0, "", None)
                    .changed();
                edited |= property_slider(
                    ui,
                    "Lens Blur",
                    &mut p.blur_strength,
                    0.0..=1.0,
                    "",
                    Some("Blur / Difuminado"),
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "Radial Blur",
                    &mut p.radial_blur,
                    0.0..=1.0,
                    "",
                    Some("Radial Zoom Blur"),
                )
                .changed();
                edited |=
                    property_slider(ui, "Static Noise", &mut p.static_noise, 0.0..=1.0, "", None)
                        .changed();
                edited |=
                    property_slider(ui, "Invert Colors", &mut p.invert_mix, 0.0..=1.0, "", None)
                        .changed();
            },
        );

        ui.add_space(4.0);

        // Group 3: Retro CRT, VHS & Censor (auto-open if retro effect active)
        let retro_active = state.postfx.fisheye_curvature > 0.01
            || state.postfx.crt_scanlines > 0.01
            || state.postfx.crt_phosphor_mask > 0.01
            || state.postfx.crt_bezel > 0.01
            || state.postfx.crt_flicker > 0.01
            || state.postfx.lcd_green_mix > 0.01
            || state.postfx.glitch_intensity > 0.01
            || state.postfx.vhs_intensity > 0.01
            || state.postfx.retro_pixel_size > 1.05
            || state.postfx.retro_color_steps > 0.5
            || state.postfx.censor_mosaic > 0.01;
        collapsible_section(
            ui,
            "cinematics_pfx_retro_crt",
            "Retro CRT, VHS & Censor",
            retro_active.then_some(("Active", PillTone::Warn)),
            retro_active,
            |ui| {
                let p = &mut state.postfx;
                edited |= property_slider(
                    ui,
                    "Fisheye Curve",
                    &mut p.fisheye_curvature,
                    0.0..=1.0,
                    "",
                    Some("Fisheye / CRT tube curvature"),
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "CRT Scanlines",
                    &mut p.crt_scanlines,
                    0.0..=1.0,
                    "",
                    None,
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "Phosphor Mask",
                    &mut p.crt_phosphor_mask,
                    0.0..=1.0,
                    "",
                    Some("RGB CRT Phosphor Mask"),
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "CRT Bezel",
                    &mut p.crt_bezel,
                    0.0..=1.0,
                    "",
                    Some("CRT Glass Bezel"),
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "CRT Flicker",
                    &mut p.crt_flicker,
                    0.0..=1.0,
                    "",
                    Some("CRT Flicker / Hum"),
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "GameBoy LCD",
                    &mut p.lcd_green_mix,
                    0.0..=1.0,
                    "",
                    Some("GameBoy LCD green tint"),
                )
                .changed();
                edited |= property_slider(ui, "Glitch", &mut p.glitch_intensity, 0.0..=1.0, "", None)
                    .changed();
                edited |= property_slider(
                    ui,
                    "VHS Wobble",
                    &mut p.vhs_intensity,
                    0.0..=1.0,
                    "",
                    Some("VHS Tape Wobble & Scanlines"),
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "Retro Pixelate",
                    &mut p.retro_pixel_size,
                    1.0..=12.0,
                    " px",
                    None,
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "Posterize Steps",
                    &mut p.retro_color_steps,
                    0.0..=32.0,
                    "",
                    None,
                )
                .changed();
                edited |= property_slider(
                    ui,
                    "Censor Mosaic",
                    &mut p.censor_mosaic,
                    0.0..=1.0,
                    "",
                    None,
                )
                .changed();

                // Region rect controls for targeted or full-screen censorship
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Censor Rect")
                            .size(10.5)
                            .color(TEXT_SECONDARY),
                    );
                    edited |= ui
                        .add(
                            egui::DragValue::new(&mut p.censor_rect[0])
                                .speed(0.01)
                                .range(0.0..=1.0)
                                .prefix("X0: ")
                                .max_decimals(2),
                        )
                        .changed();
                    edited |= ui
                        .add(
                            egui::DragValue::new(&mut p.censor_rect[1])
                                .speed(0.01)
                                .range(0.0..=1.0)
                                .prefix("Y0: ")
                                .max_decimals(2),
                        )
                        .changed();
                    edited |= ui
                        .add(
                            egui::DragValue::new(&mut p.censor_rect[2])
                                .speed(0.01)
                                .range(0.0..=1.0)
                                .prefix("X1: ")
                                .max_decimals(2),
                        )
                        .changed();
                    edited |= ui
                        .add(
                            egui::DragValue::new(&mut p.censor_rect[3])
                                .speed(0.01)
                                .range(0.0..=1.0)
                                .prefix("Y1: ")
                                .max_decimals(2),
                        )
                        .changed();
                    if p.censor_rect[2] < p.censor_rect[0] {
                        p.censor_rect[2] = p.censor_rect[0];
                    }
                    if p.censor_rect[3] < p.censor_rect[1] {
                        p.censor_rect[3] = p.censor_rect[1];
                    }
                    if ui.small_button("Full").clicked() {
                        p.censor_rect = [0.0, 0.0, 1.0, 1.0];
                        edited = true;
                    }
                    if ui.small_button("Center Face").clicked() {
                        p.censor_rect = [0.35, 0.25, 0.65, 0.65];
                        edited = true;
                    }
                });
            },
        );

        ui.add_space(4.0);

        // Group 4: Framing & Live Transitions (default_open: false)
        let framing_active = state.lens.aspect_guide != AspectRatioGuide::Free
            || state.postfx.letterbox_aspect > 0.01
            || state.postfx.fade_black > 0.01
            || state.postfx.flash_white > 0.01;
        collapsible_section(
            ui,
            "cinematics_pfx_framing_transitions",
            "Framing & Live Transitions",
            framing_active.then_some(("Active", PillTone::Info)),
            false,
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Aspect Guide").size(11.0).color(TEXT_MUTED));
                    let [rw, rh] = state.lens.aspect_guide.recommended_resolution();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{rw}x{rh}"))
                                .monospace()
                                .size(10.5)
                                .color(TEXT_SECONDARY),
                        );
                    });
                });
                ui.horizontal_wrapped(|ui| {
                    for &guide in AspectRatioGuide::ALL {
                        let selected = state.lens.aspect_guide == guide;
                        if ui
                            .selectable_label(selected, guide.short_label())
                            .on_hover_text(guide.label())
                            .clicked()
                        {
                            state.lens.aspect_guide = guide;
                        }
                    }
                });

                ui.add_space(4.0);
                {
                    let p = &mut state.postfx;
                    edited |= property_slider(
                        ui,
                        "Letterbox",
                        &mut p.letterbox_aspect,
                        0.0..=2.76,
                        "",
                        None,
                    )
                    .changed();
                    ui.horizontal(|ui| {
                        for (lbl, aspect) in [("Off", 0.0), ("1.85:1", 1.85), ("2.39:1", 2.39)] {
                            if ui.small_button(lbl).clicked() {
                                p.letterbox_aspect = aspect;
                                edited = true;
                            }
                        }
                    });
                    edited |= property_slider(
                        ui,
                        "Fade to Black",
                        &mut p.fade_black,
                        0.0..=1.0,
                        "",
                        None,
                    )
                    .changed();
                    edited |= property_slider(
                        ui,
                        "Flash White",
                        &mut p.flash_white,
                        0.0..=1.0,
                        "",
                        None,
                    )
                    .changed();
                }

                ui.separator();
                ui.label(
                    RichText::new("1-Click Live Transitions")
                        .size(11.0)
                        .color(TEXT_SECONDARY),
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Fade to B&W (2.5s)").clicked() {
                        actions.push(CinematicsPanelAction::StartPostFxTransition {
                            preset: PostFxPreset::Noir,
                            duration_s: 2.5,
                        });
                    }
                    if ui.small_button("Fade to Clean (2.0s)").clicked() {
                        actions.push(CinematicsPanelAction::StartPostFxTransition {
                            preset: PostFxPreset::Clean,
                            duration_s: 2.0,
                        });
                    }
                    if ui.small_button("Sunset -> Night (4.0s)").clicked() {
                        actions.push(CinematicsPanelAction::StartTimeTransition {
                            target_ticks: 18_000,
                            duration_s: 4.0,
                        });
                    }
                    if ui.small_button("Fast Dawn (3.0s)").clicked() {
                        actions.push(CinematicsPanelAction::StartTimeTransition {
                            target_ticks: 23_000,
                            duration_s: 3.0,
                        });
                    }
                    if ui.small_button("VHS Glitch (1.5s)").clicked() {
                        actions.push(CinematicsPanelAction::StartPostFxTransition {
                            preset: PostFxPreset::Vhs1994,
                            duration_s: 1.5,
                        });
                    }
                    if ui.small_button("Retro CRT (1.5s)").clicked() {
                        actions.push(CinematicsPanelAction::StartPostFxTransition {
                            preset: PostFxPreset::RetroCrt,
                            duration_s: 1.5,
                        });
                    }
                    if ui.small_button("Fisheye Arcade (1.2s)").clicked() {
                        actions.push(CinematicsPanelAction::StartPostFxTransition {
                            preset: PostFxPreset::FisheyeArcade,
                            duration_s: 1.2,
                        });
                    }
                });
            },
        );

        if edited {
            state.postfx.preset = PostFxPreset::Custom;
        }
    });

    ui.add_space(6.0);

    // 3. Custom WGSL Shader (auto-open if enabled or has compile error)
    let wgsl_badge = if shader_error.is_some() {
        ("Error", PillTone::Danger)
    } else if state.postfx.custom_wgsl_enabled {
        ("Active", PillTone::Success)
    } else {
        ("Idle", PillTone::Neutral)
    };
    let wgsl_default_open = state.postfx.custom_wgsl_enabled || shader_error.is_some();
    collapsible_section(
        ui,
        "cinematics_custom_wgsl_shader",
        "Custom WGSL Shader",
        Some(wgsl_badge),
        wgsl_default_open,
        |ui| {
            card_frame().show(ui, |ui| {
                ui.checkbox(&mut state.postfx.custom_wgsl_enabled, "Enable Custom WGSL");
                property_slider(
                    ui,
                    "Custom Strength",
                    &mut state.postfx.custom_strength,
                    0.0..=1.0,
                    "",
                    None,
                );

                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::multiline(&mut state.postfx.custom_wgsl_snippet)
                        .font(egui::TextStyle::Monospace)
                        .code_editor()
                        .desired_rows(8)
                        .desired_width(f32::INFINITY),
                );

                if let Some(err) = shader_error {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(DANGER_RED_FILL)
                        .stroke(Stroke::new(1.0, DANGER_RED))
                        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(err)
                                    .monospace()
                                    .size(10.5)
                                    .color(Color32::from_rgb(255, 178, 178)),
                            );
                        });
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if styled_button(ui, "Compile & Apply Live", ButtonRole::Primary).clicked() {
                        state.postfx.custom_wgsl_enabled = true;
                        if state.postfx.custom_strength <= 0.01 {
                            state.postfx.custom_strength = 1.0;
                        }
                        state.postfx.preset = PostFxPreset::Custom;
                        actions.push(CinematicsPanelAction::ApplyCustomWgsl(
                            state.postfx.custom_wgsl_snippet.clone(),
                        ));
                    }
                    if styled_button(ui, "Reset Shader", ButtonRole::Secondary).clicked() {
                        state.postfx.custom_wgsl_enabled = false;
                        state.postfx.custom_strength = 0.0;
                        state.postfx.custom_wgsl_snippet = DEFAULT_CUSTOM_WGSL_SNIPPET.to_string();
                        actions.push(CinematicsPanelAction::ResetCustomWgsl);
                    }
                });
            });
        },
    );

    ui.add_space(6.0);

    // 4. Multi-Camera Cuts
    let cut_count_str = state.camera_cuts.cuts.len().to_string();
    let cuts_badge = (!state.camera_cuts.cuts.is_empty())
        .then_some((cut_count_str.as_str(), PillTone::Info));
    collapsible_section(
        ui,
        "cinematics_multi_camera_cuts",
        "Multi-Camera Cuts",
        cuts_badge,
        !state.camera_cuts.cuts.is_empty(),
        |ui| {
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Sequence camera angles and lenses over time.")
                            .small()
                            .color(TEXT_MUTED),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if styled_button(ui, "+ Cut", ButtonRole::Secondary).clicked() {
                            let next_id = state
                                .camera_cuts
                                .cuts
                                .iter()
                                .map(|c| c.id)
                                .max()
                                .unwrap_or(0)
                                + 1;
                            let start = state
                                .camera_cuts
                                .cuts
                                .last()
                                .map(|c| c.end_time)
                                .unwrap_or(0.0);
                            let palette: [[u8; 3]; 5] = [
                                [74, 134, 232],
                                [82, 168, 98],
                                [214, 158, 66],
                                [196, 102, 68],
                                [156, 86, 188],
                            ];
                            state.camera_cuts.add_cut(CameraCutClip {
                                id: next_id,
                                camera_name: format!("Camera {next_id}"),
                                start_time: start,
                                end_time: start + 3.0,
                                color_rgb: palette[((next_id - 1) as usize) % palette.len()],
                                lens: state.lens.preset,
                            });
                        }
                    });
                });

                if state.camera_cuts.cuts.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "No camera cut strips yet. Click + Cut to sequence multiple lenses.",
                        )
                        .color(TEXT_MUTED)
                        .size(11.0),
                    );
                } else {
                    ui.add_space(4.0);
                    // Compact Stage-style color bar preview
                    let avail_w = ui.available_width().max(120.0);
                    let total_end = state
                        .camera_cuts
                        .cuts
                        .iter()
                        .map(|c| c.end_time)
                        .fold(1.0_f64, f64::max);
                    let (strip_rect, _) =
                        ui.allocate_exact_size(Vec2::new(avail_w, 18.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(strip_rect, 3.0, BG_VOID);
                    for clip in &state.camera_cuts.cuts {
                        let x0 = strip_rect.left()
                            + ((clip.start_time / total_end).clamp(0.0, 1.0) as f32)
                                * strip_rect.width();
                        let x1 = strip_rect.left()
                            + ((clip.end_time / total_end).clamp(0.0, 1.0) as f32)
                                * strip_rect.width();
                        if x1 > x0 + 1.0 {
                            let r = Rect::from_min_max(
                                Pos2::new(x0, strip_rect.top() + 1.0),
                                Pos2::new(x1 - 1.0, strip_rect.bottom() - 1.0),
                            );
                            let col = Color32::from_rgb(
                                clip.color_rgb[0],
                                clip.color_rgb[1],
                                clip.color_rgb[2],
                            );
                            painter.rect_filled(r, 2.0, col);
                            if r.width() > 38.0 {
                                painter.text(
                                    r.left_center() + Vec2::new(4.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    &clip.camera_name,
                                    FontId::proportional(9.5),
                                    Color32::WHITE,
                                );
                            }
                        }
                    }

                    ui.add_space(4.0);
                    let mut del_cut = None;
                    for (idx, clip) in state.camera_cuts.cuts.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut clip.camera_name)
                                    .desired_width(82.0),
                            );
                            ui.add(
                                egui::DragValue::new(&mut clip.start_time)
                                    .speed(0.1)
                                    .range(0.0..=600.0)
                                    .suffix("s"),
                            );
                            ui.label("-");
                            ui.add(
                                egui::DragValue::new(&mut clip.end_time)
                                    .speed(0.1)
                                    .range(0.0..=600.0)
                                    .suffix("s"),
                            );
                            if clip.end_time < clip.start_time + 0.1 {
                                clip.end_time = clip.start_time + 0.1;
                            }
                            if icon_button(
                                ui,
                                20.0,
                                false,
                                true,
                                "Remove camera cut",
                                paint_close_x,
                            )
                            .clicked()
                            {
                                del_cut = Some(idx);
                            }
                        });
                    }
                    if let Some(idx) = del_cut {
                        state.camera_cuts.cuts.remove(idx);
                    }
                }
            });
        },
    );
}

// ---------------------------------------------------------------------------
// Tab 4: Actor FX (Per-Actor Opacity, Tint, Glitch Jitter, Emissive, Scale)
// ---------------------------------------------------------------------------

fn draw_actor_fx_tab(ui: &mut egui::Ui, state: &mut CinematicsState, actor_names: &[String]) {
    // Merge scene actors and existing actor_fx keys in deterministic order
    let mut candidates: Vec<String> = actor_names.to_vec();
    for key in state.actor_fx.keys() {
        if !candidates.contains(key) {
            candidates.push(key.clone());
        }
    }

    let sel_id = ui.scope_id().with("cinematics_selected_actor_name");
    let mut selected_actor = ui
        .data(|d| d.get_temp::<String>(sel_id))
        .unwrap_or_default();
    if (selected_actor.is_empty() || !candidates.contains(&selected_actor))
        && let Some(first) = candidates.first()
    {
        selected_actor = first.clone();
    }

    card_frame().show(ui, |ui| {
        section_header(ui, "PER-ACTOR VISUAL FX");

        if candidates.is_empty() {
            if empty_state_card(
                ui,
                "No Scene Actors",
                "Add an animated actor to the sequence or create a manual FX override.",
                Some("+ Add 'Hero' Override"),
            ) {
                state
                    .actor_fx
                    .insert("Hero".to_string(), ActorVisualFx::default());
                selected_actor = "Hero".to_string();
            }
        } else {
            property_row(ui, "Actor", None, |ui, control_w| {
                egui::ComboBox::from_id_salt("cinematics_actor_fx_combo")
                    .selected_text(&selected_actor)
                    .width((control_w - 4.0).max(80.0))
                    .show_ui(ui, |ui| {
                        for name in &candidates {
                            ui.selectable_value(&mut selected_actor, name.clone(), name.as_str());
                        }
                    });
            });

            ui.add_space(6.0);
            let mut fx = state
                .actor_fx
                .get(&selected_actor)
                .cloned()
                .unwrap_or_default();
            let mut changed = false;

            changed |= property_slider(ui, "Opacity", &mut fx.opacity, 0.0..=1.0, "", None).changed();

            property_row(ui, "Tint RGB", None, |ui, _| {
                changed |=
                    egui::color_picker::color_edit_button_rgb(ui, &mut fx.tint_rgb).changed();
            });

            changed |=
                property_slider(ui, "Glitch Jitter", &mut fx.glitch_jitter, 0.0..=1.0, "", None)
                    .changed();

            changed |= property_slider(
                ui,
                "Emissive Boost",
                &mut fx.emissive_boost,
                0.0..=3.0,
                "",
                None,
            )
            .changed();

            changed |= property_slider(ui, "Scale", &mut fx.scale, 0.1..=4.0, "x", None).changed();

            ui.add_space(4.0);
            if styled_button(ui, "Reset Actor FX", ButtonRole::Secondary).clicked() {
                state.actor_fx.remove(&selected_actor);
                changed = false;
            }

            if changed {
                if fx.is_identity() {
                    state.actor_fx.remove(&selected_actor);
                } else {
                    state.actor_fx.insert(selected_actor.clone(), fx);
                }
            }
        }
    });

    ui.data_mut(|d| d.insert_temp(sel_id, selected_actor));
}
