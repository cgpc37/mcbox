//! Zero-tofu pure `egui::Painter` vector icons for MC Rust Studio.
//!
//! Every icon paints pure geometric primitives scaled cleanly to `rect`, with zero font or
//! Unicode glyph dependencies at any DPI or pixel size.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::TAU;

#[inline]
fn icon_stroke(rect: Rect, color: Color32, scale: f32) -> Stroke {
    let w = (rect.width().min(rect.height()) * scale).clamp(1.25, 2.5);
    Stroke::new(w, color)
}

#[inline]
fn pt(rect: Rect, nx: f32, ny: f32) -> Pos2 {
    Pos2::new(
        rect.left() + rect.width() * nx,
        rect.top() + rect.height() * ny,
    )
}

/// Paints a downward-pointing chevron (`v`) centered inside `rect`.
pub fn paint_chevron_down(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.13);
    let left = pt(rect, 0.22, 0.35);
    let tip = pt(rect, 0.50, 0.67);
    let right = pt(rect, 0.78, 0.35);
    painter.line_segment([left, tip], stroke);
    painter.line_segment([tip, right], stroke);
}

/// Paints a right-pointing chevron (`>`) centered inside `rect`.
pub fn paint_chevron_right(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.13);
    let top = pt(rect, 0.35, 0.22);
    let tip = pt(rect, 0.67, 0.50);
    let bot = pt(rect, 0.35, 0.78);
    painter.line_segment([top, tip], stroke);
    painter.line_segment([tip, bot], stroke);
}

/// Paints a crisp visibility eye icon (`visible = true` open eye + pupil; `false` dim slashed eye).
pub fn paint_eye(painter: &Painter, rect: Rect, visible: bool, color: Color32) {
    let draw_color = if visible {
        color
    } else {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150)
    };
    let stroke = icon_stroke(rect, draw_color, 0.11);
    let c = rect.center();
    let rx = rect.width() * 0.40;
    let ry = rect.height() * 0.27;

    // Upper and lower eye contour arcs sampled symmetrically for crisp anti-aliased outlines.
    const SEGS: usize = 8;
    let mut upper = Vec::with_capacity(SEGS + 1);
    let mut lower = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let t = i as f32 / SEGS as f32;
        let x = c.x + (t * 2.0 - 1.0) * rx;
        let arch = (t * std::f32::consts::PI).sin() * ry;
        upper.push(Pos2::new(x, c.y - arch));
        lower.push(Pos2::new(x, c.y + arch));
    }
    painter.add(Shape::line(upper, stroke));
    painter.add(Shape::line(lower, stroke));

    let pupil_r = (rect.width().min(rect.height()) * 0.14).max(1.5);
    if visible {
        painter.circle_filled(c, pupil_r, draw_color);
    } else {
        painter.circle_stroke(c, pupil_r * 0.9, stroke);
        let slash = icon_stroke(rect, color, 0.12);
        painter.line_segment([pt(rect, 0.18, 0.82), pt(rect, 0.82, 0.18)], slash);
    }
}

/// Paints a 2×2 rounded-square grid view icon inside `rect`.
pub fn paint_grid(painter: &Painter, rect: Rect, color: Color32) {
    let inset = rect.width().min(rect.height()) * 0.14;
    let inner = rect.shrink(inset);
    let gap = (inner.width().min(inner.height()) * 0.16).max(1.5);
    let cell_w = ((inner.width() - gap) * 0.5).max(1.5);
    let cell_h = ((inner.height() - gap) * 0.5).max(1.5);
    let radius = CornerRadius::same(1);

    for row in 0..2 {
        for col in 0..2 {
            let x = inner.left() + col as f32 * (cell_w + gap);
            let y = inner.top() + row as f32 * (cell_h + gap);
            let cell = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cell_w, cell_h));
            painter.rect_filled(cell, radius, color);
        }
    }
}

/// Paints a 3-row bulleted list view icon inside `rect`.
pub fn paint_list(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.12);
    let dot_r = (rect.width().min(rect.height()) * 0.08).max(1.1);
    for &ny in &[0.24f32, 0.50, 0.76] {
        painter.circle_filled(pt(rect, 0.21, ny), dot_r, color);
        painter.line_segment([pt(rect, 0.36, ny), pt(rect, 0.84, ny)], stroke);
    }
}

