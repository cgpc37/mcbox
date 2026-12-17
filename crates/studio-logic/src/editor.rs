//! Polished `egui 0.38` visual node-graph editor widget and side-panel inspector.
//!
//! Features:
//! - Scalable dotted grid, MMB/RMB/Space+LMB panning, cursor-anchored wheel zoom (`0.3x..2.5x`)
//! - Category-colored rounded node cards with inline-editable fields & live execution glow
//! - Typed colored port circles & cubic Bézier wires (click midpoint or Alt+click to delete)
//! - Drag-to-connect with type checking and automatic input link replacement
//! - Right-click searchable node palette grouped by category
//! - Box selection, `Ctrl+D` duplicate, `Delete` remove, `F`/`Home` frame all, and minimap

use crate::graph::{
    ANIM_WINDOW_KINDS, CompareOp, Diagnostic, DiagnosticSeverity, MathOperator, NodeCategory,
    NodeGraph, NodeId, NodeKind, NodeSchema, PortKind, Value,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Order, PointerButton, Pos2, Rect, RichText,
    Sense, Shape, Stroke, StrokeKind, TextStyle, Ui, UiBuilder, Vec2,
};
use std::collections::{BTreeMap, BTreeSet};
use studio_ui_kit::icons::{paint_close_x, paint_search};
use studio_ui_kit::tokens::{
    ACCENT_GREEN, ACCENT_GREEN_BRIGHT, ACCENT_GREEN_FILL, ACCENT_GREEN_SOLID_BG, AMBER, BG_PANEL,
    BG_SURFACE, BG_VOID, BORDER_STRONG, BORDER_SUBTLE, CHIP_RADIUS_U8, CORNER_RADIUS_U8,
    DANGER_RED, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use studio_ui_kit::widgets::{
    ButtonRole, PillTone, empty_state_card, icon_button, overlay_pill_frame, status_pill,
    styled_button,
};

const MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 2.5;
/// Crisp default canvas zoom (`72%`) so node titles, ports, and inline widgets stay readable.
pub const DEFAULT_ZOOM: f32 = 0.72;
/// Minimum zoom allowed during the initial auto-frame on first open so text never shrinks below legible scale.
const INITIAL_FRAME_MIN_ZOOM: f32 = 0.62;
const HEADER_H: f32 = 26.0;
const PORT_ROW_H: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PortSide {
    Input,
    Output,
}

#[derive(Clone, Copy, Debug)]
struct PendingConnection {
    node_id: NodeId,
    port_idx: usize,
    side: PortSide,
    kind: PortKind,
}

#[derive(Clone, Copy, Debug, Default)]
enum DragMode {
    #[default]
    None,
    Panning,
    DraggingNodes,
    BoxSelect {
        start: Pos2,
    },
    Connecting(PendingConnection),
    MinimapPan,
}

/// Persistent UI interaction & camera state for [`node_editor`].
#[derive(Clone, Debug)]
pub struct NodeEditorState {
    /// Canvas pan offset in screen pixels relative to `canvas_rect.min`.
    pub pan: Vec2,
    /// Zoom factor in `[0.3, 2.5]`.
    pub zoom: f32,
    /// Multi-selection set of node IDs.
    pub selection: BTreeSet<NodeId>,
    /// Primary selected node (suitable for [`node_inspector`]).
    pub primary_selected: Option<NodeId>,
    /// Show the bottom-right navigation minimap.
    pub show_minimap: bool,
    /// Live filter text inside the right-click node palette.
    pub palette_search: String,

    drag_mode: DragMode,
    rmb_press_origin: Option<Pos2>,
    palette_open: bool,
    palette_screen_pos: Pos2,
    palette_graph_pos: [f32; 2],
    palette_just_opened: bool,
    needs_frame_all: bool,
    has_framed_once: bool,
    node_heights: BTreeMap<NodeId, f32>,
}

impl Default for NodeEditorState {
    fn default() -> Self {
        Self {
            pan: Vec2::new(32.0, 32.0),
            zoom: DEFAULT_ZOOM,
            selection: BTreeSet::new(),
            primary_selected: None,
            show_minimap: true,
            palette_search: String::new(),
            drag_mode: DragMode::None,
            rmb_press_origin: None,
            palette_open: false,
            palette_screen_pos: Pos2::ZERO,
            palette_graph_pos: [0.0, 0.0],
            palette_just_opened: false,
            needs_frame_all: true,
            has_framed_once: false,
            node_heights: BTreeMap::new(),
        }
    }
}

impl NodeEditorState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests that all nodes be framed inside the viewport on the next render pass.
    pub fn request_frame_all(&mut self) {
        self.needs_frame_all = true;
    }

    /// Selects a single node and makes it the primary selection.
    pub fn select_only(&mut self, id: NodeId) {
        self.selection.clear();
        self.selection.insert(id);
        self.primary_selected = Some(id);
    }

    /// Clears the current selection.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.primary_selected = None;
    }

    fn graph_to_screen(&self, canvas_min: Pos2, p: [f32; 2]) -> Pos2 {
        Pos2::new(
            canvas_min.x + self.pan.x + p[0] * self.zoom,
            canvas_min.y + self.pan.y + p[1] * self.zoom,
        )
    }

    fn screen_to_graph(&self, canvas_min: Pos2, p: Pos2) -> [f32; 2] {
        [
            (p.x - canvas_min.x - self.pan.x) / self.zoom,
            (p.y - canvas_min.y - self.pan.y) / self.zoom,
        ]
    }

    fn frame_all(&mut self, graph: &NodeGraph, canvas_rect: Rect, initial: bool) {
        if graph.nodes.is_empty() || canvas_rect.width() < 20.0 || canvas_rect.height() < 20.0 {
            self.pan = Vec2::new(32.0, 32.0);
            self.zoom = DEFAULT_ZOOM;
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for node in &graph.nodes {
            let w = node_width(&node.kind);
            let h = self
                .node_heights
                .get(&node.id)
                .copied()
                .unwrap_or_else(|| estimate_node_height(&node.kind));
            min_x = min_x.min(node.pos[0]);
            min_y = min_y.min(node.pos[1]);
            max_x = max_x.max(node.pos[0] + w);
            max_y = max_y.max(node.pos[1] + h);
        }
        let bounds_w = (max_x - min_x).max(120.0);
        let bounds_h = (max_y - min_y).max(120.0);
        let pad = 40.0;
        let avail_w = (canvas_rect.width() - pad * 2.0).max(60.0);
        let avail_h = (canvas_rect.height() - pad * 2.0).max(60.0);
        let min_zoom = if initial {
            INITIAL_FRAME_MIN_ZOOM
        } else {
            MIN_ZOOM
        };
        let fit_zoom = (avail_w / bounds_w).min(avail_h / bounds_h);
        let zoom = fit_zoom.clamp(min_zoom, 1.15);
        self.zoom = zoom;

        let cx = 0.5 * (min_x + max_x);
        let cy = 0.5 * (min_y + max_y);
        let pan_x = if bounds_w * zoom > avail_w {
            pad - min_x * zoom
        } else {
            canvas_rect.width() * 0.5 - cx * zoom
        };
        let pan_y = if bounds_h * zoom > avail_h {
            (pad + 26.0) - min_y * zoom
        } else {
            canvas_rect.height() * 0.5 - cy * zoom
        };
        self.pan = Vec2::new(pan_x, pan_y);
    }
}

/// Output returned by [`node_editor`] each frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeEditorResponse {
    /// True if the graph was modified (node added/removed/moved/edited, link changed).
    pub changed: bool,
    /// Primary selected node ID, if any.
    pub selected: Option<NodeId>,
}

