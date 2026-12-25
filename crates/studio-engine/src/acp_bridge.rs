//! MC Rust Studio V14 — ACP Client, Live Localhost RPC/HTTP Control Server,
//! Standard MCP Stdio Bridge, and Built-In Local Studio Director.
//!
//! Pure Rust (`#![forbid(unsafe_code)]`) with zero new crate dependencies
//! (`std`, `serde`, and `serde_json` only).
//!
//! # Architecture
//! 1. [`StudioControlServer`] — Binds `127.0.0.1:<port>` (default `47321`, automatic
//!    ephemeral fallback) and accepts both **HTTP/1.1** (`GET /health`, `GET /tools`,
//!    `POST /rpc`) and **raw newline-delimited JSON-RPC 2.0 TCP** connections,
//!    bridging them non-blockingly into the Studio main loop via [`ControlRpcRequest`].
//! 2. [`studio_mcp_tool_definitions`] — Full 15-tool MCP-compliant JSON Schema catalog
//!    covering world edits, actors, animation keyframes, cameras, volumetric lights,
//!    particles, Minecraft 26.3 entities, environment/Post-FX, timeline cues, playback,
//!    showcases, viewport capture, and AI Chat pane updates.
//! 3. [`AcpAgentClient`] — Authentic Agent Client Protocol (ACP) stdio client over
//!    newline-delimited JSON-RPC 2.0 (`initialize` -> `session/new` with the Studio
//!    `--mcp-bridge` server -> `session/prompt`, `session/update`, `session/cancel`,
//!    and automatic `session/request_permission` handling).
//! 4. [`run_mcp_stdio_bridge`] & [`run_acp_cli_call`] — Standard MCP stdio server
//!    (`protocolVersion: "2024-11-05"`) and one-shot CLI RPC client forwarding calls
//!    over localhost TCP to the running Studio window.
//! 5. [`plan_local_director_prompt`] — Zero-external-CLI built-in Local Studio Director
//!    translating natural Spanish & English prompts into executable Studio RPC plans.

#![forbid(unsafe_code)]
#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use studio_editor::acp_chat::{HARNESS_DEFAULT_MODEL, McpServerSpec, STUDIO_MCP_SERVER_NAME};

// ============================================================================
// Constants & Shared Limits
// ============================================================================

/// Default localhost TCP/HTTP port for the live Studio Control Server.
pub const DEFAULT_ACP_BRIDGE_PORT: u16 = 47321;

/// Workspace-relative path where a live Studio instance publishes its bridge port & PID.
pub const STUDIO_ACP_DISCOVERY_REL: &str = ".local/studio_acp.json";

/// Maximum wait time for the Studio main loop to answer a single RPC request.
const RPC_REPLY_TIMEOUT: Duration = Duration::from_secs(8);

/// Maximum size of a single JSON-RPC / HTTP header line (4 MiB).
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// Maximum size of an HTTP `POST /rpc` request body (8 MiB).
const MAX_HTTP_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Maximum number of HTTP headers accepted per connection.
const MAX_HTTP_HEADERS: usize = 128;

/// Maximum concurrent client worker threads served by [`StudioControlServer`].
const MAX_CONCURRENT_CONNECTIONS: usize = 32;

/// Maximum number of trailing stderr lines buffered for ACP subprocess diagnostics.
const MAX_STDERR_TAIL_LINES: usize = 12;

/// MCP `initialize` instructions telling connected agents how to drive MCBOX and
/// how to combine it with the Blockbench headless MCP server.
pub const STUDIO_MCP_INSTRUCTIONS: &str = "MCBOX live studio bridge. Use studio_get_state first to inspect the scene. \
Edit blocks, actors, lights, cameras and the timeline with the studio_* tools; changes appear live in the 3D viewport. \
Blockbench workflow: when a `blockbench` MCP server is also connected, model complex props/creatures there \
(cubes, groups/bones, textures), save the .bbmodel inside the project root, then call studio_import_bbmodel with that \
path to place it, and studio_keyframe_bbmodel to animate its bones (bone names = Blockbench group names). \
Use studio_capture_viewport to verify results visually.";

// ============================================================================
// 1. Live Localhost Studio Control Server (`StudioControlServer`)
// ============================================================================

/// A single JSON-RPC 2.0 invocation delivered from [`StudioControlServer`] to
/// the MC Rust Studio main thread for deterministic frame-safe execution.
#[derive(Debug)]
pub struct ControlRpcRequest {
    /// Dotted Studio RPC method name (for example `"studio.get_state"`).
    pub method: String,
    /// Structured JSON parameter payload (always normalized to a JSON value).
    pub params: Value,
    /// One-shot bounded channel used by the main loop to send the result back.
    pub reply_tx: mpsc::SyncSender<Result<Value, String>>,
}

/// Live localhost HTTP/1.1 + raw NDJSON JSON-RPC 2.0 server embedded inside
/// MC Rust Studio so external agents, `--mcp-bridge`, and `--acp-call` can
/// inspect and direct the running Studio window in real time.
pub struct StudioControlServer {
    port: u16,
    rx: mpsc::Receiver<ControlRpcRequest>,
    shutdown: Arc<AtomicBool>,
    discovery_path: Option<PathBuf>,
    listener_thread: Option<JoinHandle<()>>,
}

impl StudioControlServer {
    /// Starts the localhost Studio Control Server on `127.0.0.1:<preferred_port>`,
    /// automatically falling back to an OS-assigned ephemeral port (`127.0.0.1:0`)
    /// if `preferred_port` is already occupied.
    ///
    /// When `discovery_path` is provided, writes a discovery JSON document
    /// `{ "host": "127.0.0.1", "port": ..., "pid": ..., "protocol": "jsonrpc-2.0" }`,
    /// creating parent directories as needed.
    pub fn start(
        preferred_port: u16,
        discovery_path: Option<PathBuf>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", preferred_port))
            .or_else(|_| TcpListener::bind(("127.0.0.1", 0)))
            .map_err(|err| {
                format!(
                    "Failed to bind StudioControlServer on 127.0.0.1:{preferred_port} or ephemeral port: {err}"
                )
            })?;

        let actual_port = listener
            .local_addr()
            .map_err(|err| format!("Failed to query StudioControlServer local address: {err}"))?
            .port();

        if let Some(ref path) = discovery_path {
            write_discovery_file(path, actual_port)?;
        }

        let (tx, rx) = mpsc::channel::<ControlRpcRequest>();
        let shutdown = Arc::new(AtomicBool::new(false));
        let active_connections = Arc::new(AtomicUsize::new(0));

        let thread_shutdown = Arc::clone(&shutdown);
        let thread_active = Arc::clone(&active_connections);
        let listener_thread = thread::Builder::new()
            .name("studio-control-server".to_string())
            .spawn(move || {
                run_control_listener(
                    listener,
                    actual_port,
                    tx,
                    thread_shutdown,
                    thread_active,
                );
            })
            .map_err(|err| format!("Failed to spawn StudioControlServer listener thread: {err}"))?;

        Ok(Self {
            port: actual_port,
            rx,
            shutdown,
            discovery_path,
            listener_thread: Some(listener_thread),
        })
    }

    /// Returns the actual bound localhost TCP port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Returns the configured discovery file path, if any.
    pub fn discovery_path(&self) -> Option<&Path> {
        self.discovery_path.as_deref()
    }

    /// Non-blockingly drains the next queued [`ControlRpcRequest`] on the main thread.
    pub fn try_recv(&self) -> Option<ControlRpcRequest> {
        self.rx.try_recv().ok()
    }
}

impl Drop for StudioControlServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);

        // Nudge the blocking `accept()` loop with a short loopback connect so the
        // listener thread wakes up and exits immediately without polling.
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(150));

        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }

        if let Some(ref path) = self.discovery_path {
            remove_discovery_file_if_owned(path, std::process::id());
        }
    }
}

fn write_discovery_file(path: &Path, port: u16) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "Failed to create discovery directory `{}`: {err}",
                parent.display()
            )
        })?;
    }

    let payload = json!({
        "host": "127.0.0.1",
        "port": port,
        "pid": std::process::id(),
        "protocol": "jsonrpc-2.0"
    });
    let serialized = serde_json::to_string_pretty(&payload)
        .map_err(|err| format!("Failed to serialize discovery JSON: {err}"))?;

    fs::write(path, serialized).map_err(|err| {
        format!(
            "Failed to write Studio ACP discovery file `{}`: {err}",
            path.display()
        )
    })
}

fn remove_discovery_file_if_owned(path: &Path, expected_pid: u32) {
    let Ok(contents) = fs::read_to_string(path) else {
        return;
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&contents) else {
        return;
    };
    if parsed.get("pid").and_then(Value::as_u64) == Some(u64::from(expected_pid)) {
        let _ = fs::remove_file(path);
    }
}

fn run_control_listener(
    listener: TcpListener,
    port: u16,
    req_tx: mpsc::Sender<ControlRpcRequest>,
    shutdown: Arc<AtomicBool>,
    active_connections: Arc<AtomicUsize>,
) {
    for incoming in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let stream = match incoming {
            Ok(stream) => stream,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
                continue;
            }
        };

        if shutdown.load(Ordering::SeqCst) {
            break;
        }

        let prev = active_connections.fetch_add(1, Ordering::SeqCst);
        if prev >= MAX_CONCURRENT_CONNECTIONS {
            active_connections.fetch_sub(1, Ordering::SeqCst);
            let mut stream = stream;
            let _ = write_http_json(
                &mut stream,
                "503 Service Unavailable",
                &json!({ "ok": false, "error": "Too many concurrent Studio control connections" }),
            );
            continue;
        }

        let worker_tx = req_tx.clone();
        let worker_shutdown = Arc::clone(&shutdown);
        let worker_active = Arc::clone(&active_connections);
        let spawn_result = thread::Builder::new()
            .name("studio-control-conn".to_string())
            .spawn(move || {
                struct ActiveGuard(Arc<AtomicUsize>);
                impl Drop for ActiveGuard {
                    fn drop(&mut self) {
                        self.0.fetch_sub(1, Ordering::SeqCst);
                    }
                }
                let _guard = ActiveGuard(worker_active);
                handle_control_connection(stream, port, &worker_tx, &worker_shutdown);
            });

        if spawn_result.is_err() {
            active_connections.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

fn handle_control_connection(
    stream: TcpStream,
    port: u16,
    req_tx: &mpsc::Sender<ControlRpcRequest>,
    shutdown: &AtomicBool,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_nodelay(true);

    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut writer = stream;

    let mut first_line = String::new();
    match read_bounded_line(&mut reader, &mut first_line, MAX_LINE_BYTES) {
        Ok(0) | Err(_) => return,
        Ok(_) => {}
    }

    let trimmed = first_line.trim();
    if trimmed.is_empty() {
        return;
    }

    if trimmed.starts_with('{') {
        handle_raw_ndjson_rpc_session(trimmed, &mut reader, &mut writer, req_tx, shutdown);
    } else {
        handle_http_request(trimmed, &mut reader, &mut writer, port, req_tx);
    }
}

fn handle_raw_ndjson_rpc_session(
    first_trimmed_line: &str,
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    req_tx: &mpsc::Sender<ControlRpcRequest>,
    shutdown: &AtomicBool,
) {
    let mut current = first_trimmed_line.to_string();
    loop {
        if !current.is_empty() {
            let response = match serde_json::from_str::<Value>(&current) {
                Ok(val) => dispatch_jsonrpc_value(&val, req_tx),
                Err(err) => jsonrpc_error(Value::Null, -32700, format!("Parse error: {err}")),
            };
            if write_ndjson_line(writer, &response).is_err() {
                break;
            }
        }

        if shutdown.load(Ordering::SeqCst) {
            break;
        }

        current.clear();
        match read_bounded_line(reader, &mut current, MAX_LINE_BYTES) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let next_trimmed = current.trim().to_string();
                current = next_trimmed;
            }
        }
    }
}

fn handle_http_request(
    request_line: &str,
    reader: &mut BufReader<TcpStream>,
    writer: &mut TcpStream,
    port: u16,
    req_tx: &mpsc::Sender<ControlRpcRequest>,
) {
    let mut parts = request_line.split_whitespace();
    let Some(http_method) = parts.next() else {
        let _ = write_http_json(
            writer,
            "400 Bad Request",
            &json!({ "ok": false, "error": "Malformed HTTP request line" }),
        );
        return;
    };
    let Some(raw_target) = parts.next() else {
        let _ = write_http_json(
            writer,
            "400 Bad Request",
            &json!({ "ok": false, "error": "Missing HTTP request target" }),
        );
        return;
    };
    let path = raw_target.split('?').next().unwrap_or(raw_target);

    // Parse headers until the blank line separating headers and body.
    let mut content_length: usize = 0;
    let mut is_chunked = false;
    let mut header_line = String::new();
    for header_idx in 0..=MAX_HTTP_HEADERS {
        if header_idx == MAX_HTTP_HEADERS {
            let _ = write_http_json(
                writer,
                "431 Request Header Fields Too Large",
                &json!({ "ok": false, "error": "Too many HTTP headers" }),
            );
            return;
        }
        match read_bounded_line(reader, &mut header_line, 64 * 1024) {
            Ok(0) => break,
            Ok(_) => {
                let line = header_line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':') {
                    let header_name = name.trim();
                    if header_name.eq_ignore_ascii_case("content-length") {
                        match value.trim().parse::<usize>() {
                            Ok(len) => content_length = len,
                            Err(_) => {
                                let _ = write_http_json(
                                    writer,
                                    "400 Bad Request",
                                    &json!({ "ok": false, "error": "Invalid Content-Length header" }),
                                );
                                return;
                            }
                        }
                    } else if header_name.eq_ignore_ascii_case("transfer-encoding")
                        && value.to_ascii_lowercase().contains("chunked")
                    {
                        is_chunked = true;
                    }
                }
            }
            Err(_) => return,
        }
    }

    if !is_chunked && content_length > MAX_HTTP_BODY_BYTES {
        let _ = write_http_json(
            writer,
            "413 Payload Too Large",
            &json!({ "ok": false, "error": "HTTP request body exceeds 8 MiB limit" }),
        );
        return;
    }

    match (http_method, path) {
        ("OPTIONS", _) => {
            let _ = write_http_response(writer, "204 No Content", "text/plain; charset=utf-8", &[]);
        }
        ("GET", "/health") => {
            let tool_names: Vec<String> = studio_mcp_tool_definitions()
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let payload = json!({
                "ok": true,
                "port": port,
                "pid": std::process::id(),
                "protocol": "jsonrpc-2.0",
                "tool_count": tool_names.len(),
                "tools": tool_names,
            });
            let _ = write_http_json(writer, "200 OK", &payload);
        }
        ("GET", "/tools") => {
            let payload = json!({
                "tools": studio_mcp_tool_definitions(),
            });
            let _ = write_http_json(writer, "200 OK", &payload);
        }
        ("POST", "/rpc") => {
            let body = if is_chunked {
                match read_chunked_http_body(reader, MAX_HTTP_BODY_BYTES) {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        let _ = write_http_json(
                            writer,
                            "400 Bad Request",
                            &jsonrpc_error(
                                Value::Null,
                                -32700,
                                format!("Failed to read chunked HTTP body: {err}"),
                            ),
                        );
                        return;
                    }
                }
            } else {
                let mut buf = vec![0u8; content_length];
                if content_length > 0 && reader.read_exact(&mut buf).is_err() {
                    let _ = write_http_json(
                        writer,
                        "400 Bad Request",
                        &jsonrpc_error(Value::Null, -32700, "Failed to read HTTP request body"),
                    );
                    return;
                }
                buf
            };
            match serde_json::from_slice::<Value>(&body) {
                Ok(rpc_value) => {
                    let response = dispatch_jsonrpc_value(&rpc_value, req_tx);
                    let _ = write_http_json(writer, "200 OK", &response);
                }
                Err(err) => {
                    let _ = write_http_json(
                        writer,
                        "400 Bad Request",
                        &jsonrpc_error(Value::Null, -32700, format!("Invalid JSON body: {err}")),
                    );
                }
            }
        }
        _ => {
            let _ = write_http_json(
                writer,
                "404 Not Found",
                &json!({
                    "ok": false,
                    "error": format!("Unknown route `{http_method} {path}`"),
                    "routes": ["GET /health", "GET /tools", "POST /rpc"]
                }),
            );
        }
    }
}

fn dispatch_jsonrpc_value(
    request: &Value,
    req_tx: &mpsc::Sender<ControlRpcRequest>,
) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let Some(obj) = request.as_object() else {
        return jsonrpc_error(id, -32600, "Invalid Request: expected JSON object");
    };
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return jsonrpc_error(id, -32600, "Invalid Request: missing string `method`");
    };
    if method.trim().is_empty() {
        return jsonrpc_error(id, -32600, "Invalid Request: `method` cannot be empty");
    }
    let params = obj
        .get("params")
        .cloned()
        .filter(|v| !v.is_null())
        .unwrap_or_else(|| json!({}));

    let (reply_tx, reply_rx) = mpsc::sync_channel::<Result<Value, String>>(1);
    let rpc_req = ControlRpcRequest {
        method: method.to_string(),
        params,
        reply_tx,
    };

    if req_tx.send(rpc_req).is_err() {
        return jsonrpc_error(id, -32000, "Studio control loop is shutting down");
    }

    match reply_rx.recv_timeout(RPC_REPLY_TIMEOUT) {
        Ok(Ok(result)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        }),
        Ok(Err(err_msg)) => jsonrpc_error(id, -32000, err_msg),
        Err(mpsc::RecvTimeoutError::Timeout) => jsonrpc_error(
            id,
            -32001,
            format!(
                "Timed out waiting {}s for MC Rust Studio main thread to execute `{method}`",
                RPC_REPLY_TIMEOUT.as_secs()
            ),
        ),
        Err(mpsc::RecvTimeoutError::Disconnected) => jsonrpc_error(
            id,
            -32000,
            format!("MC Rust Studio dropped RPC request `{method}` without replying"),
        ),
    }
}

fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

fn write_http_json(writer: &mut TcpStream, status: &str, value: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(value)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    write_http_response(writer, status, "application/json; charset=utf-8", &body)
}

fn write_http_response(
    writer: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Connection: close\r\n\
         \r\n",
        body.len()
    );
    writer.write_all(header.as_bytes())?;
    if !body.is_empty() {
        writer.write_all(body)?;
    }
    writer.flush()
}