/// Paints a filled right-pointing play triangle centered inside `rect`.
pub fn paint_play(painter: &Painter, rect: Rect, color: Color32) {
    let pts = vec![
        pt(rect, 0.26, 0.17),
        pt(rect, 0.82, 0.50),
        pt(rect, 0.26, 0.83),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Paints a filled rounded stop square centered inside `rect`.
pub fn paint_stop(painter: &Painter, rect: Rect, color: Color32) {
    let inset = rect.width().min(rect.height()) * 0.22;
    let sq = rect.shrink(inset);
    painter.rect_filled(sq, CornerRadius::same(2), color);
}

/// Paints a curved counter-clockwise undo arrow inside `rect`.
pub fn paint_undo(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.12);
    // Arrow head pointing left at top-left
    let tip = pt(rect, 0.20, 0.38);
    painter.line_segment([tip, pt(rect, 0.40, 0.20)], stroke);
    painter.line_segment([tip, pt(rect, 0.40, 0.56)], stroke);

    // Curved shaft arching right and down
    let path = vec![
        tip,
        pt(rect, 0.56, 0.38),
        pt(rect, 0.74, 0.45),
        pt(rect, 0.80, 0.60),
        pt(rect, 0.72, 0.74),
        pt(rect, 0.54, 0.79),
        pt(rect, 0.34, 0.79),
    ];
    painter.add(Shape::line(path, stroke));
}

/// Paints a curved clockwise redo arrow (mirrored undo) inside `rect`.
pub fn paint_redo(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.12);
    // Arrow head pointing right at top-right
    let tip = pt(rect, 0.80, 0.38);
    painter.line_segment([tip, pt(rect, 0.60, 0.20)], stroke);
    painter.line_segment([tip, pt(rect, 0.60, 0.56)], stroke);

    // Curved shaft arching left and down
    let path = vec![
        tip,
        pt(rect, 0.44, 0.38),
        pt(rect, 0.26, 0.45),
        pt(rect, 0.20, 0.60),
        pt(rect, 0.28, 0.74),
        pt(rect, 0.46, 0.79),
        pt(rect, 0.66, 0.79),
    ];
    painter.add(Shape::line(path, stroke));
}

/// Paints a magnifying glass search icon inside `rect`.
pub fn paint_search(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.12);
    let lens_center = pt(rect, 0.43, 0.43);
    let r = rect.width().min(rect.height()) * 0.26;
    painter.circle_stroke(lens_center, r, stroke);

    let dir = Vec2::splat(std::f32::consts::FRAC_1_SQRT_2);
    let handle_start = lens_center + dir * r;
    let handle_end = pt(rect, 0.84, 0.84);
    painter.line_segment([handle_start, handle_end], stroke);
}

/// Paints an external-window / pop-out icon (open box + diagonal top-right arrow).
pub fn paint_external_window(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    // Open box on bottom-left
    let box_pts = vec![
        pt(rect, 0.48, 0.24),
        pt(rect, 0.20, 0.24),
        pt(rect, 0.20, 0.80),
        pt(rect, 0.76, 0.80),
        pt(rect, 0.76, 0.52),
    ];
    painter.add(Shape::line(box_pts, stroke));

    // Diagonal arrow pointing out to top-right
    let corner = pt(rect, 0.82, 0.18);
    painter.line_segment([pt(rect, 0.48, 0.52), corner], stroke);
    painter.line_segment([pt(rect, 0.58, 0.18), corner], stroke);
    painter.line_segment([pt(rect, 0.82, 0.42), corner], stroke);
}

/// Paints a filled 5-point star marker (tessellated from convex polygons so it renders cleanly at any size).
pub fn paint_star_dot(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let outer_r = rect.width().min(rect.height()) * 0.42;
    let inner_r = outer_r * 0.44;
    let start_angle = -std::f32::consts::FRAC_PI_2;

    let mut inner_pts = Vec::with_capacity(5);
    let mut outer_pts = Vec::with_capacity(5);
    for i in 0..5 {
        let a_outer = start_angle + (i as f32) * (TAU / 5.0);
        let a_inner = a_outer + (TAU / 10.0);
        outer_pts.push(Pos2::new(
            c.x + a_outer.cos() * outer_r,
            c.y + a_outer.sin() * outer_r,
        ));
        inner_pts.push(Pos2::new(
            c.x + a_inner.cos() * inner_r,
            c.y + a_inner.sin() * inner_r,
        ));
    }

    // Center convex pentagon
    painter.add(Shape::convex_polygon(inner_pts.clone(), color, Stroke::NONE));

    // Five outer convex triangles
    for i in 0..5 {
        let prev_inner = inner_pts[(i + 4) % 5];
        let next_inner = inner_pts[i];
        painter.add(Shape::convex_polygon(
            vec![prev_inner, outer_pts[i], next_inner],
            color,
            Stroke::NONE,
        ));
    }
}

