//! Logs and Tools pages: the parts that are plain data, tested without a window.
//!
//! The Logs page shows this window's audit lines with a filter and an export.
//! The Tools page lists every command-line verb (read from the real clap
//! definition, so it cannot drift) and every MCP tool (asked from the MCP
//! server binary itself, for the same reason).

use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;

/// One verb or tool on the Tools page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRow {
    pub name: String,
    pub about: String,
}

/// Audit lines that contain every word of `query`, ignoring case. An empty
/// query keeps everything. Order is preserved.
pub fn filter_audit<'a>(lines: &'a [String], query: &str) -> Vec<&'a String> {
    let words = query_words(query);
    lines
        .iter()
        .filter(|line| has_every_word(line, &words))
        .collect()
}

fn query_words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn has_every_word(text: &str, words: &[String]) -> bool {
    let lower = text.to_lowercase();
    words.iter().all(|w| lower.contains(w.as_str()))
}

/// The text written by Copy and Save: one line each, newline-terminated.
pub fn audit_export(lines: &[&String]) -> String {
    let mut out = String::new();
    for line in lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Write an exported log next to the window's settings, in a `logs` folder,
/// under a name with the local date and time. Returns the file written.
pub fn save_audit(text: &str) -> Result<std::path::PathBuf, String> {
    let settings = crate::skin::UiSettings::path();
    let dir = settings
        .parent()
        .map(|p| p.join("logs"))
        .ok_or_else(|| "no settings folder".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = format!(
        "tethercraft-log-{}.txt",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let path = dir.join(name);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Rows for every subcommand of `cmd`, in declaration order. The generated
/// `help` verb and hidden verbs are left out.
pub fn cli_rows(cmd: &clap::Command) -> Vec<ToolRow> {
    cmd.get_subcommands()
        .filter(|sub| sub.get_name() != "help" && !sub.is_hide_set())
        .map(|sub| ToolRow {
            name: sub.get_name().to_string(),
            about: sub.get_about().map(|a| a.to_string()).unwrap_or_default(),
        })
        .collect()
}

/// Rows that match `query` in name or description, ignoring case.
pub fn filter_rows<'a>(rows: &'a [ToolRow], query: &str) -> Vec<&'a ToolRow> {
    let words = query_words(query);
    rows.iter()
        .filter(|row| has_every_word(&format!("{} {}", row.name, row.about), &words))
        .collect()
}

/// Parse one MCP `tools/list` reply line into rows.
pub fn parse_mcp_tools(reply: &str) -> Result<Vec<ToolRow>, String> {
    let value: serde_json::Value =
        serde_json::from_str(reply.trim()).map_err(|e| format!("reply is not JSON: {e}"))?;
    let tools = value
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .ok_or_else(|| "reply has no tool list".to_string())?;
    Ok(tools
        .iter()
        .filter_map(|tool| {
            let name = tool.get("name")?.as_str()?.to_string();
            let about = tool
                .get("description")
                .and_then(|d| d.as_str())
                .unwrap_or_default()
                .to_string();
            Some(ToolRow { name, about })
        })
        .collect())
}

/// File name of the MCP server binary on this OS.
pub fn mcp_binary_name() -> &'static str {
    if cfg!(windows) {
        "tethercraft-mcp.exe"
    } else {
        "tethercraft-mcp"
    }
}

/// Ask the MCP server binary that sits next to this program for its tools.
/// Starts it, sends one `tools/list` request, reads one line, and lets it exit
/// when its input closes.
pub fn query_mcp_tools() -> Result<Vec<ToolRow>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("where am I: {e}"))?;
    let dir = exe
        .parent()
        .ok_or_else(|| "this program has no folder".to_string())?;
    let server = dir.join(mcp_binary_name());
    if !server.is_file() {
        return Err(format!(
            "{} is not next to this program ({})",
            mcp_binary_name(),
            dir.display()
        ));
    }
    let mut child = tethercraft_host::console::quiet_command(&server)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("start {}: {e}", mcp_binary_name()))?;
    let mut line = String::new();
    let asked = match child.stdin.take() {
        Some(mut stdin) => stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
            .map_err(|e| format!("ask: {e}")),
        None => Err("no input pipe".to_string()),
    };
    let read = match (asked, child.stdout.take()) {
        (Ok(()), Some(out)) => BufReader::new(out)
            .read_line(&mut line)
            .map_err(|e| format!("read: {e}")),
        (Err(e), _) => Err(e),
        (_, None) => Err("no output pipe".to_string()),
    };
    let _ = child.kill();
    let _ = child.wait();
    read?;
    parse_mcp_tools(&line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn filter_keeps_lines_with_every_word_in_any_case() {
        let log = lines(&[
            "12:00:01 chat sent",
            "12:00:02 Chat received from host",
            "12:00:03 dial goliath failed",
        ]);
        assert!(filter_audit(&log, "").len() == 3);
        assert!(filter_audit(&log, "   ").len() == 3);
        let chat = filter_audit(&log, "CHAT");
        assert!(chat.len() == 2);
        assert!(chat[0] == &log[0]);
        assert!(filter_audit(&log, "chat host").len() == 1);
        assert!(filter_audit(&log, "nothing-like-this").is_empty());
    }

    #[test]
    fn export_is_one_line_each_with_a_final_newline() {
        let log = lines(&["a", "b"]);
        let shown = filter_audit(&log, "");
        assert!(audit_export(&shown) == "a\nb\n");
        assert!(audit_export(&[]).is_empty());
    }

    #[test]
    fn cli_rows_come_from_the_clap_definition_without_help() {
        let cmd = clap::Command::new("demo")
            .subcommand(clap::Command::new("status").about("Show state"))
            .subcommand(clap::Command::new("host"))
            .subcommand(clap::Command::new("internal").hide(true))
            .subcommand(clap::Command::new("help"));
        let rows = cli_rows(&cmd);
        assert!(rows.len() == 2);
        assert!(rows[0].name == "status");
        assert!(rows[0].about == "Show state");
        assert!(rows[1].name == "host");
        assert!(rows[1].about.is_empty());
    }

    #[test]
    fn rows_filter_on_name_and_description() {
        let rows = vec![
            ToolRow {
                name: "files".to_string(),
                about: "list a remote dir".to_string(),
            },
            ToolRow {
                name: "chat".to_string(),
                about: "send text".to_string(),
            },
        ];
        assert!(filter_rows(&rows, "").len() == 2);
        assert!(filter_rows(&rows, "REMOTE").len() == 1);
        assert!(filter_rows(&rows, "chat").len() == 1);
        assert!(filter_rows(&rows, "zzz").is_empty());
    }

    #[test]
    fn mcp_reply_is_parsed_into_rows() {
        let reply = r#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"sessions","description":"open live sessions (read-only)"},{"name":"bare"}]}}"#;
        let rows = parse_mcp_tools(reply);
        assert!(rows.is_ok());
        let rows = rows.unwrap_or_default();
        assert!(rows.len() == 2);
        assert!(rows[0].name == "sessions");
        assert!(rows[0].about == "open live sessions (read-only)");
        assert!(rows[1].about.is_empty());
        assert!(parse_mcp_tools("").is_err());
        assert!(parse_mcp_tools("{\"error\":{\"message\":\"nope\"}}").is_err());
    }
}
