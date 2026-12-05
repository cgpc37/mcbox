//! Bridge between Horizon's Minecraft 26.3 [`BlockRegistry`] / [`RenderAssets`] and
//! `studio-world`'s renderer-agnostic [`BlockCatalog`] + baked isometric icon atlas.
//!
//! Reads block textures exclusively from the user's runtime [`RenderAssets`] — never embeds
//! or copies Mojang assets into the repository.

#![allow(dead_code)]

use glam::Vec3;
use horizon_assets::model::Direction;
use horizon_client_render::{
    assets::{Assets, RenderAssets},
    block_sprites::fluid_faces,
    mesher::{MeshTables, TintSource},
    models::catalog::BakedFace,
};
use horizon_core::position::BlockPos;
use horizon_world::registry::{BlockRegistry, BlockStateId};
use std::collections::{BTreeMap, HashMap};
use studio_world::catalog::{
    BlockCatalog, BlockEntry, BlockStateSpec, PropertyKind, PropertySchema, classify, display_name,
    is_plant_or_flat_sprite, strip_namespace,
};

/// Single-texture RGBA8 atlas containing baked isometric (and flat-sprite) block icons
/// ready to upload to `egui` / `egui-wgpu`.
#[derive(Clone, Debug)]
pub struct BakedIconAtlas {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Normalized `[u0, v0, u1, v1]` texture coordinates in `0.0..=1.0`, keyed by canonical
    /// block ID (e.g. `"minecraft:oak_stairs"`).
    pub uv: BTreeMap<String, [f32; 4]>,
}

impl BakedIconAtlas {
    /// Converts this atlas into an [`egui::ColorImage`] for direct upload via `Context::load_texture`.
    pub fn to_color_image(&self) -> egui::ColorImage {
        egui::ColorImage::from_rgba_unmultiplied(
            [self.width as usize, self.height as usize],
            &self.rgba,
        )
    }

    /// Returns the `egui::Rect` UV box for `id`, if baked into this atlas.
    pub fn egui_uv(&self, id: &str) -> Option<egui::Rect> {
        let [u0, v0, u1, v1] = *self.uv.get(id)?;
        Some(egui::Rect::from_min_max(
            egui::pos2(u0, v0),
            egui::pos2(u1, v1),
        ))
    }

    /// Builds a lookup table suitable for `StudioState.block_icons` once the atlas texture
    /// has been registered under `tex_id`.
    pub fn icon_map(&self, tex_id: egui::TextureId) -> BTreeMap<String, (egui::TextureId, egui::Rect)> {
        self.uv
            .iter()
            .map(|(id, &[u0, v0, u1, v1])| {
                (
                    id.clone(),
                    (
                        tex_id,
                        egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1)),
                    ),
                )
            })
            .collect()
    }
}

/// Enumerates ALL blocks in Horizon's live Minecraft 26.3 [`BlockRegistry`] along with every
/// property's allowed value set and default state, returning a renderer-agnostic [`BlockCatalog`].
///
/// Runs in a single O(N) linear scan over all block states so startup cost stays negligible.
pub fn build_block_catalog(registry: &BlockRegistry) -> BlockCatalog {
    struct BlockAccum {
        name: String,
        /// Property key -> ordered unique values (first-appearance / `getPossibleValues` order).
        props: BTreeMap<String, Vec<String>>,
    }

    let mut order: Vec<BlockAccum> = Vec::with_capacity(1200);
    let mut index_by_name: HashMap<String, usize> = HashMap::with_capacity(1200);

    for raw_id in 0..registry.len() as u32 {
        let Some(state) = registry.state(BlockStateId(raw_id)) else {
            continue;
        };
        let slot = if let Some(&idx) = index_by_name.get(&state.name) {
            idx
        } else {
            let idx = order.len();
            index_by_name.insert(state.name.clone(), idx);
            order.push(BlockAccum {
                name: state.name.clone(),
                props: BTreeMap::new(),
            });
            idx
        };

        let accum = &mut order[slot];
        for (k, v) in &state.properties {
            let vals = accum.props.entry(k.to_owned()).or_default();
            if !vals.iter().any(|existing| existing == v) {
                vals.push(v.to_owned());
            }
        }
    }

    // Keep natural registration order (Stone, Grass Block, Dirt, Cobblestone first) while
    // sorting invisible/technical blocks (air, cave_air, void_air, piston_head, etc.) to the end.
    let mut primary = Vec::with_capacity(order.len());
    let mut technical = Vec::new();

    for accum in order {
        let default_props: BTreeMap<String, String> = registry
            .default_state(&accum.name)
            .and_then(|id| registry.state(id))
            .map(|st| {
                st.properties
                    .iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect()
            })
            .unwrap_or_default();

        let properties: Vec<PropertySchema> = accum
            .props
            .into_iter()
            .map(|(prop_name, values)| {
                let kind = PropertyKind::infer_from_values(values.iter().map(String::as_str));
                PropertySchema {
                    name: prop_name,
                    kind,
                }
            })
            .collect();

        let entry = BlockEntry {
            display_name: display_name(&accum.name),
            category: classify(&accum.name),
            default_state: BlockStateSpec {
                id: accum.name.clone(),
                props: default_props,
            },
            id: accum.name,
            properties,
        };

        if is_technical_invisible(&entry.id) {
            technical.push(entry);
        } else {
            primary.push(entry);
        }
    }

    primary.extend(technical);
    BlockCatalog::new(primary)
}

