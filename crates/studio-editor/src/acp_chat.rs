//! ACP (Agent Client Protocol) & Local Studio Director chat state model.
//!
//! Pure data and state transitions for the MCBOX AI Chat workspace: conversation
//! feed, live streaming, tool badges, screenshot strips, task plans, external
//! harness presets (Antigravity, Claude Code, Codex, Gemini CLI, custom ACP),
//! per-harness model catalogs, cached harness availability probes, and the
//! optional Blockbench headless MCP server forwarded to connected agents.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default loopback TCP port for the MCBOX external RPC/MCP bridge.
pub const DEFAULT_ACP_BRIDGE_PORT: u16 = 47321;

/// Sentinel model id meaning "do not override; let the harness use its own default".
pub const HARNESS_DEFAULT_MODEL: &str = "default";

/// `npx` package spec for the Blockbench headless MCP server (edits `.bbmodel` files
/// without the Blockbench GUI running; `--root` scopes file access).
pub const BLOCKBENCH_MCP_NPX_PACKAGE: &str = "github:jasonjgardner/blockbench-mcp-plugin";

/// Default streamable-HTTP endpoint exposed by the Blockbench desktop MCP plugin.
pub const BLOCKBENCH_MCP_DESKTOP_URL: &str = "http://localhost:3000/bb-mcp";

/// Server name used for the Blockbench entry in `mcpServers`.
pub const BLOCKBENCH_MCP_SERVER_NAME: &str = "blockbench";

/// Server name used for the MCBOX bridge entry in `mcpServers`.
pub const STUDIO_MCP_SERVER_NAME: &str = "mc-rust-studio";

/// Supported ACP agent connection presets selectable from the AI chat harness menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum AcpAgentPreset {
    #[default]
    LocalDirector,
    Antigravity,
    ClaudeCode,
    Codex,
    GeminiCli,
    Custom,
}

/// Extra CLI arguments / environment variables used to apply a model at launch time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelLaunch {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl AcpAgentPreset {
    /// Ordered list of all available ACP agent presets.
    pub const ALL: [Self; 6] = [
        Self::LocalDirector,
        Self::Antigravity,
        Self::ClaudeCode,
        Self::Codex,
        Self::GeminiCli,
        Self::Custom,
    ];

    /// Stable index into per-preset arrays (`0..ALL.len()`).
    pub fn index(self) -> usize {
        match self {
            Self::LocalDirector => 0,
            Self::Antigravity => 1,
            Self::ClaudeCode => 2,
            Self::Codex => 3,
            Self::GeminiCli => 4,
            Self::Custom => 5,
        }
    }

    /// Full human-readable preset label.
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalDirector => "Local Studio Director",
            Self::Antigravity => "Antigravity ACP",
            Self::ClaudeCode => "Claude Code ACP",
            Self::Codex => "Codex ACP",
            Self::GeminiCli => "Gemini CLI ACP",
            Self::Custom => "Custom ACP Command",
        }
    }

    /// Compact preset label for pills, menus, and the composer.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::LocalDirector => "Local Director",
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::GeminiCli => "Gemini CLI",
            Self::Custom => "Custom ACP",
        }
    }

    /// `true` for presets that spawn an external ACP agent process.
    pub fn is_external(self) -> bool {
        self != Self::LocalDirector
    }

    /// Default CLI executable command for this ACP preset.
    pub fn default_command(self) -> &'static str {
        match self {
            Self::LocalDirector | Self::Custom => "",
            Self::Antigravity => "agy",
            Self::ClaudeCode => "claude-code-acp",
            Self::Codex => "codex-acp",
            Self::GeminiCli => "gemini",
        }
    }

    /// Default CLI arguments string for this ACP preset.
    pub fn default_args(self) -> &'static str {
        match self {
            Self::Antigravity => "acp",
            Self::GeminiCli => "--experimental-acp",
            Self::LocalDirector | Self::ClaudeCode | Self::Codex | Self::Custom => "",
        }
    }

    /// npm package that provides this harness's ACP adapter via `npx -y <pkg>`.
    pub fn npx_package(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode => Some("@zed-industries/claude-code-acp"),
            Self::Codex => Some("@zed-industries/codex-acp"),
            Self::GeminiCli => Some("@google/gemini-cli"),
            Self::LocalDirector | Self::Antigravity | Self::Custom => None,
        }
    }

    /// `npx` argument string that launches the ACP adapter without a global install.
    pub fn npx_args(self) -> Option<String> {
        let pkg = self.npx_package()?;
        let extra = self.default_args();
        Some(if extra.is_empty() {
            format!("-y {pkg}")
        } else {
            format!("-y {pkg} {extra}")
        })
    }

    /// Companion CLI whose presence hints that the user is signed in to this harness.
    pub fn companion_cli(self) -> Option<&'static str> {
        match self {
            Self::Antigravity => Some("agy"),
            Self::ClaudeCode => Some("claude"),
            Self::Codex => Some("codex"),
            Self::GeminiCli => Some("gemini"),
            Self::LocalDirector | Self::Custom => None,
        }
    }

    /// One-line setup hint shown when the harness is not installed.
    pub fn install_hint(self) -> &'static str {
        match self {
            Self::LocalDirector => "Built in. No setup needed.",
            Self::Antigravity => "Install the Antigravity CLI (agy) and run `agy` once to sign in.",
            Self::ClaudeCode => "npm i -g @zed-industries/claude-code-acp (requires a Claude Code login).",
            Self::Codex => "npm i -g @zed-industries/codex-acp (requires `codex login`).",
            Self::GeminiCli => "npm i -g @google/gemini-cli, then run `gemini` once to sign in.",
            Self::Custom => "Enter any ACP-compatible stdio command.",
        }
    }

    /// Offline model catalog `(id, label)` shown before a live ACP list arrives.
    ///
    /// The first entry is always [`HARNESS_DEFAULT_MODEL`]. Aliases (`opus`, `pro`, ...)
    /// are preferred where the harness supports them so the list never goes stale.
    pub fn default_models(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::LocalDirector => &[(HARNESS_DEFAULT_MODEL, "Built-in planner")],
            Self::Antigravity => &[
                (HARNESS_DEFAULT_MODEL, "Default"),
                ("gemini-4-neon", "Gemini Neon"),
                ("gemini-4-carbon", "Gemini Carbon"),
                ("gemini-helium", "Gemini Helium"),
                ("gemini-4-hydrogen", "Gemini Hydrogen"),
                ("claude-opus-5-5", "Claude Opus 5.5"),
                ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
            ],
            Self::ClaudeCode => &[
                (HARNESS_DEFAULT_MODEL, "Default"),
                ("opus", "Opus (latest)"),
                ("sonnet", "Sonnet (latest)"),
                ("haiku", "Haiku (latest)"),
                ("claude-opus-5-6", "Claude Opus 5.6"),
                ("claude-sonnet-5-6", "Claude Sonnet 5.6"),
                ("claude-opus-5-5", "Claude Opus 5.5"),
                ("claude-haiku-5-5", "Claude Haiku 5.5"),
            ],
            Self::Codex => &[
                (HARNESS_DEFAULT_MODEL, "Default"),
                ("gpt-6.3-astra", "GPT-6.3 Astra"),
                ("gpt-6.2-astra", "GPT-6.2 Astra"),
                ("gpt-6.2-astra-pro", "GPT-6.2 Astra Pro"),
                ("gpt-6.2-sol", "GPT-6.2 Sol"),
            ],
            Self::GeminiCli => &[
                (HARNESS_DEFAULT_MODEL, "Auto"),
                ("pro", "Pro (latest)"),
                ("flash", "Flash (latest)"),
                ("flash-lite", "Flash Lite"),
            ],
            Self::Custom => &[(HARNESS_DEFAULT_MODEL, "Default")],
        }
    }

    /// Launch-time CLI flags / env vars that apply `model` for this harness.
    ///
    /// Harnesses without a launch flag (Antigravity, custom) rely on the ACP
    /// `session/set_model` request sent after `session/new` instead.
    pub fn model_launch(self, model: &str) -> ModelLaunch {
        let model = model.trim();
        if model.is_empty() || model == HARNESS_DEFAULT_MODEL {
            return ModelLaunch::default();
        }
        match self {
            Self::GeminiCli => ModelLaunch {
                args: vec!["--model".to_string(), model.to_string()],
                env: Vec::new(),
            },
            Self::ClaudeCode => ModelLaunch {
                args: Vec::new(),
                env: vec![("ANTHROPIC_MODEL".to_string(), model.to_string())],
            },
            Self::Codex => ModelLaunch {
                args: vec!["-c".to_string(), format!("model={model}")],
                env: Vec::new(),
            },
            Self::LocalDirector | Self::Antigravity | Self::Custom => ModelLaunch::default(),
        }
    }
}

