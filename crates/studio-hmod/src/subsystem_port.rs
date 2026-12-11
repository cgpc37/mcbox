//! Fase 3 — Universal Java Mod Subsystem Analyzer, Real JAR Recipe Extractor,
//! Persistent Mod Block-Entity Store, and Native Horizon API `0.2` WASM Scaffolder.
//!
//! Strictly cleanroom and `#![forbid(unsafe_code)]`:
//! - Never decompiles Java bytecode or redistributes third-party JAR assets.
//! - Parses only declarative JSON recipes & imported mod metadata from the user's
//!   locally cached `.jar` (referenced passively via Horizon's `[[jar]]` layer).
//! - Generates idiomatic Horizon API `0.2` Rust/WASM crates (`Cargo.toml`,
//!   `horizon-mod.toml`, `src/lib.rs`, `PORTING_PLAN.md`) under
//!   `.local/imported-mods/<mod_id>-wasm/`.

#![forbid(unsafe_code)]

use crate::java_import::JavaModImportReport;
use crate::{HORIZON_API_VERSION, escape_toml_string, sanitize_mod_id};
use horizon_mod_package::Manifest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// High-level functional subsystem category used to decompose Java mods for
/// progressive Studio Runtime + native Horizon WASM porting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModSubsystemKind {
    Storage,
    LightingAndPower,
    AppliancesAndCooking,
    SeatingAndComfort,
    ElectronicsAndMedia,
}

impl ModSubsystemKind {
    pub const ALL: [Self; 5] = [
        Self::Storage,
        Self::LightingAndPower,
        Self::AppliancesAndCooking,
        Self::SeatingAndComfort,
        Self::ElectronicsAndMedia,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Storage => "storage",
            Self::LightingAndPower => "lighting_and_power",
            Self::AppliancesAndCooking => "appliances_and_cooking",
            Self::SeatingAndComfort => "seating_and_comfort",
            Self::ElectronicsAndMedia => "electronics_and_media",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Storage => "Storage & Containers",
            Self::LightingAndPower => "Electricity & Lighting",
            Self::AppliancesAndCooking => "Appliances & Cooking",
            Self::SeatingAndComfort => "Seating, Bath & Comfort",
            Self::ElectronicsAndMedia => "Electronics, TV & Smart Home",
        }
    }

    pub fn from_str_loose(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase().replace('-', "_");
        match lower.as_str() {
            "storage" | "containers" | "inventory" | "storage_and_containers" => {
                Some(Self::Storage)
            }
            "power" | "electricity" | "lighting" | "lighting_and_power" | "energy" => {
                Some(Self::LightingAndPower)
            }
            "appliances" | "cooking" | "appliances_and_cooking" | "kitchen" | "recipes" => {
                Some(Self::AppliancesAndCooking)
            }
            "seating" | "comfort" | "seating_and_comfort" | "furniture" | "bath" => {
                Some(Self::SeatingAndComfort)
            }
            "electronics" | "media" | "electronics_and_media" | "tv" | "computer" | "smarthome" => {
                Some(Self::ElectronicsAndMedia)
            }
            _ => None,
        }
    }
}

/// Porting lifecycle status for an individual mod subsystem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubsystemPortStatus {
    NotStarted,
    StudioRuntimeActive,
    WasmScaffolded,
    WasmCompiled,
}

impl SubsystemPortStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotStarted => "Not Started",
            Self::StudioRuntimeActive => "Runtime Active",
            Self::WasmScaffolded => "WASM Scaffolded",
            Self::WasmCompiled => "WASM Compiled",
        }
    }
}

/// A real custom mod recipe parsed directly from `data/<ns>/recipe/**/*.json`
/// inside the user's locally cached `.jar`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModApplianceRecipe {
    pub id: String,
    pub recipe_type: String,
    /// Normalized appliance family (`"stove"`, `"microwave"`, `"toaster"`, `"frying_pan"`,
    /// `"freezer"`, `"cutting_board"`, `"workbench"`, or `"appliance"`).
    pub appliance_kind: String,
    pub ingredients: Vec<String>,
    pub result: String,
    pub result_count: u8,
    pub time_ticks: u32,
}

impl ModApplianceRecipe {
    /// Human-friendly duration in seconds for Studio interactive cooking (clamped to a pleasant
    /// interactive range `2.0..=14.0s` while preserving relative recipe cooking times).
    pub fn interactive_duration_secs(&self) -> f32 {
        let raw_s = (self.time_ticks as f32) / 20.0;
        if raw_s <= 0.5 {
            3.0
        } else {
            (raw_s * 0.4).clamp(2.5, 14.0)
        }
    }
}

/// Detailed subsystem inventory for one functional slice of an imported Java mod.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModSubsystemReport {
    pub kind: ModSubsystemKind,
    pub title: String,
    pub status: SubsystemPortStatus,
    pub block_count: usize,
    pub sample_blocks: Vec<String>,
    pub block_entity_classes: Vec<String>,
    pub screen_menu_classes: Vec<String>,
    pub renderer_classes: Vec<String>,
    pub recipe_count: usize,
    pub horizon_primitives: Vec<String>,
    pub runtime_capabilities: Vec<String>,
}

/// Persisted Fase 3 decomposition & WASM porting plan for an imported Java mod
/// (`.local/imported-mods/<mod_id>.subsystems.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModSubsystemsPlan {
    pub mod_id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    pub jar_sha512: String,
    pub total_blocks: usize,
    pub total_java_classes: usize,
    pub total_custom_recipes: usize,
    pub wasm_project_dir: Option<String>,
    pub subsystems: Vec<ModSubsystemReport>,
    /// Interactive cooking/processing recipes extracted from the cached `.jar`
    /// (excluding bulk workbench recipes so the cooking UI stays crisp and responsive).
    pub cooking_recipes: Vec<ModApplianceRecipe>,
    /// Count of recipes per custom serializer type (for diagnostics & porting plans).
    pub recipe_type_counts: BTreeMap<String, usize>,
}

/// Summary returned by [`scaffold_wasm_mod_project`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WasmScaffoldReport {
    pub mod_id: String,
    pub wasm_mod_id: String,
    pub project_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub cargo_toml_path: PathBuf,
    pub lib_rs_path: PathBuf,
    pub plan_md_path: PathBuf,
    pub subsystems: Vec<ModSubsystemKind>,
    pub manifest_validated: bool,
    pub files_written: Vec<PathBuf>,
}

/// Item stack stored inside a live Studio modded container or appliance output slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModItemStack {
    pub item_id: String,
    pub display_name: String,
    pub count: u8,
}

impl ModItemStack {
    pub fn new(item_id: impl Into<String>, count: u8) -> Self {
        let item_id = item_id.into();
        let display_name = pretty_resource_name(&item_id);
        Self {
            item_id,
            display_name,
            count: count.clamp(1, 64),
        }
    }
}

