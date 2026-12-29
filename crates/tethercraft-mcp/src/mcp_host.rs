//! TetherCraft MCP host built on `craft_biz::mcp` + `craft_mcp_connect`.
//!
//! Provides:
//! - Full MCP `2026-07-28`..`2024-11-05` negotiation, `instructions`, `ping`,
//!   bounded line framing, UTF-8 BOM stripping, and `notifications/cancelled`.
//! - Centralized `inputSchema` validation (`--param-check off|warn|strict`),
//!   quoted boolean coercion, and typo hints.
//! - Real MCP tool `annotations` on all 30 tools (`readOnlyHint`,
//!   `destructiveHint`, `idempotentHint`, `openWorldHint`).
//! - Compact Core mode (`--compact`: 8 core tools + `find_commands`,
//!   `describe_command`, `call_command`, `batch` = 12 tools) vs Full mode
//!   (default / `--all-tools`: all 30 tools).
//! - `resources/list`, `resources/templates/list`, `resources/read`,
//!   `resources/subscribe` + revision tracking, workflow `prompts`, and
//!   `completion/complete`.
//! - Windows lexical path confinement (`--allow-path`, `--require-allow-path`)
//!   on local file arguments (`password_file`, `screenshot.out`,
//!   `file_get.local`, `file_put.local`).
//! - Loopback Streamable HTTP (`--http`) with constant-time Bearer auth and
//!   DNS-rebinding `Origin`/`Host` 403 checks.
//! - Atomic 11-client `setup` subcommand (`craft_biz::mcp_setup`).

