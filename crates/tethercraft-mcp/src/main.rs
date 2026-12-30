//! tethercraft-mcp: stdio MCP server with live sessions.
//!
//! Read tools (status, peers, sessions, audit) are open. Every tool that
//! touches a live host session needs `confirm: true`, is permission-gated on
//! the host, and is written to the audit log either way. Passwords come from
//! a file path (`password_file`), never from the params inline and never
//! from the command line.

use clap::{Parser, Subcommand};
use craft_biz::mcp::ParamCheck;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use tethercraft_input::InputEvent;
use tethercraft_net::session;
use tethercraft_proto::{Envelope, MessageKind};
use tethercraft_store::Store;

mod mcp_host;

/// Sent to the client in `initialize`; MCP clients show it to the model.
pub(crate) const INSTRUCTIONS: &str =
    "TetherCraft remote access over an end-to-end encrypted session. \
Read tools (status, capabilities, health, peers, peer_info, sessions, audit, monitor_list) \
are open. To act on a PC: pick a peer id from `peers`, call `connect` with that peer, the \
path of a file holding the session password (`password_file`, never the password itself) \
and confirm=true. The session is then named by the peer id; pass it as `session` to the \
other tools. Every tool that touches the remote PC needs confirm=true; without it the \
tool only says what it would do. The person at the host sees the session, the host may \
refuse any action by permission, and every call is written to the audit log. If connect \
reports a new host key, read the four words to the person at the host before relying on \
the session. Call `disconnect` when done.";

#[derive(Clone, Copy, PartialEq)]
enum ToolKind {
    /// Reads local state only.
    Read,
    /// Acts on a session or the remote PC, nothing lost if repeated.
    Act,
    /// Can destroy or overwrite something on the remote PC.
    Destructive,
}

fn tool(name: &str, description: &str, kind: ToolKind, props: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        },
        "annotations": {
            "readOnlyHint": kind == ToolKind::Read,
            "destructiveHint": kind == ToolKind::Destructive,
            "openWorldHint": kind != ToolKind::Read
        }
    })
}

fn string_prop(description: &str) -> Value {
    json!({"type": "string", "description": description})
}

fn int_prop(description: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "description": description})
}

/// The tool catalogue with JSON Schemas. One list serves MCP `tools/list`,
/// the legacy line protocol and the app's Tools page.
pub(crate) fn tool_defs() -> Vec<Value> {
    use ToolKind::{Act, Destructive, Read};
    let s = string_prop("Live session name: the peer id passed to connect.");
    let c = json!({
        "type": "boolean",
        "description": "Must be true. Without it the tool only explains what it would do. Audited either way."
    });
    let remote = |d: &str| string_prop(d);
    vec![
        tool("status", "Peer count, open sessions and the session cipher.", Read, json!({}), &[]),
        tool(
            "capabilities",
            "What TetherCraft supports and refuses (use cases, scam-resistance rules R1-R7, transport).",
            Read,
            json!({}),
            &[],
        ),
        tool(
            "health",
            "All-is-well check: CPU, RAM, GPU, disks and watched apps. This PC, or the host of a live session.",
            Read,
            json!({
                "session": string_prop("Optional live session; omit to check this PC."),
                "watch": {"type": "array", "items": {"type": "string"},
                          "description": "Optional process names to report as running or not, e.g. ollama, docker."}
            }),
            &[],
        ),
        tool("peers", "The address book: every known PC with id, address, tier and pinned key.", Read, json!({}), &[]),
        tool(
            "peer_info",
            "One address book entry.",
            Read,
            json!({"peer": string_prop("Peer id from peers.")}),
            &["peer"],
        ),
        tool("sessions", "Names of the live sessions this server holds.", Read, json!({}), &[]),
        tool(
            "audit",
            "Newest audit log lines: who did what, when, with what result.",
            Read,
            json!({"limit": int_prop("How many lines, default 50, at most 500.")}),
            &[],
        ),
        tool(
            "connect",
            "Open an end-to-end encrypted session to a peer and keep it for later calls. The person at the host must accept.",
            Act,
            json!({
                "peer": string_prop("Peer id from peers; becomes the session name."),
                "password_file": string_prop("Path of a local file holding the session password. The password never goes in the call."),
                "via": string_prop("Optional relay host:port. Needs a host key pinned by an earlier direct connect."),
                "confirm": c
            }),
            &["peer", "password_file", "confirm"],
        ),
        tool(
            "disconnect",
            "End a live session.",
            Act,
            json!({"session": s}),
            &["session"],
        ),
        tool(
            "screenshot",
            "Save the host's current screen as a PPM image on this PC.",
            Act,
            json!({"session": s, "out": string_prop("Local path for the .ppm file."), "confirm": c}),
            &["session", "out", "confirm"],
        ),
        tool(
            "input",
            "Send one mouse, keyboard, text or touch event to the host. Needs input permission on the host.",
            Destructive,
            json!({
                "session": s,
                "event": {
                    "type": "object",
                    "description": "One event, tagged by kind: {\"MouseMove\":{\"x\":10,\"y\":20}}, {\"MouseClick\":{\"button\":0}}, {\"MouseScroll\":{\"dx\":0,\"dy\":-3}}, {\"Key\":{\"code\":13,\"down\":true}} (Windows virtual-key code), {\"Text\":\"hello\"}, {\"TouchTap\":{\"x\":10,\"y\":20}}."
                },
                "confirm": c
            }),
            &["session", "event", "confirm"],
        ),
        tool(
            "exec",
            "Run one shell command on the host and return its exit code and output. Needs terminal permission on the host.",
            Destructive,
            json!({"session": s, "command": string_prop("Command line to run on the host."), "confirm": c}),
            &["session", "command", "confirm"],
        ),
        tool(
            "file_list",
            "List a folder on the host.",
            Act,
            json!({"session": s, "path": remote("Folder on the host."), "confirm": c}),
            &["session", "path", "confirm"],
        ),
        tool(
            "file_get",
            "Copy a file from the host to this PC.",
            Act,
            json!({"session": s, "remote": remote("File on the host."), "local": string_prop("Where to save it on this PC."), "confirm": c}),
            &["session", "remote", "local", "confirm"],
        ),
        tool(
            "file_put",
            "Copy a file from this PC to the host, replacing a file of the same name.",
            Destructive,
            json!({"session": s, "local": string_prop("File on this PC."), "remote": remote("Destination path on the host."), "confirm": c}),
            &["session", "local", "remote", "confirm"],
        ),
        tool(
            "file_rename",
            "Move or rename a file on the host.",
            Destructive,
            json!({"session": s, "from": remote("Current path on the host."), "to": remote("New path on the host."), "confirm": c}),
            &["session", "from", "to", "confirm"],
        ),
        tool(
            "file_rm",
            "Delete a file or folder on the host.",
            Destructive,
            json!({"session": s, "path": remote("Path on the host to delete."), "confirm": c}),
            &["session", "path", "confirm"],
        ),
        tool(
            "file_mkdir",
            "Create a folder on the host.",
            Act,
            json!({"session": s, "path": remote("Folder to create on the host."), "confirm": c}),
            &["session", "path", "confirm"],
        ),
        tool(
            "file_hash",
            "Hash a file on the host without copying it (size, mtime and hash).",
            Act,
            json!({"session": s, "path": remote("File on the host."), "confirm": c}),
            &["session", "path", "confirm"],
        ),
        tool(
            "chat_send",
            "Write a chat line to the person at the host.",
            Act,
            json!({"session": s, "text": string_prop("Message text."), "confirm": c}),
            &["session", "text", "confirm"],
        ),
        tool(
            "clipboard_get",
            "Read the host's clipboard text.",
            Act,
            json!({"session": s, "confirm": c}),
            &["session", "confirm"],
        ),
        tool(
            "clipboard_set",
            "Replace the host's clipboard with text.",
            Destructive,
            json!({"session": s, "text": string_prop("UTF-8 text for the clipboard."), "confirm": c}),
            &["session", "text", "confirm"],
        ),
        tool(
            "monitor_list",
            "List monitors on this PC, or on the host of a live session.",
            Read,
            json!({"session": string_prop("Optional live session; omit for this PC.")}),
            &[],
        ),
        tool(
            "monitor_select",
            "Switch which host monitor the session streams.",
            Act,
            json!({"session": s, "monitor_id": int_prop("Monitor id from monitor_list."), "confirm": c}),
            &["session", "monitor_id", "confirm"],
        ),
        tool(
            "tunnel_open",
            "Open a TCP tunnel from the host to a target it can reach.",
            Act,
            json!({"session": s, "channel": int_prop("Channel number you choose for this tunnel."), "target": string_prop("host:port as seen from the host."), "confirm": c}),
            &["session", "channel", "target", "confirm"],
        ),
        tool(
            "tunnel_send",
            "Send bytes down an open tunnel.",
            Act,
            json!({"session": s, "channel": int_prop("Channel from tunnel_open."), "data_hex": string_prop("Bytes as hex."), "confirm": c}),
            &["session", "channel", "data_hex", "confirm"],
        ),
        tool(
            "tunnel_close",
            "Close a tunnel.",
            Act,
            json!({"session": s, "channel": int_prop("Channel from tunnel_open."), "confirm": c}),
            &["session", "channel", "confirm"],
        ),
        tool(
            "restart",
            "Restart the host after a delay (default 5 s).",
            Destructive,
            json!({"session": s, "delay_secs": int_prop("Seconds before restart."), "confirm": c}),
            &["session", "confirm"],
        ),
        tool(
            "shutdown",
            "Shut the host down after a delay (default 5 s).",
            Destructive,
            json!({"session": s, "delay_secs": int_prop("Seconds before shutdown."), "confirm": c}),
            &["session", "confirm"],
        ),
        tool(
            "lock",
            "Lock the host's screen.",
            Act,
            json!({"session": s, "delay_secs": int_prop("Seconds before locking, default 0."), "confirm": c}),
            &["session", "confirm"],
        ),
    ]
}