/// Renders the interactive visual node-graph editor inside `ui`.
///
/// Pass `highlight` (e.g. from [`crate::runtime::GraphRuntime::active_nodes`]) to glow active and
/// recently-executed nodes in real time.
pub fn node_editor(
    ui: &mut Ui,
    graph: &mut NodeGraph,
    state: &mut NodeEditorState,
    highlight: &[NodeId],
) -> NodeEditorResponse {
    let mut changed = false;

    // Prune stale selections for nodes removed externally.
    state
        .selection
        .retain(|id| graph.nodes.iter().any(|n| n.id == *id));
    if let Some(primary) = state.primary_selected
        && !state.selection.contains(&primary)
    {
        state.primary_selected = state.selection.iter().next().copied();
    }

    let avail = ui.available_size().max(Vec2::new(260.0, 180.0));
    let (canvas_rect, canvas_resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
    let canvas_min = canvas_rect.min;

    if state.needs_frame_all {
        let initial = !state.has_framed_once;
        state.frame_all(graph, canvas_rect, initial);
        state.has_framed_once = true;
        state.needs_frame_all = false;
    }

    let painter = ui.painter().with_clip_rect(canvas_rect);

    // 1. Background & scalable dotted grid
    painter.rect_filled(canvas_rect, CornerRadius::same(CHIP_RADIUS_U8), BG_VOID);
    draw_dotted_grid(&painter, canvas_rect, state.pan, state.zoom);

    // Precompute schemas, card rectangles, and diagnostics once for this frame.
    let diagnostics = graph.validate();
    let mut node_diags: BTreeMap<NodeId, Vec<&Diagnostic>> = BTreeMap::new();
    for d in &diagnostics {
        if let Some(nid) = d.node {
            node_diags.entry(nid).or_default().push(d);
        }
    }

    let schemas: BTreeMap<NodeId, NodeSchema> = graph
        .nodes
        .iter()
        .map(|n| (n.id, n.kind.schema()))
        .collect();

    let mut card_rects: BTreeMap<NodeId, Rect> = BTreeMap::new();
    for node in &graph.nodes {
        let w = node_width(&node.kind);
        let h = state
            .node_heights
            .get(&node.id)
            .copied()
            .unwrap_or_else(|| estimate_node_height(&node.kind));
        let top_left = state.graph_to_screen(canvas_min, node.pos);
        card_rects.insert(
            node.id,
            Rect::from_min_size(top_left, Vec2::new(w * state.zoom, h * state.zoom)),
        );
    }

    // Track which ports have active links for filled vs hollow circle styling.
    let mut connected_inputs: BTreeSet<(NodeId, usize)> = BTreeSet::new();
    let mut connected_outputs: BTreeSet<(NodeId, usize)> = BTreeSet::new();
    for link in &graph.links {
        connected_outputs.insert(link.from);
        connected_inputs.insert(link.to);
    }

    let highlight_set: BTreeSet<NodeId> = highlight.iter().copied().collect();

    // Pointer & modifier snapshot (never call `ui.ctx()` inside `ui.input(...)` to avoid RwLock deadlock)
    let wants_kb = ui.ctx().egui_wants_keyboard_input();
    let (
        pointer_pos,
        pointer_delta,
        lmb_pressed,
        lmb_down,
        lmb_released,
        mmb_down,
        rmb_pressed,
        rmb_down,
        rmb_released,
        space_down,
        alt_down,
        shift_down,
        scroll_y,
        zoom_gesture,
    ) = ui.input(|i| {
        (
            i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
            i.pointer.delta(),
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Primary),
            i.pointer.button_released(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Middle),
            i.pointer.button_pressed(PointerButton::Secondary),
            i.pointer.button_down(PointerButton::Secondary),
            i.pointer.button_released(PointerButton::Secondary),
            i.key_down(Key::Space),
            i.modifiers.alt,
            i.modifiers.shift,
            i.smooth_scroll_delta.y,
            i.zoom_delta(),
        )
    });

    let pointer_in_canvas = pointer_pos.is_some_and(|p| canvas_rect.contains(p));
    let minimap_rect = if state.show_minimap && canvas_rect.width() > 360.0 && canvas_rect.height() > 240.0 {
        Some(Rect::from_min_size(
            Pos2::new(canvas_rect.right() - 178.0, canvas_rect.bottom() - 116.0),
            Vec2::new(168.0, 106.0),
        ))
    } else {
        None
    };
    let pointer_in_minimap = pointer_pos
        .zip(minimap_rect)
        .is_some_and(|(p, r)| r.contains(p));

    // Toolbar occupies top-left strip; avoid treating clicks there as canvas clicks.
    let toolbar_rect = Rect::from_min_size(
        canvas_rect.min + Vec2::new(10.0, 10.0),
        Vec2::new(430.0_f32.min((canvas_rect.width() - 20.0).max(160.0)), 34.0),
    );
    let pointer_in_toolbar = pointer_pos.is_some_and(|p| toolbar_rect.contains(p));

    // Centered empty-canvas onboarding card rect when graph has no nodes
    let empty_card_rect = if graph.nodes.is_empty() && !state.palette_open {
        let card_w = 320.0_f32.min((canvas_rect.width() - 32.0).max(180.0));
        let card_h = 140.0;
        let center = Pos2::new(
            canvas_rect.center().x,
            canvas_rect.center().y.max(toolbar_rect.bottom() + card_h * 0.5 + 12.0),
        );
        Some(Rect::from_center_size(center, Vec2::new(card_w, card_h)))
    } else {
        None
    };
    let pointer_in_empty_card = pointer_pos
        .zip(empty_card_rect)
        .is_some_and(|(p, r)| r.contains(p));

    // 2. Wheel zoom around cursor (0.3 - 2.5)
    if pointer_in_canvas && !state.palette_open && !pointer_in_minimap {
        let mut factor = zoom_gesture;
        if scroll_y.abs() > 0.1 {
            factor *= (1.0_f32 + scroll_y * 0.0018).clamp(0.80, 1.25);
        }
        if (factor - 1.0).abs() > 1e-4
            && let Some(cursor) = pointer_pos
        {
            let old_zoom = state.zoom;
            let new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
            let graph_pt = state.screen_to_graph(canvas_min, cursor);
            state.zoom = new_zoom;
            state.pan = Vec2::new(
                cursor.x - canvas_min.x - graph_pt[0] * new_zoom,
                cursor.y - canvas_min.y - graph_pt[1] * new_zoom,
            );
        }
    }

    // 3. Draw wires & detect hover / click-to-delete (midpoint or Alt+click)
    let mut link_to_delete: Option<usize> = None;
    let wire_hit_thresh = (9.0 * state.zoom).clamp(6.0, 14.0);
    let mid_hit_thresh = (11.0 * state.zoom).clamp(8.0, 15.0);

    for (idx, link) in graph.links.iter().enumerate() {
        let (Some(from_rect), Some(to_rect)) =
            (card_rects.get(&link.from.0), card_rects.get(&link.to.0))
        else {
            continue;
        };
        let (Some(from_schema), Some(to_schema)) =
            (schemas.get(&link.from.0), schemas.get(&link.to.0))
        else {
            continue;
        };
        let (Some(from_port), Some(_to_port)) = (
            from_schema.outputs.get(link.from.1),
            to_schema.inputs.get(link.to.1),
        ) else {
            continue;
        };

        let p0 = port_screen_pos(*from_rect, PortSide::Output, link.from.1, state.zoom);
        let p3 = port_screen_pos(*to_rect, PortSide::Input, link.to.1, state.zoom);
        let pts = sample_cubic_bezier(p0, p3, state.zoom);
        let mid = pts[pts.len() / 2];

        let hovered_mid = pointer_pos.is_some_and(|p| p.distance(mid) <= mid_hit_thresh);
        let hovered_curve = pointer_pos.is_some_and(|p| distance_to_polyline(p, &pts) <= wire_hit_thresh);
        let active_wire =
            highlight_set.contains(&link.from.0) && highlight_set.contains(&link.to.0);

        let base_color = from_port.kind.color32();
        let is_exec = from_port.kind == PortKind::Exec;
        let width = if is_exec { 2.8 } else { 2.0 } * state.zoom.clamp(0.55, 1.8);

        let wire_color = if hovered_mid || (hovered_curve && alt_down) {
            DANGER_RED
        } else if active_wire {
            ACCENT_GREEN_BRIGHT
        } else if hovered_curve {
            brighten(base_color, 30)
        } else {
            base_color
        };

        // Subtle dark casing for contrast
        painter.add(Shape::line(
            pts.clone(),
            Stroke::new(width + 2.0, Color32::from_black_alpha(115)),
        ));
        if active_wire {
            painter.add(Shape::line(
                pts.clone(),
                Stroke::new(width + 4.5, ACCENT_GREEN_FILL),
            ));
        }
        painter.add(Shape::line(pts, Stroke::new(width, wire_color)));

        // Midpoint delete pill when hovered (crisp vector X — zero tofu glyphs)
        if !state.palette_open
            && matches!(state.drag_mode, DragMode::None)
            && (hovered_mid || (hovered_curve && alt_down))
        {
            let r = (8.5 * state.zoom).clamp(7.0, 11.0);
            painter.circle_filled(mid, r, DANGER_RED);
            painter.circle_stroke(mid, r, Stroke::new(1.2, Color32::WHITE));
            paint_close_x(
                &painter,
                Rect::from_center_size(mid, Vec2::splat(r * 1.35)),
                Color32::WHITE,
            );
            if lmb_pressed && !pointer_in_toolbar && !pointer_in_minimap {
                link_to_delete = Some(idx);
            }
        }
    }

    if let Some(idx) = link_to_delete {
        graph.remove_link_at(idx);
        changed = true;
    }

    // 4. Hit-test ports before rendering cards (so we can highlight hover & start connections)
    let port_hit_radius = (11.0 * state.zoom).clamp(8.0, 15.0);
    let mut hovered_port: Option<(NodeId, usize, PortSide, PortKind, Pos2)> = None;
    if let Some(cursor) = pointer_pos
        && pointer_in_canvas
        && !state.palette_open
        && !pointer_in_toolbar
        && !pointer_in_minimap
    {
        for node in graph.nodes.iter().rev() {
            let Some(&rect) = card_rects.get(&node.id) else {
                continue;
            };
            let Some(schema) = schemas.get(&node.id) else {
                continue;
            };
            for (idx, p) in schema.inputs.iter().enumerate() {
                let pos = port_screen_pos(rect, PortSide::Input, idx, state.zoom);
                if cursor.distance(pos) <= port_hit_radius {
                    hovered_port = Some((node.id, idx, PortSide::Input, p.kind, pos));
                    break;
                }
            }
            if hovered_port.is_some() {
                break;
            }
            for (idx, p) in schema.outputs.iter().enumerate() {
                let pos = port_screen_pos(rect, PortSide::Output, idx, state.zoom);
                if cursor.distance(pos) <= port_hit_radius {
                    hovered_port = Some((node.id, idx, PortSide::Output, p.kind, pos));
                    break;
                }
            }
            if hovered_port.is_some() {
                break;
            }
        }
    }

    // 5. Render node cards (backdrop, header, ports, inline widgets)
    let mut clicked_header_node: Option<NodeId> = None;
    let mut clicked_card_node: Option<NodeId> = None;
    let mut widget_interacted = false;

    for idx in 0..graph.nodes.len() {
        let node_id = graph.nodes[idx].id;
        let Some(&card_rect) = card_rects.get(&node_id) else {
            continue;
        };
        // Frustum cull offscreen nodes
        if !card_rect.expand(36.0).intersects(canvas_rect) {
            continue;
        }
        let Some(schema) = schemas.get(&node_id) else {
            continue;
        };

        let is_selected = state.selection.contains(&node_id);
        let is_highlighted = highlight_set.contains(&node_id);
        let rounding = CornerRadius::same((7.0 * state.zoom).clamp(3.0, 10.0) as u8);

        // Live execution glow rings
        if is_highlighted {
            for (expand, alpha) in [(9.0, 32), (5.5, 68), (2.5, 135)] {
                painter.rect_stroke(
                    card_rect.expand(expand * state.zoom.clamp(0.5, 1.4)),
                    rounding,
                    Stroke::new(
                        2.5 * state.zoom.clamp(0.6, 1.4),
                        Color32::from_rgba_unmultiplied(96, 232, 132, alpha),
                    ),
                    StrokeKind::Outside,
                );
            }
        }

        // Soft drop shadow
        painter.rect_filled(
            card_rect.translate(Vec2::new(2.5, 3.5) * state.zoom),
            rounding,
            Color32::from_black_alpha(95),
        );

        // Card body
        painter.rect_filled(card_rect, rounding, BG_SURFACE);

        // Header bar
        let header_h = HEADER_H * state.zoom;
        let header_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_rect.width(), header_h));
        let top_r = rounding.nw;
        painter.rect_filled(
            header_rect,
            CornerRadius {
                nw: top_r,
                ne: top_r,
                sw: 0,
                se: 0,
            },
            schema.color32(),
        );

        // Subtle header gloss line
        painter.line_segment(
            [
                Pos2::new(header_rect.left() + 1.0, header_rect.bottom()),
                Pos2::new(header_rect.right() - 1.0, header_rect.bottom()),
            ],
            Stroke::new(1.0, Color32::from_black_alpha(90)),
        );

        // Header vector category dot + title + #id (zero tofu emoji!)
        if state.zoom >= 0.36 {
            let dot_r = (4.0 * state.zoom).clamp(2.5, 5.5);
            let dot_center = Pos2::new(
                header_rect.left() + 10.0 * state.zoom,
                header_rect.center().y,
            );
            painter.circle_filled(
                dot_center,
                dot_r + 1.0,
                Color32::from_black_alpha(110),
            );
            painter.circle_filled(
                dot_center,
                dot_r,
                brighten(schema.color32(), 110),
            );

            let title_x = dot_center.x + dot_r + 6.0 * state.zoom;
            let id_reserve = 36.0 * state.zoom;
            let title_clip = Rect::from_min_max(
                Pos2::new(title_x, header_rect.top()),
                Pos2::new((header_rect.right() - id_reserve).max(title_x), header_rect.bottom()),
            )
            .intersect(canvas_rect);
            let font_sz = (12.0 * state.zoom).clamp(7.5, 18.0);
            painter.with_clip_rect(title_clip).text(
                Pos2::new(title_x, header_rect.center().y),
                Align2::LEFT_CENTER,
                schema.title,
                FontId::proportional(font_sz),
                Color32::WHITE,
            );
            painter.text(
                Pos2::new(
                    header_rect.right() - 8.0 * state.zoom,
                    header_rect.center().y,
                ),
                Align2::RIGHT_CENTER,
                format!("#{node_id}"),
                FontId::monospace((9.5 * state.zoom).clamp(7.0, 14.0)),
                Color32::from_rgba_unmultiplied(255, 255, 255, 185),
            );
        }

        // Active live indicator dot or diagnostic badge in header
        if is_highlighted {
            let dot = Pos2::new(
                header_rect.right() - 32.0 * state.zoom,
                header_rect.center().y,
            );
            painter.circle_filled(dot, 3.8 * state.zoom, ACCENT_GREEN_BRIGHT);
        } else if let Some(ds) = node_diags.get(&node_id) {
            let has_err = ds.iter().any(|d| d.severity == DiagnosticSeverity::Error);
            let badge_col = if has_err { DANGER_RED } else { AMBER };
            let dot = Pos2::new(
                header_rect.right() - 30.0 * state.zoom,
                header_rect.center().y,
            );
            painter.circle_filled(dot, 4.0 * state.zoom, badge_col);
            painter.circle_stroke(dot, 4.0 * state.zoom, Stroke::new(1.0, Color32::BLACK));
        }

        // Ports (left = inputs, right = outputs)
        let pending_conn = match state.drag_mode {
            DragMode::Connecting(c) => Some(c),
            _ => None,
        };
        let port_ctx = PortDrawCtx {
            zoom: state.zoom,
            connected_inputs: &connected_inputs,
            connected_outputs: &connected_outputs,
            hovered_port,
            pending_conn,
        };
        draw_node_ports(&painter, node_id, card_rect, schema, &port_ctx);

        // Inline editable fields inside the card body
        let ports_rows = schema.inputs.len().max(schema.outputs.len());
        let body_top = card_rect.top() + header_h + (ports_rows as f32 * PORT_ROW_H + 8.0) * state.zoom;
        let pad_x = 8.0 * state.zoom;
        let body_rect = Rect::from_min_max(
            Pos2::new(card_rect.left() + pad_x, body_top),
            Pos2::new(
                card_rect.right() - pad_x,
                (card_rect.bottom() - 6.0 * state.zoom).max(body_top + 4.0),
            ),
        );

        if state.zoom >= 0.55 && body_rect.height() > 12.0 {
            let mut node_changed = false;
            let child_ui_id = ui.scope_id().with(("logic_node_body", node_id));
            let resp = ui.scope_builder(
                UiBuilder::new()
                    .id_salt(child_ui_id)
                    .max_rect(body_rect),
                |ui| {
                    ui.set_clip_rect(card_rect.intersect(canvas_rect));
                    scale_ui_style(ui, state.zoom);
                    node_changed = draw_inline_fields(ui, &mut graph.nodes[idx].kind);
                },
            );
            if node_changed {
                changed = true;
            }
            // Measure actual height in graph space so next frame fits tightly with no clipping
            let used_bottom = resp.response.rect.bottom();
            let measured_h = ((used_bottom - card_rect.top()) / state.zoom + 8.0)
                .max(estimate_node_height(&graph.nodes[idx].kind));
            state.node_heights.insert(node_id, measured_h);

            if pointer_pos.is_some_and(|p| body_rect.contains(p)) && lmb_pressed {
                // Allow inline text/drag widgets to take focus without moving the node
                if ui.ctx().egui_wants_pointer_input() || ui.ctx().egui_wants_keyboard_input() {
                    widget_interacted = true;
                }
            }
        } else if state.zoom >= 0.35 && body_rect.height() > 8.0 {
            // Compact summary when zoomed out far
            let summary = compact_node_summary(&graph.nodes[idx].kind);
            if !summary.is_empty() {
                painter.text(
                    Pos2::new(body_rect.left(), body_rect.top() + 4.0 * state.zoom),
                    Align2::LEFT_TOP,
                    summary,
                    FontId::proportional((10.0 * state.zoom).clamp(6.5, 11.0)),
                    Color32::from_rgb(170, 178, 194),
                );
            }
        }

        // Card outer border (green when selected)
        let border_stroke = if is_selected {
            Stroke::new(2.0, ACCENT_GREEN)
        } else {
            Stroke::new(1.0, BORDER_SUBTLE)
        };
        painter.rect_stroke(card_rect, rounding, border_stroke, StrokeKind::Inside);

        // Track card click hit (topmost node wins since we iterate in draw order)
        if let Some(p) = pointer_pos
            && !state.palette_open
            && !pointer_in_toolbar
            && !pointer_in_minimap
            && hovered_port.is_none()
            && link_to_delete.is_none()
        {
            if header_rect.contains(p) {
                clicked_header_node = Some(node_id);
                clicked_card_node = Some(node_id);
            } else if card_rect.contains(p) {
                clicked_card_node = Some(node_id);
            }
        }
    }

    // 6. Pointer & drag state machine
    // 6a. RMB pan vs RMB context palette
    if rmb_pressed && pointer_in_canvas && !pointer_in_minimap && !pointer_in_toolbar {
        state.rmb_press_origin = pointer_pos;
        if state.palette_open {
            state.palette_open = false;
        }
    }
    if rmb_down
        && let (Some(orig), Some(cur)) = (state.rmb_press_origin, pointer_pos)
        && cur.distance(orig) > 4.0
    {
        state.drag_mode = DragMode::Panning;
    }
    if rmb_released {
        if let (Some(orig), Some(cur)) = (state.rmb_press_origin, pointer_pos)
            && cur.distance(orig) <= 4.0
            && pointer_in_canvas
            && !pointer_in_minimap
        {
            // Open searchable right-click node palette at cursor
            state.palette_open = true;
            state.palette_screen_pos = cur;
            state.palette_graph_pos = state.screen_to_graph(canvas_min, cur);
            state.palette_search.clear();
            state.palette_just_opened = true;
        }
        state.rmb_press_origin = None;
        if matches!(state.drag_mode, DragMode::Panning) {
            state.drag_mode = DragMode::None;
        }
    }

    // 6b. Middle-mouse pan
    if mmb_down && pointer_in_canvas && !state.palette_open {
        state.pan += pointer_delta;
    }

    // 6c. Left-mouse press transitions
    if lmb_pressed
        && pointer_in_canvas
        && !pointer_in_toolbar
        && !pointer_in_empty_card
        && link_to_delete.is_none()
    {
        if state.palette_open {
            // Handled below if click is outside palette area
        } else if pointer_in_minimap {
            state.drag_mode = DragMode::MinimapPan;
        } else if space_down {
            state.drag_mode = DragMode::Panning;
        } else if let Some((nid, pidx, side, kind, _)) = hovered_port {
            state.drag_mode = DragMode::Connecting(PendingConnection {
                node_id: nid,
                port_idx: pidx,
                side,
                kind,
            });
        } else if let Some(nid) = clicked_header_node {
            if shift_down {
                if !state.selection.insert(nid) {
                    state.selection.remove(&nid);
                }
                state.primary_selected = state.selection.iter().next_back().copied();
            } else {
                if !state.selection.contains(&nid) {
                    state.select_only(nid);
                } else {
                    state.primary_selected = Some(nid);
                }
            }
            state.drag_mode = DragMode::DraggingNodes;
        } else if let Some(nid) = clicked_card_node {
            if shift_down {
                state.selection.insert(nid);
                state.primary_selected = Some(nid);
            } else if !state.selection.contains(&nid) {
                state.select_only(nid);
            } else {
                state.primary_selected = Some(nid);
            }
            if !widget_interacted {
                state.drag_mode = DragMode::DraggingNodes;
            }
        } else if let Some(p) = pointer_pos {
            if !shift_down {
                state.clear_selection();
            }
            state.drag_mode = DragMode::BoxSelect { start: p };
        }
    }

    // 6d. Active drag updates
    match state.drag_mode {
        DragMode::Panning => {
            if lmb_down || rmb_down {
                state.pan += pointer_delta;
            } else {
                state.drag_mode = DragMode::None;
            }
        }
        DragMode::DraggingNodes => {
            if lmb_down && !widget_interacted {
                let d = pointer_delta / state.zoom;
                if d.length_sq() > 1e-6 {
                    for node in &mut graph.nodes {
                        if state.selection.contains(&node.id) {
                            node.pos[0] += d.x;
                            node.pos[1] += d.y;
                        }
                    }
                    changed = true;
                }
            }
            if lmb_released {
                state.drag_mode = DragMode::None;
            }
        }
        DragMode::BoxSelect { start } => {
            if let Some(cur) = pointer_pos {
                let sel_rect = Rect::from_two_pos(start, cur);
                painter.rect_filled(
                    sel_rect,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(91, 194, 54, 34),
                );
                painter.rect_stroke(
                    sel_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.2, ACCENT_GREEN),
                    StrokeKind::Inside,
                );
                if lmb_released {
                    for (nid, rect) in &card_rects {
                        if rect.intersects(sel_rect) {
                            state.selection.insert(*nid);
                            state.primary_selected = Some(*nid);
                        }
                    }
                    state.drag_mode = DragMode::None;
                }
            } else if lmb_released {
                state.drag_mode = DragMode::None;
            }
        }
        DragMode::Connecting(conn) => {
            if let (Some(card), Some(cursor)) = (card_rects.get(&conn.node_id), pointer_pos) {
                let origin = port_screen_pos(*card, conn.side, conn.port_idx, state.zoom);
                let (p0, p3) = match conn.side {
                    PortSide::Output => (origin, cursor),
                    PortSide::Input => (cursor, origin),
                };
                let pts = sample_cubic_bezier(p0, p3, state.zoom);
                painter.add(Shape::line(
                    pts,
                    Stroke::new(2.5 * state.zoom.clamp(0.6, 1.6), conn.kind.color32()),
                ));
            }
            if lmb_released {
                if let Some((target_nid, target_pidx, target_side, _, _)) = hovered_port
                    && target_side != conn.side
                {
                    let res = match conn.side {
                        PortSide::Output => {
                            graph.connect((conn.node_id, conn.port_idx), (target_nid, target_pidx))
                        }
                        PortSide::Input => {
                            graph.connect((target_nid, target_pidx), (conn.node_id, conn.port_idx))
                        }
                    };
                    if res.is_ok() {
                        changed = true;
                    }
                }
                state.drag_mode = DragMode::None;
            }
        }
        DragMode::MinimapPan => {
            if lmb_released {
                state.drag_mode = DragMode::None;
            }
        }
        DragMode::None => {}
    }

    // 7. Keyboard shortcuts (Delete, Ctrl+D, Frame All F/Home)
    if !wants_kb && !state.palette_open && (pointer_in_canvas || canvas_resp.has_focus()) {
        let (delete_pressed, dup_pressed, frame_pressed) = ui.input(|i| {
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.modifiers.command && i.key_pressed(Key::D),
                i.key_pressed(Key::F) || i.key_pressed(Key::Home),
            )
        });

        if delete_pressed && !state.selection.is_empty() {
            let to_remove: Vec<NodeId> = state.selection.iter().copied().collect();
            for nid in to_remove {
                graph.remove_node(nid);
                state.node_heights.remove(&nid);
            }
            state.clear_selection();
            changed = true;
        } else if dup_pressed && !state.selection.is_empty() {
            let ids: Vec<NodeId> = state.selection.iter().copied().collect();
            let created = graph.duplicate_nodes(&ids, [36.0, 36.0]);
            state.selection = created.iter().copied().collect();
            state.primary_selected = created.last().copied();
            changed = true;
        } else if frame_pressed {
            state.frame_all(graph, canvas_rect, false);
        }
    }

    // 8. Floating top-left canvas toolbar & validation pill
    draw_canvas_toolbar(
        ui,
        canvas_rect,
        toolbar_rect,
        graph,
        state,
        &diagnostics,
    );

    // 8b. Guided empty-canvas state with 1-click "+ Add On Start Node" CTA
    if let Some(empty_rect) = empty_card_rect {
        let mut add_on_start = false;
        ui.scope_builder(
            UiBuilder::new()
                .id_salt(ui.scope_id().with("logic_empty_state_card"))
                .max_rect(empty_rect),
            |ui| {
                add_on_start = empty_state_card(
                    ui,
                    "Empty Logic Graph",
                    "Connect Events, Conditions, and Actions to drive quests, NPCs, cutscenes, and triggers. Right-click anywhere or start with an On Start node.",
                    Some("+ Add On Start Node"),
                );
            },
        );
        if add_on_start {
            let center_graph = state.screen_to_graph(canvas_min, canvas_rect.center());
            let nid = graph.add_node(
                [center_graph[0] - 105.0, center_graph[1] - 32.0],
                NodeKind::OnStart,
            );
            state.select_only(nid);
            changed = true;
        }
    }

    // 9. Bottom-right minimap (with interactive click-pan)
    if let Some(mrect) = minimap_rect {
        let drag_pos = (lmb_down && matches!(state.drag_mode, DragMode::MinimapPan))
            .then_some(pointer_pos)
            .flatten();
        draw_minimap(
            &painter,
            mrect,
            canvas_rect,
            graph,
            state,
            &highlight_set,
            drag_pos,
        );
    }

    // 10. Right-click searchable node palette popup
    if state.palette_open
        && draw_node_palette(ui, canvas_rect, graph, state)
    {
        changed = true;
    }

    NodeEditorResponse {
        changed,
        selected: state.primary_selected,
    }
}