/// Paints a crisp plus (`+`) icon centered inside `rect`.
pub fn paint_plus(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.13);
    painter.line_segment([pt(rect, 0.50, 0.20), pt(rect, 0.50, 0.80)], stroke);
    painter.line_segment([pt(rect, 0.20, 0.50), pt(rect, 0.80, 0.50)], stroke);
}

/// Paints a crisp diagonal close (`×`) icon centered inside `rect`.
pub fn paint_close_x(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.13);
    painter.line_segment([pt(rect, 0.24, 0.24), pt(rect, 0.76, 0.76)], stroke);
    painter.line_segment([pt(rect, 0.76, 0.24), pt(rect, 0.24, 0.76)], stroke);
}

/// Paints a crisp Blender-style selection arrow cursor inside `rect`.
pub fn paint_cursor_select(painter: &Painter, rect: Rect, color: Color32) {
    // Arrow head (two convex triangles to remain strictly convex for egui's polygon tessellator)
    let tip = pt(rect, 0.24, 0.14);
    let left_wing = pt(rect, 0.24, 0.78);
    let notch = pt(rect, 0.44, 0.59);
    let right_wing = pt(rect, 0.76, 0.56);
    painter.add(Shape::convex_polygon(
        vec![tip, left_wing, notch],
        color,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![tip, notch, right_wing],
        color,
        Stroke::NONE,
    ));
    // Crisp tail shaft
    let shaft_stroke = icon_stroke(rect, color, 0.12);
    painter.line_segment([notch, pt(rect, 0.62, 0.86)], shaft_stroke);
}

/// Paints a 4-way translate / move arrows icon centered inside `rect`.
pub fn paint_move_arrows(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    let c = rect.center();
    let top = pt(rect, 0.50, 0.14);
    let bot = pt(rect, 0.50, 0.86);
    let left = pt(rect, 0.14, 0.50);
    let right = pt(rect, 0.86, 0.50);
    painter.line_segment([top, bot], stroke);
    painter.line_segment([left, right], stroke);

    // 4 crisp triangular arrowheads
    let head = rect.width().min(rect.height()) * 0.14;
    let wing = head * 0.78;
    painter.add(Shape::convex_polygon(
        vec![
            top,
            Pos2::new(top.x - wing, top.y + head),
            Pos2::new(top.x + wing, top.y + head),
        ],
        color,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            bot,
            Pos2::new(bot.x + wing, bot.y - head),
            Pos2::new(bot.x - wing, bot.y - head),
        ],
        color,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            left,
            Pos2::new(left.x + head, left.y + wing),
            Pos2::new(left.x + head, left.y - wing),
        ],
        color,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        vec![
            right,
            Pos2::new(right.x - head, right.y - wing),
            Pos2::new(right.x - head, right.y + wing),
        ],
        color,
        Stroke::NONE,
    ));
    painter.circle_filled(c, (head * 0.45).max(1.2), color);
}

/// Paints a circular rotation arc with a directional arrowhead centered inside `rect`.
pub fn paint_rotate_rings(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.12);
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;

    const SEGS: usize = 16;
    let start_a = -std::f32::consts::FRAC_PI_4;
    let sweep = TAU * 0.76;
    let mut arc = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let a = start_a + (i as f32 / SEGS as f32) * sweep;
        arc.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
    }
    painter.add(Shape::line(arc, stroke));

    // Arrowhead at the start of the arc (clockwise tangent)
    let tip_a = start_a - 0.12;
    let tip = Pos2::new(c.x + tip_a.cos() * r, c.y + tip_a.sin() * r);
    let head = rect.width().min(rect.height()) * 0.18;
    let radial = Vec2::new(tip_a.cos(), tip_a.sin());
    let tangent = Vec2::new(tip_a.sin(), -tip_a.cos());
    painter.add(Shape::convex_polygon(
        vec![
            tip + tangent * (head * 0.55),
            tip - tangent * (head * 0.50) + radial * (head * 0.65),
            tip - tangent * (head * 0.50) - radial * (head * 0.65),
        ],
        color,
        Stroke::NONE,
    ));
    painter.circle_filled(c, (r * 0.22).max(1.2), color);
}

