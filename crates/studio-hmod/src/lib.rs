//! Native Horizon API 0.2 `.hmod` content mod exporter, Java `.jar` Tier-1 importer,
//! and validator for MC Rust Studio.
//!
//! Generates strictly compliant Horizon API `0.2` `--dev-mod` folders and `.hmod` ZIP archives
//! verified directly against `horizon_mod_package::Package` and `horizon_mod_package::Content`.
//! Zero Mojang/vanilla or third-party copyrighted assets are ever bundled in the repository.

#![forbid(unsafe_code)]

pub mod java_import;
pub mod mod_behaviors;
pub mod subsystem_port;

use horizon_mod_package::{Content, Manifest, Package};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use studio_timeline::Sequence;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

// Re-export serde/serde_json so sibling workspace crates (e.g. studio-horizon) can share the
// exact same serialization dependencies cleanly.
pub use serde;
pub use serde_json;
pub use zip;

/// Namespaces reserved by Minecraft, common convention tags, or Horizon itself.
const RESERVED_MOD_IDS: &[&str] = &["minecraft", "c", "horizon"];

/// Horizon content API version emitted into `horizon-mod.toml`.
pub const HORIZON_API_VERSION: &str = horizon_mod_package::manifest::API;

/// Definition of a custom content block exported to `data/<id>/horizon/block/<name>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomBlockDef {
    /// Block path identifier (`[a-z0-9_.-]`, e.g. `"studio_marker_block"`).
    pub name: String,
    /// Human-readable display name written to `assets/<id>/lang/en_us.json`.
    pub display_name: String,
    /// Vanilla template block identifier (e.g. `"minecraft:stone"`).
    pub template: String,
    /// Optional hand-mining destroy time (`>= 0.0` or `-1.0` for unbreakable).
    pub hardness: Option<f32>,
    /// Optional emitted light level (`0..=15`).
    pub light: Option<u8>,
    /// Optional vanilla block whose sounds this block copies (e.g. `"minecraft:amethyst_block"`).
    pub sounds: Option<String>,
    /// Whether the block requires the correct tool to drop.
    pub requires_tool: Option<bool>,
}

/// Definition of a custom content item exported to `data/<id>/horizon/item/<name>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomItemDef {
    /// Item path identifier (`[a-z0-9_.-]`, e.g. `"studio_director_wand"`).
    pub name: String,
    /// Human-readable display name written to `assets/<id>/lang/en_us.json`.
    pub display_name: String,
    /// Vanilla template item identifier (e.g. `"minecraft:stick"`).
    pub template: String,
    /// Optional stack size (`1..=99`).
    pub max_stack_size: Option<u8>,
}

/// Definition of a custom crafting recipe exported to `data/<id>/recipe/<name>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomRecipeDef {
    /// Recipe file stem (`[a-z0-9_.-]`).
    pub name: String,
    /// Standard Minecraft 26.3 recipe JSON object.
    pub recipe_json: serde_json::Value,
}

/// Complete Studio-authored Horizon API 0.2 content mod project.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StudioModProject {
    /// Mod identifier (`[a-z0-9_]`, 1..=64 chars, never `"minecraft"`, `"c"`, or `"horizon"`).
    pub id: String,
    /// Display name shown in Horizon's Mods screen.
    pub name: String,
    /// Valid SemVer string (e.g. `"0.1.0"`).
    pub version: String,
    /// Short human-readable mod description.
    pub description: String,
    /// Mod author list.
    pub authors: Vec<String>,
    /// License identifier (default `"MIT"`).
    pub license: String,
    /// Custom blocks emitted under `data/<id>/horizon/block/*.json`.
    pub custom_blocks: Vec<CustomBlockDef>,
    /// Custom items emitted under `data/<id>/horizon/item/*.json`.
    pub custom_items: Vec<CustomItemDef>,
    /// Custom recipes emitted under `data/<id>/recipe/*.json`.
    pub custom_recipes: Vec<CustomRecipeDef>,
    /// Optional worldgen JSON overrides placed under `data/<id>/worldgen/...`.
    pub worldgen_overrides: BTreeMap<String, serde_json::Value>,
    /// Optional Rhai experience script embedded at `data/<id>/experience_script.rhai`.
    pub rhai_script: Option<String>,
    /// Optional Studio timeline sequence embedded at `data/<id>/studio_experience.mcstudio.json`.
    pub sequence: Option<Sequence>,
}

