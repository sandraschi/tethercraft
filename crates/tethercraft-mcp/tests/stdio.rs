//! Drive the real tethercraft-mcp binary over stdio the way an MCP client
//! (Claude Desktop, Cursor, opencode) does: initialize, the initialized
//! notification, tools/list, tools/call. The address book lives in a
//! throwaway folder so the user's own store is never touched.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

/// Run the server on these request lines; return every stdout line and
/// whether the process exited cleanly.
fn run_server(requests: &[Value]) -> Result<(Vec<String>, bool), String> {
    let home = std::env::temp_dir().join(format!("tethercraft-mcp-stdio-{}", std::process::id()));
    std::fs::create_dir_all(&home).map_err(|e| format!("temp folder: {e}"))?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_tethercraft-mcp"))
        .env("LOCALAPPDATA", &home)
        .env("APPDATA", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("start tethercraft-mcp: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    for r in requests {
        writeln!(stdin, "{r}").map_err(|e| format!("write request: {e}"))?;
    }
    drop(stdin); // EOF: the server answers what it has and exits.
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let lines: Vec<String> = BufReader::new(stdout)
        .lines()
        .collect::<Result<_, _>>()
        .map_err(|e| format!("read reply: {e}"))?;
    let status = child.wait().map_err(|e| format!("wait: {e}"))?;
    let _ = std::fs::remove_dir_all(&home);
    Ok((lines, status.success()))
}

#[test]
fn mcp_client_handshake_over_stdio() -> Result<(), String> {
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "stdio-test", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
               "params": {"name": "peers", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call",
               "params": {"name": "shutdown", "arguments": {"session": "nobody"}}}),
    ];
    let (lines, clean_exit) = run_server(&requests)?;
    assert!(clean_exit, "server exits cleanly on EOF");
    let replies: Vec<Value> = lines
        .iter()
        .map(|l| serde_json::from_str(l).map_err(|e| format!("stdout line is not JSON: {e}: {l}")))
        .collect::<Result<_, _>>()?;

    // Four requests, one notification: four replies, in order, nothing else on stdout.
    let ids: Vec<Value> = replies.iter().map(|r| r["id"].clone()).collect();
    assert_eq!(ids, vec![json!(1), json!(2), json!(3), json!(4)]);
    assert!(replies.iter().all(|r| r["jsonrpc"] == "2.0"));
    assert_eq!(
        replies[0]["result"]["serverInfo"]["name"],
        "tethercraft-mcp"
    );
    assert_eq!(
        replies[1]["result"]["tools"].as_array().map(Vec::len),
        Some(30)
    );
    assert_eq!(
        replies[2]["result"]["isError"], false,
        "fresh store lists no peers"
    );
    assert_eq!(
        replies[3]["result"]["isError"], true,
        "shutdown without confirm is refused"
    );
    Ok(())
}
