//! `tethercraft-mcp setup` with the real binary: the client it registers starts the
//! server with the same folder lock. Everything lives in a throwaway home, so the
//! user's own client files are never touched.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

type Outcome = Result<(), String>;

struct Bench {
    base: PathBuf,
}

impl Bench {
    /// Folders `ok` and `other`, and a home with the Cursor client installed.
    fn new(name: &str) -> Result<Self, String> {
        // Not the system temp folder: on GitHub its path has a short name, which is refused.
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("setup-{name}-{}", std::process::id()));
        for dir in ["ok", "other", "home/.cursor", "home/.codex"] {
            std::fs::create_dir_all(base.join(dir)).map_err(|e| format!("{dir}: {e}"))?;
        }
        Ok(Self { base })
    }

    fn at(&self, sub: &str) -> String {
        self.base.join(sub).to_string_lossy().to_string()
    }

    fn command(&self, exe: &str) -> Command {
        let home = self.base.join("home");
        let mut cmd = Command::new(exe);
        for var in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            cmd.env(var, &home);
        }
        cmd.env("CODEX_HOME", home.join(".codex"))
            .current_dir(&self.base)
            .env_remove("TETHERCRAFT_MCP_COMPACT")
            .env_remove("TETHERCRAFT_MCP_ALL_TOOLS");
        cmd
    }

    /// `setup` for one client; returns success and everything it printed.
    fn setup(&self, client: &str, args: &[&str]) -> Result<(bool, String), String> {
        let out = self
            .command(env!("CARGO_BIN_EXE_tethercraft-mcp"))
            .args(["setup", "--client", client])
            .args(args)
            .output()
            .map_err(|e| format!("run setup: {e}"))?;
        let text = [out.stdout, out.stderr].concat();
        Ok((
            out.status.success(),
            String::from_utf8_lossy(&text).to_string(),
        ))
    }

    fn cursor_file(&self) -> PathBuf {
        self.base.join("home/.cursor/mcp.json")
    }

    fn cursor_entry(&self) -> Result<Value, String> {
        let text = std::fs::read_to_string(self.cursor_file()).map_err(|e| e.to_string())?;
        let config: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        Ok(config["mcpServers"]["tethercraft"].clone())
    }

    /// Start the server exactly as the client file says and ask it for one tool call.
    fn call_as_registered(&self, tool: &str, args: Value) -> Result<Value, String> {
        let entry = self.cursor_entry()?;
        let exe = entry["command"].as_str().ok_or("no command")?;
        let flags: Vec<String> =
            serde_json::from_value(entry["args"].clone()).map_err(|e| e.to_string())?;
        let mut child = self
            .command(exe)
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("start server: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        for request in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "setup-test", "version": "0"}}}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                   "params": {"name": tool, "arguments": args}}),
        ] {
            writeln!(stdin, "{request}").map_err(|e| format!("write: {e}"))?;
        }
        drop(stdin);
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["id"] == 2)
            .map(|v| v["result"].clone())
            .ok_or_else(|| "no answer to the tool call".to_string())
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn the_registered_server_keeps_the_folder_lock() -> Outcome {
    let b = Bench::new("lock")?;
    for dir in ["ok", "other"] {
        std::fs::write(b.base.join(dir).join("pw.txt"), "x").map_err(|e| e.to_string())?;
    }
    // A relative folder: the client starts the server somewhere else, so it is written out whole.
    let (done, text) = b.setup(
        "cursor",
        &["--require-allow-path", "--allow-path", "ok", "--compact"],
    )?;
    assert!(done, "{text}");
    let args: Vec<String> =
        serde_json::from_value(b.cursor_entry()?["args"].clone()).map_err(|e| e.to_string())?;
    for flag in ["--compact", "--require-allow-path", "--allow-path"] {
        assert!(args.iter().any(|a| a == flag), "{flag} missing in {args:?}");
    }
    let folder = args.last().cloned().unwrap_or_default();
    assert!(
        Path::new(&folder).is_absolute() && folder.ends_with("ok"),
        "{folder}"
    );

    let connect = |dir: &str| {
        let file = b.at(&format!("{dir}/pw.txt"));
        json!({"peer": "ghost", "password_file": file, "confirm": true})
    };
    let outside = b.call_as_registered("connect", connect("other"))?;
    assert_eq!(outside["isError"], true);
    assert!(
        outside.to_string().contains("outside the allowed paths"),
        "{outside}"
    );
    let inside = b.call_as_registered("connect", connect("ok"))?;
    assert!(
        !inside.to_string().contains("outside the allowed paths"),
        "{inside}"
    );
    Ok(())
}