impl Default for StudioModProject {
    fn default() -> Self {
        Self {
            id: "studio_mod".to_owned(),
            name: "Studio Mod".to_owned(),
            version: "0.1.0".to_owned(),
            description: "Content mod created with MC Rust Studio for Horizon API 0.2.".to_owned(),
            authors: vec!["MC Rust Studio Creator".to_owned()],
            license: "MIT".to_owned(),
            custom_blocks: Vec::new(),
            custom_items: Vec::new(),
            custom_recipes: Vec::new(),
            worldgen_overrides: BTreeMap::new(),
            rhai_script: None,
            sequence: None,
        }
    }
}

impl StudioModProject {
    /// Creates a ready-to-test Horizon API 0.2 content mod from a Studio experience, including:
    /// - A sample custom glowing studio block (`studio_marker_block`)
    /// - A sample custom item (`studio_director_wand`)
    /// - A crafting recipe for `studio_marker_block`
    /// - Embedded Studio sequence (`studio_experience.mcstudio.json`) and Rhai script
    pub fn starter_from_experience(title: &str, sequence: &Sequence, rhai_script: &str) -> Self {
        let display_title = {
            let trimmed = title.trim();
            if trimmed.is_empty() {
                "Studio Experience"
            } else {
                trimmed
            }
        };
        let id = sanitize_mod_id(display_title);
        let marker_full_id = format!("{id}:studio_marker_block");

        let custom_blocks = vec![CustomBlockDef {
            name: "studio_marker_block".to_owned(),
            display_name: format!("{display_title} Marker Block"),
            template: "minecraft:stone".to_owned(),
            hardness: Some(1.5),
            light: Some(12),
            sounds: Some("minecraft:amethyst_block".to_owned()),
            requires_tool: Some(false),
        }];

        let custom_items = vec![CustomItemDef {
            name: "studio_director_wand".to_owned(),
            display_name: format!("{display_title} Director Wand"),
            template: "minecraft:stick".to_owned(),
            max_stack_size: Some(1),
        }];

        let custom_recipes = vec![CustomRecipeDef {
            name: "studio_marker_block".to_owned(),
            recipe_json: serde_json::json!({
                "type": "minecraft:crafting_shaped",
                "category": "building",
                "pattern": [
                    "GGG",
                    "GSG",
                    "GGG"
                ],
                "key": {
                    "G": "minecraft:gold_nugget",
                    "S": "minecraft:stone"
                },
                "result": {
                    "id": marker_full_id,
                    "count": 1
                }
            }),
        }];

        let script_body = if rhai_script.trim().is_empty() {
            "// MC Rust Studio embedded experience script\n".to_owned()
        } else {
            rhai_script.to_owned()
        };

        Self {
            id,
            name: display_title.to_owned(),
            version: "0.1.0".to_owned(),
            description: format!(
                "{display_title} — native Horizon API {HORIZON_API_VERSION} content mod exported by MC Rust Studio."
            ),
            authors: vec!["MC Rust Studio Creator".to_owned()],
            license: "MIT".to_owned(),
            custom_blocks,
            custom_items,
            custom_recipes,
            worldgen_overrides: BTreeMap::new(),
            rhai_script: Some(script_body),
            sequence: Some(sequence.clone()),
        }
    }
}

/// Summary of files emitted by [`export_dev_mod_dir`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HmodExportReport {
    pub mod_id: String,
    pub output_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub written_files: Vec<PathBuf>,
    pub block_count: usize,
    pub item_count: usize,
    pub recipe_count: usize,
    pub worldgen_override_count: usize,
}

/// Sanitizes an arbitrary string into a valid Horizon mod id:
/// - `[a-z0-9_]`, length `1..=64`
/// - Never `"minecraft"`, `"c"`, or `"horizon"`
/// - Never a reserved Windows device name (`con`, `prn`, `aux`, `nul`, `com1..9`, `lpt1..9`)
pub fn sanitize_mod_id(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(64));
    let mut last_underscore = true;

    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            cleaned.push(ch.to_ascii_lowercase());
            last_underscore = false;
        } else if (ch == '_' || ch == '-' || ch.is_ascii_whitespace() || ch == '.' || ch == '/')
            && !last_underscore
        {
            cleaned.push('_');
            last_underscore = true;
        }
    }

    let trimmed = cleaned.trim_matches('_');
    let mut id = if trimmed.is_empty() {
        "studio_mod".to_owned()
    } else {
        trimmed.to_owned()
    };

    if id.len() > 64 {
        id.truncate(64);
        let retrimmed = id.trim_end_matches('_').to_owned();
        id = if retrimmed.is_empty() {
            "studio_mod".to_owned()
        } else {
            retrimmed
        };
    }

    if is_reserved_mod_id(&id) {
        let mut prefixed = format!("studio_{id}");
        if prefixed.len() > 64 {
            prefixed.truncate(64);
            let retrimmed = prefixed.trim_end_matches('_').to_owned();
            prefixed = if retrimmed.is_empty() {
                "studio_mod".to_owned()
            } else {
                retrimmed
            };
        }
        id = prefixed;
    }

    id
}