use crate::{handle, open_store, tool_defs, McpState, INSTRUCTIONS};
use craft_biz::confine::Confinement;
use craft_biz::mcp::{
    annotate_tool, CompletionRef, ParamCheck, Server, ServerOptions, ToolEffect, ToolHost, ToolMode,
};
use craft_biz::mcp_setup::{run_setup, ClientKind, ServerEntry, SetupAction, SetupOptions};
use craft_mcp_connect::http::{resolve_token, spawn_http, HttpConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use tethercraft_store::Store;

/// Runtime options for launching TetherCraft's MCP server (stdio or Streamable HTTP).
#[derive(Debug, Clone)]
pub struct McpRunConfig {
    pub compact: bool,
    pub all_tools: bool,
    pub structured: bool,
    pub param_check: ParamCheck,
    pub allow_paths: Vec<PathBuf>,
    pub require_allow_path: bool,
    pub http_bind: Option<String>,
    pub http_info_file: Option<PathBuf>,
    pub http_token_file: Option<PathBuf>,
}

impl Default for McpRunConfig {
    fn default() -> Self {
        Self {
            compact: false,
            all_tools: false,
            structured: true,
            param_check: ParamCheck::Off,
            allow_paths: Vec::new(),
            require_allow_path: false,
            http_bind: None,
            http_info_file: None,
            http_token_file: None,
        }
    }
}

/// TetherCraft [`ToolHost`] implementation shared by stdio and Streamable HTTP.
pub struct TetherCraftHost {
    pub(crate) state: McpState,
    confinement: Confinement,
    revision: u64,
}

impl TetherCraftHost {
    pub fn new(store: Store, confinement: Confinement) -> Self {
        Self {
            state: McpState {
                store,
                sessions: HashMap::new(),
            },
            confinement,
            revision: 0,
        }
    }

    fn effect_of(name: &str) -> ToolEffect {
        match name {
            "status" | "capabilities" | "health" | "peers" | "peer_info" | "sessions" | "audit"
            | "monitor_list" => ToolEffect::ReadOnly,
            "screenshot" | "file_get" | "file_put" | "file_rename" | "file_rm" | "file_mkdir"
            | "file_list" | "file_hash" => ToolEffect::Files,
            "exec" | "input" | "clipboard_set" | "restart" | "shutdown" => ToolEffect::Replaces,
            _ => ToolEffect::Edits,
        }
    }

    fn check_local_path(&self, raw: &str, write: bool) -> Result<(), String> {
        if self.confinement.0.is_none() {
            return Ok(());
        }
        self.confinement.check(raw, write).map(|_| ())
    }
}

/// Full 30-tool catalog with standardized MCP `ToolEffect` annotations.
pub fn annotated_tools() -> Vec<Value> {
    tool_defs()
        .into_iter()
        .map(|t| {
            let effect = TetherCraftHost::effect_of(t["name"].as_str().unwrap_or(""));
            annotate_tool(t, effect)
        })
        .collect()
}

impl ToolHost for TetherCraftHost {
    fn server_name(&self) -> &str {
        "tethercraft-mcp"
    }

    fn server_title(&self) -> Option<&str> {
        Some("TetherCraft")
    }

    fn server_version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn instructions(&self) -> Option<String> {
        Some(INSTRUCTIONS.to_string())
    }

    fn tools(&self) -> Vec<Value> {
        annotated_tools()
    }

    fn core_tool_names(&self) -> Vec<&str> {
        vec![
            "status",
            "capabilities",
            "health",
            "peers",
            "peer_info",
            "sessions",
            "connect",
            "disconnect",
        ]
    }

    fn pre_call_check(&self, name: &str, args: &Value) -> Result<(), String> {
        match name {
            "connect" => {
                if let Some(p) = args.get("password_file").and_then(Value::as_str) {
                    self.check_local_path(p, false)?;
                }
            }
            "screenshot" => {
                if let Some(p) = args.get("out").and_then(Value::as_str) {
                    self.check_local_path(p, true)?;
                }
            }
            "file_get" => {
                if let Some(p) = args.get("local").and_then(Value::as_str) {
                    self.check_local_path(p, true)?;
                }
            }
            "file_put" => {
                if let Some(p) = args.get("local").and_then(Value::as_str) {
                    self.check_local_path(p, false)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        self.pre_call_check(name, args)?;
        let out = handle(&mut self.state, name, args);
        if let Some(result) = out.get("result") {
            if !matches!(Self::effect_of(name), ToolEffect::ReadOnly) {
                self.revision = self.revision.saturating_add(1);
            }
            return Ok(result.clone());
        }
        if out.get("needs_confirm").is_some() {
            return Err(format!(
                "Not done: {name} needs confirm=true. Check the request with the user, \
                 then call again with confirm=true. Nothing was sent to the host."
            ));
        }
        match out.get("error") {
            Some(Value::String(e)) => Err(format!("{name} failed: {e}")),
            Some(e) => Err(format!("{name} failed: {e}")),
            None => Err(out.to_string()),
        }
    }

    fn resources(&self) -> Vec<Value> {
        vec![
            json!({
                "uri": "tethercraft://status",
                "name": "TetherCraft Status",
                "description": "Peer count, open sessions, and E2E cipher summary (JSON).",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "tethercraft://peers",
                "name": "TetherCraft Address Book",
                "description": "All known peers with id, address, trust tier, and pinned key (JSON).",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "tethercraft://audit",
                "name": "TetherCraft Audit Log",
                "description": "Newest 50 audit entries (JSON).",
                "mimeType": "application/json"
            }),
        ]
    }

    fn resource_templates(&self) -> Vec<Value> {
        vec![json!({
            "uriTemplate": "tethercraft://peer/{id}",
            "name": "TetherCraft Peer Entry",
            "description": "Address book record for one peer by id (JSON).",
            "mimeType": "application/json"
        })]
    }

    fn read_resource(&self, uri: &str) -> Result<Vec<Value>, String> {
        let payload = match uri {
            "tethercraft://status" => {
                let peers = self.state.store.list_peers().unwrap_or_default().len();
                let open: Vec<&String> = self.state.sessions.keys().collect();
                json!({
                    "peers": peers,
                    "sessions": open,
                    "cipher": "chacha20-poly1305"
                })
            }
            "tethercraft://peers" => {
                let peers = self
                    .state
                    .store
                    .list_peers()
                    .map_err(|e| format!("list peers: {e}"))?;
                json!({ "peers": peers })
            }
            "tethercraft://audit" => {
                let entries = self
                    .state
                    .store
                    .list_audit(50)
                    .map_err(|e| format!("list audit: {e}"))?;
                json!({ "audit": entries })
            }
            other => {
                let Some(peer_id) = other.strip_prefix("tethercraft://peer/") else {
                    return Err(format!("unknown resource: {uri}"));
                };
                let peers = self
                    .state
                    .store
                    .list_peers()
                    .map_err(|e| format!("list peers: {e}"))?;
                let row = peers
                    .into_iter()
                    .find(|p| p.peer_id == peer_id)
                    .ok_or_else(|| format!("unknown peer resource: {uri}"))?;
                json!(row)
            }
        };
        Ok(vec![json!({
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string())
        })])
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn prompts(&self) -> Vec<Value> {
        vec![
            json!({
                "name": "safe-connect",
                "description": "Guide a confirm-gated, TOFU-verified connection to a known peer.",
                "arguments": [
                    { "name": "peer", "description": "Peer id from the address book", "required": true }
                ]
            }),
            json!({
                "name": "remote-triage",
                "description": "Check local/remote health, monitors, and recent audit activity.",
                "arguments": [
                    { "name": "focus", "description": "Optional focus: health, peers, or audit", "required": false }
                ]
            }),
            json!({
                "name": "audit-review",
                "description": "Inspect recent audit entries for refused sessions, TOFU collisions, or policy blocks.",
                "arguments": [
                    { "name": "limit", "description": "Number of audit rows to inspect (default 50)", "required": false }
                ]
            }),
        ]
    }

    fn get_prompt(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "safe-connect" => {
                let peer = args.get("peer").and_then(Value::as_str).unwrap_or("");
                Ok(json!({
                    "description": format!("Safe confirm-gated connection workflow for {peer}"),
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Inspect peer `{peer}` with `peer_info` first. Ask the user for the \
                                 local `password_file` path (never inline the password) and explicit \
                                 confirmation, then call `connect` with confirm=true. If TOFU reports \
                                 a new host key, read the four words to the user before proceeding."
                            )
                        }
                    }]
                }))
            }
            "remote-triage" => {
                let focus = args.get("focus").and_then(Value::as_str).unwrap_or("all");
                Ok(json!({
                    "description": "Read-only TetherCraft triage workflow",
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Run a read-only TetherCraft triage (focus: {focus}). Call `status`, \
                                 `health`, `peers`, and `audit`, then summarize any offline hosts, \
                                 unpinned keys, or recent denials."
                            )
                        }
                    }]
                }))
            }
            "audit-review" => {
                let limit = args.get("limit").and_then(Value::as_str).unwrap_or("50");
                Ok(json!({
                    "description": "TetherCraft security audit log review",
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Call `audit` with limit={limit} and flag any `auth-failed`, \
                                 `refused-*`, `peer-id-collision-ignored`, or `needs_confirm` events."
                            )
                        }
                    }]
                }))
            }
            other => Err(format!("unknown prompt `{other}`")),
        }
    }

    fn complete(&mut self, reference: CompletionRef<'_>, arg: &str, value: &str) -> Vec<String> {
        let lower = value.to_ascii_lowercase();
        match (reference, arg) {
            (CompletionRef::Prompt("remote-triage"), "focus") => {
                ["all", "health", "peers", "audit"]
                    .into_iter()
                    .filter(|s| s.starts_with(&lower))
                    .map(str::to_string)
                    .collect()
            }
            (CompletionRef::Prompt("safe-connect"), "peer")
            | (CompletionRef::Resource("tethercraft://peer/{id}"), "id") => self
                .state
                .store
                .list_peers()
                .unwrap_or_default()
                .into_iter()
                .map(|p| p.peer_id)
                .filter(|id| id.to_ascii_lowercase().starts_with(&lower))
                .collect(),
            _ => Vec::new(),
        }
    }
}

