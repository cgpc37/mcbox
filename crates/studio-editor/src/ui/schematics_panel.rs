//! Interactive Blender-clean Schematics & Structure Prefabs dock panel.
//!
//! Features:
//! - Live 3D orthographic turntable preview with click-and-drag 360° orbit and painter's-algorithm
//!   shaded Minecraft voxel blocks (sub-sampled cleanly above 1500 voxels for 120 FPS).
//! - 1-click `Paste in 3D` stamping with 90° rotation, X/Z flip, and Skip Air transforms.
//! - 3D capture workflow: `New Staging Pad` (`16×16` pad), `Mark Area in 3D` (`Pos 1` / `Pos 2`),
//!   and named `Capture Selection`.
//! - Library browser + multi-format disk Import / Export (`.schem`, `.nbt`, `.mcschematic.json`)
//!   and `.local/schematics` directory scanner.

use super::theme::{self, ButtonRole, PillTone};
use super::viewport_overlays::{block_display_name, deterministic_block_rgb, draw_block_icon};
use super::{
    StudioCommand, StudioState, schematic_preview_key, schematic_thumb_key,
};
use crate::voxel_edit::VoxelEditTool;
use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout, Margin, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use glam::{IVec3, Vec3};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use studio_world::{Schematic, SchematicScope};

/// Maximum voxels painted per frame in the software fallback turntable preview so huge schematics
/// stay silky-smooth at 120 FPS when headless.
const MAX_PREVIEW_VOXELS: usize = 1500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SchematicFileFormat {
    #[default]
    SpongeSchem,
    McStructureNbt,
    StudioJson,
}

impl SchematicFileFormat {
    const ALL: [Self; 3] = [Self::SpongeSchem, Self::McStructureNbt, Self::StudioJson];

    fn label(self) -> &'static str {
        match self {
            Self::SpongeSchem => "Sponge .schem",
            Self::McStructureNbt => "MC Structure .nbt",
            Self::StudioJson => "Studio .mcschematic.json",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::SpongeSchem => "schem",
            Self::McStructureNbt => "nbt",
            Self::StudioJson => "mcschematic.json",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SchematicScopeFilter {
    #[default]
    All,
    BuiltIn,
    Global,
    Project,
    Vanilla,
}

impl SchematicScopeFilter {
    const ALL: [Self; 5] = [
        Self::All,
        Self::BuiltIn,
        Self::Global,
        Self::Project,
        Self::Vanilla,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::BuiltIn => "Built-In",
            Self::Global => "Global",
            Self::Project => "Project",
            Self::Vanilla => "Vanilla",
        }
    }

    fn matches(self, scope: SchematicScope) -> bool {
        match self {
            Self::All => true,
            Self::BuiltIn => matches!(
                scope,
                SchematicScope::BuiltIn | SchematicScope::VanillaStructure
            ),
            Self::Global => scope == SchematicScope::Global,
            Self::Project => scope == SchematicScope::Project,
            Self::Vanilla => scope == SchematicScope::VanillaStructure,
        }
    }
}

fn scope_badge_meta(scope: SchematicScope) -> (&'static str, Color32, Color32) {
    match scope {
        SchematicScope::BuiltIn => (
            "Built-In",
            Color32::from_rgb(48, 48, 52),
            theme::TEXT_SECONDARY,
        ),
        SchematicScope::Global => (
            "Global",
            Color32::from_rgb(40, 56, 78),
            Color32::from_rgb(154, 194, 246),
        ),
        SchematicScope::Project => (
            "Project",
            Color32::from_rgb(36, 62, 46),
            Color32::from_rgb(142, 224, 162),
        ),
        SchematicScope::VanillaStructure => (
            "Vanilla",
            Color32::from_rgb(66, 54, 34),
            theme::AMBER,
        ),
    }
}

#[derive(Clone, Debug)]
struct SchematicsPanelUiState {
    capture_name: String,
    io_path: String,
    io_format: SchematicFileFormat,
    last_auto_key: String,
    io_path_custom: bool,
    search: String,
    scope_filter: SchematicScopeFilter,
    renaming: bool,
    rename_buf: String,
    focus_rename_next: bool,
}

impl Default for SchematicsPanelUiState {
    fn default() -> Self {
        Self {
            capture_name: String::new(),
            io_path: ".local/schematics/stone_archway.schem".to_string(),
            io_format: SchematicFileFormat::SpongeSchem,
            last_auto_key: String::new(),
            io_path_custom: false,
            search: String::new(),
            scope_filter: SchematicScopeFilter::All,
            renaming: false,
            rename_buf: String::new(),
            focus_rename_next: false,
        }
    }
}

/// Computes a clean integer world origin for `SpawnSchematicStagingArea` centered around the
/// active player (when in-world) or viewport camera focus target.
pub(crate) fn staging_pad_origin(state: &StudioState) -> IVec3 {
    let anchor = if state.telemetry.in_world {
        state.telemetry.player_pos
    } else {
        state.default_insert_anchor()
    };
    IVec3::new(
        anchor.x.round() as i32 - 8,
        (anchor.y.floor() as i32).saturating_sub(1),
        anchor.z.round() as i32 - 8,
    )
}

/// Sanitizes a schematic name into a clean lowercase filesystem stem.
fn sanitize_filename_stem(name: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in name.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "schematic".to_string()
    } else {
        trimmed.to_string()
    }
}

fn default_export_path(dir: &Path, name: &str, format: SchematicFileFormat) -> String {
    let stem = sanitize_filename_stem(name);
    let base = dir.to_string_lossy().replace('\\', "/");
    let trimmed = base.trim_end_matches('/');
    if trimmed.is_empty() {
        format!("{stem}.{}", format.extension())
    } else {
        format!("{trimmed}/{stem}.{}", format.extension())
    }
}

/// Recognizable Minecraft block RGB `(base_rgb, optional_top_rgb, alpha)` for 3D schematic preview.
fn schematic_block_material(block_id: &str) -> ([u8; 3], Option<[u8; 3]>, u8) {
    let bare = block_id.split('[').next().unwrap_or(block_id);
    let name = bare.strip_prefix("minecraft:").unwrap_or(bare);

    match name {
        "stone_bricks" | "chiseled_stone_bricks" | "cracked_stone_bricks" | "stone_brick_slab"
        | "stone_brick_stairs" | "stone_brick_wall" => ([130, 130, 136], None, 255),
        "mossy_stone_bricks" | "mossy_cobblestone" => ([106, 128, 98], None, 255),
        "cobblestone" | "cobblestone_slab" | "cobblestone_wall" => ([120, 120, 122], None, 255),
        "smooth_stone" | "stone" | "andesite" => ([142, 144, 148], None, 255),
        "quartz_block" | "smooth_quartz" | "chiseled_quartz_block" => ([232, 228, 220], None, 255),
        "oak_planks" | "oak_fence" | "oak_slab" | "oak_stairs" => ([178, 144, 88], None, 255),
        "oak_log" | "stripped_oak_log" => ([108, 84, 54], Some([184, 152, 104]), 255),
        "spruce_planks" | "spruce_fence" | "spruce_slab" | "spruce_stairs" => {
            ([118, 84, 48], None, 255)
        }
        "spruce_log" | "stripped_spruce_log" => ([68, 48, 28], Some([124, 92, 58]), 255),
        "birch_planks" | "birch_fence" | "birch_slab" => ([208, 196, 148], None, 255),
        "birch_log" => ([224, 222, 214], Some([202, 186, 138]), 255),
        "dark_oak_planks" | "dark_oak_log" => ([74, 50, 30], None, 255),
        "grass_block" => ([134, 96, 66], Some([104, 174, 70]), 255),
        "dirt" | "coarse_dirt" | "rooted_dirt" => ([134, 96, 66], None, 255),
        "sand" | "sandstone" => ([220, 206, 150], None, 255),
        "oak_leaves" | "spruce_leaves" | "birch_leaves" | "azalea_leaves" => {
            ([68, 128, 48], None, 255)
        }
        "glass" | "glass_pane" | "tinted_glass" => ([178, 224, 240], None, 135),
        "water" => ([52, 118, 224], None, 185),
        "lantern" => ([252, 182, 68], Some([88, 96, 108]), 255),
        "soul_lantern" => ([92, 228, 240], Some([88, 96, 108]), 255),
        "glowstone" | "shroomlight" => ([246, 208, 112], None, 255),
        "sea_lantern" => ([172, 228, 220], None, 255),
        "gold_block" => ([246, 208, 60], None, 255),
        "diamond_block" => ([92, 228, 222], None, 255),
        "emerald_block" => ([58, 206, 102], None, 255),
        "iron_block" => ([214, 216, 220], None, 255),
        "red_wool" | "red_concrete" | "red_terracotta" => ([184, 46, 42], None, 255),
        "white_wool" | "white_concrete" | "snow_block" => ([232, 234, 238], None, 255),
        "blue_wool" | "blue_concrete" => ([56, 86, 176], None, 255),
        "cyan_wool" | "cyan_concrete" => ([46, 148, 158], None, 255),
        "green_wool" | "green_concrete" => ([86, 128, 44], None, 255),
        "yellow_wool" | "yellow_concrete" => ([236, 204, 54], None, 255),
        "orange_wool" | "orange_concrete" => ([230, 124, 34], None, 255),
        "purple_wool" | "purple_concrete" => ([132, 54, 178], None, 255),
        "black_wool" | "black_concrete" | "obsidian" => ([36, 36, 44], None, 255),
        _ => {
            if name.contains("deepslate") || name.contains("blackstone") {
                ([72, 74, 82], None, 255)
            } else if name.contains("glass") {
                ([178, 224, 240], None, 135)
            } else if name.contains("wool") {
                ([204, 204, 208], None, 255)
            } else if name.contains("lantern") || name.contains("torch") || name.contains("campfire")
            {
                ([250, 178, 72], None, 255)
            } else if name.contains("leaves") || name.contains("moss") {
                ([74, 134, 52], None, 255)
            } else if name.ends_with("_log") {
                (deterministic_block_rgb(block_id), Some([176, 144, 98]), 255)
            } else {
                (deterministic_block_rgb(block_id), None, 255)
            }
        }
    }
}