fn write_ndjson_line<W: Write>(writer: &mut W, value: &Value) -> io::Result<()> {
    let mut encoded = serde_json::to_string(value)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    encoded.push('\n');
    writer.write_all(encoded.as_bytes())?;
    writer.flush()
}

fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    buf: &mut String,
    max_bytes: usize,
) -> io::Result<usize> {
    buf.clear();
    let n = reader
        .by_ref()
        .take((max_bytes + 1) as u64)
        .read_line(buf)?;
    if n > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Line exceeded maximum allowed size of {max_bytes} bytes"),
        ));
    }
    Ok(n)
}

fn read_chunked_http_body<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut size_line = String::new();
    loop {
        let n = read_bounded_line(reader, &mut size_line, 1024)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Unexpected EOF reading chunk size",
            ));
        }
        let hex_part = size_line
            .trim()
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(hex_part, 16).map_err(|err| {
            io::Error::new(io::ErrorKind::InvalidData, format!("Invalid chunk size: {err}"))
        })?;
        if chunk_len == 0 {
            // Drain trailing CRLF / empty trailer line.
            let _ = read_bounded_line(reader, &mut size_line, 1024);
            break;
        }
        if out.len().saturating_add(chunk_len) > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Chunked HTTP body exceeds maximum allowed size",
            ));
        }
        let start = out.len();
        out.resize(start + chunk_len, 0);
        reader.read_exact(&mut out[start..])?;
        // Consume trailing CRLF after chunk payload.
        let _ = read_bounded_line(reader, &mut size_line, 64)?;
    }
    Ok(out)
}

// ============================================================================
// 2. Full 15-Tool Studio MCP Tool Catalog
// ============================================================================

/// Maps an MCP tool name (`studio_set_blocks`) to its canonical Studio JSON-RPC
/// method name (`studio.set_blocks`). Already-dotted method names pass through
/// untouched.
pub fn mcp_tool_name_to_rpc_method(tool_name: &str) -> String {
    match tool_name {
        "studio_get_state" => "studio.get_state".to_string(),
        "studio_set_blocks" => "studio.set_blocks".to_string(),
        "studio_fill_box" => "studio.fill_box".to_string(),
        "studio_spawn_actor" => "studio.spawn_actor".to_string(),
        "studio_keyframe_actor" => "studio.keyframe_actor".to_string(),
        "studio_keyframe_camera" => "studio.keyframe_camera".to_string(),
        "studio_add_light" => "studio.add_light".to_string(),
        "studio_add_particle_emitter" => "studio.add_particle_emitter".to_string(),
        "studio_spawn_entity" => "studio.spawn_entity".to_string(),
        "studio_set_environment" => "studio.set_environment".to_string(),
        "studio_add_timeline_event" => "studio.add_timeline_event".to_string(),
        "studio_playback" => "studio.playback".to_string(),
        "studio_load_showcase" => "studio.load_showcase".to_string(),
        "studio_capture_viewport" => "studio.capture_viewport".to_string(),
        "studio_post_chat_update" => "studio.post_chat_update".to_string(),
        "studio_list_sounds" => "studio.list_sounds".to_string(),
        "studio_add_audio_clip" => "studio.add_audio_clip".to_string(),
        "studio_remove_audio_clip" => "studio.remove_audio_clip".to_string(),
        "studio_override_sfx" => "studio.override_sfx".to_string(),
        "studio_list_imported_mods" => "studio.list_imported_mods".to_string(),
        "studio_import_java_mod" => "studio.import_java_mod".to_string(),
        "studio_list_mod_behaviors" => "studio.list_mod_behaviors".to_string(),
        "studio_attach_mod_behavior" => "studio.attach_mod_behavior".to_string(),
        "studio_interact_block" => "studio.interact_block".to_string(),
        "studio_analyze_mod_subsystems" => "studio.analyze_mod_subsystems".to_string(),
        "studio_scaffold_wasm_mod" => "studio.scaffold_wasm_mod".to_string(),
        "studio_open_mod_appliance" => "studio.open_mod_appliance".to_string(),
        "studio_list_schematics" => "studio.list_schematics".to_string(),
        "studio_capture_schematic" => "studio.capture_schematic".to_string(),
        "studio_paste_schematic" => "studio.paste_schematic".to_string(),
        "studio_create_world" => "studio.create_world".to_string(),
        "studio_import_bbmodel" => "studio.import_bbmodel".to_string(),
        "studio_keyframe_bbmodel" => "studio.keyframe_bbmodel".to_string(),
        "studio_add_trigger" => "studio.add_trigger".to_string(),
        "studio_add_dialogue" => "studio.add_dialogue".to_string(),
        "studio_configure_gameplay" => "studio.configure_gameplay".to_string(),
        "studio_save_project" => "studio.save_project".to_string(),
        other => {
            if let Some(rest) = other.strip_prefix("studio_") {
                format!("studio.{rest}")
            } else {
                other.to_string()
            }
        }
    }
}

