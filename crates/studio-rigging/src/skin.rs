//! Minecraft 64x64 player skin UV mapping (with bendable limb upper/lower UV splits &
//! overlay layers) and a compact 512x512 RGBA8 texture atlas for player skins and custom
//! `.bbmodel` textures.
//!
//! Layout of the 512x512 atlas (`8 × 8 = 64` slots of `64×64`):
//! - Slot 0 (`0..64, 0..64`): solid opaque white for vertex-tinted props/geometry.
//! - Slots `1..64`: player skins (`steve`, `alex`, custom PNGs) and embedded `.bbmodel` textures.
//!
//! All vanilla blocks, items, mobs, and block-break cracks are rendered natively by `horizon-client`.

use std::collections::BTreeMap;
use std::path::Path;

/// Face index order matching `push_entity_box`:
/// 0: +Z (Front), 1: -Z (Back), 2: +X (Left), 3: -X (Right), 4: +Y (Top), 5: -Y (Bottom).
#[derive(Clone, Copy, Debug)]
pub struct BoxFaceUvs {
    /// For each of the 6 faces, pixel rect `(u0, v0, u1, v1)` in 64x64 skin space (`0.0..=64.0`).
    pub faces: [[f32; 4]; 6],
}

/// Which skin part UV layout to apply to a character mesh box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinPart {
    Head,
    HeadOverlay,
    Torso,
    TorsoOverlay,
    RightArmFull,
    RightArmUpper,
    RightArmLower,
    LeftArmFull,
    LeftArmUpper,
    LeftArmLower,
    RightLegFull,
    RightLegUpper,
    RightLegLower,
    LeftLegFull,
    LeftLegUpper,
    LeftLegLower,
}

impl SkinPart {
    /// Returns exact Minecraft 64x64 pixel UV rects `[u0, v0, u1, v1]` for all 6 box faces.
    pub fn face_uvs(self) -> BoxFaceUvs {
        match self {
            Self::Head => mc_box_uv(0.0, 0.0, 8.0, 8.0, 8.0),
            Self::HeadOverlay => mc_box_uv(32.0, 0.0, 8.0, 8.0, 8.0),
            Self::Torso => mc_box_uv(16.0, 16.0, 8.0, 12.0, 4.0),
            Self::TorsoOverlay => mc_box_uv(16.0, 32.0, 8.0, 12.0, 4.0),
            Self::RightArmFull => mc_box_uv(40.0, 16.0, 4.0, 12.0, 4.0),
            Self::RightArmUpper => mc_limb_half_uv(40.0, 16.0, 4.0, 6.0, 4.0, true),
            Self::RightArmLower => mc_limb_half_uv(40.0, 16.0, 4.0, 6.0, 4.0, false),
            Self::LeftArmFull => mc_box_uv(32.0, 48.0, 4.0, 12.0, 4.0),
            Self::LeftArmUpper => mc_limb_half_uv(32.0, 48.0, 4.0, 6.0, 4.0, true),
            Self::LeftArmLower => mc_limb_half_uv(32.0, 48.0, 4.0, 6.0, 4.0, false),
            Self::RightLegFull => mc_box_uv(0.0, 16.0, 4.0, 12.0, 4.0),
            Self::RightLegUpper => mc_limb_half_uv(0.0, 16.0, 4.0, 6.0, 4.0, true),
            Self::RightLegLower => mc_limb_half_uv(0.0, 16.0, 4.0, 6.0, 4.0, false),
            Self::LeftLegFull => mc_box_uv(16.0, 48.0, 4.0, 12.0, 4.0),
            Self::LeftLegUpper => mc_limb_half_uv(16.0, 48.0, 4.0, 6.0, 4.0, true),
            Self::LeftLegLower => mc_limb_half_uv(16.0, 48.0, 4.0, 6.0, 4.0, false),
        }
    }
}