fn tool_list() -> Value {
    json!({"tools": tool_defs()})
}

fn ok_result(v: Value) -> Value {
    json!({"result": v})
}

pub(crate) struct LiveSession {
    sess: session::SessionStream,
    decoder: session::StreamDecoder,
    req: u64,
    peer: String,
}

impl LiveSession {
    fn next_req(&mut self) -> u64 {
        self.req = self.req.wrapping_add(1);
        if self.req == 0 {
            self.req = 1;
        }
        self.req
    }
}

pub(crate) struct McpState {
    pub(crate) store: Store,
    pub(crate) sessions: HashMap<String, LiveSession>,
}

fn needs_confirm(params: &Value) -> bool {
    params
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn param_str(params: &Value, key: &str) -> Option<String> {
    params
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn param_u32(params: &Value, key: &str, default: u32) -> u32 {
    params
        .get(key)
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(default)
}

fn param_u64(params: &Value, key: &str, default: u64) -> u64 {
    params.get(key).and_then(|v| v.as_u64()).unwrap_or(default)
}

fn audit(store: &Store, peer: &str, action: &str, result: &str) {
    let ev = tethercraft_core::AuditEvent::new(chrono::Utc::now(), peer, action, result);
    let _ = store.log(&ev);
}

fn store_path() -> String {
    let base = std::env::var("LOCALAPPDATA")
        .or_else(|_| std::env::var("APPDATA"))
        .unwrap_or_else(|_| ".".to_string());
    format!("{base}/tethercraft/store.sqlite3")
}

pub(crate) fn open_store() -> Store {
    Store::open_file(&store_path())
        .unwrap_or_else(|_| Store::open_in_memory().unwrap_or_else(|_| std::process::exit(1)))
}

/// Read a password from a file. Never from params inline, never logged.
fn load_password(path: Option<&str>) -> Result<Vec<u8>, String> {
    match path {
        Some("-") => Err("password from stdin is not supported over MCP".to_string()),
        Some(p) => std::fs::read_to_string(p)
            .map(|s| s.trim_end_matches(['\r', '\n']).as_bytes().to_vec())
            .map_err(|e| format!("password file: {e}")),
        None => Err("password_file is required".to_string()),
    }
}

fn peer_addr_key(store: &Store, peer: &str) -> Result<(String, Option<[u8; 32]>), String> {
    let peers = store
        .list_peers()
        .map_err(|e| format!("address book: {e}"))?;
    match peers.iter().find(|r| r.peer_id == peer) {
        Some(row) => match &row.addr {
            Some(a) if !a.trim().is_empty() => {
                let key = match row.pubkey_hex.trim() {
                    "" => None,
                    hex_str => {
                        let raw = hex::decode(hex_str)
                            .map_err(|_| format!("peer {peer} has a bad recorded key"))?;
                        if raw.len() != 32 {
                            return Err(format!("peer {peer} has a bad recorded key"));
                        }
                        let mut arr = [0u8; 32];
                        arr.copy_from_slice(&raw);
                        Some(arr)
                    }
                };
                Ok((a.clone(), key))
            }
            _ => Err(format!(
                "peer {peer} has no address: re-add it with an addr host:port"
            )),
        },
        None => Err(format!("unknown peer {peer}")),
    }
}

fn tofu_record(store: &Store, peer: &str, key: &[u8; 32]) -> Result<(), String> {
    store
        .set_pubkey(peer, &hex::encode(key))
        .map_err(|e| format!("record host key: {e}"))
}

fn end_session(sess: &mut session::SessionStream) {
    let end = Envelope::new(MessageKind::SessionEnd, [0u8; 32], Vec::new());
    let _ = sess.send_envelope(&end);
}

pub(crate) fn handle(state: &mut McpState, method: &str, params: &Value) -> Value {
    match method {
        "tools/list" => ok_result(tool_list()),
        "status" => {
            let peers = state.store.list_peers().map(|p| p.len()).unwrap_or(0);
            ok_result(json!({
                "tier": 3,
                "transport": "native-session-e2e",
                "e2e_cipher": "chacha20-poly1305",
                "peers": peers,
                "sessions": state.sessions.len()
            }))
        }
        "capabilities" => ok_result(json!({
            "transport": "SPAKE2 PAKE + ChaCha20-Poly1305 E2E (direct TCP and --via relay)",
            "supported_use_cases": [
                "own_machines_lan_tailscale",
                "family_it_support_with_r1_r7",
                "scripted_cli_and_mcp_automation",
                "self_hosted_e2e_relay"
            ],
            "planned_use_cases": [
                "low_latency_game_streaming_todo",
                "ios_and_android_controllers"
            ],
            "unsupported_use_cases": [
                "onboarding_free_quicksupport_stranger_control",
                "stealth_or_hidden_tray",
                "silent_consumer_install_or_rmm_mdm",
                "stranger_screen_blanking",
                "public_vendor_cloud_relay"
            ],
            "scam_resistance": "R1-R7 enforced on host"
        })),
        "health" => {
            let watch: Vec<String> = params
                .get("watch")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(sess_name) = param_str(params, "session").filter(|s| !s.is_empty()) {
                match state.sessions.get_mut(&sess_name) {
                    Some(live) => {
                        let id = live.next_req();
                        match tethercraft_net::rpc::health(&mut live.sess, id, &watch) {
                            Ok(rep) => {
                                audit(&state.store, &live.peer, "health", &rep.status);
                                ok_result(json!(rep))
                            }
                            Err(e) => json!({"error": e.to_string()}),
                        }
                    }
                    None => json!({"error": format!("no live session {sess_name}")}),
                }
            } else {
                let rep = tethercraft_host::health::collect_health(0, &watch);
                ok_result(json!(rep))
            }
        }
        "clipboard_get" => {
            if !needs_confirm(params) {
                return json!({"needs_confirm": true, "hint": "resend clipboard_get with confirm=true"});
            }
            let sess_name = param_str(params, "session").unwrap_or_default();
            match state.sessions.get_mut(&sess_name) {
                Some(live) => {
                    let id = live.next_req();
                    match tethercraft_net::rpc::clipboard_get(&mut live.sess, id) {
                        Ok(text) => {
                            audit(&state.store, &live.peer, "clipboard-get", "ok");
                            ok_result(json!({"text": text}))
                        }
                        Err(e) => json!({"error": e.to_string()}),
                    }
                }
                None => json!({"error": format!("no live session {sess_name}")}),
            }
        }
        "clipboard_set" => {
            if !needs_confirm(params) {
                return json!({"needs_confirm": true, "hint": "resend clipboard_set with confirm=true"});
            }
            let sess_name = param_str(params, "session").unwrap_or_default();
            let text = param_str(params, "text").unwrap_or_default();
            match state.sessions.get_mut(&sess_name) {
                Some(live) => {
                    let id = live.next_req();
                    match tethercraft_net::rpc::clipboard_set(&mut live.sess, id, &text) {
                        Ok(()) => {
                            audit(&state.store, &live.peer, "clipboard-set", "ok");
                            ok_result(json!({"ok": true, "bytes": text.len()}))
                        }
                        Err(e) => json!({"error": e.to_string()}),
                    }
                }
                None => json!({"error": format!("no live session {sess_name}")}),
            }
        }
        "monitor_list" => {
            if let Some(sess_name) = param_str(params, "session").filter(|s| !s.is_empty()) {
                match state.sessions.get_mut(&sess_name) {
                    Some(live) => {
                        let id = live.next_req();
                        match tethercraft_net::rpc::monitor_list(&mut live.sess, id) {
                            Ok(rep) => ok_result(json!(rep)),
                            Err(e) => json!({"error": e.to_string()}),
                        }
                    }
                    None => json!({"error": format!("no live session {sess_name}")}),
                }
            } else {
                match tethercraft_capture::list_monitors() {
                    Ok(mons) => ok_result(json!({"monitors": mons})),
                    Err(e) => json!({"error": e.to_string()}),
                }
            }
        }
        "monitor_select" => {
            if !needs_confirm(params) {
                return json!({"needs_confirm": true, "hint": "resend monitor_select with confirm=true"});
            }
            let sess_name = param_str(params, "session").unwrap_or_default();
            let monitor_id = param_u32(params, "monitor_id", 0);
            match state.sessions.get_mut(&sess_name) {
                Some(live) => {
                    let id = live.next_req();
                    match tethercraft_net::rpc::monitor_select(&mut live.sess, id, monitor_id) {
                        Ok(active) => {
                            audit(
                                &state.store,
                                &live.peer,
                                "monitor-select",
                                &format!("{active}"),
                            );
                            ok_result(json!({"monitor_id": active}))
                        }
                        Err(e) => json!({"error": e.to_string()}),
                    }
                }
                None => json!({"error": format!("no live session {sess_name}")}),
            }
        }
        "peers" => match state.store.list_peers() {
            Ok(p) => ok_result(json!(p)),
            Err(e) => json!({"error": e.to_string()}),
        },
        "peer_info" => {
            let want = params.get("peer").and_then(|v| v.as_str()).unwrap_or("");
            match state.store.list_peers() {
                Ok(list) => match list.iter().find(|r| r.peer_id == want) {
                    Some(row) => ok_result(json!(row)),
                    None => json!({"error": format!("unknown peer {want}")}),
                },
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "sessions" => {
            let names: Vec<&String> = state.sessions.keys().collect();
            ok_result(json!({"sessions": names}))
        }
        "audit" => {
            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(50)
                .min(500) as usize;
            match state.store.list_audit(limit) {
                Ok(l) => ok_result(json!(l)),
                Err(e) => json!({"error": e.to_string()}),
            }
        }
        "disconnect" => {
            let name = params.get("session").and_then(|v| v.as_str()).unwrap_or("");
            match state.sessions.remove(name) {
                Some(mut s) => {
                    end_session(&mut s.sess);
                    audit(&state.store, &s.peer, "disconnect", "ok");
                    ok_result(json!({"disconnected": name}))
                }
                None => json!({"error": format!("no live session {name}")}),
            }
        }
        "connect" => {
            if !needs_confirm(params) {
                return json!({
                    "needs_confirm": true,
                    "hint": "resend connect with confirm=true; dialing is audited"
                });
            }
            let peer = param_str(params, "peer").unwrap_or_default();
            let via = param_str(params, "via");
            let password = match load_password(params.get("password_file").and_then(|v| v.as_str()))
            {
                Ok(p) => p,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "error-password");
                    return json!({"error": e});
                }
            };
            if peer.is_empty() {
                return json!({"error": "peer is required"});
            }
            let (addr, expected) = match peer_addr_key(&state.store, &peer) {
                Ok(v) => v,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "error-unknown-peer");
                    return json!({"error": e});
                }
            };
            if state.sessions.contains_key(&peer) {
                return json!({"error": format!("session {peer} is already open")});
            }
            let had_pin = expected.is_some();
            let stream = match (via.as_deref(), expected) {
                (Some(server), Some(key)) => tethercraft_net::session::relay_connect(
                    server,
                    "tethercraft-mcp",
                    &hex::encode(key),
                ),
                (Some(_), None) => {
                    let e =
                        format!("relay needs a known host key for {peer}: connect directly first");
                    audit(&state.store, &peer, "connect", "error-no-pin");
                    return json!({"error": e});
                }
                (None, _) => {
                    tethercraft_net::session::dial(&addr, std::time::Duration::from_secs(10))
                }
            };
            let stream = match stream {
                Ok(s) => s,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "error-dial");
                    return json!({"error": format!("dial: {e}")});
                }
            };
            let signing = match tethercraft_net::device_identity() {
                Ok(k) => k,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "error-key");
                    return json!({"error": format!("device key: {e}")});
                }
            };
            let mut sess = match session::SessionStream::new(stream) {
                Ok(s) => s,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "error-session");
                    return json!({"error": format!("session: {e}")});
                }
            };
            let auth = match session::controller_handshake(
                &mut sess,
                &tethercraft_net::device_name(),
                &signing,
                &password,
                expected,
            ) {
                Ok(a) => a,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "auth-failed");
                    return json!({"error": format!("handshake: {e}")});
                }
            };
            if sess.set_frame_timeouts().is_err() {
                audit(&state.store, &peer, "connect", "error-timeout");
                return json!({"error": "could not set timeouts"});
            }
            let mut words = Vec::new();
            if !had_pin {
                words = tethercraft_net::fingerprint_words(&auth.host_key);
                if tofu_record(&state.store, &peer, &auth.host_key).is_err() {
                    audit(&state.store, &peer, "connect", "error-tofu");
                    return json!({"error": "could not record host key"});
                }
            }
            let decoder = match session::StreamDecoder::new() {
                Ok(d) => d,
                Err(e) => {
                    audit(&state.store, &peer, "connect", "error-decoder");
                    return json!({"error": format!("decoder: {e}")});
                }
            };
            state.sessions.insert(
                peer.clone(),
                LiveSession {
                    sess,
                    decoder,
                    req: 0,
                    peer: peer.clone(),
                },
            );
            audit(&state.store, &peer, "connect", "ok");
            if words.is_empty() {
                ok_result(json!({"session": peer}))
            } else {
                ok_result(json!({
                    "session": peer,
                    "host_key_words": words.join(" "),
                    "note": "new host key recorded: VERIFY the words out of band before trusting it"
                }))
            }
        }
        "screenshot" | "input" | "exec" | "file_list" | "file_get" | "file_put" | "file_rename"
        | "file_rm" | "file_mkdir" | "file_hash" | "chat_send" | "tunnel_open" | "tunnel_send"
        | "tunnel_close" | "restart" | "shutdown" | "lock" => {
            if !needs_confirm(params) {
                return json!({
                    "needs_confirm": true,
                    "hint": format!("resend {method} with confirm=true; the action is audited either way")
                });
            }
            let name = params.get("session").and_then(|v| v.as_str()).unwrap_or("");
            if !state.sessions.contains_key(name) {
                audit(&state.store, name, method, "error-no-session");
                return json!({"error": format!("no live session {name}: connect first")});
            }
            let out = live_tool(state, method, params, name);
            let result = if out.get("error").is_some() {
                "error"
            } else {
                "ok"
            };
            let peer = state
                .sessions
                .get(name)
                .map(|s| s.peer.clone())
                .unwrap_or_else(|| name.to_string());
            audit(&state.store, &peer, method, result);
            out
        }
        _ => json!({"error": format!("unknown method {method}")}),
    }
}