fn is_reserved_mod_id(id: &str) -> bool {
    RESERVED_MOD_IDS.contains(&id)
        || matches!(id, "con" | "prn" | "aux" | "nul")
        || (id.len() == 4
            && (id.starts_with("com") || id.starts_with("lpt"))
            && matches!(id.as_bytes()[3], b'1'..=b'9'))
}

fn sanitize_resource_stem(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut last_sep = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if (ch == '_' || ch == '-' || ch.is_ascii_whitespace()) && !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    let trimmed = out.trim_matches(['_', '-', '.']);
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn sanitize_worldgen_rel_path(raw: &str) -> String {
    let normalized = raw.replace('\\', "/");
    let stripped = normalized
        .trim_start_matches('/')
        .strip_prefix("worldgen/")
        .unwrap_or(normalized.trim_start_matches('/'));

    let mut segments: Vec<String> = Vec::new();
    for seg in stripped.split('/') {
        let cleaned: String = seg
            .chars()
            .filter_map(|c| {
                if c.is_ascii_alphanumeric() {
                    Some(c.to_ascii_lowercase())
                } else if matches!(c, '_' | '-' | '.') {
                    Some(c)
                } else if c.is_ascii_whitespace() {
                    Some('_')
                } else {
                    None
                }
            })
            .collect();
        if !cleaned.is_empty() && cleaned != "." && cleaned != ".." {
            segments.push(cleaned);
        }
    }

    if segments.is_empty() {
        return "override.json".to_owned();
    }
    let mut joined = segments.join("/");
    if !joined.ends_with(".json") {
        joined.push_str(".json");
    }
    joined
}

fn normalize_vanilla_id(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return fallback.to_owned();
    }
    let path = match trimmed.split_once(':') {
        Some(("minecraft", p)) => p,
        Some((_, _)) => return fallback.to_owned(),
        None => trimmed.as_str(),
    };
    let valid_path = !path.is_empty()
        && path
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_./-".contains(&b));
    if valid_path {
        format!("minecraft:{path}")
    } else {
        fallback.to_owned()
    }
}

fn sanitize_semver(raw: &str) -> String {
    let trimmed = raw.trim();
    if is_basic_semver(trimmed) {
        trimmed.to_owned()
    } else {
        "0.1.0".to_owned()
    }
}

fn is_basic_semver(version: &str) -> bool {
    let core = version
        .split_once(['-', '+'])
        .map_or(version, |(core, _)| core);
    let mut parts = core.split('.');
    let Some(major) = parts.next() else {
        return false;
    };
    let Some(minor) = parts.next() else {
        return false;
    };
    let Some(patch) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    [major, minor, patch]
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn escape_toml_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Emits a strictly valid Horizon API `0.2` `horizon-mod.toml` manifest for `project`.
///
/// Per `vendor/horizon/crates/horizon-mod-package/src/manifest.rs`, Horizon API `0.2` content mods
/// require `api = "0.2"`, `side = "both"`, and `capabilities = ["registries"]`.
pub fn build_horizon_mod_toml(project: &StudioModProject) -> String {
    let id = sanitize_mod_id(&project.id);
    let name = {
        let trimmed = project.name.trim();
        if trimmed.is_empty() {
            id.as_str()
        } else {
            trimmed
        }
    };
    let version = sanitize_semver(&project.version);
    let description = project.description.trim();
    let license = {
        let trimmed = project.license.trim();
        if trimmed.is_empty() { "MIT" } else { trimmed }
    };

    let authors_toml: Vec<String> = project
        .authors
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(escape_toml_string)
        .collect();

    let mut out = String::new();
    let _ = writeln!(out, "id = {}", escape_toml_string(&id));
    let _ = writeln!(out, "name = {}", escape_toml_string(name));
    let _ = writeln!(out, "version = {}", escape_toml_string(&version));
    let _ = writeln!(out, "description = {}", escape_toml_string(description));
    let _ = writeln!(out, "authors = [{}]", authors_toml.join(", "));
    let _ = writeln!(out, "license = {}", escape_toml_string(license));
    let _ = writeln!(out, "api = {}", escape_toml_string(HORIZON_API_VERSION));
    let _ = writeln!(out, "side = \"both\"");
    let _ = writeln!(out, "capabilities = [\"registries\"]");
    out
}

#[derive(Serialize)]
struct HorizonBlockPropertiesJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    hardness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    light: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sounds: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    requires_tool: Option<bool>,
}