fn is_technical_invisible(id: &str) -> bool {
    matches!(
        strip_namespace(id),
        "air"
            | "cave_air"
            | "void_air"
            | "barrier"
            | "light"
            | "structure_void"
            | "moving_piston"
            | "piston_head"
            | "bubble_column"
    )
}

/// Bakes crisp isometric 3D block icons (and flat pixel-art sprites for cross/plant blocks)
/// from Horizon's live block models and sprite atlas pixels into a single RGBA8 [`BakedIconAtlas`].
///
/// Recommended `icon_size`: `32` or `48` pixels per icon cell.
pub fn bake_block_icons(
    catalog: &BlockCatalog,
    assets: &Assets,
    render_assets: &RenderAssets,
    tables: &MeshTables,
    icon_size: u32,
) -> BakedIconAtlas {
    let tile_size = icon_size.clamp(16, 64);
    let sprite_pixels = render_assets.pixels.get();
    let sprite_size = render_assets.sprite_size.max(1);
    let sampler = SpriteSampler {
        pixels: &sprite_pixels,
        sprite_size,
        layers: render_assets.texture_layers,
    };

    // First pass: bake each block that produces visible pixels
    let mut baked_tiles: Vec<(String, Vec<u8>)> = Vec::with_capacity(catalog.entries.len());
    let mut tile_buf = vec![0u8; (tile_size * tile_size * 4) as usize];
    let mut z_buf = vec![f32::NEG_INFINITY; (tile_size * tile_size) as usize];

    for entry in &catalog.entries {
        if is_technical_invisible(&entry.id) {
            continue;
        }
        let Some(state_id) = assets.registry.default_state(&entry.id) else {
            continue;
        };

        tile_buf.fill(0);
        z_buf.fill(f32::NEG_INFINITY);

        let drew = render_block_icon(
            &entry.id,
            state_id,
            render_assets,
            tables,
            &sampler,
            tile_size,
            &mut tile_buf,
            &mut z_buf,
        );

        if drew {
            baked_tiles.push((entry.id.clone(), tile_buf.clone()));
        }
    }

    if baked_tiles.is_empty() {
        return BakedIconAtlas {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
            uv: BTreeMap::new(),
        };
    }

    // Pack tiles into a near-square RGBA atlas
    let count = baked_tiles.len() as u32;
    let cols = (count as f32).sqrt().ceil().max(1.0) as u32;
    let rows = count.div_ceil(cols).max(1);
    let width = cols * tile_size;
    let height = rows * tile_size;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let mut uv = BTreeMap::new();

    for (idx, (id, pixels)) in baked_tiles.into_iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let ox = col * tile_size;
        let oy = row * tile_size;

        for y in 0..tile_size {
            let src_start = (y * tile_size * 4) as usize;
            let dst_start = (((oy + y) * width + ox) * 4) as usize;
            let row_bytes = (tile_size * 4) as usize;
            rgba[dst_start..dst_start + row_bytes]
                .copy_from_slice(&pixels[src_start..src_start + row_bytes]);
        }

        let inv_w = 1.0 / width as f32;
        let inv_h = 1.0 / height as f32;
        uv.insert(
            id,
            [
                ox as f32 * inv_w,
                oy as f32 * inv_h,
                (ox + tile_size) as f32 * inv_w,
                (oy + tile_size) as f32 * inv_h,
            ],
        );
    }

    BakedIconAtlas {
        width,
        height,
        rgba,
        uv,
    }
}

