//! Host keyboard layout hint, reported to the controller at session start so
//! the on-screen keyboard can preselect the matching layout.
//!
//! The layout is read from the foreground window's thread, which is the layout
//! a user typing into that window would get. This is a hint, never a security
//! decision: the controller may override it, and the host keyboard layout
//! remains the authority on what each physical key produces.

/// Layout tag for the language IDs we map, otherwise `klid:0x....`.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn keyboard_layout_hint() -> String {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: both calls take plain handles/ids and write at most to the
    // optional out-parameter we pass as null, so no Rust memory is touched.
    unsafe {
        let hwnd = GetForegroundWindow();
        let tid = if hwnd.is_null() {
            0
        } else {
            GetWindowThreadProcessId(hwnd, std::ptr::null_mut())
        };
        let hkl = GetKeyboardLayout(tid);
        let langid = (hkl as usize) & 0xFFFF;
        match langid {
            0x0407 => "de".to_string(),
            0x0807 => "de-ch".to_string(),
            0x0c07 => "de-at".to_string(),
            0x0409 => "en-us".to_string(),
            0x0809 => "en-gb".to_string(),
            0x040c => "fr".to_string(),
            other => format!("klid:0x{other:04x}"),
        }
    }
}

/// Non-Windows hosts have no cheap foreground-layout query yet.
#[cfg(not(windows))]
pub fn keyboard_layout_hint() -> String {
    "unknown".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_is_never_empty() {
        let h = keyboard_layout_hint();
        assert!(!h.trim().is_empty());
    }
}
