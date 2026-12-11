//! Tier-1 Java Mod (`.jar`) -> Horizon API 0.2 `.hmod` importer for MC Rust Studio.
//!
//! Reads Fabric / NeoForge / Forge `.jar` files strictly from the user's local machine without
//! decompiling Java bytecode and without copying or redistributing third-party copyrighted assets:
//!
//! - Stores a local SHA-512 copy of the user-supplied `.jar` in Horizon's `jars/` cache so
//!   Horizon mounts `assets/` and `data/` natively via its `[[jar]]` manifest layer.
//! - Parses `assets/<ns>/blockstates/*.json` and `assets/<ns>/models/block/*.json` to generate
//!   strictly compliant Horizon API `0.2` block declarations (`data/<id>/horizon/block/*.json`)
//!   with custom `state_properties`, model-derived `BlockShapes`, `state_light`, and `occludes`.
//! - Generates standalone item declarations (`data/<id>/horizon/item/*.json`) and 26.3 client item
//!   shims when importing older 1.21.x jars.
//! - Produces a structured Tier-1 + Tier-2 coverage report (`JavaModImportReport`) and validates
//!   the output directly against `horizon_mod_package::Package` and `Content`.

use crate::{HORIZON_API_VERSION, escape_toml_string, sanitize_mod_id};
use horizon_mod_package::manifest::{JarRef, sha512_of};
use horizon_mod_package::{Content, Package};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Maximum input `.jar` size accepted by Horizon's jar cache (512 MiB).
const MAX_JAR_BYTES: u64 = 512 << 20;

/// Maximum total states allowed on a single synthesized block to protect chunk palette budgets.
const MAX_STATES_PER_BLOCK: usize = 4096;

/// Maximum parent-model hops when resolving block model `elements`.
const MAX_MODEL_PARENT_DEPTH: usize = 8;

/// Maximum boxes Horizon's `BlockShapes` allows per state tuple.
const MAX_SHAPE_BOXES: usize = 16;

/// Detected Java mod loader from archive metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum JavaModLoader {
    Fabric,
    NeoForge,
    Forge,
    #[default]
    Unknown,
}

impl JavaModLoader {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fabric => "Fabric",
            Self::NeoForge => "NeoForge",
            Self::Forge => "Forge",
            Self::Unknown => "Unknown",
        }
    }
}

/// Counts of passive visual/data assets present inside the Java `.jar`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaModAssetCensus {
    pub blockstates: usize,
    pub block_models: usize,
    pub item_models: usize,
    pub item_defs: usize,
    pub textures: usize,
    pub sounds: usize,
    pub has_sounds_json: bool,
    pub recipes: usize,
    pub loot_tables: usize,
    pub tags: usize,
    pub lang_files: usize,
    pub particles: usize,
    pub shaders: usize,
}

/// High-level Tier-2 Java logic census derived strictly from ZIP entry paths (no decompilation).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaModLogicCensus {
    pub java_classes: usize,
    pub mixin_configs: Vec<String>,
    pub access_wideners: Vec<String>,
    pub block_entity_classes: Vec<String>,
    pub renderer_classes: Vec<String>,
    pub screen_menu_classes: Vec<String>,
    pub entity_classes: Vec<String>,
    #[serde(default)]
    pub custom_recipe_types: Vec<String>,
    pub depends: Vec<String>,
}

/// Complete report produced by [`import_java_mod_jar`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaModImportReport {
    pub mod_id: String,
    pub original_id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub authors: Vec<String>,
    pub description: String,
    pub homepage: Option<String>,
    pub issues: Option<String>,
    pub loader: JavaModLoader,
    pub jar_sha512: String,
    pub source_filename: String,
    pub namespaces: Vec<String>,
    pub dev_mod_dir: PathBuf,
    pub jar_cache_path: PathBuf,
    pub blocks_registered: usize,
    pub blocks_skipped: usize,
    pub total_block_states: usize,
    pub custom_state_properties_count: usize,
    pub shapes_extracted: usize,
    pub lit_blocks: usize,
    pub standalone_items_registered: usize,
    pub item_shims_generated: usize,
    #[serde(default)]
    pub custom_recipes_gated: usize,
    #[serde(default)]
    pub open_models_adapted: usize,
    pub asset_census: JavaModAssetCensus,
    pub logic_census: JavaModLogicCensus,
    pub warnings: Vec<String>,
    pub sample_blocks: Vec<String>,
}

impl JavaModImportReport {
    /// Concise single-line summary suitable for CLI output, status bars, and AI Chat logs.
    pub fn summary_line(&self) -> String {
        format!(
            "Imported '{}' ({} v{}, {}) — {} blocks ({} states, {} shapes, {} lit), {} items, {} textures, {} sounds; Tier-2 pending: {} classes ({} BE, {} renderers, {} screens)",
            self.name,
            self.mod_id,
            self.version,
            self.loader.label(),
            self.blocks_registered,
            self.total_block_states,
            self.shapes_extracted,
            self.lit_blocks,
            self.standalone_items_registered,
            self.asset_census.textures,
            self.asset_census.sounds,
            self.logic_census.java_classes,
            self.logic_census.block_entity_classes.len(),
            self.logic_census.renderer_classes.len(),
            self.logic_census.screen_menu_classes.len(),
        )
    }
}

/// Persistent summary entry stored in `.local/imported-mods/registry.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedModRecord {
    pub mod_id: String,
    pub original_id: String,
    pub name: String,
    pub version: String,
    pub license: String,
    pub loader: JavaModLoader,
    pub enabled: bool,
    pub dev_mod_dir: PathBuf,
    pub report_path: PathBuf,
    pub jar_cache_path: PathBuf,
    pub blocks_registered: usize,
    pub total_block_states: usize,
    pub standalone_items: usize,
    pub sounds: usize,
    pub textures: usize,
    pub java_classes: usize,
}

/// Registry of locally imported Java mods under `.local/imported-mods/registry.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportedModsRegistry {
    pub mods: Vec<ImportedModRecord>,
}

const REGISTRY_FILE_NAME: &str = "registry.json";

