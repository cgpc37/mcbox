//! Runtime 1:1 Native Mod Asset & Animated Flipbook Loader (`#![forbid(unsafe_code)]`).
//!
//! Strictly cleanroom & zero redistribution:
//! - Never bundles third-party or Mojang textures inside the repository.
//! - Loads native GUI sheets (`assets/<ns>/textures/gui/**/*.png`), pixel-art item sprites
//!   (`assets/<ns>/textures/item/*.png`), and animated `.png` + `.png.mcmeta` flipbooks
//!   (such as `assets/<ns>/textures/tv_channels/*.png`) strictly at runtime from the user's
//!   locally cached `.jar`s in `.local/horizon-home/jars/` and the user's legally prepared
//!   Minecraft 26.3 directory (`bridge.resources_dir()`).

#![forbid(unsafe_code)]

use glam::Vec3;
use horizon_client_render::mesher::Vertex;
use studio_hmod::zip::ZipArchive;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use studio_editor::ui::mod_overlays::{BitmapGlyph, NativeBitmapFont};
use studio_hmod::java_import::load_imported_mods_registry;
use studio_rigging::skin::decode_png_rgba;

use crate::overlay_geometry::{FULL_BRIGHT_LIGHT, pack_rgba8};

/// A decoded native Minecraft `.png` + `.png.mcmeta` animated flipbook strip
/// (for example `assets/refurbished_furniture/textures/tv_channels/villager_news.png`).
#[derive(Clone, Debug)]
pub struct NativeAnimatedStrip {
    /// Canonical channel/strip name (`"villager_news"`, `"dance_music"`, `"colour_test"`, ...).
    pub id: String,
    /// Human-readable display title (`"Villager News"`).
    pub title: String,
    /// Exact original `.ogg` sound event from the mod's `sounds.json`, if paired.
    pub sound_event: Option<String>,
    /// Width of a single frame in pixels (typically `16`).
    pub frame_width: u32,
    /// Height of a single frame in pixels (typically `16`).
    pub frame_height: u32,
    /// Ordered frame sequence indices (from `.png.mcmeta` `"frames"` or `0..frame_count`).
    pub sequence: Vec<usize>,
    /// Decoded RGBA8 frames (each `frame_width * frame_height` pixels).
    pub frames: Vec<Vec<[u8; 4]>>,
    /// Minecraft ticks (`1/20 s`) per frame from `.png.mcmeta` `"frametime"`.
    pub frametime_ticks: f32,
    /// Whether `.png.mcmeta` specifies `"interpolate": true` smooth cross-fading.
    pub interpolate: bool,
}

impl NativeAnimatedStrip {
    /// Samples the animated flipbook at `elapsed_s` seconds (20 MC ticks/sec), returning
    /// `(pixels_rgba, avg_rgb_01)` with authentic `.png.mcmeta` `frametime` & `interpolate`!
    pub fn sample_frame(&self, elapsed_s: f32) -> (Vec<[u8; 4]>, [f32; 3]) {
        let count = (self.frame_width * self.frame_height) as usize;
        if self.frames.is_empty() || self.sequence.is_empty() || count == 0 {
            return (vec![[18, 22, 28, 255]; count.max(1)], [0.1, 0.12, 0.16]);
        }

        let ticks = (elapsed_s.max(0.0)) * 20.0;
        let step_ticks = self.frametime_ticks.max(1.0);
        let total_steps = self.sequence.len() as f32;
        let pos = (ticks / step_ticks) % total_steps;
        let idx_a = (pos.floor() as usize) % self.sequence.len();
        let idx_b = (idx_a + 1) % self.sequence.len();
        let frac = pos - pos.floor();

        let fa = &self.frames[self.sequence[idx_a] % self.frames.len()];
        let fb = &self.frames[self.sequence[idx_b] % self.frames.len()];

        let mut out = Vec::with_capacity(count);
        let mut r_sum = 0.0f32;
        let mut g_sum = 0.0f32;
        let mut b_sum = 0.0f32;

        if self.interpolate && idx_a != idx_b {
            let inv = 1.0 - frac;
            for i in 0..count {
                let a = fa[i];
                let b = fb[i];
                let r = (f32::from(a[0]) * inv + f32::from(b[0]) * frac).round() as u8;
                let g = (f32::from(a[1]) * inv + f32::from(b[1]) * frac).round() as u8;
                let bl = (f32::from(a[2]) * inv + f32::from(b[2]) * frac).round() as u8;
                let al = (f32::from(a[3]) * inv + f32::from(b[3]) * frac).round() as u8;
                out.push([r, g, bl, al]);
                r_sum += f32::from(r);
                g_sum += f32::from(g);
                b_sum += f32::from(bl);
            }
        } else {
            for &px in fa.iter().take(count) {
                out.push(px);
                r_sum += f32::from(px[0]);
                g_sum += f32::from(px[1]);
                b_sum += f32::from(px[2]);
            }
        }

        let denom = (count as f32) * 255.0;
        let avg = [
            (r_sum / denom).clamp(0.0, 1.0),
            (g_sum / denom).clamp(0.0, 1.0),
            (b_sum / denom).clamp(0.0, 1.0),
        ];
        (out, avg)
    }
}

