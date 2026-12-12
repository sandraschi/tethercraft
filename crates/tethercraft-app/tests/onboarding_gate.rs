//! R1 / R7 on the shipped path: the real `tethercraft host` verb must not host
//! on a profile where the onboarding question was never answered, and must not
//! host while the 24 h outgoing-only window is active.
//!
//! These tests start the built binary with `LOCALAPPDATA` pointed at an empty
//! folder. They exist because the gate once lived only in the window: a caller
//! could dictate one command line and the warning was never shown.

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ANSWERED_NOT_PRESSURED: &str = "answered=1\nflagged=0\nuntil=-\n";

fn fresh_profile(tag: &str) -> Option<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "tethercraft-gate-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(dir.join("tethercraft")).ok()?;
    std::fs::write(dir.join("pw.txt"), "gate-test-password-7391").ok()?;
    Some(dir)
}

fn free_port() -> Option<u16> {
    let l = TcpListener::bind("127.0.0.1:0").ok()?;
    Some(l.local_addr().ok()?.port())
}

fn spawn_host(profile: &Path, port: u16) -> Option<Child> {
    Command::new(env!("CARGO_BIN_EXE_tethercraft"))
        .env("LOCALAPPDATA", profile)
        .env("APPDATA", profile)
        .args([
            "host",
            "--port",
            &port.to_string(),
            "--password-file",
            &profile.join("pw.txt").display().to_string(),
            "--grants",
            "keyboard",
            "--fake-frames",
            "--no-ui",
            "--allow-ip",
            "127.0.0.1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()
}

/// Wait for the child to exit by itself. `None` means it was still running at
/// the deadline (and has been killed).
fn exit_within(child: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

fn stderr_of(child: &mut Child) -> String {
    let mut text = String::new();
    if let Some(mut err) = child.stderr.take() {
        let _ = std::io::Read::read_to_string(&mut err, &mut text);
    }
    text
}

fn listens(port: u16, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

#[test]
fn host_verb_refuses_on_a_profile_that_never_answered() {
    let Some(profile) = fresh_profile("fresh") else {
        return;
    };
    let Some(port) = free_port() else { return };
    let child = spawn_host(&profile, port);
    assert!(child.is_some(), "could not start the tethercraft binary");
    let Some(mut child) = child else { return };

    let status = exit_within(&mut child, Duration::from_secs(10));
    let err = stderr_of(&mut child);
    let _ = std::fs::remove_dir_all(&profile);

    assert!(
        status.is_some(),
        "host kept running on a profile with no onboarding answer"
    );
    assert!(
        status.is_some_and(|s| !s.success()),
        "host must exit with an error, got success"
    );
    assert!(
        err.contains("safety question"),
        "the refusal must tell the user what to do, got: {err}"
    );
}

#[test]
fn host_verb_refuses_during_the_outgoing_only_window() {
    let Some(profile) = fresh_profile("pressured") else {
        return;
    };
    let until = chrono::Utc::now() + chrono::Duration::hours(23);
    let marker = format!("answered=1\nflagged=1\nuntil={}\n", until.to_rfc3339());
    assert!(std::fs::write(profile.join("tethercraft").join("onboarding.txt"), marker).is_ok());
    let Some(port) = free_port() else { return };
    let child = spawn_host(&profile, port);
    assert!(child.is_some(), "could not start the tethercraft binary");
    let Some(mut child) = child else { return };

    let status = exit_within(&mut child, Duration::from_secs(10));
    let err = stderr_of(&mut child);
    let _ = std::fs::remove_dir_all(&profile);

    assert!(
        status.is_some_and(|s| !s.success()),
        "host must refuse to start during the outgoing-only window"
    );
    assert!(
        err.contains("outgoing-only"),
        "the refusal must name the outgoing-only window, got: {err}"
    );
}

#[test]
fn host_verb_starts_once_the_question_was_answered() {
    let Some(profile) = fresh_profile("answered") else {
        return;
    };
    assert!(std::fs::write(
        profile.join("tethercraft").join("onboarding.txt"),
        ANSWERED_NOT_PRESSURED
    )
    .is_ok());
    let Some(port) = free_port() else { return };
    let child = spawn_host(&profile, port);
    assert!(child.is_some(), "could not start the tethercraft binary");
    let Some(mut child) = child else { return };

    let up = listens(port, Duration::from_secs(10));
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&profile);

    assert!(up, "an answered profile must still be able to host");
}