struct SpriteSampler<'a> {
    pixels: &'a [u8],
    sprite_size: u32,
    layers: u32,
}

impl<'a> SpriteSampler<'a> {
    #[inline]
    fn sample(&self, layer: u32, u: f32, v: f32) -> [u8; 4] {
        if layer >= self.layers || !u.is_finite() || !v.is_finite() {
            return [0, 0, 0, 0];
        }
        let s = self.sprite_size;
        let tx = ((u.clamp(0.0, 0.999_99) * s as f32) as u32).min(s - 1);
        let ty = ((v.clamp(0.0, 0.999_99) * s as f32) as u32).min(s - 1);
        let stride = (s as usize) * (s as usize) * 4;
        let base = (layer as usize) * stride + ((ty * s + tx) as usize) * 4;
        if base + 4 > self.pixels.len() {
            return [0, 0, 0, 0];
        }
        [
            self.pixels[base],
            self.pixels[base + 1],
            self.pixels[base + 2],
            self.pixels[base + 3],
        ]
    }
}

/// Converts a Horizon [`TintSource`] into linear-ish `[r, g, b]` multipliers in `0.0..=1.0`
/// using lush Minecraft Overworld Plains defaults.
fn tint_rgb(tint: Option<TintSource>) -> [f32; 3] {
    match tint {
        Some(TintSource::Grass) => [0.486, 0.741, 0.420], // #7CBD6B Plains grass
        Some(TintSource::Foliage) => [0.349, 0.682, 0.188], // #59AE30 Plains foliage
        Some(TintSource::DryFoliage) => [0.639, 0.573, 0.322],
        Some(TintSource::Water) => [0.247, 0.463, 0.894], // #3F76E4 Plains water
        Some(TintSource::Fixed(rgb)) => [
            f32::from(((rgb >> 16) & 0xFF) as u8) / 255.0,
            f32::from(((rgb >> 8) & 0xFF) as u8) / 255.0,
            f32::from((rgb & 0xFF) as u8) / 255.0,
        ],
        _ => [1.0, 1.0, 1.0],
    }
}

fn find_sprite_layer(render_assets: &RenderAssets, name: &str) -> Option<u32> {
    render_assets
        .sprite_layers
        .get(name)
        .or_else(|| render_assets.sprite_layers.get(&format!("minecraft:{name}")))
        .copied()
}