impl HorizonBlockPropertiesJson {
    fn is_empty(&self) -> bool {
        self.hardness.is_none()
            && self.light.is_none()
            && self.sounds.is_none()
            && self.requires_tool.is_none()
    }
}

#[derive(Serialize)]
struct HorizonBlockFileJson {
    template: String,
    #[serde(skip_serializing_if = "HorizonBlockPropertiesJson::is_empty")]
    properties: HorizonBlockPropertiesJson,
}

#[derive(Serialize)]
struct HorizonItemFileJson {
    template: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_stack_size: Option<u8>,
}

fn write_bytes(path: &Path, bytes: &[u8], written: &mut Vec<PathBuf>) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    fs::write(path, bytes).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    written.push(path.to_path_buf());
    Ok(())
}

/// Exports a ready-to-run Horizon `--dev-mod` directory containing ONLY creator-authored content.
///
/// Emits:
/// - `horizon-mod.toml`
/// - `assets/<id>/lang/en_us.json`
/// - `data/<id>/horizon/block/<name>.json`
/// - `data/<id>/horizon/item/<name>.json`
/// - `data/<id>/recipe/<name>.json`
/// - `data/<id>/worldgen/<rel_path>` (for each `worldgen_overrides` entry)
/// - `data/<id>/studio_experience.mcstudio.json` (when `sequence` is `Some`)
/// - `data/<id>/experience_script.rhai` (when `rhai_script` is `Some`)
/// - `README_HMOD.md`
///
/// Never copies any Mojang/vanilla assets.
pub fn export_dev_mod_dir(
    output_dir: &Path,
    project: &StudioModProject,
) -> Result<HmodExportReport, String> {
    fs::create_dir_all(output_dir).map_err(|e| {
        format!(
            "Failed to create dev-mod output directory {}: {e}",
            output_dir.display()
        )
    })?;

    let mod_id = sanitize_mod_id(&project.id);
    let mut written_files = Vec::new();
    let mut lang: BTreeMap<String, String> = BTreeMap::new();
    lang.insert(
        format!("mod.{mod_id}.name"),
        if project.name.trim().is_empty() {
            mod_id.clone()
        } else {
            project.name.trim().to_owned()
        },
    );

    // 1. horizon-mod.toml
    let manifest_path = output_dir.join(horizon_mod_package::manifest::MANIFEST);
    let manifest_toml = build_horizon_mod_toml(project);
    write_bytes(&manifest_path, manifest_toml.as_bytes(), &mut written_files)?;

    // 2. Custom blocks -> data/<id>/horizon/block/<name>.json
    let mut block_names_used = std::collections::BTreeSet::new();
    let mut block_count = 0usize;
    for (idx, block) in project.custom_blocks.iter().enumerate() {
        let mut stem = sanitize_resource_stem(&block.name, &format!("block_{idx}"));
        if !block_names_used.insert(stem.clone()) {
            stem = format!("{stem}_{idx}");
            block_names_used.insert(stem.clone());
        }
        let hardness = block.hardness.and_then(|h| {
            if !h.is_finite() {
                None
            } else if h < 0.0 && (h - (-1.0)).abs() > f32::EPSILON {
                Some(0.0)
            } else {
                Some(h)
            }
        });
        let light = block.light.map(|l| l.min(15));
        let sounds = block
            .sounds
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| normalize_vanilla_id(s, "minecraft:stone"));

        let file_json = HorizonBlockFileJson {
            template: normalize_vanilla_id(&block.template, "minecraft:stone"),
            properties: HorizonBlockPropertiesJson {
                hardness,
                light,
                sounds,
                requires_tool: block.requires_tool,
            },
        };
        let bytes = serde_json::to_vec_pretty(&file_json)
            .map_err(|e| format!("Failed to serialize block {stem}: {e}"))?;
        let block_path = output_dir
            .join("data")
            .join(&mod_id)
            .join("horizon")
            .join("block")
            .join(format!("{stem}.json"));
        write_bytes(&block_path, &bytes, &mut written_files)?;

        let label = if block.display_name.trim().is_empty() {
            stem.clone()
        } else {
            block.display_name.trim().to_owned()
        };
        lang.insert(format!("block.{mod_id}.{stem}"), label.clone());
        lang.insert(format!("item.{mod_id}.{stem}"), label);
        block_count += 1;
    }

    // 3. Custom items -> data/<id>/horizon/item/<name>.json
    let mut item_names_used = block_names_used.clone();
    let mut item_count = 0usize;
    for (idx, item) in project.custom_items.iter().enumerate() {
        let mut stem = sanitize_resource_stem(&item.name, &format!("item_{idx}"));
        if !item_names_used.insert(stem.clone()) {
            stem = format!("{stem}_item_{idx}");
            item_names_used.insert(stem.clone());
        }
        let file_json = HorizonItemFileJson {
            template: normalize_vanilla_id(&item.template, "minecraft:stick"),
            max_stack_size: item.max_stack_size.map(|n| n.clamp(1, 99)),
        };
        let bytes = serde_json::to_vec_pretty(&file_json)
            .map_err(|e| format!("Failed to serialize item {stem}: {e}"))?;
        let item_path = output_dir
            .join("data")
            .join(&mod_id)
            .join("horizon")
            .join("item")
            .join(format!("{stem}.json"));
        write_bytes(&item_path, &bytes, &mut written_files)?;

        let label = if item.display_name.trim().is_empty() {
            stem.clone()
        } else {
            item.display_name.trim().to_owned()
        };
        lang.insert(format!("item.{mod_id}.{stem}"), label);
        item_count += 1;
    }

    // 4. Language table -> assets/<id>/lang/en_us.json
    let lang_bytes = serde_json::to_vec_pretty(&lang)
        .map_err(|e| format!("Failed to serialize en_us.json: {e}"))?;
    let lang_path = output_dir
        .join("assets")
        .join(&mod_id)
        .join("lang")
        .join("en_us.json");
    write_bytes(&lang_path, &lang_bytes, &mut written_files)?;

    // 5. Custom recipes -> data/<id>/recipe/<name>.json
    let mut recipe_count = 0usize;
    for (idx, recipe) in project.custom_recipes.iter().enumerate() {
        let stem = sanitize_resource_stem(&recipe.name, &format!("recipe_{idx}"));
        let bytes = serde_json::to_vec_pretty(&recipe.recipe_json)
            .map_err(|e| format!("Failed to serialize recipe {stem}: {e}"))?;
        let recipe_path = output_dir
            .join("data")
            .join(&mod_id)
            .join("recipe")
            .join(format!("{stem}.json"));
        write_bytes(&recipe_path, &bytes, &mut written_files)?;
        recipe_count += 1;
    }

    // 6. Optional worldgen JSON overrides -> data/<id>/worldgen/...
    let mut worldgen_override_count = 0usize;
    for (rel, value) in &project.worldgen_overrides {
        let clean_rel = sanitize_worldgen_rel_path(rel);
        let bytes = serde_json::to_vec_pretty(value)
            .map_err(|e| format!("Failed to serialize worldgen override {clean_rel}: {e}"))?;
        let mut target = output_dir.join("data").join(&mod_id).join("worldgen");
        for part in clean_rel.split('/') {
            target.push(part);
        }
        write_bytes(&target, &bytes, &mut written_files)?;
        worldgen_override_count += 1;
    }

    // 7. Optional embedded Studio sequence -> data/<id>/studio_experience.mcstudio.json
    if let Some(sequence) = &project.sequence {
        let seq_bytes = serde_json::to_vec_pretty(sequence)
            .map_err(|e| format!("Failed to serialize Studio sequence: {e}"))?;
        let seq_path = output_dir
            .join("data")
            .join(&mod_id)
            .join("studio_experience.mcstudio.json");
        write_bytes(&seq_path, &seq_bytes, &mut written_files)?;
    }

    // 8. Optional embedded Rhai script -> data/<id>/experience_script.rhai
    if let Some(script) = &project.rhai_script {
        // Horizon's content-file safety scanner refuses files whose header begins with `#!`
        // (unless `#[`), so prefix a harmless Rhai comment if a script starts with `#!`.
        let safe_script = if script.starts_with("#!") && !script.starts_with("#[") {
            format!("// MC Rust Studio Rhai script\n{script}")
        } else {
            script.clone()
        };
        let script_path = output_dir
            .join("data")
            .join(&mod_id)
            .join("experience_script.rhai");
        write_bytes(&script_path, safe_script.as_bytes(), &mut written_files)?;
    }

    // 9. README_HMOD.md
    let readme = build_readme_hmod(
        &mod_id,
        project,
        block_count,
        item_count,
        recipe_count,
        worldgen_override_count,
    );
    let readme_path = output_dir.join("README_HMOD.md");
    write_bytes(&readme_path, readme.as_bytes(), &mut written_files)?;

    Ok(HmodExportReport {
        mod_id,
        output_dir: output_dir.to_path_buf(),
        manifest_path,
        written_files,
        block_count,
        item_count,
        recipe_count,
        worldgen_override_count,
    })
}