/// Cached availability of a harness CLI or MCP server on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HarnessAvailability {
    /// Probe not finished yet.
    #[default]
    Unknown,
    /// Native ACP command found on `PATH`.
    Installed,
    /// Not installed globally, but launchable through `npx`.
    ViaNpx,
    /// Not found.
    Missing,
}

impl HarnessAvailability {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Checking",
            Self::Installed => "Installed",
            Self::ViaNpx => "Via npx",
            Self::Missing => "Not found",
        }
    }

    /// `true` when a connect attempt has a realistic chance of launching.
    pub fn is_launchable(self) -> bool {
        matches!(self, Self::Installed | Self::ViaNpx)
    }
}

/// Probe result for one harness preset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HarnessProbe {
    pub availability: HarnessAvailability,
    /// Resolved launch command (native binary or `npx`). Empty = use preset default.
    pub command: String,
    /// Resolved launch argument string.
    pub args: String,
    /// Short human-readable detail (resolved path, companion CLI notes).
    pub detail: String,
    /// Model configured in the harness's local settings file, if any.
    pub configured_model: Option<String>,
}

/// Probe result for Blockbench MCP availability.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockbenchProbe {
    pub availability: HarnessAvailability,
    /// Globally installed headless MCP command, preferred over `npx` when present.
    pub local_command: Option<String>,
    /// Blockbench desktop app path (for the desktop MCP plugin transport).
    pub desktop_app: Option<String>,
    pub detail: String,
}

/// One full background probe pass, delivered to the UI thread when finished.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HarnessProbeReport {
    pub harnesses: Vec<(AcpAgentPreset, HarnessProbe)>,
    pub blockbench: BlockbenchProbe,
}

/// How Blockbench MCP is attached to connected agents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BlockbenchMcpTransport {
    /// Stdio headless server (`npx ... --root <dir>`), no Blockbench GUI needed.
    #[default]
    Headless,
    /// Streamable HTTP endpoint of the Blockbench desktop MCP plugin.
    DesktopPlugin,
}

impl BlockbenchMcpTransport {
    pub fn label(self) -> &'static str {
        match self {
            Self::Headless => "Headless",
            Self::DesktopPlugin => "Desktop plugin",
        }
    }
}

/// User configuration for the Blockbench MCP server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockbenchMcpConfig {
    pub enabled: bool,
    pub transport: BlockbenchMcpTransport,
    /// Directory the headless server may read/write. Empty = project working directory.
    pub root: String,
    pub url: String,
}

impl Default for BlockbenchMcpConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            transport: BlockbenchMcpTransport::Headless,
            root: String::new(),
            url: BLOCKBENCH_MCP_DESKTOP_URL.to_string(),
        }
    }
}

/// Transport-agnostic MCP server description forwarded in ACP `session/new`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpServerSpec {
    Stdio {
        name: String,
        command: String,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    Http {
        name: String,
        url: String,
    },
}

impl McpServerSpec {
    pub fn name(&self) -> &str {
        match self {
            Self::Stdio { name, .. } | Self::Http { name, .. } => name,
        }
    }
}