/// Persistent storage container state at a world block coordinate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModContainerData {
    pub block_id: String,
    pub title: String,
    pub slot_count: usize,
    pub slots: Vec<Option<ModItemStack>>,
}

/// Persistent electricity generator state at a world block coordinate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModGeneratorData {
    pub block_id: String,
    pub active: bool,
    pub fuel_percent: f32,
    pub radius_blocks: i32,
}

/// Persistent cooking/processing appliance state at a world block coordinate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModApplianceData {
    pub block_id: String,
    pub appliance_kind: String,
    pub active_recipe_id: Option<String>,
    #[serde(default)]
    pub active_ingredient_id: Option<String>,
    pub active_recipe_label: Option<String>,
    pub active_result_id: Option<String>,
    pub elapsed_s: f32,
    pub duration_s: f32,
    pub ready_output: Option<ModItemStack>,
}

/// Persistent television channel state at a world block coordinate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModTvData {
    pub block_id: String,
    pub channel_index: usize,
}

/// Per-world persistent store for Fase 3 modded BlockEntities (`<world_dir>/studio/mod_block_entities.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ModWorldEntityStore {
    pub containers: BTreeMap<String, ModContainerData>,
    pub generators: BTreeMap<String, ModGeneratorData>,
    pub appliances: BTreeMap<String, ModApplianceData>,
    pub televisions: BTreeMap<String, ModTvData>,
}

impl ModWorldEntityStore {
    pub fn coord_key(x: i32, y: i32, z: i32) -> String {
        format!("{x},{y},{z}")
    }

    pub fn parse_coord_key(key: &str) -> Option<[i32; 3]> {
        let mut parts = key.split(',');
        let x = parts.next()?.trim().parse().ok()?;
        let y = parts.next()?.trim().parse().ok()?;
        let z = parts.next()?.trim().parse().ok()?;
        Some([x, y, z])
    }

    pub fn load_from_file(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
        let body = serde_json::to_vec_pretty(self)
            .map_err(|e| format!("Failed to serialize mod_block_entities.json: {e}"))?;
        fs::write(path, body).map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }

    pub fn get_or_create_container(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block_id: &str,
    ) -> &mut ModContainerData {
        let key = Self::coord_key(x, y, z);
        self.containers.entry(key).or_insert_with(|| {
            let bare = block_id.split('[').next().unwrap_or(block_id);
            let path = bare.split_once(':').map_or(bare, |(_, p)| p);
            let slot_count = default_container_slots_for_block(path);
            let mut slots = vec![None; slot_count];
            seed_starter_items_for_container(path, &mut slots);
            ModContainerData {
                block_id: bare.to_owned(),
                title: pretty_resource_name(bare),
                slot_count,
                slots,
            }
        })
    }

    pub fn get_or_create_generator(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block_id: &str,
        initially_active: bool,
    ) -> &mut ModGeneratorData {
        let key = Self::coord_key(x, y, z);
        self.generators.entry(key).or_insert_with(|| {
            let bare = block_id.split('[').next().unwrap_or(block_id);
            ModGeneratorData {
                block_id: bare.to_owned(),
                active: initially_active,
                fuel_percent: 100.0,
                radius_blocks: 16,
            }
        })
    }

    pub fn get_or_create_appliance(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block_id: &str,
    ) -> &mut ModApplianceData {
        let key = Self::coord_key(x, y, z);
        self.appliances.entry(key).or_insert_with(|| {
            let bare = block_id.split('[').next().unwrap_or(block_id);
            let path = bare.split_once(':').map_or(bare, |(_, p)| p);
            ModApplianceData {
                block_id: bare.to_owned(),
                appliance_kind: classify_appliance_block_kind(path).to_owned(),
                active_recipe_id: None,
                active_ingredient_id: None,
                active_recipe_label: None,
                active_result_id: None,
                elapsed_s: 0.0,
                duration_s: 0.0,
                ready_output: None,
            }
        })
    }
}

/// Converts a Minecraft/mod resource id (`"refurbished_furniture:cheese_toastie"`) into
/// Title Case (`"Cheese Toastie"`).
pub fn pretty_resource_name(id: &str) -> String {
    let bare = id.split('[').next().unwrap_or(id);
    let stem = bare.split_once(':').map_or(bare, |(_, p)| p);
    stem.split(['_', '/', '-'])
        .filter(|s| !s.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Determines the natural container slot count for a modded storage block path.
pub fn default_container_slots_for_block(block_path: &str) -> usize {
    let p = block_path.to_ascii_lowercase();
    if p.contains("fridge") || p.contains("freezer") || p.contains("post_box") {
        27
    } else if p.contains("cabinet") || p.contains("cooler") || p.contains("crate") {
        18
    } else {
        9
    }
}

fn seed_starter_items_for_container(block_path: &str, slots: &mut [Option<ModItemStack>]) {
    let p = block_path.to_ascii_lowercase();
    let starters: &[(&str, u8)] = if p.contains("fridge") || p.contains("freezer") {
        &[
            ("minecraft:potato", 6),
            ("minecraft:beef", 4),
            ("minecraft:milk_bucket", 1),
            ("minecraft:packed_ice", 4),
        ]
    } else if p.contains("kitchen_drawer") || p.contains("cabinet") {
        &[
            ("minecraft:bread", 4),
            ("minecraft:apple", 3),
            ("minecraft:coal", 8),
        ]
    } else if p.contains("mail_box") || p.contains("post_box") {
        &[("minecraft:writable_book", 1), ("minecraft:paper", 4)]
    } else {
        &[("minecraft:oak_planks", 8), ("minecraft:torch", 4)]
    };
    for (idx, (id, count)) in starters.iter().enumerate() {
        if let Some(slot) = slots.get_mut(idx) {
            *slot = Some(ModItemStack::new(*id, *count));
        }
    }
}

/// Classifies a block path into its interactive appliance family (or `"appliance"`).
pub fn classify_appliance_block_kind(block_path: &str) -> &'static str {
    let p = block_path.to_ascii_lowercase();
    if p.contains("stove") || p.contains("oven") {
        "stove"
    } else if p.contains("microwave") {
        "microwave"
    } else if p.contains("toaster") {
        "toaster"
    } else if p.contains("frying_pan") || p.contains("grill") {
        "frying_pan"
    } else if p.contains("freezer") {
        "freezer"
    } else if p.contains("cutting_board") {
        "cutting_board"
    } else if p.contains("workbench") {
        "workbench"
    } else {
        "appliance"
    }
}

/// Classifies a custom recipe serializer type (`"refurbished_furniture:oven_baking"`)
/// into its normalized appliance family.
pub fn classify_recipe_type_appliance(recipe_type: &str) -> &'static str {
    let lower = recipe_type.to_ascii_lowercase();
    if lower.contains("oven") || lower.contains("bak") || lower.contains("stove") {
        "stove"
    } else if lower.contains("microwave") {
        "microwave"
    } else if lower.contains("toaster") || lower.contains("toast") {
        "toaster"
    } else if lower.contains("frying") || lower.contains("grill") || lower.contains("fry") {
        "frying_pan"
    } else if lower.contains("freezer") || lower.contains("freez") || lower.contains("solidif") {
        "freezer"
    } else if lower.contains("cutting_board") || lower.contains("slic") || lower.contains("combin")
    {
        "cutting_board"
    } else if lower.contains("workbench") || lower.contains("construct") {
        "workbench"
    } else {
        "appliance"
    }
}