/// Side-panel inspector for editing all properties, comments, and links of a single node.
/// Returns `true` if the graph was modified.
pub fn node_inspector(ui: &mut Ui, graph: &mut NodeGraph, node_id: NodeId) -> bool {
    let Some(node_idx) = graph.nodes.iter().position(|n| n.id == node_id) else {
        empty_state_card(
            ui,
            "No Node Selected",
            "Click any node on the canvas to inspect its parameters, connections, and diagnostics.",
            None,
        );
        return false;
    };

    let mut changed = false;
    let schema = graph.nodes[node_idx].kind.schema();
    let mut delete_node = false;

    ui.horizontal(|ui| {
        let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
        ui.painter()
            .circle_filled(dot_rect.center(), 5.0, schema.color32());
        ui.label(
            RichText::new(format!("{}  #{node_id}", schema.title))
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if styled_button(ui, "Delete", ButtonRole::Danger).clicked() {
                delete_node = true;
            }
        });
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Category:").small().color(TEXT_MUTED));
        status_pill(ui, schema.category.label(), PillTone::Neutral);
    });
    ui.separator();

    // Position
    ui.horizontal(|ui| {
        ui.label("Pos:");
        if ui
            .add(egui::DragValue::new(&mut graph.nodes[node_idx].pos[0]).prefix("X ").speed(1.0))
            .changed()
        {
            changed = true;
        }
        if ui
            .add(egui::DragValue::new(&mut graph.nodes[node_idx].pos[1]).prefix("Y ").speed(1.0))
            .changed()
        {
            changed = true;
        }
    });

    // Comment
    ui.label(RichText::new("Comment").small().weak());
    if ui
        .add(
            egui::TextEdit::singleline(&mut graph.nodes[node_idx].comment)
                .hint_text("Optional note...")
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        changed = true;
    }
    ui.separator();

    // Detailed parameter editing
    ui.strong("Parameters");
    ui.add_space(2.0);
    if draw_inspector_fields(ui, &mut graph.nodes[node_idx].kind) {
        changed = true;
    }

    // Connections list with quick disconnect
    let touching: Vec<(usize, String)> = graph
        .links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.from.0 == node_id || l.to.0 == node_id)
        .map(|(i, l)| {
            let label = if l.from.0 == node_id {
                format!("Out[{}] -> #{} In[{}]", l.from.1, l.to.0, l.to.1)
            } else {
                format!("#{} Out[{}] -> In[{}]", l.from.0, l.from.1, l.to.1)
            };
            (i, label)
        })
        .collect();

    if !touching.is_empty() {
        ui.separator();
        ui.strong("Connections");
        let mut remove_idx = None;
        for (i, label) in touching {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(label)
                        .monospace()
                        .small()
                        .color(TEXT_SECONDARY),
                );
                if icon_button(ui, 18.0, false, true, "Disconnect", paint_close_x).clicked() {
                    remove_idx = Some(i);
                }
            });
        }
        if let Some(i) = remove_idx {
            graph.remove_link_at(i);
            changed = true;
        }
    }

    // Node-specific validation diagnostics
    let diags: Vec<Diagnostic> = graph
        .validate()
        .into_iter()
        .filter(|d| d.node == Some(node_id))
        .collect();
    if !diags.is_empty() {
        ui.separator();
        ui.strong("Diagnostics");
        for d in diags {
            let col = match d.severity {
                DiagnosticSeverity::Error => DANGER_RED,
                DiagnosticSeverity::Warning => AMBER,
            };
            ui.horizontal(|ui| {
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 3.2, col);
                ui.label(RichText::new(&d.message).small().color(col));
            });
        }
    }

    if delete_node {
        graph.remove_node(node_id);
        changed = true;
    }

    changed
}