/// Standard Minecraft `CubeDefinition` box unwrap in 64x64 skin pixel space.
/// Face order: 0:+Z Front, 1:-Z Back, 2:+X Left, 3:-X Right, 4:+Y Top, 5:-Y Bottom.
pub fn mc_box_uv(u: f32, v: f32, w: f32, h: f32, d: f32) -> BoxFaceUvs {
    BoxFaceUvs {
        faces: [
            // +Z Front
            [u + d, v + d, u + d + w, v + d + h],
            // -Z Back
            [u + d + w + d, v + d, u + d + w + d + w, v + d + h],
            // +X Left side (viewer's right when facing front)
            [u + d + w, v + d, u + d + w + d, v + d + h],
            // -X Right side (viewer's left when facing front)
            [u, v + d, u + d, v + d + h],
            // +Y Top
            [u + d, v, u + d + w, v + d],
            // -Y Bottom
            [u + d + w, v, u + d + w + w, v + d],
        ],
    }
}

/// Splits a 12px tall Minecraft limb UV cleanly into upper (top 6px) and lower (bottom 6px) halves
/// for bendable elbow/knee segments with zero texture stretching.
pub fn mc_limb_half_uv(u: f32, v: f32, w: f32, half_h: f32, d: f32, is_upper: bool) -> BoxFaceUvs {
    let side_v0 = if is_upper { v + d } else { v + d + half_h };
    let side_v1 = side_v0 + half_h;
    let top_rect = if is_upper {
        [u + d, v, u + d + w, v + d]
    } else {
        // Inner joint cap samples matching color from crease row
        [u + d, side_v0, u + d + w, side_v0 + 1.0]
    };
    let bot_rect = if is_upper {
        [u + d, side_v1 - 1.0, u + d + w, side_v1]
    } else {
        [u + d + w, v, u + d + w + w, v + d]
    };
    BoxFaceUvs {
        faces: [
            [u + d, side_v0, u + d + w, side_v1],
            [u + d + w + d, side_v0, u + d + w + d + w, side_v1],
            [u + d + w, side_v0, u + d + w + d, side_v1],
            [u, side_v0, u + d, side_v1],
            top_rect,
            bot_rect,
        ],
    }
}

/// Compact `512×512` RGBA8 texture atlas (`8×8 = 64` slots of `64×64`):
/// - Slot 0 (`0..64, 0..64`): solid opaque white for vertex-tinted models/props.
/// - Slots `1..64`: player skins and custom `.bbmodel` textures.
pub struct SkinAtlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    slots: BTreeMap<String, u32>,
    next_slot: u32,
}

impl Default for SkinAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl SkinAtlas {
    pub const ATLAS_SIZE: u32 = 512;
    pub const SLOT_SIZE: u32 = 64;
    pub const SLOTS_PER_ROW: u32 = 8;
    pub const MAX_SLOTS: u32 = 64;

    pub fn new() -> Self {
        let mut pixels = vec![0u8; (Self::ATLAS_SIZE * Self::ATLAS_SIZE * 4) as usize];
        // Fill slot 0 (0..64, 0..64) with opaque white for vertex-tinted geometry
        for y in 0..Self::SLOT_SIZE {
            for x in 0..Self::SLOT_SIZE {
                let idx = ((y * Self::ATLAS_SIZE + x) * 4) as usize;
                pixels[idx..idx + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        Self {
            width: Self::ATLAS_SIZE,
            height: Self::ATLAS_SIZE,
            pixels,
            slots: BTreeMap::new(),
            next_slot: 1,
        }
    }

    /// Loads all vanilla Minecraft player skins from `<resources>/assets/minecraft/textures/entity/player/wide`.
    pub fn load_vanilla_skins(&mut self, resources_root: &Path) -> usize {
        let dir = resources_root.join("assets/minecraft/textures/entity/player/wide");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return 0;
        };
        let mut paths: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "png"))
            .collect();
        paths.sort();

        let mut loaded = 0;
        for path in paths {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if self.insert_png_file(stem, &path).is_ok() {
                loaded += 1;
            }
        }
        loaded
    }