/// Paints a corner scale square with diagonal expansion arrow inside `rect`.
pub fn paint_scale_box(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    // Outer dashed/corner box frame
    let outer = Rect::from_min_max(pt(rect, 0.16, 0.16), pt(rect, 0.84, 0.84));
    let inner = Rect::from_min_max(pt(rect, 0.16, 0.48), pt(rect, 0.52, 0.84));

    // Faint outer guides on top and right
    let faint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150);
    let faint_stroke = Stroke::new(stroke.width * 0.85, faint);
    painter.line_segment([outer.left_top(), outer.right_top()], faint_stroke);
    painter.line_segment([outer.right_top(), outer.right_bottom()], faint_stroke);
    painter.line_segment([outer.left_top(), inner.left_top()], faint_stroke);
    painter.line_segment([inner.right_bottom(), outer.right_bottom()], faint_stroke);

    // Solid bottom-left source box
    painter.rect_filled(inner, CornerRadius::same(1), color);

    // Diagonal outward arrow toward top-right corner
    let tip = pt(rect, 0.82, 0.18);
    let from = pt(rect, 0.50, 0.50);
    painter.line_segment([from, tip], stroke);
    painter.line_segment([tip, pt(rect, 0.60, 0.18)], stroke);
    painter.line_segment([tip, pt(rect, 0.82, 0.40)], stroke);
}

/// Paints a 3D extruded face block with an upward/outward extrude arrow inside `rect`.
pub fn paint_extrude(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    let faint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 155);
    let faint_stroke = Stroke::new(stroke.width * 0.9, faint);

    // Lower base slab
    let base = Rect::from_min_max(pt(rect, 0.16, 0.56), pt(rect, 0.84, 0.86));
    painter.rect_stroke(base, CornerRadius::same(1), faint_stroke, egui::StrokeKind::Inside);

    // Extruded highlighted top face
    let top_face = Rect::from_min_max(pt(rect, 0.22, 0.34), pt(rect, 0.78, 0.52));
    painter.rect_filled(top_face, CornerRadius::same(1), color);

    // Outward vertical extrude arrow above face
    let tip = pt(rect, 0.50, 0.10);
    let stem_bot = pt(rect, 0.50, 0.34);
    painter.line_segment([stem_bot, tip], stroke);
    painter.line_segment([tip, pt(rect, 0.34, 0.24)], stroke);
    painter.line_segment([tip, pt(rect, 0.66, 0.24)], stroke);
}

/// Paints a wall/line tool segment with vertical height ticks and square endpoints inside `rect`.
pub fn paint_wall_line(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    let a_bot = pt(rect, 0.18, 0.78);
    let b_bot = pt(rect, 0.82, 0.50);
    let a_top = pt(rect, 0.18, 0.44);
    let b_top = pt(rect, 0.82, 0.18);

    // Extruded wall ribbon outline + mid vertical post
    painter.line_segment([a_bot, b_bot], stroke);
    painter.line_segment([a_top, b_top], stroke);
    painter.line_segment([a_bot, a_top], stroke);
    painter.line_segment([b_bot, b_top], stroke);
    let mid_bot = Pos2::new((a_bot.x + b_bot.x) * 0.5, (a_bot.y + b_bot.y) * 0.5);
    let mid_top = Pos2::new((a_top.x + b_top.x) * 0.5, (a_top.y + b_top.y) * 0.5);
    let faint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150);
    painter.line_segment([mid_bot, mid_top], Stroke::new(stroke.width * 0.85, faint));

    // Endpoint node squares
    let node_sz = Vec2::splat((rect.width().min(rect.height()) * 0.16).max(2.5));
    painter.rect_filled(Rect::from_center_size(a_bot, node_sz), CornerRadius::same(1), color);
    painter.rect_filled(Rect::from_center_size(b_bot, node_sz), CornerRadius::same(1), color);
}