// ── Layout & Geometry Helpers ────────────────────────────────────────────────

fn node_width(kind: &NodeKind) -> f32 {
    match kind {
        NodeKind::Dialogue { .. }
        | NodeKind::Choice { .. }
        | NodeKind::MoveNpc { .. }
        | NodeKind::PlaceBlock { .. }
        | NodeKind::SetBlock { .. }
        | NodeKind::PasteSchematic { .. }
        | NodeKind::SummonEntity { .. }
        | NodeKind::SpawnPrefab { .. }
        | NodeKind::AdvanceObjective { .. }
        | NodeKind::ModifyStat { .. }
        | NodeKind::RunMcCommand { .. }
        | NodeKind::RunRhaiScript { .. }
        | NodeKind::ShowSubtitle { .. }
        | NodeKind::ShowTitleCard { .. }
        | NodeKind::WorldSpeechBubble { .. }
        | NodeKind::SetObjective { .. } => 248.0,
        NodeKind::CompareVar { .. }
        | NodeKind::SetVar { .. }
        | NodeKind::MathOp { .. }
        | NodeKind::OnQuestUpdated { .. }
        | NodeKind::LoadScene { .. }
        | NodeKind::SetPostFx { .. }
        | NodeKind::NpcFollow { .. }
        | NodeKind::SetPlayerMode { .. }
        | NodeKind::SetGamerule { .. }
        | NodeKind::SetVanillaHudVisible { .. }
        | NodeKind::PlayAnimation { .. }
        | NodeKind::TriggerAction { .. }
        | NodeKind::SetMoveset { .. }
        | NodeKind::OnAnimNotify { .. }
        | NodeKind::IsInAnimWindow { .. } => 232.0,
        _ => 210.0,
    }
}

fn estimate_node_height(kind: &NodeKind) -> f32 {
    let schema = kind.schema();
    let ports_rows = schema.inputs.len().max(schema.outputs.len());
    let ports_h = ports_rows as f32 * PORT_ROW_H + 10.0;
    let body_h = match kind {
        NodeKind::OnStart | NodeKind::OnPlayerRespawned | NodeKind::Branch => 4.0,
        NodeKind::OnTriggerEnter { .. }
        | NodeKind::OnTriggerExit { .. }
        | NodeKind::OnNpcInteract { .. }
        | NodeKind::OnBlockPlaced { .. }
        | NodeKind::OnBlockBreak { .. }
        | NodeKind::OnBlockPlace { .. }
        | NodeKind::OnEntityInteract { .. }
        | NodeKind::OnEntityDamaged { .. }
        | NodeKind::OnEntityDied { .. }
        | NodeKind::OnItemUsed { .. }
        | NodeKind::OnItemPickedUp { .. }
        | NodeKind::OnKeyPressed { .. }
        | NodeKind::OnVarChanged { .. }
        | NodeKind::OnCustomEvent { .. }
        | NodeKind::OnSequencerMarker { .. }
        | NodeKind::OnHitboxHit { .. }
        | NodeKind::GetVar { .. }
        | NodeKind::Wait { .. }
        | NodeKind::RandomChance { .. }
        | NodeKind::PlayCutscene { .. }
        | NodeKind::SwitchCamera { .. }
        | NodeKind::SetTimeOfDay { .. }
        | NodeKind::SetObjective { .. }
        | NodeKind::SetPlayerMode { .. }
        | NodeKind::RunMcCommand { .. }
        | NodeKind::EmitEvent { .. }
        | NodeKind::StartQuest { .. }
        | NodeKind::SaveGame { .. }
        | NodeKind::LoadGame { .. } => 30.0,
        NodeKind::OnTimer { .. }
        | NodeKind::OnQuestUpdated { .. }
        | NodeKind::OnAnimNotify { .. }
        | NodeKind::IsInAnimWindow { .. }
        | NodeKind::HasItem { .. }
        | NodeKind::TriggerAction { .. }
        | NodeKind::SetMoveset { .. }
        | NodeKind::GiveItem { .. }
        | NodeKind::GiveCustomItem { .. }
        | NodeKind::LoadScene { .. }
        | NodeKind::FadeScreen { .. }
        | NodeKind::SetPostFx { .. }
        | NodeKind::NpcFollow { .. }
        | NodeKind::PlaySound { .. }
        | NodeKind::SetGamerule { .. }
        | NodeKind::SetVanillaHudVisible { .. } => 54.0,
        NodeKind::SetVar { .. }
        | NodeKind::PlaceBlock { .. }
        | NodeKind::SetBlock { .. }
        | NodeKind::SpawnPrefab { .. } => 60.0,
        NodeKind::CompareVar { .. }
        | NodeKind::MathOp { .. }
        | NodeKind::ModifyStat { .. }
        | NodeKind::AdvanceObjective { .. }
        | NodeKind::MoveNpc { .. }
        | NodeKind::PlayAnimation { .. }
        | NodeKind::SummonEntity { .. } => 82.0,
        NodeKind::ShowSubtitle { .. } => 72.0,
        NodeKind::ShowTitleCard { .. } => 86.0,
        NodeKind::Dialogue { .. }
        | NodeKind::WorldSpeechBubble { .. }
        | NodeKind::PasteSchematic { .. } => 104.0,
        NodeKind::RunRhaiScript { .. } => 96.0,
        NodeKind::Choice { options, .. } => 56.0 + options.len() as f32 * 26.0,
    };
    HEADER_H + ports_h + body_h
}

fn port_screen_pos(card_rect: Rect, side: PortSide, idx: usize, zoom: f32) -> Pos2 {
    let x = match side {
        PortSide::Input => card_rect.left(),
        PortSide::Output => card_rect.right(),
    };
    let y = card_rect.top() + (HEADER_H + 12.0 + idx as f32 * PORT_ROW_H) * zoom;
    Pos2::new(x, y)
}

fn sample_cubic_bezier(p0: Pos2, p3: Pos2, zoom: f32) -> Vec<Pos2> {
    let ctrl_dx = ((p3.x - p0.x).abs() * 0.5).max(48.0 * zoom);
    let p1 = Pos2::new(p0.x + ctrl_dx, p0.y);
    let p2 = Pos2::new(p3.x - ctrl_dx, p3.y);
    let steps = 24usize;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let inv = 1.0 - t;
        let x = inv * inv * inv * p0.x
            + 3.0 * inv * inv * t * p1.x
            + 3.0 * inv * t * t * p2.x
            + t * t * t * p3.x;
        let y = inv * inv * inv * p0.y
            + 3.0 * inv * inv * t * p1.y
            + 3.0 * inv * t * t * p2.y
            + t * t * t * p3.y;
        pts.push(Pos2::new(x, y));
    }
    pts
}

fn distance_to_polyline(p: Pos2, pts: &[Pos2]) -> f32 {
    let mut best = f32::INFINITY;
    for win in pts.windows(2) {
        let a = win[0];
        let b = win[1];
        let ab = b - a;
        let len_sq = ab.length_sq();
        let t = if len_sq > 1e-6 {
            ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let proj = a + ab * t;
        best = best.min(p.distance(proj));
    }
    best
}

fn brighten(c: Color32, delta: u8) -> Color32 {
    Color32::from_rgb(
        c.r().saturating_add(delta),
        c.g().saturating_add(delta),
        c.b().saturating_add(delta),
    )
}

fn draw_dotted_grid(painter: &egui::Painter, rect: Rect, pan: Vec2, zoom: f32) {
    let mut step = 24.0_f32;
    while step * zoom < 14.0 {
        step *= 2.0;
    }
    while step * zoom > 48.0 {
        step *= 0.5;
    }
    let screen_step = step * zoom;
    let start_gx = ((-pan.x / zoom) / step).floor() as i32 - 1;
    let end_gx = (((rect.width() - pan.x) / zoom) / step).ceil() as i32 + 1;
    let start_gy = ((-pan.y / zoom) / step).floor() as i32 - 1;
    let end_gy = (((rect.height() - pan.y) / zoom) / step).ceil() as i32 + 1;

    // Guard against pathological tiny zoom / huge canvas
    if (end_gx - start_gx) * (end_gy - start_gy) > 12_000 {
        return;
    }

    let minor_col = Color32::from_rgb(44, 48, 58);
    let major_col = Color32::from_rgb(70, 76, 92);

    for gx in start_gx..=end_gx {
        let sx = rect.left() + pan.x + gx as f32 * screen_step;
        if sx < rect.left() - 2.0 || sx > rect.right() + 2.0 {
            continue;
        }
        let major_x = gx.rem_euclid(5) == 0;
        for gy in start_gy..=end_gy {
            let sy = rect.top() + pan.y + gy as f32 * screen_step;
            if sy < rect.top() - 2.0 || sy > rect.bottom() + 2.0 {
                continue;
            }
            let is_major = major_x && gy.rem_euclid(5) == 0;
            painter.circle_filled(
                Pos2::new(sx, sy),
                if is_major { 1.65 } else { 1.05 },
                if is_major { major_col } else { minor_col },
            );
        }
    }
}

struct PortDrawCtx<'a> {
    zoom: f32,
    connected_inputs: &'a BTreeSet<(NodeId, usize)>,
    connected_outputs: &'a BTreeSet<(NodeId, usize)>,
    hovered_port: Option<(NodeId, usize, PortSide, PortKind, Pos2)>,
    pending_conn: Option<PendingConnection>,
}