/// Runtime cache of 1:1 native GUI PNGs, pixel-art item icons, and animated 3D TV flipbooks
/// loaded directly from the user's locally cached mod `.jar`s and Minecraft 26.3 resources.
pub struct NativeModAssetsCache {
    /// Active `egui::TextureHandle`s (kept alive so their `TextureId`s stay valid).
    handles: BTreeMap<String, egui::TextureHandle>,
    /// Lookup map synced into `StudioState.native_mod_textures`.
    pub texture_ids: BTreeMap<String, (egui::TextureId, [u32; 2])>,
    /// Native animated TV channels loaded from `assets/<ns>/textures/tv_channels/*.png` + `.mcmeta`.
    pub tv_channels: Vec<NativeAnimatedStrip>,
    /// Verified real sound events present in imported mods' `sounds.json`.
    pub mod_sound_events: BTreeMap<String, Vec<String>>,
    /// Authentic Minecraft 26.3 default bitmap pixel font (`ascii.png` + `accented.png` + `nonlatin_european.png`).
    pub mc_default_font: NativeBitmapFont,
    /// Per-mod custom default bitmap font overrides parsed from `assets/<ns>/font/default.json`.
    pub mod_fonts: BTreeMap<String, NativeBitmapFont>,
    /// Paths to enabled imported mod `.jar` caches (for lazy on-demand item icon extraction).
    mod_jar_paths: Vec<(String, PathBuf)>,
    /// Path to Horizon's legally prepared Minecraft 26.3 resources directory.
    vanilla_resources_dir: Option<PathBuf>,
}

impl Default for NativeModAssetsCache {
    fn default() -> Self {
        Self::new()
    }
}

impl NativeModAssetsCache {
    pub fn new() -> Self {
        Self {
            handles: BTreeMap::new(),
            texture_ids: BTreeMap::new(),
            tv_channels: Vec::new(),
            mod_sound_events: BTreeMap::new(),
            mc_default_font: NativeBitmapFont::new(),
            mod_fonts: BTreeMap::new(),
            mod_jar_paths: Vec::new(),
            vanilla_resources_dir: None,
        }
    }

