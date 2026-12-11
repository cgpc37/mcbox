//! Legal, zero-download local Minecraft sound importer for MC Rust Studio.
//!
//! Strictly complies with Mojang asset boundaries:
//! - NEVER downloads Mojang assets from the internet.
//! - NEVER copies or packages Mojang assets into project files or standalone exports.
//! - ONLY reads verified SHA-1 sound objects from the user's own legally installed local
//!   Minecraft launcher directories (Official Launcher, Modrinth, Prism, ATLauncher, CurseForge,
//!   or an explicit folder) and stages them into Horizon's local `.local/prepared-26.3/` cache.

#![forbid(unsafe_code)]

use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

/// Progress or completion message sent from the background sound importer thread.
#[derive(Clone, Debug)]
pub enum McSoundImportUpdate {
    Progress {
        copied: usize,
        skipped: usize,
        total: usize,
        detail: String,
    },
    Finished {
        ok: bool,
        summary: String,
    },
}

/// Asynchronous handle tracking a running local legal Minecraft sound import job.
#[derive(Default)]
pub struct McSoundImporter {
    rx: Option<Receiver<McSoundImportUpdate>>,
    pub busy: bool,
    pub status: Option<String>,
}

impl McSoundImporter {
    /// Starts an asynchronous local import from the user's legal Minecraft launcher assets
    /// into `resources_dir` (typically `.local/prepared-26.3`).
    pub fn start(&mut self, resources_dir: PathBuf, custom_minecraft_dir: Option<PathBuf>) {
        if self.busy {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;
        self.status = Some("Scanning local legal Minecraft installations...".to_owned());

        let _ = std::thread::Builder::new()
            .name("studio-mc-sound-import".into())
            .spawn(move || {
                let res = import_local_mc_sounds(&resources_dir, custom_minecraft_dir.as_deref(), |copied, skipped, total, detail| {
                    let _ = tx.send(McSoundImportUpdate::Progress {
                        copied,
                        skipped,
                        total,
                        detail,
                    });
                });
                match res {
                    Ok((_count, summary)) => {
                        let _ = tx.send(McSoundImportUpdate::Finished {
                            ok: true,
                            summary,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(McSoundImportUpdate::Finished {
                            ok: false,
                            summary: err,
                        });
                    }
                }
            });
    }

    /// Polls background progress; returns `Some(ok)` when the import job finishes.
    pub fn poll(&mut self) -> Option<bool> {
        let rx = self.rx.as_ref()?;
        let mut finished = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                McSoundImportUpdate::Progress {
                    copied,
                    skipped,
                    total,
                    detail,
                } => {
                    self.status = Some(format!(
                        "{detail} ({} / {total}, {} new)",
                        copied + skipped,
                        copied
                    ));
                }
                McSoundImportUpdate::Finished { ok, summary } => {
                    self.busy = false;
                    self.status = Some(summary);
                    finished = Some(ok);
                }
            }
        }
        if finished.is_some() {
            self.rx = None;
        }
        finished
    }
}

#[derive(Clone, Debug)]
struct AssetIndexEntry {
    hash: String,
    size: u64,
}

fn is_sound_key(name: &str) -> bool {
    name == "minecraft/sounds.json"
        || (name.starts_with("minecraft/sounds/") && name.ends_with(".ogg"))
}

/// Discovers candidate local legal Minecraft `assets/` roots across common launchers on the machine.
pub fn discover_local_minecraft_asset_roots(custom_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut push_candidate = |p: PathBuf| {
        let assets_dir = if p.join("objects").is_dir() {
            p
        } else {
            p.join("assets")
        };
        if assets_dir.join("objects").is_dir() && !roots.iter().any(|r| r == &assets_dir) {
            roots.push(assets_dir);
        }
    };

    if let Some(dir) = custom_dir {
        push_candidate(dir.to_path_buf());
    }
    if let Ok(env_dir) = std::env::var("HORIZON_MINECRAFT_DIR")
        && !env_dir.trim().is_empty()
    {
        push_candidate(PathBuf::from(env_dir));
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let base = PathBuf::from(&appdata);
            push_candidate(base.join(".minecraft"));
            push_candidate(base.join("ModrinthApp").join("meta"));
            push_candidate(base.join("PrismLauncher"));
            push_candidate(base.join("ATLauncher"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            push_candidate(base.join("curseforge").join("minecraft").join("Install"));
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let app_support = PathBuf::from(&home).join("Library/Application Support");
            push_candidate(app_support.join("minecraft"));
            push_candidate(app_support.join("ModrinthApp/meta"));
            push_candidate(app_support.join("PrismLauncher"));
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let h = PathBuf::from(&home);
            push_candidate(h.join(".minecraft"));
            push_candidate(h.join(".local/share/ModrinthApp/meta"));
            push_candidate(h.join(".local/share/PrismLauncher"));
            push_candidate(h.join(".local/share/ATLauncher"));
        }
    }

    roots
}

fn parse_asset_index_sounds(index_path: &Path) -> Result<BTreeMap<String, AssetIndexEntry>, String> {
    let raw = fs::read_to_string(index_path)
        .map_err(|e| format!("Failed to read index {}: {e}", index_path.display()))?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid JSON in {}: {e}", index_path.display()))?;
    let objects = val
        .get("objects")
        .and_then(|v| v.as_object())
        .ok_or_else(|| format!("Asset index {} missing `objects` map", index_path.display()))?;

    let mut sounds = BTreeMap::new();
    for (name, entry) in objects {
        if !is_sound_key(name) {
            continue;
        }
        let Some(hash) = entry.get("hash").and_then(|h| h.as_str()) else {
            continue;
        };
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let size = entry.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
        sounds.insert(
            name.clone(),
            AssetIndexEntry {
                hash: hash.to_ascii_lowercase(),
                size,
            },
        );
    }
    Ok(sounds)
}

fn find_object_path(asset_roots: &[PathBuf], hash: &str) -> Option<PathBuf> {
    let prefix = &hash[..2];
    for root in asset_roots {
        let candidate = root.join("objects").join(prefix).join(hash);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn file_sha1_hex(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(40);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

fn stage_verified_object(src: &Path, dest: &Path, expected_sha1: &str) -> Result<bool, String> {
    if dest.is_file() && file_sha1_hex(dest).is_ok_and(|h| h == expected_sha1) {
        return Ok(false); // already present & verified
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
    }
    let mut reader =
        fs::File::open(src).map_err(|e| format!("Failed opening {}: {e}", src.display()))?;
    let partial = dest.with_extension("partial");
    let mut writer = fs::File::create(&partial)
        .map_err(|e| format!("Failed creating {}: {e}", partial.display()))?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        writer.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    drop(writer);

    let digest = hasher.finalize();
    let mut actual = String::with_capacity(40);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut actual, "{b:02x}");
    }
    if actual != expected_sha1 {
        let _ = fs::remove_file(&partial);
        return Err(format!(
            "SHA-1 mismatch for {} (expected {expected_sha1}, got {actual})",
            src.display()
        ));
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&partial, dest).map_err(|e| format!("Failed committing {}: {e}", dest.display()))?;
    Ok(true)
}

/// Imports verified local legal Minecraft sounds into `resources_dir/assets/minecraft/`.
///
/// Strategy (100% offline, zero downloads):
/// 1. First attempts exact Minecraft 26.3 index (`<resources_dir>/asset-index.json`) if its
///    `minecraft/sounds.json` object exists in any discovered local legal Minecraft directory.
/// 2. Otherwise falls back to the newest local legal launcher asset index (e.g. `19.json`,
///    `18.json`, `17.json`) whose `minecraft/sounds.json` is present locally, AND also overlays
///    every 26.3-indexed `.ogg` object present locally.
pub fn import_local_mc_sounds<F>(
    resources_dir: &Path,
    custom_dir: Option<&Path>,
    mut on_progress: F,
) -> Result<(usize, String), String>
where
    F: FnMut(usize, usize, usize, String),
{
    let asset_roots = discover_local_minecraft_asset_roots(custom_dir);
    if asset_roots.is_empty() {
        return Err(
            "No local Minecraft installation found. Launch Minecraft in your legal launcher (Official, Modrinth, Prism, ATLauncher, or CurseForge) or enter your .minecraft path."
                .to_owned(),
        );
    }

    // Collect candidate indexes: pinned 26.3 index first, then newest local launcher indexes.
    let mut chosen_index_label = String::new();
    let mut selected_sounds: BTreeMap<String, AssetIndexEntry> = BTreeMap::new();

    let pinned_index = resources_dir.join("asset-index.json");
    let pinned_map = if pinned_index.is_file() {
        parse_asset_index_sounds(&pinned_index).ok()
    } else {
        None
    };

    if let Some(ref map) = pinned_map
        && let Some(sj) = map.get("minecraft/sounds.json")
        && find_object_path(&asset_roots, &sj.hash).is_some()
    {
        chosen_index_label = "Minecraft 26.3 (exact index)".to_owned();
        selected_sounds = map.clone();
    }

    // Fallback: pick the local legal launcher index with the highest numeric/name ID that has sounds.json on disk.
    if selected_sounds.is_empty() {
        let mut local_indexes: Vec<(u32, String, PathBuf)> = Vec::new();
        for root in &asset_roots {
            let idx_dir = root.join("indexes");
            let Ok(entries) = fs::read_dir(&idx_dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_owned();
                let num = stem.parse::<u32>().unwrap_or(0);
                local_indexes.push((num, stem, p));
            }
        }
        local_indexes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

        for (_, stem, idx_path) in local_indexes {
            let Ok(map) = parse_asset_index_sounds(&idx_path) else {
                continue;
            };
            let Some(sj) = map.get("minecraft/sounds.json") else {
                continue;
            };
            if find_object_path(&asset_roots, &sj.hash).is_some() {
                chosen_index_label = format!("Local Minecraft index `{stem}.json`");
                selected_sounds = map;
                break;
            }
        }
    }

    if selected_sounds.is_empty() {
        return Err(
            "Found local Minecraft folder(s), but `minecraft/sounds.json` was not present in `assets/objects`. Open Minecraft once in your launcher to populate local assets, then retry."
                .to_owned(),
        );
    }

    // Also include any additional 26.3 `.ogg` objects that already exist in local launcher objects.
    if let Some(ref map26) = pinned_map {
        for (name, entry) in map26 {
            if name == "minecraft/sounds.json" || selected_sounds.contains_key(name) {
                continue;
            }
            if find_object_path(&asset_roots, &entry.hash).is_some() {
                selected_sounds.insert(name.clone(), entry.clone());
            }
        }
    }

    // Filter to entries whose object exists on disk right now.
    let mut plan: Vec<(String, PathBuf, AssetIndexEntry)> = Vec::with_capacity(selected_sounds.len());
    for (name, entry) in selected_sounds {
        if let Some(src) = find_object_path(&asset_roots, &entry.hash) {
            plan.push((name, src, entry));
        }
    }

    if !plan.iter().any(|(name, _, _)| name == "minecraft/sounds.json") {
        return Err("Missing verified `minecraft/sounds.json` object on disk.".to_owned());
    }

    let total = plan.len();
    let mut copied = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;

    for (idx, (rel_name, src, entry)) in plan.iter().enumerate() {
        let _ = entry.size;
        let dest = resources_dir.join("assets").join(rel_name);
        match stage_verified_object(src, &dest, &entry.hash) {
            Ok(true) => copied += 1,
            Ok(false) => skipped += 1,
            Err(_) => errors += 1,
        }
        if idx % 100 == 0 || idx + 1 == total {
            on_progress(
                copied,
                skipped,
                total,
                format!("Importing from {chosen_index_label}"),
            );
        }
    }

    let imported_total = copied + skipped;
    let summary = if errors == 0 {
        format!(
            "Ready: {imported_total} verified local Minecraft sound files imported from {chosen_index_label} ({copied} new, {skipped} already present; zero downloads)."
        )
    } else {
        format!(
            "Imported {imported_total} local Minecraft sound files from {chosen_index_label} ({errors} skipped due to hash mismatch)."
        )
    };
    Ok((imported_total, summary))
}