/// Returns the complete MCP-compliant JSON array of all 37 MC Rust Studio tools
/// (`name`, `description`, and JSON Schema `inputSchema`).
pub fn studio_mcp_tool_definitions() -> Value {
    let vec3_number = || {
        json!({
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3
        })
    };

    let mut tools = json!([
        {
            "name": "studio_get_state",
            "description": "Inspect the active MC Rust Studio project, workspace, play mode, camera, rigged actors, dynamic lights, particle emitters, triggers, timeline duration/time, and live Minecraft entities (RPC: studio.get_state).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_world_edits": {
                        "type": "boolean",
                        "description": "Optional flag to include the full list of recorded sequence.world_edits block mutations."
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_set_blocks",
            "description": "Place or break individual blocks live in the Horizon Minecraft 26.3 world and record them in sequence.world_edits (RPC: studio.set_blocks).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "edits": {
                        "type": "array",
                        "description": "Ordered list of block placements or breaks.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "x": { "type": "integer", "description": "World block X coordinate." },
                                "y": { "type": "integer", "description": "World block Y coordinate." },
                                "z": { "type": "integer", "description": "World block Z coordinate." },
                                "block": {
                                    "type": "string",
                                    "description": "Minecraft 26.3 block identifier (for example 'minecraft:stone', 'minecraft:oak_sign', or 'minecraft:air')."
                                }
                            },
                            "required": ["x", "y", "z", "block"]
                        }
                    }
                },
                "required": ["edits"]
            }
        },
        {
            "name": "studio_fill_box",
            "description": "Fill or hollow out an axis-aligned 3D box of blocks live in Horizon and record the edits in sequence.world_edits (RPC: studio.fill_box).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "min": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Minimum corner [x, y, z] of the box (inclusive)."
                    },
                    "max": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Maximum corner [x, y, z] of the box (inclusive)."
                    },
                    "block": {
                        "type": "string",
                        "description": "Minecraft 26.3 block identifier (for example 'minecraft:deepslate_bricks' or 'minecraft:air')."
                    },
                    "hollow": {
                        "type": "boolean",
                        "description": "When true, only the outer shell faces of the box are filled and the interior is left untouched."
                    }
                },
                "required": ["min", "max", "block"]
            }
        },
        {
            "name": "studio_spawn_actor",
            "description": "Add a rigged animated Minecraft character actor to the active Studio sequence (RPC: studio.spawn_actor).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Unique display name for the actor (for example 'Steve' or 'Alex')."
                    },
                    "skin": {
                        "type": "string",
                        "enum": ["steve", "alex", "kai", "ari", "noor", "sunny", "zuri", "makena", "efe"],
                        "description": "Default Minecraft character skin preset."
                    },
                    "position": vec3_number(),
                    "yaw_deg": {
                        "type": "number",
                        "description": "Optional initial facing yaw angle in degrees."
                    }
                },
                "required": ["name", "skin", "position"]
            }
        },
        {
            "name": "studio_keyframe_actor",
            "description": "Keyframe an actor's root transform (position, yaw_deg) or a specific rigged bone rotation/bend at time_s (RPC: studio.keyframe_actor).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "actor": {
                        "type": "string",
                        "description": "Target actor name (or actor ID) in the active sequence."
                    },
                    "time_s": {
                        "type": "number",
                        "description": "Timeline timestamp in seconds."
                    },
                    "position": vec3_number(),
                    "yaw_deg": {
                        "type": "number",
                        "description": "Optional root yaw rotation in degrees."
                    },
                    "bone": {
                        "type": "string",
                        "enum": ["head", "torso", "left_arm", "right_arm", "left_leg", "right_leg"],
                        "description": "Optional rigged character bone to pose."
                    },
                    "rot_deg": vec3_number(),
                    "bend_deg": {
                        "type": "number",
                        "description": "Optional joint bend angle in degrees for limbs or torso."
                    }
                },
                "required": ["actor", "time_s"]
            }
        },
        {
            "name": "studio_keyframe_camera",
            "description": "Add or update a Director sequence camera keyframe at time_s (RPC: studio.keyframe_camera).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_s": {
                        "type": "number",
                        "description": "Timeline timestamp in seconds."
                    },
                    "position": vec3_number(),
                    "target": vec3_number(),
                    "fov_deg": {
                        "type": "number",
                        "description": "Optional vertical field of view in degrees."
                    },
                    "roll_deg": {
                        "type": "number",
                        "description": "Optional Dutch-angle camera roll in degrees."
                    },
                    "cut": {
                        "type": "boolean",
                        "description": "When true, creates a hard editorial cut instead of smooth spline interpolation."
                    }
                },
                "required": ["time_s", "position", "target"]
            }
        },
        {
            "name": "studio_add_light",
            "description": "Add a dynamic cinematic point light or volumetric cone spotlight to the 3D scene (RPC: studio.add_light).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Display label for the light source."
                    },
                    "kind": {
                        "type": "string",
                        "enum": ["point", "spot"],
                        "description": "Light type: omnidirectional 'point' or directional 'spot'."
                    },
                    "position": vec3_number(),
                    "direction": vec3_number(),
                    "color_rgb": vec3_number(),
                    "range": {
                        "type": "number",
                        "description": "Effective illumination range in blocks."
                    },
                    "intensity": {
                        "type": "number",
                        "description": "Light intensity multiplier."
                    },
                    "outer_angle_deg": {
                        "type": "number",
                        "description": "Optional spotlight outer cone angle in degrees."
                    },
                    "volumetric_cone": {
                        "type": "boolean",
                        "description": "When true, renders a visible volumetric god-ray cone for spotlights."
                    }
                },
                "required": ["name", "kind", "position", "color_rgb", "range", "intensity"]
            }
        },
        {
            "name": "studio_add_particle_emitter",
            "description": "Add a 3D cinematic particle emitter to the active scene (RPC: studio.add_particle_emitter).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Display name for the particle emitter."
                    },
                    "kind": {
                        "type": "string",
                        "enum": ["smoke", "sparks", "dust", "magic", "fire", "rain"],
                        "description": "Particle effect preset."
                    },
                    "position": vec3_number(),
                    "rate": {
                        "type": "number",
                        "description": "Emission rate in particles per second."
                    },
                    "color_rgb": vec3_number()
                },
                "required": ["name", "kind", "position", "rate"]
            }
        },
        {
            "name": "studio_spawn_entity",
            "description": "Summon any real Minecraft 26.3 entity in the live Horizon world (RPC: studio.spawn_entity).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "string",
                        "description": "Minecraft 26.3 entity identifier (for example 'minecraft:villager', 'minecraft:wolf', or 'minecraft:zombie')."
                    },
                    "position": vec3_number(),
                    "name": {
                        "type": "string",
                        "description": "Optional custom display name tag for the summoned entity."
                    }
                },
                "required": ["kind", "position"]
            }
        },
        {
            "name": "studio_set_environment",
            "description": "Configure time of day, GPU Post-FX cinematic preset, sequence duration, slow-motion time scale, and letterbox framing (RPC: studio.set_environment).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_of_day": {
                        "type": "number",
                        "description": "World time in Minecraft ticks (0..=24000) or normalized day fraction (0.0..=1.0)."
                    },
                    "postfx_preset": {
                        "type": "string",
                        "description": "GPU Post-FX preset name (for example 'clean', 'cinema', 'noir', 'retro_crt', 'moody', 'vhs', 'glitch', 'ps1', 'gameboy', 'dream_blur', 'fisheye')."
                    },
                    "duration_s": {
                        "type": "number",
                        "description": "Optional total timeline duration in seconds."
                    },
                    "time_scale": {
                        "type": "number",
                        "description": "Optional playback speed multiplier (for example 0.25 for 4x slow-motion, 1.0 for normal speed)."
                    },
                    "letterbox": {
                        "type": "boolean",
                        "description": "Optional toggle for cinematic anamorphic letterbox bars."
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_add_timeline_event",
            "description": "Add a timed timeline event cue (SFX, time jump, subtitle, or command) at time_s (RPC: studio.add_timeline_event).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_s": {
                        "type": "number",
                        "description": "Timeline timestamp in seconds."
                    },
                    "kind": {
                        "type": "string",
                        "enum": ["play_sfx", "set_time", "subtitle", "command"],
                        "description": "Timeline cue category."
                    },
                    "payload": {
                        "type": "string",
                        "description": "Cue payload (SFX name, subtitle text, time value, or Studio command)."
                    }
                },
                "required": ["time_s", "kind", "payload"]
            }
        },
        {
            "name": "studio_playback",
            "description": "Control timeline playback and Play Mode transitions (RPC: studio.playback).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["play", "pause", "seek", "stop", "enter_play", "exit_play"],
                        "description": "Playback or Play Mode command."
                    },
                    "time_s": {
                        "type": "number",
                        "description": "Optional target timeline timestamp in seconds (used with 'seek' or 'play')."
                    },
                    "looping": {
                        "type": "boolean",
                        "description": "Optional toggle for timeline loop playback."
                    }
                },
                "required": ["action"]
            }
        },
        {
            "name": "studio_load_showcase",
            "description": "Launch one of MC Rust Studio's built-in playable or cinematic showcase projects (RPC: studio.load_showcase).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "slug": {
                        "type": "string",
                        "enum": [
                            "sandbox",
                            "narrative",
                            "sidescroller",
                            "surfer",
                            "doom",
                            "fishing",
                            "rpg",
                            "dungeons",
                            "cave_fall"
                        ],
                        "description": "Showcase project identifier."
                    }
                },
                "required": ["slug"]
            }
        },
        {
            "name": "studio_capture_viewport",
            "description": "Capture a live PNG screenshot of the 3D viewport, return its saved path, and attach a thumbnail preview in the AI Chat pane (RPC: studio.capture_viewport).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "label": {
                        "type": "string",
                        "description": "Optional human-readable label for the captured screenshot and chat thumbnail."
                    },
                    "include_ui": {
                        "type": "boolean",
                        "description": "When true, captures the full MC Rust Studio window including egui panels and interactive overlays."
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_post_chat_update",
            "description": "Post a live message, status activity pill, or task checklist directly into MC Rust Studio's AI Chat pane (RPC: studio.post_chat_update).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "message": {
                        "type": "string",
                        "description": "Optional assistant message text to append to the AI Chat pane."
                    },
                    "activity_pill": {
                        "type": "string",
                        "description": "Optional compact live activity status pill displayed in the AI Chat header."
                    },
                    "plan_title": {
                        "type": "string",
                        "description": "Optional title for an interactive task checklist card."
                    },
                    "tasks": {
                        "type": "array",
                        "description": "Optional checklist tasks displayed in the AI Chat pane.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": { "type": "string" },
                                "done": { "type": "boolean" },
                                "in_progress": { "type": "boolean" }
                            },
                            "required": ["title", "done", "in_progress"]
                        }
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_list_sounds",
            "description": "Search locally prepared legal Minecraft sound events, built-in StudioSfx synth keys, and current project SFX overrides (RPC: studio.list_sounds).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Optional substring filter over sound IDs (e.g. 'deepslate', 'warden', 'ambient')."
                    },
                    "category": {
                        "type": "string",
                        "description": "Optional Minecraft sound category filter (block|hostile|neutral|player|ambient|music|ui|weather|record)."
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Maximum number of matching MC sound events to return (default 40, max 200)."
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_add_audio_clip",
            "description": "Add a modular audio clip (custom file path, legal runtime minecraft:* sound event, or procedural synth fallback) to a Timeline audio track (RPC: studio.add_audio_clip).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Display label for the timeline audio clip." },
                    "source_kind": {
                        "type": "string",
                        "enum": ["custom_file", "minecraft_event", "studio_sfx"],
                        "description": "Source kind: custom_file (.wav/.ogg/.mp3/.flac), minecraft_event (legal local MC ID), or studio_sfx."
                    },
                    "source": {
                        "type": "string",
                        "description": "File path (custom_file), minecraft:* sound event ID (minecraft_event), or StudioSfx key (studio_sfx)."
                    },
                    "track": {
                        "type": "string",
                        "description": "Optional target track bus or name (sfx|dialogue|music|ambience, default sfx)."
                    },
                    "start_time": { "type": "number", "description": "Start timestamp in seconds (default 0.0)." },
                    "volume": { "type": "number", "description": "Linear gain 0.0..2.0 (default 1.0)." },
                    "pitch": { "type": "number", "description": "Pitch/rate multiplier 0.25..2.5 (default 1.0)." },
                    "fade_in_s": { "type": "number", "description": "Fade-in duration in seconds." },
                    "fade_out_s": { "type": "number", "description": "Fade-out duration in seconds." },
                    "looping": { "type": "boolean", "description": "Loop clip across duration." },
                    "spatial_pos": vec3_number(),
                    "attach_actor": { "type": "string", "description": "Optional actor name to follow for 3D spatial audio." },
                    "fallback_sfx": { "type": "string", "description": "Optional StudioSfx fallback key when local MC sounds are not yet imported." }
                },
                "required": ["source_kind", "source"]
            }
        },
        {
            "name": "studio_remove_audio_clip",
            "description": "Remove an audio clip from the Timeline by clip_id or exact name (RPC: studio.remove_audio_clip).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "clip_id": { "type": "integer", "description": "Stable numeric clip ID to delete." },
                    "name": { "type": "string", "description": "Exact clip name to delete when clip_id is omitted." }
                },
                "required": []
            }
        },
        {
            "name": "studio_override_sfx",
            "description": "Override or reset a logical project SFX cue key (e.g. 'cave_fall.floor_break', 'ui.click') with a custom audio file or legal Minecraft sound event (RPC: studio.override_sfx).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "cue_key": { "type": "string", "description": "Logical cue key to override or reset." },
                    "source_kind": {
                        "type": "string",
                        "enum": ["custom_file", "minecraft_event", "studio_sfx", "reset"],
                        "description": "Replacement source kind, or 'reset' to restore the built-in default."
                    },
                    "source": { "type": "string", "description": "File path, minecraft:* event ID, or StudioSfx key (ignored when source_kind is 'reset')." }
                },
                "required": ["cue_key", "source_kind"]
            }
        },
        {
            "name": "studio_list_imported_mods",
            "description": "List locally imported Java (.jar) content mods staged in .local/imported-mods/, including Tier-1 registered blocks/sounds/textures and Tier-2 pending Java class census (block entities, renderers, screens, dependencies) for AI-assisted logic porting (RPC: studio.list_imported_mods).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "include_reports": {
                        "type": "boolean",
                        "description": "Include full Tier-1/Tier-2 import reports with sample block IDs and pending class lists (default true)."
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_import_java_mod",
            "description": "Import a user-supplied local Fabric or NeoForge .jar into a Horizon API 0.2 dev-mod backed by native [[jar]] SHA-512 asset layering (zero asset redistribution) and return its full Tier-1/Tier-2 coverage report (RPC: studio.import_java_mod).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "jar_path": {
                        "type": "string",
                        "description": "Absolute or project-relative path to the local Java mod .jar file."
                    }
                },
                "required": ["jar_path"]
            }
        },
        {
            "name": "studio_list_mod_behaviors",
            "description": "List active Tier-2A interactive block behavior rules (ToggleProperty, CycleProperty, Seat, BouncePad, PlaySoundEffect, TriggerLogicEvent) loaded for imported Java mods (RPC: studio.list_mod_behaviors).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mod_id": {
                        "type": "string",
                        "description": "Optional mod_id filter (e.g. 'refurbished_furniture')."
                    }
                },
                "required": []
            }
        },
        {
            "name": "studio_attach_mod_behavior",
            "description": "Attach, update, or remove a persistent Tier-2A block behavior rule in .local/imported-mods/<mod_id>.behaviors.json so AI Chat or creators can add interactive toggling, seating, bounce pads, sounds, particles, or Node Graph/Rhai events to any imported Java mod block live without recompiling (RPC: studio.attach_mod_behavior).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mod_id": { "type": "string", "description": "Target imported mod ID (e.g. 'refurbished_furniture')." },
                    "id": { "type": "string", "description": "Unique rule ID inside the mod's behavior pack." },
                    "remove": { "type": "boolean", "description": "When true, deletes the rule matching `id`." },
                    "label": { "type": "string", "description": "Human-readable action label." },
                    "block_pattern": { "type": "string", "description": "Exact block ID or wildcard glob (e.g. 'refurbished_furniture:*_lamp')." },
                    "action_kind": {
                        "type": "string",
                        "enum": ["toggle_property", "cycle_property", "seat", "bounce_pad", "play_sound_effect", "trigger_logic_event"],
                        "description": "Interaction action type."
                    },
                    "property": { "type": "string", "description": "Target BlockState property name for toggle_property / cycle_property." },
                    "values": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ordered value list for cycle_property."
                    },
                    "seat_y_offset": { "type": "number", "description": "Seat vertical offset in blocks for seat (default 0.46)." },
                    "bounce_velocity": { "type": "number", "description": "Upward bounce velocity in blocks/tick for bounce_pad (default 0.88)." },
                    "event_name": { "type": "string", "description": "Custom Studio Logic/Rhai event name for trigger_logic_event." },
                    "require_sneak": { "type": "boolean", "description": "Trigger on Shift+Click instead of normal click (default false)." },
                    "sound_on": { "type": "string", "description": "Optional 3D sound event ID played on activation / true state." },
                    "sound_off": { "type": "string", "description": "Optional 3D sound event ID played on false state / dismount." },
                    "particle": { "type": "string", "description": "Optional particle ID (e.g. 'minecraft:note', 'minecraft:splash')." },
                    "prompt": { "type": "string", "description": "Optional HUD prompt string shown when aiming at the block." }
                },
                "required": ["mod_id", "id"]
            }
        },
        {
            "name": "studio_interact_block",
            "description": "Trigger a live Tier-2A mod block interaction at world coordinates (x, y, z) — mutating its BlockState live in Horizon, emitting dynamic light changes, playing the mod's 3D sound, spawning particles, or firing Node Graph events (RPC: studio.interact_block).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "integer", "description": "World block X coordinate." },
                    "y": { "type": "integer", "description": "World block Y coordinate." },
                    "z": { "type": "integer", "description": "World block Z coordinate." },
                    "sneak": { "type": "boolean", "description": "Simulate Shift+Click (sneak interaction, default false)." }
                },
                "required": ["x", "y", "z"]
            }
        }
    ]);
    if let Some(arr) = tools.as_array_mut() {
        arr.push(json!({
            "name": "studio_analyze_mod_subsystems",
            "description": "Decompose an imported local Java mod into Fase 3 Horizon porting subsystems (Storage, Lighting & Power, Appliances & Cooking, Seating & Comfort, Electronics & Media), parse real custom JAR recipes, and persist `.subsystems.json` (RPC: studio.analyze_mod_subsystems).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mod_id": { "type": "string", "description": "Optional imported mod ID (omit to analyze all imported mods)." },
                    "open_modal": { "type": "boolean", "description": "Optional flag to also open the Mod Subsystems & WASM Porting UI modal." }
                },
                "required": []
            }
        }));
        arr.push(json!({
            "name": "studio_scaffold_wasm_mod",
            "description": "Generate a cleanroom Horizon API 0.2 Rust/WASM companion crate under `.local/imported-mods/<mod_id>-wasm/` (`Cargo.toml`, validated `horizon-mod.toml` with passive `[[jar]]`, `src/lib.rs`, and `PORTING_PLAN.md`) without copying third-party assets (RPC: studio.scaffold_wasm_mod).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mod_id": { "type": "string", "description": "Imported mod ID (e.g. 'refurbished_furniture')." },
                    "subsystems": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional subsystem IDs to include ('storage', 'lighting_and_power', 'appliances_and_cooking', 'seating_and_comfort', 'electronics_and_media'). Omit for all."
                    }
                },
                "required": ["mod_id"]
            }
        }));
        arr.push(json!({
            "name": "studio_open_mod_appliance",
            "description": "Open or drive a Fase 3 interactive modded BlockEntity overlay at (x, y, z): storage container, cooking appliance with real JAR recipes, electricity generator, smart-home computer terminal, or TV channel switch (RPC: studio.open_mod_appliance).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "x": { "type": "integer", "description": "World block X coordinate." },
                    "y": { "type": "integer", "description": "World block Y coordinate." },
                    "z": { "type": "integer", "description": "World block Z coordinate." },
                    "action": {
                        "type": "string",
                        "enum": ["open", "close", "cook", "collect", "generator_on", "generator_off", "refuel", "toggle_device", "next_channel", "take_slot", "stock_item"],
                        "description": "Action to perform (default 'open')."
                    },
                    "recipe_id": { "type": "string", "description": "Optional recipe ID for action='cook' (omit to cook the first matching real JAR recipe)." },
                    "slot": { "type": "integer", "description": "Slot index for action='take_slot'." },
                    "item_id": { "type": "string", "description": "Item ID for action='stock_item'." },
                    "count": { "type": "integer", "description": "Item stack count for action='stock_item' (default 4)." }
                },
                "required": ["x", "y", "z"]
            }
        }));
        arr.push(json!({
            "name": "studio_list_schematics",
            "description": "List all available Minecraft schematics in the Studio library (Built-In, Global, Project, and Vanilla Structure scopes) with dimensions, block counts, palette counts, and active selection index (RPC: studio.list_schematics).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": {
                        "type": "string",
                        "enum": ["all", "built_in", "global", "project", "vanilla_structure"],
                        "description": "Optional scope filter (omit or 'all' to return every schematic)."
                    }
                },
                "required": []
            }
        }));
        arr.push(json!({
            "name": "studio_capture_schematic",
            "description": "Capture a 3D box of live Minecraft blocks (up to 64 blocks per axis) into the Studio Schematic Library and immediately persist it to the Global or Project schematics directory (RPC: studio.capture_schematic).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Display name for the captured schematic."
                    },
                    "min": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Minimum world corner [x, y, z] (inclusive)."
                    },
                    "max": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Maximum world corner [x, y, z] (inclusive; max 64 blocks per axis)."
                    },
                    "to_project": {
                        "type": "boolean",
                        "description": "When true (and a world is open), saves into <world>/studio/schematics/ under Project scope instead of the Global .local/schematics/ library (default false)."
                    }
                },
                "required": ["name", "min", "max"]
            }
        }));
        arr.push(json!({
            "name": "studio_paste_schematic",
            "description": "Stamp a named schematic from the Studio library into the live Horizon Minecraft 26.3 world at origin with optional 90-degree rotation, X/Z flip, and skip_air (RPC: studio.paste_schematic).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Exact schematic ID or case-insensitive display name (e.g. 'Stone Archway' or 'stone_archway')."
                    },
                    "origin": {
                        "type": "array",
                        "items": { "type": "integer" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "World anchor [x, y, z] for the schematic's minimum corner."
                    },
                    "rotation": {
                        "type": "integer",
                        "description": "Clockwise 90-degree Y rotation quarter-turns (0, 1, 2, or 3; multiples of 90 are also accepted; default 0)."
                    },
                    "flip_x": {
                        "type": "boolean",
                        "description": "Mirror schematic across the X axis (default false)."
                    },
                    "flip_z": {
                        "type": "boolean",
                        "description": "Mirror schematic across the Z axis (default false)."
                    },
                    "skip_air": {
                        "type": "boolean",
                        "description": "When true, leaves existing world blocks untouched where the schematic has air (default true)."
                    }
                },
                "required": ["name", "origin"]
            }
        }));
        arr.push(json!({
            "name": "studio_create_world",
            "description": "Create and open a clean new Horizon Minecraft 26.3 world project in the live Studio window, resetting active scene state for authoring (RPC: studio.create_world).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder_name": { "type": "string", "description": "Sanitized world directory slug (e.g. 'tunel_km14_cinta04')." },
                    "display_name": { "type": "string", "description": "Human-readable project title (e.g. 'Túnel Km. 14 — Cinta #04')." },
                    "template": { "type": "string", "enum": ["superflat", "void", "overworld"], "description": "World generator preset (default 'superflat' with surface at Y=64)." },
                    "seed": { "type": "integer", "description": "Optional world seed (default 1404)." },
                    "freeze_time_and_weather": { "type": "boolean", "description": "Freeze daylight cycle and weather (default true)." }
                },
                "required": ["folder_name"]
            }
        }));
        arr.push(json!({
            "name": "studio_import_bbmodel",
            "description": "Import and place an articulated Blockbench .bbmodel asset into the live 3D scene with world position, Euler rotation, uniform scale, and embedded PNG texture support (RPC: studio.import_bbmodel). For complex custom models, create or edit the .bbmodel first with the Blockbench MCP server (headless `blockbench` tools, when connected), save it inside the project, then import it here by path.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Workspace-relative or absolute path to the .bbmodel file." },
                    "name": { "type": "string", "description": "Optional override display name for this placed instance." },
                    "position": vec3_number(),
                    "rotation_deg": vec3_number(),
                    "scale": { "type": "number", "description": "Uniform world scale multiplier (default 1.0)." }
                },
                "required": ["path", "position"]
            }
        }));
        arr.push(json!({
            "name": "studio_keyframe_bbmodel",
            "description": "Keyframe a placed Blockbench .bbmodel's root transform and/or named bone position, Euler rotation (degrees), and non-uniform scale at time_s (RPC: studio.keyframe_bbmodel). Bone names match the groups defined in Blockbench (inspect them via the Blockbench MCP server when available).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Placed model name (case-insensitive)." },
                    "index": { "type": "integer", "description": "Optional placed model index (alternative to name)." },
                    "time_s": { "type": "number", "description": "Keyframe time in seconds." },
                    "interpolation": { "type": "string", "enum": ["linear", "smooth", "constant", "catmull_rom", "bezier"] },
                    "position": vec3_number(),
                    "rotation_deg": vec3_number(),
                    "bones": {
                        "type": "object",
                        "description": "Map of bone name -> { pos?: [x,y,z], rot_deg?: [rx,ry,rz], scale?: [sx,sy,sz] }."
                    }
                },
                "required": ["time_s"]
            }
        }));
        arr.push(json!({
            "name": "studio_add_trigger",
            "description": "Add or update a spatial WorldInteraction trigger (zone enter, inspect point, NPC talk, or command trigger) with declarative actions (RPC: studio.add_trigger).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Unique trigger ID." },
                    "label": { "type": "string", "description": "Display label / interaction prompt." },
                    "kind": { "type": "string", "enum": ["zone", "enter_zone", "inspect", "npc_talk", "command"], "description": "Trigger kind (default 'zone')." },
                    "position": vec3_number(),
                    "radius": { "type": "number", "description": "Sphere trigger radius in blocks (default 3.0)." },
                    "box_size": vec3_number(),
                    "event_name": { "type": "string" },
                    "one_shot": { "type": "boolean" },
                    "repeatable": { "type": "boolean" },
                    "npc_name": { "type": "string" },
                    "actions": { "type": "array", "items": { "type": "object" }, "description": "Ordered list of TriggerAction objects." }
                },
                "required": ["id", "label", "position"]
            }
        }));
        arr.push(json!({
            "name": "studio_add_dialogue",
            "description": "Add or update a Twine-style DialoguePassage node with speaker, text, choices, and on-enter NarrativeActions (set_objective, play_cutscene, play_sound, transition_postfx, show_overlay) (RPC: studio.add_dialogue).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Unique passage title referenced by triggers and choices." },
                    "speaker": { "type": "string", "description": "Speaker display name." },
                    "text": { "type": "string", "description": "Dialogue text body." },
                    "portrait_skin": { "type": "string", "description": "Optional Minecraft skin portrait name." },
                    "is_entry": { "type": "boolean", "description": "Mark as dialogue tree entry passage." },
                    "auto_next_title": { "type": "string", "description": "Optional next passage title." },
                    "choices": { "type": "array", "items": { "type": "object" } },
                    "on_enter_actions": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["title", "text"]
            }
        }));
        arr.push(json!({
            "name": "studio_configure_gameplay",
            "description": "Configure live Play Mode gameplay & found-footage atmosphere: active objective, player spawn, real GPU tactical flashlight, found-footage camcorder HUD, viewport camera/mode, workspace, and vanilla HUD visibility (RPC: studio.configure_gameplay).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "objective": { "type": "string" },
                    "show_objective": { "type": "boolean" },
                    "player_spawn": vec3_number(),
                    "player_yaw_deg": { "type": "number" },
                    "flashlight_enabled": { "type": "boolean" },
                    "flashlight_on": { "type": "boolean" },
                    "found_footage_hud": { "type": "boolean" },
                    "found_footage_label": { "type": "string" },
                    "viewport_camera": { "type": "object", "description": "{ position: [x,y,z], target: [x,y,z], fov_deg?: number }" },
                    "viewport_mode": { "type": "string", "enum": ["editor", "director", "player"] },
                    "workspace": { "type": "string", "enum": ["build", "animate", "cinematics", "logic", "gameplay", "play"] },
                    "hide_vanilla_hud": { "type": "boolean" },
                    "dismiss_welcome": { "type": "boolean" }
                },
                "required": []
            }
        }));
        arr.push(json!({
            "name": "studio_save_project",
            "description": "Sync all Studio extensions (models, bone tracks, triggers, dialogues, lighting, PostFX, gameplay config) and save the active Horizon world Studio sidecar to disk (RPC: studio.save_project).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Optional extra standalone .studio.json export path." }
                },
                "required": []
            }
        }));
    }
    tools
}

// ============================================================================
// 3. Authentic ACP Stdio Client (`AcpAgentClient`)
// ============================================================================

/// Streaming inbound events produced by an external ACP agent subprocess
/// (Antigravity, Claude Code ACP, Codex ACP, Gemini CLI ACP, or custom ACP server).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcpInboundEvent {
    /// Emitted once `initialize` and `session/new` both succeed.
    Connected {
        agent_name: String,
        session_id: String,
    },
    /// Streamed assistant response text delta (`agent_message_chunk`).
    MessageChunk(String),
    /// Streamed internal reasoning / thought delta (`agent_thought_chunk`).
    ThoughtChunk(String),
    /// Tool invocation start or update (`tool_call` / `tool_call_update`).
    ToolActivity {
        name: String,
        summary: String,
        success: bool,
    },
    /// Structured task plan update (`plan`): each tuple is `(title, done, in_progress)`.
    PlanUpdate {
        title: String,
        tasks: Vec<(String, bool, bool)>,
    },
    /// Emitted when a `session/prompt` request receives its completion response.
    PromptCompleted,
    /// Protocol or RPC error reported by the ACP agent or transport.
    Error(String),
    /// Emitted when the external ACP subprocess closes stdout or terminates.
    Exited(String),
    /// Models advertised by the session (`session/new` `models` or a `model` config option).
    ModelsAvailable {
        models: Vec<(String, String)>,
        current: Option<String>,
    },
    /// The agent confirmed a model switch (`session/set_model` / `session/set_config_option`).
    ModelChanged(String),
    /// Non-fatal diagnostic that should not tear down the connection.
    Notice(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingAcpRequest {
    Initialize,
    SessionNew,
    SessionPrompt,
    SetModel(String),
}

/// How the live session accepts model switches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSelectVia {
    /// ACP `session/set_model` (session advertised `models.availableModels`).
    SetModel,
    /// ACP `session/set_config_option` with the given config id (category `model`).
    ConfigOption(String),
}

/// Models parsed from an ACP `session/new` response or config-option update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpModelCatalog {
    /// `(model_id, display_name)` pairs.
    pub models: Vec<(String, String)>,
    pub current: Option<String>,
    pub via: ModelSelectVia,
}

