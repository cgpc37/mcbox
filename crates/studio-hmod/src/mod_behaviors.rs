//! Universal data-driven Tier-2A block interactivity engine for imported Java mods.
//!
//! Persists human- and AI-editable behavior rules at `.local/imported-mods/<mod_id>.behaviors.json`
//! and automatically synthesizes sensible defaults from each imported mod's synthesized Horizon
//! block declarations (`state_properties`) and its own `sounds.json` (read directly from the
//! local `[[jar]]` cache, never redistributing assets).

use crate::java_import::ImportedModRecord;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// Executable interaction action bound to matching mod blocks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModBlockAction {
    /// Toggles a boolean BlockState property (`open`, `powered`, `lit`, `enabled`, `tucked`).
    ToggleProperty { property: String },
    /// Cycles an enum BlockState property through `values` (wrapping around).
    CycleProperty {
        property: String,
        values: Vec<String>,
    },
    /// Seats the player at `(cell.x + 0.5, cell.y + seat_y_offset, cell.z + 0.5)`.
    Seat { seat_y_offset: f32 },
    /// Launches the player upward when stepping/landing on the block (trampolines, bounce pads).
    BouncePad { bounce_velocity: f32 },
    /// Plays the configured 3D sound + optional particle burst without mutating block state.
    PlaySoundEffect,
    /// Dispatches a `LogicEvent::Custom` event into Studio's Node Graph & Rhai runtime.
    TriggerLogicEvent { event_name: String },
}

/// One data-driven interaction rule inside a [`ModBehaviorPack`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModBlockBehaviorRule {
    /// Stable unique identifier inside the pack (e.g. `"toggle_open_drawer"`).
    pub id: String,
    /// Human-readable label shown in HUD prompts and UI.
    pub label: String,
    /// Exact namespaced block ID (`"refurbished_furniture:white_lamp"`) or `*`-wildcard pattern
    /// (`"refurbished_furniture:*_chair"`, `"refurbished_furniture:*_kitchen_drawer"`).
    pub block_pattern: String,
    /// When `true`, matches `Shift + Right-Click` / `Shift + [F]` instead of plain interaction.
    #[serde(default)]
    pub require_sneak: bool,
    /// Behavior executed when triggered.
    pub action: ModBlockAction,
    /// Optional 3D sound event played on activation (or when toggled to `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_on: Option<String>,
    /// Optional 3D sound event played when toggled back to `false` or on dismount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_off: Option<String>,
    /// Optional particle ID emitted at the block center (e.g. `"minecraft:note"`, `"minecraft:splash"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particle: Option<String>,
    /// Optional short HUD prompt shown while aiming at the block in Play Mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

/// Collection of Tier-2A interaction rules owned by one imported Java mod.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModBehaviorPack {
    pub mod_id: String,
    pub rules: Vec<ModBlockBehaviorRule>,
}

/// Result of mutating a BlockState string via [`apply_block_state_action`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockStateTransition {
    pub before: String,
    pub after: String,
    pub property: String,
    pub new_value: String,
    /// `true` when transitioning to `"true"` or advancing a cycle; `false` when transitioning to `"false"`.
    pub turned_on: bool,
}

/// Canonical on-disk location for a mod's editable behavior pack (`.local/imported-mods/<mod_id>.behaviors.json`).
pub fn behaviors_file_path(imported_mods_root: &Path, mod_id: &str) -> PathBuf {
    imported_mods_root.join(format!("{mod_id}.behaviors.json"))
}