    /// Loads all native GUI textures, core item icons, and animated TV flipbook channels from:
    /// 1. Horizon's legally prepared Minecraft 26.3 resources (`vanilla_resources_dir`)
    /// 2. Every enabled imported mod's locally cached `.jar` (`imported_mods_root` / `project_root`)
    pub fn load_all(
        &mut self,
        egui_ctx: &egui::Context,
        project_root: &Path,
        imported_mods_root: &Path,
        vanilla_resources_dir: &Path,
    ) {
        self.handles.clear();
        self.texture_ids.clear();
        self.tv_channels.clear();
        self.mod_sound_events.clear();
        self.mc_default_font = NativeBitmapFont::new();
        self.mod_fonts.clear();
        self.mod_jar_paths.clear();
        self.vanilla_resources_dir = Some(vanilla_resources_dir.to_path_buf());

        // 0. Load authentic Minecraft 26.3 default bitmap font (`ascii.png`, `accented.png`, `nonlatin_european.png`)
        self.load_vanilla_bitmap_font(egui_ctx, vanilla_resources_dir);

        // 1. Load vanilla Minecraft 26.3 container GUI sheet (`generic_54.png`) + common item sprites
        let generic_54 = vanilla_resources_dir
            .join("assets")
            .join("minecraft")
            .join("textures")
            .join("gui")
            .join("container")
            .join("generic_54.png");
        if let Ok(bytes) = fs::read(&generic_54) {
            self.upload_png_bytes(egui_ctx, "minecraft:gui/container/generic_54", &bytes);
        }

        // Preload common vanilla food/fuel/pantry item sprites used in furniture slots
        for item in [
            "potato",
            "baked_potato",
            "beef",
            "cooked_beef",
            "porkchop",
            "cooked_porkchop",
            "chicken",
            "cooked_chicken",
            "mutton",
            "cooked_mutton",
            "cod",
            "cooked_cod",
            "salmon",
            "cooked_salmon",
            "bread",
            "apple",
            "coal",
            "charcoal",
            "milk_bucket",
            "water_bucket",
            "writable_book",
            "paper",
            "torch",
            "wheat",
            "egg",
            "sugar",
            "kelp",
            "dried_kelp",
            "black_dye",
            "blue_dye",
            "bone_meal",
            "bowl",
            "honeycomb",
            "melon_slice",
            "sweet_berries",
            "glow_berries",
            // MCBOX Survivors — Overworld Horde combat, armor & consumable items
            "mace",
            "diamond_sword",
            "iron_sword",
            "iron_pickaxe",
            "diamond_pickaxe",
            "wind_charge",
            "totem_of_undying",
            "ender_pearl",
            "golden_apple",
            "golden_carrot",
            "enchanted_book",
            "diamond_helmet",
            "diamond_chestplate",
            "diamond_leggings",
            "diamond_boots",
            "iron_helmet",
            "iron_chestplate",
            "iron_leggings",
            "iron_boots",
            "golden_helmet",
            "netherite_leggings",
            "emerald",
            "clock_00",
            "bow",
            "arrow",
            "blaze_powder",
            "feather",
            "potion",
            "experience_bottle",
        ] {
            self.load_vanilla_item_icon(egui_ctx, vanilla_resources_dir, item);
        }
        // Vanilla block-items whose icons live in `textures/block/`
        for blk in ["packed_ice", "blue_ice", "ice", "oak_planks", "snow"] {
            self.load_vanilla_item_icon(egui_ctx, vanilla_resources_dir, blk);
        }

        // 1b. Preload vanilla Minecraft 26.3 HUD & boss-bar sprites strictly from the user's
        //     legally prepared `vanilla_resources_dir` (zero bundled Mojang assets!)
        let sprites_root = vanilla_resources_dir
            .join("assets")
            .join("minecraft")
            .join("textures")
            .join("gui")
            .join("sprites");
        for (key, rel_path) in [
            ("hud:heart_container", "hud/heart/container.png"),
            ("hud:heart_full", "hud/heart/full.png"),
            ("hud:heart_half", "hud/heart/half.png"),
            ("hud:heart_absorbing_full", "hud/heart/absorbing_full.png"),
            ("hud:heart_absorbing_half", "hud/heart/absorbing_half.png"),
            ("hud:armor_empty", "hud/armor_empty.png"),
            ("hud:armor_full", "hud/armor_full.png"),
            ("hud:armor_half", "hud/armor_half.png"),
            ("hud:food_empty", "hud/food_empty.png"),
            ("hud:food_full", "hud/food_full.png"),
            ("hud:food_half", "hud/food_half.png"),
            ("hud:xp_bg", "hud/experience_bar_background.png"),
            ("hud:xp_progress", "hud/experience_bar_progress.png"),
            ("hud:hotbar", "hud/hotbar.png"),
            ("hud:hotbar_offhand_left", "hud/hotbar_offhand_left.png"),
            ("hud:hotbar_selection", "hud/hotbar_selection.png"),
            ("hud:boss_pink_bg", "boss_bar/pink_background.png"),
            ("hud:boss_pink_progress", "boss_bar/pink_progress.png"),
        ] {
            let full_path = sprites_root.join(rel_path);
            if let Ok(bytes) = fs::read(&full_path) {
                self.upload_png_bytes(egui_ctx, key, &bytes);
            }
        }

        // 1c. Preload original MCBOX Survivors Nano Banana 3 pixel-art PNG icons from
        //     `project_root/assets/ui/survivors/*.png` as `"survivors:<file_stem>"` (NEAREST),
        //     converting any magenta chroma-key pixels (`r > 220 && g < 45 && b > 220`) to alpha=0.
        let survivors_icons_dir = project_root.join("assets").join("ui").join("survivors");
        if let Ok(entries) = fs::read_dir(&survivors_icons_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && let Ok(bytes) = fs::read(&path)
                {
                    let key = format!("survivors:{stem}");
                    self.upload_png_bytes_chroma_key(egui_ctx, &key, &bytes);
                }
            }
        }