fn draw_node_ports(
    painter: &egui::Painter,
    node_id: NodeId,
    card_rect: Rect,
    schema: &NodeSchema,
    ctx: &PortDrawCtx<'_>,
) {
    let zoom = ctx.zoom;
    let label_font = FontId::proportional((10.5 * zoom).clamp(7.0, 14.0));
    let label_col = Color32::from_rgb(206, 212, 224);

    for (idx, port) in schema.inputs.iter().enumerate() {
        let pos = port_screen_pos(card_rect, PortSide::Input, idx, zoom);
        let is_hovered = ctx
            .hovered_port
            .is_some_and(|(n, p, s, _, _)| n == node_id && p == idx && s == PortSide::Input);
        let compatible = ctx.pending_conn.map(|c| {
            c.node_id != node_id && c.side == PortSide::Output && c.kind.can_connect_to(port.kind)
        });
        draw_single_port(
            painter,
            pos,
            port.kind,
            zoom,
            ctx.connected_inputs.contains(&(node_id, idx)),
            is_hovered,
            compatible,
        );
        if zoom >= 0.45 {
            painter.text(
                Pos2::new(pos.x + 9.0 * zoom, pos.y),
                Align2::LEFT_CENTER,
                &port.name,
                label_font.clone(),
                label_col,
            );
        }
    }

    for (idx, port) in schema.outputs.iter().enumerate() {
        let pos = port_screen_pos(card_rect, PortSide::Output, idx, zoom);
        let is_hovered = ctx
            .hovered_port
            .is_some_and(|(n, p, s, _, _)| n == node_id && p == idx && s == PortSide::Output);
        let compatible = ctx.pending_conn.map(|c| {
            c.node_id != node_id && c.side == PortSide::Input && port.kind.can_connect_to(c.kind)
        });
        draw_single_port(
            painter,
            pos,
            port.kind,
            zoom,
            ctx.connected_outputs.contains(&(node_id, idx)),
            is_hovered,
            compatible,
        );
        if zoom >= 0.45 {
            // Clip long choice option labels cleanly so they don't collide with input labels
            let display = truncate_label(&port.name, 22);
            painter.text(
                Pos2::new(pos.x - 9.0 * zoom, pos.y),
                Align2::RIGHT_CENTER,
                display,
                label_font.clone(),
                label_col,
            );
        }
    }
}

fn draw_single_port(
    painter: &egui::Painter,
    pos: Pos2,
    kind: PortKind,
    zoom: f32,
    connected: bool,
    hovered: bool,
    compatible: Option<bool>,
) {
    let base_r = if kind == PortKind::Exec { 5.4 } else { 4.6 } * zoom.clamp(0.55, 1.6);
    let r = if hovered || compatible == Some(true) {
        base_r + 1.5
    } else {
        base_r
    };
    let mut color = kind.color32();
    if compatible == Some(false) {
        color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 65);
    }

    if connected {
        painter.circle_filled(pos, r, color);
        painter.circle_stroke(pos, r, Stroke::new(1.2, Color32::from_rgb(16, 18, 22)));
    } else {
        painter.circle_filled(pos, r, Color32::from_rgb(20, 22, 27));
        painter.circle_stroke(pos, r, Stroke::new(1.8 * zoom.clamp(0.6, 1.4), color));
    }

    if hovered || compatible == Some(true) {
        painter.circle_stroke(
            pos,
            r + 2.5,
            Stroke::new(1.3, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
        );
    }
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}

fn scale_ui_style(ui: &mut Ui, zoom: f32) {
    let scale = zoom.clamp(0.65, 1.5);
    let style = ui.style_mut();
    style.spacing.item_spacing = Vec2::new(4.0, 3.0) * scale;
    style.spacing.button_padding = Vec2::new(4.0, 1.5) * scale;
    style.spacing.interact_size.y = 18.0 * scale;
    for (text_style, font_id) in style.text_styles.iter_mut() {
        let base = match text_style {
            TextStyle::Small => 9.5,
            TextStyle::Monospace => 10.5,
            TextStyle::Heading => 13.0,
            _ => 11.0,
        };
        font_id.size = base * scale;
    }
}

fn compact_node_summary(kind: &NodeKind) -> String {
    match kind {
        NodeKind::OnStart | NodeKind::OnPlayerRespawned | NodeKind::Branch => String::new(),
        NodeKind::OnTriggerEnter { zone } => format!("zone: {zone}"),
        NodeKind::OnTriggerExit { zone } => format!("exit: {zone}"),
        NodeKind::OnNpcInteract { npc } => format!("npc: {npc}"),
        NodeKind::OnBlockPlaced { block } => format!("block: {block}"),
        NodeKind::OnBlockBreak { block_filter } => {
            if block_filter.is_empty() {
                "break: *".to_string()
            } else {
                format!("break: {}", truncate_label(block_filter, 18))
            }
        }
        NodeKind::OnBlockPlace { block_filter } => {
            if block_filter.is_empty() {
                "place: *".to_string()
            } else {
                format!("place: {}", truncate_label(block_filter, 18))
            }
        }
        NodeKind::OnEntityInteract { entity_filter } => {
            if entity_filter.is_empty() {
                "entity: *".to_string()
            } else {
                format!("entity: {}", truncate_label(entity_filter, 18))
            }
        }
        NodeKind::OnItemUsed { item } => format!("item: {item}"),
        NodeKind::OnTimer { seconds, repeat } => {
            format!("{seconds:.1}s{}", if *repeat { " (loop)" } else { "" })
        }
        NodeKind::Dialogue { speaker, text, .. } => {
            format!("{speaker}: {}", truncate_label(text, 24))
        }
        NodeKind::Choice { options, .. } => format!("{} options", options.len()),
        NodeKind::GetVar { name } => format!("${name}"),
        NodeKind::SetVar { name, value } => format!("${name} = {}", value.as_text()),
        NodeKind::CompareVar { name, op, value } => {
            format!("${name} {} {}", op.symbol(), value.as_text())
        }
        NodeKind::HasItem { item, count } => format!("{item} x{count}"),
        NodeKind::Wait { seconds } => format!("{seconds:.2}s"),
        NodeKind::PlayCutscene { sequence } => truncate_label(sequence, 24),
        NodeKind::SwitchCamera { camera } => truncate_label(camera, 24),
        NodeKind::MoveNpc { npc, target, .. } => {
            format!("{npc} -> ({:.1},{:.1},{:.1})", target[0], target[1], target[2])
        }
        NodeKind::PlayAnimation {
            actor,
            clip,
            blend_in,
            looping,
        } => format!(
            "{actor}: {} ({blend_in:.2}s{})",
            truncate_label(clip, 14),
            if *looping { " loop" } else { "" }
        ),
        NodeKind::TriggerAction { actor, action } => {
            format!("{actor}: {}", truncate_label(action, 16))
        }
        NodeKind::SetMoveset { actor, moveset } => {
            format!("{actor} -> {}", truncate_label(moveset, 16))
        }
        NodeKind::OnAnimNotify { actor, event_name } => {
            let a = if actor.is_empty() { "*" } else { actor.as_str() };
            let ev = if event_name.is_empty() {
                "*"
            } else {
                event_name.as_str()
            };
            format!("{}: {}", truncate_label(a, 10), truncate_label(ev, 14))
        }
        NodeKind::OnHitboxHit { actor } => {
            if actor.is_empty() {
                "hit: *".to_string()
            } else {
                format!("hit: {}", truncate_label(actor, 18))
            }
        }
        NodeKind::IsInAnimWindow { actor, window_kind } => {
            let a = if actor.is_empty() { "*" } else { actor.as_str() };
            format!("{}: [{window_kind}]", truncate_label(a, 10))
        }
        NodeKind::SetTimeOfDay { time } => format!("time {time:.2}"),
        NodeKind::GiveItem { item, count } => format!("+{count} {item}"),
        NodeKind::PlaceBlock { pos, state } => {
            format!("({},{},{}) {}", pos[0], pos[1], pos[2], truncate_label(state, 14))
        }
        NodeKind::RunRhaiScript { source } => truncate_label(source, 26),
        NodeKind::ShowSubtitle { text, seconds } => {
            format!("\"{}\" ({seconds:.1}s)", truncate_label(text, 18))
        }
        NodeKind::FadeScreen { to_black, seconds } => {
            format!("fade {:.0}% ({seconds:.1}s)", to_black * 100.0)
        }
        NodeKind::SetObjective { text } => format!("Goal: {}", truncate_label(text, 22)),
        NodeKind::SetPostFx { preset, intensity } => {
            format!("{} ({:.0}%)", truncate_label(preset, 16), intensity * 100.0)
        }
        NodeKind::NpcFollow { npc, follow_player } => {
            format!("{npc}: {}", if *follow_player { "follow" } else { "stay" })
        }
        NodeKind::SetPlayerMode { mode } => truncate_label(mode, 22),
        NodeKind::ShowTitleCard { title, seconds, .. } => {
            format!("{} ({seconds:.1}s)", truncate_label(title, 18))
        }
        NodeKind::WorldSpeechBubble { speaker, text, .. } => {
            format!("{speaker}: {}", truncate_label(text, 22))
        }
        NodeKind::PlaySound {
            sound,
            volume,
            pitch,
        } => {
            format!(
                "SFX: {} ({:.0}% · {:.2}x)",
                truncate_label(sound, 15),
                volume * 100.0,
                pitch
            )
        }
        NodeKind::RunMcCommand { command } => format!("/{}", truncate_label(command, 22)),
        NodeKind::SetBlock { pos, block_state } => format!(
            "({},{},{}) {}",
            pos[0],
            pos[1],
            pos[2],
            truncate_label(block_state, 14)
        ),
        NodeKind::PasteSchematic {
            schematic,
            x,
            y,
            z,
            rotation,
            ..
        } => format!(
            "{} @ ({x},{y},{z}) {}°",
            truncate_label(schematic, 14),
            u16::from(*rotation % 4) * 90
        ),
        NodeKind::SummonEntity {
            kind,
            pos,
            custom_name,
        } => {
            let label = if custom_name.is_empty() {
                kind.as_str()
            } else {
                custom_name.as_str()
            };
            format!(
                "{} @ ({:.0},{:.0},{:.0})",
                truncate_label(label, 14),
                pos[0],
                pos[1],
                pos[2]
            )
        }
        NodeKind::SetGamerule { rule, value } => {
            format!("{} = {}", truncate_label(rule, 14), truncate_label(value, 8))
        }
        NodeKind::SetVanillaHudVisible { layer, visible } => format!(
            "HUD {}: {}",
            truncate_label(layer, 12),
            if *visible { "show" } else { "hide" }
        ),
        NodeKind::OnEntityDamaged { entity_filter } => {
            if entity_filter.is_empty() {
                "hurt: *".to_string()
            } else {
                format!("hurt: {}", truncate_label(entity_filter, 18))
            }
        }
        NodeKind::OnEntityDied { entity_filter } => {
            if entity_filter.is_empty() {
                "died: *".to_string()
            } else {
                format!("died: {}", truncate_label(entity_filter, 18))
            }
        }
        NodeKind::OnItemPickedUp { item } => {
            if item.is_empty() {
                "pickup: *".to_string()
            } else {
                format!("pickup: {}", truncate_label(item, 18))
            }
        }
        NodeKind::OnKeyPressed { key } => format!("key: {key}"),
        NodeKind::OnVarChanged { name } => format!("var: ${name}"),
        NodeKind::OnQuestUpdated { quest, stage } => {
            if stage.is_empty() {
                format!("quest: {}", truncate_label(quest, 18))
            } else {
                format!(
                    "{}: {}",
                    truncate_label(quest, 12),
                    truncate_label(stage, 10)
                )
            }
        }
        NodeKind::OnCustomEvent { name } => format!("ev: {}", truncate_label(name, 20)),
        NodeKind::OnSequencerMarker { marker } => format!("marker: {}", truncate_label(marker, 18)),
        NodeKind::EmitEvent { name } => format!("emit: {}", truncate_label(name, 20)),
        NodeKind::ModifyStat {
            target,
            stat,
            delta,
        } => format!(
            "{}.{stat} {:+.1}",
            truncate_label(target, 10),
            delta
        ),
        NodeKind::StartQuest { quest } => format!("start: {}", truncate_label(quest, 18)),
        NodeKind::AdvanceObjective {
            quest,
            objective,
            amount,
        } => format!(
            "{}/{} +{amount}",
            truncate_label(quest, 10),
            truncate_label(objective, 10)
        ),
        NodeKind::SpawnPrefab { prefab, pos } => format!(
            "{} @ ({:.0},{:.0},{:.0})",
            truncate_label(prefab, 14),
            pos[0],
            pos[1],
            pos[2]
        ),
        NodeKind::LoadScene { scene, spawn } => format!(
            "{} @ {}",
            truncate_label(scene, 12),
            truncate_label(spawn, 10)
        ),
        NodeKind::SaveGame { slot } => format!("save slot {slot}"),
        NodeKind::LoadGame { slot } => format!("load slot {slot}"),
        NodeKind::GiveCustomItem { item, count } => format!("+{count} {}", truncate_label(item, 16)),
        NodeKind::RandomChance { p } => format!("{:.0}% chance", p * 100.0),
        NodeKind::MathOp { op, a, b } => format!("{a:.1} {} {b:.1}", op.symbol()),
    }
}