/// Run a confirm-gated tool against one live session. The caller audits.
fn live_tool(state: &mut McpState, method: &str, params: &Value, name: &str) -> Value {
    let live = match state.sessions.get_mut(name) {
        Some(s) => s,
        None => return json!({"error": format!("no live session {name}")}),
    };
    match method {
        "screenshot" => {
            let out = match param_str(params, "out") {
                Some(o) if !o.is_empty() => o,
                _ => return json!({"error": "out path is required"}),
            };
            match tethercraft_net::rpc::screenshot(&mut live.sess, &mut live.decoder) {
                Ok((w, h, rgba)) => match session::write_ppm(out.as_str(), w, h, &rgba) {
                    Ok(()) => ok_result(json!({"saved": out, "width": w, "height": h})),
                    Err(e) => json!({"error": format!("save: {e}")}),
                },
                Err(e) => json!({"error": format!("screenshot: {e}")}),
            }
        }
        "input" => {
            let event: InputEvent = match params.get("event") {
                Some(v) => match serde_json::from_value(v.clone()) {
                    Ok(e) => e,
                    Err(e) => return json!({"error": format!("bad event: {e}")}),
                },
                None => return json!({"error": "event is required"}),
            };
            let kind = match event {
                InputEvent::TouchTap { .. } => MessageKind::TouchTap,
                InputEvent::TouchHold { .. } => MessageKind::TouchHold,
                InputEvent::TouchSwipe { .. } => MessageKind::TouchSwipe,
                _ => MessageKind::InputEvent,
            };
            let payload = match session::json_bytes(&event) {
                Ok(p) => p,
                Err(e) => return json!({"error": format!("encode: {e}")}),
            };
            match live
                .sess
                .send_envelope(&Envelope::new(kind, [0u8; 32], payload))
            {
                Ok(()) => ok_result(json!({"sent": true})),
                Err(e) => json!({"error": format!("input: {e}")}),
            }
        }
        "exec" => {
            let command = param_str(params, "command").unwrap_or_default();
            if command.trim().is_empty() {
                return json!({"error": "command is required"});
            }
            let req = live.next_req();
            match tethercraft_net::rpc::exec(&mut live.sess, req, &command) {
                Ok((code, output)) => ok_result(json!({"exit": code, "output": output})),
                Err(e) => json!({"error": format!("exec: {e}")}),
            }
        }
        "file_list" => {
            let path = param_str(params, "path").unwrap_or_default();
            let req = live.next_req();
            match tethercraft_net::rpc::file_list(&mut live.sess, req, &path) {
                Ok(entries) => {
                    let list: Vec<Value> = entries
                        .iter()
                        .map(|e| {
                            json!({
                                "name": e.name,
                                "is_dir": e.is_dir,
                                "size": e.size,
                                "mtime": e.mtime
                            })
                        })
                        .collect();
                    ok_result(json!({"entries": list}))
                }
                Err(e) => json!({"error": format!("file_list: {e}")}),
            }
        }
        "file_get" => {
            let remote = param_str(params, "remote").unwrap_or_default();
            let local = param_str(params, "local").unwrap_or_default();
            if local.is_empty() {
                return json!({"error": "local path is required"});
            }
            let req = live.next_req();
            match tethercraft_net::rpc::file_get(&mut live.sess, req, &remote) {
                Ok(data) => match std::fs::write(&local, &data) {
                    Ok(()) => ok_result(json!({"saved": local, "bytes": data.len()})),
                    Err(e) => json!({"error": format!("local write: {e}")}),
                },
                Err(e) => json!({"error": format!("file_get: {e}")}),
            }
        }
        "file_put" => {
            let local = param_str(params, "local").unwrap_or_default();
            let remote = param_str(params, "remote").unwrap_or_default();
            let data = match std::fs::read(&local) {
                Ok(d) => d,
                Err(e) => return json!({"error": format!("local read: {e}")}),
            };
            let req = live.next_req();
            match tethercraft_net::rpc::file_put(&mut live.sess, req, &remote, &data) {
                Ok(()) => ok_result(json!({"sent": remote, "bytes": data.len()})),
                Err(e) => json!({"error": format!("file_put: {e}")}),
            }
        }
        "file_rename" => {
            let from = param_str(params, "from").unwrap_or_default();
            let to = param_str(params, "to").unwrap_or_default();
            let req = live.next_req();
            match tethercraft_net::rpc::file_rename(&mut live.sess, req, &from, &to) {
                Ok(()) => ok_result(json!({"moved": true})),
                Err(e) => json!({"error": format!("file_rename: {e}")}),
            }
        }
        "file_rm" => {
            let path = param_str(params, "path").unwrap_or_default();
            let req = live.next_req();
            match tethercraft_net::rpc::file_simple(&mut live.sess, req, MessageKind::FileRm, &path)
            {
                Ok(()) => ok_result(json!({"removed": true})),
                Err(e) => json!({"error": format!("file_rm: {e}")}),
            }
        }
        "file_mkdir" => {
            let path = param_str(params, "path").unwrap_or_default();
            let req = live.next_req();
            match tethercraft_net::rpc::file_simple(
                &mut live.sess,
                req,
                MessageKind::FileMkdir,
                &path,
            ) {
                Ok(()) => ok_result(json!({"created": true})),
                Err(e) => json!({"error": format!("file_mkdir: {e}")}),
            }
        }
        "file_hash" => {
            let path = param_str(params, "path").unwrap_or_default();
            let req = live.next_req();
            match tethercraft_net::rpc::file_hash(&mut live.sess, req, &path) {
                Ok((hash_hex, size, mtime)) => {
                    ok_result(json!({"hash": hash_hex, "size": size, "mtime": mtime}))
                }
                Err(e) => json!({"error": format!("file_hash: {e}")}),
            }
        }
        "chat_send" => {
            let text = param_str(params, "text").unwrap_or_default();
            match tethercraft_net::rpc::chat_send(&mut live.sess, &text) {
                Ok(()) => ok_result(json!({"sent": true})),
                Err(e) => json!({"error": format!("chat_send: {e}")}),
            }
        }
        "tunnel_open" => {
            let channel = param_u32(params, "channel", 0);
            let target = param_str(params, "target").unwrap_or_default();
            match tethercraft_net::rpc::tunnel_open(&mut live.sess, channel, &target) {
                Ok(()) => ok_result(json!({"channel": channel, "open": true})),
                Err(e) => json!({"error": format!("tunnel_open: {e}")}),
            }
        }
        "tunnel_send" => {
            let channel = param_u32(params, "channel", 0);
            let hex_data = param_str(params, "data_hex").unwrap_or_default();
            let bytes = match hex::decode(hex_data.trim()) {
                Ok(b) => b,
                Err(e) => return json!({"error": format!("bad data_hex: {e}")}),
            };
            match tethercraft_net::rpc::tunnel_send(&mut live.sess, channel, &bytes) {
                Ok(()) => ok_result(json!({"sent": bytes.len()})),
                Err(e) => json!({"error": format!("tunnel_send: {e}")}),
            }
        }
        "tunnel_close" => {
            let channel = param_u32(params, "channel", 0);
            match tethercraft_net::rpc::tunnel_close(&mut live.sess, channel) {
                Ok(()) => ok_result(json!({"closed": true})),
                Err(e) => json!({"error": format!("tunnel_close: {e}")}),
            }
        }
        "restart" | "shutdown" | "lock" => {
            let kind = match method {
                "restart" => MessageKind::Restart,
                "shutdown" => MessageKind::Shutdown,
                _ => MessageKind::Lock,
            };
            let default_delay = if method == "lock" { 0 } else { 5 };
            let delay = param_u64(params, "delay_secs", default_delay);
            let req = live.next_req();
            match tethercraft_net::rpc::power(&mut live.sess, req, kind, delay) {
                Ok(()) => ok_result(json!({method: true})),
                Err(e) => json!({"error": format!("{method}: {e}")}),
            }
        }
        _ => json!({"error": format!("unknown method {method}")}),
    }
}

