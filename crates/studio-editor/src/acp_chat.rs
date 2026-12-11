//! ACP (Agent Client Protocol) & Local Studio Director chat state model.
//!
//! Pure data and state transitions for MC Rust Studio's AI chat workspace, live
//! streaming responses, tool call badges, viewport screenshot strips, collapsible
//! task plans, and external RPC/MCP bridge configuration.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default loopback TCP port for MC Rust Studio's external RPC/MCP bridge.
pub const DEFAULT_ACP_BRIDGE_PORT: u16 = 47321;

/// Supported ACP agent connection presets selectable from the Studio AI chat drawer.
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

    /// Full human-readable preset label shown in the connection dropdown.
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

    /// Compact preset label suitable for status pills and the composer footer.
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

    /// Default CLI executable command for this ACP preset.
    pub fn default_command(self) -> &'static str {
        match self {
            Self::LocalDirector => "",
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude-code-acp",
            Self::Codex => "codex-acp",
            Self::GeminiCli => "gemini",
            Self::Custom => "",
        }
    }

    /// Default CLI arguments string for this ACP preset.
    pub fn default_args(self) -> &'static str {
        match self {
            Self::LocalDirector => "",
            Self::Antigravity => "--acp",
            Self::ClaudeCode => "",
            Self::Codex => "",
            Self::GeminiCli => "--experimental-acp",
            Self::Custom => "",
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
}

/// Author role of a conversation message in [`AcpChatState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    System,
    Tool,
}

/// One checklist item displayed in the collapsible Unity Spark-style Task Plan card.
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
    },
    DisconnectAgent,
    SendPrompt(String),
    CancelPrompt,
    CaptureViewportSnapshot,
    ClearConversation,
    LoadShowcaseSlug(String),
}

/// Full UI and conversation state for the MC Rust Studio AI/ACP Chat workspace.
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
    pub pending_actions: Vec<AcpUiAction>,
    next_msg_id: u64,
}