fn env_truthy(var: &str) -> bool {
    std::env::var(var).ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// The folder lock for these options; an error when a named folder cannot be used.
pub fn confinement(allow_paths: &[PathBuf], require: bool) -> Result<Confinement, String> {
    if require {
        Confinement::roots_required(allow_paths)
    } else if !allow_paths.is_empty() {
        Confinement::roots(allow_paths)
    } else {
        Ok(Confinement::unrestricted())
    }
}

/// Build the configured MCP [`Server`] and run stdio or Streamable HTTP (`--http`).
pub fn run_mcp(cfg: McpRunConfig) -> Result<(), String> {
    let confinement = confinement(&cfg.allow_paths, cfg.require_allow_path)?;

    let tool_mode = if cfg.all_tools {
        ToolMode::All
    } else if cfg.compact {
        ToolMode::Core
    } else if env_truthy("TETHERCRAFT_MCP_ALL_TOOLS") {
        ToolMode::All
    } else if env_truthy("TETHERCRAFT_MCP_COMPACT") {
        ToolMode::Core
    } else {
        ToolMode::All
    };

    let options = ServerOptions {
        param_check: cfg.param_check,
        tool_mode,
        structured_content: cfg.structured,
        compact_json: tool_mode == ToolMode::Core,
        expose_meta_tools: false,
        strict_request_ids: false,
    };

    let host = TetherCraftHost::new(open_store(), confinement);
    let mut server = Server::new(host, options);

    if let Some(bind) = cfg.http_bind {
        let token = resolve_token(cfg.http_token_file.as_deref(), "TETHERCRAFT_MCP_TOKEN")?;
        let running = spawn_http(
            server,
            HttpConfig {
                bind,
                token,
                info_file: cfg.http_info_file,
            },
        )?;
        running.wait();
        Ok(())
    } else {
        server
            .serve_stdio()
            .map_err(|e| format!("MCP stdio error: {e}"))
    }
}

/// Register or remove `tethercraft` across installed AI clients (`tethercraft-mcp setup`).
/// `args` are the options the client starts the server with, the folder lock among them.
pub fn run_mcp_setup(
    dry_run: bool,
    client: Option<&str>,
    force: bool,
    remove: bool,
    args: Vec<String>,
) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot resolve tethercraft-mcp executable path: {e}"))?;
    let entry = ServerEntry {
        server_name: "tethercraft".to_string(),
        command: exe.to_string_lossy().to_string(),
        args,
    };
    let filter = match client {
        Some(name) => Some(ClientKind::parse(name)?),
        None => None,
    };
    let outcomes = run_setup(
        &entry,
        filter,
        &SetupOptions {
            dry_run,
            force,
            remove,
        },
    );
    if outcomes.is_empty() {
        println!("No matching installed AI client configs found.");
        return Ok(());
    }
    let mut errors = 0usize;
    let mut left = Vec::new();
    for res in outcomes {
        match res {
            Ok(out) => {
                println!(
                    "[{:?}] {} ({}): {}",
                    out.action,
                    out.client,
                    out.config_path.display(),
                    out.detail
                );
                let skipped = matches!(
                    out.action,
                    SetupAction::SkippedCustom | SetupAction::SkippedUnparseable
                );
                // A file with comments is skipped unread; without our name in it there is
                // nothing to remove.
                let nothing_there = remove
                    && std::fs::read_to_string(&out.config_path)
                        .is_ok_and(|text| !text.contains("tethercraft"));
                if skipped && !nothing_there {
                    left.push(out.client);
                }
            }
            Err(e) => {
                errors += 1;
                eprintln!("[error] {e}");
            }
        }
    }
    if errors > 0 {
        Err(format!("{errors} client setup operation(s) failed"))
    } else if !left.is_empty() {
        Err(format!(
            "not changed: {} (reasons above). Where --force is offered, it drops the comments in \
             that file and your own additions to the entry; use --client to limit it to one client.",
            left.join(", ")
        ))
    } else {
        Ok(())
    }
}
