//! Non-blocking availability probe for external ACP harnesses and Blockbench MCP.
//!
//! Scans `PATH` (plus a few well-known install folders) for the Antigravity,
//! Claude Code, Codex, and Gemini CLI ACP adapters, `npx`, the Blockbench headless
//! MCP server, and the Blockbench desktop app, and reads each harness's local
//! settings file for a configured default model. Never spawns processes, and runs
//! on a background thread so the 120 FPS UI never stalls.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use studio_editor::acp_chat::{
    AcpAgentPreset, BlockbenchProbe, HarnessAvailability, HarnessProbe, HarnessProbeReport,
};

/// Filesystem context used by the probe (injectable for tests).
#[derive(Clone, Debug, Default)]
pub struct ProbeEnv {
    pub path_dirs: Vec<PathBuf>,
    /// Executable extensions tried on Windows (e.g. `.EXE`, `.CMD`); empty on Unix.
    pub exts: Vec<String>,
    pub home: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub program_files: Vec<PathBuf>,
}

impl ProbeEnv {
    /// Captures `PATH`, `PATHEXT`, home and install folders from the current process.
    pub fn from_process() -> Self {
        let path_dirs = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect())
            .unwrap_or_default();
        let exts = if cfg!(windows) {
            std::env::var("PATHEXT")
                .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
                .split(';')
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from);
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let program_files = ["ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(|k| std::env::var_os(k).map(PathBuf::from))
            .collect();
        Self {
            path_dirs,
            exts,
            home,
            local_app_data,
            program_files,
        }
    }