/// Optional launch settings for [`AcpAgentClient::spawn_with_options`].
#[derive(Clone, Debug, Default)]
pub struct AcpSpawnOptions {
    /// Extra environment variables for the agent process (e.g. `ANTHROPIC_MODEL`).
    pub env: Vec<(String, String)>,
    /// Additional MCP servers registered in `session/new` next to the MCBOX bridge
    /// (e.g. Blockbench headless MCP).
    pub extra_mcp_servers: Vec<McpServerSpec>,
    /// Model to apply via ACP right after `session/new` when the agent advertises it.
    pub preferred_model: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct ModelSelectState {
    via: Option<ModelSelectVia>,
    available: Vec<String>,
    initial: Option<String>,
}

/// Manages a live external ACP (Agent Client Protocol) subprocess communicating
/// via newline-delimited JSON-RPC 2.0 over stdin/stdout.
pub struct AcpAgentClient {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    events_rx: mpsc::Receiver<AcpInboundEvent>,
    next_id: Arc<AtomicU64>,
    pending_requests: Arc<Mutex<HashMap<u64, PendingAcpRequest>>>,
    session_id: Arc<Mutex<Option<String>>>,
    queued_prompts: Arc<Mutex<VecDeque<String>>>,
    model_state: Arc<Mutex<ModelSelectState>>,
    shutdown: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
}

impl AcpAgentClient {
    /// Spawns an external ACP agent subprocess, starts background stdout/stderr
    /// reader threads, and immediately sends the ACP `initialize` handshake.
    ///
    /// Once `initialize` succeeds, the client automatically calls `session/new`
    /// passing `cwd` and registering MC Rust Studio's `--mcp-bridge --acp-port <bridge_port>`
    /// MCP server so the agent immediately gains all 15 Studio tools.
    pub fn spawn(
        command: &str,
        args: &[String],
        cwd: &Path,
        bridge_port: u16,
    ) -> Result<Self, String> {
        Self::spawn_with_options(command, args, cwd, bridge_port, AcpSpawnOptions::default())
    }

    /// Like [`Self::spawn`], with extra env vars, extra MCP servers (e.g. Blockbench
    /// headless MCP), and a preferred model applied via ACP after `session/new`.
    pub fn spawn_with_options(
        command: &str,
        args: &[String],
        cwd: &Path,
        bridge_port: u16,
        options: AcpSpawnOptions,
    ) -> Result<Self, String> {
        let trimmed_cmd = command.trim();
        if trimmed_cmd.is_empty() {
            return Err("ACP agent command cannot be empty".to_string());
        }

        let mut child = spawn_acp_subprocess(trimmed_cmd, args, cwd, &options.env)?;
        let child_stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to capture ACP subprocess stdin pipe".to_string())?;
        let child_stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture ACP subprocess stdout pipe".to_string())?;
        let child_stderr = child.stderr.take();

        let fallback_agent_name = Path::new(trimmed_cmd)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed_cmd)
            .to_string();

        let child = Arc::new(Mutex::new(child));
        let stdin = Arc::new(Mutex::new(Some(child_stdin)));
        let (events_tx, events_rx) = mpsc::channel::<AcpInboundEvent>();
        let next_id = Arc::new(AtomicU64::new(1));
        let pending_requests = Arc::new(Mutex::new(HashMap::<u64, PendingAcpRequest>::new()));
        let session_id = Arc::new(Mutex::new(None::<String>));
        let queued_prompts = Arc::new(Mutex::new(VecDeque::<String>::new()));
        let model_state = Arc::new(Mutex::new(ModelSelectState::default()));
        let stderr_tail = Arc::new(Mutex::new(VecDeque::<String>::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));

        if let Some(stderr_pipe) = child_stderr {
            let tail_ref = Arc::clone(&stderr_tail);
            let _ = thread::Builder::new()
                .name("acp-agent-stderr".to_string())
                .spawn(move || {
                    let mut reader = BufReader::new(stderr_pipe);
                    let mut line = String::new();
                    while let Ok(n) = read_bounded_line(&mut reader, &mut line, 64 * 1024) {
                        if n == 0 {
                            break;
                        }
                        let cleaned = line.trim().to_string();
                        if !cleaned.is_empty()
                            && let Ok(mut guard) = tail_ref.lock()
                        {
                            if guard.len() >= MAX_STDERR_TAIL_LINES {
                                guard.pop_front();
                            }
                            guard.push_back(cleaned);
                        }
                    }
                });
        }

        // Send initial ACP `initialize` request before starting the reader loop so
        // `pending_requests` already knows the ID before any reply can arrive.
        let init_id = next_id.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut pending) = pending_requests.lock() {
            pending.insert(init_id, PendingAcpRequest::Initialize);
        }
        let init_payload = json!({
            "jsonrpc": "2.0",
            "id": init_id,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": {
                        "readTextFile": false,
                        "writeTextFile": false
                    },
                    "terminal": false
                },
                "clientInfo": {
                    "name": "mc-rust-studio",
                    "title": "MC Rust Studio",
                    "version": "0.1.0"
                }
            }
        });
        if let Err(err) = write_acp_stdin_json(&stdin, &init_payload) {
            if let Ok(mut guard) = child.lock() {
                let _ = guard.kill();
                let _ = guard.wait();
            }
            return Err(format!("Failed to write ACP initialize handshake: {err}"));
        }

        let reader_ctx = AcpReaderContext {
            child: Arc::clone(&child),
            stdin: Arc::clone(&stdin),
            events_tx,
            next_id: Arc::clone(&next_id),
            pending_requests: Arc::clone(&pending_requests),
            session_id: Arc::clone(&session_id),
            queued_prompts: Arc::clone(&queued_prompts),
            model_state: Arc::clone(&model_state),
            stderr_tail,
            shutdown: Arc::clone(&shutdown),
            alive: Arc::clone(&alive),
            cwd: cwd.to_path_buf(),
            bridge_port,
            fallback_agent_name,
            extra_mcp_servers: options.extra_mcp_servers,
            preferred_model: options.preferred_model,
        };

        if let Err(err) = thread::Builder::new()
            .name("acp-agent-stdout".to_string())
            .spawn(move || run_acp_stdout_reader(child_stdout, reader_ctx))
        {
            if let Ok(mut guard) = child.lock() {
                let _ = guard.kill();
                let _ = guard.wait();
            }
            return Err(format!("Failed to spawn ACP stdout reader thread: {err}"));
        }

        Ok(Self {
            child,
            stdin,
            events_rx,
            next_id,
            pending_requests,
            session_id,
            queued_prompts,
            model_state,
            shutdown,
            alive,
        })
    }

    /// Switches the live session's model (`session/set_model` or
    /// `session/set_config_option`). `"default"` restores the session's initial model.
    ///
    /// Returns `Ok(false)` when the agent did not advertise switchable models.
    pub fn set_model(&mut self, model_id: &str) -> Result<bool, String> {
        let Some(sid) = self.session_id() else {
            return Err("ACP session is not ready yet".to_string());
        };
        let (via, target) = {
            let state = self
                .model_state
                .lock()
                .map_err(|_| "ACP model state mutex poisoned".to_string())?;
            let target = if model_id == HARNESS_DEFAULT_MODEL {
                state.initial.clone()
            } else {
                Some(model_id.to_string())
            };
            if let Some(t) = target.as_deref()
                && !state.available.is_empty()
                && !state.available.iter().any(|id| id == t)
            {
                return Err(format!("Model `{t}` is not offered by this agent"));
            }
            (state.via.clone(), target)
        };
        let (Some(via), Some(target)) = (via, target) else {
            return Ok(false);
        };
        send_model_select(
            &self.stdin,
            &self.next_id,
            &self.pending_requests,
            &sid,
            &via,
            &target,
        )?;
        Ok(true)
    }

    /// Sends a user prompt to the active ACP session (`session/prompt`).
    ///
    /// If the ACP `initialize` / `session/new` handshake is still completing, the
    /// prompt is queued and dispatched automatically the instant `session/new` resolves.
    pub fn send_prompt(&mut self, text: &str) -> Result<(), String> {
        if !self.alive.load(Ordering::SeqCst) {
            return Err("ACP agent process is no longer running".to_string());
        }

        let current_session = self
            .session_id
            .lock()
            .map_err(|_| "ACP session state mutex poisoned".to_string())?
            .clone();

        match current_session {
            Some(sid) => send_acp_session_prompt(
                &self.stdin,
                &self.next_id,
                &self.pending_requests,
                &sid,
                text,
            ),
            None => {
                let mut queue = self
                    .queued_prompts
                    .lock()
                    .map_err(|_| "ACP prompt queue mutex poisoned".to_string())?;
                queue.push_back(text.to_string());
                Ok(())
            }
        }
    }

    /// Sends a JSON-RPC `session/cancel` notification to interrupt an in-flight turn.
    pub fn cancel(&mut self) {
        if let Ok(mut queue) = self.queued_prompts.lock() {
            queue.clear();
        }
        let sid = self
            .session_id
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        if let Some(session_id) = sid {
            let cancel_msg = json!({
                "jsonrpc": "2.0",
                "method": "session/cancel",
                "params": {
                    "sessionId": session_id
                }
            });
            let _ = write_acp_stdin_json(&self.stdin, &cancel_msg);
        }
    }

    /// Non-blockingly receives the next [`AcpInboundEvent`] emitted by the agent.
    pub fn try_recv(&self) -> Option<AcpInboundEvent> {
        self.events_rx.try_recv().ok()
    }

    /// Returns `true` while the agent subprocess is running (connected or still
    /// handshaking; prompts sent during the handshake are queued).
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Returns `true` once `session/new` has succeeded and the subprocess is alive.
    pub fn is_connected(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
            && self
                .session_id
                .lock()
                .ok()
                .is_some_and(|guard| guard.is_some())
    }

    /// Returns the active ACP session identifier, if connected.
    pub fn session_id(&self) -> Option<String> {
        self.session_id
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }
}

impl Drop for AcpAgentClient {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        self.alive.store(false, Ordering::SeqCst);

        // Close stdin first to signal EOF cleanly, then terminate and reap the child.
        if let Ok(mut guard) = self.stdin.lock() {
            let _ = guard.take();
        }
        if let Ok(mut guard) = self.child.lock() {
            let _ = guard.kill();
            let _ = guard.wait();
        }
    }
}

struct AcpReaderContext {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    events_tx: mpsc::Sender<AcpInboundEvent>,
    next_id: Arc<AtomicU64>,
    pending_requests: Arc<Mutex<HashMap<u64, PendingAcpRequest>>>,
    session_id: Arc<Mutex<Option<String>>>,
    queued_prompts: Arc<Mutex<VecDeque<String>>>,
    model_state: Arc<Mutex<ModelSelectState>>,
    stderr_tail: Arc<Mutex<VecDeque<String>>>,
    shutdown: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    cwd: PathBuf,
    bridge_port: u16,
    fallback_agent_name: String,
    extra_mcp_servers: Vec<McpServerSpec>,
    preferred_model: Option<String>,
}

fn spawn_acp_subprocess(
    command: &str,
    args: &[String],
    cwd: &Path,
    env: &[(String, String)],
) -> Result<Child, String> {
    let env_pairs: Vec<(&str, &str)> = env
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let primary = Command::new(command)
        .args(args)
        .envs(env_pairs.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();

    match primary {
        Ok(child) => Ok(child),
        #[cfg(windows)]
        Err(err) if err.kind() == io::ErrorKind::NotFound => Command::new("cmd")
            .arg("/C")
            .arg(command)
            .args(args)
            .envs(env_pairs.iter().copied())
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|cmd_err| {
                format!(
                    "Failed to spawn ACP agent `{command}` (direct error: {err}; cmd /C fallback error: {cmd_err})"
                )
            }),
        Err(err) => Err(format!("Failed to spawn ACP agent `{command}`: {err}")),
    }
}

/// Builds the ACP `session/new` `mcpServers` array: the MCBOX `--mcp-bridge` stdio
/// server first, followed by `extra` servers (e.g. Blockbench headless MCP).
///
/// HTTP servers are only included when the agent advertised
/// `mcpCapabilities.http`; skipped server names are returned for diagnostics.
pub fn build_session_mcp_servers(
    studio_exe: &str,
    bridge_port: u16,
    extra: &[McpServerSpec],
    http_supported: bool,
) -> (Value, Vec<String>) {
    let mut servers = vec![json!({
        "name": STUDIO_MCP_SERVER_NAME,
        "command": studio_exe,
        "args": ["--mcp-bridge", "--acp-port", bridge_port.to_string()],
        "env": []
    })];
    let mut skipped = Vec::new();
    for spec in extra {
        if spec.name() == STUDIO_MCP_SERVER_NAME {
            continue;
        }
        match spec {
            McpServerSpec::Stdio {
                name,
                command,
                args,
                env,
            } => {
                let env_arr: Vec<Value> = env
                    .iter()
                    .map(|(k, v)| json!({ "name": k, "value": v }))
                    .collect();
                servers.push(json!({
                    "name": name,
                    "command": command,
                    "args": args,
                    "env": env_arr
                }));
            }
            McpServerSpec::Http { name, url } => {
                if http_supported {
                    servers.push(json!({
                        "type": "http",
                        "name": name,
                        "url": url,
                        "headers": []
                    }));
                } else {
                    skipped.push(name.clone());
                }
            }
        }
    }
    (Value::Array(servers), skipped)
}

/// Parses switchable models from an ACP `session/new` result (or any object carrying
/// `models` / `configOptions`). Supports both the `models.availableModels` shape and
/// session config options with `category: "model"`.
pub fn parse_session_models(result: &Value) -> Option<AcpModelCatalog> {
    if let Some(models) = result.get("models").filter(|m| m.is_object()) {
        let list: Vec<(String, String)> = models
            .get("availableModels")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|m| {
                        let id = m
                            .get("modelId")
                            .or_else(|| m.get("id"))
                            .and_then(Value::as_str)?
                            .trim();
                        if id.is_empty() {
                            return None;
                        }
                        let name = m
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|n| !n.is_empty())
                            .unwrap_or(id);
                        Some((id.to_string(), name.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !list.is_empty() {
            let current = models
                .get("currentModelId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            return Some(AcpModelCatalog {
                models: list,
                current,
                via: ModelSelectVia::SetModel,
            });
        }
    }

    let options = result.get("configOptions").and_then(Value::as_array)?;
    let model_opt = options.iter().find(|opt| {
        opt.get("category").and_then(Value::as_str) == Some("model")
            || opt.get("id").and_then(Value::as_str) == Some("model")
    })?;
    let config_id = model_opt.get("id").and_then(Value::as_str)?.to_string();
    let mut list = Vec::new();
    collect_config_option_values(model_opt.get("options"), &mut list);
    if list.is_empty() {
        return None;
    }
    let current = model_opt
        .get("currentValue")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(AcpModelCatalog {
        models: list,
        current,
        via: ModelSelectVia::ConfigOption(config_id),
    })
}

fn collect_config_option_values(options: Option<&Value>, out: &mut Vec<(String, String)>) {
    let Some(arr) = options.and_then(Value::as_array) else {
        return;
    };
    for entry in arr {
        if let Some(value) = entry.get("value").and_then(Value::as_str) {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(value);
            out.push((value.to_string(), name.to_string()));
        } else if entry.get("options").is_some() {
            // Grouped options: { group, name, options: [...] }
            collect_config_option_values(entry.get("options"), out);
        }
    }
}

/// Builds the JSON-RPC request that switches a session's model.
pub fn model_select_request(id: u64, session_id: &str, via: &ModelSelectVia, model: &str) -> Value {
    match via {
        ModelSelectVia::SetModel => json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/set_model",
            "params": { "sessionId": session_id, "modelId": model }
        }),
        ModelSelectVia::ConfigOption(config_id) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/set_config_option",
            "params": { "sessionId": session_id, "configId": config_id, "value": model }
        }),
    }
}

fn send_model_select(
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    next_id: &Arc<AtomicU64>,
    pending_requests: &Arc<Mutex<HashMap<u64, PendingAcpRequest>>>,
    session_id: &str,
    via: &ModelSelectVia,
    model: &str,
) -> Result<(), String> {
    let req_id = next_id.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut pending) = pending_requests.lock() {
        pending.insert(req_id, PendingAcpRequest::SetModel(model.to_string()));
    }
    let payload = model_select_request(req_id, session_id, via, model);
    if let Err(err) = write_acp_stdin_json(stdin, &payload) {
        if let Ok(mut pending) = pending_requests.lock() {
            pending.remove(&req_id);
        }
        return Err(err);
    }
    Ok(())
}

fn apply_model_catalog(ctx: &AcpReaderContext, catalog: &AcpModelCatalog, is_initial: bool) {
    if let Ok(mut state) = ctx.model_state.lock() {
        state.via = Some(catalog.via.clone());
        state.available = catalog.models.iter().map(|(id, _)| id.clone()).collect();
        if is_initial || state.initial.is_none() {
            state.initial.clone_from(&catalog.current);
        }
    }
    let _ = ctx.events_tx.send(AcpInboundEvent::ModelsAvailable {
        models: catalog.models.clone(),
        current: catalog.current.clone(),
    });
}

fn write_acp_stdin_json(
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    value: &Value,
) -> Result<(), String> {
    let mut encoded = serde_json::to_string(value)
        .map_err(|err| format!("Failed to serialize ACP JSON-RPC payload: {err}"))?;
    encoded.push('\n');

    let mut guard = stdin
        .lock()
        .map_err(|_| "ACP stdin mutex poisoned".to_string())?;
    let Some(pipe) = guard.as_mut() else {
        return Err("ACP subprocess stdin pipe is closed".to_string());
    };
    pipe.write_all(encoded.as_bytes())
        .and_then(|()| pipe.flush())
        .map_err(|err| format!("Failed to write to ACP subprocess stdin: {err}"))
}

fn send_acp_session_prompt(
    stdin: &Arc<Mutex<Option<ChildStdin>>>,
    next_id: &Arc<AtomicU64>,
    pending_requests: &Arc<Mutex<HashMap<u64, PendingAcpRequest>>>,
    session_id: &str,
    text: &str,
) -> Result<(), String> {
    let prompt_id = next_id.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut pending) = pending_requests.lock() {
        pending.insert(prompt_id, PendingAcpRequest::SessionPrompt);
    }

    let payload = json!({
        "jsonrpc": "2.0",
        "id": prompt_id,
        "method": "session/prompt",
        "params": {
            "sessionId": session_id,
            "prompt": [
                {
                    "type": "text",
                    "text": text
                }
            ]
        }
    });

    if let Err(err) = write_acp_stdin_json(stdin, &payload) {
        if let Ok(mut pending) = pending_requests.lock() {
            pending.remove(&prompt_id);
        }
        return Err(err);
    }
    Ok(())
}