/// Path to the persisted subsystem plan for `mod_id`.
pub fn subsystems_plan_path(imported_mods_root: &Path, mod_id: &str) -> PathBuf {
    imported_mods_root.join(format!("{}.subsystems.json", sanitize_mod_id(mod_id)))
}

/// Path to the generated native Horizon WASM crate for `mod_id`.
pub fn wasm_project_dir_for(imported_mods_root: &Path, mod_id: &str) -> PathBuf {
    imported_mods_root.join(format!("{}-wasm", sanitize_mod_id(mod_id)))
}

/// Loads a previously persisted [`ModSubsystemsPlan`], if present.
pub fn load_subsystems_plan(imported_mods_root: &Path, mod_id: &str) -> Option<ModSubsystemsPlan> {
    let path = subsystems_plan_path(imported_mods_root, mod_id);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Loads all existing subsystem plans in `imported_mods_root`, analyzing any enabled/imported
/// mod that does not yet have one.
pub fn load_or_analyze_all_mod_subsystems(
    imported_mods_root: &Path,
) -> Vec<ModSubsystemsPlan> {
    let mut plans = Vec::new();
    let Ok(entries) = fs::read_dir(imported_mods_root) else {
        return plans;
    };
    let mut mod_ids: Vec<String> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".report.json") {
            mod_ids.push(stem.to_owned());
        }
    }
    mod_ids.sort();
    for mod_id in mod_ids {
        if let Some(existing) = load_subsystems_plan(imported_mods_root, &mod_id) {
            plans.push(existing);
        } else if let Ok(plan) = analyze_mod_subsystems(imported_mods_root, &mod_id) {
            plans.push(plan);
        }
    }
    plans
}

/// Resolves a stored relative path (like `.local/horizon-home/jars/<sha>.jar`) cleanly
/// even if the current process CWD was changed by Horizon to `.local/studio-worlds`.
fn resolve_stored_path(imported_mods_root: &Path, stored: &Path) -> PathBuf {
    if stored.is_absolute() && stored.exists() {
        return stored.to_path_buf();
    }
    if stored.exists() {
        return stored.to_path_buf();
    }
    // imported_mods_root is `<project_root>/.local/imported-mods`
    if let Some(local_dir) = imported_mods_root.parent() {
        if let Some(project_root) = local_dir.parent() {
            let candidate = project_root.join(stored);
            if candidate.exists() {
                return candidate;
            }
        }
        // Fallback: check `.local/horizon-home/jars/<file_name>`
        if let Some(file_name) = stored.file_name() {
            let jars_candidate = local_dir.join("horizon-home").join("jars").join(file_name);
            if jars_candidate.exists() {
                return jars_candidate;
            }
        }
    }
    stored.to_path_buf()
}

/// Extracts custom (non-vanilla) declarative recipes directly from a cached local `.jar`.
pub fn parse_custom_recipes_from_jar(
    jar_path: &Path,
) -> Result<(Vec<ModApplianceRecipe>, BTreeMap<String, usize>), String> {
    if !jar_path.is_file() {
        return Ok((Vec::new(), BTreeMap::new()));
    }
    let file = File::open(jar_path)
        .map_err(|e| format!("Failed to open cached JAR {}: {e}", jar_path.display()))?;
    let mut zip = ZipArchive::new(file)
        .map_err(|e| format!("Failed to read JAR archive {}: {e}", jar_path.display()))?;

    let mut cooking_recipes = Vec::new();
    let mut type_counts: BTreeMap<String, usize> = BTreeMap::new();

    for i in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(i) else {
            continue;
        };
        let Ok(name_cow) = entry.name() else {
            continue;
        };
        let full_name = name_cow.into_owned();
        if !full_name.starts_with("data/") || !full_name.ends_with(".json") {
            continue;
        }
        let Some((ns, rest)) = full_name.strip_prefix("data/").and_then(|s| s.split_once('/'))
        else {
            continue;
        };
        let Some(rel_recipe) = rest
            .strip_prefix("recipe/")
            .or_else(|| rest.strip_prefix("recipes/"))
        else {
            continue;
        };
        let mut raw = String::new();
        if entry.read_to_string(&mut raw).is_err() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(recipe_type) = val.get("type").and_then(Value::as_str) else {
            continue;
        };
        if recipe_type.starts_with("minecraft:") {
            continue;
        }

        *type_counts.entry(recipe_type.to_owned()).or_insert(0) += 1;

        let appliance_kind = classify_recipe_type_appliance(recipe_type);
        // Workbench has hundreds of furniture construction recipes; keep interactive cooking
        // & kitchen processing recipes directly in `cooking_recipes` for fast Play Mode UI!
        if appliance_kind == "workbench" {
            continue;
        }

        let Some((result, result_count)) = extract_recipe_result(&val) else {
            continue;
        };
        let ingredients = extract_recipe_ingredients(&val);
        if ingredients.is_empty() {
            continue;
        }
        let time_ticks = val
            .get("time")
            .or_else(|| val.get("cookingtime"))
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .unwrap_or(100);
        let stem = rel_recipe.strip_suffix(".json").unwrap_or(rel_recipe);
        cooking_recipes.push(ModApplianceRecipe {
            id: format!("{ns}:{stem}"),
            recipe_type: recipe_type.to_owned(),
            appliance_kind: appliance_kind.to_owned(),
            ingredients,
            result,
            result_count,
            time_ticks,
        });
    }

    cooking_recipes.sort_by(|a, b| a.appliance_kind.cmp(&b.appliance_kind).then(a.id.cmp(&b.id)));
    Ok((cooking_recipes, type_counts))
}

fn extract_ingredient_id(val: &Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        return Some(s.to_owned());
    }
    if let Some(obj) = val.as_object() {
        if let Some(s) = obj.get("item").and_then(Value::as_str) {
            return Some(s.to_owned());
        }
        if let Some(s) = obj.get("tag").and_then(Value::as_str) {
            return Some(format!("#{s}"));
        }
        if let Some(inner) = obj.get("ingredient") {
            return extract_ingredient_id(inner);
        }
    }
    if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(id) = extract_ingredient_id(item) {
                return Some(id);
            }
        }
    }
    None
}