/// Loads `.local/imported-mods/registry.json`, returning an empty registry if missing or invalid.
pub fn load_imported_mods_registry(imported_mods_root: &Path) -> ImportedModsRegistry {
    let path = imported_mods_root.join(REGISTRY_FILE_NAME);
    let Ok(bytes) = fs::read(&path) else {
        return ImportedModsRegistry::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Persists `.local/imported-mods/registry.json`.
pub fn save_imported_mods_registry(
    imported_mods_root: &Path,
    registry: &ImportedModsRegistry,
) -> Result<(), String> {
    fs::create_dir_all(imported_mods_root).map_err(|e| {
        format!(
            "Failed to create imported-mods directory {}: {e}",
            imported_mods_root.display()
        )
    })?;
    let path = imported_mods_root.join(REGISTRY_FILE_NAME);
    let bytes = serde_json::to_vec_pretty(registry)
        .map_err(|e| format!("Failed to serialize imported-mods registry: {e}"))?;
    fs::write(&path, bytes)
        .map_err(|e| format!("Failed to write imported-mods registry {}: {e}", path.display()))
}

/// Returns all existing, enabled `--dev-mod` directories whose cached `.jar` is present.
pub fn enabled_dev_mod_dirs(imported_mods_root: &Path) -> Vec<PathBuf> {
    let reg = load_imported_mods_registry(imported_mods_root);
    reg.mods
        .into_iter()
        .filter(|m| {
            m.enabled
                && m.dev_mod_dir.join(horizon_mod_package::manifest::MANIFEST).is_file()
                && m.jar_cache_path.is_file()
        })
        .map(|m| m.dev_mod_dir)
        .collect()
}

/// Toggles whether an imported mod should be auto-loaded on Studio startup.
pub fn set_imported_mod_enabled(
    imported_mods_root: &Path,
    mod_id: &str,
    enabled: bool,
) -> Result<bool, String> {
    let mut reg = load_imported_mods_registry(imported_mods_root);
    let Some(entry) = reg.mods.iter_mut().find(|m| m.mod_id == mod_id) else {
        return Ok(false);
    };
    entry.enabled = enabled;
    save_imported_mods_registry(imported_mods_root, &reg)?;
    Ok(true)
}

/// Removes an imported mod's generated dev-mod folder and registry entry (leaves cached `.jar`
/// intact if other mods might reference the same hash, or removes it if unreferenced).
pub fn remove_imported_mod(imported_mods_root: &Path, mod_id: &str) -> Result<bool, String> {
    let mut reg = load_imported_mods_registry(imported_mods_root);
    let Some(idx) = reg.mods.iter().position(|m| m.mod_id == mod_id) else {
        return Ok(false);
    };
    let removed = reg.mods.remove(idx);
    if removed.dev_mod_dir.is_dir() {
        let _ = fs::remove_dir_all(&removed.dev_mod_dir);
    }
    if removed.report_path.is_file() {
        let _ = fs::remove_file(&removed.report_path);
    }
    let jar_still_used = reg
        .mods
        .iter()
        .any(|m| m.jar_cache_path == removed.jar_cache_path);
    if !jar_still_used && removed.jar_cache_path.is_file() {
        let _ = fs::remove_file(&removed.jar_cache_path);
    }
    save_imported_mods_registry(imported_mods_root, &reg)?;
    Ok(true)
}

/// Loads the detailed [`JavaModImportReport`] for `mod_id`, if present on disk.
pub fn load_import_report(imported_mods_root: &Path, mod_id: &str) -> Option<JavaModImportReport> {
    let path = imported_mods_root.join(format!("{mod_id}.report.json"));
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Imports a locally supplied Fabric / NeoForge / Forge `.jar` into a Horizon API `0.2`
/// `--dev-mod` folder backed by Horizon's native `[[jar]]` passive asset layer.
///
/// - Never decompiles `.class` files.
/// - Never copies third-party textures/models/sounds into repository directories; stores the
///   user's `.jar` by SHA-512 in `jar_store_dir` (e.g. `.local/horizon-home/jars`).
/// - Validates the generated `--dev-mod` directory with `horizon_mod_package::Package` + `Content`.
pub fn import_java_mod_jar(
    jar_path: &Path,
    imported_mods_root: &Path,
    jar_store_dir: &Path,
) -> Result<JavaModImportReport, String> {
    let meta = fs::metadata(jar_path)
        .map_err(|e| format!("Cannot access Java mod jar {}: {e}", jar_path.display()))?;
    if !meta.is_file() {
        return Err(format!("Path is not a file: {}", jar_path.display()));
    }
    if meta.len() == 0 || meta.len() > MAX_JAR_BYTES {
        return Err(format!(
            "Java mod jar {} has invalid size ({} bytes; max {} MiB)",
            jar_path.display(),
            meta.len(),
            MAX_JAR_BYTES >> 20
        ));
    }

    let jar_bytes = fs::read(jar_path)
        .map_err(|e| format!("Failed to read Java mod jar {}: {e}", jar_path.display()))?;
    let jar_sha512 = sha512_of(&jar_bytes);

    let mut archive = ZipArchive::new(Cursor::new(jar_bytes.as_slice()))
        .map_err(|e| format!("Invalid ZIP/JAR archive {}: {e}", jar_path.display()))?;

    let mut entry_names: Vec<String> = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading ZIP entry #{i}: {e}"))?;
        let name = entry
            .name()
            .map_err(|e| format!("Invalid ZIP entry name #{i}: {e}"))?
            .replace('\\', "/");
        if !name.ends_with('/') {
            entry_names.push(name);
        }
    }
    entry_names.sort();

    // 1. Parse mod metadata (Fabric or NeoForge/Forge).
    let parsed_meta = parse_jar_metadata(&mut archive, jar_path)?;
    let original_id = parsed_meta.id.clone();
    let version = if parsed_meta.version.trim().is_empty() {
        "0.1.0".to_owned()
    } else {
        parsed_meta.version.trim().to_owned()
    };

    // Validate JarRef against Horizon's own strict manifest rules before proceeding.
    let jar_ref = JarRef::new(original_id.clone(), version.clone(), jar_sha512.clone())
        .map_err(|e| format!("Horizon rejected [[jar]] identity for '{original_id}': {e}"))?;

    let mod_id = sanitize_mod_id(&original_id);
    let source_filename = jar_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{original_id}.jar"));

    // 2. Inventory assets & Java classes (path-only census; zero bytecode decompilation).
    let (asset_census, mut logic_census, asset_namespaces) =
        build_census_and_namespaces(&entry_names, &parsed_meta);

    // Horizon manifest `namespaces`: any owned asset namespaces different from `mod_id`.
    let extra_namespaces: Vec<String> = asset_namespaces
        .iter()
        .filter(|ns| ns.as_str() != mod_id.as_str())
        .cloned()
        .collect();

    // 3. Stage the exact .jar into Horizon's local jar store `<jar_store_dir>/<sha512>.jar`.
    fs::create_dir_all(jar_store_dir).map_err(|e| {
        format!(
            "Failed to create Horizon jar cache directory {}: {e}",
            jar_store_dir.display()
        )
    })?;
    let jar_cache_path = jar_ref.cache_path(jar_store_dir);
    let need_copy = match fs::metadata(&jar_cache_path) {
        Ok(existing) => existing.len() != jar_bytes.len() as u64,
        Err(_) => true,
    };
    if need_copy {
        fs::write(&jar_cache_path, &jar_bytes).map_err(|e| {
            format!(
                "Failed to cache Java jar into {}: {e}",
                jar_cache_path.display()
            )
        })?;
    }

    // 4. Prepare clean output `--dev-mod` directory.
    fs::create_dir_all(imported_mods_root).map_err(|e| {
        format!(
            "Failed to create imported-mods root {}: {e}",
            imported_mods_root.display()
        )
    })?;
    let dev_mod_dir = imported_mods_root.join(&mod_id);
    if dev_mod_dir.exists() {
        fs::remove_dir_all(&dev_mod_dir).map_err(|e| {
            format!(
                "Failed to clear previous import directory {}: {e}",
                dev_mod_dir.display()
            )
        })?;
    }
    fs::create_dir_all(&dev_mod_dir).map_err(|e| {
        format!(
            "Failed to create dev-mod directory {}: {e}",
            dev_mod_dir.display()
        )
    })?;

    // 5. Write `horizon-mod.toml` with native `[[jar]]` layer.
    let manifest_toml = build_imported_manifest_toml(
        &mod_id,
        &parsed_meta,
        &version,
        &extra_namespaces,
        &jar_ref,
    );
    fs::write(
        dev_mod_dir.join(horizon_mod_package::manifest::MANIFEST),
        manifest_toml.as_bytes(),
    )
    .map_err(|e| format!("Failed to write horizon-mod.toml: {e}"))?;

    // Build fast lookup sets for model resolution & item discovery.
    let mut model_cache: BTreeMap<String, Option<serde_json::Value>> = BTreeMap::new();
    let entry_set: BTreeSet<&str> = entry_names.iter().map(String::as_str).collect();

    let mut warnings: Vec<String> = Vec::new();
    let mut blocks_registered = 0usize;
    let mut blocks_skipped = 0usize;
    let mut total_block_states = 0usize;
    let mut custom_state_properties_count = 0usize;
    let mut shapes_extracted = 0usize;
    let mut lit_blocks = 0usize;
    let mut item_shims_generated = 0usize;
    let mut sample_blocks: Vec<String> = Vec::new();
    let mut registered_block_keys: BTreeSet<(String, String)> = BTreeSet::new();

    // 6. Synthesize Horizon API 0.2 block declarations from every `assets/<ns>/blockstates/*.json`.
    for entry_name in &entry_names {
        let Some((ns, stem)) = parse_blockstate_entry(entry_name) else {
            continue;
        };
        if !asset_namespaces.contains(ns) {
            continue;
        }
        if !is_valid_horizon_path_stem(stem) {
            blocks_skipped += 1;
            warnings.push(format!(
                "Skipped blockstate '{entry_name}': invalid Horizon identifier characters"
            ));
            continue;
        }

        let Some(raw_text) = read_zip_text(&mut archive, entry_name) else {
            blocks_skipped += 1;
            warnings.push(format!("Skipped unreadable blockstate '{entry_name}'"));
            continue;
        };
        let bs_json: serde_json::Value = match serde_json::from_str(raw_text.trim_start_matches('\u{feff}')) {
            Ok(v) => v,
            Err(err) => {
                blocks_skipped += 1;
                warnings.push(format!("Skipped malformed blockstate '{entry_name}': {err}"));
                continue;
            }
        };

        match synthesize_block_declaration(
            &mut archive,
            &mut model_cache,
            ns,
            stem,
            &bs_json,
            &mut warnings,
        ) {
            Some(synth) => {
                let block_path = dev_mod_dir
                    .join("data")
                    .join(ns)
                    .join("horizon")
                    .join("block")
                    .join(format!("{stem}.json"));
                if let Some(parent) = block_path.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
                }
                let bytes = serde_json::to_vec_pretty(&synth.json)
                    .map_err(|e| format!("Failed to serialize block {ns}:{stem}: {e}"))?;
                fs::write(&block_path, bytes)
                    .map_err(|e| format!("Failed to write {}: {e}", block_path.display()))?;

                blocks_registered += 1;
                total_block_states += synth.state_count;
                custom_state_properties_count += synth.custom_prop_count;
                if synth.has_shapes {
                    shapes_extracted += 1;
                }
                if synth.has_state_light {
                    lit_blocks += 1;
                }
                if sample_blocks.len() < 24 {
                    sample_blocks.push(format!("{ns}:{stem}"));
                }
                registered_block_keys.insert((ns.to_owned(), stem.to_owned()));

                // For 1.21.1 jars lacking 26.3 `assets/<ns>/items/<stem>.json`, generate a thin shim.
                let item_def_path = format!("assets/{ns}/items/{stem}.json");
                if !entry_set.contains(item_def_path.as_str()) {
                    let model_id = if entry_set
                        .contains(format!("assets/{ns}/models/item/{stem}.json").as_str())
                    {
                        format!("{ns}:item/{stem}")
                    } else if let Some(ref fallback_model) = synth.representative_model {
                        fallback_model.clone()
                    } else {
                        format!("{ns}:block/{stem}")
                    };
                    write_item_client_shim(&dev_mod_dir, ns, stem, &model_id)?;
                    item_shims_generated += 1;
                }
            }
            None => {
                blocks_skipped += 1;
            }
        }
    }

    // 7. Register standalone items (present in `assets/<ns>/items/*.json` or `models/item/*.json`
    //    without a matching block).
    let mut candidate_items: BTreeSet<(String, String)> = BTreeSet::new();
    for entry_name in &entry_names {
        if let Some((ns, stem)) = parse_item_def_entry(entry_name)
            && asset_namespaces.contains(ns)
            && is_valid_horizon_path_stem(stem)
        {
            candidate_items.insert((ns.to_owned(), stem.to_owned()));
        } else if let Some((ns, stem)) = parse_item_model_entry(entry_name)
            && asset_namespaces.contains(ns)
            && is_valid_horizon_path_stem(stem)
        {
            candidate_items.insert((ns.to_owned(), stem.to_owned()));
        }
    }

    let mut standalone_items_registered = 0usize;
    for (ns, stem) in candidate_items {
        if registered_block_keys.contains(&(ns.clone(), stem.clone())) {
            continue;
        }
        let item_json = serde_json::json!({
            "template": infer_item_template(&stem),
        });
        let item_path = dev_mod_dir
            .join("data")
            .join(&ns)
            .join("horizon")
            .join("item")
            .join(format!("{stem}.json"));
        if let Some(parent) = item_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
        let bytes = serde_json::to_vec_pretty(&item_json)
            .map_err(|e| format!("Failed to serialize item {ns}:{stem}: {e}"))?;
        fs::write(&item_path, bytes)
            .map_err(|e| format!("Failed to write {}: {e}", item_path.display()))?;
        standalone_items_registered += 1;

        let item_def_path = format!("assets/{ns}/items/{stem}.json");
        if !entry_set.contains(item_def_path.as_str()) {
            write_item_client_shim(&dev_mod_dir, &ns, &stem, &format!("{ns}:item/{stem}"))?;
            item_shims_generated += 1;
        }
    }

    // 7b. Gate non-vanilla custom recipe serializers (e.g. `refurbished_furniture:oven_baking`,
    //     `workbench_constructing`) via Horizon's `neoforge:conditions` false gate so Tier-1
    //     content loads cleanly without touching vanilla crafting recipes or engine code, while
    //     recording every custom serializer type in `logic_census.custom_recipe_types` for Tier 2.
    let mut custom_recipes_gated = 0usize;
    let mut custom_recipe_types_set: BTreeSet<String> = BTreeSet::new();
    for entry_name in &entry_names {
        let Some((ns, rel_recipe)) = parse_recipe_entry(entry_name) else {
            continue;
        };
        if !asset_namespaces.contains(ns) {
            continue;
        }
        let Some(raw_text) = read_zip_text(&mut archive, entry_name) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(raw_text.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        let rtype = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if !is_vanilla_recipe_serializer(rtype) {
            if !rtype.is_empty() {
                custom_recipe_types_set.insert(rtype.to_owned());
            }
            let stub_path = dev_mod_dir
                .join("data")
                .join(ns)
                .join("recipe")
                .join(rel_recipe);
            if let Some(parent) = stub_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
            }
            const DISABLED_RECIPE_STUB: &[u8] = br#"{"type":"minecraft:crafting_shapeless","neoforge:conditions":[{"type":"neoforge:not","value":{"type":"neoforge:true"}}]}"#;
            fs::write(&stub_path, DISABLED_RECIPE_STUB)
                .map_err(|e| format!("Failed to write recipe stub {}: {e}", stub_path.display()))?;
            custom_recipes_gated += 1;
        }
    }
    logic_census.custom_recipe_types = custom_recipe_types_set.into_iter().collect();

    // 7c. Adapt `framework:open_model` block/item models (`"components"` -> standard `"elements"`,
    //     stripping custom loader tags) so Horizon's native 26.3 model baker renders computers,
    //     ceiling lights, range hoods, frying pans, and stepping stones in full 3D without errors.
    let mut open_models_adapted = 0usize;
    for entry_name in &entry_names {
        let Some((ns, rel_model)) = parse_model_entry(entry_name) else {
            continue;
        };
        if !asset_namespaces.contains(ns) {
            continue;
        }
        let Some(raw_text) = read_zip_text(&mut archive, entry_name) else {
            continue;
        };
        if !raw_text.contains("framework:open_model") {
            continue;
        }
        let Ok(mut v) =
            serde_json::from_str::<serde_json::Value>(raw_text.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        if adapt_open_model_json(&mut v) {
            let out_path = dev_mod_dir
                .join("assets")
                .join(ns)
                .join("models")
                .join(rel_model);
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
            }
            let bytes = serde_json::to_vec_pretty(&v)
                .map_err(|e| format!("Failed to serialize adapted model {entry_name}: {e}"))?;
            fs::write(&out_path, bytes)
                .map_err(|e| format!("Failed to write adapted model {}: {e}", out_path.display()))?;
            open_models_adapted += 1;
        }
    }

    // 8. Validate generated `--dev-mod` directly against Horizon's own Package + Content loaders.
    let pkg = Package::read(&dev_mod_dir)
        .map_err(|e| format!("Horizon manifest validation failed for '{mod_id}': {e}"))?;
    let loaded = Content::read(&dev_mod_dir, &pkg.manifest)
        .map_err(|e| format!("Horizon content validation failed for '{mod_id}': {e}"))?;
    if loaded.blocks.len() != blocks_registered {
        warnings.push(format!(
            "Horizon Content::load validated {} blocks (synthesized {})",
            loaded.blocks.len(),
            blocks_registered
        ));
    }

    // Sort/trim logic census lists for tidy reports.
    logic_census.block_entity_classes.sort();
    logic_census.renderer_classes.sort();
    logic_census.screen_menu_classes.sort();
    logic_census.entity_classes.sort();
    logic_census.depends.sort();
    logic_census.depends.dedup();

    let report = JavaModImportReport {
        mod_id: mod_id.clone(),
        original_id: original_id.clone(),
        name: parsed_meta.name.clone(),
        version: version.clone(),
        license: parsed_meta.license.clone(),
        authors: parsed_meta.authors.clone(),
        description: parsed_meta.description.clone(),
        homepage: parsed_meta.homepage.clone(),
        issues: parsed_meta.issues.clone(),
        loader: parsed_meta.loader,
        jar_sha512,
        source_filename,
        namespaces: asset_namespaces.into_iter().collect(),
        dev_mod_dir: dev_mod_dir.clone(),
        jar_cache_path: jar_cache_path.clone(),
        blocks_registered,
        blocks_skipped,
        total_block_states,
        custom_state_properties_count,
        shapes_extracted,
        lit_blocks,
        standalone_items_registered,
        item_shims_generated,
        custom_recipes_gated,
        open_models_adapted,
        asset_census,
        logic_census,
        warnings,
        sample_blocks,
    };

    // 9. Write report JSON outside the mod dir and update `.local/imported-mods/registry.json`.
    let report_path = imported_mods_root.join(format!("{mod_id}.report.json"));
    let report_bytes = serde_json::to_vec_pretty(&report)
        .map_err(|e| format!("Failed to serialize import report: {e}"))?;
    fs::write(&report_path, report_bytes)
        .map_err(|e| format!("Failed to write import report {}: {e}", report_path.display()))?;

    let mut reg = load_imported_mods_registry(imported_mods_root);
    let record = ImportedModRecord {
        mod_id: report.mod_id.clone(),
        original_id: report.original_id.clone(),
        name: report.name.clone(),
        version: report.version.clone(),
        license: report.license.clone(),
        loader: report.loader,
        enabled: true,
        dev_mod_dir: report.dev_mod_dir.clone(),
        report_path,
        jar_cache_path: report.jar_cache_path.clone(),
        blocks_registered: report.blocks_registered,
        total_block_states: report.total_block_states,
        standalone_items: report.standalone_items_registered,
        sounds: report.asset_census.sounds,
        textures: report.asset_census.textures,
        java_classes: report.logic_census.java_classes,
    };
    if let Some(existing) = reg.mods.iter_mut().find(|m| m.mod_id == record.mod_id) {
        *existing = record;
    } else {
        reg.mods.push(record);
    }
    reg.mods.sort_by(|a, b| a.mod_id.cmp(&b.mod_id));
    save_imported_mods_registry(imported_mods_root, &reg)?;

    // 10. Synthesize editable Tier-2A default interaction behaviors (`.behaviors.json`) if absent.
    let behaviors_path = crate::mod_behaviors::behaviors_file_path(imported_mods_root, &report.mod_id);
    if !behaviors_path.is_file() {
        let pack = crate::mod_behaviors::synthesize_default_behaviors_for_dev_mod(
            &report.mod_id,
            &report.dev_mod_dir,
            &report.jar_cache_path,
        );
        let _ = crate::mod_behaviors::save_mod_behaviors(imported_mods_root, &pack);
    }

    Ok(report)
}

#[derive(Clone, Debug, Default)]
struct ParsedJarMetadata {
    id: String,
    name: String,
    version: String,
    description: String,
    authors: Vec<String>,
    license: String,
    homepage: Option<String>,
    issues: Option<String>,
    loader: JavaModLoader,
    depends: Vec<String>,
    mixins: Vec<String>,
    access_widener: Option<String>,
}

fn parse_jar_metadata(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    jar_path: &Path,
) -> Result<ParsedJarMetadata, String> {
    if let Some(neo_toml) = read_zip_text(archive, "META-INF/neoforge.mods.toml")
        && let Some(mut meta) = parse_mods_toml(&neo_toml, JavaModLoader::NeoForge)
    {
        resolve_manifest_version(archive, &mut meta);
        return Ok(meta);
    }
    if let Some(forge_toml) = read_zip_text(archive, "META-INF/mods.toml")
        && let Some(mut meta) = parse_mods_toml(&forge_toml, JavaModLoader::Forge)
    {
        resolve_manifest_version(archive, &mut meta);
        return Ok(meta);
    }
    if let Some(fabric_json) = read_zip_text(archive, "fabric.mod.json") {
        let mut meta = parse_fabric_mod_json(&fabric_json)?;
        resolve_manifest_version(archive, &mut meta);
        return Ok(meta);
    }
    Err(format!(
        "No Fabric (`fabric.mod.json`) or NeoForge/Forge (`META-INF/*mods.toml`) metadata found in {}",
        jar_path.display()
    ))
}

fn resolve_manifest_version(archive: &mut ZipArchive<Cursor<&[u8]>>, meta: &mut ParsedJarMetadata) {
    if !meta.version.is_empty() && !meta.version.contains("${") {
        return;
    }
    if let Some(mf) = read_zip_text(archive, "META-INF/MANIFEST.MF") {
        for line in mf.lines() {
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("Implementation-Version")
                && !v.trim().is_empty()
            {
                meta.version = v.trim().to_owned();
                return;
            }
        }
    }
    if meta.version.is_empty() || meta.version.contains("${") {
        meta.version = "0.1.0".to_owned();
    }
}

fn parse_fabric_mod_json(raw: &str) -> Result<ParsedJarMetadata, String> {
    let v: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid fabric.mod.json: {e}"))?;
    let id = v["id"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "fabric.mod.json missing 'id'".to_owned())?
        .to_owned();
    let version = v["version"].as_str().unwrap_or("0.1.0").trim().to_owned();
    let name = v["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_owned();
    let description = v["description"].as_str().unwrap_or("").trim().to_owned();
    let authors: Vec<String> = v["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            item.as_str()
                .or_else(|| item.get("name").and_then(|n| n.as_str()))
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .collect();
    let license = match &v["license"] {
        serde_json::Value::String(s) => s.trim().to_owned(),
        serde_json::Value::Array(arr) => arr
            .iter()
            .filter_map(|x| x.as_str().map(str::trim))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    };
    let homepage = v["contact"]["homepage"]
        .as_str()
        .and_then(sanitize_http_url);
    let issues = v["contact"]["issues"].as_str().and_then(sanitize_http_url);
    let depends: Vec<String> = v["depends"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.clone())
        .filter(|k| {
            !matches!(
                k.as_str(),
                "minecraft" | "java" | "fabricloader" | "fabric" | "fabric-api"
            )
        })
        .collect();
    let mixins: Vec<String> = v["mixins"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            item.as_str()
                .or_else(|| item.get("config").and_then(|c| c.as_str()))
                .map(str::to_owned)
        })
        .collect();
    let access_widener = v["accessWidener"].as_str().map(str::to_owned);

    Ok(ParsedJarMetadata {
        id,
        name,
        version,
        description,
        authors,
        license,
        homepage,
        issues,
        loader: JavaModLoader::Fabric,
        depends,
        mixins,
        access_widener,
    })
}

fn parse_mods_toml(raw: &str, loader: JavaModLoader) -> Option<ParsedJarMetadata> {
    let mut meta = ParsedJarMetadata {
        loader,
        ..Default::default()
    };
    // 0 = top level, 1 = first [[mods]], 2 = dependencies section, 3 = other
    let mut section = 0u8;
    let mut in_dep_required = true;
    let mut current_dep_id: Option<String> = None;

    for raw_line in raw.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            if section == 2
                && in_dep_required
                && let Some(dep) = current_dep_id.take()
                && !matches!(dep.as_str(), "minecraft" | "neoforge" | "forge" | "java")
            {
                meta.depends.push(dep);
            }
            let header = line.trim_matches(['[', ']']).trim();
            if header == "mods" && meta.id.is_empty() {
                section = 1;
            } else if header.starts_with("dependencies.") {
                section = 2;
                in_dep_required = true;
                current_dep_id = None;
            } else {
                section = 3;
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = extract_toml_basic_value(v.trim());
        match (section, key) {
            (0, "license") if !val.is_empty() => meta.license = val,
            (0, "issueTrackerURL") => meta.issues = sanitize_http_url(&val),
            (1, "modId") if !val.is_empty() && !val.contains("${") => meta.id = val,
            (1, "displayName") if !val.is_empty() => meta.name = val,
            (1, "version") if !val.is_empty() => meta.version = val,
            (1, "description") if !val.is_empty() => meta.description = val,
            (1, "authors") if !val.is_empty() => {
                meta.authors = val
                    .split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            (1, "displayURL") => meta.homepage = sanitize_http_url(&val),
            (2, "modId") if !val.is_empty() => current_dep_id = Some(val),
            (2, "type") => in_dep_required = val.eq_ignore_ascii_case("required"),
            (2, "mandatory") => in_dep_required = val.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    if section == 2
        && in_dep_required
        && let Some(dep) = current_dep_id.take()
        && !matches!(dep.as_str(), "minecraft" | "neoforge" | "forge" | "java")
    {
        meta.depends.push(dep);
    }

    if meta.id.is_empty() {
        return None;
    }
    if meta.name.is_empty() {
        meta.name = meta.id.clone();
    }
    Some(meta)
}

fn extract_toml_basic_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("\"\"\"") {
        return rest
            .split_once("\"\"\"")
            .map_or(rest, |(body, _)| body)
            .trim()
            .to_owned();
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let mut escaped = false;
        for ch in rest.chars() {
            if escaped {
                out.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                break;
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        return rest.split_once('\'').map_or(rest, |(body, _)| body).to_owned();
    }
    trimmed
        .split_once('#')
        .map_or(trimmed, |(body, _)| body)
        .trim()
        .to_owned()
}

fn sanitize_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if (trimmed.starts_with("https://") || trimmed.starts_with("http://")) && trimmed.len() <= 2048
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn read_zip_text(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    if entry.size() > 16 << 20 {
        return None;
    }
    let mut out = String::new();
    entry.read_to_string(&mut out).ok()?;
    Some(out)
}

fn build_census_and_namespaces(
    entry_names: &[String],
    meta: &ParsedJarMetadata,
) -> (JavaModAssetCensus, JavaModLogicCensus, BTreeSet<String>) {
    let mut assets = JavaModAssetCensus::default();
    let mut logic = JavaModLogicCensus {
        mixin_configs: meta.mixins.clone(),
        access_wideners: meta.access_widener.iter().cloned().collect(),
        depends: meta.depends.clone(),
        ..Default::default()
    };
    let mut namespaces = BTreeSet::new();
    let sanitized_id = sanitize_mod_id(&meta.id);
    if is_valid_horizon_namespace(&meta.id) {
        namespaces.insert(meta.id.clone());
    } else {
        namespaces.insert(sanitized_id);
    }

    for name in entry_names {
        if name.ends_with(".class") {
            logic.java_classes += 1;
            let short = name
                .rsplit('/')
                .next()
                .unwrap_or(name)
                .trim_end_matches(".class");
            if !short.contains('$') {
                if short.ends_with("BlockEntity") {
                    logic.block_entity_classes.push(short.to_owned());
                } else if short.ends_with("Renderer") || short.ends_with("BlockEntityRenderer") {
                    logic.renderer_classes.push(short.to_owned());
                } else if short.ends_with("Screen") || short.ends_with("Menu") {
                    logic.screen_menu_classes.push(short.to_owned());
                } else if short.ends_with("Entity") && !short.ends_with("BlockEntity") {
                    logic.entity_classes.push(short.to_owned());
                }
            }
            continue;
        }
        if name.ends_with(".mixins.json") && !logic.mixin_configs.contains(name) {
            logic.mixin_configs.push(name.clone());
        }
        if name.ends_with(".accesswidener") && !logic.access_wideners.contains(name) {
            logic.access_wideners.push(name.clone());
        }

        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() >= 3 && parts[0] == "assets" {
            let ns = parts[1];
            let folder = parts[2];
            if !matches!(ns, "minecraft" | "c" | "horizon")
                && is_valid_horizon_namespace(ns)
                && matches!(folder, "blockstates" | "items" | "models")
            {
                namespaces.insert(ns.to_owned());
            }
            if folder == "blockstates" && name.ends_with(".json") {
                assets.blockstates += 1;
            } else if folder == "models" && parts.get(3) == Some(&"block") && name.ends_with(".json")
            {
                assets.block_models += 1;
            } else if folder == "models" && parts.get(3) == Some(&"item") && name.ends_with(".json")
            {
                assets.item_models += 1;
            } else if folder == "items" && name.ends_with(".json") {
                assets.item_defs += 1;
            } else if folder == "textures" && name.ends_with(".png") {
                assets.textures += 1;
            } else if folder == "sounds" && name.ends_with(".ogg") {
                assets.sounds += 1;
            } else if folder == "sounds.json" {
                assets.has_sounds_json = true;
            } else if folder == "lang" && name.ends_with(".json") {
                assets.lang_files += 1;
            } else if folder == "particles" && name.ends_with(".json") {
                assets.particles += 1;
            } else if folder == "shaders" {
                assets.shaders += 1;
            }
        } else if parts.len() >= 3 && parts[0] == "data" {
            let folder = parts[2];
            if matches!(folder, "recipe" | "recipes") && name.ends_with(".json") {
                assets.recipes += 1;
            } else if matches!(folder, "loot_table" | "loot_tables") && name.ends_with(".json") {
                assets.loot_tables += 1;
            } else if folder == "tags" && name.ends_with(".json") {
                assets.tags += 1;
            }
        }
    }

    (assets, logic, namespaces)
}

fn is_valid_horizon_namespace(ns: &str) -> bool {
    !ns.is_empty()
        && ns.len() <= 64
        && ns
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn is_valid_horizon_path_stem(stem: &str) -> bool {
    !stem.is_empty()
        && stem != "."
        && stem != ".."
        && stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}

fn is_valid_state_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn parse_blockstate_entry(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("assets/")?;
    let (ns, after_ns) = rest.split_once('/')?;
    let file = after_ns.strip_prefix("blockstates/")?;
    if file.contains('/') {
        return None;
    }
    let stem = file.strip_suffix(".json")?;
    Some((ns, stem))
}

fn parse_item_def_entry(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("assets/")?;
    let (ns, after_ns) = rest.split_once('/')?;
    let file = after_ns.strip_prefix("items/")?;
    if file.contains('/') {
        return None;
    }
    let stem = file.strip_suffix(".json")?;
    Some((ns, stem))
}

fn parse_item_model_entry(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("assets/")?;
    let (ns, after_ns) = rest.split_once('/')?;
    let file = after_ns.strip_prefix("models/item/")?;
    if file.contains('/') {
        return None;
    }
    let stem = file.strip_suffix(".json")?;
    Some((ns, stem))
}

fn parse_recipe_entry(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("data/")?;
    let (ns, after_ns) = rest.split_once('/')?;
    let rel = after_ns.strip_prefix("recipe/")?;
    if !rel.ends_with(".json") || rel.is_empty() {
        return None;
    }
    Some((ns, rel))
}

fn parse_model_entry(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix("assets/")?;
    let (ns, after_ns) = rest.split_once('/')?;
    let rel = after_ns.strip_prefix("models/")?;
    if !rel.ends_with(".json") || rel.is_empty() {
        return None;
    }
    Some((ns, rel))
}

/// Converts a `framework:open_model` JSON object in-place by renaming `"components"` to standard
/// Minecraft `"elements"` and stripping the custom loader keys.
fn adapt_open_model_json(v: &mut serde_json::Value) -> bool {
    let Some(obj) = v.as_object_mut() else {
        return false;
    };
    let is_open_model = obj
        .get("loader")
        .and_then(|s| s.as_str())
        .is_some_and(|s| s == "framework:open_model")
        || obj
            .get("fabric:type")
            .and_then(|s| s.as_str())
            .is_some_and(|s| s == "framework:open_model");
    if !is_open_model {
        return false;
    }
    obj.remove("loader");
    obj.remove("fabric:type");
    if !obj.contains_key("elements")
        && let Some(components) = obj.remove("components")
    {
        obj.insert("elements".to_owned(), components);
    }
    true
}

fn is_vanilla_recipe_serializer(rtype: &str) -> bool {
    matches!(
        rtype,
        "minecraft:crafting_shaped"
            | "minecraft:crafting_shapeless"
            | "minecraft:smelting"
            | "minecraft:blasting"
            | "minecraft:smoking"
            | "minecraft:campfire_cooking"
            | "minecraft:stonecutting"
            | "minecraft:smithing_transform"
            | "minecraft:smithing_trim"
            | "minecraft:crafting_transmute"
            | "minecraft:crafting_decorated_pot"
            | "minecraft:crafting_special_armordye"
            | "minecraft:crafting_special_bannerduplicate"
            | "minecraft:crafting_special_bookcloning"
            | "minecraft:crafting_special_firework_rocket"
            | "minecraft:crafting_special_firework_star"
            | "minecraft:crafting_special_firework_star_fade"
            | "minecraft:crafting_special_mapcloning"
            | "minecraft:crafting_special_mapextending"
            | "minecraft:crafting_special_repairitem"
            | "minecraft:crafting_special_shielddecoration"
            | "minecraft:crafting_special_tippedarrow"
    )
}

struct SynthesizedBlock {
    json: serde_json::Value,
    state_count: usize,
    custom_prop_count: usize,
    has_shapes: bool,
    has_state_light: bool,
    representative_model: Option<String>,
}

#[derive(Clone, Debug)]
struct VariantModelRef {
    model: String,
    y_rot: i32,
}

fn synthesize_block_declaration(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    model_cache: &mut BTreeMap<String, Option<serde_json::Value>>,
    ns: &str,
    stem: &str,
    blockstate: &serde_json::Value,
    warnings: &mut Vec<String>,
) -> Option<SynthesizedBlock> {
    let mut prop_values: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut first_model: Option<VariantModelRef> = None;
    let mut facing_models: BTreeMap<String, VariantModelRef> = BTreeMap::new();

    if let Some(variants) = blockstate.get("variants").and_then(|v| v.as_object()) {
        for (key, val) in variants {
            let model_ref = extract_variant_model_ref(val);
            if first_model.is_none() {
                first_model = model_ref.clone();
            }
            let mut key_facing: Option<&str> = None;
            if !key.is_empty() {
                for pair in key.split(',').filter(|p| !p.is_empty()) {
                    if let Some((k, v)) = pair.split_once('=')
                        && is_valid_state_ident(k)
                        && is_valid_state_ident(v)
                    {
                        if k == "facing" {
                            key_facing = Some(v);
                        }
                        prop_values
                            .entry(k.to_owned())
                            .or_default()
                            .insert(v.to_owned());
                    }
                }
            }
            if let (Some(dir), Some(mref)) = (key_facing, model_ref) {
                facing_models.entry(dir.to_owned()).or_insert(mref);
            }
        }
    }

    if let Some(multipart) = blockstate.get("multipart").and_then(|v| v.as_array()) {
        for part in multipart {
            if first_model.is_none()
                && let Some(apply) = part.get("apply")
            {
                first_model = extract_variant_model_ref(apply);
            }
            if let Some(when) = part.get("when") {
                collect_multipart_properties(when, &mut prop_values);
            }
        }
    }

    // Ensure boolean properties mentioned with only one side (e.g. multipart `north=true`) get both
    // `false` and `true`, matching Minecraft's BooleanProperty.
    for vals in prop_values.values_mut() {
        if vals.len() == 1 && (vals.contains("true") || vals.contains("false")) {
            vals.insert("false".to_owned());
            vals.insert("true".to_owned());
        }
    }

    // Choose optimal Horizon vanilla template:
    // - `minecraft:carved_pumpkin` has ONLY `facing` (`north/south/west/east`) and provides
    //   automatic horizontal placement facing the player.
    // - `minecraft:stone` has ZERO state properties and accepts any custom property combination.
    let uses_horizontal_facing_template = prop_values.get("facing").is_some_and(|vals| {
        !vals.is_empty()
            && vals
                .iter()
                .all(|v| matches!(v.as_str(), "north" | "east" | "south" | "west"))
    });
    let template = if uses_horizontal_facing_template {
        "minecraft:carved_pumpkin"
    } else {
        "minecraft:stone"
    };

    let mut state_properties = serde_json::Map::new();
    let mut default_state = serde_json::Map::new();
    let mut total_states: usize = if uses_horizontal_facing_template { 4 } else { 1 };

    for (prop_name, vals) in &prop_values {
        if uses_horizontal_facing_template && prop_name == "facing" {
            continue;
        }
        let ordered = order_property_values(vals);
        if ordered.is_empty() {
            continue;
        }
        let next_states = total_states.saturating_mul(ordered.len());
        if next_states > MAX_STATES_PER_BLOCK {
            warnings.push(format!(
                "Block {ns}:{stem} exceeded {MAX_STATES_PER_BLOCK} states; omitting extra property '{prop_name}'"
            ));
            continue;
        }
        total_states = next_states;

        let is_bool = ordered.len() == 2 && ordered[0] == "false" && ordered[1] == "true";
        if is_bool {
            state_properties.insert(prop_name.clone(), serde_json::json!({ "type": "boolean" }));
            default_state.insert(prop_name.clone(), serde_json::json!("false"));
        } else {
            let preferred_default = pick_default_enum_value(&ordered);
            state_properties.insert(
                prop_name.clone(),
                serde_json::json!({
                    "type": "enum",
                    "values": ordered,
                }),
            );
            default_state.insert(prop_name.clone(), serde_json::json!(preferred_default));
        }
    }

    // Resolve representative model geometry to determine occlusion and Horizon `BlockShapes`.
    let default_elements = first_model
        .as_ref()
        .and_then(|m| resolve_model_elements(archive, model_cache, &m.model, 0));
    let is_full_cube = default_elements
        .as_deref()
        .is_some_and(elements_match_full_cube);

    // Build Horizon BlockShapes:
    // - For 4-way horizontal blocks (`carved_pumpkin`), build per-facing rotated shapes so chairs,
    //   sofas, desks, fridges, etc. have directional collision/selection boxes!
    // - For other non-full-cube blocks, build a single `default` shape from the model elements.
    let shapes_json = if uses_horizontal_facing_template {
        build_horizontal_facing_shapes(archive, model_cache, &facing_models, first_model.as_ref())
    } else if !is_full_cube {
        default_elements
            .as_deref()
            .and_then(|els| {
                let y_rot = first_model.as_ref().map_or(0, |m| m.y_rot);
                elements_to_horizon_boxes(els, y_rot)
            })
            .map(|boxes| serde_json::json!({ "default": boxes }))
    } else {
        None
    };

    // Dynamic `state_light` for lamps, lit appliances, fireplaces, TVs, computers, etc.
    let state_light_json = build_state_light(stem, &prop_values);

    let mut props_obj = serde_json::Map::new();
    props_obj.insert("hardness".into(), serde_json::json!(infer_block_hardness(stem)));
    props_obj.insert(
        "sounds".into(),
        serde_json::json!(infer_block_sound_template(stem)),
    );
    if !is_full_cube {
        props_obj.insert("occludes".into(), serde_json::json!(false));
    }

    let mut root = serde_json::Map::new();
    root.insert("template".into(), serde_json::json!(template));
    root.insert("properties".into(), serde_json::Value::Object(props_obj));
    if let Some(shapes) = shapes_json.as_ref() {
        root.insert("shapes".into(), shapes.clone());
    }
    if let Some(light) = state_light_json.as_ref() {
        root.insert("state_light".into(), light.clone());
    }
    if !state_properties.is_empty() {
        root.insert(
            "state_properties".into(),
            serde_json::Value::Object(state_properties.clone()),
        );
    }
    if !default_state.is_empty() {
        root.insert(
            "default_state".into(),
            serde_json::Value::Object(default_state),
        );
    }

    Some(SynthesizedBlock {
        json: serde_json::Value::Object(root),
        state_count: total_states,
        custom_prop_count: state_properties.len(),
        has_shapes: shapes_json.is_some(),
        has_state_light: state_light_json.is_some(),
        representative_model: first_model.map(|m| m.model),
    })
}

fn extract_variant_model_ref(val: &serde_json::Value) -> Option<VariantModelRef> {
    let obj = if let Some(arr) = val.as_array() {
        arr.first()?.as_object()?
    } else {
        val.as_object()?
    };
    let model = obj.get("model")?.as_str()?.to_owned();
    let y_rot = obj.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    Some(VariantModelRef { model, y_rot })
}

fn collect_multipart_properties(
    when: &serde_json::Value,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    let Some(obj) = when.as_object() else {
        return;
    };
    for (k, v) in obj {
        if k == "OR" || k == "AND" {
            if let Some(arr) = v.as_array() {
                for item in arr {
                    collect_multipart_properties(item, out);
                }
            }
            continue;
        }
        if !is_valid_state_ident(k) {
            continue;
        }
        match v {
            serde_json::Value::String(s) => {
                for raw_tok in s.trim_start_matches('!').split('|') {
                    let tok = raw_tok.trim();
                    if is_valid_state_ident(tok) {
                        out.entry(k.clone()).or_default().insert(tok.to_owned());
                    }
                }
            }
            serde_json::Value::Bool(b) => {
                out.entry(k.clone())
                    .or_default()
                    .insert(if *b { "true" } else { "false" }.to_owned());
            }
            serde_json::Value::Number(n) => {
                let s = n.to_string();
                if is_valid_state_ident(&s) {
                    out.entry(k.clone()).or_default().insert(s);
                }
            }
            _ => {}
        }
    }
}

fn order_property_values(vals: &BTreeSet<String>) -> Vec<String> {
    if vals.len() == 2 && vals.contains("false") && vals.contains("true") {
        return vec!["false".to_owned(), "true".to_owned()];
    }
    vals.iter().cloned().collect()
}

fn pick_default_enum_value(ordered: &[String]) -> String {
    const PREFERRED: &[&str] = &[
        "default",
        "single",
        "north",
        "bottom",
        "lower",
        "floor",
        "off",
        "none",
        "left",
        "straight",
        "normal",
    ];
    for pref in PREFERRED {
        if let Some(found) = ordered.iter().find(|v| v.as_str() == *pref) {
            return found.clone();
        }
    }
    ordered.first().cloned().unwrap_or_default()
}

fn resolve_model_elements(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    cache: &mut BTreeMap<String, Option<serde_json::Value>>,
    model_id: &str,
    depth: usize,
) -> Option<Vec<serde_json::Value>> {
    if depth >= MAX_MODEL_PARENT_DEPTH {
        return None;
    }
    let (ns, rel) = model_id
        .split_once(':')
        .unwrap_or(("minecraft", model_id));
    if ns == "minecraft" {
        return None;
    }
    let zip_path = format!("assets/{ns}/models/{rel}.json");
    if !cache.contains_key(&zip_path) {
        let parsed = read_zip_text(archive, &zip_path)
            .and_then(|txt| serde_json::from_str::<serde_json::Value>(txt.trim_start_matches('\u{feff}')).ok());
        cache.insert(zip_path.clone(), parsed);
    }
    let model = cache.get(&zip_path)?.as_ref()?;
    if let Some(elements) = model
        .get("elements")
        .or_else(|| model.get("components"))
        .and_then(|e| e.as_array())
        && !elements.is_empty()
    {
        return Some(elements.clone());
    }
    let parent = model.get("parent")?.as_str()?.to_owned();
    resolve_model_elements(archive, cache, &parent, depth + 1)
}

fn elements_match_full_cube(elements: &[serde_json::Value]) -> bool {
    if elements.len() != 1 {
        return false;
    }
    let Some((from, to)) = parse_element_bounds(&elements[0]) else {
        return false;
    };
    from.iter().all(|&v| v.abs() <= 0.01) && to.iter().all(|&v| (v - 16.0).abs() <= 0.01)
}

fn parse_element_bounds(el: &serde_json::Value) -> Option<([f64; 3], [f64; 3])> {
    let from = el.get("from")?.as_array()?;
    let to = el.get("to")?.as_array()?;
    if from.len() != 3 || to.len() != 3 {
        return None;
    }
    let f = [from[0].as_f64()?, from[1].as_f64()?, from[2].as_f64()?];
    let t = [to[0].as_f64()?, to[1].as_f64()?, to[2].as_f64()?];
    if !f.iter().all(|v| v.is_finite()) || !t.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some((f, t))
}

fn build_horizontal_facing_shapes(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    cache: &mut BTreeMap<String, Option<serde_json::Value>>,
    facing_models: &BTreeMap<String, VariantModelRef>,
    fallback_model: Option<&VariantModelRef>,
) -> Option<serde_json::Value> {
    let mut values_map = serde_json::Map::new();
    let mut any_non_full = false;
    let fallback_ref = facing_models.get("north").or(fallback_model)?;
    let fallback_elements = resolve_model_elements(archive, cache, &fallback_ref.model, 0)?;

    for (dir, default_y) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
        let boxes = if let Some(mref) = facing_models.get(dir) {
            if let Some(els) = resolve_model_elements(archive, cache, &mref.model, 0) {
                if !elements_match_full_cube(&els) {
                    any_non_full = true;
                }
                elements_to_horizon_boxes(&els, mref.y_rot)
            } else {
                elements_to_horizon_boxes(&fallback_elements, default_y)
            }
        } else {
            if !elements_match_full_cube(&fallback_elements) {
                any_non_full = true;
            }
            elements_to_horizon_boxes(&fallback_elements, default_y)
        }?;
        values_map.insert(dir.to_owned(), serde_json::json!(boxes));
    }

    if !any_non_full {
        return None;
    }
    Some(serde_json::json!({
        "properties": ["facing"],
        "values": values_map,
    }))
}

/// Converts Minecraft JSON model `elements` (in `[0..16]` texel units) rotated clockwise around Y
/// by `y_rot` degrees into 1..=16 finite, ordered Horizon `[min_x, min_y, min_z, max_x, max_y, max_z]`
/// block-unit AABBs.
fn elements_to_horizon_boxes(elements: &[serde_json::Value], y_rot: i32) -> Option<Vec<[f64; 6]>> {
    let turns = y_rot.rem_euclid(360) / 90;
    let mut raw_boxes: Vec<[f64; 6]> = Vec::new();

    for el in elements {
        let Some((from, to)) = parse_element_bounds(el) else {
            continue;
        };
        let x0 = (from[0].min(to[0]) / 16.0).clamp(-0.5, 1.5);
        let y0 = (from[1].min(to[1]) / 16.0).clamp(-0.5, 1.5);
        let z0 = (from[2].min(to[2]) / 16.0).clamp(-0.5, 1.5);
        let x1 = (from[0].max(to[0]) / 16.0).clamp(-0.5, 1.5);
        let y1 = (from[1].max(to[1]) / 16.0).clamp(-0.5, 1.5);
        let z1 = (from[2].max(to[2]) / 16.0).clamp(-0.5, 1.5);

        let (rx0, rz0, rx1, rz1) = match turns {
            1 => (1.0 - z1, x0, 1.0 - z0, x1),
            2 => (1.0 - x1, 1.0 - z1, 1.0 - x0, 1.0 - z0),
            3 => (z0, 1.0 - x1, z1, 1.0 - x0),
            _ => (x0, z0, x1, z1),
        };
        let min_x = rx0.min(rx1);
        let max_x = rx0.max(rx1);
        let min_y = y0.min(y1);
        let max_y = y0.max(y1);
        let min_z = rz0.min(rz1);
        let max_z = rz0.max(rz1);

        // Skip razor-thin decorative quads (< 1/64 block) when computing solid collision bounds.
        if (max_x - min_x) < 0.015 || (max_y - min_y) < 0.015 || (max_z - min_z) < 0.015 {
            continue;
        }
        // Snap cleanly to 1/16 grid (or 4 decimal places) to keep discrete VoxelShape grids compact.
        let b = [
            round_box_coord(min_x),
            round_box_coord(min_y),
            round_box_coord(min_z),
            round_box_coord(max_x),
            round_box_coord(max_y),
            round_box_coord(max_z),
        ];
        if b[3] > b[0] && b[4] > b[1] && b[5] > b[2] {
            raw_boxes.push(b);
        }
    }

    if raw_boxes.is_empty() {
        return None;
    }

    // Deduplicate identical boxes first.
    let mut deduped: Vec<[f64; 6]> = Vec::new();
    for b in raw_boxes {
        if !deduped
            .iter()
            .any(|e| (0..6).all(|i| (e[i] - b[i]).abs() < 1e-4))
        {
            deduped.push(b);
        }
    }

    // Horizon allows at most 16 boxes per state. When a highly detailed furniture model has > 16
    // elements, merge them into up to 4 clean vertical-slice bounding boxes (or 1 overall AABB) so
    // collision stays tight and faithful without exceeding the limit.
    if deduped.len() > MAX_SHAPE_BOXES {
        let mut slices: BTreeMap<i32, [f64; 6]> = BTreeMap::new();
        for b in &deduped {
            let mid_y = 0.5 * (b[1] + b[4]);
            let band = (mid_y * 4.0).floor() as i32;
            slices
                .entry(band)
                .and_modify(|acc| {
                    acc[0] = acc[0].min(b[0]);
                    acc[1] = acc[1].min(b[1]);
                    acc[2] = acc[2].min(b[2]);
                    acc[3] = acc[3].max(b[3]);
                    acc[4] = acc[4].max(b[4]);
                    acc[5] = acc[5].max(b[5]);
                })
                .or_insert(*b);
        }
        let merged: Vec<[f64; 6]> = slices.into_values().take(MAX_SHAPE_BOXES).collect();
        return (!merged.is_empty()).then_some(merged);
    }

    Some(deduped)
}

fn round_box_coord(v: f64) -> f64 {
    (v * 64.0).round() / 64.0
}

fn build_state_light(
    stem: &str,
    prop_values: &BTreeMap<String, BTreeSet<String>>,
) -> Option<serde_json::Value> {
    if prop_values.get("lit").is_some_and(|v| v.contains("true")) {
        return Some(serde_json::json!({
            "property": "lit",
            "values": {
                "false": 0,
                "true": 14
            }
        }));
    }
    let is_emissive_appliance = [
        "lamp",
        "light",
        "lantern",
        "television",
        "tv",
        "computer",
        "monitor",
        "stove",
        "microwave",
        "toaster",
        "fireplace",
        "grill",
    ]
    .iter()
    .any(|kw| stem.contains(kw));
    if is_emissive_appliance {
        if prop_values.get("powered").is_some_and(|v| v.contains("true")) {
            let level = if stem.contains("lamp") || stem.contains("light") || stem.contains("lantern") {
                14
            } else {
                10
            };
            return Some(serde_json::json!({
                "property": "powered",
                "values": {
                    "false": 0,
                    "true": level
                }
            }));
        }
        if prop_values.get("enabled").is_some_and(|v| v.contains("true")) {
            return Some(serde_json::json!({
                "property": "enabled",
                "values": {
                    "false": 0,
                    "true": 12
                }
            }));
        }
    }
    None
}

fn infer_block_hardness(stem: &str) -> f32 {
    if ["stone", "granite", "diorite", "andesite", "deepslate", "brick", "basin", "bath", "toilet"]
        .iter()
        .any(|k| stem.contains(k))
    {
        2.0
    } else if [
        "fridge",
        "freezer",
        "stove",
        "microwave",
        "generator",
        "grill",
        "computer",
        "television",
        "fan",
    ]
    .iter()
    .any(|k| stem.contains(k))
    {
        2.5
    } else if ["sofa", "stool", "trampoline", "carpet", "cushion", "pillow"]
        .iter()
        .any(|k| stem.contains(k))
    {
        0.8
    } else {
        1.5
    }
}

fn infer_block_sound_template(stem: &str) -> &'static str {
    if ["glass", "lamp", "light", "lantern", "mirror"]
        .iter()
        .any(|k| stem.contains(k))
    {
        "minecraft:glass"
    } else if ["sofa", "stool", "trampoline", "cushion", "wool", "carpet"]
        .iter()
        .any(|k| stem.contains(k))
    {
        "minecraft:white_wool"
    } else if [
        "fridge",
        "freezer",
        "stove",
        "microwave",
        "toaster",
        "grill",
        "generator",
        "fan",
        "switch",
        "computer",
        "television",
        "tv",
        "mailbox",
        "recycle",
        "iron",
        "metal",
    ]
    .iter()
    .any(|k| stem.contains(k))
    {
        "minecraft:iron_block"
    } else if [
        "stone",
        "granite",
        "diorite",
        "andesite",
        "deepslate",
        "brick",
        "basin",
        "bath",
        "toilet",
        "sink",
    ]
    .iter()
    .any(|k| stem.contains(k))
    {
        "minecraft:stone"
    } else {
        "minecraft:oak_planks"
    }
}

fn infer_item_template(stem: &str) -> &'static str {
    if [
        "toast", "bread", "cheese", "pie", "cookie", "sweet", "meat", "patty", "kebab", "stew",
        "soup", "salad", "sandwich",
    ]
    .iter()
    .any(|k| stem.contains(k))
    {
        "minecraft:bread"
    } else {
        "minecraft:stick"
    }
}

fn write_item_client_shim(
    dev_mod_dir: &Path,
    ns: &str,
    stem: &str,
    model_id: &str,
) -> Result<(), String> {
    let shim_path = dev_mod_dir
        .join("assets")
        .join(ns)
        .join("items")
        .join(format!("{stem}.json"));
    if let Some(parent) = shim_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let shim = serde_json::json!({
        "model": {
            "type": "minecraft:model",
            "model": model_id,
        }
    });
    let bytes = serde_json::to_vec_pretty(&shim)
        .map_err(|e| format!("Failed to serialize item shim {ns}:{stem}: {e}"))?;
    fs::write(&shim_path, bytes)
        .map_err(|e| format!("Failed to write item shim {}: {e}", shim_path.display()))
}

fn build_imported_manifest_toml(
    mod_id: &str,
    meta: &ParsedJarMetadata,
    version: &str,
    extra_namespaces: &[String],
    jar_ref: &JarRef,
) -> String {
    let name = if meta.name.trim().is_empty() {
        mod_id
    } else {
        meta.name.trim()
    };
    let safe_version = sanitize_manifest_semver(version);
    let authors_toml: Vec<String> = meta
        .authors
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(escape_toml_string)
        .collect();

    let mut out = String::new();
    let _ = writeln!(out, "id = {}", escape_toml_string(mod_id));
    let _ = writeln!(out, "name = {}", escape_toml_string(name));
    let _ = writeln!(out, "version = {}", escape_toml_string(&safe_version));
    if !meta.description.trim().is_empty() {
        let _ = writeln!(
            out,
            "description = {}",
            escape_toml_string(meta.description.trim())
        );
    }
    if !authors_toml.is_empty() {
        let _ = writeln!(out, "authors = [{}]", authors_toml.join(", "));
    }
    if !meta.license.trim().is_empty() {
        let _ = writeln!(out, "license = {}", escape_toml_string(meta.license.trim()));
    }
    if let Some(homepage) = &meta.homepage {
        let _ = writeln!(out, "homepage = {}", escape_toml_string(homepage));
    }
    if let Some(issues) = &meta.issues {
        let _ = writeln!(out, "issues = {}", escape_toml_string(issues));
    }
    let _ = writeln!(out, "api = {}", escape_toml_string(HORIZON_API_VERSION));
    let _ = writeln!(out, "side = \"both\"");
    let _ = writeln!(out, "capabilities = [\"registries\"]");
    if !extra_namespaces.is_empty() {
        let ns_list: Vec<String> = extra_namespaces
            .iter()
            .map(|n| escape_toml_string(n))
            .collect();
        let _ = writeln!(out, "namespaces = [{}]", ns_list.join(", "));
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "[[jar]]");
    let _ = writeln!(out, "id = {}", escape_toml_string(jar_ref.id()));
    let _ = writeln!(out, "version = {}", escape_toml_string(jar_ref.version()));
    let _ = writeln!(out, "sha512 = {}", escape_toml_string(jar_ref.sha512()));
    out
}

fn sanitize_manifest_semver(raw: &str) -> String {
    let trimmed = raw.trim();
    if is_semver_like(trimmed) {
        return trimmed.to_owned();
    }
    // Extract leading numeric components (e.g. "1.0.25+26.2" or "1.2" -> "1.0.25" / "1.2.0").
    let core = trimmed
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .trim_start_matches('v');
    let nums: Vec<&str> = core
        .split('.')
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    match nums.len() {
        0 => "0.1.0".to_owned(),
        1 => format!("{}.0.0", nums[0]),
        2 => format!("{}.{}.0", nums[0], nums[1]),
        _ => format!("{}.{}.{}", nums[0], nums[1], nums[2]),
    }
}

fn is_semver_like(raw: &str) -> bool {
    let core = raw.split_once(['-', '+']).map_or(raw, |(c, _)| c);
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_temp_dir(label: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("studio_java_import_{label}_{stamp}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_test_jar(path: &Path, files: &[(&str, &str)]) {
        let f = fs::File::create(path).unwrap();
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in files {
            z.start_file(*name, opts).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn imports_fabric_jar_with_custom_states_shapes_lit_and_jar_layer() {
        let tmp = make_temp_dir("fabric");
        let jar_path = tmp.join("demo_furniture-26.2-1.0.0.jar");
        write_test_jar(
            &jar_path,
            &[
                (
                    "fabric.mod.json",
                    r#"{
                        "schemaVersion": 1,
                        "id": "demo_furniture",
                        "version": "1.0.0",
                        "name": "Demo Furniture",
                        "description": "Synthetic furniture test mod",
                        "authors": ["Studio Test"],
                        "license": "MIT",
                        "depends": { "minecraft": "~26.2", "framework": ">=0.13.0" },
                        "mixins": ["demo.mixins.json"]
                    }"#,
                ),
                (
                    "assets/demo_furniture/blockstates/oak_chair.json",
                    r#"{
                        "variants": {
                            "facing=north,tucked=false": { "model": "demo_furniture:block/oak_chair" },
                            "facing=east,tucked=false": { "model": "demo_furniture:block/oak_chair", "y": 90 },
                            "facing=south,tucked=false": { "model": "demo_furniture:block/oak_chair", "y": 180 },
                            "facing=west,tucked=false": { "model": "demo_furniture:block/oak_chair", "y": 270 },
                            "facing=north,tucked=true": { "model": "demo_furniture:block/oak_chair" },
                            "facing=east,tucked=true": { "model": "demo_furniture:block/oak_chair", "y": 90 },
                            "facing=south,tucked=true": { "model": "demo_furniture:block/oak_chair", "y": 180 },
                            "facing=west,tucked=true": { "model": "demo_furniture:block/oak_chair", "y": 270 }
                        }
                    }"#,
                ),
                (
                    "assets/demo_furniture/blockstates/desk_lamp.json",
                    r#"{
                        "variants": {
                            "lit=false": { "model": "demo_furniture:block/desk_lamp" },
                            "lit=true": { "model": "demo_furniture:block/desk_lamp" }
                        }
                    }"#,
                ),
                (
                    "assets/demo_furniture/models/block/oak_chair.json",
                    r#"{
                        "elements": [
                            { "from": [2, 0, 2], "to": [14, 8, 14] },
                            { "from": [2, 8, 12], "to": [14, 16, 14] }
                        ]
                    }"#,
                ),
                (
                    "assets/demo_furniture/models/block/desk_lamp.json",
                    r#"{
                        "elements": [
                            { "from": [5, 0, 5], "to": [11, 12, 11] }
                        ]
                    }"#,
                ),
                (
                    "assets/demo_furniture/items/oak_chair.json",
                    r#"{"model":{"type":"minecraft:model","model":"demo_furniture:block/oak_chair"}}"#,
                ),
                (
                    "assets/demo_furniture/items/desk_lamp.json",
                    r#"{"model":{"type":"minecraft:model","model":"demo_furniture:block/desk_lamp"}}"#,
                ),
                (
                    "assets/demo_furniture/items/wrench.json",
                    r#"{"model":{"type":"minecraft:model","model":"demo_furniture:item/wrench"}}"#,
                ),
                ("assets/demo_furniture/sounds.json", r#"{}"#),
                ("assets/demo_furniture/sounds/click.ogg", "OggS"),
                ("com/demo/ChairBlockEntity.class", "fake"),
                ("com/demo/ChairRenderer.class", "fake"),
                ("com/demo/StorageScreen.class", "fake"),
            ],
        );

        let imported_root = tmp.join("imported-mods");
        let jar_store = tmp.join("jars");
        let report = import_java_mod_jar(&jar_path, &imported_root, &jar_store).unwrap();

        assert_eq!(report.mod_id, "demo_furniture");
        assert_eq!(report.loader, JavaModLoader::Fabric);
        assert_eq!(report.blocks_registered, 2);
        assert_eq!(report.total_block_states, 10); // 8 chair + 2 lamp
        assert_eq!(report.shapes_extracted, 2);
        assert_eq!(report.lit_blocks, 1);
        assert_eq!(report.standalone_items_registered, 1); // wrench
        assert_eq!(report.item_shims_generated, 0);
        assert!(report.jar_cache_path.is_file());
        assert_eq!(report.logic_census.java_classes, 3);
        assert_eq!(report.logic_census.block_entity_classes, vec!["ChairBlockEntity"]);
        assert_eq!(report.logic_census.renderer_classes, vec!["ChairRenderer"]);
        assert_eq!(report.logic_census.screen_menu_classes, vec!["StorageScreen"]);
        assert_eq!(report.logic_census.depends, vec!["framework"]);

        // Verify Horizon's own Package + Content validate the dev-mod directory.
        let pkg = Package::read(&report.dev_mod_dir).unwrap();
        assert_eq!(pkg.manifest.jar.len(), 1);
        assert_eq!(pkg.manifest.jar[0].sha512(), report.jar_sha512);
        let content = Content::read(&report.dev_mod_dir, &pkg.manifest).unwrap();
        assert_eq!(content.blocks.len(), 2);
        assert_eq!(content.items.len(), 1);

        // Verify registry persistence and enable/disable helpers.
        assert_eq!(enabled_dev_mod_dirs(&imported_root), vec![report.dev_mod_dir.clone()]);
        assert!(set_imported_mod_enabled(&imported_root, "demo_furniture", false).unwrap());
        assert!(enabled_dev_mod_dirs(&imported_root).is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn imports_neoforge_1_21_jar_and_generates_26_3_item_shims() {
        let tmp = make_temp_dir("neoforge");
        let jar_path = tmp.join("legacy_decor-1.21.1.jar");
        write_test_jar(
            &jar_path,
            &[
                (
                    "META-INF/neoforge.mods.toml",
                    r#"
license = "MIT"
[[mods]]
modId = "legacy_decor"
version = "${file.jarVersion}"
displayName = "Legacy Decor"
authors = "Alice, Bob"
description = "1.21.1 decor"
"#,
                ),
                (
                    "META-INF/MANIFEST.MF",
                    "Manifest-Version: 1.0\nImplementation-Version: 2.3.4\n",
                ),
                (
                    "assets/legacy_decor/blockstates/crate.json",
                    r#"{ "variants": { "open=false": { "model": "legacy_decor:block/crate" }, "open=true": { "model": "legacy_decor:block/crate" } } }"#,
                ),
                (
                    "assets/legacy_decor/models/item/crate.json",
                    r#"{ "parent": "legacy_decor:block/crate" }"#,
                ),
                (
                    "assets/legacy_decor/models/item/hammer.json",
                    r#"{ "parent": "minecraft:item/generated" }"#,
                ),
            ],
        );

        let imported_root = tmp.join("imported-mods");
        let jar_store = tmp.join("jars");
        let report = import_java_mod_jar(&jar_path, &imported_root, &jar_store).unwrap();

        assert_eq!(report.loader, JavaModLoader::NeoForge);
        assert_eq!(report.version, "2.3.4");
        assert_eq!(report.blocks_registered, 1);
        assert_eq!(report.standalone_items_registered, 1);
        assert_eq!(report.item_shims_generated, 2); // crate + hammer shims generated for 26.3
        assert!(
            report
                .dev_mod_dir
                .join("assets/legacy_decor/items/crate.json")
                .is_file()
        );
        assert!(
            report
                .dev_mod_dir
                .join("assets/legacy_decor/items/hammer.json")
                .is_file()
        );

        let _ = fs::remove_dir_all(&tmp);
    }
}