#[inline]
fn shade_color(rgb: [u8; 3], factor: f32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        ((rgb[0] as f32) * factor).clamp(0.0, 255.0) as u8,
        ((rgb[1] as f32) * factor).clamp(0.0, 255.0) as u8,
        ((rgb[2] as f32) * factor).clamp(0.0, 255.0) as u8,
        alpha,
    )
}

/// Selects up to `MAX_PREVIEW_VOXELS` representative voxels from `schem` for fast 3D rendering.
///
/// For medium schematics (`<= 6000` voxels), fully interior opaque voxels are culled first so the
/// outer shell stays intact. For very large schematics (`> 6000` voxels), uniform strided sampling
/// keeps preview work strictly O(`MAX_PREVIEW_VOXELS`).
fn sample_preview_voxels(schem: &Schematic) -> Vec<[u16; 4]> {
    let total = schem.voxels.len();
    if total <= MAX_PREVIEW_VOXELS {
        return schem.voxels.clone();
    }

    if total <= 6000 {
        let mut opaque: HashSet<(u16, u16, u16)> = HashSet::with_capacity(total);
        for &[x, y, z, pid] in &schem.voxels {
            let state = schem
                .palette
                .get(usize::from(pid))
                .map(String::as_str)
                .unwrap_or("minecraft:stone");
            let (_, _, alpha) = schematic_block_material(state);
            if alpha == 255 {
                opaque.insert((x, y, z));
            }
        }

        let surface: Vec<[u16; 4]> = schem
            .voxels
            .iter()
            .copied()
            .filter(|&[x, y, z, _]| {
                if x == 0 || y == 0 || z == 0 {
                    return true;
                }
                !(opaque.contains(&(x - 1, y, z))
                    && opaque.contains(&(x + 1, y, z))
                    && opaque.contains(&(x, y - 1, z))
                    && opaque.contains(&(x, y + 1, z))
                    && opaque.contains(&(x, y, z - 1))
                    && opaque.contains(&(x, y, z + 1)))
            })
            .collect();

        if surface.len() <= MAX_PREVIEW_VOXELS {
            return surface;
        }
        return (0..MAX_PREVIEW_VOXELS)
            .map(|i| surface[(i * surface.len()) / MAX_PREVIEW_VOXELS])
            .collect();
    }

    (0..MAX_PREVIEW_VOXELS)
        .map(|i| schem.voxels[(i * total) / MAX_PREVIEW_VOXELS])
        .collect()
}

#[inline]
fn quad_abs_area_2d(pts: &[Pos2; 4]) -> f32 {
    let a = pts[1] - pts[0];
    let b = pts[3] - pts[0];
    (a.x * b.y - a.y * b.x).abs()
}

/// Paints a live shaded 3D isometric turntable preview of `schem` inside `rect`.
fn paint_schematic_turntable(
    painter: &egui::Painter,
    rect: Rect,
    schem: &Schematic,
    yaw: f32,
    pitch: f32,
    hovered: bool,
) {
    let canvas_bg = Color32::from_rgb(31, 31, 31); // #1F1F1F matte Blender preview canvas
    let border = if hovered {
        theme::BORDER_STRONG
    } else {
        theme::BORDER_SUBTLE
    };
    painter.rect(
        rect,
        CornerRadius::same(theme::CORNER_RADIUS_U8),
        canvas_bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let clip = rect.shrink(1.0);
    let p = painter.with_clip_rect(clip);

    let [sx_u, sy_u, sz_u] = schem.size;
    let sx = sx_u.max(1) as f32;
    let sy = sy_u.max(1) as f32;
    let sz = sz_u.max(1) as f32;

    // Camera basis for orthographic turntable orbit
    let (cy, sy_a) = (yaw.cos(), yaw.sin());
    let (cp, sp) = (pitch.cos(), pitch.sin());
    let view_dir = Vec3::new(sy_a * cp, sp, cy * cp).normalize_or_zero();
    let view_dir = if view_dir.length_squared() < 1e-4 {
        Vec3::Z
    } else {
        view_dir
    };
    let right_raw = Vec3::Y.cross(view_dir);
    let right = if right_raw.length_squared() < 1e-4 {
        Vec3::X
    } else {
        right_raw.normalize()
    };
    let up = view_dir.cross(right).normalize();

    let center = Vec3::new(sx * 0.5, sy * 0.5, sz * 0.5);
    let radius = (sx * sx + sy * sy + sz * sz).sqrt().max(1.8);
    let footer_h = 20.0f32;
    let usable_w = (clip.width() - 18.0).max(24.0);
    let usable_h = (clip.height() - footer_h - 14.0).max(24.0);
    let scale = (usable_w.min(usable_h) / radius) * 0.94;
    let origin_2d = Pos2::new(
        clip.center().x,
        clip.top() + (clip.height() - footer_h) * 0.50,
    );

    let project = |world: Vec3| -> Pos2 {
        let rel = world - center;
        Pos2::new(
            origin_2d.x + rel.dot(right) * scale,
            origin_2d.y - rel.dot(up) * scale,
        )
    };

    // Subtle matte turntable ground footprint at y = 0
    let g0 = project(Vec3::new(0.0, 0.0, 0.0));
    let g1 = project(Vec3::new(sx, 0.0, 0.0));
    let g2 = project(Vec3::new(sx, 0.0, sz));
    let g3 = project(Vec3::new(0.0, 0.0, sz));
    p.add(Shape::convex_polygon(
        vec![g0, g1, g2, g3],
        Color32::from_rgba_unmultiplied(46, 46, 46, 130),
        Stroke::new(1.0, Color32::from_rgb(58, 58, 58)),
    ));

    // Precompute screen-space unit-voxel basis vectors & the 3 visible cube face templates
    let vx = Vec2::new(right.x * scale, -up.x * scale);
    let vy = Vec2::new(right.y * scale, -up.y * scale);
    let vz = Vec2::new(right.z * scale, -up.z * scale);

    let sx_sign = if view_dir.x >= 0.0 { 0.5 } else { -0.5 };
    let sy_sign = if view_dir.y >= 0.0 { 0.5 } else { -0.5 };
    let sz_sign = if view_dir.z >= 0.0 { 0.5 } else { -0.5 };

    let x_face_offsets = [
        vx * sx_sign - vy * 0.5 - vz * 0.5,
        vx * sx_sign + vy * 0.5 - vz * 0.5,
        vx * sx_sign + vy * 0.5 + vz * 0.5,
        vx * sx_sign - vy * 0.5 + vz * 0.5,
    ];
    let y_face_offsets = [
        -vx * 0.5 + vy * sy_sign - vz * 0.5,
        vx * 0.5 + vy * sy_sign - vz * 0.5,
        vx * 0.5 + vy * sy_sign + vz * 0.5,
        -vx * 0.5 + vy * sy_sign + vz * 0.5,
    ];
    let z_face_offsets = [
        -vx * 0.5 - vy * 0.5 + vz * sz_sign,
        vx * 0.5 - vy * 0.5 + vz * sz_sign,
        vx * 0.5 + vy * 0.5 + vz * sz_sign,
        -vx * 0.5 + vy * 0.5 + vz * sz_sign,
    ];

    // Directional face shading matching top / left / right isometric lighting
    let y_shade = if view_dir.y >= 0.0 { 1.12 } else { 0.54 };
    let x_normal = Vec3::new(sx_sign.signum(), 0.0, 0.0);
    let z_normal = Vec3::new(0.0, 0.0, sz_sign.signum());
    let x_shade = if x_normal.dot(right) < 0.0 { 0.88 } else { 0.68 };
    let z_shade = if z_normal.dot(right) < 0.0 { 0.84 } else { 0.64 };

    let sampled = sample_preview_voxels(schem);
    let mut sorted: Vec<(f32, [u16; 4])> = sampled
        .into_iter()
        .map(|v| {
            let world = Vec3::new(v[0] as f32 + 0.5, v[1] as f32 + 0.5, v[2] as f32 + 0.5);
            let depth = (world - center).dot(view_dir);
            (depth, v)
        })
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let edge_stroke = if scale >= 7.0 {
        Stroke::new(0.65, Color32::from_rgba_unmultiplied(18, 18, 18, 145))
    } else {
        Stroke::NONE
    };
    let glass_stroke = Stroke::new(0.75, Color32::from_rgba_unmultiplied(212, 240, 252, 185));

    for (_, [x, y, z, pid]) in sorted {
        let state = schem
            .palette
            .get(usize::from(pid))
            .map(String::as_str)
            .unwrap_or("minecraft:stone");
        let (base_rgb, top_rgb_opt, alpha) = schematic_block_material(state);
        let top_rgb = if view_dir.y >= 0.0 {
            top_rgb_opt.unwrap_or(base_rgb)
        } else {
            base_rgb
        };

        let c = project(Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5));
        let face_stroke = if alpha < 255 {
            glass_stroke
        } else {
            edge_stroke
        };

        let x_quad = [
            c + x_face_offsets[0],
            c + x_face_offsets[1],
            c + x_face_offsets[2],
            c + x_face_offsets[3],
        ];
        if quad_abs_area_2d(&x_quad) > 0.35 {
            p.add(Shape::convex_polygon(
                x_quad.to_vec(),
                shade_color(base_rgb, x_shade, alpha),
                face_stroke,
            ));
        }

        let z_quad = [
            c + z_face_offsets[0],
            c + z_face_offsets[1],
            c + z_face_offsets[2],
            c + z_face_offsets[3],
        ];
        if quad_abs_area_2d(&z_quad) > 0.35 {
            p.add(Shape::convex_polygon(
                z_quad.to_vec(),
                shade_color(base_rgb, z_shade, alpha),
                face_stroke,
            ));
        }

        let y_quad = [
            c + y_face_offsets[0],
            c + y_face_offsets[1],
            c + y_face_offsets[2],
            c + y_face_offsets[3],
        ];
        if quad_abs_area_2d(&y_quad) > 0.35 {
            p.add(Shape::convex_polygon(
                y_quad.to_vec(),
                shade_color(top_rgb, y_shade, alpha),
                face_stroke,
            ));
        }
    }

    // Compact bottom overlay readout strip
    let footer_rect = Rect::from_min_max(
        Pos2::new(clip.left(), clip.bottom() - footer_h),
        clip.max,
    );
    p.rect_filled(
        footer_rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(20, 20, 20, 204),
    );
    let readout = format!(
        "{}  {}×{}×{}  ({} blocks)",
        schem.name,
        sx_u,
        sy_u,
        sz_u,
        schem.block_count()
    );
    let hint_reserve = if clip.width() >= 250.0 { 68.0 } else { 6.0 };
    let text_clip = Rect::from_min_max(
        Pos2::new(footer_rect.left() + 6.0, footer_rect.top()),
        Pos2::new((footer_rect.right() - hint_reserve).max(footer_rect.left() + 24.0), footer_rect.bottom()),
    );
    p.with_clip_rect(text_clip).text(
        Pos2::new(footer_rect.left() + 6.0, footer_rect.center().y),
        Align2::LEFT_CENTER,
        readout,
        FontId::proportional(10.5),
        theme::TEXT_PRIMARY,
    );
    if clip.width() >= 250.0 {
        p.text(
            Pos2::new(footer_rect.right() - 6.0, footer_rect.center().y),
            Align2::RIGHT_CENTER,
            "Drag orbit",
            FontId::proportional(9.5),
            theme::TEXT_MUTED,
        );
    }
}