#[allow(clippy::too_many_arguments)]
fn render_block_icon(
    block_id: &str,
    state_id: BlockStateId,
    render_assets: &RenderAssets,
    tables: &MeshTables,
    sampler: &SpriteSampler<'_>,
    tile_size: u32,
    tile: &mut [u8],
    z_buf: &mut [f32],
) -> bool {
    // 1. Fluids (water, lava) have no cuboid block model — synthesize a textured isometric cube.
    if let Some((tex_name, tint, translucent)) = fluid_faces(block_id)
        && let Some(layer) = find_sprite_layer(render_assets, tex_name)
    {
        let rgb = tint_rgb(tint);
        let alpha_scale = if translucent { 0.85 } else { 1.0 };
        let shaded = block_id != "minecraft:lava";
        render_synthetic_cube(
            sampler,
            layer,
            rgb,
            alpha_scale,
            shaded,
            tile_size,
            tile,
            z_buf,
        );
        return true;
    }

    let models = render_assets
        .model_catalog
        .collect(state_id, BlockPos::new(0, 0, 0))
        .unwrap_or_default();

    let faces: Vec<&BakedFace> = models.iter().flat_map(|(_, m)| m.faces.iter()).collect();

    // 2. Block-entity-only blocks (chests, signs, banners, shulker boxes, beds without static faces)
    if faces.is_empty() {
        if let Some(particle_layer) = render_assets.model_catalog.particle(state_id) {
            let rgb = tint_rgb(tables.tint_source(state_id, 0));
            render_synthetic_cube(
                sampler,
                particle_layer,
                rgb,
                1.0,
                true,
                tile_size,
                tile,
                z_buf,
            );
            return true;
        }
        return false;
    }

    // 3. Cross / flat plants & sprites (flowers, saplings, tall/short grass, ferns, mushrooms, rails)
    if is_plant_or_flat_sprite(block_id) {
        let primary = faces[0];
        let tint = if primary.quad.tint_index >= 0 {
            tint_rgb(tables.tint_source(state_id, primary.quad.tint_index))
        } else {
            [1.0, 1.0, 1.0]
        };
        if render_flat_sprite(sampler, primary.layer, tint, tile_size, tile) {
            return true;
        }
    }

    // 4. Full 3D isometric software rasterization of the actual baked Minecraft block model
    let mut drew_any = false;
    let mut translucent_faces: Vec<(f32, &BakedFace)> = Vec::new();

    // Pass 1: Opaque and alpha-cutout faces
    for &face in &faces {
        if face.translucent {
            let avg_z = average_iso_depth(&face.quad.positions);
            translucent_faces.push((avg_z, face));
            continue;
        }
        let tint = if face.quad.tint_index >= 0 {
            tint_rgb(tables.tint_source(state_id, face.quad.tint_index))
        } else {
            [1.0, 1.0, 1.0]
        };
        // Thin interior cutout planes (chains, bars, vines) draw two-sided; solid & cube-cull faces cull backfaces
        let double_sided = !face.opaque && face.quad.cull.is_none();
        if rasterize_quad(
            &face.quad.positions,
            &face.quad.uv,
            face.quad.facing,
            face.quad.shade,
            face.layer,
            tint,
            1.0,
            false,
            double_sided,
            sampler,
            tile_size,
            tile,
            z_buf,
        ) {
            drew_any = true;
        }
    }

    // Pass 2: Translucent faces sorted back-to-front (glass, stained glass, ice, honey, slime)
    translucent_faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, face) in translucent_faces {
        let tint = if face.quad.tint_index >= 0 {
            tint_rgb(tables.tint_source(state_id, face.quad.tint_index))
        } else {
            [1.0, 1.0, 1.0]
        };
        if rasterize_quad(
            &face.quad.positions,
            &face.quad.uv,
            face.quad.facing,
            face.quad.shade,
            face.layer,
            tint,
            1.0,
            true,
            false,
            sampler,
            tile_size,
            tile,
            z_buf,
        ) {
            drew_any = true;
        }
    }

    // Fallback if a model's faces all pointed away from the default isometric view (e.g. north-facing wall block)
    if !drew_any
        && let Some(first) = faces.first()
    {
        let tint = if first.quad.tint_index >= 0 {
            tint_rgb(tables.tint_source(state_id, first.quad.tint_index))
        } else {
            [1.0, 1.0, 1.0]
        };
        drew_any = render_flat_sprite(sampler, first.layer, tint, tile_size, tile);
    }

    drew_any
}

/// Renders a single sprite layer centered with pixel-art crispness inside `tile`.
fn render_flat_sprite(
    sampler: &SpriteSampler<'_>,
    layer: u32,
    tint: [f32; 3],
    tile_size: u32,
    tile: &mut [u8],
) -> bool {
    let pad = (tile_size / 10).max(2);
    let inner = tile_size.saturating_sub(pad * 2).max(1);
    let mut drew = false;

    for y in 0..inner {
        let v = (y as f32 + 0.5) / inner as f32;
        for x in 0..inner {
            let u = (x as f32 + 0.5) / inner as f32;
            let [r, g, b, a] = sampler.sample(layer, u, v);
            if a < 16 {
                continue;
            }
            let dst_x = pad + x;
            let dst_y = pad + y;
            let off = ((dst_y * tile_size + dst_x) * 4) as usize;
            tile[off] = ((f32::from(r) * tint[0]).clamp(0.0, 255.0)) as u8;
            tile[off + 1] = ((f32::from(g) * tint[1]).clamp(0.0, 255.0)) as u8;
            tile[off + 2] = ((f32::from(b) * tint[2]).clamp(0.0, 255.0)) as u8;
            tile[off + 3] = a;
            drew = true;
        }
    }
    drew
}