fn draw_inline_fields(ui: &mut Ui, kind: &mut NodeKind) -> bool {
    draw_kind_fields(ui, kind, true)
}

fn draw_inspector_fields(ui: &mut Ui, kind: &mut NodeKind) -> bool {
    draw_kind_fields(ui, kind, false)
}

fn draw_kind_fields(ui: &mut Ui, kind: &mut NodeKind, compact: bool) -> bool {
    let mut changed = false;
    match kind {
        NodeKind::OnStart | NodeKind::OnPlayerRespawned | NodeKind::Branch => {}
        NodeKind::OnTriggerEnter { zone } => {
            changed |= labeled_text(ui, "Zone", zone);
        }
        NodeKind::OnTriggerExit { zone } => {
            changed |= labeled_text(ui, "Zone", zone);
        }
        NodeKind::OnNpcInteract { npc } => {
            changed |= labeled_text(ui, "NPC", npc);
        }
        NodeKind::OnBlockPlaced { block } => {
            changed |= labeled_text(ui, "Block", block);
        }
        NodeKind::OnBlockBreak { block_filter } => {
            changed |= labeled_text(ui, "Block", block_filter);
            if !compact {
                ui.label(
                    RichText::new("Leave empty to match any broken block")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnBlockPlace { block_filter } => {
            changed |= labeled_text(ui, "Block", block_filter);
            if !compact {
                ui.label(
                    RichText::new("Leave empty to match any placed block")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnEntityInteract { entity_filter } => {
            changed |= labeled_text(ui, "Entity", entity_filter);
            if !compact {
                ui.label(
                    RichText::new("Matches entity ID (e.g. minecraft:villager) or custom name; empty = any")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnItemUsed { item } => {
            changed |= labeled_text(ui, "Item", item);
        }
        NodeKind::OnTimer { seconds, repeat } => {
            ui.horizontal(|ui| {
                ui.label("Sec");
                changed |= ui
                    .add(egui::DragValue::new(seconds).speed(0.1).range(0.05..=3600.0))
                    .changed();
                changed |= ui.checkbox(repeat, "Repeat").changed();
            });
        }
        NodeKind::Dialogue {
            speaker,
            portrait_skin,
            text,
        } => {
            changed |= labeled_text(ui, "Speaker", speaker);
            changed |= labeled_text(ui, "Skin", portrait_skin);
            let rows = if compact { 2 } else { 4 };
            changed |= ui
                .add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(rows)
                        .desired_width(f32::INFINITY)
                        .hint_text("Dialogue text..."),
                )
                .changed();
        }
        NodeKind::Choice { prompt, options } => {
            changed |= labeled_text(ui, "Prompt", prompt);
            let mut remove_idx: Option<usize> = None;
            for (i, opt) in options.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(opt)
                                .desired_width((ui.available_width() - 24.0).max(40.0))
                                .hint_text(format!("Option {}", i + 1)),
                        )
                        .changed();
                    if icon_button(ui, 18.0, false, true, "Remove option", paint_close_x).clicked()
                    {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                options.remove(i);
                changed = true;
            }
            if ui.small_button("+ Add option").clicked() {
                options.push(format!("Option {}", options.len() + 1));
                changed = true;
            }
        }
        NodeKind::GetVar { name } => {
            changed |= labeled_text(ui, "Var", name);
        }
        NodeKind::SetVar { name, value } => {
            changed |= labeled_text(ui, "Var", name);
            changed |= draw_value_editor(ui, value, "set_var_val");
        }
        NodeKind::CompareVar { name, op, value } => {
            changed |= labeled_text(ui, "Var", name);
            ui.horizontal(|ui| {
                ui.label("Op");
                egui::ComboBox::from_id_salt(ui.scope_id().with("cmp_op"))
                    .selected_text(op.symbol())
                    .width(56.0)
                    .show_ui(ui, |ui| {
                        for candidate in CompareOp::ALL {
                            if ui
                                .selectable_value(op, candidate, candidate.symbol())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            changed |= draw_value_editor(ui, value, "cmp_var_val");
        }
        NodeKind::HasItem { item, count } => {
            changed |= labeled_text(ui, "Item", item);
            ui.horizontal(|ui| {
                ui.label("Count");
                changed |= ui
                    .add(egui::DragValue::new(count).speed(1).range(1..=999))
                    .changed();
            });
        }
        NodeKind::Wait { seconds } => {
            ui.horizontal(|ui| {
                ui.label("Sec");
                changed |= ui
                    .add(egui::DragValue::new(seconds).speed(0.1).range(0.0..=3600.0))
                    .changed();
            });
        }
        NodeKind::PlayCutscene { sequence } => {
            changed |= labeled_text(ui, "Seq", sequence);
        }
        NodeKind::SwitchCamera { camera } => {
            changed |= labeled_text(ui, "Cam", camera);
        }
        NodeKind::MoveNpc { npc, target, speed } => {
            changed |= labeled_text(ui, "NPC", npc);
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut target[0]).prefix("X ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut target[1]).prefix("Y ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut target[2]).prefix("Z ").speed(0.1))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label("Speed");
                changed |= ui
                    .add(egui::DragValue::new(speed).speed(0.1).range(0.0..=30.0))
                    .changed();
            });
        }
        NodeKind::PlayAnimation {
            actor,
            clip,
            blend_in,
            looping,
        } => {
            changed |= labeled_text(ui, "Actor", actor);
            changed |= labeled_text(ui, "Clip", clip);
            ui.horizontal(|ui| {
                ui.label("Blend");
                changed |= ui
                    .add(
                        egui::DragValue::new(blend_in)
                            .speed(0.01)
                            .range(0.0..=5.0)
                            .suffix("s"),
                    )
                    .changed();
                changed |= ui.checkbox(looping, "Loop").changed();
            });
        }
        NodeKind::TriggerAction { actor, action } => {
            changed |= labeled_text(ui, "Actor", actor);
            changed |= labeled_text(ui, "Action", action);
        }
        NodeKind::SetMoveset { actor, moveset } => {
            changed |= labeled_text(ui, "Actor", actor);
            changed |= labeled_text(ui, "Moveset", moveset);
        }
        NodeKind::OnAnimNotify { actor, event_name } => {
            changed |= labeled_text(ui, "Actor", actor);
            changed |= labeled_text(ui, "Event", event_name);
            if !compact {
                ui.label(
                    RichText::new("Leave actor or event empty to match any")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnHitboxHit { actor } => {
            changed |= labeled_text(ui, "Actor", actor);
            if !compact {
                ui.label(
                    RichText::new("Leave empty to fire on any attacker's hitbox hit")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::IsInAnimWindow { actor, window_kind } => {
            changed |= labeled_text(ui, "Actor", actor);
            ui.horizontal(|ui| {
                ui.label("Window");
                egui::ComboBox::from_id_salt(ui.scope_id().with("anim_window_kind_combo"))
                    .selected_text(window_kind.as_str())
                    .width((ui.available_width() - 8.0).max(90.0))
                    .show_ui(ui, |ui| {
                        for candidate in ANIM_WINDOW_KINDS {
                            if ui
                                .selectable_label(window_kind == candidate, candidate)
                                .clicked()
                            {
                                *window_kind = candidate.to_string();
                                changed = true;
                            }
                        }
                    });
            });
        }
        NodeKind::SetTimeOfDay { time } => {
            ui.horizontal(|ui| {
                ui.label("Time");
                changed |= ui
                    .add(egui::DragValue::new(time).speed(0.01).range(0.0..=1.0))
                    .changed();
            });
        }
        NodeKind::GiveItem { item, count } => {
            changed |= labeled_text(ui, "Item", item);
            ui.horizontal(|ui| {
                ui.label("Qty");
                changed |= ui
                    .add(egui::DragValue::new(count).speed(1).range(1..=640))
                    .changed();
            });
        }
        NodeKind::PlaceBlock { pos, state } => {
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[0]).prefix("X "))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[1]).prefix("Y "))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[2]).prefix("Z "))
                    .changed();
            });
            changed |= labeled_text(ui, "State", state);
        }
        NodeKind::RunRhaiScript { source } => {
            let rows = if compact { 3 } else { 8 };
            changed |= ui
                .add(
                    egui::TextEdit::multiline(source)
                        .code_editor()
                        .desired_rows(rows)
                        .desired_width(f32::INFINITY),
                )
                .changed();
        }
        NodeKind::ShowSubtitle { text, seconds } => {
            let rows = if compact { 2 } else { 3 };
            changed |= ui
                .add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(rows)
                        .desired_width(f32::INFINITY)
                        .hint_text("Subtitle text..."),
                )
                .changed();
            ui.horizontal(|ui| {
                ui.label("Sec");
                changed |= ui
                    .add(egui::DragValue::new(seconds).speed(0.1).range(0.2..=60.0))
                    .changed();
            });
        }
        NodeKind::FadeScreen { to_black, seconds } => {
            ui.horizontal(|ui| {
                ui.label("Black");
                changed |= ui
                    .add(egui::DragValue::new(to_black).speed(0.02).range(0.0..=1.0))
                    .changed();
            });
            ui.horizontal(|ui| {
                ui.label("Sec");
                changed |= ui
                    .add(egui::DragValue::new(seconds).speed(0.1).range(0.0..=60.0))
                    .changed();
            });
        }
        NodeKind::SetObjective { text } => {
            changed |= labeled_text(ui, "Goal", text);
        }
        NodeKind::SetPostFx { preset, intensity } => {
            changed |= labeled_text(ui, "Preset", preset);
            if !compact {
                ui.horizontal_wrapped(|ui| {
                    for p in [
                        "Clean",
                        "Cinema 35mm",
                        "Moody Horror Cave",
                        "VHS 1994",
                        "Glitch Cyber",
                        "PS1 Retro",
                    ] {
                        if ui.small_button(p).clicked() {
                            *preset = p.to_string();
                            changed = true;
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label("Strength");
                changed |= ui
                    .add(egui::DragValue::new(intensity).speed(0.02).range(0.0..=1.0))
                    .changed();
            });
        }
        NodeKind::NpcFollow { npc, follow_player } => {
            changed |= labeled_text(ui, "NPC", npc);
            changed |= ui.checkbox(follow_player, "Follow Player").changed();
        }
        NodeKind::SetPlayerMode { mode } => {
            ui.horizontal(|ui| {
                ui.label("Mode");
                egui::ComboBox::from_id_salt(ui.scope_id().with("player_mode_combo"))
                    .selected_text(mode.as_str())
                    .width((ui.available_width() - 8.0).max(90.0))
                    .show_ui(ui, |ui| {
                        for m in [
                            "VanillaMinecraft",
                            "TopDownRpg",
                            "SideScroller2D",
                            "LaneRunner3D",
                            "LockedCinematic",
                        ] {
                            if ui.selectable_label(mode == m, m).clicked() {
                                *mode = m.to_string();
                                changed = true;
                            }
                        }
                    });
            });
        }
        NodeKind::ShowTitleCard {
            title,
            subtitle,
            seconds,
        } => {
            changed |= labeled_text(ui, "Title", title);
            changed |= labeled_text(ui, "Sub", subtitle);
            ui.horizontal(|ui| {
                ui.label("Sec");
                changed |= ui
                    .add(egui::DragValue::new(seconds).speed(0.1).range(0.2..=60.0))
                    .changed();
            });
        }
        NodeKind::WorldSpeechBubble {
            speaker,
            text,
            seconds,
        } => {
            changed |= labeled_text(ui, "Speaker", speaker);
            let rows = if compact { 2 } else { 4 };
            changed |= ui
                .add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(rows)
                        .desired_width(f32::INFINITY)
                        .hint_text("Speech bubble text..."),
                )
                .changed();
            ui.horizontal(|ui| {
                ui.label("Sec");
                changed |= ui
                    .add(egui::DragValue::new(seconds).speed(0.1).range(0.2..=60.0))
                    .changed();
            });
        }
        NodeKind::PlaySound {
            sound,
            volume,
            pitch,
        } => {
            changed |= labeled_text(ui, "Sound", sound);
            ui.horizontal(|ui| {
                ui.label("Vol");
                changed |= ui
                    .add(egui::DragValue::new(volume).speed(0.02).range(0.0..=2.0))
                    .changed();
                ui.label("Pitch");
                changed |= ui
                    .add(egui::DragValue::new(pitch).speed(0.02).range(0.25..=2.5))
                    .changed();
            });
            ui.label(
                egui::RichText::new("Accepts minecraft:* event, custom path, or SFX override key")
                    .size(9.5)
                    .color(egui::Color32::from_rgb(138, 146, 160)),
            );
        }
        NodeKind::RunMcCommand { command } => {
            changed |= labeled_text(ui, "Cmd /", command);
        }
        NodeKind::SetBlock { pos, block_state } => {
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[0]).prefix("X "))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[1]).prefix("Y "))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[2]).prefix("Z "))
                    .changed();
            });
            changed |= labeled_text(ui, "State", block_state);
        }
        NodeKind::PasteSchematic {
            schematic,
            x,
            y,
            z,
            rotation,
            flip_x,
            flip_z,
            skip_air,
        } => {
            changed |= labeled_text(ui, "Schem", schematic);
            ui.horizontal(|ui| {
                changed |= ui.add(egui::DragValue::new(x).prefix("X ")).changed();
                changed |= ui.add(egui::DragValue::new(y).prefix("Y ")).changed();
                changed |= ui.add(egui::DragValue::new(z).prefix("Z ")).changed();
            });
            ui.horizontal(|ui| {
                ui.label("Rot");
                let mut rot_turns = *rotation % 4;
                if ui
                    .add(egui::DragValue::new(&mut rot_turns).range(0..=3).speed(0.1))
                    .changed()
                {
                    *rotation = rot_turns % 4;
                    changed = true;
                }
                changed |= ui.checkbox(flip_x, "FX").changed();
                changed |= ui.checkbox(flip_z, "FZ").changed();
                if !compact {
                    changed |= ui.checkbox(skip_air, "Skip Air").changed();
                }
            });
        }
        NodeKind::SummonEntity {
            kind,
            pos,
            custom_name,
        } => {
            changed |= labeled_text(ui, "Kind", kind);
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[0]).prefix("X ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[1]).prefix("Y ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[2]).prefix("Z ").speed(0.1))
                    .changed();
            });
            changed |= labeled_text(ui, "Name", custom_name);
        }
        NodeKind::SetGamerule { rule, value } => {
            changed |= labeled_text(ui, "Rule", rule);
            changed |= labeled_text(ui, "Value", value);
            if !compact {
                ui.horizontal_wrapped(|ui| {
                    for preset in [
                        "doDaylightCycle",
                        "keepInventory",
                        "doMobSpawning",
                        "doWeatherCycle",
                    ] {
                        if ui.small_button(preset).clicked() {
                            *rule = preset.to_string();
                            changed = true;
                        }
                    }
                });
            }
        }
        NodeKind::SetVanillaHudVisible { layer, visible } => {
            ui.horizontal(|ui| {
                ui.label("Layer");
                egui::ComboBox::from_id_salt(ui.scope_id().with("vanilla_hud_layer_combo"))
                    .selected_text(layer.as_str())
                    .width((ui.available_width() - 8.0).max(90.0))
                    .show_ui(ui, |ui| {
                        for candidate in [
                            "all",
                            "crosshair",
                            "hotbar",
                            "health",
                            "armor",
                            "food",
                            "air",
                            "experience",
                            "boss_bar",
                            "scoreboard",
                            "chat",
                            "action_bar",
                            "title",
                            "player_list",
                            "effects",
                            "subtitles",
                        ] {
                            if ui.selectable_label(layer == candidate, candidate).clicked() {
                                *layer = candidate.to_string();
                                changed = true;
                            }
                        }
                    });
            });
            changed |= ui.checkbox(visible, "Visible").changed();
        }
        NodeKind::OnEntityDamaged { entity_filter } => {
            changed |= labeled_text(ui, "Entity", entity_filter);
            if !compact {
                ui.label(
                    RichText::new("Matches entity ID (e.g. minecraft:zombie); empty = any")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnEntityDied { entity_filter } => {
            changed |= labeled_text(ui, "Entity", entity_filter);
            if !compact {
                ui.label(
                    RichText::new("Matches entity ID (e.g. minecraft:zombie); empty = any")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnItemPickedUp { item } => {
            changed |= labeled_text(ui, "Item", item);
        }
        NodeKind::OnKeyPressed { key } => {
            changed |= labeled_text(ui, "Key", key);
            if !compact {
                ui.label(
                    RichText::new("Key name (e.g. k, space, key.keyboard.k); empty = any")
                        .small()
                        .weak(),
                );
            }
        }
        NodeKind::OnVarChanged { name } => {
            changed |= labeled_text(ui, "Var", name);
        }
        NodeKind::OnQuestUpdated { quest, stage } => {
            changed |= labeled_text(ui, "Quest", quest);
            changed |= labeled_text(ui, "Stage", stage);
        }
        NodeKind::OnCustomEvent { name } => {
            changed |= labeled_text(ui, "Event", name);
        }
        NodeKind::OnSequencerMarker { marker } => {
            changed |= labeled_text(ui, "Marker", marker);
        }
        NodeKind::EmitEvent { name } => {
            changed |= labeled_text(ui, "Event", name);
        }
        NodeKind::ModifyStat {
            target,
            stat,
            delta,
        } => {
            changed |= labeled_text(ui, "Target", target);
            changed |= labeled_text(ui, "Stat", stat);
            ui.horizontal(|ui| {
                ui.label("Delta");
                changed |= ui.add(egui::DragValue::new(delta).speed(0.5)).changed();
            });
        }
        NodeKind::StartQuest { quest } => {
            changed |= labeled_text(ui, "Quest", quest);
        }
        NodeKind::AdvanceObjective {
            quest,
            objective,
            amount,
        } => {
            changed |= labeled_text(ui, "Quest", quest);
            changed |= labeled_text(ui, "Obj", objective);
            ui.horizontal(|ui| {
                ui.label("Amt");
                changed |= ui
                    .add(egui::DragValue::new(amount).speed(1).range(1..=999))
                    .changed();
            });
        }
        NodeKind::SpawnPrefab { prefab, pos } => {
            changed |= labeled_text(ui, "Prefab", prefab);
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[0]).prefix("X ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[1]).prefix("Y ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut pos[2]).prefix("Z ").speed(0.1))
                    .changed();
            });
        }
        NodeKind::LoadScene { scene, spawn } => {
            changed |= labeled_text(ui, "Scene", scene);
            changed |= labeled_text(ui, "Spawn", spawn);
        }
        NodeKind::SaveGame { slot } => {
            ui.horizontal(|ui| {
                ui.label("Slot");
                changed |= ui
                    .add(egui::DragValue::new(slot).speed(1).range(0..=9))
                    .changed();
            });
        }
        NodeKind::LoadGame { slot } => {
            ui.horizontal(|ui| {
                ui.label("Slot");
                changed |= ui
                    .add(egui::DragValue::new(slot).speed(1).range(0..=9))
                    .changed();
            });
        }
        NodeKind::GiveCustomItem { item, count } => {
            changed |= labeled_text(ui, "Item", item);
            ui.horizontal(|ui| {
                ui.label("Qty");
                changed |= ui
                    .add(egui::DragValue::new(count).speed(1).range(1..=999))
                    .changed();
            });
        }
        NodeKind::RandomChance { p } => {
            ui.horizontal(|ui| {
                ui.label("Prob");
                changed |= ui
                    .add(egui::DragValue::new(p).speed(0.02).range(0.0..=1.0))
                    .changed();
            });
        }
        NodeKind::MathOp { op, a, b } => {
            ui.horizontal(|ui| {
                ui.label("Op");
                egui::ComboBox::from_id_salt(ui.scope_id().with("math_op"))
                    .selected_text(op.symbol())
                    .width(56.0)
                    .show_ui(ui, |ui| {
                        for candidate in MathOperator::ALL {
                            if ui
                                .selectable_value(op, candidate, candidate.symbol())
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(a).prefix("A ").speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(b).prefix("B ").speed(0.1))
                    .changed();
            });
        }
    }
    changed
}

fn labeled_text(ui: &mut Ui, label: &str, value: &mut String) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        changed = ui
            .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
            .changed();
    });
    changed
}