/// Loads an existing `.behaviors.json` if present (and non-empty), or synthesizes and persists
/// sensible defaults from the mod's Horizon block definitions + cached `.jar` `sounds.json`.
pub fn load_or_synthesize_mod_behaviors(
    imported_mods_root: &Path,
    record: &ImportedModRecord,
) -> ModBehaviorPack {
    let path = behaviors_file_path(imported_mods_root, &record.mod_id);
    if let Ok(bytes) = fs::read(&path)
        && let Ok(pack) = serde_json::from_slice::<ModBehaviorPack>(&bytes)
        && !pack.rules.is_empty()
    {
        return pack;
    }
    let resolved_dev_dir = if record.dev_mod_dir.is_dir() {
        record.dev_mod_dir.clone()
    } else {
        imported_mods_root.join(&record.mod_id)
    };
    let resolved_jar_path = if record.jar_cache_path.is_file() {
        record.jar_cache_path.clone()
    } else if let (Some(local_dir), Some(file_name)) = (
        imported_mods_root.parent(),
        record.jar_cache_path.file_name(),
    ) {
        local_dir.join("horizon-home").join("jars").join(file_name)
    } else {
        record.jar_cache_path.clone()
    };
    let pack = synthesize_default_behaviors_for_dev_mod(
        &record.mod_id,
        &resolved_dev_dir,
        &resolved_jar_path,
    );
    let _ = save_mod_behaviors(imported_mods_root, &pack);
    pack
}

/// Saves `pack` cleanly to `.local/imported-mods/<mod_id>.behaviors.json`.
pub fn save_mod_behaviors(
    imported_mods_root: &Path,
    pack: &ModBehaviorPack,
) -> Result<PathBuf, String> {
    fs::create_dir_all(imported_mods_root).map_err(|e| {
        format!(
            "Failed to create imported-mods directory {}: {e}",
            imported_mods_root.display()
        )
    })?;
    let path = behaviors_file_path(imported_mods_root, &pack.mod_id);
    let bytes = serde_json::to_vec_pretty(pack)
        .map_err(|e| format!("Failed to serialize behaviors for '{}': {e}", pack.mod_id))?;
    fs::write(&path, bytes)
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(path)
}

/// Inserts or replaces a rule by `rule.id`.
pub fn upsert_behavior_rule(pack: &mut ModBehaviorPack, rule: ModBlockBehaviorRule) {
    if let Some(existing) = pack.rules.iter_mut().find(|r| r.id == rule.id) {
        *existing = rule;
    } else {
        pack.rules.push(rule);
    }
}

/// Removes a rule by `rule_id`; returns `true` if a rule was removed.
pub fn remove_behavior_rule(pack: &mut ModBehaviorPack, rule_id: &str) -> bool {
    let before = pack.rules.len();
    pack.rules.retain(|r| r.id != rule_id);
    pack.rules.len() != before
}

/// Strips any `[k=v,...]` suffix from a BlockState string to obtain the bare block ID.
pub fn bare_block_id(block_state: &str) -> &str {
    block_state.split('[').next().unwrap_or(block_state).trim()
}

/// Matches a block ID (with or without `[props]`) against a glob pattern supporting `*` wildcards.
pub fn matches_block_pattern(pattern: &str, block_state: &str) -> bool {
    let pat = pattern.trim();
    let id = bare_block_id(block_state);
    if pat.is_empty() || id.is_empty() {
        return false;
    }
    if !pat.contains('*') {
        return pat == id;
    }
    wildcard_match(pat.as_bytes(), id.as_bytes())
}

fn wildcard_match(pat: &[u8], text: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);
    while ti < text.len() {
        if pi < pat.len() && pat[pi] == text[ti] {
            pi += 1;
            ti += 1;
        } else if pi < pat.len() && pat[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

/// Higher score wins: exact matches beat wildcard patterns, and longer literal characters win ties.
fn pattern_specificity(pattern: &str) -> (u8, usize) {
    let exact = u8::from(!pattern.contains('*'));
    let literals = pattern.bytes().filter(|&b| b != b'*').count();
    (exact, literals)
}

/// Resolves the highest-specificity interactive rule for `block_state` matching `sneaking`
/// (excluding passive step-on `BouncePad` rules).
///
/// For `ToggleProperty` / `CycleProperty` rules, only rules whose target property actually exists
/// on `block_state` are selected, preventing false matches on blocks without that property.
pub fn find_interaction_rule<'a>(
    packs: &'a [ModBehaviorPack],
    block_state: &str,
    sneaking: bool,
) -> Option<&'a ModBlockBehaviorRule> {
    let props = parse_state_properties(block_state);
    let mut best: Option<((u8, usize), &'a ModBlockBehaviorRule)> = None;

    for pack in packs {
        for rule in &pack.rules {
            if matches!(rule.action, ModBlockAction::BouncePad { .. }) {
                continue;
            }
            if rule.require_sneak != sneaking {
                continue;
            }
            if !matches_block_pattern(&rule.block_pattern, block_state) {
                continue;
            }
            match &rule.action {
                ModBlockAction::ToggleProperty { property }
                | ModBlockAction::CycleProperty { property, .. }
                    if !props.contains_key(property) =>
                {
                    continue;
                }
                _ => {}
            }
            let score = pattern_specificity(&rule.block_pattern);
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, rule));
            }
        }
    }

    best.map(|(_, rule)| rule)
}