fn build_readme_hmod(
    mod_id: &str,
    project: &StudioModProject,
    block_count: usize,
    item_count: usize,
    recipe_count: usize,
    worldgen_override_count: usize,
) -> String {
    let display_name = if project.name.trim().is_empty() {
        mod_id
    } else {
        project.name.trim()
    };
    let version = sanitize_semver(&project.version);
    format!(
        "# {display_name} (`{mod_id}` v{version})\n\
         \n\
         Native Horizon API `{HORIZON_API_VERSION}` content mod exported by **MC Rust Studio**.\n\
         \n\
         ## Contents\n\
         - Manifest: `horizon-mod.toml` (`api = \"{HORIZON_API_VERSION}\"`, `side = \"both\"`, `capabilities = [\"registries\"]`)\n\
         - Custom blocks: {block_count} (`data/{mod_id}/horizon/block/*.json`)\n\
         - Custom items: {item_count} (`data/{mod_id}/horizon/item/*.json`)\n\
         - Recipes: {recipe_count} (`data/{mod_id}/recipe/*.json`)\n\
         - Worldgen overrides: {worldgen_override_count} (`data/{mod_id}/worldgen/...`)\n\
         - Language entries: `assets/{mod_id}/lang/en_us.json`\n\
         \n\
         ## Running During Development (`--dev-mod`)\n\
         Point Horizon directly at this folder without repacking:\n\
         ```sh\n\
         horizon-client --dev-mod \"{mod_id}\"\n\
         ```\n\
         \n\
         ## Distributing as `.hmod`\n\
         Pack this directory into `{mod_id}.hmod` (Deflated ZIP archive with forward-slash relative\n\
         paths) and drop it into Horizon's `mods/` folder.\n\
         \n\
         ## Asset & License Compliance\n\
         This mod package contains **only** creator-authored JSON/TOML/Rhai/timeline definitions.\n\
         No Mojang AB / Minecraft vanilla assets are included; players supply their own legal\n\
         Minecraft 26.3 installation via Horizon.\n"
    )
}