fn draw_value_editor(ui: &mut Ui, value: &mut Value, id_salt: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let mut kind = value.port_kind();
        let prev_kind = kind;
        egui::ComboBox::from_id_salt(ui.scope_id().with(id_salt))
            .selected_text(kind.label())
            .width(58.0)
            .show_ui(ui, |ui| {
                for opt in [PortKind::Bool, PortKind::Number, PortKind::Text, PortKind::Entity] {
                    ui.selectable_value(&mut kind, opt, opt.label());
                }
            });
        if kind != prev_kind {
            *value = Value::default_for(kind);
            changed = true;
        }
        match value {
            Value::Bool(b) => {
                changed |= ui.checkbox(b, "").changed();
            }
            Value::Number(n) => {
                changed |= ui.add(egui::DragValue::new(n).speed(0.1)).changed();
            }
            Value::Text(s) | Value::Entity(s) => {
                changed |= ui
                    .add(egui::TextEdit::singleline(s).desired_width(f32::INFINITY))
                    .changed();
            }
        }
    });
    changed
}

fn draw_canvas_toolbar(
    ui: &mut Ui,
    canvas_rect: Rect,
    toolbar_rect: Rect,
    graph: &NodeGraph,
    state: &mut NodeEditorState,
    diagnostics: &[Diagnostic],
) {
    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .count();
    let warnings = diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Warning)
        .count();

    ui.scope_builder(
        UiBuilder::new()
            .id_salt(ui.scope_id().with("logic_toolbar"))
            .max_rect(toolbar_rect),
        |ui| {
            overlay_pill_frame()
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if styled_button(ui, "+ Add", ButtonRole::Primary)
                            .on_hover_text("Add node (or right-click canvas)")
                            .clicked()
                        {
                            let center = canvas_rect.center();
                            state.palette_open = true;
                            state.palette_screen_pos = center;
                            state.palette_graph_pos = state.screen_to_graph(canvas_rect.min, center);
                            state.palette_search.clear();
                            state.palette_just_opened = true;
                        }
                        if styled_button(ui, "Frame (F)", ButtonRole::Secondary)
                            .on_hover_text("Frame all nodes (F or Home)")
                            .clicked()
                        {
                            state.frame_all(graph, canvas_rect, false);
                        }
                        if styled_button(
                            ui,
                            &format!("{:.0}%", state.zoom * 100.0),
                            ButtonRole::Ghost,
                        )
                        .on_hover_text("Reset zoom to 100%")
                        .clicked()
                        {
                            state.zoom = 1.0;
                        }

                        // Minimap visibility toggle pill
                        let map_btn = egui::Button::new(
                            RichText::new("Map")
                                .size(11.0)
                                .color(if state.show_minimap {
                                    Color32::WHITE
                                } else {
                                    TEXT_SECONDARY
                                }),
                        )
                        .fill(if state.show_minimap {
                            ACCENT_GREEN_SOLID_BG
                        } else {
                            BG_SURFACE
                        })
                        .stroke(if state.show_minimap {
                            Stroke::new(1.0, ACCENT_GREEN)
                        } else {
                            Stroke::new(1.0, BORDER_SUBTLE)
                        })
                        .corner_radius(CornerRadius::same(CHIP_RADIUS_U8));
                        if ui
                            .add(map_btn)
                            .on_hover_text("Toggle navigation minimap")
                            .clicked()
                        {
                            state.show_minimap = !state.show_minimap;
                        }

                        ui.separator();

                        let (badge_text, tone) = if errors > 0 {
                            (
                                format!(
                                    "{errors} {}",
                                    if errors == 1 { "error" } else { "errors" }
                                ),
                                PillTone::Danger,
                            )
                        } else if warnings > 0 {
                            (
                                format!(
                                    "{warnings} {}",
                                    if warnings == 1 { "warning" } else { "warnings" }
                                ),
                                PillTone::Warn,
                            )
                        } else {
                            ("Valid".to_string(), PillTone::Success)
                        };
                        let resp = status_pill(ui, &badge_text, tone);
                        if !diagnostics.is_empty() {
                            resp.on_hover_ui(|ui| {
                                for d in diagnostics.iter().take(12) {
                                    ui.label(&d.message);
                                }
                            });
                        }
                    });
                });
        },
    );
}