/// Resolves the highest-specificity passive `BouncePad` rule for a block under the player's feet.
pub fn find_bounce_rule<'a>(
    packs: &'a [ModBehaviorPack],
    block_state: &str,
) -> Option<&'a ModBlockBehaviorRule> {
    let mut best: Option<((u8, usize), &'a ModBlockBehaviorRule)> = None;
    for pack in packs {
        for rule in &pack.rules {
            if !matches!(rule.action, ModBlockAction::BouncePad { .. }) {
                continue;
            }
            if !matches_block_pattern(&rule.block_pattern, block_state) {
                continue;
            }
            let score = pattern_specificity(&rule.block_pattern);
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, rule));
            }
        }
    }
    best.map(|(_, rule)| rule)
}

/// Parses `"ns:block[a=1,b=2]"` into `(block_id, BTreeMap<key, value>)`.
pub fn parse_block_state_string(block_state: &str) -> (String, BTreeMap<String, String>) {
    let trimmed = block_state.trim();
    let Some((id, rest)) = trimmed.split_once('[') else {
        return (trimmed.to_owned(), BTreeMap::new());
    };
    let inner = rest.strip_suffix(']').unwrap_or(rest);
    let mut props = BTreeMap::new();
    for pair in inner.split(',').filter(|p| !p.trim().is_empty()) {
        if let Some((k, v)) = pair.split_once('=') {
            props.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    (id.trim().to_owned(), props)
}

fn parse_state_properties(block_state: &str) -> BTreeMap<String, String> {
    parse_block_state_string(block_state).1
}

/// Formats `(block_id, props)` back into canonical Minecraft BlockState syntax.
pub fn format_block_state_string(block_id: &str, props: &BTreeMap<String, String>) -> String {
    if props.is_empty() {
        return block_id.to_owned();
    }
    let mut out = String::with_capacity(block_id.len() + props.len() * 14 + 2);
    out.push_str(block_id);
    out.push('[');
    for (idx, (k, v)) in props.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(k);
        out.push('=');
        out.push_str(v);
    }
    out.push(']');
    out
}

/// Applies a state-mutating [`ModBlockAction`] (`ToggleProperty` or `CycleProperty`) to
/// `current_state`, preserving every other property verbatim.
pub fn apply_block_state_action(
    current_state: &str,
    action: &ModBlockAction,
) -> Option<BlockStateTransition> {
    let (block_id, mut props) = parse_block_state_string(current_state);
    match action {
        ModBlockAction::ToggleProperty { property } => {
            let cur = props.get(property)?.as_str();
            let (next, turned_on) = match cur {
                "false" => ("true".to_owned(), true),
                "true" => ("false".to_owned(), false),
                _ => return None,
            };
            props.insert(property.clone(), next.clone());
            Some(BlockStateTransition {
                before: current_state.to_owned(),
                after: format_block_state_string(&block_id, &props),
                property: property.clone(),
                new_value: next,
                turned_on,
            })
        }
        ModBlockAction::CycleProperty { property, values } => {
            if values.len() < 2 {
                return None;
            }
            let cur = props.get(property)?.as_str();
            let next_idx = values
                .iter()
                .position(|v| v == cur)
                .map_or(0, |i| (i + 1) % values.len());
            let next = values[next_idx].clone();
            props.insert(property.clone(), next.clone());
            Some(BlockStateTransition {
                before: current_state.to_owned(),
                after: format_block_state_string(&block_id, &props),
                property: property.clone(),
                new_value: next,
                turned_on: true,
            })
        }
        _ => None,
    }
}

/// Synthesizes clean, ready-to-use Tier-2A interaction rules by inspecting a dev-mod's
/// generated `data/<ns>/horizon/block/*.json` declarations and its cached `.jar`'s `sounds.json`.
pub fn synthesize_default_behaviors_for_dev_mod(
    mod_id: &str,
    dev_mod_dir: &Path,
    jar_cache_path: &Path,
) -> ModBehaviorPack {
    let mut blocks: Vec<(String, String, BTreeMap<String, Vec<String>>)> = Vec::new();
    let mut namespaces: BTreeSet<String> = BTreeSet::new();

    let data_dir = dev_mod_dir.join("data");
    if let Ok(ns_entries) = fs::read_dir(&data_dir) {
        for ns_entry in ns_entries.flatten() {
            let ns_path = ns_entry.path();
            if !ns_path.is_dir() {
                continue;
            }
            let Some(ns) = ns_path.file_name().and_then(|s| s.to_str()).map(str::to_owned) else {
                continue;
            };
            let block_dir = ns_path.join("horizon").join("block");
            let Ok(block_files) = fs::read_dir(&block_dir) else {
                continue;
            };
            namespaces.insert(ns.clone());
            for bf in block_files.flatten() {
                let path = bf.path();
                if path.extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
                    continue;
                };
                let Ok(bytes) = fs::read(&path) else {
                    continue;
                };
                let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                    continue;
                };
                let mut prop_map: BTreeMap<String, Vec<String>> = BTreeMap::new();
                if let Some(sp) = json.get("state_properties").and_then(|v| v.as_object()) {
                    for (k, v) in sp {
                        let kind = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
                        if kind == "boolean" {
                            prop_map.insert(k.clone(), vec!["false".into(), "true".into()]);
                        } else if kind == "enum"
                            && let Some(arr) = v.get("values").and_then(|a| a.as_array())
                        {
                            let vals: Vec<String> = arr
                                .iter()
                                .filter_map(|x| x.as_str().map(str::to_owned))
                                .collect();
                            prop_map.insert(k.clone(), vals);
                        }
                    }
                }
                blocks.push((ns.clone(), stem, prop_map));
            }
        }
    }

    let primary_ns = namespaces
        .iter()
        .next()
        .cloned()
        .unwrap_or_else(|| mod_id.to_owned());
    let sound_ids = read_mod_sound_ids(jar_cache_path, &primary_ns);

    let pick_sound = |needles: &[&str], fallback: &str| -> String {
        for needle in needles {
            if let Some(found) = sound_ids.iter().find(|id| id.contains(needle)) {
                return found.clone();
            }
        }
        fallback.to_owned()
    };

    let has_block = |pred: &dyn Fn(&str, &BTreeMap<String, Vec<String>>) -> bool| -> bool {
        blocks.iter().any(|(_, stem, props)| pred(stem, props))
    };

    let mut rules: Vec<ModBlockBehaviorRule> = Vec::new();

    // 1. Seating (Chairs, Sofas, Stools, Benches, Toilets, Baths)
    let seat_families: &[(&str, &str, &str, f32)] = &[
        ("seat_chair", "Sit on Chair", "*_chair", 0.48),
        ("seat_sofa", "Sit on Sofa", "*_sofa", 0.46),
        ("seat_stool", "Sit on Stool", "*_stool", 0.48),
        ("seat_bench", "Sit on Bench", "*_bench", 0.46),
        ("seat_toilet", "Sit on Toilet", "*_toilet", 0.40),
        ("seat_bath", "Relax in Bath", "*_bath", 0.35),
    ];
    for &(id, label, suffix, y_off) in seat_families {
        let key = suffix.trim_start_matches('*');
        if has_block(&|stem, _| stem.ends_with(key)) {
            let sound = pick_sound(
                &["chair.slide", "chair", "seat"],
                "minecraft:block.wool.step",
            );
            rules.push(ModBlockBehaviorRule {
                id: id.to_owned(),
                label: label.to_owned(),
                block_pattern: format!("{primary_ns}:{suffix}"),
                require_sneak: false,
                action: ModBlockAction::Seat {
                    seat_y_offset: y_off,
                },
                sound_on: Some(sound),
                sound_off: None,
                particle: None,
                prompt: Some(format!("[RMB / F] {label}")),
            });
        }
    }

    // 2. Sneak-tuck chairs (`tucked` boolean property)
    if has_block(&|stem, props| stem.ends_with("_chair") && props.contains_key("tucked")) {
        let slide = pick_sound(&["chair.slide", "chair"], "minecraft:block.wood.step");
        rules.push(ModBlockBehaviorRule {
            id: "sneak_tuck_chair".to_owned(),
            label: "Tuck / Untuck Chair".to_owned(),
            block_pattern: format!("{primary_ns}:*_chair"),
            require_sneak: true,
            action: ModBlockAction::ToggleProperty {
                property: "tucked".to_owned(),
            },
            sound_on: Some(slide.clone()),
            sound_off: Some(slide),
            particle: None,
            prompt: Some("[Shift + RMB / F] Tuck Chair".to_owned()),
        });
    }

    // 3. Sneak-cycle connected sofa shapes (`shape` enum property)
    if let Some((_, _, sofa_props)) = blocks
        .iter()
        .find(|(_, stem, props)| stem.ends_with("_sofa") && props.contains_key("shape"))
        && let Some(vals) = sofa_props.get("shape")
        && vals.len() >= 2
    {
        rules.push(ModBlockBehaviorRule {
            id: "sneak_cycle_sofa_shape".to_owned(),
            label: "Cycle Sofa Shape".to_owned(),
            block_pattern: format!("{primary_ns}:*_sofa"),
            require_sneak: true,
            action: ModBlockAction::CycleProperty {
                property: "shape".to_owned(),
                values: vals.clone(),
            },
            sound_on: Some("minecraft:block.wool.place".to_owned()),
            sound_off: None,
            particle: None,
            prompt: Some("[Shift + RMB / F] Cycle Sofa Shape".to_owned()),
        });
    }

    // 4. Openable storage & appliances (`open` boolean property), grouped by sound family
    let open_families: &[(&str, &str, &str, &[&str], &[&str])] = &[
        (
            "toggle_kitchen_drawer",
            "Open / Close Kitchen Drawer",
            "*_kitchen_drawer",
            &["kitchen_drawer.open", "drawer.open"],
            &["kitchen_drawer.close", "drawer.close"],
        ),
        (
            "toggle_drawer",
            "Open / Close Drawer",
            "*_drawer",
            &["drawer.open"],
            &["drawer.close"],
        ),
        (
            "toggle_fridge",
            "Open / Close Fridge",
            "*_fridge",
            &["fridge.open"],
            &["fridge.close"],
        ),
        (
            "toggle_freezer",
            "Open / Close Freezer",
            "*_freezer",
            &["freezer.open", "fridge.open"],
            &["freezer.close", "fridge.close"],
        ),
        (
            "toggle_cooler",
            "Open / Close Cooler",
            "*_cooler",
            &["cooler.open"],
            &["cooler.close"],
        ),
        (
            "toggle_stove",
            "Open / Close Stove",
            "*_stove",
            &["stove.open"],
            &["stove.close"],
        ),
        (
            "toggle_microwave",
            "Open / Close Microwave",
            "*microwave*",
            &["microwave.open"],
            &["microwave.close"],
        ),
        (
            "toggle_cabinet",
            "Open / Close Cabinet",
            "*_cabinet*",
            &["cabinet.open"],
            &["cabinet.close"],
        ),
        (
            "toggle_crate",
            "Open / Close Crate",
            "*_crate",
            &["cabinet.open"],
            &["cabinet.close"],
        ),
    ];
    for &(id, label, pattern_suffix, on_needles, off_needles) in open_families {
        let full_pat = format!("{primary_ns}:{pattern_suffix}");
        if blocks
            .iter()
            .any(|(ns, stem, props)| {
                props.contains_key("open") && matches_block_pattern(&full_pat, &format!("{ns}:{stem}"))
            })
        {
            rules.push(ModBlockBehaviorRule {
                id: id.to_owned(),
                label: label.to_owned(),
                block_pattern: full_pat,
                require_sneak: false,
                action: ModBlockAction::ToggleProperty {
                    property: "open".to_owned(),
                },
                sound_on: Some(pick_sound(on_needles, "minecraft:block.barrel.open")),
                sound_off: Some(pick_sound(off_needles, "minecraft:block.barrel.close")),
                particle: None,
                prompt: Some(format!("[RMB / F] {label}")),
            });
        }
    }
    // Generic fallback for any other block with `open` boolean property
    if has_block(&|_, props| props.contains_key("open")) {
        rules.push(ModBlockBehaviorRule {
            id: "toggle_open_generic".to_owned(),
            label: "Open / Close".to_owned(),
            block_pattern: format!("{primary_ns}:*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "open".to_owned(),
            },
            sound_on: Some(pick_sound(&["cabinet.open"], "minecraft:block.barrel.open")),
            sound_off: Some(pick_sound(&["cabinet.close"], "minecraft:block.barrel.close")),
            particle: None,
            prompt: Some("[RMB / F] Open / Close".to_owned()),
        });
    }

    // 5. Powered / Lit lamps, TVs, computers, ceiling fans, switches, and glowing blocks
    let switch_sound = pick_sound(
        &["lightswitch.flick", "switch", "click"],
        "minecraft:block.lever.click",
    );
    if has_block(&|stem, props| stem.contains("television") && props.contains_key("powered")) {
        let tv_sound = pick_sound(
            &[
                "television.channel.villager_news",
                "television.channel.retro_song",
                "television.channel",
            ],
            &switch_sound,
        );
        rules.push(ModBlockBehaviorRule {
            id: "toggle_television".to_owned(),
            label: "Toggle Television".to_owned(),
            block_pattern: format!("{primary_ns}:*television*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "powered".to_owned(),
            },
            sound_on: Some(tv_sound),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Television".to_owned()),
        });
    }
    if has_block(&|stem, props| stem.contains("ceiling_fan") && props.contains_key("powered")) {
        let fan_sound = pick_sound(&["ceiling_fan.spin"], &switch_sound);
        rules.push(ModBlockBehaviorRule {
            id: "toggle_ceiling_fan".to_owned(),
            label: "Toggle Ceiling Fan".to_owned(),
            block_pattern: format!("{primary_ns}:*ceiling_fan*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "powered".to_owned(),
            },
            sound_on: Some(fan_sound),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Ceiling Fan".to_owned()),
        });
    }
    if has_block(&|stem, props| stem.contains("computer") && props.contains_key("powered")) {
        let pc_sound = pick_sound(&["retro_click", "lightswitch.flick"], &switch_sound);
        rules.push(ModBlockBehaviorRule {
            id: "toggle_computer".to_owned(),
            label: "Toggle Computer".to_owned(),
            block_pattern: format!("{primary_ns}:*computer*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "powered".to_owned(),
            },
            sound_on: Some(pc_sound),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Computer".to_owned()),
        });
    }
    if has_block(&|stem, props| {
        (stem.contains("lamp") || stem.contains("light")) && props.contains_key("powered")
    }) {
        rules.push(ModBlockBehaviorRule {
            id: "toggle_powered_lamp".to_owned(),
            label: "Toggle Light".to_owned(),
            block_pattern: format!("{primary_ns}:*lamp*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "powered".to_owned(),
            },
            sound_on: Some(switch_sound.clone()),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Lamp".to_owned()),
        });
        rules.push(ModBlockBehaviorRule {
            id: "toggle_powered_light".to_owned(),
            label: "Toggle Light".to_owned(),
            block_pattern: format!("{primary_ns}:*light*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "powered".to_owned(),
            },
            sound_on: Some(switch_sound.clone()),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Light".to_owned()),
        });
    }
    if has_block(&|_, props| props.contains_key("lit")) {
        rules.push(ModBlockBehaviorRule {
            id: "toggle_lit_generic".to_owned(),
            label: "Toggle Lit".to_owned(),
            block_pattern: format!("{primary_ns}:*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "lit".to_owned(),
            },
            sound_on: Some(switch_sound.clone()),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Light".to_owned()),
        });
    }
    if has_block(&|_, props| props.contains_key("enabled")) {
        rules.push(ModBlockBehaviorRule {
            id: "toggle_enabled_generic".to_owned(),
            label: "Toggle Power".to_owned(),
            block_pattern: format!("{primary_ns}:*"),
            require_sneak: false,
            action: ModBlockAction::ToggleProperty {
                property: "enabled".to_owned(),
            },
            sound_on: Some(switch_sound.clone()),
            sound_off: Some(switch_sound.clone()),
            particle: None,
            prompt: Some("[RMB / F] Toggle Device".to_owned()),
        });
    }

    // 6. Bounce pads (Trampolines)
    if has_block(&|stem, _| stem.contains("trampoline")) {
        let bounce_sound = pick_sound(
            &["trampoline.bounce", "bounce"],
            "minecraft:block.slime_block.fall",
        );
        rules.push(ModBlockBehaviorRule {
            id: "bounce_trampoline".to_owned(),
            label: "Bounce on Trampoline".to_owned(),
            block_pattern: format!("{primary_ns}:*trampoline*"),
            require_sneak: false,
            action: ModBlockAction::BouncePad {
                bounce_velocity: 0.88,
            },
            sound_on: Some(bounce_sound),
            sound_off: None,
            particle: Some("minecraft:cloud".to_owned()),
            prompt: Some("Step on Trampoline to Bounce".to_owned()),
        });
    }

    // 7. Sound + particle utilities (Doorbells, Sinks, Basins, Frying Pans, Toasters)
    if has_block(&|stem, _| stem.contains("doorbell")) {
        let chime = pick_sound(&["doorbell.chime", "doorbell"], "minecraft:block.bell.use");
        rules.push(ModBlockBehaviorRule {
            id: "ring_doorbell".to_owned(),
            label: "Ring Doorbell".to_owned(),
            block_pattern: format!("{primary_ns}:*doorbell*"),
            require_sneak: false,
            action: ModBlockAction::PlaySoundEffect,
            sound_on: Some(chime),
            sound_off: None,
            particle: Some("minecraft:note".to_owned()),
            prompt: Some("[RMB / F] Ring Doorbell".to_owned()),
        });
    }
    if has_block(&|stem, _| stem.contains("sink") || stem.contains("basin")) {
        let water_snd = pick_sound(&["kitchen_sink.fill", "sink"], "minecraft:item.bucket.empty");
        rules.push(ModBlockBehaviorRule {
            id: "use_sink".to_owned(),
            label: "Run Water".to_owned(),
            block_pattern: format!("{primary_ns}:*sink*"),
            require_sneak: false,
            action: ModBlockAction::PlaySoundEffect,
            sound_on: Some(water_snd.clone()),
            sound_off: None,
            particle: Some("minecraft:splash".to_owned()),
            prompt: Some("[RMB / F] Run Sink".to_owned()),
        });
        rules.push(ModBlockBehaviorRule {
            id: "use_basin".to_owned(),
            label: "Run Basin".to_owned(),
            block_pattern: format!("{primary_ns}:*basin*"),
            require_sneak: false,
            action: ModBlockAction::PlaySoundEffect,
            sound_on: Some(water_snd),
            sound_off: None,
            particle: Some("minecraft:splash".to_owned()),
            prompt: Some("[RMB / F] Run Basin".to_owned()),
        });
    }
    if has_block(&|stem, _| stem.contains("frying_pan")) {
        let sizzle = pick_sound(
            &["frying_pan.sizzling", "sizzl"],
            "minecraft:block.campfire.crackle",
        );
        rules.push(ModBlockBehaviorRule {
            id: "sizzle_frying_pan".to_owned(),
            label: "Sizzle Frying Pan".to_owned(),
            block_pattern: format!("{primary_ns}:*frying_pan*"),
            require_sneak: false,
            action: ModBlockAction::PlaySoundEffect,
            sound_on: Some(sizzle),
            sound_off: None,
            particle: Some("minecraft:smoke".to_owned()),
            prompt: Some("[RMB / F] Sizzle Pan".to_owned()),
        });
    }
    if has_block(&|stem, _| stem.contains("toaster")) {
        let pop = pick_sound(&["toaster.pop", "toaster.down"], &switch_sound);
        rules.push(ModBlockBehaviorRule {
            id: "use_toaster".to_owned(),
            label: "Pop Toaster".to_owned(),
            block_pattern: format!("{primary_ns}:*toaster*"),
            require_sneak: false,
            action: ModBlockAction::PlaySoundEffect,
            sound_on: Some(pop),
            sound_off: None,
            particle: Some("minecraft:smoke".to_owned()),
            prompt: Some("[RMB / F] Pop Toaster".to_owned()),
        });
    }

    ModBehaviorPack {
        mod_id: mod_id.to_owned(),
        rules,
    }
}