/// Scans `dir` for `.schem`, `.nbt`, `.mcschematic.json`, and `.json` files and imports them
/// into `state.schematics`, returning `(imported_count, error_count)`.
fn scan_schematics_directory(state: &mut StudioState, dir: &Path) -> Result<(usize, usize), String> {
    if !dir.exists() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
        return Ok((0, 0));
    }

    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?;

    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|n| {
                        let lower = n.to_ascii_lowercase();
                        lower.ends_with(".schem")
                            || lower.ends_with(".nbt")
                            || lower.ends_with(".mcschematic.json")
                            || lower.ends_with(".json")
                    })
                    .unwrap_or(false)
        })
        .collect();
    paths.sort();

    let mut imported = 0usize;
    let mut errors = 0usize;
    for path in paths {
        match Schematic::import_from_path(&path) {
            Ok(schem) => {
                state.schematics.add_or_replace(schem);
                imported += 1;
            }
            Err(_) => {
                errors += 1;
            }
        }
    }
    Ok((imported, errors))
}

/// Draws the docked `Schematics` panel inside `Workspace::Build`.
pub fn draw_schematics_panel(state: &mut StudioState, ui: &mut egui::Ui) {
    let ui_state_id = Id::unique("studio_schematics_panel_ui_state");
    let mut panel_ui: SchematicsPanelUiState = ui
        .ctx()
        .data(|d| d.get_temp(ui_state_id))
        .unwrap_or_default();

    // Keep auto-populated export path synced to selected schematic & format unless user edited it
    let active_name = state
        .schematics
        .selected_schematic()
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "schematic".to_string());
    let auto_key = format!("{}::{}", active_name, panel_ui.io_format.extension());
    if !panel_ui.io_path_custom && panel_ui.last_auto_key != auto_key {
        panel_ui.io_path =
            default_export_path(&state.schematics.default_dir, &active_name, panel_ui.io_format);
        panel_ui.last_auto_key = auto_key;
    }

    ScrollArea::vertical()
        .id_salt("schematics_panel_root_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;

            // Header row
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                theme::paint_schematic(ui.painter(), icon_rect, theme::ACCENT_BLUE);
                ui.label(
                    RichText::new("Schematics & Structures")
                        .strong()
                        .size(12.5)
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let count = format!("{}", state.schematics.items.len());
                    theme::status_pill(ui, &count, PillTone::Info);
                });
            });

            // 1. Real GPU MC 26.3 Structure Preview (~188px studio turntable stage with 360° orbit & zoom)
            let preview_w = ui.available_width().max(140.0);
            let preview_h = 188.0f32;
            let (preview_rect, preview_resp) =
                ui.allocate_exact_size(Vec2::new(preview_w, preview_h), Sense::click_and_drag());

            // Top-right overlaid Reset orbit button rect inside the preview frame
            let reset_btn_rect = Rect::from_min_size(
                Pos2::new(preview_rect.right() - 48.0, preview_rect.top() + 6.0),
                Vec2::new(42.0, 18.0),
            );
            let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()));
            let over_reset = pointer_pos.is_some_and(|pt| reset_btn_rect.contains(pt));

            if over_reset && preview_resp.clicked() {
                state.schematic_preview.reset_camera();
            } else if preview_resp.dragged() && !over_reset {
                let delta = ui.input(|i| i.pointer.delta());
                if delta.length_sq() > 0.0 {
                    state.schematic_preview.orbit_yaw =
                        (state.schematic_preview.orbit_yaw + delta.x * 0.012)
                            .rem_euclid(std::f32::consts::TAU);
                    state.schematic_preview.orbit_pitch = (state.schematic_preview.orbit_pitch
                        + delta.y * 0.010)
                        .clamp(-0.95, 1.35);
                    state.schematic_preview.needs_render = true;
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if preview_resp.hovered() && !over_reset {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }

            if preview_resp.hovered() {
                let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll_y.abs() > 0.01 {
                    let factor = 1.0 + (scroll_y * 0.0025).clamp(-0.25, 0.25);
                    state.schematic_preview.zoom =
                        (state.schematic_preview.zoom * factor).clamp(0.45, 2.8);
                    state.schematic_preview.needs_render = true;
                }
            }

            if preview_resp.double_clicked() && !over_reset {
                state.schematic_preview.reset_camera();
            }

            // Sync deterministic preview cache key so switching/rotating/flipping triggers instant GPU re-render
            let rot_steps = state.voxel.schematic_rotation % 4;
            let flip_x = state.voxel.schematic_flip_x;
            let flip_z = state.voxel.schematic_flip_z;
            if let Some(selected_schem) = state.schematics.selected_schematic() {
                let key = schematic_preview_key(selected_schem, rot_steps, flip_x, flip_z);
                state.schematic_preview.sync_active_key(key);
            } else if state.schematic_preview.active_key.is_some() {
                state.schematic_preview.active_key = None;
            }

            if ui.is_rect_visible(preview_rect) {
                let stage_bg = Color32::from_rgb(29, 31, 36);
                let border_col = if preview_resp.dragged() && !over_reset {
                    theme::ACCENT_BLUE
                } else if preview_resp.hovered() {
                    theme::BORDER_STRONG
                } else {
                    theme::BORDER_SUBTLE
                };

                if let Some(selected_schem) = state.schematics.selected_schematic() {
                    let [sx_u, sy_u, sz_u] = selected_schem.size;
                    let block_count = selected_schem.block_count();
                    let p = ui.painter();

                    if let Some(tex_id) = state.schematic_preview.primary_texture_id {
                        p.rect_filled(
                            preview_rect,
                            CornerRadius::same(theme::CORNER_RADIUS_U8),
                            stage_bg,
                        );
                        let inner = preview_rect.shrink(1.0);
                        // Preserve crisp 4:3 aspect of SchematicPreviewPass (320×240) cleanly inside frame
                        let target_aspect = 4.0 / 3.0;
                        let avail_aspect = (inner.width() / inner.height().max(1.0)).max(0.1);
                        let img_size = if avail_aspect > target_aspect {
                            Vec2::new(inner.height() * target_aspect, inner.height())
                        } else {
                            Vec2::new(inner.width(), inner.width() / target_aspect)
                        };
                        let img_rect = Rect::from_center_size(inner.center(), img_size);
                        p.image(
                            tex_id,
                            img_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        p.rect_stroke(
                            preview_rect,
                            CornerRadius::same(theme::CORNER_RADIUS_U8),
                            Stroke::new(1.0, border_col),
                            StrokeKind::Inside,
                        );
                    } else {
                        // Graceful software painter fallback ONLY when GPU texture is None (headless tests)
                        let preview_schem = selected_schem.transformed(rot_steps, flip_x, flip_z);
                        paint_schematic_turntable(
                            p,
                            preview_rect,
                            &preview_schem,
                            state.schematic_preview.orbit_yaw,
                            state.schematic_preview.orbit_pitch,
                            preview_resp.hovered() || preview_resp.dragged(),
                        );
                    }

                    // Top-left emerald/cyan badge: MC 26.3 Real Blocks
                    let badge_label = if state.schematic_preview.primary_texture_id.is_some() {
                        "MC 26.3 Real Blocks"
                    } else {
                        "MC 26.3 Structure"
                    };
                    let badge_col = if state.schematic_preview.primary_texture_id.is_some() {
                        theme::ACCENT_GREEN_BRIGHT
                    } else {
                        theme::CYAN
                    };
                    let tag_galley = p.layout_no_wrap(
                        badge_label.to_string(),
                        FontId::proportional(9.5),
                        badge_col,
                    );
                    let tag_size = tag_galley.size() + Vec2::new(10.0, 5.0);
                    let tag_rect = Rect::from_min_size(
                        Pos2::new(preview_rect.left() + 6.0, preview_rect.top() + 6.0),
                        tag_size,
                    );
                    if tag_rect.right() < reset_btn_rect.left() - 4.0 {
                        p.rect(
                            tag_rect,
                            CornerRadius::same(theme::CHIP_RADIUS_U8),
                            Color32::from_rgba_unmultiplied(20, 24, 28, 218),
                            Stroke::new(1.0, badge_col.gamma_multiply(0.45)),
                            StrokeKind::Inside,
                        );
                        p.galley(tag_rect.min + Vec2::new(5.0, 2.5), tag_galley, badge_col);
                    }

                    // Top-right overlaid Reset orbit button
                    p.rect(
                        reset_btn_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        if over_reset {
                            theme::BG_HOVER
                        } else {
                            Color32::from_rgba_unmultiplied(32, 34, 40, 218)
                        },
                        Stroke::new(
                            1.0,
                            if over_reset {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    p.text(
                        reset_btn_rect.center(),
                        Align2::CENTER_CENTER,
                        "Reset",
                        FontId::proportional(9.5),
                        if over_reset {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    );

                    // Bottom-left metadata overlay (`7×6×3 · 42 blk` + active transform badge)
                    let mut xform_parts: Vec<String> = Vec::new();
                    if rot_steps != 0 {
                        xform_parts.push(format!("Rot {}°", u32::from(rot_steps) * 90));
                    }
                    if flip_x {
                        xform_parts.push("Flip X".to_string());
                    }
                    if flip_z {
                        xform_parts.push("Flip Z".to_string());
                    }
                    let meta_text = format!("{sx_u}×{sy_u}×{sz_u} · {block_count} blk");
                    let meta_galley = p.layout_no_wrap(
                        meta_text,
                        FontId::monospace(9.5),
                        theme::TEXT_PRIMARY,
                    );
                    let meta_size = meta_galley.size() + Vec2::new(10.0, 5.0);
                    let meta_rect = Rect::from_min_size(
                        Pos2::new(
                            preview_rect.left() + 6.0,
                            preview_rect.bottom() - meta_size.y - 6.0,
                        ),
                        meta_size,
                    );
                    p.rect(
                        meta_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        Color32::from_rgba_unmultiplied(20, 22, 26, 220),
                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );
                    p.galley(
                        meta_rect.min + Vec2::new(5.0, 2.5),
                        meta_galley,
                        theme::TEXT_PRIMARY,
                    );

                    if !xform_parts.is_empty() {
                        let xf_text = xform_parts.join(" · ");
                        let xf_galley = p.layout_no_wrap(
                            xf_text,
                            FontId::proportional(9.2),
                            Color32::from_rgb(166, 206, 255),
                        );
                        let xf_size = xf_galley.size() + Vec2::new(8.0, 5.0);
                        let xf_rect = Rect::from_min_size(
                            Pos2::new(meta_rect.right() + 4.0, meta_rect.top()),
                            xf_size,
                        );
                        if xf_rect.right() < preview_rect.right() - 6.0 {
                            p.rect(
                                xf_rect,
                                CornerRadius::same(theme::CHIP_RADIUS_U8),
                                Color32::from_rgba_unmultiplied(36, 56, 86, 224),
                                Stroke::new(1.0, theme::ACCENT_BLUE),
                                StrokeKind::Inside,
                            );
                            p.galley(
                                xf_rect.min + Vec2::new(4.0, 2.5),
                                xf_galley,
                                Color32::from_rgb(166, 206, 255),
                            );
                        }
                    }

                    // Bottom-right hint: Drag 360° · Scroll Zoom
                    let show_hint = preview_rect.width() >= 250.0;
                    if show_hint {
                        let hint = if preview_resp.dragged() && !over_reset {
                            let deg = state.schematic_preview.orbit_yaw.to_degrees().rem_euclid(360.0);
                            format!("{deg:.0}° · {:.0}%", state.schematic_preview.zoom * 100.0)
                        } else {
                            "Drag 360° · Scroll Zoom".to_string()
                        };
                        let hint_galley = p.layout_no_wrap(
                            hint,
                            FontId::proportional(9.0),
                            theme::TEXT_MUTED,
                        );
                        let hint_pos = Pos2::new(
                            preview_rect.right() - hint_galley.size().x - 7.0,
                            preview_rect.bottom() - hint_galley.size().y - 7.5,
                        );
                        if hint_pos.x > meta_rect.right() + 6.0 {
                            p.galley(hint_pos, hint_galley, theme::TEXT_MUTED);
                        }
                    }
                } else {
                    let p = ui.painter();
                    p.rect(
                        preview_rect,
                        CornerRadius::same(theme::CORNER_RADIUS_U8),
                        stage_bg,
                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );
                    p.text(
                        preview_rect.center(),
                        Align2::CENTER_CENTER,
                        "No schematic selected",
                        FontId::proportional(11.5),
                        theme::TEXT_MUTED,
                    );
                }
            }
            let _ = preview_resp.on_hover_text(
                "Drag 360° to orbit · Scroll wheel to zoom · Double-click or Reset to re-center",
            );

            // 2. Primary Action Row: Paste in 3D + Blueprint Studio
            let paste_active =
                state.voxel.enabled && state.voxel.tool == VoxelEditTool::SchematicPaste;
            let has_selection = state.schematics.selected_schematic().is_some();
            let paste_label = if paste_active {
                "Paste in 3D (Active)"
            } else {
                "Paste in 3D"
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let half_w = ((ui.available_width() - 6.0) * 0.5).max(88.0);

                let paste_btn = ui.add_enabled(
                    has_selection,
                    egui::Button::new(
                        RichText::new(paste_label)
                            .size(11.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(theme::ACCENT_BLUE)
                    .stroke(Stroke::new(
                        1.0,
                        if paste_active {
                            Color32::from_rgb(138, 180, 240)
                        } else {
                            Color32::from_rgb(106, 148, 212)
                        },
                    ))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                    .min_size(Vec2::new(half_w, 26.0)),
                );
                if paste_btn
                    .on_hover_text(
                        "Activate 3D Schematic Paste tool and click in the viewport to stamp (R rotates 90°)",
                    )
                    .clicked()
                {
                    state.voxel.enabled = true;
                    state.voxel.tool = VoxelEditTool::SchematicPaste;
                    if let Some(schem) = state.schematics.selected_schematic() {
                        state.status_message = format!(
                            "Paste in 3D: '{}' — click in viewport to stamp (R rotates 90°)",
                            schem.name
                        );
                    }
                }

                let studio_btn = ui.add(
                    egui::Button::new(
                        RichText::new("Blueprint Studio")
                            .size(11.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(28, 86, 98))
                    .stroke(Stroke::new(1.0, theme::CYAN))
                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                    .min_size(Vec2::new(half_w, 26.0)),
                );
                if studio_btn
                    .on_hover_text(
                        "Open the selected schematic in the isolated Blueprint & Voxel Editor tab (Layer Scrubber, Block Inspector, Materials)",
                    )
                    .clicked()
                {
                    if let Some(schem) = state.schematics.selected_schematic() {
                        state.schematic_studio.active_schematic_id = Some(schem.id.clone());
                        state.status_message =
                            format!("Opening '{}' in Blueprint Studio...", schem.name);
                    } else {
                        state.status_message = "Opening Blueprint Studio...".to_string();
                    }
                    state.schematic_studio.needs_render = true;
                    state.pending_open_schematic_studio = true;
                }
            });

            // Transform row: Rot + Flip X + Flip Z + Skip Air
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let rot_deg = u32::from(state.voxel.schematic_rotation % 4) * 90;
                if theme::styled_button(ui, &format!("Rot: {rot_deg}°"), ButtonRole::Secondary)
                    .on_hover_text("Rotate pasted schematic 90° clockwise around Y (shortcut: R)")
                    .clicked()
                {
                    state.voxel.schematic_rotation = (state.voxel.schematic_rotation + 1) % 4;
                    state.schematic_preview.needs_render = true;
                }
                if ui.checkbox(&mut state.voxel.schematic_flip_x, "Flip X").changed() {
                    state.schematic_preview.needs_render = true;
                }
                if ui.checkbox(&mut state.voxel.schematic_flip_z, "Flip Z").changed() {
                    state.schematic_preview.needs_render = true;
                }
                ui.checkbox(&mut state.voxel.schematic_skip_air, "Skip Air")
                    .on_hover_text("Keep existing world blocks where the schematic has air");
            });

            // 3. Create & Capture from 3D Space
            let bounds_badge = match (state.voxel.schematic_pos1, state.voxel.schematic_pos2) {
                (Some(p1), Some(p2)) => {
                    let sz = p1.max(p2) - p1.min(p2) + IVec3::ONE;
                    Some((format!("{}×{}×{}", sz.x, sz.y, sz.z), PillTone::Info))
                }
                (Some(_), None) => Some(("Pos 1 set".to_string(), PillTone::Warn)),
                _ => None,
            };
            let badge_ref = bounds_badge
                .as_ref()
                .map(|(txt, tone)| (txt.as_str(), *tone));

            theme::collapsible_section(
                ui,
                "schematics_create_capture",
                "Create & Capture from 3D",
                badge_ref,
                true,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if theme::styled_button(ui, "New Staging Pad", ButtonRole::Secondary)
                            .on_hover_text(
                                "Build a clean 16×16 quartz staging platform in 3D space with Pos 1 / Pos 2 pre-framed",
                            )
                            .clicked()
                        {
                            let origin = staging_pad_origin(state);
                            state
                                .pending_commands
                                .push(StudioCommand::SpawnSchematicStagingArea { origin });
                            state.status_message = format!(
                                "Spawning 16×16 Schematic Staging Pad at ({}, {}, {})...",
                                origin.x, origin.y, origin.z
                            );
                        }

                        let mark_active = state.voxel.enabled
                            && state.voxel.tool == VoxelEditTool::SchematicSelect;
                        if theme::styled_button(
                            ui,
                            "Mark Area in 3D",
                            if mark_active {
                                ButtonRole::Primary
                            } else {
                                ButtonRole::Secondary
                            },
                        )
                        .on_hover_text(
                            "Click two opposite block corners (Pos 1 & Pos 2) directly in the 3D viewport",
                        )
                        .clicked()
                        {
                            state.voxel.enabled = true;
                            state.voxel.tool = VoxelEditTool::SchematicSelect;
                            state.status_message =
                                "Mark Area in 3D — click Pos 1 and Pos 2 corners in the viewport"
                                    .to_string();
                        }
                    });

                    // Pos 1 / Pos 2 readout
                    Frame::new()
                        .fill(theme::BG_SURFACE)
                        .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8))
                        .inner_margin(Margin::symmetric(7, 5))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 2.0).max(120.0));
                            ui.spacing_mut().item_spacing.y = 3.0;
                            let p1_txt = state
                                .voxel
                                .schematic_pos1
                                .map(|p| format!("({}, {}, {})", p.x, p.y, p.z))
                                .unwrap_or_else(|| "—".to_string());
                            let p2_txt = state
                                .voxel
                                .schematic_pos2
                                .map(|p| format!("({}, {}, {})", p.x, p.y, p.z))
                                .unwrap_or_else(|| "—".to_string());

                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Pos 1: {p1_txt}   Pos 2: {p2_txt}"))
                                        .monospace()
                                        .size(10.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                                if state.voxel.schematic_pos1.is_some()
                                    || state.voxel.schematic_pos2.is_some()
                                {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .small_button("Clear")
                                            .on_hover_text("Clear Pos 1 / Pos 2 selection bounds")
                                            .clicked()
                                        {
                                            state.voxel.schematic_pos1 = None;
                                            state.voxel.schematic_pos2 = None;
                                        }
                                    });
                                }
                            });

                            if let (Some(p1), Some(p2)) =
                                (state.voxel.schematic_pos1, state.voxel.schematic_pos2)
                            {
                                let lo = p1.min(p2);
                                let hi = p1.max(p2);
                                let sz = hi - lo + IVec3::ONE;
                                let vol = (sz.x as i64) * (sz.y as i64) * (sz.z as i64);
                                ui.label(
                                    RichText::new(format!(
                                        "Bounds: {}×{}×{} ({vol} volume)",
                                        sz.x, sz.y, sz.z
                                    ))
                                    .size(10.5)
                                    .color(theme::TEXT_PRIMARY),
                                );
                            }
                        });

                    // Name input + Capture Selection button
                    let default_hint =
                        format!("Captured_{:02}", state.schematics.items.len() + 1);
                    let capture_ready = state.voxel.schematic_pos1.is_some()
                        && state.voxel.schematic_pos2.is_some();

                    ui.horizontal(|ui| {
                        let btn_reserve = 112.0f32;
                        let edit_w = (ui.available_width() - btn_reserve - 6.0).max(70.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut panel_ui.capture_name)
                                .hint_text(&default_hint)
                                .desired_width(edit_w),
                        );

                        let cap_resp = ui.add_enabled(
                            capture_ready,
                            egui::Button::new(
                                RichText::new("Capture Selection")
                                    .size(11.0)
                                    .strong()
                                    .color(if capture_ready {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_MUTED
                                    }),
                            )
                            .fill(if capture_ready {
                                theme::ACCENT_BLUE
                            } else {
                                theme::BG_ELEVATED
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if capture_ready {
                                    Color32::from_rgb(106, 148, 212)
                                } else {
                                    theme::BORDER_SUBTLE
                                },
                            ))
                            .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                        );
                        if cap_resp
                            .on_hover_text(
                                "Capture all non-air blocks inside Pos 1 .. Pos 2 into the library",
                            )
                            .clicked()
                            && let (Some(p1), Some(p2)) =
                                (state.voxel.schematic_pos1, state.voxel.schematic_pos2)
                        {
                            let name = if panel_ui.capture_name.trim().is_empty() {
                                default_hint.clone()
                            } else {
                                panel_ui.capture_name.trim().to_string()
                            };
                            let lo = p1.min(p2);
                            let hi = p1.max(p2);
                            state
                                .pending_commands
                                .push(StudioCommand::CaptureSchematic {
                                    name: name.clone(),
                                    min: lo,
                                    max: hi,
                                });
                            state.status_message = format!("Capturing schematic '{name}'...");
                            panel_ui.capture_name.clear();
                        }
                    });
                },
            );

            // 4. Library List (Search + Scope Chips + Management/Disk Actions + Filtered Items)
            let lib_badge = format!("{} items", state.schematics.items.len());
            theme::collapsible_section(
                ui,
                "schematics_library_section",
                "Library",
                Some((&lib_badge, PillTone::Neutral)),
                true,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // Search box + Scope filter chips (All | Built-In | Global | Project | Vanilla)
                    if panel_ui.scope_filter == SchematicScopeFilter::Vanilla {
                        theme::search_filter_bar(
                            ui,
                            &mut state.schematic_studio.vanilla_search,
                            "Search vanilla structures...",
                        );
                    } else {
                        theme::search_filter_bar(ui, &mut panel_ui.search, "Search schematics...");
                    }
                    let vanilla_count = state.schematic_studio.vanilla_structures.len();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
                        for chip in SchematicScopeFilter::ALL {
                            let active = panel_ui.scope_filter == chip;
                            let chip_text = if chip == SchematicScopeFilter::Vanilla && vanilla_count > 0 {
                                format!("Vanilla ({vanilla_count})")
                            } else {
                                chip.label().to_string()
                            };
                            let btn = egui::Button::new(
                                RichText::new(chip_text).size(10.5).color(if active {
                                    Color32::WHITE
                                } else if chip == SchematicScopeFilter::Vanilla {
                                    theme::AMBER
                                } else {
                                    theme::TEXT_SECONDARY
                                }),
                            )
                            .fill(if active {
                                if chip == SchematicScopeFilter::Vanilla {
                                    Color32::from_rgb(108, 78, 32)
                                } else {
                                    theme::ACCENT_BLUE
                                }
                            } else {
                                theme::BG_ELEVATED
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if active {
                                    if chip == SchematicScopeFilter::Vanilla {
                                        theme::AMBER
                                    } else {
                                        Color32::from_rgb(106, 148, 212)
                                    }
                                } else {
                                    theme::BORDER_SUBTLE
                                },
                            ))
                            .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8));
                            if ui.add(btn).clicked() {
                                panel_ui.scope_filter = chip;
                            }
                        }
                    });

                    // Dedicated Virtualized Vanilla Minecraft 26.3 Structure Browser
                    if panel_ui.scope_filter == SchematicScopeFilter::Vanilla {
                        draw_vanilla_structures_browser(state, ui);
                        return;
                    }

                    // Management & Persistence Bar: Rename, Duplicate, Save Global, Save Project, Import..., Export...
                    let selected_idx = state.schematics.selected.filter(|&i| i < state.schematics.items.len());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);

                        if ui
                            .add_enabled(
                                selected_idx.is_some(),
                                egui::Button::new(RichText::new("Rename").size(10.5))
                                    .fill(if panel_ui.renaming {
                                        theme::ACCENT_BLUE
                                    } else {
                                        theme::BG_ELEVATED
                                    })
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text("Rename the selected schematic")
                            .clicked()
                            && let Some(schem) = state.schematics.selected_schematic()
                        {
                            panel_ui.renaming = !panel_ui.renaming;
                            if panel_ui.renaming {
                                panel_ui.rename_buf = schem.name.clone();
                                panel_ui.focus_rename_next = true;
                            }
                        }

                        if ui
                            .add_enabled(
                                selected_idx.is_some(),
                                egui::Button::new(RichText::new("Duplicate").size(10.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text("Duplicate the selected schematic into a new editable copy")
                            .clicked()
                            && let Some(new_idx) = state.schematics.duplicate_selected()
                        {
                            panel_ui.io_path_custom = false;
                            panel_ui.renaming = false;
                            if let Some(dup) = state.schematics.items.get(new_idx) {
                                state.status_message = format!("Duplicated schematic -> '{}'", dup.name);
                            }
                        }

                        if ui
                            .add_enabled(
                                selected_idx.is_some(),
                                egui::Button::new(RichText::new("Save Global").size(10.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text("Save selected schematic to the shared global library on disk")
                            .clicked()
                            && let Some(idx) = selected_idx
                        {
                            state.schematics.set_scope(idx, SchematicScope::Global);
                            state.pending_commands.push(StudioCommand::SaveSchematicToDisk {
                                schematic_index: idx,
                                to_project: false,
                            });
                            if let Some(s) = state.schematics.items.get(idx) {
                                state.status_message = format!("Saving '{}' to Global library...", s.name);
                            }
                        }

                        if ui
                            .add_enabled(
                                selected_idx.is_some(),
                                egui::Button::new(RichText::new("Save Project").size(10.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text("Save selected schematic inside the active world project")
                            .clicked()
                            && let Some(idx) = selected_idx
                        {
                            state.schematics.set_scope(idx, SchematicScope::Project);
                            state.pending_commands.push(StudioCommand::SaveSchematicToDisk {
                                schematic_index: idx,
                                to_project: true,
                            });
                            if let Some(s) = state.schematics.items.get(idx) {
                                state.status_message = format!("Saving '{}' to Project library...", s.name);
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(RichText::new("Import...").size(10.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text("Browse disk to import a .schem, .nbt, or .mcschematic.json file")
                            .clicked()
                        {
                            state
                                .pending_commands
                                .push(StudioCommand::BrowseImportSchematicFile);
                            state.status_message =
                                "Select a .schem, .nbt, or .mcschematic.json file to import...".to_string();
                        }

                        if ui
                            .add_enabled(
                                selected_idx.is_some(),
                                egui::Button::new(RichText::new("Export...").size(10.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CHIP_RADIUS_U8)),
                            )
                            .on_hover_text("Browse disk to export the selected schematic (.schem / .nbt / .json)")
                            .clicked()
                            && let Some(idx) = selected_idx
                        {
                            state
                                .pending_commands
                                .push(StudioCommand::BrowseExportSchematicFile { schematic_index: idx });
                            if let Some(s) = state.schematics.items.get(idx) {
                                state.status_message = format!("Exporting schematic '{}'...", s.name);
                            }
                        }
                    });

                    // Inline Rename field when active
                    if panel_ui.renaming {
                        if selected_idx.is_none() {
                            panel_ui.renaming = false;
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let edit_w = (ui.available_width() - 96.0).max(80.0);
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut panel_ui.rename_buf)
                                        .desired_width(edit_w)
                                        .hint_text("New schematic name..."),
                                );
                                if panel_ui.focus_rename_next {
                                    resp.request_focus();
                                    panel_ui.focus_rename_next = false;
                                }
                                let enter_commit =
                                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                let esc_cancel = ui.input(|i| i.key_pressed(Key::Escape));
                                if enter_commit || ui.small_button("Apply").clicked() {
                                    let next_name = panel_ui.rename_buf.trim().to_string();
                                    if state.schematics.rename_selected(&next_name) {
                                        panel_ui.io_path_custom = false;
                                        state.status_message = format!("Renamed schematic to '{next_name}'");
                                    }
                                    panel_ui.renaming = false;
                                } else if esc_cancel || ui.small_button("Cancel").clicked() {
                                    panel_ui.renaming = false;
                                }
                            });
                        }
                    }

                    if state.schematics.items.is_empty() {
                        theme::empty_state_card(
                            ui,
                            "No schematics in library",
                            "Use New Staging Pad or Mark Area in 3D to capture a build, or import a .schem / .nbt / .mcschematic.json file.",
                            None,
                        );
                        return;
                    }

                    let q_lower = panel_ui.search.trim().to_ascii_lowercase();
                    let filtered_indices: Vec<usize> = state
                        .schematics
                        .items
                        .iter()
                        .enumerate()
                        .filter(|(idx, schem)| {
                            let scope = state.schematics.scope_of(*idx);
                            if !panel_ui.scope_filter.matches(scope) {
                                return false;
                            }
                            if q_lower.is_empty() {
                                return true;
                            }
                            schem.name.to_ascii_lowercase().contains(&q_lower)
                                || schem.id.to_ascii_lowercase().contains(&q_lower)
                                || schem.author.to_ascii_lowercase().contains(&q_lower)
                        })
                        .map(|(idx, _)| idx)
                        .collect();

                    if filtered_indices.is_empty() {
                        if theme::empty_state_card(
                            ui,
                            "No Matching Schematics",
                            "No schematics match the active scope chip or search filter.",
                            Some("Reset Filters"),
                        ) {
                            panel_ui.search.clear();
                            panel_ui.scope_filter = SchematicScopeFilter::All;
                        }
                        return;
                    }

                    let mut next_selected = state.schematics.selected;
                    let mut remove_idx: Option<usize> = None;

                    ScrollArea::vertical()
                        .id_salt("schematics_library_list")
                        .max_height(220.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let row_w = ui.available_width().max(130.0);

                            for idx in filtered_indices {
                                let schem = &state.schematics.items[idx];
                                let scope = state.schematics.scope_of(idx);
                                let (badge_txt, badge_bg, badge_fg) = scope_badge_meta(scope);
                                let is_selected = state.schematics.selected == Some(idx);
                                let [sx, sy, sz] = schem.size;
                                let meta = format!("{}×{}×{} · {} blk", sx, sy, sz, schem.block_count());
                                let thumb_key = schematic_thumb_key(schem);
                                let thumb_tex = state
                                    .schematic_preview
                                    .thumbnails
                                    .get(&thumb_key)
                                    .copied();

                                let (row_rect, row_resp) = ui.allocate_exact_size(
                                    Vec2::new(row_w, 48.0),
                                    Sense::click(),
                                );

                                let del_rect = Rect::from_center_size(
                                    Pos2::new(row_rect.right() - 14.0, row_rect.center().y),
                                    Vec2::splat(16.0),
                                );
                                let del_resp = ui.interact(
                                    del_rect,
                                    ui.scope_id().with(("schem_del", idx)),
                                    Sense::click(),
                                );

                                if ui.is_rect_visible(row_rect) {
                                    if thumb_tex.is_none() {
                                        state.schematic_preview.request_thumbnail(thumb_key);
                                    }

                                    let hovered = row_resp.hovered() && !del_resp.hovered();
                                    let (fill, stroke) = if is_selected {
                                        (
                                            theme::ACCENT_BLUE_FILL,
                                            Stroke::new(1.0, theme::ACCENT_BLUE),
                                        )
                                    } else if hovered {
                                        (theme::BG_HOVER, Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    } else {
                                        (theme::BG_SURFACE, Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    };
                                    let p = ui.painter();
                                    p.rect(
                                        row_rect,
                                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                                        fill,
                                        stroke,
                                        StrokeKind::Inside,
                                    );

                                    // Left 40×40 real GPU 3D thumbnail frame (falls back to schematic glyph until GPU renders)
                                    let thumb_rect = Rect::from_min_size(
                                        Pos2::new(row_rect.left() + 4.0, row_rect.top() + 4.0),
                                        Vec2::splat(40.0),
                                    );
                                    p.rect(
                                        thumb_rect,
                                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                                        Color32::from_rgb(26, 28, 34),
                                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                                        StrokeKind::Inside,
                                    );
                                    if let Some(tex_id) = thumb_tex {
                                        p.image(
                                            tex_id,
                                            thumb_rect.shrink(1.0),
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    } else {
                                        theme::paint_schematic(
                                            p,
                                            thumb_rect.shrink(9.0),
                                            if is_selected {
                                                Color32::WHITE
                                            } else {
                                                theme::ACCENT_BLUE
                                            },
                                        );
                                    }

                                    // Compact scope badge immediately left of the delete X
                                    let badge_w = 46.0f32;
                                    let badge_rect = Rect::from_min_size(
                                        Pos2::new(del_rect.left() - badge_w - 4.0, row_rect.center().y - 7.5),
                                        Vec2::new(badge_w, 15.0),
                                    );
                                    p.rect(
                                        badge_rect,
                                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                                        badge_bg,
                                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                                        StrokeKind::Inside,
                                    );
                                    p.text(
                                        badge_rect.center(),
                                        Align2::CENTER_CENTER,
                                        badge_txt,
                                        FontId::proportional(9.0),
                                        badge_fg,
                                    );

                                    let text_left = thumb_rect.right() + 7.0;
                                    let text_right = (badge_rect.left() - 6.0).max(text_left + 32.0);
                                    let text_clip = Rect::from_min_max(
                                        Pos2::new(text_left, row_rect.top() + 3.0),
                                        Pos2::new(text_right, row_rect.bottom() - 3.0),
                                    );
                                    p.with_clip_rect(text_clip).text(
                                        Pos2::new(text_left, row_rect.top() + 16.0),
                                        Align2::LEFT_CENTER,
                                        &schem.name,
                                        FontId::proportional(11.5),
                                        if is_selected {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_PRIMARY
                                        },
                                    );
                                    p.with_clip_rect(text_clip).text(
                                        Pos2::new(text_left, row_rect.bottom() - 14.0),
                                        Align2::LEFT_CENTER,
                                        meta,
                                        FontId::monospace(9.5),
                                        if is_selected {
                                            Color32::from_rgb(198, 218, 246)
                                        } else {
                                            theme::TEXT_MUTED
                                        },
                                    );

                                    let del_col = if del_resp.hovered() {
                                        theme::DANGER_RED
                                    } else {
                                        theme::TEXT_MUTED
                                    };
                                    theme::paint_close_x(p, del_rect.shrink(3.0), del_col);
                                }

                                let schem_id_for_open = schem.id.clone();
                                let schem_name_for_tip = schem.name.clone();
                                if del_resp
                                    .on_hover_text(format!("Remove '{schem_name_for_tip}' from library"))
                                    .clicked()
                                {
                                    remove_idx = Some(idx);
                                } else if row_resp.double_clicked() {
                                    next_selected = Some(idx);
                                    panel_ui.io_path_custom = false;
                                    panel_ui.renaming = false;
                                    state.schematic_preview.needs_render = true;
                                    state.schematic_studio.active_schematic_id =
                                        Some(schem_id_for_open);
                                    state.schematic_studio.needs_render = true;
                                    state.pending_open_schematic_studio = true;
                                    state.status_message = format!(
                                        "Opening '{schem_name_for_tip}' in Blueprint Studio..."
                                    );
                                } else if row_resp
                                    .on_hover_text("Click to preview · Double-click to open in Blueprint Studio")
                                    .clicked()
                                {
                                    next_selected = Some(idx);
                                    panel_ui.io_path_custom = false;
                                    panel_ui.renaming = false;
                                    state.schematic_preview.needs_render = true;
                                }
                            }
                        });

                    state.schematics.selected = next_selected;
                    if let Some(idx) = remove_idx
                        && idx < state.schematics.items.len()
                    {
                        let scope = state.schematics.scope_of(idx);
                        state
                            .schematics
                            .scopes
                            .resize(state.schematics.items.len(), SchematicScope::Global);
                        let removed = state.schematics.items.remove(idx);
                        state.schematics.scopes.remove(idx);
                        if state.schematics.items.is_empty() {
                            state.schematics.selected = None;
                        } else if let Some(sel) = state.schematics.selected {
                            if sel == idx {
                                state.schematics.selected =
                                    Some(idx.min(state.schematics.items.len() - 1));
                            } else if sel > idx {
                                state.schematics.selected = Some(sel - 1);
                            }
                        }
                        if matches!(scope, SchematicScope::Global | SchematicScope::Project) {
                            state
                                .pending_commands
                                .push(StudioCommand::DeleteSchematicFromDisk {
                                    schematic_id: removed.id.clone(),
                                    scope,
                                });
                        }
                        panel_ui.io_path_custom = false;
                        panel_ui.renaming = false;
                        state.status_message =
                            format!("Removed schematic '{}' from library", removed.name);
                    }
                },
            );

            // 5. Collapsible Materials Breakdown for the Selected Schematic
            if let Some(selected_schem) = state.schematics.selected_schematic() {
                let materials = selected_schem.material_counts(None, None);
                let mat_badge = format!("{} types", materials.len());
                theme::collapsible_section(
                    ui,
                    "schematics_materials_breakdown",
                    "Materials Breakdown",
                    Some((&mat_badge, PillTone::Neutral)),
                    false,
                    |ui| {
                        if materials.is_empty() {
                            ui.small(
                                RichText::new("Selected schematic has no non-air blocks.")
                                    .color(theme::TEXT_MUTED),
                            );
                            return;
                        }
                        ScrollArea::vertical()
                            .id_salt("schematics_materials_scroll")
                            .max_height(148.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for (block_state, count) in &materials {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (icon_r, _) =
                                            ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                        draw_block_icon(
                                            ui.painter(),
                                            icon_r,
                                            block_state,
                                            &state.block_icons,
                                        );
                                        let label = block_display_name(block_state);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(label)
                                                    .size(11.0)
                                                    .color(theme::TEXT_PRIMARY),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(block_state);
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("{count}"))
                                                        .monospace()
                                                        .size(10.5)
                                                        .color(theme::TEXT_SECONDARY),
                                                );
                                            },
                                        );
                                    });
                                }
                            });
                    },
                );
            }

            // 6. Advanced Path I/O Collapsible Section (manual path input + legacy dir scan)
            theme::collapsible_section(
                ui,
                "schematics_import_export",
                "Advanced Path I/O",
                Some((".schem · .nbt · .json", PillTone::Neutral)),
                false,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // Format selector row
                    theme::property_row(ui, "Format", Some("Target file format for schematic export"), |ui, w| {
                        let prev_fmt = panel_ui.io_format;
                        egui::ComboBox::from_id_salt("schematics_io_format_combo")
                            .width((w - 4.0).max(96.0))
                            .selected_text(panel_ui.io_format.label())
                            .show_ui(ui, |ui| {
                                for fmt in SchematicFileFormat::ALL {
                                    ui.selectable_value(&mut panel_ui.io_format, fmt, fmt.label());
                                }
                            });
                        if panel_ui.io_format != prev_fmt {
                            panel_ui.io_path_custom = false;
                            panel_ui.io_path = default_export_path(
                                &state.schematics.default_dir,
                                &active_name,
                                panel_ui.io_format,
                            );
                            panel_ui.last_auto_key =
                                format!("{}::{}", active_name, panel_ui.io_format.extension());
                        }
                    });

                    // Path input
                    theme::property_row(
                        ui,
                        "File Path",
                        Some("Supports .schem (Sponge v2), .nbt (MC Structure), and .mcschematic.json"),
                        |ui, w| {
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut panel_ui.io_path)
                                    .desired_width((w - 4.0).max(80.0))
                                    .font(FontId::monospace(10.5)),
                            );
                            if resp.changed() {
                                panel_ui.io_path_custom = true;
                            }
                        },
                    );

                    // Action buttons: Export, Import File, Scan .local/schematics
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;

                        let path_trimmed = panel_ui.io_path.trim().to_string();
                        let can_export =
                            state.schematics.selected_schematic().is_some() && !path_trimmed.is_empty();
                        if ui
                            .add_enabled(
                                can_export,
                                egui::Button::new(
                                    RichText::new("Export")
                                        .size(11.5)
                                        .strong()
                                        .color(if can_export {
                                            Color32::WHITE
                                        } else {
                                            theme::TEXT_MUTED
                                        }),
                                )
                                .fill(if can_export {
                                    theme::ACCENT_BLUE
                                } else {
                                    theme::BG_ELEVATED
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if can_export {
                                        Color32::from_rgb(106, 148, 212)
                                    } else {
                                        theme::BORDER_SUBTLE
                                    },
                                ))
                                .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                            )
                            .on_hover_text("Export the selected schematic to the path above")
                            .clicked()
                            && let Some(schem) = state.schematics.selected_schematic().cloned()
                        {
                            let path = PathBuf::from(&path_trimmed);
                            if let Some(parent) = path.parent()
                                && !parent.as_os_str().is_empty()
                            {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            match schem.export_to_path(&path) {
                                Ok(()) => {
                                    state.status_message = format!(
                                        "Exported '{}' ({} blocks) -> {}",
                                        schem.name,
                                        schem.block_count(),
                                        path.display()
                                    );
                                }
                                Err(err) => {
                                    state.status_message = format!("Schematic export error: {err}");
                                }
                            }
                        }

                        if ui
                            .add_enabled(
                                !path_trimmed.is_empty(),
                                egui::Button::new(RichText::new("Import File").size(11.5))
                                    .fill(theme::BG_ELEVATED)
                                    .stroke(Stroke::new(1.0, theme::BORDER_SUBTLE))
                                    .corner_radius(CornerRadius::same(theme::CORNER_RADIUS_U8)),
                            )
                            .on_hover_text(
                                "Import a .schem, .nbt, or .mcschematic.json file into the library",
                            )
                            .clicked()
                        {
                            let path = PathBuf::from(&path_trimmed);
                            match Schematic::import_from_path(&path) {
                                Ok(schem) => {
                                    let name = schem.name.clone();
                                    let count = schem.block_count();
                                    state.schematics.add_or_replace(schem);
                                    panel_ui.io_path_custom = false;
                                    state.status_message =
                                        format!("Imported schematic '{name}' ({count} blocks)");
                                }
                                Err(err) => {
                                    state.status_message = format!("Schematic import error: {err}");
                                }
                            }
                        }

                        if theme::styled_button(
                            ui,
                            "Scan .local/schematics",
                            ButtonRole::Secondary,
                        )
                        .on_hover_text("Scan default schematic folder and load all valid files")
                        .clicked()
                        {
                            let dir = state.schematics.default_dir.clone();
                            match scan_schematics_directory(state, &dir) {
                                Ok((0, 0)) => {
                                    state.status_message = format!(
                                        "Scanned {} — no schematic files found yet",
                                        dir.display()
                                    );
                                }
                                Ok((imported, 0)) => {
                                    state.status_message = format!(
                                        "Scanned {} — loaded {imported} schematic(s)",
                                        dir.display()
                                    );
                                }
                                Ok((imported, errs)) => {
                                    state.status_message = format!(
                                        "Scanned {} — loaded {imported} ({errs} skipped)",
                                        dir.display()
                                    );
                                }
                                Err(err) => {
                                    state.status_message = format!("Scan error: {err}");
                                }
                            }
                        }
                    });
                },
            );
        });

    ui.ctx().data_mut(|d| d.insert_temp(ui_state_id, panel_ui));
}