        // 1d. Preload original BlockSims — Suburban Life Nano Banana 3 PNG icons from
        //     `project_root/assets/ui/sims/*.png` as `"sims:<file_stem>"` (NEAREST),
        //     with magenta chroma-key safety net (`r > 220 && g < 45 && b > 220` -> alpha=0).
        let sims_icons_dir = project_root.join("assets").join("ui").join("sims");
        if let Ok(entries) = fs::read_dir(&sims_icons_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && let Ok(bytes) = fs::read(&path)
                {
                    let key = format!("sims:{stem}");
                    self.upload_png_bytes_chroma_key(egui_ctx, &key, &bytes);
                }
            }
        }

        // 2. Scan every enabled imported mod's locally cached `.jar`
        let reg = load_imported_mods_registry(imported_mods_root);
        for entry in &reg.mods {
            if !entry.enabled {
                continue;
            }
            let report_path = imported_mods_root.join(format!("{}.report.json", entry.mod_id));
            let Ok(raw_rep) = fs::read_to_string(&report_path) else {
                continue;
            };
            let Ok(rep_val) = serde_json::from_str::<Value>(&raw_rep) else {
                continue;
            };
            let Some(jar_rel) = rep_val.get("jar_cache_path").and_then(Value::as_str) else {
                continue;
            };
            let jar_path = resolve_jar_path(project_root, Path::new(jar_rel));
            if !jar_path.is_file() {
                continue;
            }
            self.mod_jar_paths
                .push((entry.mod_id.clone(), jar_path.clone()));
            self.load_from_mod_jar(egui_ctx, &entry.mod_id, &jar_path);
        }

        // Keep TV channels in a crisp deterministic order with iconic channels first
        self.tv_channels.sort_by(|a, b| {
            tv_channel_priority(&a.id)
                .cmp(&tv_channel_priority(&b.id))
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Lazily loads a pixel-art item icon (`"item:namespace:path"`) on demand if not yet cached.
    pub fn ensure_item_icon(&mut self, egui_ctx: &egui::Context, item_id: &str) {
        let bare = item_id.split('[').next().unwrap_or(item_id).trim();
        let key = format!("item:{bare}");
        if self.texture_ids.contains_key(&key) {
            return;
        }
        let (ns, path) = bare.split_once(':').unwrap_or(("minecraft", bare));
        if ns == "minecraft" {
            if let Some(dir) = self.vanilla_resources_dir.clone() {
                self.load_vanilla_item_icon(egui_ctx, &dir, path);
            }
            return;
        }
        let jars = self.mod_jar_paths.clone();
        for (_mod_id, jar_path) in jars {
            let Ok(file) = File::open(&jar_path) else {
                continue;
            };
            let Ok(mut zip) = ZipArchive::new(file) else {
                continue;
            };
            for candidate in [
                format!("assets/{ns}/textures/item/{path}.png"),
                format!("assets/{ns}/textures/block/{path}.png"),
            ] {
                if let Ok(mut e) = zip.by_name(&candidate) {
                    let mut buf = Vec::new();
                    if e.read_to_end(&mut buf).is_ok() {
                        self.upload_png_bytes(egui_ctx, &key, &buf);
                        return;
                    }
                }
            }
        }
    }

    fn load_vanilla_item_icon(
        &mut self,
        egui_ctx: &egui::Context,
        vanilla_resources_dir: &Path,
        stem: &str,
    ) {
        let key = format!("item:minecraft:{stem}");
        if self.texture_ids.contains_key(&key) {
            return;
        }
        for sub in ["item", "block"] {
            let path = vanilla_resources_dir
                .join("assets")
                .join("minecraft")
                .join("textures")
                .join(sub)
                .join(format!("{stem}.png"));
            if let Ok(bytes) = fs::read(&path) {
                self.upload_png_bytes(egui_ctx, &key, &bytes);
                return;
            }
        }
    }

    fn load_from_mod_jar(&mut self, egui_ctx: &egui::Context, mod_id: &str, jar_path: &Path) {
        let Ok(file) = File::open(jar_path) else {
            return;
        };
        let Ok(mut zip) = ZipArchive::new(file) else {
            return;
        };

        // Pass 1: Collect `sounds.json` event names, `font/default.json`, & `.png.mcmeta` files first
        let mut sound_events: Vec<String> = Vec::new();
        let mut mcmeta_map: BTreeMap<String, String> = BTreeMap::new();
        let mut gui_entries: Vec<(String, String)> = Vec::new();
        let mut item_entries: Vec<(String, String)> = Vec::new();
        let mut tv_entries: Vec<(String, String, String)> = Vec::new();
        let mut mod_default_fonts: Vec<(String, String)> = Vec::new();

        for i in 0..zip.len() {
            let Ok(mut entry) = zip.by_index(i) else {
                continue;
            };
            let Ok(name_cow) = entry.name() else {
                continue;
            };
            let full = name_cow.into_owned();
            if !full.starts_with("assets/") {
                continue;
            }
            let Some((ns, rest)) = full.strip_prefix("assets/").and_then(|s| s.split_once('/'))
            else {
                continue;
            };

            if rest == "sounds.json" {
                let mut raw = String::new();
                if entry.read_to_string(&mut raw).is_ok()
                    && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw)
                {
                    for k in map.keys() {
                        sound_events.push(format!("{ns}:{k}"));
                    }
                }
            } else if rest == "font/default.json" {
                let mut raw = String::new();
                if entry.read_to_string(&mut raw).is_ok() {
                    mod_default_fonts.push((ns.to_owned(), raw));
                }
            } else if rest.starts_with("textures/tv_channels/") && rest.ends_with(".png.mcmeta") {
                let mut raw = String::new();
                if entry.read_to_string(&mut raw).is_ok() {
                    let png_key = full.trim_end_matches(".mcmeta").to_owned();
                    mcmeta_map.insert(png_key, raw);
                }
            } else if rest.starts_with("textures/gui/") && rest.ends_with(".png") {
                let rel = rest
                    .strip_prefix("textures/")
                    .unwrap_or(rest)
                    .trim_end_matches(".png");
                gui_entries.push((format!("{ns}:{rel}"), full));
            } else if rest.starts_with("textures/item/") && rest.ends_with(".png") {
                let stem = rest
                    .strip_prefix("textures/item/")
                    .unwrap_or(rest)
                    .trim_end_matches(".png");
                if !stem.contains('/') {
                    item_entries.push((format!("item:{ns}:{stem}"), full));
                }
            } else if rest.starts_with("textures/tv_channels/") && rest.ends_with(".png") {
                let stem = rest
                    .strip_prefix("textures/tv_channels/")
                    .unwrap_or(rest)
                    .trim_end_matches(".png")
                    .to_owned();
                tv_entries.push((ns.to_owned(), stem, full));
            }
        }

        if !sound_events.is_empty() {
            sound_events.sort();
            self.mod_sound_events
                .insert(mod_id.to_owned(), sound_events.clone());
        }

        // Pass 2: Decode & upload native GUI textures (`TextureOptions::NEAREST`)
        for (key, zip_path) in gui_entries {
            if let Ok(mut e) = zip.by_name(&zip_path) {
                let mut buf = Vec::new();
                if e.read_to_end(&mut buf).is_ok() {
                    self.upload_png_bytes(egui_ctx, &key, &buf);
                }
            }
        }

        // Pass 3: Decode & upload native mod item icons (`TextureOptions::NEAREST`)
        for (key, zip_path) in item_entries {
            if let Ok(mut e) = zip.by_name(&zip_path) {
                let mut buf = Vec::new();
                if e.read_to_end(&mut buf).is_ok() {
                    self.upload_png_bytes(egui_ctx, &key, &buf);
                }
            }
        }

        // Pass 4: Decode native animated TV channel flipbooks (`textures/tv_channels/*.png` + `.mcmeta`)
        for (ns, stem, zip_path) in tv_entries {
            if stem == "black_noise" {
                continue;
            }
            if let Ok(mut e) = zip.by_name(&zip_path) {
                let mut buf = Vec::new();
                if e.read_to_end(&mut buf).is_ok() {
                    let mcmeta = mcmeta_map.get(&zip_path).map(String::as_str);
                    if let Some(strip) =
                        decode_animated_strip(&ns, &stem, &buf, mcmeta, &sound_events)
                    {
                        self.tv_channels.push(strip);
                    }
                }
            }
        }
        // Pass 5: Parse any mod-specific `assets/<ns>/font/default.json` bitmap overrides
        for (ns, font_json_raw) in mod_default_fonts {
            if let Ok(val) = serde_json::from_str::<Value>(&font_json_raw)
                && let Some(providers) = val.get("providers").and_then(Value::as_array)
            {
                let mut font = NativeBitmapFont::new();
                for prov in providers {
                    let ptype = prov.get("type").and_then(Value::as_str).unwrap_or("");
                    if ptype == "space"
                        && let Some(adv) = prov
                            .get("advances")
                            .and_then(|a| a.get(" "))
                            .and_then(Value::as_f64)
                    {
                        font.space_advance_px = (adv as f32).clamp(1.0, 16.0);
                    } else if ptype == "bitmap"
                        && let Some(file_spec) = prov.get("file").and_then(Value::as_str)
                    {
                        let (f_ns, f_path) = file_spec
                            .split_once(':')
                            .unwrap_or((ns.as_str(), file_spec));
                        let zip_tex = format!("assets/{f_ns}/textures/{f_path}");
                        if let Ok(mut e) = zip.by_name(&zip_tex) {
                            let mut buf = Vec::new();
                            if e.read_to_end(&mut buf).is_ok() {
                                let tex_key = format!("font:{f_ns}:{f_path}");
                                if let Some((tex_id, w, h, rgba)) =
                                    self.upload_png_bytes_returning(egui_ctx, &tex_key, &buf)
                                {
                                    ingest_bitmap_font_provider(
                                        &mut font,
                                        prov,
                                        tex_id,
                                        w,
                                        h,
                                        &rgba,
                                        true,
                                    );
                                }
                            }
                        }
                    }
                }
                if !font.is_empty() {
                    self.mod_fonts.insert(ns, font);
                }
            }
        }
    }

    fn load_vanilla_bitmap_font(&mut self, egui_ctx: &egui::Context, vanilla_resources_dir: &Path) {
        let def_path = vanilla_resources_dir
            .join("assets")
            .join("minecraft")
            .join("font")
            .join("include")
            .join("default.json");
        let Ok(raw) = fs::read_to_string(&def_path) else {
            return;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return;
        };
        let Some(providers) = val.get("providers").and_then(Value::as_array) else {
            return;
        };

        // Load `ascii.png` FIRST so core ASCII glyphs always get crisp `8x8` Mojangles metrics,
        // followed by `accented.png` (Spanish/European accents) and `nonlatin_european.png`!
        let mut ordered: Vec<&Value> = providers.iter().collect();
        ordered.sort_by_key(|p| {
            let f = p.get("file").and_then(Value::as_str).unwrap_or("");
            if f.contains("ascii.png") {
                0
            } else if f.contains("accented.png") {
                1
            } else {
                2
            }
        });

        let mut font = NativeBitmapFont::new();
        for prov in ordered {
            if prov.get("type").and_then(Value::as_str) != Some("bitmap") {
                continue;
            }
            let Some(file_spec) = prov.get("file").and_then(Value::as_str) else {
                continue;
            };
            let (ns, rel) = file_spec.split_once(':').unwrap_or(("minecraft", file_spec));
            let disk_path = vanilla_resources_dir
                .join("assets")
                .join(ns)
                .join("textures")
                .join(rel);
            let Ok(bytes) = fs::read(&disk_path) else {
                continue;
            };
            let tex_key = format!("font:{ns}:{rel}");
            if let Some((tex_id, w, h, rgba)) =
                self.upload_png_bytes_returning(egui_ctx, &tex_key, &bytes)
            {
                ingest_bitmap_font_provider(&mut font, prov, tex_id, w, h, &rgba, false);
            }
        }
        self.mc_default_font = font;
    }

    fn upload_png_bytes_returning(
        &mut self,
        egui_ctx: &egui::Context,
        key: &str,
        bytes: &[u8],
    ) -> Option<(egui::TextureId, u32, u32, Vec<u8>)> {
        let (w, h, rgba) = decode_png_rgba(bytes).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let color_img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let handle = egui_ctx.load_texture(
            format!("native_mod_{key}"),
            color_img,
            egui::TextureOptions::NEAREST,
        );
        let id = handle.id();
        self.handles.insert(key.to_owned(), handle);
        self.texture_ids.insert(key.to_owned(), (id, [w, h]));
        Some((id, w, h, rgba))
    }

    /// Copies all loaded vanilla HUD/item sprites and custom `survivors:*` pixel-art icon
    /// handles into a [`studio_gameplay::SurvivorsTextureAtlas`].
    pub fn sync_to_survivors_atlas(&self, atlas: &mut studio_gameplay::SurvivorsTextureAtlas) {
        atlas.textures = self.texture_ids.clone();
    }

    /// Copies all loaded vanilla item sprites and custom `sims:*` icons into a
    /// [`studio_gameplay::SimsTextureAtlas`].
    pub fn sync_to_sims_atlas(&self, atlas: &mut studio_gameplay::SimsTextureAtlas) {
        atlas.textures = self.texture_ids.clone();
    }

    fn upload_png_bytes_chroma_key(
        &mut self,
        egui_ctx: &egui::Context,
        key: &str,
        bytes: &[u8],
    ) {
        let Ok((w, h, mut rgba)) = decode_png_rgba(bytes) else {
            return;
        };
        if w == 0 || h == 0 {
            return;
        }
        for px in rgba.chunks_exact_mut(4) {
            if px[0] > 220 && px[1] < 45 && px[2] > 220 {
                px[3] = 0;
            }
        }
        let color_img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let handle = egui_ctx.load_texture(
            format!("native_mod_{key}"),
            color_img,
            egui::TextureOptions::NEAREST,
        );
        let id = handle.id();
        self.handles.insert(key.to_owned(), handle);
        self.texture_ids.insert(key.to_owned(), (id, [w, h]));
    }

    fn upload_png_bytes(&mut self, egui_ctx: &egui::Context, key: &str, bytes: &[u8]) {
        let _ = self.upload_png_bytes_returning(egui_ctx, key, bytes);
    }
}