/// Builds the Blockbench headless stdio server spec.
///
/// Prefers a globally installed command; otherwise launches through `npx`
/// (wrapped in `cmd /c` on Windows because `npx` is a `.cmd` shim there).
pub fn blockbench_headless_spec(
    local_command: Option<&str>,
    root: &str,
    windows: bool,
) -> McpServerSpec {
    let root_args = ["--root".to_string(), root.to_string()];
    let (command, args) = match local_command.map(str::trim).filter(|c| !c.is_empty()) {
        Some(cmd) => (cmd.to_string(), root_args.to_vec()),
        None if windows => {
            let mut args = vec![
                "/c".to_string(),
                "npx".to_string(),
                "-y".to_string(),
                BLOCKBENCH_MCP_NPX_PACKAGE.to_string(),
            ];
            args.extend(root_args);
            ("cmd".to_string(), args)
        }
        None => {
            let mut args = vec!["-y".to_string(), BLOCKBENCH_MCP_NPX_PACKAGE.to_string()];
            args.extend(root_args);
            ("npx".to_string(), args)
        }
    };
    McpServerSpec::Stdio {
        name: BLOCKBENCH_MCP_SERVER_NAME.to_string(),
        command,
        args,
        env: Vec::new(),
    }
}

/// One selectable model in the AI chat model dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpModelOption {
    pub id: String,
    pub label: String,
}

impl AcpModelOption {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// Live connection status for the Local Studio Director or an external ACP agent process.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum AcpConnectionStatus {
    /// Local Studio Director ready + TCP bridge listening.
    #[default]
    LocalReady,
    Disconnected,
    Starting,
    Connected {
        agent_name: String,
        session_id: String,
    },
    Error(String),
}

impl AcpConnectionStatus {
    /// Concise ASCII status label for pills and headers.
    pub fn short_label(&self) -> String {
        match self {
            Self::LocalReady => "Local Ready".to_string(),
            Self::Disconnected => "Disconnected".to_string(),
            Self::Starting => "Connecting...".to_string(),
            Self::Connected { agent_name, .. } => {
                let name = agent_name.trim();
                if name.is_empty() {
                    "Connected".to_string()
                } else {
                    format!("Connected: {}", truncate_chars(name, 24))
                }
            }
            Self::Error(msg) => {
                let trimmed = msg.trim();
                if trimmed.is_empty() {
                    "Error".to_string()
                } else {
                    format!("Error: {}", truncate_chars(trimmed, 24))
                }
            }
        }
    }

    /// Returns `true` when an external ACP agent session is actively connected.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }

    /// Returns `true` while an external agent is connected or still handshaking.
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Connected { .. } | Self::Starting)
    }
}

/// Author role of a conversation message in [`AcpChatState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    System,
    Tool,
}

/// One checklist item displayed in the collapsible task plan card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatTaskItem {
    pub title: String,
    pub done: bool,
    pub in_progress: bool,
}

/// Compact tool execution summary badge rendered inline inside an assistant message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatToolBadge {
    pub name: String,
    pub summary: String,
    pub success: bool,
}

/// Captured viewport screenshot metadata and optional uploaded `egui::TextureId`.
#[derive(Clone, Debug)]
pub struct ChatScreenshotThumb {
    pub path: String,
    pub label: String,
    pub texture_id: Option<egui::TextureId>,
}

/// Single conversation entry rendered in the AI Chat feed.
#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub id: u64,
    pub role: ChatRole,
    pub text: String,
    pub timestamp: String,
    pub tools: Vec<ChatToolBadge>,
    pub screenshots: Vec<ChatScreenshotThumb>,
}

/// Top-level sub-tab inside the left AI Chat / Tweaks pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AiChatSubTab {
    #[default]
    Chat,
    Tweaks,
}

/// Declarative UI action emitted by the AI chat panel for the engine host to process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcpUiAction {
    ConnectAgent {
        preset: AcpAgentPreset,
        command: String,
        args: String,
        /// Selected model id (`None` = harness default).
        model: Option<String>,
    },
    DisconnectAgent,
    /// Switch the model of the live ACP session (`session/set_model`).
    SetModel(String),
    /// Re-run the background harness / Blockbench availability probe.
    RescanHarnesses,
    SendPrompt(String),
    CancelPrompt,
    CaptureViewportSnapshot,
    ClearConversation,
    LoadShowcaseSlug(String),
}

/// Full UI and conversation state for the MCBOX AI/ACP Chat workspace.
#[derive(Clone, Debug)]
pub struct AcpChatState {
    pub sub_tab: AiChatSubTab,
    pub preset: AcpAgentPreset,
    pub custom_command: String,
    pub custom_args: String,
    pub status: AcpConnectionStatus,
    pub bridge_port: u16,
    pub bridge_listening: bool,
    pub busy: bool,
    pub streaming_buffer: String,
    pub last_activity_pill: String,
    pub task_plan_title: String,
    pub tasks: Vec<ChatTaskItem>,
    pub plan_expanded: bool,
    pub messages: Vec<ChatMessage>,
    pub draft_prompt: String,
    pub connect_drawer_open: bool,
    /// Shows the command/args/root fields in the connections drawer.
    pub show_advanced: bool,
    pub pending_actions: Vec<AcpUiAction>,
    /// Cached probe per preset, indexed by [`AcpAgentPreset::index`].
    pub harness_probes: Vec<HarnessProbe>,
    /// `true` while a background probe pass is running.
    pub probe_in_flight: bool,
    /// Selected model id per preset, indexed by [`AcpAgentPreset::index`].
    pub selected_models: Vec<String>,
    /// Models advertised by the live ACP session (`session/new`).
    pub live_models: Vec<AcpModelOption>,
    pub live_models_preset: Option<AcpAgentPreset>,
    pub live_current_model: Option<String>,
    /// Preset of the currently spawned external agent (if any).
    pub connected_preset: Option<AcpAgentPreset>,
    pub blockbench: BlockbenchMcpConfig,
    pub blockbench_probe: BlockbenchProbe,
    next_msg_id: u64,
}

const WELCOME_TEXT: &str = "Describe a scene, camera move, lighting mood, or game beat.\n\n\
- Local Director: edits the scene directly, no setup needed.\n\
- External agents: pick Antigravity, Claude Code, Codex, or Gemini CLI from the harness menu above.";