fn extract_recipe_ingredients(val: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(single) = val.get("ingredient").or_else(|| val.get("material"))
        && let Some(id) = extract_ingredient_id(single)
    {
        out.push(id);
    }
    for key in ["ingredients", "materials"] {
        if let Some(arr) = val.get(key).and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = extract_ingredient_id(item) {
                    out.push(id);
                }
            }
        }
    }
    out
}

fn extract_recipe_result(val: &Value) -> Option<(String, u8)> {
    let res = val.get("result")?;
    if let Some(s) = res.as_str() {
        return Some((s.to_owned(), 1));
    }
    let obj = res.as_object()?;
    let id = obj
        .get("id")
        .or_else(|| obj.get("item"))
        .and_then(Value::as_str)?
        .to_owned();
    let count = obj
        .get("count")
        .and_then(Value::as_u64)
        .map(|n| (n as u8).clamp(1, 64))
        .unwrap_or(1);
    Some((id, count))
}

fn classify_block_subsystem(block_path: &str) -> Option<ModSubsystemKind> {
    let p = block_path.to_ascii_lowercase();
    if p.contains("fridge")
        || p.contains("freezer")
        || p.contains("drawer")
        || p.contains("cabinet")
        || p.contains("crate")
        || p.contains("cooler")
        || p.contains("mail_box")
        || p.contains("post_box")
        || p.contains("storage")
        || p.contains("recycle")
        || p.contains("basin")
    {
        return Some(ModSubsystemKind::Storage);
    }
    if p.contains("generator")
        || p.contains("lightswitch")
        || p.contains("lamp")
        || p.contains("light")
        || p.contains("ceiling_fan")
        || p.contains("range_hood")
        || p.contains("electricity")
    {
        return Some(ModSubsystemKind::LightingAndPower);
    }
    if p.contains("stove")
        || p.contains("oven")
        || p.contains("microwave")
        || p.contains("toaster")
        || p.contains("grill")
        || p.contains("frying_pan")
        || p.contains("cutting_board")
        || p.contains("workbench")
        || p.contains("plate")
    {
        return Some(ModSubsystemKind::AppliancesAndCooking);
    }
    if p.contains("chair")
        || p.contains("sofa")
        || p.contains("stool")
        || p.contains("bench")
        || p.contains("toilet")
        || p.contains("bath")
        || p.contains("sink")
        || p.contains("trampoline")
        || p.contains("door_mat")
        || p.contains("table")
        || p.contains("desk")
    {
        return Some(ModSubsystemKind::SeatingAndComfort);
    }
    if p.contains("television")
        || p.contains("tv")
        || p.contains("computer")
        || p.contains("doorbell")
    {
        return Some(ModSubsystemKind::ElectronicsAndMedia);
    }
    None
}

fn classify_class_subsystem(class_name: &str) -> Option<ModSubsystemKind> {
    let c = class_name.to_ascii_lowercase();
    if c.contains("electricity")
        || c.contains("generator")
        || c.contains("lighting")
        || c.contains("lightswitch")
        || c.contains("ceilingfan")
        || c.contains("rangehood")
    {
        return Some(ModSubsystemKind::LightingAndPower);
    }
    if c.contains("stove")
        || c.contains("oven")
        || c.contains("microwave")
        || c.contains("toaster")
        || c.contains("grill")
        || c.contains("fryingpan")
        || c.contains("cuttingboard")
        || c.contains("processing")
        || c.contains("workbench")
        || c.contains("plate")
    {
        return Some(ModSubsystemKind::AppliancesAndCooking);
    }
    if c.contains("television") || c.contains("computer") || c.contains("doorbell") {
        return Some(ModSubsystemKind::ElectronicsAndMedia);
    }
    if c.contains("fridge")
        || c.contains("freezer")
        || c.contains("drawer")
        || c.contains("cabinet")
        || c.contains("crate")
        || c.contains("cooler")
        || c.contains("mailbox")
        || c.contains("postbox")
        || c.contains("storage")
        || c.contains("recycle")
        || c.contains("loot")
    {
        return Some(ModSubsystemKind::Storage);
    }
    if c.contains("seat")
        || c.contains("bath")
        || c.contains("basin")
        || c.contains("sink")
        || c.contains("toilet")
        || c.contains("doormat")
        || c.contains("fluid")
    {
        return Some(ModSubsystemKind::SeatingAndComfort);
    }
    None
}

fn collect_dev_mod_block_ids(dev_mod_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let data_dir = dev_mod_dir.join("data");
    let Ok(ns_entries) = fs::read_dir(&data_dir) else {
        return out;
    };
    for ns_entry in ns_entries.flatten() {
        if !ns_entry.path().is_dir() {
            continue;
        }
        let ns = ns_entry.file_name().to_string_lossy().into_owned();
        let blocks_dir = ns_entry.path().join("horizon").join("block");
        let Ok(block_entries) = fs::read_dir(&blocks_dir) else {
            continue;
        };
        for file_entry in block_entries.flatten() {
            let path = file_entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                out.push(format!("{ns}:{stem}"));
            }
        }
    }
    out.sort();
    out
}

