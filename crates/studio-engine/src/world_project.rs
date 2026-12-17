//! World-as-Project sidecar persistence (`<world_dir>/studio/`) for MC Rust Studio V4.
//!
//! Stores all creator-authored Studio metadata alongside any real Minecraft 26.3 save directory
//! without ever modifying `level.dat`, `region/*.mca`, or any vanilla world files:
//! ```text
//! saves/<World>/
//!   level.dat
//!   region/*.mca
//!   studio/
//!     project.mcstudio.json
//!     experience_script.rhai
//! ```

#![allow(dead_code)]

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use studio_timeline::Sequence;

/// Subdirectory inside a Minecraft world folder holding all MC Rust Studio sidecar files.
pub const STUDIO_SUBDIR: &str = "studio";

/// Serialized [`Sequence`] project file inside `<world_dir>/studio/`.
pub const PROJECT_FILE: &str = "project.mcstudio.json";

/// Hot-reloadable Rhai experience script inside `<world_dir>/studio/`.
pub const SCRIPT_FILE: &str = "experience_script.rhai";

/// Subdirectory inside `<world_dir>/studio/` holding per-project schematics.
pub const SCHEMATICS_SUBDIR: &str = "schematics";

/// Subdirectory inside `<world_dir>/studio/` holding per-project animation clips (`.mcanim.json`).
pub const ANIMATIONS_SUBDIR: &str = "animations";

/// Subdirectory inside `<world_dir>/studio/` holding per-project fighting movesets (`.moveset.json`).
pub const MOVESETS_SUBDIR: &str = "movesets";

/// Returns `<world_dir>/studio`.
pub fn studio_dir_for_world(world_dir: &Path) -> PathBuf {
    world_dir.join(STUDIO_SUBDIR)
}

/// Returns `<world_dir>/studio/schematics`.
pub fn schematics_dir_for_world(world_dir: &Path) -> PathBuf {
    studio_dir_for_world(world_dir).join(SCHEMATICS_SUBDIR)
}

/// Returns `<world_dir>/studio/animations`.
pub fn animations_dir_for_world(world_dir: &Path) -> PathBuf {
    studio_dir_for_world(world_dir).join(ANIMATIONS_SUBDIR)
}

/// Returns `<world_dir>/studio/movesets`.
pub fn movesets_dir_for_world(world_dir: &Path) -> PathBuf {
    studio_dir_for_world(world_dir).join(MOVESETS_SUBDIR)
}

/// Returns `<world_dir>/studio/project.mcstudio.json`.
pub fn project_file_for_world(world_dir: &Path) -> PathBuf {
    studio_dir_for_world(world_dir).join(PROJECT_FILE)
}

/// Returns `<world_dir>/studio/experience_script.rhai`.
pub fn script_file_for_world(world_dir: &Path) -> PathBuf {
    studio_dir_for_world(world_dir).join(SCRIPT_FILE)
}

/// Returns `true` if `world_dir` already has a saved Studio sidecar project.
pub fn has_world_studio_project(world_dir: &Path) -> bool {
    project_file_for_world(world_dir).is_file()
}

/// Loads `<world_dir>/studio/project.mcstudio.json` and optional
/// `<world_dir>/studio/experience_script.rhai`.
///
/// Returns `Ok(None)` cleanly when opening a brand-new vanilla world that has no `studio/`
/// sidecar yet.
pub fn load_world_studio_project(world_dir: &Path) -> Result<Option<(Sequence, String)>, String> {
    let project_path = project_file_for_world(world_dir);
    if !project_path.is_file() {
        return Ok(None);
    }

    let sequence = Sequence::load_json(&project_path)?;
    let script_path = script_file_for_world(world_dir);
    let rhai_script = if script_path.is_file() {
        std::fs::read_to_string(&script_path).map_err(|e| {
            format!(
                "Failed to read world experience script {}: {e}",
                script_path.display()
            )
        })?
    } else {
        String::new()
    };

    Ok(Some((sequence, rhai_script)))
}

/// Creates `<world_dir>/studio/` and atomically writes `project.mcstudio.json` and
/// `experience_script.rhai` without touching `level.dat` or `.mca` region files.
///
/// Returns the path to the saved `studio/project.mcstudio.json`.
pub fn save_world_studio_project(
    world_dir: &Path,
    sequence: &Sequence,
    rhai_script: &str,
) -> Result<PathBuf, String> {
    let studio_dir = studio_dir_for_world(world_dir);
    std::fs::create_dir_all(&studio_dir).map_err(|e| {
        format!(
            "Failed to create world studio sidecar directory {}: {e}",
            studio_dir.display()
        )
    })?;

    let project_json = serde_json::to_string_pretty(sequence)
        .map_err(|e| format!("Failed to serialize studio project sequence: {e}"))?;

    let project_path = studio_dir.join(PROJECT_FILE);
    let script_path = studio_dir.join(SCRIPT_FILE);

    write_file_atomic(&project_path, project_json.as_bytes())?;
    write_file_atomic(&script_path, rhai_script.as_bytes())?;

    Ok(project_path)
}

/// Atomically writes `bytes` to `target` by writing & syncing a sibling temp file first,
/// then renaming it into place so partial writes never corrupt a saved project.
fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("studio_sidecar");
    let pid = std::process::id();
    let tmp_path = target.with_file_name(format!(".{file_name}.{pid}.tmp"));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to write temporary sidecar file {}: {err}",
            tmp_path.display()
        ));
    }

    if let Err(err) = std::fs::rename(&tmp_path, target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to commit sidecar file {}: {err}",
            target.display()
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schematics_dir_for_world_appends_studio_schematics_subdir() {
        let world_dir = Path::new("saves").join("EmeraldKingdom");
        assert_eq!(
            schematics_dir_for_world(&world_dir),
            world_dir.join(STUDIO_SUBDIR).join(SCHEMATICS_SUBDIR)
        );
    }

    #[test]
    fn animations_and_movesets_dirs_for_world_append_studio_subdirs() {
        let world_dir = Path::new("saves").join("EmeraldKingdom");
        assert_eq!(
            animations_dir_for_world(&world_dir),
            world_dir.join(STUDIO_SUBDIR).join(ANIMATIONS_SUBDIR)
        );
        assert_eq!(
            movesets_dir_for_world(&world_dir),
            world_dir.join(STUDIO_SUBDIR).join(MOVESETS_SUBDIR)
        );
    }
}