#[test]
fn the_other_options_are_handed_on_too() -> Outcome {
    let b = Bench::new("options")?;
    let (done, text) = b.setup("cursor", &["--no-structured", "--param-check", "strict"])?;
    assert!(done, "{text}");
    assert_eq!(
        b.cursor_entry()?["args"],
        json!(["--no-structured", "--param-check", "strict"])
    );
    Ok(())
}

#[test]
fn a_lock_that_cannot_work_is_an_error_and_writes_nothing() -> Outcome {
    let b = Bench::new("bad")?;
    let missing = b.at("missing");
    for args in [
        &["--allow-path", missing.as_str()][..],
        &["--require-allow-path"],
        &["--param-check", "sometimes"],
        // The client talks over stdin and stdout; a server on a port would not answer it.
        &["--http", "127.0.0.1:0"],
    ] {
        let (done, text) = b.setup("cursor", args)?;
        assert!(!done, "{args:?} was accepted: {text}");
        assert!(!b.cursor_file().exists(), "{args:?} wrote a client file");
    }
    Ok(())
}

#[test]
fn an_entry_left_as_it_was_is_not_a_success() -> Outcome {
    let b = Bench::new("left")?;
    let (ok, other) = (b.at("ok"), b.at("other"));
    let (lock, new_lock) = (["--allow-path", &ok], ["--allow-path", &other]);
    for client in ["cursor", "codex"] {
        let (done, text) = b.setup(client, &[])?;
        assert!(done, "{text}");
        // Adding a lock to a registered client must not look done when it is not.
        let (done, text) = b.setup(client, &lock)?;
        assert!(!done && text.contains("--force"), "{client}: {text}");
        let (done, text) = b.setup(client, &[&lock[..], &["--force"]].concat())?;
        assert!(done, "{text}");
        assert!(b.setup(client, &lock)?.0, "{client}: the same again");
        assert!(!b.setup(client, &new_lock)?.0, "{client}: another folder");

        // Removing without the options says so; with the same ones it finds the entry.
        assert!(
            !b.setup(client, &["--remove"])?.0,
            "{client}: left in place"
        );
        let (done, text) = b.setup(client, &[&lock[..], &["--remove"]].concat())?;
        assert!(done, "{text}");
    }
    assert_eq!(b.cursor_entry()?, Value::Null);

    // A file with comments is left alone: that is a failure only if it may hold our entry.
    let with_comment = "{ // mine\n \"mcpServers\": {} }";
    std::fs::write(b.cursor_file(), with_comment).map_err(|e| e.to_string())?;
    assert!(b.setup("cursor", &["--remove"])?.0, "nothing to remove");
    let (done, text) = b.setup("cursor", &lock)?;
    assert!(!done && text.contains("comments"), "{text}");
    let now = std::fs::read_to_string(b.cursor_file()).map_err(|e| e.to_string())?;
    assert_eq!(now, with_comment);
    std::fs::write(b.cursor_file(), "{}").map_err(|e| e.to_string())?;

    // The locked folder may be gone by the time the entry is removed.
    assert!(b.setup("cursor", &lock)?.0);
    std::fs::remove_dir_all(b.base.join("ok")).map_err(|e| e.to_string())?;
    let (done, text) = b.setup("cursor", &[&lock[..], &["--remove", "--force"]].concat())?;
    assert!(done, "{text}");
    assert_eq!(b.cursor_entry()?, Value::Null);
    Ok(())
}

#[test]
fn client_files_stay_valid() -> Outcome {
    let b = Bench::new("files")?;
    // The same server written with quotes is not added a second time.
    let codex = b.base.join("home/.codex/config.toml");
    let raw = "# mine\n[mcp_servers.\"tethercraft\"]\ncommand = \"old\"\n";
    std::fs::write(&codex, raw).map_err(|e| e.to_string())?;
    let (done, text) = b.setup("codex", &["--allow-path", &b.at("ok"), "--force"])?;
    assert!(done, "{text}");
    let now = std::fs::read_to_string(&codex).map_err(|e| e.to_string())?;
    assert_eq!(now.matches("[mcp_servers.").count(), 1, "{now}");
    assert!(
        now.contains("--allow-path") && now.contains("# mine"),
        "{now}"
    );

    // Our name in a comment only: there is nothing to remove, and that is no failure.
    let code = b.base.join("home/Code/User");
    std::fs::create_dir_all(&code).map_err(|e| e.to_string())?;
    std::fs::write(code.join("mcp.json"), "{\n  // no tethercraft here\n}\n")
        .map_err(|e| e.to_string())?;
    let (done, text) = b.setup("vscode", &["--remove"])?;
    assert!(done, "{text}");
    Ok(())
}