fn ingest_bitmap_font_provider(
    out: &mut NativeBitmapFont,
    prov: &Value,
    tex_id: egui::TextureId,
    img_w: u32,
    img_h: u32,
    rgba: &[u8],
    overwrite_existing: bool,
) {
    let Some(rows_arr) = prov.get("chars").and_then(Value::as_array) else {
        return;
    };
    let rows_count = rows_arr.len() as u32;
    if rows_count == 0 || img_w == 0 || img_h == 0 {
        return;
    }
    let cols_count = rows_arr
        .first()
        .and_then(Value::as_str)
        .map(|s| s.chars().count() as u32)
        .unwrap_or(0);
    if cols_count == 0 {
        return;
    }

    let cell_w = img_w / cols_count;
    let cell_h = img_h / rows_count;
    if cell_w == 0 || cell_h == 0 {
        return;
    }

    let height_px = prov
        .get("height")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(8.0)
        .max(1.0);
    let ascent_px = prov
        .get("ascent")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .unwrap_or(7.0);
    let scale_ratio = height_px / (cell_h as f32);
    let render_w_px = (cell_w as f32) * scale_ratio;

    let fw = img_w as f32;
    let fh = img_h as f32;

    for (r_idx, row_val) in rows_arr.iter().enumerate() {
        let Some(row_str) = row_val.as_str() else {
            continue;
        };
        let r = r_idx as u32;
        for (c_idx, ch) in row_str.chars().enumerate() {
            let c = c_idx as u32;
            if c >= cols_count || ch == '\0' || ch == ' ' {
                continue;
            }
            if !overwrite_existing && out.glyphs.contains_key(&ch) {
                continue;
            }

            // Measure exact rightmost opaque pixel column inside the cell (exact Minecraft `BitmapProvider` algorithm!)
            let x0 = c * cell_w;
            let y0 = r * cell_h;
            let mut rightmost: Option<u32> = None;
            'col_scan: for lx in (0..cell_w).rev() {
                for ly in 0..cell_h {
                    let px_idx = (((y0 + ly) * img_w + (x0 + lx)) * 4) as usize;
                    if px_idx + 3 < rgba.len() && rgba[px_idx + 3] > 0 {
                        rightmost = Some(lx);
                        break 'col_scan;
                    }
                }
            }
            let glyph_px = rightmost.map_or(0.0, |rx| ((rx + 1) as f32) * scale_ratio);
            let advance_px = if glyph_px <= 0.0 {
                4.0
            } else {
                (glyph_px + 1.0).ceil()
            };

            let uv = egui::Rect::from_min_max(
                egui::pos2((x0 as f32) / fw, (y0 as f32) / fh),
                egui::pos2(((x0 + cell_w) as f32) / fw, ((y0 + cell_h) as f32) / fh),
            );
            out.glyphs.insert(
                ch,
                BitmapGlyph {
                    tex_id,
                    uv,
                    width_px: render_w_px,
                    height_px,
                    ascent_px,
                    advance_px,
                },
            );
        }
    }
}