/// Packs an exported `--dev-mod` folder into a clean `.hmod` ZIP archive (`Deflated`) with
/// deterministic forward-slash relative paths.
pub fn export_hmod_archive(output_hmod_file: &Path, dev_mod_dir: &Path) -> Result<PathBuf, String> {
    if !dev_mod_dir.is_dir() {
        return Err(format!(
            "Dev mod directory does not exist or is not a directory: {}",
            dev_mod_dir.display()
        ));
    }
    let manifest = dev_mod_dir.join(horizon_mod_package::manifest::MANIFEST);
    if !manifest.is_file() {
        return Err(format!(
            "Missing {} in {}",
            horizon_mod_package::manifest::MANIFEST,
            dev_mod_dir.display()
        ));
    }

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    collect_archive_files(dev_mod_dir, dev_mod_dir, &mut entries)?;
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    if let Some(parent) = output_hmod_file.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Failed to create output directory {}: {e}",
                parent.display()
            )
        })?;
    }

    let file = File::create(output_hmod_file).map_err(|e| {
        format!(
            "Failed to create .hmod archive {}: {e}",
            output_hmod_file.display()
        )
    })?;
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    for (rel_name, abs_path) in entries {
        let data = fs::read(&abs_path)
            .map_err(|e| format!("Failed to read {} for archive: {e}", abs_path.display()))?;
        writer
            .start_file(&rel_name, options)
            .map_err(|e| format!("Failed to start ZIP entry {rel_name}: {e}"))?;
        writer
            .write_all(&data)
            .map_err(|e| format!("Failed to write ZIP entry {rel_name}: {e}"))?;
    }

    writer
        .finish()
        .map_err(|e| format!("Failed to finalize .hmod archive: {e}"))?;

    Ok(output_hmod_file.to_path_buf())
}

fn collect_archive_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    let read_dir =
        fs::read_dir(dir).map_err(|e| format!("Failed to read directory {}: {e}", dir.display()))?;
    for entry in read_dir {
        let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("Failed to stat {}: {e}", path.display()))?;

        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| horizon_mod_package::manifest::NOT_PACKAGED.contains(&name))
            {
                continue;
            }
            collect_archive_files(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("Relative path error: {e}"))?;
            let parts: Option<Vec<&str>> = rel.iter().map(|p| p.to_str()).collect();
            let rel_name = parts
                .ok_or_else(|| format!("Non-UTF-8 path in mod folder: {}", rel.display()))?
                .join("/");
            out.push((rel_name, path));
        }
    }
    Ok(())
}