    /// Backward-compatible alias for [`Self::insert_png_file`].
    pub fn load_skin_png(&mut self, name: &str, path: &Path) -> Result<(u32, u32, u32), String> {
        self.insert_png_file(name, path)
    }

    /// Decodes a PNG from disk and blits it into a `64×64` atlas slot.
    /// Returns `(slot_index, atlas_x, atlas_y)` on success.
    pub fn insert_png_file(&mut self, name: &str, path: &Path) -> Result<(u32, u32, u32), String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to open skin {}: {e}", path.display()))?;
        let (w, h, rgba) = decode_png_rgba(&bytes)?;
        self.insert_rgba(name, w, h, &rgba)
    }

    /// Blits an RGBA8 texture of arbitrary size into a `64×64` atlas slot (nearest-neighbor pixel art).
    /// Returns `(slot_index, atlas_x, atlas_y)` on success.
    pub fn insert_rgba(
        &mut self,
        name: &str,
        src_w: u32,
        src_h: u32,
        rgba: &[u8],
    ) -> Result<(u32, u32, u32), String> {
        if src_w == 0 || src_h == 0 || rgba.len() < (src_w * src_h * 4) as usize {
            return Err("Invalid RGBA texture dimensions".to_string());
        }

        let slot = if let Some(&existing) = self.slots.get(name) {
            existing
        } else {
            if self.next_slot >= Self::MAX_SLOTS {
                return Err(format!(
                    "Skin atlas is full (max {} slots)",
                    Self::MAX_SLOTS - 1
                ));
            }
            let s = self.next_slot;
            self.next_slot += 1;
            self.slots.insert(name.to_string(), s);
            s
        };

        let sx = (slot % Self::SLOTS_PER_ROW) * Self::SLOT_SIZE;
        let sy = (slot / Self::SLOTS_PER_ROW) * Self::SLOT_SIZE;

        for y in 0..Self::SLOT_SIZE {
            let src_y = ((y * src_h) / Self::SLOT_SIZE).min(src_h - 1);
            for x in 0..Self::SLOT_SIZE {
                let src_x = ((x * src_w) / Self::SLOT_SIZE).min(src_w - 1);
                let src = ((src_y * src_w + src_x) * 4) as usize;
                let dst = (((sy + y) * Self::ATLAS_SIZE + (sx + x)) * 4) as usize;
                self.pixels[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
        Ok((slot, sx, sy))
    }

    /// Maps normalized `[u0, v0, u1, v1]` (in `0.0..=1.0`) inside a `64×64` `slot_name`
    /// to normalized atlas UVs.
    pub fn map_normalized_uv(&self, slot_name: &str, uv_norm: [f32; 4]) -> Option<[f32; 4]> {
        let slot = *self.slots.get(slot_name)?;
        let sx = ((slot % Self::SLOTS_PER_ROW) * Self::SLOT_SIZE) as f32;
        let sy = ((slot / Self::SLOTS_PER_ROW) * Self::SLOT_SIZE) as f32;
        let slot_f = Self::SLOT_SIZE as f32;
        let s = Self::ATLAS_SIZE as f32;
        Some([
            (sx + uv_norm[0] * slot_f) / s,
            (sy + uv_norm[1] * slot_f) / s,
            (sx + uv_norm[2] * slot_f) / s,
            (sy + uv_norm[3] * slot_f) / s,
        ])
    }

    /// Returns all loaded skin / custom model texture names in deterministic order.
    pub fn skin_names(&self) -> Vec<String> {
        self.slots.keys().cloned().collect()
    }

    /// Returns normalized UV rect `[u0, v0, u1, v1]` in `0.0..=1.0` for the solid white patch.
    pub fn white_uv_rect(&self) -> [f32; 4] {
        let s = Self::ATLAS_SIZE as f32;
        [4.0 / s, 4.0 / s, 60.0 / s, 60.0 / s]
    }

    /// Maps a `64×64` pixel rect `[u0, v0, u1, v1]` inside the named skin to normalized atlas UVs.
    ///
    /// Falls back to `"steve"` if `skin_name` is unknown and `"steve"` is loaded.
    pub fn map_skin_uv(&self, skin_name: &str, px_rect: [f32; 4]) -> Option<[f32; 4]> {
        let slot = self
            .slots
            .get(skin_name)
            .copied()
            .or_else(|| self.slots.get("steve").copied())?;
        let sx = ((slot % Self::SLOTS_PER_ROW) * Self::SLOT_SIZE) as f32;
        let sy = ((slot / Self::SLOTS_PER_ROW) * Self::SLOT_SIZE) as f32;
        let s = Self::ATLAS_SIZE as f32;
        Some([
            (sx + px_rect[0]) / s,
            (sy + px_rect[1]) / s,
            (sx + px_rect[2]) / s,
            (sy + px_rect[3]) / s,
        ])
    }
}

/// Decodes an in-memory PNG byte slice into `(width, height, rgba8_pixels)`.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("Invalid PNG header: {e}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(64 * 64 * 4)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("PNG decode failed: {e}"))?;
    let raw = &buf[..info.buffer_size()];

    let mut rgba = vec![0u8; (info.width * info.height * 4) as usize];
    match info.color_type {
        png::ColorType::Rgba => rgba.copy_from_slice(raw),
        png::ColorType::Rgb => {
            for (i, chunk) in raw.chunks_exact(3).enumerate() {
                rgba[i * 4..i * 4 + 3].copy_from_slice(chunk);
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for (i, chunk) in raw.chunks_exact(2).enumerate() {
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for (i, &g) in raw.iter().enumerate() {
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[g, g, g, 255]);
            }
        }
        other => return Err(format!("Unsupported PNG color type {other:?}")),
    }
    Ok((info.width, info.height, rgba))
}

/// Writes an RGBA8 pixel buffer to a PNG file on disk.
pub fn write_png_rgba(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    let file = std::fs::File::create(path)
        .map_err(|e| format!("Failed to create PNG {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("PNG header failed: {e}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("PNG write failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn prepared_26_3_root() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from(".local/prepared-26.3"),
            PathBuf::from("../../.local/prepared-26.3"),
        ];
        candidates
            .into_iter()
            .find(|p| p.join("assets/minecraft/textures/entity/player/wide").is_dir())
    }

    #[test]
    fn head_and_bendable_limb_uvs_stay_inside_64x64() {
        for part in [
            SkinPart::Head,
            SkinPart::HeadOverlay,
            SkinPart::Torso,
            SkinPart::TorsoOverlay,
            SkinPart::RightArmFull,
            SkinPart::RightArmUpper,
            SkinPart::RightArmLower,
            SkinPart::LeftArmFull,
            SkinPart::LeftArmUpper,
            SkinPart::LeftArmLower,
            SkinPart::RightLegFull,
            SkinPart::RightLegUpper,
            SkinPart::RightLegLower,
            SkinPart::LeftLegFull,
            SkinPart::LeftLegUpper,
            SkinPart::LeftLegLower,
        ] {
            let uvs = part.face_uvs();
            for rect in uvs.faces {
                assert!(rect[0] >= 0.0 && rect[2] <= 64.0, "U out of bounds: {rect:?}");
                assert!(rect[1] >= 0.0 && rect[3] <= 64.0, "V out of bounds: {rect:?}");
                assert!(rect[2] > rect[0] && rect[3] > rect[1]);
            }
        }
    }

    #[test]
    fn atlas_is_512x512_with_64_slots_and_white_slot_zero() {
        let atlas = SkinAtlas::new();
        assert_eq!(atlas.width, 512);
        assert_eq!(atlas.height, 512);
        assert_eq!(atlas.pixels.len(), 512 * 512 * 4);
        assert_eq!(SkinAtlas::SLOT_SIZE, 64);
        assert_eq!(SkinAtlas::SLOTS_PER_ROW, 8);
        assert_eq!(SkinAtlas::MAX_SLOTS, 64);

        // Slot 0 pixel (0,0) and (63,63) must be opaque white
        assert_eq!(&atlas.pixels[0..4], &[255, 255, 255, 255]);
        let idx = ((63 * 512 + 63) * 4) as usize;
        assert_eq!(&atlas.pixels[idx..idx + 4], &[255, 255, 255, 255]);

        let w = atlas.white_uv_rect();
        assert!(w[0] > 0.0 && w[2] < 64.0 / 512.0);
        assert!(w[1] > 0.0 && w[3] < 64.0 / 512.0);
    }

    #[test]
    fn packs_player_skins_and_custom_bbmodel_textures_cleanly() {
        let mut atlas = SkinAtlas::new();

        let steve_px = vec![120u8; 64 * 64 * 4];
        let (slot_s, sx, sy) = atlas.insert_rgba("steve", 64, 64, &steve_px).unwrap();
        assert_eq!(slot_s, 1);
        assert_eq!((sx, sy), (64, 0));

        // 16x16 custom .bbmodel texture nearest-neighbor scales into a 64x64 slot
        let mut bb_px = vec![0u8; 16 * 16 * 4];
        for px in bb_px.chunks_exact_mut(4) {
            px.copy_from_slice(&[30, 180, 240, 255]);
        }
        let (slot_b, bx, by) = atlas.insert_rgba("bb:robot", 16, 16, &bb_px).unwrap();
        assert_eq!(slot_b, 2);
        assert_eq!((bx, by), (128, 0));

        let sample_idx = (((by + 32) * 512 + (bx + 32)) * 4) as usize;
        assert_eq!(&atlas.pixels[sample_idx..sample_idx + 4], &[30, 180, 240, 255]);

        // Overwriting existing key reuses the same slot
        let (slot_b2, _, _) = atlas.insert_rgba("bb:robot", 16, 16, &bb_px).unwrap();
        assert_eq!(slot_b2, slot_b);

        assert_eq!(
            atlas.skin_names(),
            vec!["bb:robot".to_string(), "steve".to_string()]
        );

        let uv = atlas
            .map_normalized_uv("bb:robot", [0.0, 0.0, 1.0, 1.0])
            .unwrap();
        assert!((uv[0] - 128.0 / 512.0).abs() < 1e-6);
        assert!((uv[2] - 192.0 / 512.0).abs() < 1e-6);

        // Unknown skin name falls back to "steve"
        assert_eq!(
            atlas.map_skin_uv("unknown_player", [0.0, 0.0, 8.0, 8.0]),
            atlas.map_skin_uv("steve", [0.0, 0.0, 8.0, 8.0])
        );

        // Fill remaining slots up to capacity (63 user slots total)
        for i in 3..SkinAtlas::MAX_SLOTS {
            assert!(atlas.insert_rgba(&format!("skin_{i}"), 4, 4, &[255u8; 64]).is_ok());
        }
        assert!(atlas.insert_rgba("overflow", 4, 4, &[255u8; 64]).is_err());
    }

    #[test]
    fn png_write_and_decode_roundtrip() {
        let tmp = std::env::temp_dir().join("studio_rigging_skin_roundtrip_test.png");
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
        ];
        write_png_rgba(&tmp, 2, 2, &rgba).expect("write png");
        let bytes = std::fs::read(&tmp).expect("read png");
        let _ = std::fs::remove_file(&tmp);
        let (w, h, decoded) = decode_png_rgba(&bytes).expect("decode png");
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, rgba);
    }

    #[test]
    fn loads_vanilla_player_skins_when_present() {
        let Some(root) = prepared_26_3_root() else {
            return;
        };
        let mut atlas = SkinAtlas::new();
        let skins = atlas.load_vanilla_skins(&root);
        assert!(skins >= 9, "expected >= 9 player skins, got {skins}");
        assert!(atlas.map_skin_uv("steve", [0.0, 0.0, 8.0, 8.0]).is_some());
    }
}