fn resolve_jar_path(project_root: &Path, stored: &Path) -> PathBuf {
    if stored.is_absolute() && stored.is_file() {
        return stored.to_path_buf();
    }
    let joined = project_root.join(stored);
    if joined.is_file() {
        return joined;
    }
    if let Some(file_name) = stored.file_name() {
        let fallback = project_root
            .join(".local")
            .join("horizon-home")
            .join("jars")
            .join(file_name);
        if fallback.is_file() {
            return fallback;
        }
    }
    stored.to_path_buf()
}

fn tv_channel_priority(id: &str) -> u32 {
    match id {
        "villager_news" => 0,
        "dance_music" => 1,
        "colour_test" => 2,
        "ocean_sunset" => 3,
        "block_game" => 4,
        "pong" => 5,
        "heart_screensaver" => 6,
        "white_noise" => 7,
        "silly_face" => 8,
        "herobrine" => 9,
        "rip_blizzard" => 10,
        _ => 20,
    }
}

fn pair_tv_channel_sound(ns: &str, stem: &str, sound_events: &[String]) -> Option<String> {
    // 1. Exact stem match (`block.television.channel.<stem>`)
    let exact = format!("{ns}:block.television.channel.{stem}");
    if sound_events.iter().any(|s| s == &exact) {
        return Some(exact);
    }
    // 2. Canonical aliases matching MrCrayfish's Refurbished Furniture channel->sound table
    let alias = match stem {
        "block_game" => Some("blocky_game"),
        "pong" => Some("retro_song"),
        "heart_screensaver" | "silly_face" => Some("chirp_song"),
        "herobrine" | "rip_blizzard" => Some("white_noise"),
        _ => None,
    };
    if let Some(a) = alias {
        let candidate = format!("{ns}:block.television.channel.{a}");
        if sound_events.iter().any(|s| s == &candidate) {
            return Some(candidate);
        }
    }
    // 3. Fallback to any real television channel sound in the mod's sounds.json
    sound_events
        .iter()
        .find(|s| s.contains("television.channel."))
        .cloned()
}

