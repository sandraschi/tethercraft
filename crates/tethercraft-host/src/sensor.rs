//! Foreground-window sensor for R4 (scam shield) and R5 (risk signals).
//!
//! Reads what the local machine shows in front, never what the controller
//! claims. Today it reports the foreground window title and the program it
//! belongs to; browsers carry the page title in the window title, which is how
//! bank sites are recognised. Reading the address bar itself (UI Automation)
//! is not done yet.

use crate::shield::{shielded, ShieldLists, ShieldObservation};
use tethercraft_core::risk::RiskSignal;

/// Shells and script hosts a scammer typically asks the victim to open.
const SHELLS: [&str; 7] = [
    "cmd",
    "powershell",
    "pwsh",
    "windowsterminal",
    "wt",
    "regedit",
    "mshta",
];

/// Frontmost window: program name (lowercase exe stem) and title.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn foreground() -> Option<ShieldObservation> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };
    // SAFETY: every call gets either a handle the OS just returned or a
    // stack buffer with its true length; the process handle is closed below.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut title = [0u16; 512];
        let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        let title = String::from_utf16_lossy(&title[..n.max(0) as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut id = String::new();
        if pid != 0 {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !h.is_null() {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
                    != 0
                {
                    let path = String::from_utf16_lossy(&buf[..len as usize]);
                    id = exe_stem(&path);
                }
                CloseHandle(h);
            }
        }
        Some(ShieldObservation::App { id, title })
    }
}

#[cfg(not(windows))]
pub fn foreground() -> Option<ShieldObservation> {
    None
}

/// "C:\\Windows\\System32\\cmd.exe" -> "cmd".
pub fn exe_stem(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = match file.rfind('.') {
        Some(i) => &file[..i],
        None => file,
    };
    stem.to_lowercase()
}

/// Risk signals one observation contributes. Pure, so it is unit-tested.
pub fn signals_for(lists: &ShieldLists, obs: &ShieldObservation) -> Vec<RiskSignal> {
    let mut out = Vec::new();
    if shielded(lists, obs) {
        out.push(RiskSignal::BankUrlOpened);
    }
    if let ShieldObservation::App { id, title } = obs {
        let t = title.to_lowercase();
        if SHELLS.contains(&id.as_str()) {
            out.push(RiskSignal::ShellOpened);
        }
        if id == "sechealthui"
            || t.contains("windows security")
            || t.contains("windows-sicherheit")
            || t.contains("defender")
            || t.contains("firewall")
        {
            out.push(RiskSignal::SecuritySettings);
        }
        if id == "tethercraft" && title == "TetherCraft" {
            out.push(RiskSignal::OwnSettingsOpened);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, title: &str) -> ShieldObservation {
        ShieldObservation::App {
            id: id.to_string(),
            title: title.to_string(),
        }
    }

    /// Live check on a real desktop: `cargo test -p tethercraft-host -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_foreground_window() {
        let obs = foreground();
        println!("foreground: {obs:?}");
        assert!(obs.is_some());
    }

    #[test]
    fn stems() {
        assert_eq!(exe_stem("C:\\Windows\\System32\\cmd.exe"), "cmd");
        assert_eq!(exe_stem("/usr/bin/pwsh"), "pwsh");
        assert_eq!(exe_stem("Bitwarden.EXE"), "bitwarden");
    }

    #[test]
    fn scammer_windows_raise_signals() {
        let l = ShieldLists::defaults();
        assert_eq!(
            signals_for(&l, &app("chrome", "George - Erste Bank - Google Chrome")),
            vec![RiskSignal::BankUrlOpened]
        );
        assert_eq!(
            signals_for(&l, &app("cmd", "Administrator: Command Prompt")),
            vec![RiskSignal::ShellOpened]
        );
        assert_eq!(
            signals_for(&l, &app("sechealthui", "Windows Security")),
            vec![RiskSignal::SecuritySettings]
        );
        assert!(signals_for(&l, &app("notepad", "notes.txt - Notepad")).is_empty());
    }
}
