//! Host clipboard text read/write (permission-gated by `Permission::Clipboard`).
//!
//! Uses stdin/stdout pipes to `powershell.exe` on Windows so clipboard text is
//! never interpolated into a command string (zero injection risk, zero `unsafe`).

#[cfg(windows)]
use crate::console::quiet_command;
#[cfg(windows)]
use std::io::Write;
#[cfg(windows)]
use std::process::Stdio;
use tethercraft_core::TetherError;
use tethercraft_proto::MAX_CLIPBOARD_BYTES;

/// Maximum PNG image size accepted on the image clipboard channel (4 MiB).
pub const MAX_CLIPBOARD_IMAGE_BYTES: usize = 4 * 1024 * 1024;

/// Read the current UTF-8 text from the host OS clipboard.
pub fn get_text() -> Result<String, TetherError> {
    #[cfg(windows)]
    {
        let out = quiet_command("powershell.exe")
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
        let mut child = quiet_command("powershell.exe")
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

/// Read an image from the OS clipboard encoded as PNG bytes (capped at 4 MiB).
pub fn get_image_png() -> Result<Vec<u8>, TetherError> {
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$img = [System.Windows.Forms.Clipboard]::GetImage()
if ($null -eq $img) { exit 2 }
$ms = New-Object System.IO.MemoryStream
$img.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
[Console]::Out.Write([Convert]::ToBase64String($ms.ToArray()))
"#;
        let out = quiet_command("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
            .output()
            .map_err(|e| TetherError::Invalid(format!("clipboard image get: {e}")))?;
        if !out.status.success() {
            return Err(TetherError::Invalid(
                "no image on local clipboard".to_string(),
            ));
        }
        let b64 = String::from_utf8_lossy(&out.stdout);
        let bytes = decode_base64(b64.trim())?;
        if bytes.is_empty() || bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
            return Err(TetherError::Invalid(
                "clipboard image exceeds 4 MiB cap".to_string(),
            ));
        }
        Ok(bytes)
    }
    #[cfg(not(windows))]
    {
        Err(TetherError::NotImplemented(
            "image clipboard is Windows-only today".to_string(),
        ))
    }
}

/// Write PNG image bytes to the OS clipboard (capped at 4 MiB).
pub fn set_image_png(png: &[u8]) -> Result<(), TetherError> {
    if png.is_empty() || png.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return Err(TetherError::Invalid(
            "clipboard image exceeds 4 MiB cap".to_string(),
        ));
    }
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms,System.Drawing
$b64 = [Console]::In.ReadToEnd().Trim()
$bytes = [Convert]::FromBase64String($b64)
$ms = New-Object System.IO.MemoryStream(,$bytes)
$img = [System.Drawing.Image]::FromStream($ms)
[System.Windows.Forms.Clipboard]::SetImage($img)
"#;
        let mut child = quiet_command("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| TetherError::Invalid(format!("clipboard image set: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            let b64 = encode_base64(png);
            stdin
                .write_all(b64.as_bytes())
                .map_err(|e| TetherError::Invalid(format!("clipboard image stdin: {e}")))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| TetherError::Invalid(format!("clipboard image wait: {e}")))?;
        if !out.status.success() {
            return Err(TetherError::Invalid(
                "clipboard image set failed".to_string(),
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = png;
        Err(TetherError::NotImplemented(
            "image clipboard is Windows-only today".to_string(),
        ))
    }
}

#[cfg(any(windows, test))]
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(any(windows, test))]
fn decode_base64(s: &str) -> Result<Vec<u8>, TetherError> {
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let clean: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err(TetherError::Invalid("bad base64 length".to_string()));
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for q in clean.as_chunks::<4>().0 {
        let a = val(q[0]).ok_or_else(|| TetherError::Invalid("bad base64".to_string()))?;
        let b = val(q[1]).ok_or_else(|| TetherError::Invalid("bad base64".to_string()))?;
        out.push((a << 2) | (b >> 4));
        if q[2] != b'=' {
            let c = val(q[2]).ok_or_else(|| TetherError::Invalid("bad base64".to_string()))?;
            out.push((b << 4) | (c >> 2));
            if q[3] != b'=' {
                let d = val(q[3]).ok_or_else(|| TetherError::Invalid("bad base64".to_string()))?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip_and_image_cap() -> Result<(), TetherError> {
        let data = b"PNG-test-bytes-12345";
        let enc = encode_base64(data);
        let dec = decode_base64(&enc)?;
        assert_eq!(dec, data);
        assert!(set_image_png(&[]).is_err());
        assert!(set_image_png(&vec![0u8; MAX_CLIPBOARD_IMAGE_BYTES + 1]).is_err());
        Ok(())
    }

    #[test]
    fn rejects_oversized_clipboard_text() {
        let big = "a".repeat(MAX_CLIPBOARD_BYTES + 1);
        assert!(set_text(&big).is_err());
    }
}