#[derive(Parser)]
#[command(
    name = "tethercraft-mcp",
    about = "TetherCraft MCP Server (stdio or loopback Streamable HTTP)",
    version = env!("CARGO_PKG_VERSION")
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    /// Compact Core tool mode (8 core tools + find_commands/describe_command/call_command/batch)
    #[arg(long, global = true)]
    compact: bool,
    /// List all 30 tools explicitly (overrides TETHERCRAFT_MCP_COMPACT)
    #[arg(long, global = true)]
    all_tools: bool,
    /// Omit structuredContent on tool replies
    #[arg(long, global = true)]
    no_structured: bool,
    /// Argument validation level: off (default), warn, or strict
    #[arg(long, global = true, default_value = "off")]
    param_check: String,
    /// Confine local MCP file arguments (password_file, screenshot, file_get/put) to DIR (repeatable)
    #[arg(long = "allow-path", global = true)]
    allow_paths: Vec<PathBuf>,
    /// Fail at startup if no usable --allow-path is given
    #[arg(long, global = true)]
    require_allow_path: bool,
    /// Serve MCP Streamable HTTP on loopback HOST:PORT (e.g. 127.0.0.1:8765)
    #[arg(long, global = true)]
    http: Option<String>,
    /// Write Streamable HTTP {url, token, pid} metadata JSON to PATH (required for generated tokens)
    #[arg(long, global = true)]
    http_info_file: Option<PathBuf>,
    /// Read explicit Streamable HTTP Bearer token from PATH (or set TETHERCRAFT_MCP_TOKEN)
    #[arg(long, global = true)]
    http_token_file: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Commands {
    /// Atomically configure installed AI clients (Antigravity, Claude, Cursor, OpenCode, Codex, ...)
    Setup {
        /// Preview changes without writing any client config file
        #[arg(long)]
        dry_run: bool,
        /// Target only one client (antigravity, claude-desktop, claude-code, cursor, opencode, codex, gemini, windsurf, vscode, copilot, zed)
        #[arg(long)]
        client: Option<String>,
        /// Overwrite existing custom entries
        #[arg(long)]
        force: bool,
        /// Remove managed TetherCraft entries instead of adding them
        #[arg(long)]
        remove: bool,
    },
}