/// Renders the lazy, virtualized Vanilla Minecraft 26.3 structure browser (`1,511+` structures at 120 FPS).
fn draw_vanilla_structures_browser(state: &mut StudioState, ui: &mut egui::Ui) {
    let total = state.schematic_studio.vanilla_structures.len();
    if total == 0 {
        theme::empty_state_card(
            ui,
            "No Vanilla Structures Indexed Yet",
            "Vanilla Minecraft 26.3 .nbt structures load lazily from .local/prepared-26.3 once resources are prepared.",
            None,
        );
        return;
    }

    // Build deduplicated sorted category list
    let mut categories: Vec<String> = Vec::new();
    for entry in &state.schematic_studio.vanilla_structures {
        if categories.last().is_none_or(|prev| prev != &entry.category)
            && !categories.contains(&entry.category)
        {
            categories.push(entry.category.clone());
        }
    }
    categories.sort();

    // Filter entries by category and search query
    let active_cat = state.schematic_studio.vanilla_category.clone();
    let q_lower = state
        .schematic_studio
        .vanilla_search
        .trim()
        .to_ascii_lowercase();
    let filtered_indices: Vec<usize> = state
        .schematic_studio
        .vanilla_structures
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if !active_cat.is_empty() && e.category != active_cat {
                return false;
            }
            if q_lower.is_empty() {
                return true;
            }
            e.display_name.to_ascii_lowercase().contains(&q_lower)
                || e.category.to_ascii_lowercase().contains(&q_lower)
                || e.rel_id.to_ascii_lowercase().contains(&q_lower)
        })
        .map(|(i, _)| i)
        .collect();

    // Category dropdown + filtered match count
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let selected_label = if state.schematic_studio.vanilla_category.is_empty() {
            "All Categories".to_string()
        } else {
            state.schematic_studio.vanilla_category.clone()
        };
        let combo_w = (ui.available_width() - 78.0).clamp(100.0, 210.0);
        egui::ComboBox::from_id_salt("schematics_vanilla_category_combo")
            .width(combo_w)
            .selected_text(RichText::new(selected_label).size(10.5))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        state.schematic_studio.vanilla_category.is_empty(),
                        format!("All Categories ({total})"),
                    )
                    .clicked()
                {
                    state.schematic_studio.vanilla_category.clear();
                }
                for cat in &categories {
                    let is_sel = state.schematic_studio.vanilla_category == *cat;
                    if ui.selectable_label(is_sel, cat).clicked() {
                        state.schematic_studio.vanilla_category = cat.clone();
                    }
                }
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} / {}", filtered_indices.len(), total))
                    .monospace()
                    .size(9.5)
                    .color(theme::TEXT_MUTED),
            );
        });
    });

    if filtered_indices.is_empty() {
        if theme::empty_state_card(
            ui,
            "No Matching Vanilla Structures",
            "No structures match the active category or search filter.",
            Some("Reset Filters"),
        ) {
            state.schematic_studio.vanilla_search.clear();
            state.schematic_studio.vanilla_category.clear();
        }
        return;
    }

    let mut pending_load: Option<(PathBuf, String, bool)> = None;
    let row_h = 42.0f32;
    let row_w = ui.available_width().max(160.0);

    ScrollArea::vertical()
        .id_salt("schematics_vanilla_browser_scroll")
        .max_height(260.0)
        .auto_shrink([false, true])
        .show_rows(ui, row_h, filtered_indices.len(), |ui, row_range| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for pos in row_range {
                let entry = &state.schematic_studio.vanilla_structures[filtered_indices[pos]];
                let (row_rect, row_resp) =
                    ui.allocate_exact_size(Vec2::new(row_w, row_h - 3.0), Sense::click());

                let studio_btn_w = 46.0f32;
                let load_btn_w = 38.0f32;
                let btn_h = 22.0f32;
                let btn_y = row_rect.center().y - btn_h * 0.5;
                let studio_rect = Rect::from_min_size(
                    Pos2::new(row_rect.right() - studio_btn_w - 5.0, btn_y),
                    Vec2::new(studio_btn_w, btn_h),
                );
                let load_rect = Rect::from_min_size(
                    Pos2::new(studio_rect.left() - load_btn_w - 4.0, btn_y),
                    Vec2::new(load_btn_w, btn_h),
                );

                let load_resp = ui.interact(
                    load_rect,
                    ui.scope_id().with(("vanilla_load", pos)),
                    Sense::click(),
                );
                let studio_resp = ui.interact(
                    studio_rect,
                    ui.scope_id().with(("vanilla_studio", pos)),
                    Sense::click(),
                );

                if ui.is_rect_visible(row_rect) {
                    let p = ui.painter();
                    let row_hovered =
                        row_resp.hovered() && !load_resp.hovered() && !studio_resp.hovered();
                    p.rect(
                        row_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        if row_hovered {
                            theme::BG_HOVER
                        } else {
                            theme::BG_SURFACE
                        },
                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );

                    // Left clipped text block: Display Name + Category badge
                    let text_left = row_rect.left() + 7.0;
                    let text_right = (load_rect.left() - 6.0).max(text_left + 32.0);
                    let text_clip = Rect::from_min_max(
                        Pos2::new(text_left, row_rect.top() + 2.0),
                        Pos2::new(text_right, row_rect.bottom() - 2.0),
                    );
                    let cp = p.with_clip_rect(text_clip);
                    cp.text(
                        Pos2::new(text_left, row_rect.top() + 12.0),
                        Align2::LEFT_CENTER,
                        &entry.display_name,
                        FontId::proportional(11.0),
                        theme::TEXT_PRIMARY,
                    );

                    // Category badge pill under display name
                    let cat_galley = cp.layout_no_wrap(
                        entry.category.clone(),
                        FontId::proportional(9.0),
                        theme::AMBER,
                    );
                    let cat_rect = Rect::from_min_size(
                        Pos2::new(text_left, row_rect.bottom() - 16.0),
                        Vec2::new(cat_galley.size().x + 8.0, 13.0),
                    );
                    cp.rect(
                        cat_rect,
                        CornerRadius::same(2),
                        Color32::from_rgb(60, 48, 28),
                        Stroke::new(1.0, theme::BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );
                    cp.galley(cat_rect.min + Vec2::new(4.0, 1.5), cat_galley, theme::AMBER);

                    // Load button
                    p.rect(
                        load_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        if load_resp.hovered() {
                            theme::BG_HOVER
                        } else {
                            theme::BG_ELEVATED
                        },
                        Stroke::new(
                            1.0,
                            if load_resp.hovered() {
                                theme::BORDER_STRONG
                            } else {
                                theme::BORDER_SUBTLE
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    p.text(
                        load_rect.center(),
                        Align2::CENTER_CENTER,
                        "Load",
                        FontId::proportional(9.8),
                        theme::TEXT_PRIMARY,
                    );

                    // Studio button
                    p.rect(
                        studio_rect,
                        CornerRadius::same(theme::CHIP_RADIUS_U8),
                        if studio_resp.hovered() {
                            Color32::from_rgb(86, 134, 204)
                        } else {
                            theme::ACCENT_BLUE
                        },
                        Stroke::new(1.0, Color32::from_rgb(106, 148, 212)),
                        StrokeKind::Inside,
                    );
                    p.text(
                        studio_rect.center(),
                        Align2::CENTER_CENTER,
                        "Studio",
                        FontId::proportional(9.8),
                        Color32::WHITE,
                    );
                }

                if studio_resp
                    .on_hover_text(format!(
                        "Load '{}' and open directly in Blueprint Studio",
                        entry.display_name
                    ))
                    .clicked()
                    || row_resp
                        .on_hover_text(format!(
                            "{}\nID: {}\nDouble-click to open in Blueprint Studio",
                            entry.display_name, entry.rel_id
                        ))
                        .double_clicked()
                {
                    pending_load = Some((entry.path.clone(), entry.display_name.clone(), true));
                } else if load_resp
                    .on_hover_text(format!("Load '{}' into Schematics Library", entry.display_name))
                    .clicked()
                {
                    pending_load = Some((entry.path.clone(), entry.display_name.clone(), false));
                }
            }
        });

    if let Some((path, name, open_in_studio)) = pending_load {
        state
            .pending_commands
            .push(StudioCommand::LoadVanillaStructure {
                path,
                open_in_studio,
            });
        state.status_message = if open_in_studio {
            format!("Loading vanilla structure '{name}' into Blueprint Studio...")
        } else {
            format!("Loading vanilla structure '{name}' into library...")
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_panel_once(state: &mut StudioState, width: f32, height: f32) {
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_schematics_panel(state, ui);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn headless_renders_starter_schematics_empty_selection_and_active_bounds() {
        // 1. Starter schematics (all 4 built-ins + rotations/flips) at narrow and wide dock widths
        let mut state = StudioState::default();
        assert!(state.schematics.items.len() >= 4);
        for rot in 0..4u8 {
            state.voxel.schematic_rotation = rot;
            state.voxel.schematic_flip_x = rot % 2 == 1;
            state.voxel.schematic_flip_z = rot >= 2;
            run_panel_once(&mut state, 280.0, 640.0);
        }
        run_panel_once(&mut state, 420.0, 760.0);

        // 2. Active Pos 1 / Pos 2 bounds
        state.voxel.schematic_pos1 = Some(IVec3::new(0, 64, 0));
        state.voxel.schematic_pos2 = Some(IVec3::new(15, 79, 15));
        run_panel_once(&mut state, 300.0, 700.0);

        // 3. Empty selection (`selected = None`) and empty library
        state.schematics.selected = None;
        run_panel_once(&mut state, 300.0, 640.0);

        state.schematics.items.clear();
        run_panel_once(&mut state, 300.0, 640.0);
    }

    #[test]
    fn preview_subsampling_caps_large_schematics_at_1500_voxels() {
        let big = Schematic::from_world_blocks(
            "Giant Cube",
            IVec3::ZERO,
            IVec3::new(19, 19, 19), // 8000 solid blocks
            |_| "minecraft:stone_bricks".to_string(),
        );
        assert_eq!(big.block_count(), 8000);
        let sampled = sample_preview_voxels(&big);
        assert!(sampled.len() <= MAX_PREVIEW_VOXELS);
        assert_eq!(sampled.len(), MAX_PREVIEW_VOXELS);

        // Medium hollow-cullable cube (15x15x15 = 3375 blocks -> 1178 surface blocks <= 1500)
        let med = Schematic::from_world_blocks(
            "Medium Cube",
            IVec3::ZERO,
            IVec3::new(14, 14, 14),
            |_| "minecraft:oak_planks".to_string(),
        );
        let sampled_med = sample_preview_voxels(&med);
        assert!(sampled_med.len() <= MAX_PREVIEW_VOXELS);
        assert!(sampled_med.len() < med.block_count());
    }

    #[test]
    fn staging_pad_origin_and_directory_scan_round_trip() {
        let mut state = StudioState::default();
        state.telemetry.in_world = true;
        state.telemetry.player_pos = Vec3::new(10.2, 64.0, -4.4);
        assert_eq!(staging_pad_origin(&state), IVec3::new(2, 63, -12));

        let temp_dir = std::env::temp_dir().join(format!(
            "mc_studio_schem_panel_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).expect("create temp dir");

        let mut custom = state.schematics.items[0].clone();
        custom.name = "Scanned Gate".to_string();
        custom.id = "scanned_gate".to_string();
        let export_path = PathBuf::from(default_export_path(
            &temp_dir,
            &custom.name,
            SchematicFileFormat::SpongeSchem,
        ));
        custom.export_to_path(&export_path).expect("export .schem");

        let (imported, errs) = scan_schematics_directory(&mut state, &temp_dir).expect("scan dir");
        assert_eq!(imported, 1);
        assert_eq!(errs, 0);
        assert!(state.schematics.find_by_name("Scanned Gate").is_some());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn scope_filter_badges_and_materials_breakdown_work_cleanly() {
        assert!(SchematicScopeFilter::All.matches(SchematicScope::BuiltIn));
        assert!(SchematicScopeFilter::BuiltIn.matches(SchematicScope::BuiltIn));
        assert!(SchematicScopeFilter::BuiltIn.matches(SchematicScope::VanillaStructure));
        assert!(!SchematicScopeFilter::Global.matches(SchematicScope::BuiltIn));
        assert!(SchematicScopeFilter::Global.matches(SchematicScope::Global));
        assert!(SchematicScopeFilter::Project.matches(SchematicScope::Project));

        let mut state = StudioState::default();
        let dup_idx = state
            .schematics
            .duplicate_selected()
            .expect("duplicate starter schematic");
        state.schematics.set_scope(dup_idx, SchematicScope::Project);
        assert_eq!(state.schematics.scope_of(dup_idx), SchematicScope::Project);
        assert!(state.schematics.rename_selected("Project Gatehouse"));
        assert_eq!(
            state.schematics.selected_schematic().unwrap().name,
            "Project Gatehouse"
        );
        let mats = state
            .schematics
            .selected_schematic()
            .unwrap()
            .material_counts(None, None);
        assert!(!mats.is_empty());

        // Render enhanced panel headlessly with Global/Project items & materials breakdown
        run_panel_once(&mut state, 310.0, 720.0);
    }

    #[test]
    fn vanilla_tab_virtualizes_1511_entries_and_studio_tab_opens_alongside_viewport() {
        use super::super::command_palette::{PaletteAction, build_palette_items, rank_palette_items};
        use super::super::{PRIMARY_VIEWPORT_ID, StudioTab};
        use studio_world::VanillaStructureEntry;

        let mut state = StudioState::default();
        let categories = [
            "Village · Plains",
            "Ancient City",
            "Bastion",
            "Trial Chambers",
            "End City",
            "Woodland Mansion",
        ];
        state.schematic_studio.vanilla_structures = (0..1511)
            .map(|i| {
                let cat = categories[i % categories.len()];
                VanillaStructureEntry {
                    rel_id: format!("cat_{}/structure_{i:04}", i % categories.len()),
                    category: cat.to_string(),
                    display_name: format!("Vanilla Structure {i:04}"),
                    path: PathBuf::from(format!("data/minecraft/structure/struct_{i:04}.nbt")),
                }
            })
            .collect();

        // Render vanilla browser headlessly directly with all 1,511 entries + category/search filters
        let ctx = egui::Context::default();
        theme::apply_theme(&ctx);
        let ui_state_id = Id::unique("studio_schematics_panel_ui_state");
        ctx.data_mut(|d| {
            d.insert_temp(
                ui_state_id,
                SchematicsPanelUiState {
                    scope_filter: SchematicScopeFilter::Vanilla,
                    ..Default::default()
                },
            );
        });
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 720.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_schematics_panel(&mut state, ui);
            });
        });
        out.textures_delta.clear();

        state.schematic_studio.vanilla_category = "Ancient City".to_string();
        state.schematic_studio.vanilla_search = "0001".to_string();
        let mut out2 = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                draw_schematics_panel(&mut state, ui);
            });
        });
        out2.textures_delta.clear();

        // Opening SchematicStudio docks it in the same hero leaf as Viewport(0) without disturbing Outliner/Workbench
        assert!(state.dock_state.find_tab(&StudioTab::SchematicStudio).is_none());
        let vp_loc_before = state
            .dock_state
            .find_tab(&StudioTab::Viewport(PRIMARY_VIEWPORT_ID))
            .expect("Viewport(0) present");
        let wb_loc_before = state
            .dock_state
            .find_tab(&StudioTab::Workbench)
            .expect("Workbench present");

        state.open_schematic_studio();
        let studio_loc = state
            .dock_state
            .find_tab(&StudioTab::SchematicStudio)
            .expect("SchematicStudio opened");
        assert_eq!(studio_loc.surface, vp_loc_before.surface);
        assert_eq!(studio_loc.node, vp_loc_before.node);
        assert_eq!(
            state.dock_state.find_tab(&StudioTab::Workbench).map(|l| l.node),
            Some(wb_loc_before.node)
        );
        assert!(state.schematic_studio.active_schematic_id.is_some());

        // Command Palette discovers "Open Schematic & Blueprint Studio"
        let items = build_palette_items(&state);
        let ranked = rank_palette_items(&items, "Open Schematic & Blueprint Studio");
        assert!(
            ranked
                .iter()
                .any(|it| it.action == PaletteAction::FocusPanel(StudioTab::SchematicStudio))
        );
    }
}