/// Validates a `--dev-mod` directory directly using `horizon_mod_package` (`Package::read` +
/// `Content::read`), returning the parsed [`Manifest`].
pub fn validate_dev_mod_dir(dir: &Path) -> Result<Manifest, String> {
    let package = Package::read(dir)?;
    let _content = Content::read(dir, &package.manifest)?;
    Ok(package.manifest)
}

/// Validates a packed `.hmod` archive directly using `horizon_mod_package` (`Package::read` +
/// `Content::read`), returning the parsed [`Manifest`].
pub fn validate_hmod_archive(archive: &Path) -> Result<Manifest, String> {
    let package = Package::read(archive)?;
    let _content = Content::read(archive, &package.manifest)?;
    Ok(package.manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_mod_package::manifest::Side;
    use horizon_mod_package::Capability;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "studio_hmod_test_{tag}_{}_{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test temp dir");
        dir
    }

    #[test]
    fn sanitize_mod_id_handles_reserved_case_spaces_and_empty() {
        assert_eq!(sanitize_mod_id(""), "studio_mod");
        assert_eq!(sanitize_mod_id("   --- !!! "), "studio_mod");
        assert_eq!(sanitize_mod_id("My Awesome Mod!"), "my_awesome_mod");
        assert_eq!(sanitize_mod_id("  Neon-Caves 26.3  "), "neon_caves_26_3");

        // Reserved Horizon/Minecraft/Convention namespaces
        assert_ne!(sanitize_mod_id("minecraft"), "minecraft");
        assert_eq!(sanitize_mod_id("minecraft"), "studio_minecraft");
        assert_eq!(sanitize_mod_id("MINECRAFT"), "studio_minecraft");
        assert_eq!(sanitize_mod_id("horizon"), "studio_horizon");
        assert_eq!(sanitize_mod_id("c"), "studio_c");

        // Reserved Windows device names refused by horizon_mod_package::Manifest::parse
        assert_eq!(sanitize_mod_id("con"), "studio_con");
        assert_eq!(sanitize_mod_id("NUL"), "studio_nul");
        assert_eq!(sanitize_mod_id("com1"), "studio_com1");
        assert_eq!(sanitize_mod_id("lpt9"), "studio_lpt9");

        // Length cap 1..=64
        let long_input = "a".repeat(120);
        let sanitized = sanitize_mod_id(&long_input);
        assert_eq!(sanitized.len(), 64);
        assert!(
            sanitized
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );
    }

    #[test]
    fn build_horizon_mod_toml_parses_with_horizon_mod_package() {
        let seq = Sequence::demo();
        let project = StudioModProject::starter_from_experience(
            "Cavern Quest: Episode \"One\"",
            &seq,
            "fn on_tick() { 1 + 1 }",
        );
        let toml_text = build_horizon_mod_toml(&project);
        let manifest = Manifest::parse(&toml_text).expect("horizon-mod.toml must validate");
        assert_eq!(manifest.id, "cavern_quest_episode_one");
        assert_eq!(manifest.name, "Cavern Quest: Episode \"One\"");
        assert_eq!(manifest.version, "0.1.0");
        assert_eq!(manifest.api, "0.2");
        assert_eq!(manifest.side, Side::Both);
        assert_eq!(manifest.capabilities, vec![Capability::Registries]);
        assert_eq!(manifest.license, "MIT");
    }

    #[test]
    fn export_dev_mod_dir_and_hmod_archive_roundtrip_and_validate() {
        let work = unique_temp_dir("roundtrip");
        let dev_dir = work.join("dev_mod");
        let hmod_path = work.join("cavern_quest.hmod");

        let seq = Sequence::demo();
        let mut project = StudioModProject::starter_from_experience(
            "Cavern Quest",
            &seq,
            "// experience script\nlet score = 0;\n",
        );
        project.worldgen_overrides.insert(
            "noise_settings/custom_sea.json".to_owned(),
            serde_json::json!({ "sea_level": 72 }),
        );

        let report = export_dev_mod_dir(&dev_dir, &project).expect("export dev mod dir");
        assert_eq!(report.mod_id, "cavern_quest");
        assert_eq!(report.block_count, 1);
        assert_eq!(report.item_count, 1);
        assert_eq!(report.recipe_count, 1);
        assert_eq!(report.worldgen_override_count, 1);
        assert!(report.manifest_path.is_file());
        assert!(dev_dir.join("assets/cavern_quest/lang/en_us.json").is_file());
        assert!(
            dev_dir
                .join("data/cavern_quest/horizon/block/studio_marker_block.json")
                .is_file()
        );
        assert!(
            dev_dir
                .join("data/cavern_quest/horizon/item/studio_director_wand.json")
                .is_file()
        );
        assert!(
            dev_dir
                .join("data/cavern_quest/recipe/studio_marker_block.json")
                .is_file()
        );
        assert!(
            dev_dir
                .join("data/cavern_quest/worldgen/noise_settings/custom_sea.json")
                .is_file()
        );
        assert!(
            dev_dir
                .join("data/cavern_quest/studio_experience.mcstudio.json")
                .is_file()
        );
        assert!(
            dev_dir
                .join("data/cavern_quest/experience_script.rhai")
                .is_file()
        );
        assert!(dev_dir.join("README_HMOD.md").is_file());

        // Validate dev-mod folder directly with horizon_mod_package
        let dir_manifest = validate_dev_mod_dir(&dev_dir).expect("validate dev mod dir");
        assert_eq!(dir_manifest.id, "cavern_quest");
        let dir_content = Content::read(&dev_dir, &dir_manifest).expect("read dev mod content");
        assert_eq!(dir_content.blocks.len(), 1);
        assert_eq!(dir_content.blocks[0].id, "cavern_quest:studio_marker_block");
        assert_eq!(dir_content.blocks[0].properties.light, Some(12));
        assert_eq!(dir_content.items.len(), 1);
        assert_eq!(dir_content.items[0].id, "cavern_quest:studio_director_wand");

        // Pack into .hmod ZIP archive and verify forward-slash paths + horizon_mod_package read
        let packed = export_hmod_archive(&hmod_path, &dev_dir).expect("export .hmod archive");
        assert_eq!(packed, hmod_path);
        assert!(packed.is_file());

        let file = File::open(&packed).expect("open .hmod");
        let mut archive = zip::ZipArchive::new(file).expect("parse .hmod zip");
        let mut names = Vec::new();
        for i in 0..archive.len() {
            let entry = archive.by_index(i).expect("zip entry");
            let name = entry.name().expect("zip entry name").into_owned();
            assert!(!name.contains('\\'), "ZIP entry had backslash: {name}");
            names.push(name);
        }
        assert!(names.contains(&"horizon-mod.toml".to_owned()));
        assert!(names.contains(&"assets/cavern_quest/lang/en_us.json".to_owned()));
        assert!(
            names.contains(&"data/cavern_quest/horizon/block/studio_marker_block.json".to_owned())
        );

        let zip_manifest = validate_hmod_archive(&packed).expect("validate .hmod archive");
        assert_eq!(zip_manifest, dir_manifest);

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn normalizes_block_sound_and_shebang_script_safely() {
        let work = unique_temp_dir("normalize");
        let mut project = StudioModProject {
            id: "minecraft".to_owned(),
            name: "Edge Case Mod".to_owned(),
            version: "not-a-semver".to_owned(),
            ..Default::default()
        };
        project.custom_blocks.push(CustomBlockDef {
            name: "Glow Tile!!".to_owned(),
            display_name: "Glow Tile".to_owned(),
            template: "stone".to_owned(),
            hardness: Some(-5.0),
            light: Some(99),
            sounds: Some("amethyst_block".to_owned()),
            requires_tool: Some(true),
        });
        project.rhai_script = Some("#!/usr/bin/env rhai\nlet x = 1;\n".to_owned());

        let report = export_dev_mod_dir(&work, &project).expect("export edge case mod");
        assert_eq!(report.mod_id, "studio_minecraft");

        let manifest = validate_dev_mod_dir(&work).expect("edge case mod must still validate");
        assert_eq!(manifest.id, "studio_minecraft");
        assert_eq!(manifest.version, "0.1.0");

        let content = Content::read(&work, &manifest).expect("content must validate");
        assert_eq!(content.blocks.len(), 1);
        assert_eq!(content.blocks[0].id, "studio_minecraft:glow_tile");
        assert_eq!(content.blocks[0].template, "minecraft:stone");
        assert_eq!(content.blocks[0].properties.light, Some(15));
        assert_eq!(content.blocks[0].properties.hardness, Some(0.0));
        assert_eq!(
            content.blocks[0].properties.sounds.as_deref(),
            Some("minecraft:amethyst_block")
        );

        let _ = fs::remove_dir_all(&work);
    }
}