    /// Resolves `name` against `path_dirs`, trying each Windows extension.
    pub fn find_executable(&self, name: &str) -> Option<PathBuf> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let has_ext = Path::new(name).extension().is_some();
        for dir in &self.path_dirs {
            if self.exts.is_empty() || has_ext {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            for ext in &self.exts {
                let candidate = dir.join(format!("{name}{}", ext.to_ascii_lowercase()));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

/// Spawns a background thread running [`probe_all`] and returns its result channel.
pub fn spawn_probe() -> mpsc::Receiver<HarnessProbeReport> {
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("acp-harness-probe".to_string())
        .spawn(move || {
            let report = probe_all(&ProbeEnv::from_process());
            let _ = tx.send(report);
        });
    if let Err(err) = spawned {
        eprintln!("[studio-engine] harness probe thread failed to start: {err}");
    }
    rx
}

/// Probes every external harness preset plus Blockbench MCP.
pub fn probe_all(env: &ProbeEnv) -> HarnessProbeReport {
    let npx = env.find_executable("npx");
    let harnesses = AcpAgentPreset::ALL
        .into_iter()
        .filter(|p| p.is_external() && *p != AcpAgentPreset::Custom)
        .map(|preset| (preset, probe_harness(env, preset, npx.as_deref())))
        .collect();
    HarnessProbeReport {
        harnesses,
        blockbench: probe_blockbench(env, npx.as_deref()),
    }
}

fn probe_harness(env: &ProbeEnv, preset: AcpAgentPreset, npx: Option<&Path>) -> HarnessProbe {
    let configured_model = env
        .home
        .as_deref()
        .and_then(|home| configured_model_for(preset, home));

    let mut native = env.find_executable(preset.default_command());
    let mut command = preset.default_command().to_string();
    // Antigravity installs `agy` under %LOCALAPPDATA%\agy\bin, sometimes not on PATH yet.
    if native.is_none()
        && preset == AcpAgentPreset::Antigravity
        && let Some(lad) = env.local_app_data.as_deref()
    {
        let candidate = lad.join("agy").join("bin").join("agy.exe");
        if candidate.is_file() {
            command = candidate.to_string_lossy().into_owned();
            native = Some(candidate);
        }
    }

    let companion = preset
        .companion_cli()
        .filter(|cli| *cli != preset.default_command())
        .map(|cli| {
            if env.find_executable(cli).is_some() {
                format!("{cli} CLI found")
            } else {
                format!("{cli} CLI not found")
            }
        });

    let (availability, command, args, mut detail) = if let Some(path) = native {
        (
            HarnessAvailability::Installed,
            command,
            preset.default_args().to_string(),
            path.to_string_lossy().into_owned(),
        )
    } else if let (Some(_), Some(npx_args)) = (npx, preset.npx_args()) {
        (
            HarnessAvailability::ViaNpx,
            "npx".to_string(),
            npx_args,
            format!("npx {}", preset.npx_package().unwrap_or_default()),
        )
    } else {
        (
            HarnessAvailability::Missing,
            String::new(),
            String::new(),
            preset.install_hint().to_string(),
        )
    };
    if let Some(note) = companion {
        detail = format!("{detail} | {note}");
    }

    HarnessProbe {
        availability,
        command,
        args,
        detail,
        configured_model,
    }
}

fn probe_blockbench(env: &ProbeEnv, npx: Option<&Path>) -> BlockbenchProbe {
    let local = env.find_executable("blockbench-mcp");
    let desktop = find_blockbench_desktop(env);
    let availability = if local.is_some() {
        HarnessAvailability::Installed
    } else if npx.is_some() {
        HarnessAvailability::ViaNpx
    } else {
        HarnessAvailability::Missing
    };
    let mut parts = Vec::new();
    match (&local, npx) {
        (Some(path), _) => parts.push(format!("Headless server: {}", path.display())),
        (None, Some(_)) => parts.push("Headless server via npx".to_string()),
        (None, None) => parts.push("Install Node.js (npx) for the headless server".to_string()),
    }
    if desktop.is_some() {
        parts.push("Blockbench desktop found".to_string());
    }
    BlockbenchProbe {
        availability,
        local_command: local.map(|_| "blockbench-mcp".to_string()),
        desktop_app: desktop.map(|p| p.to_string_lossy().into_owned()),
        detail: parts.join(" | "),
    }
}

fn find_blockbench_desktop(env: &ProbeEnv) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(lad) = env.local_app_data.as_deref() {
        candidates.push(lad.join("Programs").join("Blockbench").join("Blockbench.exe"));
    }
    for pf in &env.program_files {
        candidates.push(pf.join("Blockbench").join("Blockbench.exe"));
    }
    candidates.push(PathBuf::from("/Applications/Blockbench.app"));
    candidates
        .into_iter()
        .find(|c| c.exists())
        .or_else(|| env.find_executable("blockbench"))
}

/// Reads the default model from a harness's local settings file under `home`.
pub fn configured_model_for(preset: AcpAgentPreset, home: &Path) -> Option<String> {
    match preset {
        AcpAgentPreset::ClaudeCode => read_json_model(&home.join(".claude").join("settings.json")),
        AcpAgentPreset::GeminiCli => read_json_model(&home.join(".gemini").join("settings.json")),
        AcpAgentPreset::Codex => fs::read_to_string(home.join(".codex").join("config.toml"))
            .ok()
            .and_then(|text| parse_codex_model(&text)),
        AcpAgentPreset::LocalDirector | AcpAgentPreset::Antigravity | AcpAgentPreset::Custom => {
            None
        }
    }
}

fn read_json_model(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    parse_json_model(&text)
}

/// Extracts `"model": "<id>"` or `"model": { "name": "<id>" }` from a settings JSON file.
pub fn parse_json_model(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let model = value.get("model")?;
    model
        .as_str()
        .or_else(|| model.get("name").and_then(serde_json::Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Extracts the top-level `model = "<id>"` key from a Codex `config.toml`.
pub fn parse_codex_model(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            // Only top-level keys count; stop at the first table header.
            return None;
        }
        let Some(rest) = line.strip_prefix("model") else {
            continue;
        };
        let Some(value) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.split('#').next().unwrap_or("").trim();
        let value = value.trim_matches(|c| c == '"' || c == '\'').trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

/// Returns `true` if `command` resolves on this machine (used for nicer spawn errors).
pub fn command_resolves(command: &str) -> bool {
    let env = ProbeEnv::from_process();
    let path = Path::new(command);
    if path.is_absolute() || command.contains(['/', '\\']) {
        return path.exists();
    }
    env.find_executable(command).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("mcbox_probe_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, b"").expect("write");
    }

    fn env_with(bin: &Path, home: &Path) -> ProbeEnv {
        ProbeEnv {
            path_dirs: vec![bin.to_path_buf()],
            exts: vec![".EXE".to_string(), ".CMD".to_string()],
            home: Some(home.to_path_buf()),
            local_app_data: Some(home.join("AppData").join("Local")),
            program_files: Vec::new(),
        }
    }

    #[test]
    fn detects_native_npx_and_missing_harnesses() {
        let root = temp_dir("harness");
        let bin = root.join("bin");
        touch(&bin.join("gemini.cmd"));
        touch(&bin.join("npx.cmd"));
        touch(&bin.join("codex.cmd"));
        let env = env_with(&bin, &root);

        let report = probe_all(&env);
        let get = |p: AcpAgentPreset| {
            report
                .harnesses
                .iter()
                .find(|(preset, _)| *preset == p)
                .map(|(_, probe)| probe.clone())
                .expect("preset probed")
        };
        assert_eq!(report.harnesses.len(), 4, "Local Director and Custom are not probed");

        let gemini = get(AcpAgentPreset::GeminiCli);
        assert_eq!(gemini.availability, HarnessAvailability::Installed);
        assert_eq!(gemini.command, "gemini");
        assert_eq!(gemini.args, "--experimental-acp");

        let codex = get(AcpAgentPreset::Codex);
        assert_eq!(codex.availability, HarnessAvailability::ViaNpx);
        assert_eq!(codex.command, "npx");
        assert_eq!(codex.args, "-y @zed-industries/codex-acp");
        assert!(codex.detail.contains("codex CLI found"));

        let claude = get(AcpAgentPreset::ClaudeCode);
        assert_eq!(claude.availability, HarnessAvailability::ViaNpx);
        assert!(claude.detail.contains("claude CLI not found"));

        // Antigravity has no npx fallback.
        let agy = get(AcpAgentPreset::Antigravity);
        assert_eq!(agy.availability, HarnessAvailability::Missing);
        assert!(agy.detail.contains("agy"));

        // Blockbench: headless via npx, no desktop.
        assert_eq!(report.blockbench.availability, HarnessAvailability::ViaNpx);
        assert_eq!(report.blockbench.local_command, None);
        assert!(report.blockbench.desktop_app.is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_agy_in_local_app_data_blockbench_desktop_and_local_mcp() {
        let root = temp_dir("agy");
        let bin = root.join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let env = env_with(&bin, &root);
        let agy = root.join("AppData").join("Local").join("agy").join("bin").join("agy.exe");
        touch(&agy);
        touch(
            &root
                .join("AppData")
                .join("Local")
                .join("Programs")
                .join("Blockbench")
                .join("Blockbench.exe"),
        );
        touch(&bin.join("blockbench-mcp.cmd"));

        let report = probe_all(&env);
        let agy_probe = &report
            .harnesses
            .iter()
            .find(|(p, _)| *p == AcpAgentPreset::Antigravity)
            .expect("agy")
            .1;
        assert_eq!(agy_probe.availability, HarnessAvailability::Installed);
        assert_eq!(agy_probe.command, agy.to_string_lossy());
        assert_eq!(agy_probe.args, "acp");

        // No npx: npx-only harnesses are missing.
        let claude = &report
            .harnesses
            .iter()
            .find(|(p, _)| *p == AcpAgentPreset::ClaudeCode)
            .expect("claude")
            .1;
        assert_eq!(claude.availability, HarnessAvailability::Missing);

        assert_eq!(report.blockbench.availability, HarnessAvailability::Installed);
        assert_eq!(report.blockbench.local_command.as_deref(), Some("blockbench-mcp"));
        assert!(report.blockbench.desktop_app.is_some());
        assert!(report.blockbench.detail.contains("desktop"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_configured_models_from_local_settings() {
        let root = temp_dir("cfg");
        fs::create_dir_all(root.join(".claude")).expect("mkdir");
        fs::create_dir_all(root.join(".gemini")).expect("mkdir");
        fs::create_dir_all(root.join(".codex")).expect("mkdir");
        fs::write(root.join(".claude").join("settings.json"), r#"{"model":"opus"}"#).expect("w");
        fs::write(
            root.join(".gemini").join("settings.json"),
            r#"{"model":{"name":"pro"},"theme":"x"}"#,
        )
        .expect("w");
        fs::write(
            root.join(".codex").join("config.toml"),
            "# codex\nmodel = \"gpt-6.3-astra\" # pinned\n[profiles.x]\nmodel = \"other\"\n",
        )
        .expect("w");

        assert_eq!(
            configured_model_for(AcpAgentPreset::ClaudeCode, &root).as_deref(),
            Some("opus")
        );
        assert_eq!(
            configured_model_for(AcpAgentPreset::GeminiCli, &root).as_deref(),
            Some("pro")
        );
        assert_eq!(
            configured_model_for(AcpAgentPreset::Codex, &root).as_deref(),
            Some("gpt-6.3-astra")
        );
        assert_eq!(configured_model_for(AcpAgentPreset::Antigravity, &root), None);

        assert_eq!(parse_codex_model("[a]\nmodel = \"x\""), None);
        assert_eq!(parse_codex_model("model_reasoning_effort = \"high\""), None);
        assert_eq!(parse_json_model("{\"model\": \"  \"}"), None);
        assert_eq!(parse_json_model("not json"), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn spawn_probe_delivers_a_report_without_blocking() {
        let rx = spawn_probe();
        let report = rx
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("probe report");
        assert_eq!(report.harnesses.len(), 4);
    }
}