/// The options a client has to start the server with, so it runs as `setup` was called.
fn client_args(cli: &Cli) -> Result<Vec<String>, String> {
    if cli.http.is_some() || cli.http_info_file.is_some() || cli.http_token_file.is_some() {
        return Err(
            "setup registers the stdio server; the --http options do not apply to it".to_string(),
        );
    }
    ParamCheck::parse(&cli.param_check)?;
    let mut args = Vec::new();
    for (on, flag) in [
        (cli.compact, "--compact"),
        (cli.all_tools, "--all-tools"),
        (cli.no_structured, "--no-structured"),
        (cli.require_allow_path, "--require-allow-path"),
    ] {
        if on {
            args.push(flag.to_string());
        }
    }
    if cli.param_check != "off" {
        args.push("--param-check".to_string());
        args.push(cli.param_check.clone());
    }
    // Checked here, so a wrong folder is noticed now and not when the client starts.
    let lock = mcp_host::confinement(&cli.allow_paths, cli.require_allow_path)?;
    let roots = lock.0.unwrap_or_default();
    // The client passes the folders as written out here. A mapped network drive becomes a
    // network path, which the server would refuse at its start.
    mcp_host::confinement(&roots, cli.require_allow_path)?;
    for root in roots {
        args.push("--allow-path".to_string());
        args.push(root.display().to_string());
    }
    Ok(args)
}

