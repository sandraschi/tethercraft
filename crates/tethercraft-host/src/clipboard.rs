//! Host clipboard text read/write (permission-gated by `Permission::Clipboard`).
//!
//! Uses stdin/stdout pipes to `powershell.exe` on Windows so clipboard text is
//! never interpolated into a command string (zero injection risk, zero `unsafe`).

use std::io::Write;
use std::process::{Command, Stdio};
use tethercraft_core::TetherError;
use tethercraft_proto::MAX_CLIPBOARD_BYTES;

/// Read the current UTF-8 text from the host OS clipboard.
pub fn get_text() -> Result<String, TetherError> {
    #[cfg(windows)]
    {
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $t = Get-Clipboard -Raw -ErrorAction SilentlyContinue; if ($null -ne $t) { [Console]::Out.Write($t) }",
            ])
            .output()
            .map_err(|e| TetherError::Invalid(format!("clipboard get: {e}")))?;
        if !out.status.success() {
            return Err(TetherError::Invalid("clipboard get failed".to_string()));
        }
        if out.stdout.len() > MAX_CLIPBOARD_BYTES {
            return Err(TetherError::Invalid(
                "clipboard text exceeds 1 MiB cap".to_string(),
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
    #[cfg(not(windows))]
    {
        Err(TetherError::NotImplemented(
            "clipboard sync is Windows-only today".to_string(),
        ))
    }
}

/// Write UTF-8 text to the host OS clipboard (capped at `MAX_CLIPBOARD_BYTES`).
pub fn set_text(text: &str) -> Result<(), TetherError> {
    if text.len() > MAX_CLIPBOARD_BYTES {
        return Err(TetherError::Invalid(
            "clipboard text exceeds 1 MiB cap".to_string(),
        ));
    }
    #[cfg(windows)]
    {
        let mut child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; $t = [Console]::In.ReadToEnd(); Set-Clipboard -Value $t",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| TetherError::Invalid(format!("clipboard set: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| TetherError::Invalid(format!("clipboard stdin: {e}")))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| TetherError::Invalid(format!("clipboard wait: {e}")))?;
        if !out.status.success() {
            return Err(TetherError::Invalid("clipboard set failed".to_string()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err(TetherError::NotImplemented(
            "clipboard sync is Windows-only today".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_oversized_clipboard_text() {
        let big = "a".repeat(MAX_CLIPBOARD_BYTES + 1);
        assert!(set_text(&big).is_err());
    }
}