impl Default for AcpChatState {
    fn default() -> Self {
        let port = DEFAULT_ACP_BRIDGE_PORT;
        let welcome_text = format!(
            "Studio AI Director is ready. Describe a Minecraft scene, camera move, lighting mood, or playable beat.\n\n\
             - Local Studio Director: Type any prompt below or click a starter chip for immediate scene edits.\n\
             - External ACP Agents: Open ACP :{port} in the top bar to connect Antigravity, Claude Code, Codex, Gemini CLI, or a custom ACP server.\n\
             - Live Studio Bridge: External IDE agents can connect directly over 127.0.0.1:{port} using the copyable MCP config snippet."
        );

        let welcome_msg = ChatMessage {
            id: 1,
            role: ChatRole::Assistant,
            text: welcome_text,
            timestamp: "Ready".to_string(),
            tools: Vec::new(),
            screenshots: Vec::new(),
        };

        let initial_tasks = vec![
            ChatTaskItem {
                title: "Local Studio Director initialized for live scene editing".to_string(),
                done: true,
                in_progress: false,
            },
            ChatTaskItem {
                title: format!("RPC/MCP bridge configured on 127.0.0.1:{port}"),
                done: true,
                in_progress: false,
            },
            ChatTaskItem {
                title: "Describe your next scene, animation, or attach an ACP agent".to_string(),
                done: false,
                in_progress: true,
            },
        ];

        Self {
            sub_tab: AiChatSubTab::Chat,
            preset: AcpAgentPreset::LocalDirector,
            custom_command: String::new(),
            custom_args: String::new(),
            status: AcpConnectionStatus::LocalReady,
            bridge_port: port,
            bridge_listening: false,
            busy: false,
            streaming_buffer: String::new(),
            last_activity_pill: String::new(),
            task_plan_title: "Studio AI Workspace Ready".to_string(),
            tasks: initial_tasks,
            plan_expanded: true,
            messages: vec![welcome_msg],
            draft_prompt: String::new(),
            connect_drawer_open: false,
            pending_actions: Vec::new(),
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

    /// Returns a clean, copyable JSON MCP server configuration snippet targeting the
    /// live MC Rust Studio MCP bridge on `self.bridge_port`.
    pub fn mcp_config_snippet(&self) -> String {
        format!(
            "{{\n  \"mcpServers\": {{\n    \"mc-rust-studio\": {{\n      \"command\": \"studio-engine.exe\",\n      \"args\": [\n        \"--mcp-bridge\",\n        \"--acp-port\",\n        \"{}\"\n      ]\n    }}\n  }}\n}}",
            self.bridge_port
        )
    }

    /// Selects an [`AcpAgentPreset`] and fills `custom_command` and `custom_args` cleanly.
    pub fn select_preset(&mut self, preset: AcpAgentPreset) {
        self.preset = preset;
        self.custom_command = preset.default_command().to_string();
        self.custom_args = preset.default_args().to_string();
        if preset == AcpAgentPreset::LocalDirector && !self.status.is_connected() {
            self.status = AcpConnectionStatus::LocalReady;
        }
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
        assert_eq!(AcpAgentPreset::LocalDirector.default_args(), "");

        assert_eq!(AcpAgentPreset::Antigravity.label(), "Antigravity ACP");
        assert_eq!(AcpAgentPreset::Antigravity.default_command(), "antigravity");
        assert_eq!(AcpAgentPreset::Antigravity.default_args(), "--acp");

        assert_eq!(AcpAgentPreset::ClaudeCode.label(), "Claude Code ACP");
        assert_eq!(AcpAgentPreset::ClaudeCode.default_command(), "claude-code-acp");
        assert_eq!(AcpAgentPreset::ClaudeCode.default_args(), "");

        assert_eq!(AcpAgentPreset::Codex.label(), "Codex ACP");
        assert_eq!(AcpAgentPreset::Codex.default_command(), "codex-acp");
        assert_eq!(AcpAgentPreset::Codex.default_args(), "");

        assert_eq!(AcpAgentPreset::GeminiCli.label(), "Gemini CLI ACP");
        assert_eq!(AcpAgentPreset::GeminiCli.default_command(), "gemini");
        assert_eq!(AcpAgentPreset::GeminiCli.default_args(), "--experimental-acp");

        assert_eq!(AcpAgentPreset::Custom.label(), "Custom ACP Command");
        assert_eq!(AcpAgentPreset::Custom.default_command(), "");
        assert_eq!(AcpAgentPreset::Custom.default_args(), "");

        for preset in AcpAgentPreset::ALL {
            assert!(preset.label().is_ascii());
            assert!(preset.short_label().is_ascii());
            assert!(preset.default_command().is_ascii());
            assert!(preset.default_args().is_ascii());

            let json = serde_json::to_string(&preset).expect("preset must serialize");
            let back: AcpAgentPreset = serde_json::from_str(&json).expect("preset must deserialize");
            assert_eq!(back, preset);
        }
    }

    #[test]
    fn connection_status_short_labels_and_is_connected() {
        assert!(!AcpConnectionStatus::LocalReady.is_connected());
        assert_eq!(AcpConnectionStatus::LocalReady.short_label(), "Local Ready");

        assert!(!AcpConnectionStatus::Disconnected.is_connected());
        assert_eq!(AcpConnectionStatus::Disconnected.short_label(), "Disconnected");

        assert!(!AcpConnectionStatus::Starting.is_connected());
        assert_eq!(AcpConnectionStatus::Starting.short_label(), "Connecting...");

        let connected = AcpConnectionStatus::Connected {
            agent_name: "Claude Code".to_string(),
            session_id: "sess-123".to_string(),
        };
        assert!(connected.is_connected());
        assert_eq!(connected.short_label(), "Connected: Claude Code");

        let err = AcpConnectionStatus::Error("spawn failed".to_string());
        assert!(!err.is_connected());
        assert_eq!(err.short_label(), "Error: spawn failed");
    }

    #[test]
    fn default_state_seeds_ascii_welcome_and_initial_plan() {
        let state = AcpChatState::default();
        assert_eq!(state.sub_tab, AiChatSubTab::Chat);
        assert_eq!(state.preset, AcpAgentPreset::LocalDirector);
        assert_eq!(state.status, AcpConnectionStatus::LocalReady);
        assert_eq!(state.bridge_port, 47321);
        assert!(!state.busy);
        assert!(state.plan_expanded);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].role, ChatRole::Assistant);
        assert!(state.messages[0].text.is_ascii());
        assert!(state.messages[0].text.contains("127.0.0.1:47321"));
        assert!(!state.tasks.is_empty());
        assert!(state.task_plan_title.is_ascii());
        for task in &state.tasks {
            assert!(task.title.is_ascii());
        }
    }