/// Paints a blueprint wireframe schematic cube with internal grid lines inside `rect`.
pub fn paint_schematic(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.10);
    let faint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 145);
    let grid_stroke = Stroke::new((stroke.width * 0.8).max(1.0), faint);

    // Isometric hexagon cube corners
    let top = pt(rect, 0.50, 0.12);
    let tr = pt(rect, 0.84, 0.30);
    let br = pt(rect, 0.84, 0.70);
    let bot = pt(rect, 0.50, 0.88);
    let bl = pt(rect, 0.16, 0.70);
    let tl = pt(rect, 0.16, 0.30);
    let center = pt(rect, 0.50, 0.50);

    painter.add(Shape::closed_line(vec![top, tr, br, bot, bl, tl], stroke));
    painter.line_segment([tl, center], stroke);
    painter.line_segment([tr, center], stroke);
    painter.line_segment([center, bot], stroke);

    // Blueprint grid subdivision lines across faces
    let mid_top_tl = top.lerp(tl, 0.5);
    let mid_tr_c = tr.lerp(center, 0.5);
    let mid_top_tr = top.lerp(tr, 0.5);
    let mid_tl_c = tl.lerp(center, 0.5);
    painter.line_segment([mid_top_tl, mid_tr_c], grid_stroke);
    painter.line_segment([mid_top_tr, mid_tl_c], grid_stroke);
    painter.line_segment([tl.lerp(bl, 0.5), center.lerp(bot, 0.5)], grid_stroke);
    painter.line_segment([tr.lerp(br, 0.5), center.lerp(bot, 0.5)], grid_stroke);
}

/// Paints a dashed trigger-volume perimeter box with a central trigger spark/play marker inside `rect`.
pub fn paint_trigger_volume(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    // Dashed box perimeter (corner brackets)
    let lo = 0.16f32;
    let hi = 0.84f32;
    let seg = 0.20f32;
    // Top-left
    painter.line_segment([pt(rect, lo, lo), pt(rect, lo + seg, lo)], stroke);
    painter.line_segment([pt(rect, lo, lo), pt(rect, lo, lo + seg)], stroke);
    // Top-right
    painter.line_segment([pt(rect, hi, lo), pt(rect, hi - seg, lo)], stroke);
    painter.line_segment([pt(rect, hi, lo), pt(rect, hi, lo + seg)], stroke);
    // Bottom-right
    painter.line_segment([pt(rect, hi, hi), pt(rect, hi - seg, hi)], stroke);
    painter.line_segment([pt(rect, hi, hi), pt(rect, hi, hi - seg)], stroke);
    // Bottom-left
    painter.line_segment([pt(rect, lo, hi), pt(rect, lo + seg, hi)], stroke);
    painter.line_segment([pt(rect, lo, hi), pt(rect, lo, hi - seg)], stroke);

    // Central trigger play/lightning marker
    painter.add(Shape::convex_polygon(
        vec![
            pt(rect, 0.42, 0.34),
            pt(rect, 0.66, 0.50),
            pt(rect, 0.42, 0.66),
        ],
        color,
        Stroke::NONE,
    ));
}

/// Paints a vertical symmetry axis with mirrored left (filled) and right (outlined) triangles inside `rect`.
pub fn paint_mirror(painter: &Painter, rect: Rect, color: Color32) {
    let stroke = icon_stroke(rect, color, 0.11);
    // Dashed vertical symmetry center axis
    for &(y0, y1) in &[(0.12f32, 0.30), (0.40, 0.60), (0.70, 0.88)] {
        painter.line_segment([pt(rect, 0.50, y0), pt(rect, 0.50, y1)], stroke);
    }

    // Left filled triangle
    painter.add(Shape::convex_polygon(
        vec![
            pt(rect, 0.40, 0.24),
            pt(rect, 0.40, 0.76),
            pt(rect, 0.14, 0.50),
        ],
        color,
        Stroke::NONE,
    ));

    // Right mirrored stroked triangle
    painter.add(Shape::closed_line(
        vec![
            pt(rect, 0.60, 0.24),
            pt(rect, 0.86, 0.50),
            pt(rect, 0.60, 0.76),
        ],
        stroke,
    ));
}