/// Analyzes an imported Java mod into clean Horizon porting subsystems, parses all real
/// cooking/processing recipes from its cached `.jar`, and persists
/// `.local/imported-mods/<mod_id>.subsystems.json`.
pub fn analyze_mod_subsystems(
    imported_mods_root: &Path,
    mod_id: &str,
) -> Result<ModSubsystemsPlan, String> {
    let clean_id = sanitize_mod_id(mod_id);
    let report_path = imported_mods_root.join(format!("{clean_id}.report.json"));
    let raw = fs::read_to_string(&report_path).map_err(|e| {
        format!(
            "Failed to read imported mod report {}: {e}",
            report_path.display()
        )
    })?;
    let report: JavaModImportReport = serde_json::from_str(&raw).map_err(|e| {
        format!(
            "Failed to parse imported mod report {}: {e}",
            report_path.display()
        )
    })?;

    let existing = load_subsystems_plan(imported_mods_root, &clean_id);
    let dev_mod_dir = imported_mods_root.join(&clean_id);
    let blocks = collect_dev_mod_block_ids(&dev_mod_dir);
    let jar_path = resolve_stored_path(imported_mods_root, &report.jar_cache_path);
    let (cooking_recipes, recipe_type_counts) = parse_custom_recipes_from_jar(&jar_path)?;
    let total_custom_recipes: usize = recipe_type_counts.values().sum();

    let wasm_dir = wasm_project_dir_for(imported_mods_root, &clean_id);
    let wasm_exists = wasm_dir.join("horizon-mod.toml").is_file();

    let mut subsystems = Vec::with_capacity(ModSubsystemKind::ALL.len());
    for kind in ModSubsystemKind::ALL {
        let matching_blocks: Vec<String> = blocks
            .iter()
            .filter(|id| {
                let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
                classify_block_subsystem(path) == Some(kind)
            })
            .cloned()
            .collect();

        let block_entity_classes: Vec<String> = report
            .logic_census
            .block_entity_classes
            .iter()
            .filter(|c| classify_class_subsystem(c) == Some(kind))
            .cloned()
            .collect();
        let screen_menu_classes: Vec<String> = report
            .logic_census
            .screen_menu_classes
            .iter()
            .filter(|c| classify_class_subsystem(c) == Some(kind))
            .cloned()
            .collect();
        let renderer_classes: Vec<String> = report
            .logic_census
            .renderer_classes
            .iter()
            .filter(|c| classify_class_subsystem(c) == Some(kind))
            .cloned()
            .collect();

        let recipe_count = match kind {
            ModSubsystemKind::AppliancesAndCooking => total_custom_recipes,
            _ => 0,
        };

        let (horizon_primitives, runtime_capabilities) = match kind {
            ModSubsystemKind::Storage => (
                vec![
                    "BlockEntityPart".to_owned(),
                    "ITEMS capability".to_owned(),
                    "MenuPart / WidgetScreen".to_owned(),
                ],
                vec![
                    "Live 9/18/27-slot persistent container overlay (Play Mode RMB / [F])".to_owned(),
                    "Real open/close door BlockState + mod audio".to_owned(),
                    "Per-world save at <world>/studio/mod_block_entities.json".to_owned(),
                ],
            ),
            ModSubsystemKind::LightingAndPower => (
                vec![
                    "ENERGY capability (ModEnergyBuffer)".to_owned(),
                    "BlockPart + state_light".to_owned(),
                    "ServerTickEvent power propagation".to_owned(),
                ],
                vec![
                    "Live Electricity Generator fuel gauge & 16-block power radius".to_owned(),
                    "Wall Lightswitch room-wide lamp/fan toggle (12-block radius)".to_owned(),
                    "Dynamic block light + particle feedback".to_owned(),
                ],
            ),
            ModSubsystemKind::AppliancesAndCooking => (
                vec![
                    "BlockEntityPart + ServerTickEvent".to_owned(),
                    "Custom recipe table from [[jar]]".to_owned(),
                    "ITEMS + ENERGY capabilities".to_owned(),
                ],
                vec![
                    format!(
                        "Live cooking timer with {} real JAR recipes (oven, microwave, toaster, frying pan, freezer)",
                        cooking_recipes.len()
                    ),
                    "Real sizzle/fan/pop sounds + smoke/flame particles".to_owned(),
                    "Collect cooked items directly into player inventory".to_owned(),
                ],
            ),
            ModSubsystemKind::SeatingAndComfort => (
                vec![
                    "BlockPart (use_without_item)".to_owned(),
                    "EntityPart / Seat pose controller".to_owned(),
                    "Passive collision bounce impulse".to_owned(),
                ],
                vec![
                    "Live furniture sitting (chairs, sofas, stools, benches, baths, toilets)"
                        .to_owned(),
                    "Passive trampoline bounce pad launch + boing audio".to_owned(),
                    "Sneak-tuck chairs & interactive water faucets".to_owned(),
                ],
            ),
            ModSubsystemKind::ElectronicsAndMedia => (
                vec![
                    "BlockPart + WidgetScreen".to_owned(),
                    "ENERGY capability consumer".to_owned(),
                    "SoundRegistry spatial playback".to_owned(),
                ],
                vec![
                    "Live Television power + multi-channel audio cycling".to_owned(),
                    "Retro Furniture OS Smart-Home Computer Terminal controlling nearby room devices"
                        .to_owned(),
                    "Doorbell chimes + Logic Graph custom event triggers".to_owned(),
                ],
            ),
        };

        let prior_status = existing
            .as_ref()
            .and_then(|p| p.subsystems.iter().find(|s| s.kind == kind))
            .map(|s| s.status);

        let status = match prior_status {
            Some(SubsystemPortStatus::WasmCompiled) => SubsystemPortStatus::WasmCompiled,
            Some(SubsystemPortStatus::WasmScaffolded) if wasm_exists => {
                SubsystemPortStatus::WasmScaffolded
            }
            _ => {
                if !matching_blocks.is_empty() || !block_entity_classes.is_empty() {
                    SubsystemPortStatus::StudioRuntimeActive
                } else {
                    SubsystemPortStatus::NotStarted
                }
            }
        };

        subsystems.push(ModSubsystemReport {
            kind,
            title: kind.title().to_owned(),
            status,
            block_count: matching_blocks.len(),
            sample_blocks: matching_blocks.into_iter().take(12).collect(),
            block_entity_classes,
            screen_menu_classes,
            renderer_classes,
            recipe_count,
            horizon_primitives,
            runtime_capabilities,
        });
    }

    let plan = ModSubsystemsPlan {
        mod_id: clean_id.clone(),
        name: report.name,
        version: report.version,
        loader: report.loader.label().to_owned(),
        jar_sha512: report.jar_sha512,
        total_blocks: report.blocks_registered,
        total_java_classes: report.logic_census.java_classes,
        total_custom_recipes,
        wasm_project_dir: wasm_exists.then(|| wasm_dir.to_string_lossy().into_owned()),
        subsystems,
        cooking_recipes,
        recipe_type_counts,
    };

    let out_path = subsystems_plan_path(imported_mods_root, &clean_id);
    let encoded = serde_json::to_vec_pretty(&plan)
        .map_err(|e| format!("Failed to serialize subsystems plan: {e}"))?;
    fs::write(&out_path, encoded)
        .map_err(|e| format!("Failed to write {}: {e}", out_path.display()))?;

    Ok(plan)
}

