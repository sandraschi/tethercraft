//! Host-side cursor position and shape telemetry (`GetCursorInfo` on Windows).
//!
//! Enables remote cursor rendering and "show local cursor" parity without
//! requiring any display driver.
#![allow(unsafe_code)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorShape {
    #[default]
    Arrow,
    IBeam,
    Hand,
    Cross,
    Wait,
    Size,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CursorSnapshot {
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub shape: CursorShape,
}

#[cfg(windows)]
pub fn query_cursor() -> CursorSnapshot {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorInfo, LoadCursorW, CURSORINFO, CURSOR_SHOWING, IDC_ARROW, IDC_CROSS, IDC_HAND,
        IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IDC_WAIT,
    };

    let mut info = CURSORINFO {
        cbSize: std::mem::size_of::<CURSORINFO>() as u32,
        flags: 0,
        hCursor: std::ptr::null_mut(),
        ptScreenPos: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
    };
    // SAFETY: Standard Win32 `GetCursorInfo` with initialized `cbSize`.
    let ok = unsafe { GetCursorInfo(&mut info) } != 0;
    if !ok {
        return CursorSnapshot::default();
    }
    let visible = (info.flags & CURSOR_SHOWING) != 0;
    let h = info.hCursor;
    let shape = unsafe {
        if h == LoadCursorW(std::ptr::null_mut(), IDC_ARROW) {
            CursorShape::Arrow
        } else if h == LoadCursorW(std::ptr::null_mut(), IDC_IBEAM) {
            CursorShape::IBeam
        } else if h == LoadCursorW(std::ptr::null_mut(), IDC_HAND) {
            CursorShape::Hand
        } else if h == LoadCursorW(std::ptr::null_mut(), IDC_CROSS) {
            CursorShape::Cross
        } else if h == LoadCursorW(std::ptr::null_mut(), IDC_WAIT) {
            CursorShape::Wait
        } else if h == LoadCursorW(std::ptr::null_mut(), IDC_SIZEALL)
            || h == LoadCursorW(std::ptr::null_mut(), IDC_SIZENS)
            || h == LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE)
            || h == LoadCursorW(std::ptr::null_mut(), IDC_SIZENWSE)
            || h == LoadCursorW(std::ptr::null_mut(), IDC_SIZENESW)
        {
            CursorShape::Size
        } else {
            CursorShape::Other
        }
    };
    CursorSnapshot {
        visible,
        x: info.ptScreenPos.x,
        y: info.ptScreenPos.y,
        shape,
    }
}

#[cfg(not(windows))]
pub fn query_cursor() -> CursorSnapshot {
    CursorSnapshot::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_cursor_runs_cleanly_and_serializes() {
        let snap = query_cursor();
        let json = serde_json::to_string(&snap).unwrap_or_default();
        assert!(json.contains("shape"));
        assert!(json.contains("visible"));
    }
}