/// Renders a textured unit cube (Up + South + East faces) for fluids and particle-only blocks.
#[allow(clippy::too_many_arguments)]
fn render_synthetic_cube(
    sampler: &SpriteSampler<'_>,
    layer: u32,
    tint: [f32; 3],
    alpha_scale: f32,
    shaded: bool,
    tile_size: u32,
    tile: &mut [u8],
    z_buf: &mut [f32],
) {
    let unit_uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
    let faces = [
        (
            Direction::Up,
            [
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
            ],
        ),
        (
            Direction::South,
            [
                [0.0, 1.0, 1.0],
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
        ),
        (
            Direction::East,
            [
                [1.0, 1.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
            ],
        ),
    ];
    let translucent = alpha_scale < 0.99;
    for (dir, pos) in faces {
        rasterize_quad(
            &pos,
            &unit_uv,
            dir,
            shaded,
            layer,
            tint,
            alpha_scale,
            translucent,
            false,
            sampler,
            tile_size,
            tile,
            z_buf,
        );
    }
}

/// Isometric camera direction (looking from `(+X, +Y, +Z)` toward the block center).
const ISO_VIEW_DIR: Vec3 = Vec3::new(0.612_372_46, 0.5, 0.612_372_46);

#[inline]
fn project_iso(p: [f32; 3], tile_size: f32) -> [f32; 3] {
    let px = p[0] - 0.5;
    let py = p[1] - 0.5;
    let pz = p[2] - 0.5;
    // Standard 45° yaw, 30° pitch isometric orthographic projection
    let sx = (px - pz) * std::f32::consts::FRAC_1_SQRT_2;
    let sy = py * 0.866_025_4 - (px + pz) * 0.353_553_38;
    let sz = (px + pz) * 0.612_372_46 + py * 0.5;

    let half = tile_size * 0.5;
    let scale = tile_size * 0.57;
    [half + sx * scale, half - sy * scale, sz]
}

#[inline]
fn average_iso_depth(positions: &[[f32; 3]; 4]) -> f32 {
    let mut sum = 0.0;
    for p in positions {
        let px = p[0] - 0.5;
        let py = p[1] - 0.5;
        let pz = p[2] - 0.5;
        sum += (px + pz) * 0.612_372_46 + py * 0.5;
    }
    sum * 0.25
}

#[inline]
fn face_shade(dir: Direction, shade: bool) -> f32 {
    if !shade {
        return 1.0;
    }
    match dir {
        Direction::Up => 1.0,
        Direction::South => 0.82,
        Direction::East => 0.64,
        Direction::North => 0.74,
        Direction::West => 0.60,
        Direction::Down => 0.48,
    }
}

#[allow(clippy::too_many_arguments)]
fn rasterize_quad(
    positions: &[[f32; 3]; 4],
    uvs: &[[f32; 2]; 4],
    facing: Direction,
    shade: bool,
    layer: u32,
    tint: [f32; 3],
    alpha_scale: f32,
    translucent: bool,
    double_sided: bool,
    sampler: &SpriteSampler<'_>,
    tile_size: u32,
    tile: &mut [u8],
    z_buf: &mut [f32],
) -> bool {
    // 3D geometric normal backface culling
    let p0 = Vec3::from_array(positions[0]);
    let p1 = Vec3::from_array(positions[1]);
    let p2 = Vec3::from_array(positions[2]);
    let normal = (p1 - p0).cross(p2 - p0);
    if !double_sided && normal.dot(ISO_VIEW_DIR) <= 1e-6 {
        return false;
    }

    let shade_mul = face_shade(facing, shade);
    let mul = [tint[0] * shade_mul, tint[1] * shade_mul, tint[2] * shade_mul];
    let ts = tile_size as f32;
    let projected = positions.map(|p| project_iso(p, ts));

    let a = rasterize_triangle(
        [projected[0], projected[1], projected[2]],
        [uvs[0], uvs[1], uvs[2]],
        layer,
        mul,
        alpha_scale,
        translucent,
        sampler,
        tile_size,
        tile,
        z_buf,
    );
    let b = rasterize_triangle(
        [projected[0], projected[2], projected[3]],
        [uvs[0], uvs[2], uvs[3]],
        layer,
        mul,
        alpha_scale,
        translucent,
        sampler,
        tile_size,
        tile,
        z_buf,
    );
    a || b
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32) -> f32 {
    (cx - ax) * (by - ay) - (cy - ay) * (bx - ax)
}

#[allow(clippy::too_many_arguments)]
fn rasterize_triangle(
    verts: [[f32; 3]; 3],
    uvs: [[f32; 2]; 3],
    layer: u32,
    mul: [f32; 3],
    alpha_scale: f32,
    translucent: bool,
    sampler: &SpriteSampler<'_>,
    tile_size: u32,
    tile: &mut [u8],
    z_buf: &mut [f32],
) -> bool {
    let [v0, v1, v2] = verts;
    let area = edge_fn(v0[0], v0[1], v1[0], v1[1], v2[0], v2[1]);
    if area.abs() < 1e-5 {
        return false;
    }
    let inv_area = 1.0 / area;

    let min_x = v0[0].min(v1[0]).min(v2[0]).floor().max(0.0) as i32;
    let max_x = v0[0]
        .max(v1[0])
        .max(v2[0])
        .ceil()
        .min((tile_size - 1) as f32) as i32;
    let min_y = v0[1].min(v1[1]).min(v2[1]).floor().max(0.0) as i32;
    let max_y = v0[1]
        .max(v1[1])
        .max(v2[1])
        .ceil()
        .min((tile_size - 1) as f32) as i32;

    let mut drew = false;
    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let w0 = edge_fn(v1[0], v1[1], v2[0], v2[1], fx, fy) * inv_area;
            let w1 = edge_fn(v2[0], v2[1], v0[0], v0[1], fx, fy) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                continue;
            }

            let z = w0 * v0[2] + w1 * v1[2] + w2 * v2[2];
            let pidx = (py as u32 * tile_size + px as u32) as usize;
            // Small bias lets coplanar grass-block side overlays composite cleanly over dirt base
            if z < z_buf[pidx] - 1e-4 {
                continue;
            }

            let u = w0 * uvs[0][0] + w1 * uvs[1][0] + w2 * uvs[2][0];
            let v = w0 * uvs[0][1] + w1 * uvs[1][1] + w2 * uvs[2][1];
            let [sr, sg, sb, sa] = sampler.sample(layer, u, v);
            let eff_a = (f32::from(sa) * alpha_scale) as u8;

            if !translucent {
                if eff_a < 128 {
                    continue;
                }
                z_buf[pidx] = z;
                let off = pidx * 4;
                tile[off] = ((f32::from(sr) * mul[0]).clamp(0.0, 255.0)) as u8;
                tile[off + 1] = ((f32::from(sg) * mul[1]).clamp(0.0, 255.0)) as u8;
                tile[off + 2] = ((f32::from(sb) * mul[2]).clamp(0.0, 255.0)) as u8;
                tile[off + 3] = 255;
                drew = true;
            } else {
                if eff_a < 8 {
                    continue;
                }
                let off = pidx * 4;
                let src_a = f32::from(eff_a) / 255.0;
                let dst_a = f32::from(tile[off + 3]) / 255.0;
                let out_a = src_a + dst_a * (1.0 - src_a);
                if out_a > 1e-4 {
                    let sr_f = (f32::from(sr) * mul[0]).clamp(0.0, 255.0);
                    let sg_f = (f32::from(sg) * mul[1]).clamp(0.0, 255.0);
                    let sb_f = (f32::from(sb) * mul[2]).clamp(0.0, 255.0);
                    let inv = 1.0 / out_a;
                    tile[off] = ((sr_f * src_a + f32::from(tile[off]) * dst_a * (1.0 - src_a))
                        * inv)
                        .clamp(0.0, 255.0) as u8;
                    tile[off + 1] = ((sg_f * src_a
                        + f32::from(tile[off + 1]) * dst_a * (1.0 - src_a))
                        * inv)
                        .clamp(0.0, 255.0) as u8;
                    tile[off + 2] = ((sb_f * src_a
                        + f32::from(tile[off + 2]) * dst_a * (1.0 - src_a))
                        * inv)
                        .clamp(0.0, 255.0) as u8;
                    tile[off + 3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
                }
                drew = true;
            }
        }
    }
    drew
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_assets::resource_source::ResourceRoot;
    use horizon_client_render::{blocks::BlockFacts, models};
    use std::path::PathBuf;
    use studio_world::catalog::BlockCategory;

    fn prepared_resources_dir() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from(".local/prepared-26.3"),
            PathBuf::from("../../.local/prepared-26.3"),
        ];
        candidates.into_iter().find(|p| p.join("horizon-resources.json").is_file())
    }

    #[test]
    fn builds_full_26_3_catalog_and_bakes_icons_when_assets_present() {
        let Some(root) = prepared_resources_dir() else {
            return;
        };
        let assets = Assets::load(&root).expect("load Horizon 26.3 assets");
        let catalog = build_block_catalog(assets.registry);
        assert!(
            catalog.len() > 1000,
            "expected >1000 vanilla 26.3 blocks, got {}",
            catalog.len()
        );
        for cat in BlockCategory::ALL {
            assert!(
                catalog.count_in_category(Some(cat)) > 20,
                "category {:?} should be richly populated",
                cat
            );
        }

        let stairs = catalog
            .get("minecraft:oak_stairs")
            .expect("oak_stairs in 26.3 registry");
        for prop in ["facing", "half", "shape", "waterlogged"] {
            assert!(
                stairs.properties.iter().any(|p| p.name == prop),
                "oak_stairs missing property {prop}"
            );
        }
        let water = catalog
            .get("minecraft:water")
            .expect("water in 26.3 registry");
        assert!(matches!(
            water.properties.first().map(|p| &p.kind),
            Some(PropertyKind::Int { min: 0, max: 15 })
        ));

        let source = ResourceRoot::directory(root.clone());
        let render_assets = assets.reload(&source).expect("load RenderAssets");
        let facts = BlockFacts::load(&root, assets.registry).expect("load BlockFacts");
        let visibility = models::load_visibility(&root, assets.registry).expect("load visibility");
        let tables = MeshTables::new(&assets, &render_assets, &facts, visibility, None)
            .expect("build MeshTables");

        let atlas = bake_block_icons(&catalog, &assets, &render_assets, &tables, 32);
        assert!(atlas.width >= 32 && atlas.height >= 32);
        assert_eq!(atlas.rgba.len(), (atlas.width * atlas.height * 4) as usize);
        assert!(
            atlas.uv.len() > 900,
            "expected >900 baked block icons, got {}",
            atlas.uv.len()
        );

        // Verify representative block families produced visible non-zero alpha pixels
        for id in [
            "minecraft:stone",
            "minecraft:grass_block",
            "minecraft:oak_stairs",
            "minecraft:water",
            "minecraft:lava",
            "minecraft:cornflower",
            "minecraft:chest",
            "minecraft:lantern",
            "minecraft:glass",
        ] {
            let [u0, v0, u1, v1] = *atlas
                .uv
                .get(id)
                .unwrap_or_else(|| panic!("expected baked icon UV for {id}"));
            let x0 = (u0 * atlas.width as f32).round() as u32;
            let y0 = (v0 * atlas.height as f32).round() as u32;
            let x1 = (u1 * atlas.width as f32).round() as u32;
            let y1 = (v1 * atlas.height as f32).round() as u32;
            let mut opaque_px = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    let a = atlas.rgba[((y * atlas.width + x) * 4 + 3) as usize];
                    if a > 0 {
                        opaque_px += 1;
                    }
                }
            }
            assert!(
                opaque_px >= 64,
                "baked icon for {id} had too few visible pixels ({opaque_px})"
            );
        }
    }
}