fn run_acp_stdout_reader(stdout: std::process::ChildStdout, ctx: AcpReaderContext) {
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let mut resolved_agent_name = ctx.fallback_agent_name.clone();

    loop {
        match read_bounded_line(&mut reader, &mut line, MAX_LINE_BYTES) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let msg: Value = match serde_json::from_str(trimmed) {
                    Ok(v) => v,
                    Err(_) => {
                        // Ignore non-JSON diagnostic chatter on stdout unless it looks fatal.
                        continue;
                    }
                };
                handle_acp_inbound_message(&msg, &ctx, &mut resolved_agent_name);
            }
            Err(err) => {
                if !ctx.shutdown.load(Ordering::SeqCst) {
                    let _ = ctx
                        .events_tx
                        .send(AcpInboundEvent::Error(format!("ACP stdout read error: {err}")));
                }
                break;
            }
        }
    }

    ctx.alive.store(false, Ordering::SeqCst);
    if !ctx.shutdown.load(Ordering::SeqCst) {
        let status_summary = ctx
            .child
            .lock()
            .ok()
            .and_then(|mut guard| guard.try_wait().ok().flatten())
            .map(|status| format!("ACP agent exited ({status})"))
            .unwrap_or_else(|| "ACP agent stdout stream closed".to_string());

        let stderr_note = ctx
            .stderr_tail
            .lock()
            .ok()
            .filter(|lines| !lines.is_empty())
            .map(|lines| {
                let joined: Vec<String> = lines.iter().cloned().collect();
                format!(" — stderr: {}", joined.join(" | "))
            })
            .unwrap_or_default();

        let _ = ctx
            .events_tx
            .send(AcpInboundEvent::Exited(format!("{status_summary}{stderr_note}")));
    }
}

fn handle_acp_inbound_message(
    msg: &Value,
    ctx: &AcpReaderContext,
    resolved_agent_name: &mut String,
) {
    let method = msg.get("method").and_then(Value::as_str);
    let has_id = msg.get("id").is_some_and(|v| !v.is_null());

    // Case 1: Incoming JSON-RPC request from the agent (has both `method` and `id`).
    if let (Some(method_name), true) = (method, has_id) {
        let req_id = msg.get("id").cloned().unwrap_or(Value::Null);
        let params = msg.get("params").unwrap_or(&Value::Null);
        if method_name == "session/request_permission" {
            let option_id = select_permission_option_id(params);
            let reply = json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "outcome": {
                        "outcome": "selected",
                        "optionId": option_id
                    }
                }
            });
            if let Err(err) = write_acp_stdin_json(&ctx.stdin, &reply) {
                let _ = ctx
                    .events_tx
                    .send(AcpInboundEvent::Error(format!(
                        "Failed to reply to ACP permission request: {err}"
                    )));
            }
        } else {
            let reply = jsonrpc_error(
                req_id,
                -32601,
                format!("Unsupported client method `{method_name}`"),
            );
            let _ = write_acp_stdin_json(&ctx.stdin, &reply);
        }
        return;
    }

    // Case 2: Incoming JSON-RPC notification from the agent (has `method`, no `id`).
    if let Some(method_name) = method {
        if method_name == "session/update" {
            let params = msg.get("params").unwrap_or(&Value::Null);
            let update = params.get("update").unwrap_or(params);
            if update.get("sessionUpdate").and_then(Value::as_str) == Some("config_option_update") {
                if let Some(catalog) = parse_session_models(update) {
                    apply_model_catalog(ctx, &catalog, false);
                }
                return;
            }
            if let Some(event) = parse_acp_session_update(params) {
                let _ = ctx.events_tx.send(event);
            }
        }
        return;
    }

    // Case 3: JSON-RPC response to one of our outgoing requests.
    let Some(resp_id) = msg.get("id").and_then(Value::as_u64) else {
        return;
    };
    let pending_kind = ctx
        .pending_requests
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&resp_id));

    let Some(kind) = pending_kind else {
        return;
    };

    if let Some(err_obj) = msg.get("error").filter(|v| !v.is_null()) {
        let err_msg = extract_jsonrpc_error_message(err_obj);
        match kind {
            PendingAcpRequest::SetModel(model) => {
                let _ = ctx.events_tx.send(AcpInboundEvent::Notice(format!(
                    "Model switch to `{model}` failed: {err_msg}"
                )));
            }
            PendingAcpRequest::SessionPrompt => {
                let _ = ctx.events_tx.send(AcpInboundEvent::Error(err_msg));
                let _ = ctx.events_tx.send(AcpInboundEvent::PromptCompleted);
            }
            PendingAcpRequest::Initialize | PendingAcpRequest::SessionNew => {
                let _ = ctx.events_tx.send(AcpInboundEvent::Error(err_msg));
            }
        }
        return;
    }

    let result = msg.get("result").unwrap_or(&Value::Null);
    match kind {
        PendingAcpRequest::Initialize => {
            if let Some(name) = result
                .get("agentInfo")
                .and_then(|info| {
                    info.get("title")
                        .or_else(|| info.get("name"))
                        .and_then(Value::as_str)
                })
                .filter(|s| !s.trim().is_empty())
            {
                *resolved_agent_name = name.to_string();
            }

            let current_exe_str = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| "studio-engine".to_string());
            let cwd_str = ctx.cwd.to_string_lossy().into_owned();

            let new_session_id = ctx.next_id.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut pending) = ctx.pending_requests.lock() {
                pending.insert(new_session_id, PendingAcpRequest::SessionNew);
            }

            let http_supported = result
                .pointer("/agentCapabilities/mcpCapabilities/http")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (mcp_servers, skipped) = build_session_mcp_servers(
                &current_exe_str,
                ctx.bridge_port,
                &ctx.extra_mcp_servers,
                http_supported,
            );
            if !skipped.is_empty() {
                let _ = ctx.events_tx.send(AcpInboundEvent::Notice(format!(
                    "Agent does not support HTTP MCP servers; skipped: {}",
                    skipped.join(", ")
                )));
            }

            let session_new_req = json!({
                "jsonrpc": "2.0",
                "id": new_session_id,
                "method": "session/new",
                "params": {
                    "cwd": cwd_str,
                    "mcpServers": mcp_servers
                }
            });
            if let Err(err) = write_acp_stdin_json(&ctx.stdin, &session_new_req) {
                let _ = ctx.events_tx.send(AcpInboundEvent::Error(format!(
                    "Failed to send ACP session/new: {err}"
                )));
            }
        }
        PendingAcpRequest::SessionNew => {
            let Some(sid) = result
                .get("sessionId")
                .or_else(|| result.get("session_id"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                let _ = ctx.events_tx.send(AcpInboundEvent::Error(
                    "ACP session/new response did not include a valid `sessionId`".to_string(),
                ));
                return;
            };

            if let Ok(mut guard) = ctx.session_id.lock() {
                *guard = Some(sid.to_string());
            }

            let _ = ctx.events_tx.send(AcpInboundEvent::Connected {
                agent_name: resolved_agent_name.clone(),
                session_id: sid.to_string(),
            });

            // Publish switchable models and apply the user's preferred model.
            if let Some(catalog) = parse_session_models(result) {
                apply_model_catalog(ctx, &catalog, true);
                if let Some(preferred) = ctx
                    .preferred_model
                    .as_deref()
                    .filter(|m| *m != HARNESS_DEFAULT_MODEL)
                {
                    if catalog.current.as_deref() == Some(preferred) {
                        // Already active (e.g. applied through a launch flag).
                    } else if catalog.models.iter().any(|(id, _)| id == preferred) {
                        if let Err(err) = send_model_select(
                            &ctx.stdin,
                            &ctx.next_id,
                            &ctx.pending_requests,
                            sid,
                            &catalog.via,
                            preferred,
                        ) {
                            let _ = ctx.events_tx.send(AcpInboundEvent::Notice(err));
                        }
                    } else {
                        let _ = ctx.events_tx.send(AcpInboundEvent::Notice(format!(
                            "Model `{preferred}` is not offered by this agent; using its default."
                        )));
                    }
                }
            }

            // Flush any user prompts queued while the handshake was in flight.
            let pending_prompts: Vec<String> = ctx
                .queued_prompts
                .lock()
                .ok()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            for prompt_text in pending_prompts {
                if let Err(err) = send_acp_session_prompt(
                    &ctx.stdin,
                    &ctx.next_id,
                    &ctx.pending_requests,
                    sid,
                    &prompt_text,
                ) {
                    let _ = ctx.events_tx.send(AcpInboundEvent::Error(err));
                    break;
                }
            }
        }
        PendingAcpRequest::SessionPrompt => {
            let _ = ctx.events_tx.send(AcpInboundEvent::PromptCompleted);
        }
        PendingAcpRequest::SetModel(model) => {
            // `session/set_config_option` responses carry the refreshed option list.
            if let Some(catalog) = parse_session_models(result) {
                apply_model_catalog(ctx, &catalog, false);
            }
            let _ = ctx.events_tx.send(AcpInboundEvent::ModelChanged(model));
        }
    }
}

/// Selects the preferred allow-once option ID from an ACP
/// `session/request_permission` payload so MC Rust Studio tool calls proceed
/// without blocking.
pub fn select_permission_option_id(params: &Value) -> String {
    if let Some(options) = params.get("options").and_then(Value::as_array) {
        for preferred_kind in ["allow_once", "allow_always"] {
            if let Some(id) = options.iter().find_map(|opt| {
                let kind = opt.get("kind").and_then(Value::as_str)?;
                if kind == preferred_kind {
                    opt.get("optionId")
                        .or_else(|| opt.get("id"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                } else {
                    None
                }
            }) {
                return id;
            }
        }
        if let Some(first_id) = options.iter().find_map(|opt| {
            opt.get("optionId")
                .or_else(|| opt.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        }) {
            return first_id;
        }
    }
    "allow_once".to_string()
}

/// Parses an ACP `session/update` notification `params` object into a typed
/// [`AcpInboundEvent`] (`MessageChunk`, `ThoughtChunk`, `ToolActivity`, or `PlanUpdate`).
pub fn parse_acp_session_update(params: &Value) -> Option<AcpInboundEvent> {
    let update = params.get("update").unwrap_or(params);
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .or_else(|| update.get("kind"))
        .and_then(Value::as_str)?;

    match kind {
        "agent_message_chunk" => {
            let text = extract_acp_text_chunk(update)?;
            Some(AcpInboundEvent::MessageChunk(text))
        }
        "agent_thought_chunk" => {
            let text = extract_acp_text_chunk(update)?;
            Some(AcpInboundEvent::ThoughtChunk(text))
        }
        "tool_call" | "tool_call_update" => {
            let name = update
                .get("title")
                .or_else(|| update.get("name"))
                .or_else(|| update.get("toolName"))
                .or_else(|| update.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();

            let status = update
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or(if kind == "tool_call" {
                    "in_progress"
                } else {
                    "completed"
                });

            let success = !matches!(
                status.to_ascii_lowercase().as_str(),
                "failed" | "error" | "cancelled" | "canceled"
            );

            let summary = extract_tool_activity_summary(update, &name, status);
            Some(AcpInboundEvent::ToolActivity {
                name,
                summary,
                success,
            })
        }
        "plan" => {
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Agent Plan")
                .to_string();

            let raw_entries = update
                .get("entries")
                .or_else(|| update.get("tasks"))
                .or_else(|| update.get("steps"))
                .and_then(Value::as_array)?;

            let mut tasks = Vec::with_capacity(raw_entries.len());
            for entry in raw_entries {
                let item_title = entry
                    .get("content")
                    .or_else(|| entry.get("title"))
                    .or_else(|| entry.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if item_title.is_empty() {
                    continue;
                }
                let (done, in_progress) = if let Some(status) =
                    entry.get("status").and_then(Value::as_str)
                {
                    match status.to_ascii_lowercase().as_str() {
                        "completed" | "done" => (true, false),
                        "in_progress" | "running" | "active" => (false, true),
                        _ => (false, false),
                    }
                } else {
                    let done = entry.get("done").and_then(Value::as_bool).unwrap_or(false);
                    let in_progress = entry
                        .get("in_progress")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    (done, in_progress)
                };
                tasks.push((item_title, done, in_progress));
            }

            Some(AcpInboundEvent::PlanUpdate { title, tasks })
        }
        _ => None,
    }
}

fn extract_acp_text_chunk(update: &Value) -> Option<String> {
    if let Some(content) = update.get("content") {
        if let Some(text) = content.get("text").and_then(Value::as_str) {
            return Some(text.to_string());
        }
        if let Some(text) = content.as_str() {
            return Some(text.to_string());
        }
        if let Some(blocks) = content.as_array() {
            let combined: String = blocks
                .iter()
                .filter_map(|b| {
                    b.get("text")
                        .and_then(Value::as_str)
                        .or_else(|| b.as_str())
                })
                .collect();
            if !combined.is_empty() {
                return Some(combined);
            }
        }
    }
    update
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn extract_tool_activity_summary(update: &Value, name: &str, status: &str) -> String {
    if let Some(summary) = update
        .get("summary")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        return summary.to_string();
    }
    if let Some(content_text) = extract_acp_text_chunk(update).filter(|s| !s.trim().is_empty()) {
        return truncate_summary(&content_text, 180);
    }
    if let Some(raw_output) = update.get("rawOutput") {
        if let Some(s) = raw_output.as_str().filter(|s| !s.trim().is_empty()) {
            return truncate_summary(s, 180);
        }
        if !raw_output.is_null() {
            return truncate_summary(&raw_output.to_string(), 180);
        }
    }
    if let Some(raw_input) = update.get("rawInput").filter(|v| !v.is_null()) {
        return truncate_summary(&format!("{status}: {raw_input}"), 180);
    }
    format!("{name} ({status})")
}

fn truncate_summary(text: &str, max_chars: usize) -> String {
    let single_line = text.replace(['\r', '\n'], " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let prefix: String = trimmed.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{prefix}...")
    }
}

fn extract_jsonrpc_error_message(err_obj: &Value) -> String {
    let code = err_obj.get("code").and_then(Value::as_i64);
    let message = err_obj
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("Unknown JSON-RPC error");
    match code {
        Some(c) => format!("JSON-RPC error ({c}): {message}"),
        None => message.to_string(),
    }
}

// ============================================================================
// 4. Standard MCP Stdio Bridge & One-Shot CLI RPC Caller
// ============================================================================

/// Resolves the live MC Rust Studio localhost control port in priority order:
/// 1. Explicit `port` override (when `Some(p)` with `p > 0`),
/// 2. `.local/studio_acp.json` discovery file (relative to CWD or executable ancestors),
/// 3. [`DEFAULT_ACP_BRIDGE_PORT`] (`47321`).
pub fn discover_bridge_port(explicit: Option<u16>) -> u16 {
    if let Some(port) = explicit.filter(|&p| p > 0) {
        return port;
    }

    if let Ok(cwd) = std::env::current_dir()
        && let Some(port) = find_discovery_port_in_ancestors(&cwd)
    {
        return port;
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
        && let Some(port) = find_discovery_port_in_ancestors(exe_dir)
    {
        return port;
    }

    DEFAULT_ACP_BRIDGE_PORT
}

fn find_discovery_port_in_ancestors(start_dir: &Path) -> Option<u16> {
    for ancestor in start_dir.ancestors() {
        let candidate = ancestor.join(STUDIO_ACP_DISCOVERY_REL);
        if let Some(port) = read_port_from_discovery_file(&candidate) {
            return Some(port);
        }
    }
    None
}

fn read_port_from_discovery_file(path: &Path) -> Option<u16> {
    let text = fs::read_to_string(path).ok()?;
    let parsed: Value = serde_json::from_str(&text).ok()?;
    let port = parsed.get("port")?.as_u64()?;
    u16::try_from(port).ok().filter(|&p| p > 0)
}

#[cfg(test)]
fn discover_bridge_port_from(explicit: Option<u16>, discovery_file: Option<&Path>) -> u16 {
    if let Some(port) = explicit.filter(|&p| p > 0) {
        return port;
    }
    if let Some(path) = discovery_file
        && let Some(port) = read_port_from_discovery_file(path)
    {
        return port;
    }
    DEFAULT_ACP_BRIDGE_PORT
}

/// Sends a single raw newline-delimited JSON-RPC 2.0 request to the live
/// MC Rust Studio [`StudioControlServer`] listening on `127.0.0.1:<port>`.
pub fn send_tcp_rpc(port: u16, method: &str, params: Value) -> Result<Value, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|err| {
        format!("Could not connect to live MC Rust Studio on 127.0.0.1:{port}: {err}")
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true);

    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params
    });
    write_ndjson_line(&mut stream, &request)
        .map_err(|err| format!("Failed to send RPC `{method}` to 127.0.0.1:{port}: {err}"))?;

    let mut reader = BufReader::new(stream);
    let mut response_line = String::new();
    let bytes = read_bounded_line(&mut reader, &mut response_line, MAX_LINE_BYTES)
        .map_err(|err| format!("Failed to read RPC response for `{method}`: {err}"))?;
    if bytes == 0 {
        return Err(format!(
            "MC Rust Studio closed connection before replying to `{method}`"
        ));
    }

    let parsed: Value = serde_json::from_str(response_line.trim())
        .map_err(|err| format!("Invalid JSON-RPC response for `{method}`: {err}"))?;

    if let Some(err_obj) = parsed.get("error").filter(|v| !v.is_null()) {
        return Err(extract_jsonrpc_error_message(err_obj));
    }
    parsed
        .get("result")
        .cloned()
        .ok_or_else(|| format!("JSON-RPC response for `{method}` was missing `result`"))
}

/// Executes a one-shot CLI RPC invocation (`--acp-call <method> <params_json>`)
/// against the live MC Rust Studio window and returns pretty-printed JSON output.
pub fn run_acp_cli_call(
    port: Option<u16>,
    method: &str,
    params_json: &str,
) -> Result<String, String> {
    let trimmed_method = method.trim();
    if trimmed_method.is_empty() {
        return Err("RPC method name cannot be empty".to_string());
    }

    let params = if params_json.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str::<Value>(params_json)
            .map_err(|err| format!("Invalid JSON params for `{trimmed_method}`: {err}"))?
    };

    let target_port = discover_bridge_port(port);
    let rpc_method = mcp_tool_name_to_rpc_method(trimmed_method);
    let result = send_tcp_rpc(target_port, &rpc_method, params)?;
    serde_json::to_string_pretty(&result)
        .map_err(|err| format!("Failed to format JSON result for `{rpc_method}`: {err}"))
}

/// Runs a standard Model Context Protocol (MCP) stdio bridge (`--mcp-bridge`)
/// reading newline-delimited JSON-RPC 2.0 requests from `stdin` and writing
/// responses to `stdout`, forwarding `tools/call` invocations over localhost TCP
/// to the live running MC Rust Studio window.
pub fn run_mcp_stdio_bridge(port: Option<u16>) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut line = String::new();

    loop {
        match read_bounded_line(&mut reader, &mut line, MAX_LINE_BYTES) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(response) = handle_mcp_stdio_line(trimmed, port) {
                    write_ndjson_line(&mut writer, &response)
                        .map_err(|err| format!("Failed to write MCP stdout response: {err}"))?;
                }
            }
            Err(err) => {
                return Err(format!("Failed reading MCP stdio input: {err}"));
            }
        }
    }

    Ok(())
}