fn decode_animated_strip(
    ns: &str,
    stem: &str,
    png_bytes: &[u8],
    mcmeta_json: Option<&str>,
    sound_events: &[String],
) -> Option<NativeAnimatedStrip> {
    let (w, h, rgba) = decode_png_rgba(png_bytes).ok()?;
    if w == 0 || h == 0 {
        return None;
    }
    let frame_w = w;
    let frame_h = w.min(h);
    let frame_count = (h / frame_h).max(1) as usize;

    let mut frames = Vec::with_capacity(frame_count);
    for f in 0..frame_count {
        let mut pixels = Vec::with_capacity((frame_w * frame_h) as usize);
        let y_off = (f as u32) * frame_h;
        for py in 0..frame_h {
            for px in 0..frame_w {
                let idx = (((y_off + py) * w + px) * 4) as usize;
                let p = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
                pixels.push(p);
            }
        }
        frames.push(pixels);
    }

    let mut frametime_ticks = 2.0f32;
    let mut interpolate = false;
    let mut sequence: Vec<usize> = (0..frame_count).collect();

    if let Some(raw_mc) = mcmeta_json
        && let Ok(val) = serde_json::from_str::<Value>(raw_mc)
        && let Some(anim) = val.get("animation").and_then(Value::as_object)
    {
        if let Some(ft) = anim.get("frametime").and_then(Value::as_f64) {
            frametime_ticks = (ft as f32).clamp(1.0, 200.0);
        }
        if let Some(interp) = anim.get("interpolate").and_then(Value::as_bool) {
            interpolate = interp;
        }
        if let Some(arr) = anim.get("frames").and_then(Value::as_array) {
            let mut parsed = Vec::new();
            for item in arr {
                if let Some(idx) = item.as_u64() {
                    if (idx as usize) < frame_count {
                        parsed.push(idx as usize);
                    }
                } else if let Some(idx) = item.get("index").and_then(Value::as_u64)
                    && (idx as usize) < frame_count
                {
                    parsed.push(idx as usize);
                }
            }
            if !parsed.is_empty() {
                sequence = parsed;
            }
        }
    }

    let title = studio_hmod::subsystem_port::pretty_resource_name(stem);
    let sound_event = pair_tv_channel_sound(ns, stem, sound_events);

    Some(NativeAnimatedStrip {
        id: stem.to_owned(),
        title,
        sound_event,
        frame_width: frame_w,
        frame_height: frame_h,
        sequence,
        frames,
        frametime_ticks,
        interpolate,
    })
}

