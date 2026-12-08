//! Controller-side local gamepad polling via Windows XInput (`xinput1_4.dll` / `xinput9_1_0.dll`).
//!
//! Zero external crate dependencies: dynamically loads XInput on Windows and
//! polls slots 0..4, emitting `GamepadState` only when a slot's state changes
//! so idle controllers consume zero wire bandwidth.
#![allow(unsafe_code)]

use tethercraft_input::GamepadState;

/// Exact C ABI layout of Win32 `XINPUT_GAMEPAD`.
#[cfg(any(windows, test))]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XinputGamepad {
    pub w_buttons: u16,
    pub b_left_trigger: u8,
    pub b_right_trigger: u8,
    pub s_thumb_lx: i16,
    pub s_thumb_ly: i16,
    pub s_thumb_rx: i16,
    pub s_thumb_ry: i16,
}

/// Exact C ABI layout of Win32 `XINPUT_STATE`.
#[cfg(any(windows, test))]
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XinputState {
    pub dw_packet_number: u32,
    pub gamepad: XinputGamepad,
}

#[cfg(any(windows, test))]
impl XinputGamepad {
    pub fn to_state(self, index: u8) -> GamepadState {
        GamepadState {
            index,
            buttons: self.w_buttons,
            left_trigger: self.b_left_trigger,
            right_trigger: self.b_right_trigger,
            thumb_lx: self.s_thumb_lx,
            thumb_ly: self.s_thumb_ly,
            thumb_rx: self.s_thumb_rx,
            thumb_ry: self.s_thumb_ry,
        }
    }
}

/// Stateful poller that tracks connected slots and emits only changed snapshots.
#[derive(Default)]
pub struct GamepadPoller {
    last: [Option<GamepadState>; 4],
    connected_count: u8,
}

impl GamepadPoller {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn connected_count(&self) -> u8 {
        self.connected_count
    }

    /// Poll all 4 XInput slots and return only those whose state changed since the last poll.
    pub fn poll_changes(&mut self) -> Vec<GamepadState> {
        let mut out = Vec::new();
        let mut count = 0u8;
        for slot in 0u8..4 {
            match read_xinput_slot(slot) {
                Some(cur) => {
                    count = count.saturating_add(1);
                    let idx = usize::from(slot);
                    if self.last[idx] != Some(cur) {
                        self.last[idx] = Some(cur);
                        out.push(cur);
                    }
                }
                None => {
                    let idx = usize::from(slot);
                    if self.last[idx].is_some() {
                        // Send neutral release once on disconnect.
                        self.last[idx] = None;
                        out.push(GamepadState {
                            index: slot,
                            ..GamepadState::default()
                        });
                    }
                }
            }
        }
        self.connected_count = count;
        out
    }
}

#[cfg(windows)]
fn read_xinput_slot(slot: u8) -> Option<GamepadState> {
    use std::sync::OnceLock;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    type FnXInputGetState = unsafe extern "system" fn(u32, *mut XinputState) -> u32;
    const ERROR_SUCCESS: u32 = 0;

    static FN_GET_STATE: OnceLock<Option<FnXInputGetState>> = OnceLock::new();
    let get_state = *FN_GET_STATE.get_or_init(|| unsafe {
        let dll = {
            let d = LoadLibraryA(c"xinput1_4.dll".as_ptr().cast::<u8>());
            if !d.is_null() {
                d
            } else {
                LoadLibraryA(c"xinput9_1_0.dll".as_ptr().cast::<u8>())
            }
        };
        if dll.is_null() {
            return None;
        }
        let proc = GetProcAddress(dll, c"XInputGetState".as_ptr().cast::<u8>())?;
        Some(std::mem::transmute_copy(&proc))
    });
    let f = get_state?;
    let mut st = XinputState::default();
    let rc = unsafe { f(u32::from(slot), &mut st) };
    if rc == ERROR_SUCCESS {
        Some(st.gamepad.to_state(slot))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn read_xinput_slot(_slot: u8) -> Option<GamepadState> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xinput_structs_match_win32_abi_sizes() {
        assert_eq!(std::mem::size_of::<XinputGamepad>(), 12);
        assert_eq!(std::mem::size_of::<XinputState>(), 16);
        let g = XinputGamepad {
            w_buttons: 0x1000,
            b_left_trigger: 10,
            b_right_trigger: 255,
            s_thumb_lx: -32000,
            s_thumb_ly: 32000,
            s_thumb_rx: 500,
            s_thumb_ry: -500,
        };
        let st = g.to_state(2);
        assert_eq!(st.index, 2);
        assert_eq!(st.buttons, 0x1000);
        assert_eq!(st.right_trigger, 255);
        assert_eq!(st.thumb_lx, -32000);
    }

    #[test]
    fn poller_runs_cleanly_without_controllers() {
        let mut p = GamepadPoller::new();
        let _ = p.poll_changes();
    }
}