fn read_mod_sound_ids(jar_cache_path: &Path, namespace: &str) -> Vec<String> {
    let Ok(file) = fs::File::open(jar_cache_path) else {
        return Vec::new();
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return Vec::new();
    };
    let entry_path = format!("assets/{namespace}/sounds.json");
    let Ok(mut entry) = zip.by_name(&entry_path) else {
        return Vec::new();
    };
    let mut text = String::new();
    if entry.read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    json.as_object()
        .map(|obj| {
            let mut ids: Vec<String> = obj.keys().map(|k| format!("{namespace}:{k}")).collect();
            ids.sort();
            ids
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_matching_and_specificity_prefer_exact_rules() {
        assert!(matches_block_pattern(
            "refurbished_furniture:*_chair",
            "refurbished_furniture:oak_chair[facing=south,tucked=false]"
        ));
        assert!(!matches_block_pattern(
            "refurbished_furniture:*_chair",
            "refurbished_furniture:oak_table"
        ));

        let pack = ModBehaviorPack {
            mod_id: "refurbished_furniture".into(),
            rules: vec![
                ModBlockBehaviorRule {
                    id: "generic_lamp".into(),
                    label: "Toggle Lamp".into(),
                    block_pattern: "refurbished_furniture:*lamp*".into(),
                    require_sneak: false,
                    action: ModBlockAction::ToggleProperty {
                        property: "powered".into(),
                    },
                    sound_on: Some("refurbished_furniture:block.lightswitch.flick".into()),
                    sound_off: None,
                    particle: None,
                    prompt: None,
                },
                ModBlockBehaviorRule {
                    id: "secret_white_lamp".into(),
                    label: "Trigger Secret Door".into(),
                    block_pattern: "refurbished_furniture:white_lamp".into(),
                    require_sneak: false,
                    action: ModBlockAction::TriggerLogicEvent {
                        event_name: "secret_library_open".into(),
                    },
                    sound_on: None,
                    sound_off: None,
                    particle: None,
                    prompt: None,
                },
            ],
        };

        let packs = [pack];
        let exact = find_interaction_rule(
            &packs,
            "refurbished_furniture:white_lamp[powered=false]",
            false,
        )
        .unwrap();
        assert_eq!(exact.id, "secret_white_lamp");

        let wild = find_interaction_rule(
            &packs,
            "refurbished_furniture:red_lamp[powered=false]",
            false,
        )
        .unwrap();
        assert_eq!(wild.id, "generic_lamp");
    }

    #[test]
    fn toggle_and_cycle_preserve_other_blockstate_properties() {
        let toggled = apply_block_state_action(
            "refurbished_furniture:oak_kitchen_drawer[facing=south,open=false]",
            &ModBlockAction::ToggleProperty {
                property: "open".into(),
            },
        )
        .unwrap();
        assert_eq!(
            toggled.after,
            "refurbished_furniture:oak_kitchen_drawer[facing=south,open=true]"
        );
        assert!(toggled.turned_on);

        let toggled_back = apply_block_state_action(
            &toggled.after,
            &ModBlockAction::ToggleProperty {
                property: "open".into(),
            },
        )
        .unwrap();
        assert_eq!(
            toggled_back.after,
            "refurbished_furniture:oak_kitchen_drawer[facing=south,open=false]"
        );
        assert!(!toggled_back.turned_on);

        let cycled = apply_block_state_action(
            "refurbished_furniture:red_sofa[facing=south,shape=left]",
            &ModBlockAction::CycleProperty {
                property: "shape".into(),
                values: vec!["default".into(), "left".into(), "middle".into(), "right".into()],
            },
        )
        .unwrap();
        assert_eq!(
            cycled.after,
            "refurbished_furniture:red_sofa[facing=south,shape=middle]"
        );
    }
}