impl Default for AcpChatState {
    fn default() -> Self {
        let welcome_msg = ChatMessage {
            id: 1,
            role: ChatRole::Assistant,
            text: WELCOME_TEXT.to_string(),
            timestamp: String::new(),
            tools: Vec::new(),
            screenshots: Vec::new(),
        };

        Self {
            sub_tab: AiChatSubTab::Chat,
            preset: AcpAgentPreset::LocalDirector,
            custom_command: String::new(),
            custom_args: String::new(),
            status: AcpConnectionStatus::LocalReady,
            bridge_port: DEFAULT_ACP_BRIDGE_PORT,
            bridge_listening: false,
            busy: false,
            streaming_buffer: String::new(),
            last_activity_pill: String::new(),
            task_plan_title: String::new(),
            tasks: Vec::new(),
            plan_expanded: true,
            messages: vec![welcome_msg],
            draft_prompt: String::new(),
            connect_drawer_open: false,
            show_advanced: false,
            pending_actions: Vec::new(),
            harness_probes: vec![HarnessProbe::default(); AcpAgentPreset::ALL.len()],
            probe_in_flight: false,
            selected_models: vec![HARNESS_DEFAULT_MODEL.to_string(); AcpAgentPreset::ALL.len()],
            live_models: Vec::new(),
            live_models_preset: None,
            live_current_model: None,
            connected_preset: None,
            blockbench: BlockbenchMcpConfig::default(),
            blockbench_probe: BlockbenchProbe::default(),
            next_msg_id: 2,
        }
    }
}

impl AcpChatState {
    fn alloc_msg_id(&mut self) -> u64 {
        let id = self.next_msg_id;
        self.next_msg_id = self.next_msg_id.saturating_add(1);
        id
    }