fn main() {
    let cli = Cli::parse();
    let entry_args = client_args(&cli);
    let res = match cli.command {
        Some(Commands::Setup {
            dry_run,
            client,
            force,
            remove,
        }) => {
            // Given the same options, removing finds the entry. The locked folder may be gone
            // by now, so removing does not fail over it.
            let args = if remove {
                Ok(entry_args.unwrap_or_else(|e| {
                    eprintln!("tethercraft-mcp: options ignored for --remove: {e}");
                    Vec::new()
                }))
            } else {
                entry_args
            };
            args.and_then(|args| {
                mcp_host::run_mcp_setup(dry_run, client.as_deref(), force, remove, args)
            })
        }
        None => {
            let param_check = match ParamCheck::parse(&cli.param_check) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("tethercraft-mcp: {e}");
                    std::process::exit(2);
                }
            };
            mcp_host::run_mcp(mcp_host::McpRunConfig {
                compact: cli.compact,
                all_tools: cli.all_tools,
                structured: !cli.no_structured,
                param_check,
                allow_paths: cli.allow_paths,
                require_allow_path: cli.require_allow_path,
                http_bind: cli.http,
                http_info_file: cli.http_info_file,
                http_token_file: cli.http_token_file,
            })
        }
    };
    if let Err(e) = res {
        eprintln!("tethercraft-mcp: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_host::TetherCraftHost;
    use craft_biz::confine::Confinement;
    use craft_biz::mcp::{Server, ServerOptions, ToolMode};

    fn mem_state() -> McpState {
        McpState {
            store: Store::open_in_memory().unwrap_or_else(|_| std::process::exit(1)),
            sessions: HashMap::new(),
        }
    }

    fn mem_server(opts: ServerOptions) -> Server<TetherCraftHost> {
        let store = Store::open_in_memory().unwrap_or_else(|_| std::process::exit(1));
        Server::new(
            TetherCraftHost::new(store, Confinement::unrestricted()),
            opts,
        )
    }

    fn default_server() -> Server<TetherCraftHost> {
        mem_server(ServerOptions {
            structured_content: true,
            ..ServerOptions::default()
        })
    }

    fn rpc(srv: &mut Server<TetherCraftHost>, req: Value) -> Value {
        srv.handle_line(&req.to_string()).unwrap_or(Value::Null)
    }

    fn silent(srv: &mut Server<TetherCraftHost>, req: Value) -> bool {
        srv.handle_line(&req.to_string()).is_none()
    }

    fn call(srv: &mut Server<TetherCraftHost>, id: u64, name: &str, args: Value) -> Value {
        rpc(
            srv,
            json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                   "params": {"name": name, "arguments": args}}),
        )
    }

    #[test]
    fn mcp_initialize_answers_with_capabilities_and_echoes_id() {
        let mut srv = default_server();
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}
            }}),
        );
        assert_eq!(r["jsonrpc"], "2.0");
        assert_eq!(r["id"], 7);
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        assert!(r["result"]["capabilities"]["resources"].is_object());
        assert!(r["result"]["capabilities"]["prompts"].is_object());
        assert_eq!(r["result"]["serverInfo"]["name"], "tethercraft-mcp");
        assert_eq!(
            r["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
        assert!(r["result"]["instructions"]
            .as_str()
            .unwrap_or("")
            .contains("TetherCraft"));
    }

    #[test]
    fn mcp_initialize_negotiates_the_protocol_version() {
        let mut srv = default_server();
        for (asked, got) in [
            ("2026-07-28", "2026-07-28"),
            ("2025-06-18", "2025-06-18"),
            ("2025-03-26", "2025-03-26"),
            ("2024-11-05", "2024-11-05"),
            ("1999-01-01", "2026-07-28"),
        ] {
            let r = rpc(
                &mut srv,
                json!({"jsonrpc": "2.0", "id": "a", "method": "initialize",
                       "params": {"protocolVersion": asked}}),
            );
            assert_eq!(r["id"], "a", "string ids come back unchanged");
            assert_eq!(r["result"]["protocolVersion"], got, "asked {asked}");
        }
    }

    #[test]
    fn mcp_notifications_get_no_reply() {
        let mut srv = default_server();
        assert!(silent(
            &mut srv,
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        ));
        assert!(silent(
            &mut srv,
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                   "params": {"requestId": 3}})
        ));
        assert!(silent(
            &mut srv,
            json!({"jsonrpc": "2.0", "method": "nope"})
        ));
    }

    #[test]
    fn mcp_ping_answers_empty_result() {
        let mut srv = default_server();
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}),
        );
        assert_eq!(r["result"], json!({}));
    }

    #[test]
    fn mcp_tools_list_has_schemas_and_annotations_for_every_tool() {
        let mut srv = default_server();
        let mut s = mem_state();
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        );
        assert_eq!(r["id"], 2);
        let tools = r["result"]["tools"].as_array().cloned().unwrap_or_default();
        assert_eq!(tools.len(), 30);
        for t in &tools {
            let name = t["name"].as_str().unwrap_or_default();
            assert!(!name.is_empty(), "every tool has a name");
            assert!(
                !t["description"].as_str().unwrap_or("").is_empty(),
                "{name}"
            );
            assert!(
                t["annotations"]["readOnlyHint"].is_boolean(),
                "{name} missing readOnlyHint"
            );
            let schema = &t["inputSchema"];
            assert_eq!(schema["type"], "object", "{name} inputSchema");
            assert!(schema["properties"].is_object(), "{name} properties");
            let props = schema["properties"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            for req in schema["required"].as_array().cloned().unwrap_or_default() {
                let req = req.as_str().unwrap_or_default();
                assert!(
                    props.contains_key(req),
                    "{name}: required {req} not a property"
                );
            }
            let gated = handle(&mut s, name, &json!({"session": "x"}))
                .get("needs_confirm")
                .is_some();
            if gated {
                assert!(props.contains_key("confirm"), "{name} gates on confirm");
            }
            let out = handle(&mut s, name, &json!({})).to_string();
            assert!(
                !out.contains("unknown method"),
                "{name} is listed but not handled"
            );
        }
    }

    #[test]
    fn mcp_compact_core_mode_and_meta_tools_work() {
        let mut srv = mem_server(ServerOptions {
            tool_mode: ToolMode::Core,
            compact_json: true,
            structured_content: true,
            ..ServerOptions::default()
        });
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        );
        let tools = r["result"]["tools"].as_array().cloned().unwrap_or_default();
        assert_eq!(tools.len(), 12, "8 core + 4 meta-tools");

        let found = call(&mut srv, 2, "find_commands", json!({"query": "clipboard"}));
        let text = found["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("clipboard_get"), "{text}");

        let called = call(
            &mut srv,
            3,
            "call_command",
            json!({"id": "status", "params": {}}),
        );
        assert_eq!(called["result"]["isError"], false);
        assert!(called["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("chacha20-poly1305"));
    }

    #[test]
    fn mcp_resources_prompts_and_completions_work() {
        let mut srv = default_server();
        let res_list = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
        );
        assert_eq!(
            res_list["result"]["resources"].as_array().map(Vec::len),
            Some(3)
        );
        let tmpl = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 2, "method": "resources/templates/list"}),
        );
        assert_eq!(
            tmpl["result"]["resourceTemplates"].as_array().map(Vec::len),
            Some(1)
        );
        let status_res = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read",
                   "params": {"uri": "tethercraft://status"}}),
        );
        assert!(status_res["result"]["contents"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("chacha20-poly1305"));

        let prompts = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 4, "method": "prompts/list"}),
        );
        assert_eq!(
            prompts["result"]["prompts"].as_array().map(Vec::len),
            Some(3)
        );
        let got_prompt = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 5, "method": "prompts/get",
                   "params": {"name": "safe-connect", "arguments": {"peer": "alice"}}}),
        );
        assert!(got_prompt["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap_or("")
            .contains("alice"));

        let comp = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 6, "method": "completion/complete",
                   "params": {"ref": {"type": "ref/prompt", "name": "remote-triage"},
                              "argument": {"name": "focus", "value": "au"}}}),
        );
        assert_eq!(comp["result"]["completion"]["values"], json!(["audit"]));
    }

    #[test]
    fn mcp_confinement_blocks_escaped_local_paths() {
        let dir = std::env::temp_dir().join(format!("tc-mcp-confine-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let store = Store::open_in_memory().unwrap_or_else(|_| std::process::exit(1));
        let conf = Confinement::roots(std::slice::from_ref(&dir))
            .unwrap_or_else(|_| Confinement::unrestricted());
        let mut srv = Server::new(
            TetherCraftHost::new(store, conf),
            ServerOptions {
                structured_content: true,
                ..ServerOptions::default()
            },
        );
        let r = call(
            &mut srv,
            1,
            "connect",
            json!({"peer": "alice", "password_file": r"\\evil-host\share\pw.txt", "confirm": true}),
        );
        assert_eq!(r["result"]["isError"], true);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_tools_call_wraps_the_result_as_content() {
        let mut srv = default_server();
        let r = call(&mut srv, 3, "status", json!({}));
        assert_eq!(r["jsonrpc"], "2.0");
        assert_eq!(r["id"], 3);
        assert_eq!(r["result"]["isError"], false);
        assert_eq!(r["result"]["content"][0]["type"], "text");
        let text = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("chacha20-poly1305"), "{text}");
        assert_eq!(r["result"]["structuredContent"]["peers"], 0);
    }

    #[test]
    fn mcp_tools_call_without_arguments_works() {
        let mut srv = default_server();
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                   "params": {"name": "sessions"}}),
        );
        assert_eq!(r["result"]["isError"], false);
    }

    #[test]
    fn mcp_confirm_gate_and_tool_errors_are_is_error_results() {
        let mut srv = default_server();
        let r = call(
            &mut srv,
            5,
            "exec",
            json!({"session": "x", "command": "dir"}),
        );
        assert_eq!(r["result"]["isError"], true);
        let text = r["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default();
        assert!(text.contains("confirm"), "gate explains itself: {text}");
        let r = call(&mut srv, 6, "disconnect", json!({"session": "ghost"}));
        assert_eq!(r["result"]["isError"], true);
        assert!(
            r.get("error").is_none(),
            "tool failures are results, not protocol errors"
        );
    }

    #[test]
    fn mcp_unknown_tool_and_method_are_protocol_errors() {
        let mut srv = default_server();
        let r = call(&mut srv, 8, "no_such_tool", json!({}));
        assert_eq!(r["id"], 8);
        assert_eq!(r["error"]["code"], -32602);
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 9, "method": "no_such_method"}),
        );
        assert_eq!(r["error"]["code"], -32601);
        let r = rpc(
            &mut srv,
            json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {}}),
        );
        assert_eq!(r["error"]["code"], -32602, "tools/call without a name");
    }

    #[test]
    fn mcp_bad_json_is_a_parse_error_with_null_id() {
        let mut srv = default_server();
        let r = srv.handle_line("{not json").unwrap_or_default();
        assert_eq!(r["jsonrpc"], "2.0");
        assert!(
            r.get("id").is_some_and(Value::is_null),
            "id is present and null"
        );
        assert_eq!(r["error"]["code"], -32700);
    }

    /// Windows PowerShell can put a byte-order mark in front of what it
    /// pipes into a program; the release smoke pipes `initialize` that way.
    #[test]
    fn a_leading_byte_order_mark_is_ignored() {
        let mut srv = default_server();
        let line = format!(
            "\u{feff}{}",
            json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})
        );
        let r = srv.handle_line(&line).unwrap_or_default();
        assert_eq!(r["result"], json!({}), "got {r}");
    }

    /// llms-full.txt lists the tools by hand; a new tool must be added there too.
    #[test]
    fn llms_full_names_every_tool() {
        let doc = include_str!("../../../llms-full.txt");
        let missing: Vec<String> = tool_defs()
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_string))
            .filter(|n| !doc.contains(&format!("`{n}`")))
            .collect();
        assert!(
            missing.is_empty(),
            "tools missing from llms-full.txt: {missing:?}"
        );
        assert!(doc.contains("### Tools (30)"), "tool count in the heading");
    }

    #[test]
    fn tool_list_has_sessions() {
        let mut s = mem_state();
        let r = handle(&mut s, "tools/list", &Value::Null);
        let text = r.to_string();
        assert!(text.contains("sessions"));
        assert!(text.contains("connect"));
        assert!(text.contains("disconnect"));
    }

    #[test]
    fn writes_need_confirm_and_audit() {
        let mut s = mem_state();
        let p = json!({"session": "x"});
        let r = handle(&mut s, "exec", &p);
        assert!(r
            .get("needs_confirm")
            .and_then(|v| v.as_bool())
            .unwrap_or(false));
        let ok = json!({"session": "x", "confirm": true});
        let r2 = handle(&mut s, "exec", &ok);
        assert!(r2.get("error").is_some());
        let log = s.store.list_audit(10).unwrap_or_default();
        assert!(log.len() == 1);
        assert!(log[0].action == "exec");
    }

    #[test]
    fn connect_unknown_peer_errors() {
        let mut s = mem_state();
        let p = json!({"peer": "ghost", "password_file": "none", "confirm": true});
        let r = handle(&mut s, "connect", &p);
        assert!(r.get("error").is_some());
    }

    #[test]
    fn connect_needs_confirm() {
        let mut s = mem_state();
        let p = json!({"peer": "ghost", "password_file": "none"});
        let r = handle(&mut s, "connect", &p);
        assert!(r
            .get("needs_confirm")
            .and_then(|v| v.as_bool())
            .unwrap_or(false));
    }

    #[test]
    fn disconnect_unknown_errors() {
        let mut s = mem_state();
        let p = json!({"session": "ghost"});
        let r = handle(&mut s, "disconnect", &p);
        assert!(r.get("error").is_some());
    }

    #[test]
    fn file_tools_need_confirm() {
        let mut s = mem_state();
        for m in [
            "file_list",
            "file_get",
            "file_put",
            "file_hash",
            "screenshot",
        ] {
            let p = json!({"session": "x"});
            let r = handle(&mut s, m, &p);
            assert!(
                r.get("needs_confirm")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                "method {m} must gate on confirm"
            );
        }
    }
}