fn draw_minimap(
    painter: &egui::Painter,
    mrect: Rect,
    canvas_rect: Rect,
    graph: &NodeGraph,
    state: &mut NodeEditorState,
    highlight_set: &BTreeSet<NodeId>,
    drag_pointer: Option<Pos2>,
) {
    painter.rect_filled(
        mrect,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(16, 18, 23, 215),
    );
    painter.rect_stroke(
        mrect,
        CornerRadius::same(6),
        Stroke::new(1.0, Color32::from_rgb(64, 70, 86)),
        StrokeKind::Inside,
    );

    if graph.nodes.is_empty() {
        return;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for node in &graph.nodes {
        let w = node_width(&node.kind);
        let h = state
            .node_heights
            .get(&node.id)
            .copied()
            .unwrap_or_else(|| estimate_node_height(&node.kind));
        min_x = min_x.min(node.pos[0]);
        min_y = min_y.min(node.pos[1]);
        max_x = max_x.max(node.pos[0] + w);
        max_y = max_y.max(node.pos[1] + h);
    }

    // Expand world bounds slightly to include current viewport too
    let view_min = state.screen_to_graph(canvas_rect.min, canvas_rect.min);
    let view_max = state.screen_to_graph(canvas_rect.min, canvas_rect.max);
    min_x = min_x.min(view_min[0]) - 60.0;
    min_y = min_y.min(view_min[1]) - 60.0;
    max_x = max_x.max(view_max[0]) + 60.0;
    max_y = max_y.max(view_max[1]) + 60.0;

    let pad = 6.0;
    let inner = mrect.shrink(pad);
    let world_w = (max_x - min_x).max(1.0);
    let world_h = (max_y - min_y).max(1.0);
    let scale = (inner.width() / world_w).min(inner.height() / world_h);
    let offset = Vec2::new(
        inner.left() + (inner.width() - world_w * scale) * 0.5,
        inner.top() + (inner.height() - world_h * scale) * 0.5,
    );

    let to_mini = |gx: f32, gy: f32| {
        Pos2::new(offset.x + (gx - min_x) * scale, offset.y + (gy - min_y) * scale)
    };

    // Click/drag minimap to center camera
    if let Some(p) = drag_pointer {
        let gx = (p.x - offset.x) / scale + min_x;
        let gy = (p.y - offset.y) / scale + min_y;
        state.pan = Vec2::new(
            canvas_rect.width() * 0.5 - gx * state.zoom,
            canvas_rect.height() * 0.5 - gy * state.zoom,
        );
    }

    for node in &graph.nodes {
        let w = node_width(&node.kind);
        let h = state
            .node_heights
            .get(&node.id)
            .copied()
            .unwrap_or_else(|| estimate_node_height(&node.kind));
        let p0 = to_mini(node.pos[0], node.pos[1]);
        let p1 = to_mini(node.pos[0] + w, node.pos[1] + h);
        let nr = Rect::from_min_max(p0, p1);
        let col = if highlight_set.contains(&node.id) {
            Color32::from_rgb(115, 240, 140)
        } else if state.selection.contains(&node.id) {
            ACCENT_GREEN
        } else {
            node.kind.schema().color32()
        };
        painter.rect_filled(nr, CornerRadius::same(1), col);
    }

    // Current viewport indicator
    let vp_min = to_mini(view_min[0], view_min[1]);
    let vp_max = to_mini(view_max[0], view_max[1]);
    let vp_rect = Rect::from_min_max(vp_min, vp_max).intersect(mrect);
    painter.rect_stroke(
        vp_rect,
        CornerRadius::same(2),
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(235, 242, 250, 190)),
        StrokeKind::Inside,
    );
}

fn draw_node_palette(
    ui: &mut Ui,
    canvas_rect: Rect,
    graph: &mut NodeGraph,
    state: &mut NodeEditorState,
) -> bool {
    let mut spawned = false;
    let popup_w = 240.0;
    let popup_h = 310.0;
    let pos = Pos2::new(
        state
            .palette_screen_pos
            .x
            .clamp(canvas_rect.left() + 6.0, (canvas_rect.right() - popup_w - 6.0).max(canvas_rect.left() + 6.0)),
        state
            .palette_screen_pos
            .y
            .clamp(canvas_rect.top() + 6.0, (canvas_rect.bottom() - popup_h - 6.0).max(canvas_rect.top() + 6.0)),
    );

    let area_resp = egui::Area::new(Id::unique("studio_logic_node_palette"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.2, BORDER_STRONG))
                .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(popup_w - 16.0);
                    ui.label(
                        RichText::new("Add Logic Node")
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(3.0);
                    egui::Frame::new()
                        .fill(BG_VOID)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(CORNER_RADIUS_U8))
                        .inner_margin(egui::Margin::symmetric(6, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (icon_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                paint_search(ui.painter(), icon_rect, TEXT_MUTED);
                                let search_resp = ui.add(
                                    egui::TextEdit::singleline(&mut state.palette_search)
                                        .hint_text("Search nodes...")
                                        .frame(egui::Frame::NONE)
                                        .desired_width(f32::INFINITY),
                                );
                                if state.palette_just_opened {
                                    search_resp.request_focus();
                                    state.palette_just_opened = false;
                                }
                            });
                        });
                    ui.separator();

                    let query = state.palette_search.trim().to_lowercase();
                    let templates = NodeKind::palette_entries();
                    let mut first_match: Option<NodeKind> = None;
                    let mut chosen: Option<NodeKind> = None;

                    egui::ScrollArea::vertical()
                        .max_height(225.0)
                        .show(ui, |ui| {
                            for cat in NodeCategory::ALL {
                                let matches: Vec<&NodeKind> = templates
                                    .iter()
                                    .filter(|t| {
                                        let s = t.schema();
                                        s.category == cat
                                            && (query.is_empty()
                                                || s.title.to_lowercase().contains(&query)
                                                || cat.label().to_lowercase().contains(&query))
                                    })
                                    .collect();
                                if matches.is_empty() {
                                    continue;
                                }
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    let (dot_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        4.0,
                                        cat.color32(),
                                    );
                                    ui.label(
                                        RichText::new(cat.label())
                                            .small()
                                            .strong()
                                            .color(cat.color32()),
                                    );
                                });
                                for tmpl in matches {
                                    let s = tmpl.schema();
                                    if first_match.is_none() {
                                        first_match = Some(tmpl.clone());
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add_space(6.0);
                                        let (dot_rect, _) = ui.allocate_exact_size(
                                            Vec2::splat(10.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            dot_rect.center(),
                                            3.0,
                                            s.color32(),
                                        );
                                        if ui
                                            .selectable_label(
                                                false,
                                                RichText::new(s.title).color(TEXT_PRIMARY),
                                            )
                                            .clicked()
                                        {
                                            chosen = Some(tmpl.clone());
                                        }
                                    });
                                }
                            }
                        });

                    if chosen.is_none()
                        && ui.input(|i| i.key_pressed(Key::Enter))
                        && let Some(first) = first_match
                    {
                        chosen = Some(first);
                    }

                    if let Some(kind) = chosen {
                        let nid = graph.add_node(state.palette_graph_pos, kind);
                        state.select_only(nid);
                        state.palette_open = false;
                        spawned = true;
                    }
                });
        });

    // Close on Esc or outside click
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.palette_open = false;
    } else if ui.input(|i| i.pointer.button_pressed(PointerButton::Primary))
        && let Some(p) = ui.input(|i| i.pointer.interact_pos())
        && !area_resp.response.rect.contains(p)
    {
        state.palette_open = false;
    }

    spawned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_graph_renders_guided_empty_state_and_preserves_default_zoom() {
        let ctx = egui::Context::default();
        let mut graph = NodeGraph::new();
        let mut state = NodeEditorState::default();
        assert!((DEFAULT_ZOOM - 0.72).abs() < 1e-6);
        assert!(state.show_minimap);

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 600.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = node_editor(ui, &mut graph, &mut state, &[]);
                assert!(!resp.changed);
                assert_eq!(resp.selected, None);
            });
        });
        out.textures_delta.clear();
        assert!((state.zoom - DEFAULT_ZOOM).abs() < 1e-5);
    }
}