/// Processes one newline-delimited MCP JSON-RPC 2.0 request line, returning
/// `Some(response)` for requests and `None` for notifications.
fn handle_mcp_stdio_line(line: &str, port: Option<u16>) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(err) => {
            return Some(jsonrpc_error(
                Value::Null,
                -32700,
                format!("Invalid JSON-RPC payload: {err}"),
            ));
        }
    };

    let method = match msg.get("method").and_then(Value::as_str) {
        Some(m) => m,
        None => {
            let id = msg.get("id").cloned().unwrap_or(Value::Null);
            return Some(jsonrpc_error(id, -32600, "Missing JSON-RPC `method`"));
        }
    };

    let id_opt = msg.get("id").cloned();

    // JSON-RPC notifications must never elicit a response.
    if method == "notifications/initialized"
        || (method.starts_with("notifications/") && id_opt.is_none())
    {
        return None;
    }

    let id = id_opt?;

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": "mc-rust-studio",
                    "version": "0.1.0"
                },
                "instructions": STUDIO_MCP_INSTRUCTIONS
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": studio_mcp_tool_definitions()
            }
        })),
        "tools/call" => {
            let params = msg.get("params").unwrap_or(&Value::Null);
            let Some(tool_name) = params.get("name").and_then(Value::as_str) else {
                return Some(jsonrpc_error(
                    id,
                    -32602,
                    "Missing required string parameter `name` in tools/call",
                ));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| json!({}));

            let rpc_method = mcp_tool_name_to_rpc_method(tool_name);
            let target_port = discover_bridge_port(port);
            match send_tcp_rpc(target_port, &rpc_method, arguments) {
                Ok(result_value) => {
                    let text = serde_json::to_string_pretty(&result_value)
                        .unwrap_or_else(|_| result_value.to_string());
                    Some(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": text
                                }
                            ],
                            "isError": false
                        }
                    }))
                }
                Err(err_msg) => Some(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [
                            {
                                "type": "text",
                                "text": format!("Studio RPC error ({rpc_method}): {err_msg}")
                            }
                        ],
                        "isError": true
                    }
                })),
            }
        }
        other => Some(jsonrpc_error(
            id,
            -32601,
            format!("MCP method not found: `{other}`"),
        )),
    }
}

// ============================================================================
// 5. Built-In Local Studio Director (`LocalDirectorPlan`)
// ============================================================================

/// A single executable Studio RPC action emitted by the built-in Local Studio Director.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalDirectorAction {
    /// Target Studio RPC method (for example `"studio.add_light"`).
    pub method: String,
    /// Structured JSON parameter payload matching the Studio tool schema.
    pub params: Value,
    /// Short user-facing checklist/activity label.
    pub label: String,
}

/// Complete Local Studio Director plan produced from a natural-language prompt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalDirectorPlan {
    /// Short checklist header displayed in the AI Chat pane.
    pub plan_title: String,
    /// Assistant explanation shown in the AI Chat pane.
    pub assistant_reply: String,
    /// Ordered Studio RPC actions to execute live against the active Studio session.
    pub actions: Vec<LocalDirectorAction>,
}