    #[test]
    fn streaming_tools_and_screenshots_merge_cleanly_into_turn() {
        let mut state = AcpChatState::default();
        state.clear_conversation();
        assert!(state.messages.is_empty());

        state.push_user_message("Build a dramatic cave entrance");
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].role, ChatRole::User);

        state.busy = true;
        state.record_tool_call("set_blocks", "142 blocks", true);
        state.record_screenshot("shots/cave_01.png", "Cave Entrance");
        assert_eq!(state.messages.len(), 2);
        assert_eq!(state.messages[1].role, ChatRole::Assistant);
        assert_eq!(state.messages[1].tools.len(), 1);
        assert_eq!(state.messages[1].screenshots.len(), 1);
        assert!(state.last_activity_pill.contains("set_blocks"));

        state.append_stream_chunk("Carved a mossy cave ");
        state.append_stream_chunk("with lantern glow.");
        assert_eq!(
            state.streaming_buffer,
            "Carved a mossy cave with lantern glow."
        );

        state.finish_stream();
        assert!(!state.busy);
        assert!(state.streaming_buffer.is_empty());
        assert!(state.last_activity_pill.is_empty());
        assert_eq!(state.messages.len(), 2);
        assert_eq!(
            state.messages[1].text,
            "Carved a mossy cave with lantern glow."
        );
        assert_eq!(state.messages[1].tools.len(), 1);
        assert_eq!(state.messages[1].screenshots.len(), 1);
    }

    #[test]
    fn select_preset_and_mcp_snippet_are_valid() {
        let mut state = AcpChatState {
            bridge_port: 48111,
            ..Default::default()
        };

        state.select_preset(AcpAgentPreset::GeminiCli);
        assert_eq!(state.preset, AcpAgentPreset::GeminiCli);
        assert_eq!(state.custom_command, "gemini");
        assert_eq!(state.custom_args, "--experimental-acp");

        state.select_preset(AcpAgentPreset::Custom);
        assert_eq!(state.preset, AcpAgentPreset::Custom);
        assert_eq!(state.custom_command, "");
        assert_eq!(state.custom_args, "");

        let snippet = state.mcp_config_snippet();
        assert!(snippet.is_ascii());
        let parsed: serde_json::Value =
            serde_json::from_str(&snippet).expect("mcp_config_snippet must be valid JSON");
        let server = &parsed["mcpServers"]["mc-rust-studio"];
        assert_eq!(server["command"], "studio-engine.exe");
        assert_eq!(server["args"][0], "--mcp-bridge");
        assert_eq!(server["args"][1], "--acp-port");
        assert_eq!(server["args"][2], "48111");
    }

    #[test]
    fn plan_updates_and_action_draining_work() {
        let mut state = AcpChatState {
            plan_expanded: false,
            ..Default::default()
        };

        // Updating progress on the same plan title preserves collapse state.
        let same_title = state.task_plan_title.clone();
        state.set_plan(
            same_title,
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
        assert!(!state.plan_expanded);
        assert_eq!(state.completed_task_count(), 1);

        // Starting a new plan title expands automatically.
        state.set_plan(
            "Cave Fall Short",
            vec![ChatTaskItem {
                title: "Build shaft".to_string(),
                done: true,
                in_progress: false,
            }],
        );
        assert!(state.plan_expanded);
        assert_eq!(state.completed_task_count(), 1);

        state.pending_actions.push(AcpUiAction::CaptureViewportSnapshot);
        state
            .pending_actions
            .push(AcpUiAction::LoadShowcaseSlug("narrative".to_string()));
        let drained = state.take_actions();
        assert_eq!(drained.len(), 2);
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