    /// Appends a user-authored prompt message to the conversation history.
    pub fn push_user_message(&mut self, text: impl Into<String>) {
        let id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id,
            role: ChatRole::User,
            text: text.into(),
            timestamp: current_utc_hms(),
            tools: Vec::new(),
            screenshots: Vec::new(),
        });
    }

    /// Appends an assistant response message with optional tool execution badges.
    ///
    /// If the latest message is an in-progress assistant shell created solely by
    /// tool badges or screenshots during the current turn, this fills its body and
    /// merges the provided badges into it to avoid duplicate blank entries.
    pub fn push_assistant_message(&mut self, text: impl Into<String>, tools: Vec<ChatToolBadge>) {
        let body = text.into();
        let timestamp = current_utc_hms();
        if let Some(last) = self.messages.last_mut()
            && last.role == ChatRole::Assistant
            && last.text.is_empty()
            && (!last.tools.is_empty() || !last.screenshots.is_empty())
        {
            last.text = body;
            last.timestamp = timestamp;
            last.tools.extend(tools);
            return;
        }

        let id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id,
            role: ChatRole::Assistant,
            text: body,
            timestamp,
            tools,
            screenshots: Vec::new(),
        });
    }

    /// Appends a calm system notice (connection changes, bridge status, snapshot notes).
    pub fn push_system_note(&mut self, text: impl Into<String>) {
        let id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id,
            role: ChatRole::System,
            text: text.into(),
            timestamp: current_utc_hms(),
            tools: Vec::new(),
            screenshots: Vec::new(),
        });
    }

    /// Appends a streamed text fragment to the live streaming buffer.
    pub fn append_stream_chunk(&mut self, chunk: &str) {
        if !chunk.is_empty() {
            self.streaming_buffer.push_str(chunk);
        }
    }

    /// Commits any buffered streaming text as an assistant message and clears busy state.
    pub fn finish_stream(&mut self) {
        let text = std::mem::take(&mut self.streaming_buffer);
        self.busy = false;
        self.last_activity_pill.clear();
        if !text.trim().is_empty() {
            self.push_assistant_message(text, Vec::new());
        }
    }

    /// Records a tool call badge on the active assistant turn (creating one if needed)
    /// and updates `last_activity_pill`.
    pub fn record_tool_call(
        &mut self,
        name: impl Into<String>,
        summary: impl Into<String>,
        success: bool,
    ) {
        let name = name.into();
        let summary = summary.into();
        self.last_activity_pill = if summary.trim().is_empty() {
            truncate_chars(&name, 36)
        } else {
            truncate_chars(&format!("{name}: {summary}"), 44)
        };

        let badge = ChatToolBadge {
            name,
            summary,
            success,
        };

        if let Some(last) = self.messages.last_mut()
            && last.role == ChatRole::Assistant
        {
            last.tools.push(badge);
            return;
        }

        let id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id,
            role: ChatRole::Assistant,
            text: String::new(),
            timestamp: current_utc_hms(),
            tools: vec![badge],
            screenshots: Vec::new(),
        });
    }

    /// Replaces the current task checklist card title and items.
    ///
    /// Automatically expands the card when a new plan starts or its title changes,
    /// while preserving user collapse state across incremental progress updates.
    pub fn set_plan(&mut self, title: impl Into<String>, tasks: Vec<ChatTaskItem>) {
        let new_title = title.into();
        let was_empty = self.tasks.is_empty();
        let title_changed = self.task_plan_title != new_title;
        self.task_plan_title = new_title;
        self.tasks = tasks;
        if (was_empty || title_changed) && !self.tasks.is_empty() {
            self.plan_expanded = true;
        }
    }

    /// Attaches a captured viewport screenshot thumbnail to the active assistant turn.
    pub fn record_screenshot(&mut self, path: impl Into<String>, label: impl Into<String>) {
        let thumb = ChatScreenshotThumb {
            path: path.into(),
            label: label.into(),
            texture_id: None,
        };

        if let Some(last) = self.messages.last_mut()
            && last.role == ChatRole::Assistant
        {
            last.screenshots.push(thumb);
            return;
        }

        let id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id,
            role: ChatRole::Assistant,
            text: String::new(),
            timestamp: current_utc_hms(),
            tools: Vec::new(),
            screenshots: vec![thumb],
        });
    }

    /// Drains and returns all pending UI actions emitted since the previous frame.
    pub fn take_actions(&mut self) -> Vec<AcpUiAction> {
        std::mem::take(&mut self.pending_actions)
    }

    /// Returns a copyable JSON `mcpServers` snippet for external IDE agents: the live
    /// MCBOX bridge on `self.bridge_port`, plus Blockbench headless MCP when enabled.
    pub fn mcp_config_snippet(&self) -> String {
        let mut servers = serde_json::Map::new();
        servers.insert(
            STUDIO_MCP_SERVER_NAME.to_string(),
            serde_json::json!({
                "command": "studio-engine.exe",
                "args": ["--mcp-bridge", "--acp-port", self.bridge_port.to_string()],
            }),
        );
        if let Some(spec) = self.blockbench_mcp_spec(".") {
            let entry = match &spec {
                McpServerSpec::Stdio { command, args, .. } => {
                    serde_json::json!({ "command": command, "args": args })
                }
                McpServerSpec::Http { url, .. } => serde_json::json!({ "type": "http", "url": url }),
            };
            servers.insert(spec.name().to_string(), entry);
        }
        let root = serde_json::json!({ "mcpServers": servers });
        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    /// Blockbench MCP server to forward to connected agents, or `None` when disabled.
    ///
    /// `default_root` is used when the user left the root directory empty.
    pub fn blockbench_mcp_spec(&self, default_root: &str) -> Option<McpServerSpec> {
        if !self.blockbench.enabled {
            return None;
        }
        match self.blockbench.transport {
            BlockbenchMcpTransport::Headless => {
                let root = self.blockbench.root.trim();
                let root = if root.is_empty() { default_root } else { root };
                Some(blockbench_headless_spec(
                    self.blockbench_probe.local_command.as_deref(),
                    root,
                    cfg!(windows),
                ))
            }
            BlockbenchMcpTransport::DesktopPlugin => {
                let url = self.blockbench.url.trim();
                let url = if url.is_empty() {
                    BLOCKBENCH_MCP_DESKTOP_URL
                } else {
                    url
                };
                Some(McpServerSpec::Http {
                    name: BLOCKBENCH_MCP_SERVER_NAME.to_string(),
                    url: url.to_string(),
                })
            }
        }
    }

    /// Cached probe for `preset`.
    pub fn probe(&self, preset: AcpAgentPreset) -> HarnessProbe {
        self.harness_probes
            .get(preset.index())
            .cloned()
            .unwrap_or_default()
    }

    /// Availability for `preset` (Local Director and Custom are always launchable/unknown).
    pub fn availability(&self, preset: AcpAgentPreset) -> HarnessAvailability {
        match preset {
            AcpAgentPreset::LocalDirector => HarnessAvailability::Installed,
            _ => self.probe(preset).availability,
        }
    }

    /// Launch `(command, args)` for `preset`, preferring the probe's resolved command.
    pub fn launch_command_for(&self, preset: AcpAgentPreset) -> (String, String) {
        let probe = self.probe(preset);
        if !probe.command.trim().is_empty() {
            (probe.command, probe.args)
        } else {
            (
                preset.default_command().to_string(),
                preset.default_args().to_string(),
            )
        }
    }

    /// Applies a finished background probe pass.
    ///
    /// Updates the editable command fields of the selected preset only if the user
    /// has not customised them.
    pub fn apply_probe_report(&mut self, report: HarnessProbeReport) {
        self.probe_in_flight = false;
        let current = self.preset;
        let (old_cmd, old_args) = self.launch_command_for(current);
        for (preset, probe) in report.harnesses {
            if let Some(slot) = self.harness_probes.get_mut(preset.index()) {
                *slot = probe;
            }
        }
        self.blockbench_probe = report.blockbench;
        if current.is_external() && current != AcpAgentPreset::Custom {
            let untouched = self.custom_command.trim().is_empty()
                || (self.custom_command == old_cmd && self.custom_args == old_args);
            if untouched {
                let (cmd, args) = self.launch_command_for(current);
                self.custom_command = cmd;
                self.custom_args = args;
            }
        }
    }

    /// Selects an [`AcpAgentPreset`] and fills `custom_command` / `custom_args`.
    pub fn select_preset(&mut self, preset: AcpAgentPreset) {
        self.preset = preset;
        let (cmd, args) = self.launch_command_for(preset);
        self.custom_command = cmd;
        self.custom_args = args;
        if preset == AcpAgentPreset::LocalDirector && !self.status.is_live() {
            self.status = AcpConnectionStatus::LocalReady;
        }
    }

    /// Model choices for `preset`: the live ACP list when connected to that preset,
    /// otherwise the offline catalog plus any model found in local harness config.
    pub fn models_for(&self, preset: AcpAgentPreset) -> Vec<AcpModelOption> {
        if self.live_models_preset == Some(preset) && !self.live_models.is_empty() {
            let mut out = Vec::with_capacity(self.live_models.len() + 1);
            if !self.live_models.iter().any(|m| m.id == HARNESS_DEFAULT_MODEL) {
                out.push(AcpModelOption::new(HARNESS_DEFAULT_MODEL, "Default"));
            }
            out.extend(self.live_models.iter().cloned());
            return out;
        }

        let mut out: Vec<AcpModelOption> = preset
            .default_models()
            .iter()
            .map(|&(id, label)| AcpModelOption::new(id, label))
            .collect();
        if let Some(cfg) = self.probe(preset).configured_model {
            let cfg = cfg.trim().to_string();
            if !cfg.is_empty() && !out.iter().any(|m| m.id == cfg) {
                let at = out.len().min(1);
                out.insert(at, AcpModelOption::new(cfg.clone(), format!("{cfg} (config)")));
            }
        }
        out
    }

    /// Currently selected model id for `preset`.
    pub fn selected_model(&self, preset: AcpAgentPreset) -> &str {
        self.selected_models
            .get(preset.index())
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(HARNESS_DEFAULT_MODEL)
    }

    /// Display label of the selected model for `preset`.
    pub fn selected_model_label(&self, preset: AcpAgentPreset) -> String {
        let id = self.selected_model(preset);
        if let Some(opt) = self.models_for(preset).into_iter().find(|m| m.id == id) {
            if id == HARNESS_DEFAULT_MODEL
                && self.live_models_preset == Some(preset)
                && let Some(current) = self.live_current_model.as_deref()
            {
                let current_label = self
                    .live_models
                    .iter()
                    .find(|m| m.id == current)
                    .map_or(current, |m| m.label.as_str());
                return format!("Default ({})", truncate_chars(current_label, 22));
            }
            return opt.label;
        }
        id.to_string()
    }

    /// Selects a model for the active preset. When an external session for that preset
    /// is live, emits [`AcpUiAction::SetModel`] so the change takes effect immediately.
    pub fn select_model(&mut self, model_id: impl Into<String>) {
        let model_id = model_id.into();
        let preset = self.preset;
        if let Some(slot) = self.selected_models.get_mut(preset.index()) {
            if *slot == model_id {
                return;
            }
            slot.clone_from(&model_id);
        }
        if self.connected_preset == Some(preset) && self.status.is_live() {
            self.pending_actions.push(AcpUiAction::SetModel(model_id));
        }
    }

    /// Builds the connect action for the active preset using the editable command fields.
    pub fn connect_action(&self) -> AcpUiAction {
        let model = self.selected_model(self.preset);
        AcpUiAction::ConnectAgent {
            preset: self.preset,
            command: self.custom_command.trim().to_string(),
            args: self.custom_args.trim().to_string(),
            model: (model != HARNESS_DEFAULT_MODEL).then(|| model.to_string()),
        }
    }

    /// Stores the models advertised by the live ACP session.
    pub fn set_live_models(
        &mut self,
        preset: AcpAgentPreset,
        models: Vec<AcpModelOption>,
        current: Option<String>,
    ) {
        self.live_models = models;
        self.live_models_preset = Some(preset);
        self.live_current_model = current;
    }

    /// Clears live session model data (on disconnect / exit).
    pub fn clear_live_session(&mut self) {
        self.live_models.clear();
        self.live_models_preset = None;
        self.live_current_model = None;
        self.connected_preset = None;
    }

    /// Returns the number of completed items in `self.tasks`.
    pub fn completed_task_count(&self) -> usize {
        self.tasks.iter().filter(|item| item.done).count()
    }

    /// Clears conversation messages, active plan, and streaming state.
    pub fn clear_conversation(&mut self) {
        self.messages.clear();
        self.tasks.clear();
        self.task_plan_title.clear();
        self.streaming_buffer.clear();
        self.last_activity_pill.clear();
        self.busy = false;
    }
}