/// Scaffolds a cleanroom Horizon API `0.2` Rust/WASM companion mod crate under
/// `.local/imported-mods/<mod_id>-wasm/` with a validated `horizon-mod.toml`,
/// `Cargo.toml`, idiomatic `src/lib.rs` (`#[mod_api::horizon_mod]` + `#[mod_api::horizon_part]`),
/// and `PORTING_PLAN.md`.
///
/// Never copies copyrighted assets from the `.jar` — references the locally cached JAR
/// purely via `[[jar]]` sha512 metadata.
pub fn scaffold_wasm_mod_project(
    imported_mods_root: &Path,
    mod_id: &str,
    selected_subsystems: &[ModSubsystemKind],
    horizon_mod_api_path: &Path,
) -> Result<WasmScaffoldReport, String> {
    let mut plan = analyze_mod_subsystems(imported_mods_root, mod_id)?;
    let chosen: Vec<ModSubsystemKind> = if selected_subsystems.is_empty() {
        ModSubsystemKind::ALL.to_vec()
    } else {
        let unique: BTreeSet<ModSubsystemKind> = selected_subsystems.iter().copied().collect();
        unique.into_iter().collect()
    };

    let clean_id = sanitize_mod_id(&plan.mod_id);
    let wasm_mod_id = sanitize_mod_id(&format!("{clean_id}_wasm"));
    let project_dir = wasm_project_dir_for(imported_mods_root, &clean_id);
    let src_dir = project_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| {
        format!(
            "Failed to create WASM scaffold directory {}: {e}",
            src_dir.display()
        )
    })?;

    let mut files_written = Vec::new();

    // 1. Cargo.toml (standalone crate, matches vendor/horizon/docs/modding/examples/wasm-hello/Cargo.toml)
    let api_path_str = horizon_mod_api_path
        .to_string_lossy()
        .replace('\\', "/");
    let crate_name = wasm_mod_id.replace('_', "-");
    let cargo_toml = format!(
        "[package]\n\
         name = {crate_name}\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\
         publish = false\n\
         \n\
         [lib]\n\
         crate-type = [\"cdylib\", \"rlib\"]\n\
         \n\
         [dependencies]\n\
         horizon-mod-api = {{ path = {api_path} }}\n\
         \n\
         # Standalone Horizon API {api_ver} WASM companion mod (not a member of the workspace).\n\
         [workspace]\n",
        crate_name = escape_toml_string(&crate_name),
        api_path = escape_toml_string(&api_path_str),
        api_ver = HORIZON_API_VERSION,
    );
    let cargo_toml_path = project_dir.join("Cargo.toml");
    fs::write(&cargo_toml_path, cargo_toml.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", cargo_toml_path.display()))?;
    files_written.push(cargo_toml_path.clone());

    // 2. horizon-mod.toml (validated via horizon_mod_package::Package::read)
    let mut manifest = String::new();
    let _ = writeln!(manifest, "id = {}", escape_toml_string(&wasm_mod_id));
    let _ = writeln!(
        manifest,
        "name = {}",
        escape_toml_string(&format!("{} (Horizon WASM Port)", plan.name))
    );
    let _ = writeln!(manifest, "version = \"0.1.0\"");
    let _ = writeln!(
        manifest,
        "description = {}",
        escape_toml_string(&format!(
            "Cleanroom Horizon API {HORIZON_API_VERSION} Rust/WASM companion port for {} ({}).",
            plan.name, clean_id
        ))
    );
    let _ = writeln!(manifest, "authors = [\"MC Rust Studio Porting Assistant\"]");
    let _ = writeln!(manifest, "license = \"MIT\"");
    let _ = writeln!(manifest, "api = {}", escape_toml_string(HORIZON_API_VERSION));
    let _ = writeln!(manifest, "side = \"both\"");
    let _ = writeln!(manifest, "capabilities = [\"registries\"]");
    if plan.jar_sha512.len() == 128 {
        let _ = writeln!(manifest);
        let _ = writeln!(manifest, "[[jar]]");
        let _ = writeln!(manifest, "id = {}", escape_toml_string(&clean_id));
        let _ = writeln!(manifest, "version = {}", escape_toml_string(&plan.version));
        let _ = writeln!(manifest, "sha512 = {}", escape_toml_string(&plan.jar_sha512));
    }
    let manifest_path = project_dir.join("horizon-mod.toml");
    fs::write(&manifest_path, manifest.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", manifest_path.display()))?;
    files_written.push(manifest_path.clone());

    // 3. src/lib.rs (idiomatic Horizon API 0.2 Hooks + BlockPart stubs per subsystem)
    let lib_rs = build_wasm_lib_rs(&plan, &chosen);
    let lib_rs_path = src_dir.join("lib.rs");
    fs::write(&lib_rs_path, lib_rs.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", lib_rs_path.display()))?;
    files_written.push(lib_rs_path.clone());

    // 4. PORTING_PLAN.md
    let porting_md = build_porting_plan_md(&plan, &wasm_mod_id, &chosen);
    let plan_md_path = project_dir.join("PORTING_PLAN.md");
    fs::write(&plan_md_path, porting_md.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", plan_md_path.display()))?;
    files_written.push(plan_md_path.clone());

    // Validate manifest structure directly with horizon_mod_package::Manifest::parse!
    // (Compiled `mod.wasm` + `[wasm]` sha512 are stamped later by `cargo horizon-mod build --wasm`.)
    Manifest::parse(&manifest).map_err(|e| {
        format!(
            "Generated WASM scaffold horizon-mod.toml failed Horizon Manifest::parse validation: {e}"
        )
    })?;

    // Persist updated status in `.subsystems.json`
    plan.wasm_project_dir = Some(project_dir.to_string_lossy().into_owned());
    for sub in &mut plan.subsystems {
        if chosen.contains(&sub.kind) && sub.status != SubsystemPortStatus::WasmCompiled {
            sub.status = SubsystemPortStatus::WasmScaffolded;
        }
    }
    let plan_json_path = subsystems_plan_path(imported_mods_root, &clean_id);
    if let Ok(encoded) = serde_json::to_vec_pretty(&plan) {
        let _ = fs::write(&plan_json_path, encoded);
    }

    Ok(WasmScaffoldReport {
        mod_id: clean_id,
        wasm_mod_id,
        project_dir,
        manifest_path,
        cargo_toml_path,
        lib_rs_path,
        plan_md_path,
        subsystems: chosen,
        manifest_validated: true,
        files_written,
    })
}

fn build_wasm_lib_rs(plan: &ModSubsystemsPlan, chosen: &[ModSubsystemKind]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "//! Cleanroom Horizon API `{HORIZON_API_VERSION}` Rust/WASM companion port for `{}` ({}).",
        plan.mod_id, plan.name
    );
    let _ = writeln!(out, "//!");
    let _ = writeln!(
        out,
        "//! Generated by MC Rust Studio Fase 3 Porting Assistant."
    );
    let _ = writeln!(
        out,
        "//! Build to `mod.wasm` via `cargo horizon-mod build --wasm`."
    );
    let _ = writeln!(out, "#![forbid(unsafe_code)]\n");
    let _ = writeln!(
        out,
        "use mod_api::{{\n    AnalogOutputEvent, BlockPart, HasAnalogOutputEvent, Hooks, LevelHost, Registrar,\n    RegistrationContext, ServerHost, ServerTickEvent, ServerTickPhase,\n}};"
    );
    let _ = writeln!(out, "use std::sync::atomic::{{AtomicU64, Ordering}};\n");

    let _ = writeln!(out, "static SERVER_TICKS: AtomicU64 = AtomicU64::new(0);\n");

    let _ = writeln!(out, "#[derive(Default)]");
    let _ = writeln!(out, "pub struct PortedMod;\n");

    // Emit cleanroom BlockPart implementations per chosen subsystem
    if chosen.contains(&ModSubsystemKind::Storage) {
        out.push_str(
            concat!(
                "/// Subsystem 1: Storage & Containers (`ITEMS` capability + comparator fill output).\n",
                "struct StorageContainerPart;\n\n",
                "#[mod_api::horizon_part]\n",
                "impl BlockPart for StorageContainerPart {\n",
                "    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {\n",
                "        event.output = true;\n",
                "    }\n\n",
                "    fn analog_output(&self, _: &dyn LevelHost, event: &mut AnalogOutputEvent) {\n",
                "        // TODO: Compute comparator fill level from BlockEntity `ITEMS` inventory.\n",
                "        event.output = 1;\n",
                "    }\n",
                "}\n\n",
            ),
        );
    }

    if chosen.contains(&ModSubsystemKind::LightingAndPower) {
        out.push_str(
            concat!(
                "/// Subsystem 2: Electricity & Lighting (`ENERGY` capability + power grid propagation).\n",
                "struct PowerNodePart;\n\n",
                "#[mod_api::horizon_part]\n",
                "impl BlockPart for PowerNodePart {\n",
                "    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {\n",
                "        event.output = true;\n",
                "    }\n\n",
                "    fn analog_output(&self, _: &dyn LevelHost, event: &mut AnalogOutputEvent) {\n",
                "        // TODO: Expose `ENERGY` buffer ratio (0..=15) via `ModEnergyBuffer`.\n",
                "        event.output = 15;\n",
                "    }\n",
                "}\n\n",
            ),
        );
    }

    if chosen.contains(&ModSubsystemKind::AppliancesAndCooking) {
        let _ = writeln!(
            out,
            "/// Parsed custom cooking recipes extracted declaratively from the user's local JAR."
        );
        let _ = writeln!(
            out,
            "pub const COOKING_RECIPES: &[(&str, &str, &str, u32)] = &["
        );
        for rec in plan.cooking_recipes.iter().take(24) {
            let ing = rec.ingredients.first().map(String::as_str).unwrap_or("");
            let _ = writeln!(
                out,
                "    ({}, {}, {}, {}),",
                escape_toml_string(&rec.appliance_kind),
                escape_toml_string(ing),
                escape_toml_string(&rec.result),
                rec.time_ticks
            );
        }
        let _ = writeln!(out, "];\n");
        out.push_str(
            concat!(
                "/// Subsystem 3: Kitchen Appliances & Cooking (`BlockEntityPart` + `ServerTickEvent`).\n",
                "struct AppliancePart;\n\n",
                "#[mod_api::horizon_part]\n",
                "impl BlockPart for AppliancePart {\n",
                "    fn has_analog_output(&self, _: &dyn LevelHost, event: &mut HasAnalogOutputEvent) {\n",
                "        event.output = true;\n",
                "    }\n\n",
                "    fn analog_output(&self, _: &dyn LevelHost, event: &mut AnalogOutputEvent) {\n",
                "        event.output = 7;\n",
                "    }\n",
                "}\n\n",
            ),
        );
    }

    let _ = writeln!(out, "#[mod_api::horizon_mod]");
    let _ = writeln!(out, "impl Hooks for PortedMod {{");
    let _ = writeln!(
        out,
        "    fn register(&self, registrar: &mut dyn Registrar, _cx: &RegistrationContext) {{"
    );

    for sub in &plan.subsystems {
        if !chosen.contains(&sub.kind) {
            continue;
        }
        let part_expr = match sub.kind {
            ModSubsystemKind::Storage => Some("StorageContainerPart"),
            ModSubsystemKind::LightingAndPower => Some("PowerNodePart"),
            ModSubsystemKind::AppliancesAndCooking => Some("AppliancePart"),
            ModSubsystemKind::SeatingAndComfort | ModSubsystemKind::ElectronicsAndMedia => None,
        };
        if let Some(part) = part_expr {
            for sample_block in sub.sample_blocks.iter().take(4) {
                let _ = writeln!(
                    out,
                    "        let key = registrar.block_key({});",
                    escape_toml_string(sample_block)
                );
                let _ = writeln!(out, "        registrar.block_part(key, {part});");
            }
        }
    }

    let _ = writeln!(out, "    }}\n");
    out.push_str(
        concat!(
            "    fn server_tick(&self, _host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {\n",
            "        if !matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {\n",
            "            return;\n",
            "        }\n",
            "        let _ticks = SERVER_TICKS.fetch_add(1, Ordering::Relaxed) + 1;\n",
            "        // TODO: Tick active power networks and cooking appliances here.\n",
            "    }\n",
            "}\n",
        ),
    );
    out
}

fn build_porting_plan_md(
    plan: &ModSubsystemsPlan,
    wasm_mod_id: &str,
    chosen: &[ModSubsystemKind],
) -> String {
    let mut md = String::new();
    let _ = writeln!(
        md,
        "# {} — Horizon API `{HORIZON_API_VERSION}` WASM Porting Plan\n",
        plan.name
    );
    let _ = writeln!(md, "- **Source Mod ID:** `{}` v{} ({})", plan.mod_id, plan.version, plan.loader);
    let _ = writeln!(md, "- **WASM Companion ID:** `{wasm_mod_id}`");
    let _ = writeln!(
        md,
        "- **Asset Mount:** Passive `[[jar]]` SHA-512 `{}` (zero redistributed assets)",
        &plan.jar_sha512[..plan.jar_sha512.len().min(16)]
    );
    let _ = writeln!(
        md,
        "- **Inventory:** {} registered blocks · {} Java classes audited · {} custom recipes\n",
        plan.total_blocks, plan.total_java_classes, plan.total_custom_recipes
    );

    let _ = writeln!(md, "## Selected Subsystems\n");
    for sub in &plan.subsystems {
        if !chosen.contains(&sub.kind) {
            continue;
        }
        let _ = writeln!(md, "### {} (`{}`)", sub.title, sub.kind.id());
        let _ = writeln!(
            md,
            "- Blocks: **{}** | BlockEntities: **{}** | Screens/Menus: **{}** | Renderers: **{}** | Recipes: **{}**",
            sub.block_count,
            sub.block_entity_classes.len(),
            sub.screen_menu_classes.len(),
            sub.renderer_classes.len(),
            sub.recipe_count
        );
        let _ = writeln!(
            md,
            "- Horizon API Primitives: {}",
            sub.horizon_primitives.join(", ")
        );
        if !sub.sample_blocks.is_empty() {
            let _ = writeln!(
                md,
                "- Sample Blocks: `{}`",
                sub.sample_blocks.iter().take(6).cloned().collect::<Vec<_>>().join("`, `")
            );
        }
        let _ = writeln!(md);
    }

    let _ = writeln!(md, "## Build & Run\n");
    let _ = writeln!(
        md,
        "```sh\n\
         # Compile to portable mod.wasm (requires wasm32-unknown-unknown + cargo-horizon-mod)\n\
         cargo horizon-mod build --wasm\n\
         ```\n"
    );
    md
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::java_import::{JavaModAssetCensus, JavaModLoader, JavaModLogicCensus};
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mc_rust_studio_subsystems_{label}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn analyzes_subsystems_parses_jar_recipes_and_scaffolds_valid_wasm_crate() {
        let root = make_temp_dir("scaffold");
        let imported_root = root.join(".local").join("imported-mods");
        let jars_dir = root.join(".local").join("horizon-home").join("jars");
        let dev_mod_blocks = imported_root
            .join("demo_furn")
            .join("data")
            .join("demo_furn")
            .join("horizon")
            .join("block");
        fs::create_dir_all(&dev_mod_blocks).unwrap();
        fs::create_dir_all(&jars_dir).unwrap();

        // Create sample block declarations
        for name in [
            "oak_drawer",
            "light_fridge",
            "light_electricity_generator",
            "white_lamp",
            "light_stove",
            "light_toaster",
            "oak_chair",
            "television",
            "computer",
        ] {
            fs::write(dev_mod_blocks.join(format!("{name}.json")), b"{}").unwrap();
        }

        // Create synthetic JAR with custom cooking recipes
        let sha = "a".repeat(128);
        let jar_path = jars_dir.join(format!("{sha}.jar"));
        {
            let f = File::create(&jar_path).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            zw.start_file("data/demo_furn/recipe/baking/baked_potato.json", opts)
                .unwrap();
            zw.write_all(
                br#"{"type":"demo_furn:oven_baking","ingredient":"minecraft:potato","result":{"id":"minecraft:baked_potato"},"time":200}"#,
            )
            .unwrap();
            zw.start_file("data/demo_furn/recipe/toasting/toast.json", opts)
                .unwrap();
            zw.write_all(
                br#"{"type":"demo_furn:toaster_heating","ingredient":"minecraft:bread","result":{"id":"demo_furn:toast"},"time":160}"#,
            )
            .unwrap();
            zw.start_file("data/demo_furn/recipe/constructing/chair.json", opts)
                .unwrap();
            zw.write_all(
                br#"{"type":"demo_furn:workbench_constructing","materials":[{"count":2,"ingredient":"minecraft:oak_planks"}],"result":{"id":"demo_furn:oak_chair"}}"#,
            )
            .unwrap();
            zw.finish().unwrap();
        }

        // Write synthetic import report
        let report = JavaModImportReport {
            mod_id: "demo_furn".to_owned(),
            original_id: "demo_furn".to_owned(),
            name: "Demo Furniture".to_owned(),
            version: "1.0.0".to_owned(),
            license: "MIT".to_owned(),
            authors: vec!["Studio".to_owned()],
            description: "Synthetic test furniture mod".to_owned(),
            homepage: None,
            issues: None,
            loader: JavaModLoader::Fabric,
            jar_sha512: sha,
            source_filename: "demo_furn.jar".to_owned(),
            namespaces: vec!["demo_furn".to_owned()],
            dev_mod_dir: PathBuf::from(".local/imported-mods/demo_furn"),
            jar_cache_path: PathBuf::from(format!(".local/horizon-home/jars/{}.jar", "a".repeat(128))),
            blocks_registered: 9,
            blocks_skipped: 0,
            total_block_states: 24,
            custom_state_properties_count: 6,
            shapes_extracted: 9,
            lit_blocks: 3,
            standalone_items_registered: 2,
            item_shims_generated: 0,
            custom_recipes_gated: 3,
            open_models_adapted: 0,
            asset_census: JavaModAssetCensus::default(),
            logic_census: JavaModLogicCensus {
                java_classes: 25,
                mixin_configs: vec![],
                access_wideners: vec![],
                block_entity_classes: vec![
                    "FridgeBlockEntity".to_owned(),
                    "ElectricityGeneratorBlockEntity".to_owned(),
                    "StoveBlockEntity".to_owned(),
                    "ComputerBlockEntity".to_owned(),
                ],
                renderer_classes: vec!["SeatRenderer".to_owned()],
                screen_menu_classes: vec!["StoveScreen".to_owned()],
                entity_classes: vec![],
                custom_recipe_types: vec![
                    "demo_furn:oven_baking".to_owned(),
                    "demo_furn:toaster_heating".to_owned(),
                    "demo_furn:workbench_constructing".to_owned(),
                ],
                depends: vec![],
            },
            warnings: vec![],
            sample_blocks: vec![],
        };
        fs::write(
            imported_root.join("demo_furn.report.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();

        let plan = analyze_mod_subsystems(&imported_root, "demo_furn").unwrap();
        assert_eq!(plan.subsystems.len(), 5);
        assert_eq!(plan.total_custom_recipes, 3);
        assert_eq!(plan.cooking_recipes.len(), 2);
        assert!(plan.cooking_recipes.iter().any(|r| r.appliance_kind == "stove"));
        assert!(plan.cooking_recipes.iter().any(|r| r.appliance_kind == "toaster"));

        let scaffold = scaffold_wasm_mod_project(
            &imported_root,
            "demo_furn",
            &[
                ModSubsystemKind::Storage,
                ModSubsystemKind::LightingAndPower,
                ModSubsystemKind::AppliancesAndCooking,
            ],
            Path::new("vendor/horizon/crates/horizon-mod-api"),
        )
        .unwrap();
        assert!(scaffold.manifest_validated);
        assert!(scaffold.cargo_toml_path.is_file());
        assert!(scaffold.lib_rs_path.is_file());
        assert!(scaffold.plan_md_path.is_file());

        let reloaded = load_subsystems_plan(&imported_root, "demo_furn").unwrap();
        let storage = reloaded
            .subsystems
            .iter()
            .find(|s| s.kind == ModSubsystemKind::Storage)
            .unwrap();
        assert_eq!(storage.status, SubsystemPortStatus::WasmScaffolded);

        // Verify persistent ModWorldEntityStore round-trip
        let mut store = ModWorldEntityStore::default();
        store.get_or_create_container(1, 64, 2, "demo_furn:light_fridge");
        store.get_or_create_generator(3, 64, 2, "demo_furn:light_electricity_generator", true);
        store.get_or_create_appliance(5, 64, 2, "demo_furn:light_stove");
        let store_path = root.join("world").join("studio").join("mod_block_entities.json");
        store.save_to_file(&store_path).unwrap();
        let loaded_store = ModWorldEntityStore::load_from_file(&store_path);
        assert_eq!(loaded_store.containers.len(), 1);
        assert_eq!(loaded_store.generators.len(), 1);
        assert_eq!(loaded_store.appliances.len(), 1);

        let _ = fs::remove_dir_all(&root);
    }
}