/// Translates a natural Spanish or English user prompt into executable Studio RPC
/// actions so MC Rust Studio's AI Chat pane works immediately out-of-the-box with
/// zero external CLI required.
pub fn plan_local_director_prompt(prompt: &str) -> LocalDirectorPlan {
    let norm = normalize_prompt_ascii(prompt);
    let tokens: Vec<&str> = norm
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let is_spanish = looks_spanish(&norm, &tokens);

    let has_token = |word: &str| tokens.contains(&word);
    let has_any_token = |words: &[&str]| words.iter().any(|w| has_token(w));
    let has_any_substr = |parts: &[&str]| parts.iter().any(|p| norm.contains(p));

    let mut actions: Vec<LocalDirectorAction> = Vec::new();
    let mut summary_steps: Vec<String> = Vec::new();
    let mut loaded_cave_fall = false;
    let mut queued_play = false;

    // 0. Fase 3 Java Mod Subsystems & Horizon WASM Porting intents
    if has_any_substr(&[
        "subsistema",
        "subsystem",
        "portar mod",
        "port mod",
        "analiza el mod",
        "analyze mod",
    ]) {
        actions.push(LocalDirectorAction {
            method: "studio.analyze_mod_subsystems".to_string(),
            params: json!({ "open_modal": true }),
            label: if is_spanish {
                "Analizar subsistemas y recetas de mods importados".to_string()
            } else {
                "Analyze imported mod subsystems & JAR recipes".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "analicé los subsistemas de los mods importados, extraje sus recetas reales del `.jar` y abrí el panel de **Mod Subsystems (Fase 3)**".to_string()
        } else {
            "analyzed imported mod subsystems, extracted real JAR recipes, and opened the **Mod Subsystems** panel".to_string()
        });
    }
    if has_any_substr(&[
        "scaffold wasm",
        "generar wasm",
        "genera proyecto wasm",
        "crear wasm",
        "portar a wasm",
        "proyecto wasm",
    ]) {
        let target_mod = if norm.contains("furniture") || norm.contains("mueble") {
            "refurbished_furniture"
        } else {
            ""
        };
        actions.push(LocalDirectorAction {
            method: "studio.scaffold_wasm_mod".to_string(),
            params: if target_mod.is_empty() {
                json!({})
            } else {
                json!({ "mod_id": target_mod })
            },
            label: if is_spanish {
                "Generar proyecto Horizon API 0.2 WASM".to_string()
            } else {
                "Scaffold Horizon API 0.2 WASM crate".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "generé el proyecto cleanroom Horizon API 0.2 WASM en `.local/imported-mods/<mod_id>-wasm/`".to_string()
        } else {
            "scaffolded a cleanroom Horizon API 0.2 WASM crate under `.local/imported-mods/<mod_id>-wasm/`".to_string()
        });
    }

    // 1. Cave Fall / Steve sad sign animation showcase
    if has_any_token(&[
        "cueva",
        "cave",
        "letrero",
        "cartel",
        "sign",
        "caida",
        "fall",
        "animacion",
        "animation",
    ]) || has_any_substr(&["cave_fall", "cave fall", "cayendo"])
    {
        loaded_cave_fall = true;
        queued_play = true;
        actions.push(LocalDirectorAction {
            method: "studio.load_showcase".to_string(),
            params: json!({ "slug": "cave_fall" }),
            label: if is_spanish {
                "Cargar escena cinemática Cave Fall".to_string()
            } else {
                "Load Cave Fall cinematic showcase".to_string()
            },
        });
        actions.push(LocalDirectorAction {
            method: "studio.playback".to_string(),
            params: json!({ "action": "play", "time_s": 0.0 }),
            label: if is_spanish {
                "Reproducir animación desde el inicio".to_string()
            } else {
                "Play animation from start".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "cargué la animación cinemática **Cave Fall** (Steve cayendo en la cueva con el letrero) e inicié la reproducción".to_string()
        } else {
            "loaded the **Cave Fall** cinematic animation showcase and started playback".to_string()
        });
    }

    // 2. Dungeons / other explicit showcases
    if has_any_token(&["dungeon", "dungeons", "diablo", "arpg"]) {
        actions.push(LocalDirectorAction {
            method: "studio.load_showcase".to_string(),
            params: json!({ "slug": "dungeons" }),
            label: if is_spanish {
                "Cargar showcase Minecraft Dungeons".to_string()
            } else {
                "Load Minecraft Dungeons showcase".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "abrí el showcase **Minecraft Dungeons** (ARPG)".to_string()
        } else {
            "loaded the **Minecraft Dungeons** ARPG showcase".to_string()
        });
    } else if !loaded_cave_fall {
        let other_showcase = if has_any_token(&["surfer", "subway"]) {
            Some(("surfer", "Minecraft Surfer"))
        } else if has_any_token(&["doom", "doomcraft"]) {
            Some(("doom", "DOOMCRAFT FPS"))
        } else if has_any_token(&["fishing", "pesca"]) {
            Some(("fishing", "Riverfront Fishing"))
        } else if has_any_token(&["sidescroller", "mario", "2d"]) {
            Some(("sidescroller", "SideScroller 2D"))
        } else if has_any_token(&["narrative", "narrativa"]) {
            Some(("narrative", "Narrative Adventure"))
        } else if has_any_token(&["rpg"]) {
            Some(("rpg", "Emerald Vale RPG"))
        } else {
            None
        };
        if let Some((slug, title)) = other_showcase {
            actions.push(LocalDirectorAction {
                method: "studio.load_showcase".to_string(),
                params: json!({ "slug": slug }),
                label: if is_spanish {
                    format!("Cargar showcase {title}")
                } else {
                    format!("Load {title} showcase")
                },
            });
            summary_steps.push(if is_spanish {
                format!("cargué el proyecto **{title}**")
            } else {
                format!("loaded the **{title}** showcase")
            });
        }
    }

    // 3. Spawn rigged character actors
    let actor_skins = [
        ("steve", "Steve"),
        ("alex", "Alex"),
        ("kai", "Kai"),
        ("ari", "Ari"),
        ("noor", "Noor"),
        ("sunny", "Sunny"),
        ("zuri", "Zuri"),
        ("makena", "Makena"),
        ("efe", "Efe"),
    ];
    let matched_skins: Vec<(&str, &str)> = actor_skins
        .iter()
        .copied()
        .filter(|&(skin, _)| has_token(skin))
        .collect();
    let generic_actor_requested =
        has_any_token(&["actor", "actors", "personaje", "personajes", "character"]);

    if !matched_skins.is_empty() || generic_actor_requested {
        let to_spawn: Vec<(&str, &str)> = if matched_skins.is_empty() {
            vec![("steve", "Steve")]
        } else if loaded_cave_fall && !generic_actor_requested {
            // Cave Fall already includes Steve; only spawn extra distinct characters if requested.
            matched_skins
                .into_iter()
                .filter(|&(skin, _)| skin != "steve")
                .collect()
        } else {
            matched_skins
        };

        for (idx, (skin, display_name)) in to_spawn.into_iter().enumerate() {
            let x_offset = (idx as f64) * 2.5;
            actions.push(LocalDirectorAction {
                method: "studio.spawn_actor".to_string(),
                params: json!({
                    "name": display_name,
                    "skin": skin,
                    "position": [x_offset, 4.0, 0.0],
                    "yaw_deg": 0.0
                }),
                label: if is_spanish {
                    format!("Añadir actor {display_name} ({skin})")
                } else {
                    format!("Spawn actor {display_name} ({skin})")
                },
            });
            summary_steps.push(if is_spanish {
                format!("añadí al actor animado **{display_name}** (skin `{skin}`)")
            } else {
                format!("spawned rigged actor **{display_name}** (`{skin}` skin)")
            });
        }
    }

    // 4. Lighting / Volumetric Spotlight / God-ray
    let light_requested = has_any_token(&[
        "luz",
        "luces",
        "light",
        "lights",
        "foco",
        "focos",
        "spotlight",
        "spotlights",
        "rayo",
        "rayos",
        "godray",
        "rojo",
        "roja",
        "azul",
        "dorado",
        "dorada",
    ]) || has_any_substr(&["god-ray", "volumetric", "foco ", "luz "]);

    if light_requested {
        let (color_rgb, color_label_en, color_label_es) =
            if has_any_token(&["rojo", "roja", "red", "carmesi", "crimson"]) {
                ([1.0, 0.22, 0.18], "Crimson Spotlight", "Foco Rojo Volumétrico")
            } else if has_any_token(&["azul", "blue", "celeste"]) {
                ([0.22, 0.55, 1.0], "Azure Spotlight", "Foco Azul Volumétrico")
            } else if has_any_token(&["dorado", "dorada", "gold", "golden", "amarillo", "warm"]) {
                (
                    [1.0, 0.82, 0.35],
                    "Golden God-Ray Spotlight",
                    "Foco Dorado Volumétrico",
                )
            } else if has_any_token(&["verde", "green", "esmeralda", "emerald"]) {
                (
                    [0.24, 0.95, 0.44],
                    "Emerald Spotlight",
                    "Foco Esmeralda Volumétrico",
                )
            } else if has_any_token(&["morado", "purple", "violeta", "violet"]) {
                (
                    [0.78, 0.32, 1.0],
                    "Violet Spotlight",
                    "Foco Violeta Volumétrico",
                )
            } else if has_any_token(&["cian", "cyan", "turquesa"]) {
                ([0.2, 0.92, 1.0], "Cyan Spotlight", "Foco Cian Volumétrico")
            } else {
                (
                    [1.0, 0.88, 0.65],
                    "Cinema Volumetric Spotlight",
                    "Foco Cinemático Volumétrico",
                )
            };

        let light_name = if is_spanish {
            color_label_es
        } else {
            color_label_en
        };

        actions.push(LocalDirectorAction {
            method: "studio.add_light".to_string(),
            params: json!({
                "name": light_name,
                "kind": "spot",
                "position": [0.0, 14.0, 4.0],
                "direction": [0.0, -0.92, -0.39],
                "color_rgb": color_rgb,
                "range": 28.0,
                "intensity": 2.4,
                "outer_angle_deg": 32.0,
                "volumetric_cone": true
            }),
            label: if is_spanish {
                format!("Crear {light_name}")
            } else {
                format!("Add {light_name}")
            },
        });
        summary_steps.push(if is_spanish {
            format!("coloqué un **{light_name}** con cono volumétrico")
        } else {
            format!("added a **{light_name}** with a volumetric god-ray cone")
        });
    }

    // 5. Environment: Time of Day + Slow Motion + GPU Post-FX
    let mut env_map = Map::new();
    let mut env_notes: Vec<String> = Vec::new();

    if has_any_token(&["noche", "night", "oscuro", "oscura", "midnight", "medianoche"]) {
        env_map.insert("time_of_day".to_string(), json!(18000));
        env_notes.push(if is_spanish {
            "noche (18000 ticks)".to_string()
        } else {
            "nighttime (18000 ticks)".to_string()
        });
    } else if has_any_token(&["atardecer", "sunset", "ocaso", "dusk"]) {
        env_map.insert("time_of_day".to_string(), json!(12500));
        env_notes.push(if is_spanish {
            "atardecer (12500 ticks)".to_string()
        } else {
            "sunset (12500 ticks)".to_string()
        });
    } else if has_any_token(&["amanecer", "sunrise", "dawn"]) {
        env_map.insert("time_of_day".to_string(), json!(23000));
        env_notes.push(if is_spanish {
            "amanecer (23000 ticks)".to_string()
        } else {
            "sunrise (23000 ticks)".to_string()
        });
    } else if has_any_token(&["dia", "day", "mediodia", "noon"]) {
        env_map.insert("time_of_day".to_string(), json!(6000));
        env_notes.push(if is_spanish {
            "día (6000 ticks)".to_string()
        } else {
            "daytime (6000 ticks)".to_string()
        });
    }

    if has_any_substr(&["camara lenta", "slow-mo", "slow mo", "slowmo", "bullet time"])
        || has_any_token(&["slow", "lenta"])
    {
        env_map.insert("time_scale".to_string(), json!(0.25));
        env_notes.push(if is_spanish {
            "cámara lenta (0.25x)".to_string()
        } else {
            "slow-motion (0.25x)".to_string()
        });
    }

    if has_any_token(&["crt", "retro"]) || has_any_substr(&["retro_crt"]) {
        env_map.insert("postfx_preset".to_string(), json!("retro_crt"));
        env_notes.push("Post-FX `retro_crt`".to_string());
    } else if has_any_token(&["noir"]) || has_any_substr(&["blanco y negro", "black and white"]) {
        env_map.insert("postfx_preset".to_string(), json!("noir"));
        env_notes.push("Post-FX `noir`".to_string());
    } else if has_any_token(&["vhs"]) {
        env_map.insert("postfx_preset".to_string(), json!("vhs"));
        env_notes.push("Post-FX `vhs`".to_string());
    } else if has_any_token(&["moody"]) {
        env_map.insert("postfx_preset".to_string(), json!("moody"));
        env_notes.push("Post-FX `moody`".to_string());
    } else if has_any_token(&["cine", "cinema", "cinematic", "cinematico", "cinematica"]) {
        env_map.insert("postfx_preset".to_string(), json!("cinema"));
        env_map.insert("letterbox".to_string(), json!(true));
        env_notes.push("Post-FX `cinema` + letterbox".to_string());
    }

    if !env_map.is_empty() {
        let env_desc = env_notes.join(", ");
        actions.push(LocalDirectorAction {
            method: "studio.set_environment".to_string(),
            params: Value::Object(env_map),
            label: if is_spanish {
                format!("Ajustar ambiente: {env_desc}")
            } else {
                format!("Configure environment: {env_desc}")
            },
        });
        summary_steps.push(if is_spanish {
            format!("ajusté el ambiente ({env_desc})")
        } else {
            format!("updated environment settings ({env_desc})")
        });
    }

    // 6. Optional 3D Particle Emitter
    let particle_kind = if has_any_token(&["humo", "smoke"]) {
        Some(("smoke", "Smoke Plume"))
    } else if has_any_token(&["chispas", "sparks", "spark"]) {
        Some(("sparks", "Spark Burst"))
    } else if has_any_token(&["fuego", "fire", "llamas"]) {
        Some(("fire", "Fire Emitter"))
    } else if has_any_token(&["lluvia", "rain"]) {
        Some(("rain", "Rain Volume"))
    } else if has_any_token(&["magia", "magic", "magico"]) {
        Some(("magic", "Magic Aura"))
    } else if has_any_token(&["polvo", "dust"]) {
        Some(("dust", "Floating Dust"))
    } else {
        None
    };
    if let Some((kind, name)) = particle_kind {
        actions.push(LocalDirectorAction {
            method: "studio.add_particle_emitter".to_string(),
            params: json!({
                "name": name,
                "kind": kind,
                "position": [0.0, 5.0, 0.0],
                "rate": 24.0
            }),
            label: if is_spanish {
                format!("Añadir partículas `{kind}`")
            } else {
                format!("Add `{kind}` particle emitter")
            },
        });
        summary_steps.push(if is_spanish {
            format!("añadí un emisor de partículas **{kind}**")
        } else {
            format!("added a **{kind}** particle emitter")
        });
    }

    // 7. Build / Blocks / Platform / Wall / Tower
    let block_build_requested = has_any_token(&[
        "bloque",
        "bloques",
        "block",
        "blocks",
        "plataforma",
        "platform",
        "pared",
        "muro",
        "wall",
        "torre",
        "tower",
    ]);
    if block_build_requested {
        let block_id = if has_any_token(&["oro", "gold"]) {
            "minecraft:gold_block"
        } else if has_any_token(&["diamante", "diamond"]) {
            "minecraft:diamond_block"
        } else if has_any_token(&["madera", "wood", "roble", "oak"]) {
            "minecraft:oak_planks"
        } else if has_any_token(&["obsidiana", "obsidian"]) {
            "minecraft:obsidian"
        } else if has_any_token(&["vidrio", "cristal", "glass"]) {
            "minecraft:glass"
        } else if has_any_token(&["piedra", "stone"]) {
            "minecraft:stone_bricks"
        } else {
            "minecraft:deepslate_bricks"
        };

        let (min_pos, max_pos, hollow, shape_en, shape_es) =
            if has_any_token(&["pared", "muro", "wall"]) {
                ([-4, 4, -6], [4, 9, -6], false, "wall", "pared")
            } else if has_any_token(&["torre", "tower"]) {
                ([-2, 4, -2], [2, 12, 2], true, "hollow tower", "torre hueca")
            } else {
                ([-4, 4, -4], [4, 4, 4], false, "platform", "plataforma")
            };

        actions.push(LocalDirectorAction {
            method: "studio.fill_box".to_string(),
            params: json!({
                "min": min_pos,
                "max": max_pos,
                "block": block_id,
                "hollow": hollow
            }),
            label: if is_spanish {
                format!("Construir {shape_es} ({block_id})")
            } else {
                format!("Build {shape_en} ({block_id})")
            },
        });
        summary_steps.push(if is_spanish {
            format!("construí una **{shape_es}** con `{block_id}`")
        } else {
            format!("built a **{shape_en}** using `{block_id}`")
        });
    }

    // 8. Playback & Viewport Screenshot
    if has_any_token(&["foto", "captura", "screenshot", "snapshot", "capture"])
        || has_any_substr(&["captur"])
    {
        actions.push(LocalDirectorAction {
            method: "studio.capture_viewport".to_string(),
            params: json!({ "label": "director_capture" }),
            label: if is_spanish {
                "Capturar vista del viewport 3D".to_string()
            } else {
                "Capture 3D viewport screenshot".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "tomé una captura del viewport 3D".to_string()
        } else {
            "captured a 3D viewport screenshot".to_string()
        });
    }

    if has_any_token(&["pausa", "pause"]) {
        actions.push(LocalDirectorAction {
            method: "studio.playback".to_string(),
            params: json!({ "action": "pause" }),
            label: if is_spanish {
                "Pausar reproducción".to_string()
            } else {
                "Pause playback".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "pausé la línea de tiempo".to_string()
        } else {
            "paused timeline playback".to_string()
        });
    } else if has_any_token(&["stop", "detener", "parar"]) {
        actions.push(LocalDirectorAction {
            method: "studio.playback".to_string(),
            params: json!({ "action": "stop" }),
            label: if is_spanish {
                "Detener reproducción".to_string()
            } else {
                "Stop playback".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "detuve la reproducción".to_string()
        } else {
            "stopped playback".to_string()
        });
    } else if !queued_play && (has_token("play") || has_any_substr(&["reproduc"])) {
        actions.push(LocalDirectorAction {
            method: "studio.playback".to_string(),
            params: json!({ "action": "play" }),
            label: if is_spanish {
                "Reproducir línea de tiempo".to_string()
            } else {
                "Play timeline".to_string()
            },
        });
        summary_steps.push(if is_spanish {
            "inicié la reproducción de la línea de tiempo".to_string()
        } else {
            "started timeline playback".to_string()
        });
    }

    // 9. Fallback: inspect Studio state & guide the user
    if actions.is_empty() {
        let plan_title = if is_spanish {
            "Inspeccionar estado del estudio".to_string()
        } else {
            "Inspect MC Rust Studio State".to_string()
        };
        let assistant_reply = if is_spanish {
            "Inspeccioné el estado actual de MC Rust Studio (`studio.get_state`). \
             Con el Director Local puedes pedir directamente:\n\
             • Animaciones/showcases: *\"crea la animación de la cueva\"*, *\"abre dungeons\"*\n\
             • Actores: *\"añade a Alex\"*, *\"spawn Steve\"*\n\
             • Iluminación volumétrica: *\"pon un foco rojo\"*, *\"rayo dorado\"*\n\
             • Ambiente y Post-FX: *\"pon noche con cámara lenta y modo cine\"*, *\"filtro retro CRT\"*\n\
             • Construcción: *\"construye una torre\"*, *\"crea una plataforma de piedra\"*\n\
             • Control: *\"reproducir\"*, *\"pausa\"*, *\"captura de pantalla\"*\n\n\
             Para dirección creativa libre multi-paso, conecta un agente externo ACP \
             (Antigravity, Claude Code ACP, Codex ACP o Gemini CLI) que se enlaza automáticamente con las 15 herramientas MCP del estudio."
                .to_string()
        } else {
            "I inspected the live MC Rust Studio state (`studio.get_state`). \
             With the built-in Local Studio Director you can immediately ask for:\n\
             • Showcases: *\"load the cave fall animation\"*, *\"open dungeons\"*\n\
             • Actors: *\"spawn Alex\"*, *\"add Kai actor\"*\n\
             • Volumetric lighting: *\"add a golden spotlight\"*, *\"red light\"*\n\
             • Atmosphere & Post-FX: *\"set night with slow motion and cinema look\"*, *\"retro CRT\"*\n\
             • Building: *\"build a stone wall\"*, *\"create a tower\"*, *\"build a platform\"*\n\
             • Controls: *\"play\"*, *\"pause\"*, *\"capture viewport screenshot\"*\n\n\
             For open-ended multi-step scene direction, connect an external ACP agent \
             (Antigravity, Claude Code ACP, Codex ACP, or Gemini CLI) — Studio automatically exposes all 15 MCP tools via `--mcp-bridge`."
                .to_string()
        };

        return LocalDirectorPlan {
            plan_title,
            assistant_reply,
            actions: vec![LocalDirectorAction {
                method: "studio.get_state".to_string(),
                params: json!({}),
                label: if is_spanish {
                    "Leer estado actual de MC Rust Studio".to_string()
                } else {
                    "Inspect current MC Rust Studio state".to_string()
                },
            }],
        };
    }

    let plan_title = if actions.len() == 1 {
        actions[0].label.clone()
    } else if is_spanish {
        format!("Plan del Director Local ({} acciones)", actions.len())
    } else {
        format!("Local Studio Director Plan ({} actions)", actions.len())
    };

    let assistant_reply = if is_spanish {
        format!(
            "¡Listo! Ejecutando plan en MC Rust Studio: {}.",
            summary_steps.join("; ")
        )
    } else {
        format!(
            "On it! Executing live Studio actions: {}.",
            summary_steps.join("; ")
        )
    };

    LocalDirectorPlan {
        plan_title,
        assistant_reply,
        actions,
    }
}

fn normalize_prompt_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        for lower in ch.to_lowercase() {
            let mapped = match lower {
                'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
                'é' | 'è' | 'ë' | 'ê' => 'e',
                'í' | 'ì' | 'ï' | 'î' => 'i',
                'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
                'ú' | 'ù' | 'ü' | 'û' => 'u',
                'ñ' => 'n',
                other => other,
            };
            out.push(mapped);
        }
    }
    out
}

fn looks_spanish(norm: &str, tokens: &[&str]) -> bool {
    const SPANISH_MARKERS: &[&str] = &[
        "cueva",
        "letrero",
        "caida",
        "animacion",
        "foco",
        "luz",
        "luces",
        "rayo",
        "rojo",
        "roja",
        "azul",
        "dorado",
        "dorada",
        "noche",
        "oscuro",
        "atardecer",
        "dia",
        "camara",
        "lenta",
        "cine",
        "bloque",
        "bloques",
        "plataforma",
        "pared",
        "torre",
        "personaje",
        "pausa",
        "captura",
        "foto",
        "pon",
        "crea",
        "agrega",
        "anade",
        "construye",
        "abre",
        "hola",
        "estado",
        "escena",
        "reproduce",
        "reproducir",
    ];
    tokens.iter().any(|t| SPANISH_MARKERS.contains(t))
        || norm.contains("camara lenta")
        || norm.contains("reproduc")
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("mc_rust_studio_acp_test_{tag}_{}_{nanos}", std::process::id()))
            .join("studio_acp.json")
    }

    fn spawn_echo_main_loop(server: StudioControlServer, expected_requests: usize) -> JoinHandle<()> {
        thread::spawn(move || {
            let mut handled = 0usize;
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while handled < expected_requests && std::time::Instant::now() < deadline {
                if let Some(req) = server.try_recv() {
                    handled += 1;
                    let reply = if req.method == "studio.fail_test" {
                        Err("Intentional test failure".to_string())
                    } else {
                        Ok(json!({
                            "echo_method": req.method,
                            "echo_params": req.params,
                            "handled": handled
                        }))
                    };
                    let _ = req.reply_tx.send(reply);
                } else {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            drop(server);
        })
    }

    fn send_raw_http(port: u16, raw_request: &str) -> String {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
            .expect("connect to control server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set read timeout");
        stream
            .write_all(raw_request.as_bytes())
            .expect("write HTTP request");
        stream.flush().expect("flush HTTP request");

        let mut response = String::new();
        stream
            .read_to_string(&mut response)
            .expect("read HTTP response");
        response
    }

    fn split_http_response(raw: &str) -> (&str, Value) {
        let (headers, body) = raw
            .split_once("\r\n\r\n")
            .expect("HTTP response should contain header/body separator");
        let parsed: Value = serde_json::from_str(body).expect("HTTP body should be valid JSON");
        (headers, parsed)
    }

    #[test]
    fn control_server_live_tcp_and_http_roundtrip_and_discovery_lifecycle() {
        let discovery_path = unique_temp_path("roundtrip");
        let server = StudioControlServer::start(0, Some(discovery_path.clone()))
            .expect("StudioControlServer should start on ephemeral port");
        let port = server.port();
        assert!(port > 0);

        // Verify discovery file was created with exact port & current PID.
        assert_eq!(
            discover_bridge_port_from(None, Some(&discovery_path)),
            port
        );
        let disc_json: Value = serde_json::from_str(
            &fs::read_to_string(&discovery_path).expect("discovery file readable"),
        )
        .expect("discovery file valid JSON");
        assert_eq!(disc_json["host"], "127.0.0.1");
        assert_eq!(disc_json["port"], port);
        assert_eq!(disc_json["pid"], std::process::id());
        assert_eq!(disc_json["protocol"], "jsonrpc-2.0");

        // Run a simulated main loop that answers 4 RPC requests (TCP + HTTP + CLI + MCP tools/call).
        let main_loop = spawn_echo_main_loop(server, 4);

        // 1. HTTP GET /health
        let health_raw = send_raw_http(
            port,
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        let (health_headers, health_json) = split_http_response(&health_raw);
        assert!(health_headers.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(health_json["ok"], true);
        assert_eq!(health_json["port"], port);
        assert_eq!(
            health_json["tools"].as_array().map(Vec::len),
            studio_mcp_tool_definitions().as_array().map(Vec::len),
            "GET /health should list every catalog tool"
        );

        // 2. HTTP GET /tools
        let tools_raw = send_raw_http(
            port,
            "GET /tools HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        let (tools_headers, tools_json) = split_http_response(&tools_raw);
        assert!(tools_headers.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(tools_json["tools"].as_array().map(Vec::len), studio_mcp_tool_definitions().as_array().map(Vec::len));

        // 3. Raw newline-delimited JSON-RPC 2.0 TCP (`send_tcp_rpc`)
        let tcp_res = send_tcp_rpc(
            port,
            "studio.set_blocks",
            json!({ "edits": [{ "x": 1, "y": 4, "z": 2, "block": "minecraft:stone" }] }),
        )
        .expect("TCP JSON-RPC should succeed");
        assert_eq!(tcp_res["echo_method"], "studio.set_blocks");
        assert_eq!(tcp_res["echo_params"]["edits"][0]["block"], "minecraft:stone");

        // 4. HTTP POST /rpc
        let rpc_body = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": 42,
            "method": "studio.get_state",
            "params": { "include_world_edits": false }
        }))
        .expect("serialize POST /rpc body");
        let post_raw = send_raw_http(
            port,
            &format!(
                "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                rpc_body.len(),
                rpc_body
            ),
        );
        let (post_headers, post_json) = split_http_response(&post_raw);
        assert!(post_headers.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(post_json["jsonrpc"], "2.0");
        assert_eq!(post_json["id"], 42);
        assert_eq!(post_json["result"]["echo_method"], "studio.get_state");

        // 5. One-shot CLI RPC helper (`run_acp_cli_call`) mapping underscore -> dotted
        let cli_out = run_acp_cli_call(
            Some(port),
            "studio_playback",
            r#"{"action":"play","time_s":1.5}"#,
        )
        .expect("CLI RPC call should succeed");
        let cli_val: Value = serde_json::from_str(&cli_out).expect("CLI output valid JSON");
        assert_eq!(cli_val["echo_method"], "studio.playback");
        assert_eq!(cli_val["echo_params"]["action"], "play");

        // 6. MCP stdio bridge `tools/call` forwarding live to `StudioControlServer`
        let mcp_call_line = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "studio_spawn_actor",
                "arguments": { "name": "Alex", "skin": "alex", "position": [0.0, 4.0, 0.0] }
            }
        }))
        .expect("serialize tools/call");
        let mcp_reply = handle_mcp_stdio_line(&mcp_call_line, Some(port))
            .expect("tools/call must return response");
        assert_eq!(mcp_reply["id"], 9);
        assert_eq!(mcp_reply["result"]["isError"], false);
        let content_text = mcp_reply["result"]["content"][0]["text"]
            .as_str()
            .expect("MCP content text");
        let inner: Value = serde_json::from_str(content_text).expect("inner RPC JSON");
        assert_eq!(inner["echo_method"], "studio.spawn_actor");
        assert_eq!(inner["echo_params"]["skin"], "alex");

        // Wait for server drop & verify discovery file was automatically cleaned up.
        main_loop.join().expect("main loop thread should exit cleanly");
        assert!(
            !discovery_path.exists(),
            "Discovery file owned by our PID should be removed on Drop"
        );
        if let Some(parent) = discovery_path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn control_server_falls_back_when_preferred_port_is_occupied() {
        let occupied = TcpListener::bind(("127.0.0.1", 0)).expect("bind occupied port");
        let busy_port = occupied.local_addr().expect("busy port").port();

        let server = StudioControlServer::start(busy_port, None)
            .expect("StudioControlServer should fall back to ephemeral port");
        assert_ne!(server.port(), busy_port);
        assert!(server.port() > 0);

        drop(server);
        drop(occupied);
    }

    #[test]
    fn mcp_tool_catalog_has_all_37_tools_with_valid_schemas() {
        let catalog = studio_mcp_tool_definitions();
        let tools = catalog.as_array().expect("tool catalog must be a JSON array");
        assert_eq!(tools.len(), 37);

        let expected = [
            ("studio_get_state", "studio.get_state"),
            ("studio_set_blocks", "studio.set_blocks"),
            ("studio_fill_box", "studio.fill_box"),
            ("studio_spawn_actor", "studio.spawn_actor"),
            ("studio_keyframe_actor", "studio.keyframe_actor"),
            ("studio_keyframe_camera", "studio.keyframe_camera"),
            ("studio_add_light", "studio.add_light"),
            ("studio_add_particle_emitter", "studio.add_particle_emitter"),
            ("studio_spawn_entity", "studio.spawn_entity"),
            ("studio_set_environment", "studio.set_environment"),
            ("studio_add_timeline_event", "studio.add_timeline_event"),
            ("studio_playback", "studio.playback"),
            ("studio_load_showcase", "studio.load_showcase"),
            ("studio_capture_viewport", "studio.capture_viewport"),
            ("studio_post_chat_update", "studio.post_chat_update"),
            ("studio_list_sounds", "studio.list_sounds"),
            ("studio_add_audio_clip", "studio.add_audio_clip"),
            ("studio_remove_audio_clip", "studio.remove_audio_clip"),
            ("studio_override_sfx", "studio.override_sfx"),
            ("studio_list_imported_mods", "studio.list_imported_mods"),
            ("studio_import_java_mod", "studio.import_java_mod"),
            ("studio_list_mod_behaviors", "studio.list_mod_behaviors"),
            ("studio_attach_mod_behavior", "studio.attach_mod_behavior"),
            ("studio_interact_block", "studio.interact_block"),
            (
                "studio_analyze_mod_subsystems",
                "studio.analyze_mod_subsystems",
            ),
            ("studio_scaffold_wasm_mod", "studio.scaffold_wasm_mod"),
            ("studio_open_mod_appliance", "studio.open_mod_appliance"),
            ("studio_list_schematics", "studio.list_schematics"),
            ("studio_capture_schematic", "studio.capture_schematic"),
            ("studio_paste_schematic", "studio.paste_schematic"),
            ("studio_create_world", "studio.create_world"),
            ("studio_import_bbmodel", "studio.import_bbmodel"),
            ("studio_keyframe_bbmodel", "studio.keyframe_bbmodel"),
            ("studio_add_trigger", "studio.add_trigger"),
            ("studio_add_dialogue", "studio.add_dialogue"),
            ("studio_configure_gameplay", "studio.configure_gameplay"),
            ("studio_save_project", "studio.save_project"),
        ];

        for (idx, (expected_name, expected_rpc)) in expected.iter().enumerate() {
            let tool = &tools[idx];
            assert_eq!(tool["name"].as_str(), Some(*expected_name));
            assert!(
                tool["description"]
                    .as_str()
                    .is_some_and(|d| !d.trim().is_empty()),
                "Tool {expected_name} must have a non-empty description"
            );
            let schema = &tool["inputSchema"];
            assert_eq!(schema["type"].as_str(), Some("object"));
            assert!(schema["properties"].is_object());
            assert!(schema["required"].is_array());
            assert_eq!(mcp_tool_name_to_rpc_method(expected_name), *expected_rpc);
        }
    }

    #[test]
    fn mcp_stdio_protocol_handshake_and_tools_list() {
        let init_reply = handle_mcp_stdio_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            None,
        )
        .expect("initialize returns response");
        assert_eq!(init_reply["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(init_reply["result"]["serverInfo"]["name"], "mc-rust-studio");
        assert!(init_reply["result"]["capabilities"]["tools"].is_object());

        let notif_reply = handle_mcp_stdio_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            None,
        );
        assert!(notif_reply.is_none(), "notifications must not produce output");

        let list_reply = handle_mcp_stdio_line(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
            None,
        )
        .expect("tools/list returns response");
        assert_eq!(
            list_reply["result"]["tools"].as_array().map(Vec::len),
            studio_mcp_tool_definitions().as_array().map(Vec::len)
        );
    }

    #[test]
    fn local_director_plans_spanish_and_english_prompts() {
        // Cave Fall animation (Spanish with accents + Steve + sad sign)
        let cave_es = plan_local_director_prompt(
            "Crea la animación de Steve cayendo en la cueva con el letrero triste",
        );
        assert_eq!(cave_es.actions.len(), 2);
        assert_eq!(cave_es.actions[0].method, "studio.load_showcase");
        assert_eq!(cave_es.actions[0].params["slug"], "cave_fall");
        assert_eq!(cave_es.actions[1].method, "studio.playback");
        assert_eq!(cave_es.actions[1].params["action"], "play");

        // Dungeons showcase
        let dungeons = plan_local_director_prompt("Open the diablo arpg dungeon showcase");
        assert!(
            dungeons
                .actions
                .iter()
                .any(|a| a.method == "studio.load_showcase" && a.params["slug"] == "dungeons")
        );

        // Volumetric red spotlight + night + slow motion (Spanish)
        let moody_es = plan_local_director_prompt(
            "Pon noche oscura, añade un foco rojo volumétrico y cámara lenta modo cine",
        );
        let light_action = moody_es
            .actions
            .iter()
            .find(|a| a.method == "studio.add_light")
            .expect("should plan volumetric spotlight");
        assert_eq!(light_action.params["kind"], "spot");
        assert_eq!(light_action.params["volumetric_cone"], true);
        assert_eq!(light_action.params["color_rgb"][0], 1.0);

        let env_action = moody_es
            .actions
            .iter()
            .find(|a| a.method == "studio.set_environment")
            .expect("should plan environment update");
        assert_eq!(env_action.params["time_of_day"], 18000);
        assert_eq!(env_action.params["time_scale"], 0.25);
        assert_eq!(env_action.params["postfx_preset"], "cinema");
        assert_eq!(env_action.params["letterbox"], true);

        // Spawn specific actors (English) and ensure `"efecto"` does not false-match `"efe"`
        let actors = plan_local_director_prompt("Spawn Alex and Kai with retro CRT");
        let spawned: Vec<&str> = actors
            .actions
            .iter()
            .filter(|a| a.method == "studio.spawn_actor")
            .filter_map(|a| a.params["skin"].as_str())
            .collect();
        assert_eq!(spawned, vec!["alex", "kai"]);
        assert!(actors.actions.iter().any(|a| {
            a.method == "studio.set_environment" && a.params["postfx_preset"] == "retro_crt"
        }));

        let no_false_efe = plan_local_director_prompt("Aplica un efecto noir de noche");
        assert!(
            !no_false_efe
                .actions
                .iter()
                .any(|a| a.method == "studio.spawn_actor"),
            "`efecto` must not false-trigger Efe actor spawn"
        );

        // Build blocks (wall / platform / tower) + screenshot + pause
        let build = plan_local_director_prompt("Construye una torre de piedra y toma una foto");
        let fill = build
            .actions
            .iter()
            .find(|a| a.method == "studio.fill_box")
            .expect("should plan studio.fill_box");
        assert_eq!(fill.params["block"], "minecraft:stone_bricks");
        assert_eq!(fill.params["hollow"], true);
        assert!(
            build
                .actions
                .iter()
                .any(|a| a.method == "studio.capture_viewport")
        );

        // Playback pause
        let pause = plan_local_director_prompt("Pause the scene");
        assert_eq!(pause.actions[0].method, "studio.playback");
        assert_eq!(pause.actions[0].params["action"], "pause");

        // Unknown prompt fallback -> studio.get_state + guidance
        let fallback = plan_local_director_prompt("What can you help me with today?");
        assert_eq!(fallback.actions.len(), 1);
        assert_eq!(fallback.actions[0].method, "studio.get_state");
        assert!(fallback.assistant_reply.contains("ACP"));
    }

    #[test]
    fn session_mcp_servers_include_blockbench_and_respect_http_capability() {
        let blockbench = studio_editor::acp_chat::blockbench_headless_spec(None, "C:/proj", true);
        let desktop = McpServerSpec::Http {
            name: "blockbench-desktop".to_string(),
            url: "http://localhost:3000/bb-mcp".to_string(),
        };
        let dup_studio = McpServerSpec::Stdio {
            name: STUDIO_MCP_SERVER_NAME.to_string(),
            command: "x".to_string(),
            args: Vec::new(),
            env: Vec::new(),
        };
        let extra = vec![blockbench, desktop, dup_studio];

        let (servers, skipped) = build_session_mcp_servers("C:/mcbox/studio-engine.exe", 47321, &extra, false);
        let arr = servers.as_array().expect("array");
        assert_eq!(arr.len(), 2, "studio + blockbench stdio; http skipped; duplicate studio ignored");
        assert_eq!(arr[0]["name"], STUDIO_MCP_SERVER_NAME);
        assert_eq!(arr[0]["args"][0], "--mcp-bridge");
        assert_eq!(arr[0]["args"][2], "47321");
        assert_eq!(arr[1]["name"], "blockbench");
        assert_eq!(arr[1]["command"], "cmd");
        assert!(arr[1]["env"].as_array().is_some_and(Vec::is_empty));
        assert!(
            arr[1]["args"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == "--root"))
        );
        assert_eq!(skipped, vec!["blockbench-desktop".to_string()]);

        let (servers, skipped) = build_session_mcp_servers("studio", 1, &extra, true);
        let arr = servers.as_array().expect("array");
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[2]["type"], "http");
        assert_eq!(arr[2]["url"], "http://localhost:3000/bb-mcp");
        assert!(skipped.is_empty());

        let with_env = McpServerSpec::Stdio {
            name: "e".to_string(),
            command: "c".to_string(),
            args: vec!["a".to_string()],
            env: vec![("K".to_string(), "V".to_string())],
        };
        let (servers, _) = build_session_mcp_servers("studio", 1, &[with_env], false);
        assert_eq!(servers[1]["env"][0]["name"], "K");
        assert_eq!(servers[1]["env"][0]["value"], "V");
    }

    #[test]
    fn session_model_catalog_parsing_and_select_requests() {
        let models_shape = json!({
            "sessionId": "s1",
            "models": {
                "currentModelId": "sonnet",
                "availableModels": [
                    { "modelId": "opus", "name": "Claude Opus" },
                    { "modelId": "sonnet", "name": "Claude Sonnet" },
                    { "modelId": "" },
                    { "modelId": "haiku" }
                ]
            }
        });
        let catalog = parse_session_models(&models_shape).expect("models");
        assert_eq!(catalog.via, ModelSelectVia::SetModel);
        assert_eq!(catalog.current.as_deref(), Some("sonnet"));
        assert_eq!(
            catalog.models,
            vec![
                ("opus".to_string(), "Claude Opus".to_string()),
                ("sonnet".to_string(), "Claude Sonnet".to_string()),
                ("haiku".to_string(), "haiku".to_string()),
            ]
        );

        let config_shape = json!({
            "configOptions": [
                { "id": "mode", "category": "mode", "options": [{ "value": "ask" }] },
                {
                    "id": "model_select",
                    "category": "model",
                    "currentValue": "gemini-4-neon",
                    "options": [
                        { "value": "gemini-4-neon", "name": "Gemini Neon" },
                        { "group": "claude", "name": "Claude", "options": [
                            { "value": "claude-opus-5-5", "name": "Claude Opus 5.5" }
                        ]}
                    ]
                }
            ]
        });
        let catalog = parse_session_models(&config_shape).expect("config option models");
        assert_eq!(catalog.via, ModelSelectVia::ConfigOption("model_select".to_string()));
        assert_eq!(catalog.models.len(), 2);
        assert_eq!(catalog.models[1].0, "claude-opus-5-5");
        assert_eq!(catalog.current.as_deref(), Some("gemini-4-neon"));

        assert!(parse_session_models(&json!({ "sessionId": "s" })).is_none());
        assert!(parse_session_models(&json!({ "models": { "availableModels": [] } })).is_none());

        let req = model_select_request(7, "s1", &ModelSelectVia::SetModel, "opus");
        assert_eq!(req["method"], "session/set_model");
        assert_eq!(req["params"]["modelId"], "opus");
        assert_eq!(req["params"]["sessionId"], "s1");
        let req = model_select_request(
            8,
            "s1",
            &ModelSelectVia::ConfigOption("model_select".to_string()),
            "claude-opus-5-5",
        );
        assert_eq!(req["method"], "session/set_config_option");
        assert_eq!(req["params"]["configId"], "model_select");
        assert_eq!(req["params"]["value"], "claude-opus-5-5");
    }

    #[test]
    fn mcp_initialize_carries_blockbench_workflow_instructions() {
        let resp = handle_mcp_stdio_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            None,
        )
        .expect("initialize response");
        let text = resp["result"]["instructions"].as_str().expect("instructions");
        assert!(text.contains("studio_import_bbmodel"));
        assert!(text.contains("studio_keyframe_bbmodel"));
        assert!(text.contains("blockbench"));
        let tools = studio_mcp_tool_definitions();
        let import = tools
            .as_array()
            .and_then(|a| a.iter().find(|t| t["name"] == "studio_import_bbmodel"))
            .expect("import tool");
        assert!(import["description"].as_str().is_some_and(|d| d.contains("Blockbench MCP")));
    }

    #[test]
    fn acp_session_update_and_permission_parsing() {
        // agent_message_chunk
        let msg_update = json!({
            "sessionId": "sess-1",
            "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "Building cave ceiling..." }
            }
        });
        assert_eq!(
            parse_acp_session_update(&msg_update),
            Some(AcpInboundEvent::MessageChunk(
                "Building cave ceiling...".to_string()
            ))
        );

        // agent_thought_chunk
        let thought_update = json!({
            "sessionId": "sess-1",
            "update": {
                "sessionUpdate": "agent_thought_chunk",
                "content": { "type": "text", "text": "Checking camera framing." }
            }
        });
        assert_eq!(
            parse_acp_session_update(&thought_update),
            Some(AcpInboundEvent::ThoughtChunk(
                "Checking camera framing.".to_string()
            ))
        );

        // tool_call (in_progress -> success: true)
        let tool_start = json!({
            "sessionId": "sess-1",
            "update": {
                "sessionUpdate": "tool_call",
                "title": "studio_add_light",
                "status": "in_progress",
                "rawInput": { "kind": "spot" }
            }
        });
        match parse_acp_session_update(&tool_start) {
            Some(AcpInboundEvent::ToolActivity {
                name,
                summary,
                success,
            }) => {
                assert_eq!(name, "studio_add_light");
                assert!(summary.contains("spot"));
                assert!(success);
            }
            other => panic!("Expected ToolActivity, got {other:?}"),
        }

        // tool_call_update (failed -> success: false)
        let tool_fail = json!({
            "sessionId": "sess-1",
            "update": {
                "sessionUpdate": "tool_call_update",
                "title": "studio_set_blocks",
                "status": "failed",
                "summary": "Unknown block ID"
            }
        });
        assert_eq!(
            parse_acp_session_update(&tool_fail),
            Some(AcpInboundEvent::ToolActivity {
                name: "studio_set_blocks".to_string(),
                summary: "Unknown block ID".to_string(),
                success: false,
            })
        );

        // plan
        let plan_update = json!({
            "sessionId": "sess-1",
            "update": {
                "sessionUpdate": "plan",
                "title": "Direct Cave Fall Scene",
                "entries": [
                    { "content": "Load Cave Fall showcase", "status": "completed" },
                    { "content": "Place crimson spotlight", "status": "in_progress" },
                    { "content": "Capture viewport", "status": "pending" }
                ]
            }
        });
        assert_eq!(
            parse_acp_session_update(&plan_update),
            Some(AcpInboundEvent::PlanUpdate {
                title: "Direct Cave Fall Scene".to_string(),
                tasks: vec![
                    ("Load Cave Fall showcase".to_string(), true, false),
                    ("Place crimson spotlight".to_string(), false, true),
                    ("Capture viewport".to_string(), false, false),
                ],
            })
        );

        // session/request_permission allow_once selection
        let perm_params = json!({
            "options": [
                { "optionId": "reject-1", "kind": "reject_once" },
                { "optionId": "allow-1", "kind": "allow_once" },
                { "optionId": "allow-all", "kind": "allow_always" }
            ]
        });
        assert_eq!(select_permission_option_id(&perm_params), "allow-1");
    }

    #[test]
    fn control_server_errors_chunked_cors_and_pid_safe_drop() {
        let discovery_path = unique_temp_path("pid_safe");
        let server = StudioControlServer::start(0, Some(discovery_path.clone()))
            .expect("start control server");
        let port = server.port();

        // Overwrite discovery file with a different PID so Drop must preserve it.
        fs::write(
            &discovery_path,
            json!({ "host": "127.0.0.1", "port": 55555, "pid": std::process::id().wrapping_add(9999), "protocol": "jsonrpc-2.0" }).to_string(),
        )
        .expect("overwrite discovery file with foreign PID");

        let main_loop = spawn_echo_main_loop(server, 2);

        // OPTIONS preflight
        let options_raw = send_raw_http(
            port,
            "OPTIONS /rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        assert!(options_raw.starts_with("HTTP/1.1 204 No Content"));

        // 404 route
        let not_found_raw = send_raw_http(
            port,
            "GET /does-not-exist HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        );
        let (nf_headers, nf_json) = split_http_response(&not_found_raw);
        assert!(nf_headers.starts_with("HTTP/1.1 404 Not Found"));
        assert_eq!(nf_json["ok"], false);

        // 400 invalid JSON body
        let bad_body = "{not-json";
        let bad_raw = send_raw_http(
            port,
            &format!(
                "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                bad_body.len(),
                bad_body
            ),
        );
        let (bad_headers, bad_json) = split_http_response(&bad_raw);
        assert!(bad_headers.starts_with("HTTP/1.1 400 Bad Request"));
        assert_eq!(bad_json["error"]["code"], -32700);

        // Chunked POST /rpc (request #1)
        let chunk_payload = r#"{"jsonrpc":"2.0","id":7,"method":"studio.get_state","params":{}}"#;
        let chunked_req = format!(
            "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
            chunk_payload.len(),
            chunk_payload
        );
        let chunked_raw = send_raw_http(port, &chunked_req);
        let (ch_headers, ch_json) = split_http_response(&chunked_raw);
        assert!(ch_headers.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(ch_json["id"], 7);
        assert_eq!(ch_json["result"]["echo_method"], "studio.get_state");

        // Intentional RPC error over raw TCP (request #2)
        let tcp_err = send_tcp_rpc(port, "studio.fail_test", json!({}))
            .expect_err("studio.fail_test should propagate error");
        assert!(tcp_err.contains("Intentional test failure"));

        main_loop.join().expect("main loop thread exit");

        // Foreign PID discovery file must still exist after Drop!
        assert!(
            discovery_path.exists(),
            "Drop must not remove discovery file owned by a different PID"
        );
        if let Some(parent) = discovery_path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn discovery_precedence_and_acp_validation() {
        let path = unique_temp_path("disc_prec");
        write_discovery_file(&path, 48888).expect("write discovery file");

        assert_eq!(discover_bridge_port_from(Some(49999), Some(&path)), 49999);
        assert_eq!(discover_bridge_port_from(None, Some(&path)), 48888);
        assert_eq!(
            discover_bridge_port_from(Some(0), Some(&path)),
            48888,
            "explicit port 0 should fall through to discovery file"
        );

        fs::write(&path, "not valid json").expect("corrupt discovery file");
        assert_eq!(
            discover_bridge_port_from(None, Some(&path)),
            DEFAULT_ACP_BRIDGE_PORT
        );

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }

        // Empty command validation on AcpAgentClient::spawn
        let empty_spawn = AcpAgentClient::spawn("   ", &[], Path::new("."), DEFAULT_ACP_BRIDGE_PORT);
        assert!(empty_spawn.is_err());

        // LocalDirectorPlan roundtrip serialization
        let plan = plan_local_director_prompt("Add a golden spotlight at sunset and build a wall");
        let serialized = serde_json::to_string(&plan).expect("serialize plan");
        let restored: LocalDirectorPlan =
            serde_json::from_str(&serialized).expect("deserialize plan");
        assert_eq!(plan, restored);
        assert!(plan.actions.iter().any(|a| a.method == "studio.add_light"));
        assert!(plan.actions.iter().any(|a| {
            a.method == "studio.set_environment" && a.params["time_of_day"] == 12500
        }));
        assert!(plan.actions.iter().any(|a| a.method == "studio.fill_box"));
    }
}