fn current_utc_hms() -> String {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(dur) => {
            let secs = dur.as_secs() % 86_400;
            let hours = secs / 3_600;
            let mins = (secs % 3_600) / 60;
            let rem = secs % 60;
            format!("{hours:02}:{mins:02}:{rem:02}")
        }
        Err(_) => "now".to_string(),
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let trimmed: String = collected
            .chars()
            .take(max_chars.saturating_sub(3))
            .collect();
        format!("{trimmed}...")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_catalog_labels_commands_and_serde_roundtrip() {
        assert_eq!(AcpAgentPreset::ALL.len(), 6);
        assert_eq!(AcpAgentPreset::default(), AcpAgentPreset::LocalDirector);

        assert_eq!(AcpAgentPreset::LocalDirector.label(), "Local Studio Director");
        assert_eq!(AcpAgentPreset::LocalDirector.default_command(), "");
        assert!(!AcpAgentPreset::LocalDirector.is_external());

        assert_eq!(AcpAgentPreset::Antigravity.default_command(), "agy");
        assert_eq!(AcpAgentPreset::Antigravity.default_args(), "acp");
        assert_eq!(AcpAgentPreset::ClaudeCode.default_command(), "claude-code-acp");
        assert_eq!(AcpAgentPreset::Codex.default_command(), "codex-acp");
        assert_eq!(AcpAgentPreset::GeminiCli.default_command(), "gemini");
        assert_eq!(AcpAgentPreset::GeminiCli.default_args(), "--experimental-acp");
        assert_eq!(AcpAgentPreset::Custom.default_command(), "");

        assert_eq!(
            AcpAgentPreset::ClaudeCode.npx_args().as_deref(),
            Some("-y @zed-industries/claude-code-acp")
        );
        assert_eq!(
            AcpAgentPreset::GeminiCli.npx_args().as_deref(),
            Some("-y @google/gemini-cli --experimental-acp")
        );
        assert_eq!(AcpAgentPreset::Antigravity.npx_args(), None);

        for (i, preset) in AcpAgentPreset::ALL.into_iter().enumerate() {
            assert_eq!(preset.index(), i);
            assert!(preset.label().is_ascii());
            assert!(preset.short_label().is_ascii());
            assert!(preset.install_hint().is_ascii());
            let models = preset.default_models();
            assert!(!models.is_empty());
            assert_eq!(models[0].0, HARNESS_DEFAULT_MODEL, "{preset:?} first model");
            let json = serde_json::to_string(&preset).expect("preset must serialize");
            let back: AcpAgentPreset = serde_json::from_str(&json).expect("preset must deserialize");
            assert_eq!(back, preset);
        }
    }

    #[test]
    fn model_launch_flags_per_harness() {
        assert_eq!(
            AcpAgentPreset::GeminiCli.model_launch("pro").args,
            vec!["--model".to_string(), "pro".to_string()]
        );
        assert_eq!(
            AcpAgentPreset::ClaudeCode.model_launch("opus").env,
            vec![("ANTHROPIC_MODEL".to_string(), "opus".to_string())]
        );
        assert_eq!(
            AcpAgentPreset::Codex.model_launch("gpt-6.3-astra").args,
            vec!["-c".to_string(), "model=gpt-6.3-astra".to_string()]
        );
        // Antigravity / custom rely on ACP session/set_model.
        assert_eq!(
            AcpAgentPreset::Antigravity.model_launch("gemini-4-neon"),
            ModelLaunch::default()
        );
        // Default never adds flags.
        for preset in AcpAgentPreset::ALL {
            assert_eq!(preset.model_launch(HARNESS_DEFAULT_MODEL), ModelLaunch::default());
            assert_eq!(preset.model_launch("  "), ModelLaunch::default());
        }
    }

    #[test]
    fn connection_status_short_labels_and_is_connected() {
        assert!(!AcpConnectionStatus::LocalReady.is_connected());
        assert_eq!(AcpConnectionStatus::LocalReady.short_label(), "Local Ready");
        assert!(!AcpConnectionStatus::Disconnected.is_connected());
        assert_eq!(AcpConnectionStatus::Starting.short_label(), "Connecting...");
        assert!(AcpConnectionStatus::Starting.is_live());

        let connected = AcpConnectionStatus::Connected {
            agent_name: "Claude Code".to_string(),
            session_id: "sess-123".to_string(),
        };
        assert!(connected.is_connected());
        assert!(connected.is_live());
        assert_eq!(connected.short_label(), "Connected: Claude Code");

        let err = AcpConnectionStatus::Error("spawn failed".to_string());
        assert!(!err.is_connected());
        assert!(!err.is_live());
        assert_eq!(err.short_label(), "Error: spawn failed");
    }

    #[test]
    fn default_state_is_calm_ascii_with_no_seeded_plan() {
        let state = AcpChatState::default();
        assert_eq!(state.sub_tab, AiChatSubTab::Chat);
        assert_eq!(state.preset, AcpAgentPreset::LocalDirector);
        assert_eq!(state.status, AcpConnectionStatus::LocalReady);
        assert_eq!(state.bridge_port, 47321);
        assert!(!state.busy);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].role, ChatRole::Assistant);
        assert!(state.messages[0].text.is_ascii());
        assert!(state.messages[0].text.lines().count() <= 4);
        assert!(state.tasks.is_empty(), "no noisy seeded plan card");
        assert_eq!(state.harness_probes.len(), AcpAgentPreset::ALL.len());
        assert_eq!(state.selected_models.len(), AcpAgentPreset::ALL.len());
        assert!(!state.blockbench.enabled);
    }

    #[test]
    fn streaming_tools_and_screenshots_merge_cleanly_into_turn() {
        let mut state = AcpChatState::default();
        state.clear_conversation();
        assert!(state.messages.is_empty());

        state.push_user_message("Build a dramatic cave entrance");
        state.busy = true;
        state.record_tool_call("set_blocks", "142 blocks", true);
        state.record_screenshot("shots/cave_01.png", "Cave Entrance");
        assert_eq!(state.messages.len(), 2);
        assert_eq!(state.messages[1].tools.len(), 1);
        assert_eq!(state.messages[1].screenshots.len(), 1);
        assert!(state.last_activity_pill.contains("set_blocks"));

        state.append_stream_chunk("Carved a mossy cave ");
        state.append_stream_chunk("with lantern glow.");
        state.finish_stream();
        assert!(!state.busy);
        assert!(state.streaming_buffer.is_empty());
        assert_eq!(state.messages.len(), 2);
        assert_eq!(state.messages[1].text, "Carved a mossy cave with lantern glow.");
    }

    #[test]
    fn select_preset_uses_probe_resolution_and_mcp_snippet_is_valid() {
        let mut state = AcpChatState {
            bridge_port: 48111,
            ..Default::default()
        };

        state.select_preset(AcpAgentPreset::GeminiCli);
        assert_eq!(state.custom_command, "gemini");
        assert_eq!(state.custom_args, "--experimental-acp");

        // Probe resolves Claude Code through npx; selecting it picks that up.
        state.apply_probe_report(HarnessProbeReport {
            harnesses: vec![(
                AcpAgentPreset::ClaudeCode,
                HarnessProbe {
                    availability: HarnessAvailability::ViaNpx,
                    command: "npx".to_string(),
                    args: "-y @zed-industries/claude-code-acp".to_string(),
                    detail: "npx".to_string(),
                    configured_model: Some("claude-opus-5-6".to_string()),
                },
            )],
            blockbench: BlockbenchProbe::default(),
        });
        state.select_preset(AcpAgentPreset::ClaudeCode);
        assert_eq!(state.custom_command, "npx");
        assert_eq!(state.availability(AcpAgentPreset::ClaudeCode), HarnessAvailability::ViaNpx);
        assert_eq!(state.availability(AcpAgentPreset::Codex), HarnessAvailability::Unknown);

        state.select_preset(AcpAgentPreset::Custom);
        assert_eq!(state.custom_command, "");

        let snippet = state.mcp_config_snippet();
        assert!(snippet.is_ascii());
        let parsed: serde_json::Value =
            serde_json::from_str(&snippet).expect("mcp_config_snippet must be valid JSON");
        let server = &parsed["mcpServers"]["mc-rust-studio"];
        assert_eq!(server["command"], "studio-engine.exe");
        assert_eq!(server["args"][0], "--mcp-bridge");
        assert_eq!(server["args"][2], "48111");
        assert!(parsed["mcpServers"]["blockbench"].is_null());

        state.blockbench.enabled = true;
        let parsed: serde_json::Value =
            serde_json::from_str(&state.mcp_config_snippet()).expect("valid JSON");
        let bb = &parsed["mcpServers"]["blockbench"];
        assert!(bb["args"].as_array().is_some_and(|a| a
            .iter()
            .any(|v| v == BLOCKBENCH_MCP_NPX_PACKAGE)));
    }

    #[test]
    fn apply_probe_report_respects_user_edited_command() {
        let mut state = AcpChatState::default();
        state.select_preset(AcpAgentPreset::Codex);
        assert_eq!(state.custom_command, "codex-acp");
        let report = HarnessProbeReport {
            harnesses: vec![(
                AcpAgentPreset::Codex,
                HarnessProbe {
                    availability: HarnessAvailability::ViaNpx,
                    command: "npx".to_string(),
                    args: "-y @zed-industries/codex-acp".to_string(),
                    ..Default::default()
                },
            )],
            blockbench: BlockbenchProbe::default(),
        };
        state.probe_in_flight = true;
        state.apply_probe_report(report.clone());
        assert!(!state.probe_in_flight);
        assert_eq!(state.custom_command, "npx", "untouched field follows the probe");

        state.custom_command = "C:/tools/my-codex-acp.exe".to_string();
        state.apply_probe_report(report);
        assert_eq!(state.custom_command, "C:/tools/my-codex-acp.exe", "user edits are kept");
    }

    #[test]
    fn model_catalog_live_list_config_model_and_selection_actions() {
        let mut state = AcpChatState::default();
        state.select_preset(AcpAgentPreset::Codex);

        // Offline catalog + config model inserted after "Default".
        state.harness_probes[AcpAgentPreset::Codex.index()].configured_model =
            Some("gpt-custom-1".to_string());
        let offline = state.models_for(AcpAgentPreset::Codex);
        assert_eq!(offline[0].id, HARNESS_DEFAULT_MODEL);
        assert_eq!(offline[1].id, "gpt-custom-1");
        assert!(offline[1].label.contains("config"));

        // Selecting while disconnected stores the choice without emitting actions.
        state.select_model("gpt-6.3-astra");
        assert_eq!(state.selected_model(AcpAgentPreset::Codex), "gpt-6.3-astra");
        assert!(state.pending_actions.is_empty());
        assert_eq!(state.selected_model_label(AcpAgentPreset::Codex), "GPT-6.3 Astra");
        match state.connect_action() {
            AcpUiAction::ConnectAgent { preset, model, .. } => {
                assert_eq!(preset, AcpAgentPreset::Codex);
                assert_eq!(model.as_deref(), Some("gpt-6.3-astra"));
            }
            other => panic!("unexpected action {other:?}"),
        }

        // Live session list overrides the offline catalog.
        state.connected_preset = Some(AcpAgentPreset::Codex);
        state.status = AcpConnectionStatus::Connected {
            agent_name: "codex".to_string(),
            session_id: "s1".to_string(),
        };
        state.set_live_models(
            AcpAgentPreset::Codex,
            vec![
                AcpModelOption::new("live-a", "Live A"),
                AcpModelOption::new("live-b", "Live B"),
            ],
            Some("live-a".to_string()),
        );
        let live = state.models_for(AcpAgentPreset::Codex);
        assert_eq!(live.len(), 3);
        assert_eq!(live[1].id, "live-a");

        state.select_model(HARNESS_DEFAULT_MODEL);
        assert_eq!(state.selected_model_label(AcpAgentPreset::Codex), "Default (Live A)");
        state.select_model("live-b");
        assert_eq!(
            state.take_actions(),
            vec![
                AcpUiAction::SetModel(HARNESS_DEFAULT_MODEL.to_string()),
                AcpUiAction::SetModel("live-b".to_string())
            ]
        );
        // Re-selecting the same model is a no-op.
        state.select_model("live-b");
        assert!(state.pending_actions.is_empty());

        state.clear_live_session();
        assert!(state.live_models.is_empty());
        assert_eq!(state.connected_preset, None);
        assert_eq!(state.models_for(AcpAgentPreset::Codex)[0].id, HARNESS_DEFAULT_MODEL);
    }

    #[test]
    fn blockbench_specs_cover_headless_npx_local_and_desktop() {
        let win = blockbench_headless_spec(None, "C:/proj", true);
        match &win {
            McpServerSpec::Stdio { name, command, args, .. } => {
                assert_eq!(name, BLOCKBENCH_MCP_SERVER_NAME);
                assert_eq!(command, "cmd");
                assert_eq!(args[..3], ["/c".to_string(), "npx".to_string(), "-y".to_string()]);
                assert!(args.contains(&BLOCKBENCH_MCP_NPX_PACKAGE.to_string()));
                assert_eq!(args[args.len() - 2..], ["--root".to_string(), "C:/proj".to_string()]);
            }
            McpServerSpec::Http { .. } => panic!("expected stdio"),
        }
        let unix = blockbench_headless_spec(None, "/proj", false);
        assert!(matches!(&unix, McpServerSpec::Stdio { command, .. } if command == "npx"));
        let local = blockbench_headless_spec(Some("blockbench-mcp"), "/proj", true);
        match local {
            McpServerSpec::Stdio { command, args, .. } => {
                assert_eq!(command, "blockbench-mcp");
                assert_eq!(args, vec!["--root".to_string(), "/proj".to_string()]);
            }
            McpServerSpec::Http { .. } => panic!("expected stdio"),
        }

        let mut state = AcpChatState::default();
        assert!(state.blockbench_mcp_spec("/proj").is_none(), "disabled by default");
        state.blockbench.enabled = true;
        let spec = state.blockbench_mcp_spec("/proj").expect("enabled");
        assert_eq!(spec.name(), BLOCKBENCH_MCP_SERVER_NAME);
        state.blockbench.root = "D:/models".to_string();
        match state.blockbench_mcp_spec("/proj").expect("enabled") {
            McpServerSpec::Stdio { args, .. } => assert_eq!(args.last().map(String::as_str), Some("D:/models")),
            McpServerSpec::Http { .. } => panic!("expected stdio"),
        }
        state.blockbench.transport = BlockbenchMcpTransport::DesktopPlugin;
        assert_eq!(
            state.blockbench_mcp_spec("/proj"),
            Some(McpServerSpec::Http {
                name: BLOCKBENCH_MCP_SERVER_NAME.to_string(),
                url: BLOCKBENCH_MCP_DESKTOP_URL.to_string(),
            })
        );
    }

    #[test]
    fn plan_updates_and_action_draining_work() {
        let mut state = AcpChatState {
            plan_expanded: false,
            ..Default::default()
        };
        state.set_plan(
            "",
            vec![ChatTaskItem {
                title: "Step A".to_string(),
                done: true,
                in_progress: false,
            }],
        );
        // First plan always expands.
        assert!(state.plan_expanded);
        state.plan_expanded = false;
        state.set_plan(
            "",
            vec![
                ChatTaskItem {
                    title: "Step A".to_string(),
                    done: true,
                    in_progress: false,
                },
                ChatTaskItem {
                    title: "Step B".to_string(),
                    done: false,
                    in_progress: true,
                },
            ],
        );
        assert!(!state.plan_expanded, "progress on same plan keeps collapse state");
        assert_eq!(state.completed_task_count(), 1);

        state.set_plan(
            "Cave Fall Short",
            vec![ChatTaskItem {
                title: "Build shaft".to_string(),
                done: true,
                in_progress: false,
            }],
        );
        assert!(state.plan_expanded);

        state.pending_actions.push(AcpUiAction::CaptureViewportSnapshot);
        state
            .pending_actions
            .push(AcpUiAction::LoadShowcaseSlug("narrative".to_string()));
        assert_eq!(state.take_actions().len(), 2);
        assert!(state.pending_actions.is_empty());
    }

    #[test]
    fn system_notes_and_unique_message_ids() {
        let mut state = AcpChatState::default();
        let initial_id = state.messages[0].id;
        state.push_system_note("Bridge listening on 127.0.0.1:47321");
        state.push_assistant_message("Hello from agent", Vec::new());
        assert_eq!(state.messages.len(), 3);
        assert_eq!(state.messages[1].role, ChatRole::System);
        assert!(state.messages[1].id > initial_id);
        assert!(state.messages[2].id > state.messages[1].id);
    }
}