/// Pushes emissive 3D pixel-perfect CRT screen quads directly onto a live `television` block's
/// recessed front glass (`from [2.95, 1.95, 13.52]` to `[13.05, 11.05, 13.52]` in 1/16 block units,
/// matching `assets/refurbished_furniture/models/block/television_on.json` 1:1 across all 4 facings).
///
/// Returns `(screen_world_center, avg_rgb_01)` so the host can also cast a real colored dynamic
/// glow light from the live TV broadcast onto the room!
#[allow(clippy::too_many_arguments)]
pub fn push_animated_tv_screen_quads(
    out: &mut Vec<Vertex>,
    cell: glam::IVec3,
    facing: &str,
    strip: &NativeAnimatedStrip,
    elapsed_s: f32,
    white_uv: [f32; 4],
    cam_pos: Vec3,
) -> (Vec3, [f32; 3]) {
    let (pixels, avg_rgb) = strip.sample_frame(elapsed_s);
    let fw = strip.frame_width.max(1) as usize;
    let fh = strip.frame_height.max(1) as usize;

    // Exact CRT screen recess dimensions from `television_on.json` (in blocks, 1/16 units):
    // X: 3.0..13.0 (width 10/16 = 0.625), Y: 2.0..11.0 (height 9/16 = 0.5625), Z: 13.62/16 (0.85125)
    let half_w = 5.0 / 16.0;
    let half_h = 4.5 / 16.0;
    let center_y = 6.5 / 16.0;
    let front_offset = (13.62 - 8.0) / 16.0; // +0.35125 from block center along screen normal

    // Exact Minecraft blockstate rotation matching `blockstates/television.json` (`facing=north` => y=0, +Z screen)
    let (right, normal) = match facing {
        "east" => (Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.0, 0.0)),
        "south" => (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0)),
        "west" => (Vec3::new(0.0, 0.0, 1.0), Vec3::new(-1.0, 0.0, 0.0)),
        _ => (Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0)),
    };
    let up = Vec3::Y;

    let block_center = Vec3::new(
        cell.x as f32 + 0.5,
        cell.y as f32 + center_y,
        cell.z as f32 + 0.5,
    );
    let screen_center = block_center + normal * front_offset;
    let top_left = screen_center - right * half_w + up * half_h;

    let dx = right * ((2.0 * half_w) / (fw as f32));
    let dy = -up * ((2.0 * half_h) / (fh as f32));

    let u0 = white_uv[0];
    let v0 = white_uv[1];
    let u1 = white_uv[2];
    let v1 = white_uv[3];

    out.reserve(fw * fh * 4);
    for py in 0..fh {
        let row_origin = top_left + dy * (py as f32);
        for px in 0..fw {
            let c = pixels[py * fw + px];
            if c[3] < 8 {
                continue;
            }
            let color = pack_rgba8(
                f32::from(c[0]) / 255.0,
                f32::from(c[1]) / 255.0,
                f32::from(c[2]) / 255.0,
                1.0,
            );
            let tl = row_origin + dx * (px as f32) - cam_pos;
            let tr = tl + dx;
            let br = tr + dy;
            let bl = tl + dy;

            // CCW front-facing order `[bl, br, tr, tl]` (`(br - bl) x (tl - bl) = right x up = +normal`)
            for (p, uv) in [
                (bl, [u0, v1]),
                (br, [u1, v1]),
                (tr, [u1, v0]),
                (tl, [u0, v0]),
            ] {
                out.push(Vertex {
                    pos: p.to_array(),
                    uv,
                    layer: 0,
                    color,
                    light: FULL_BRIGHT_LIGHT,
                    normal: [0, 127, 0, -127],
                    glint_uv: [0.0, 0.0],
                });
            }
        }
    }

    (screen_center + normal * 0.25, avg_rgb)
}
