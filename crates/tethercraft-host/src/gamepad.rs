//! Virtual Xbox 360 gamepad injection on Windows via dynamically loaded `ViGEmClient.dll`.
//!
//! Zero build-time driver SDK dependency: if `ViGEmClient.dll` (and the ViGEmBus
//! kernel driver) are present on the host, up to 4 virtual Xbox 360 controllers
//! are plugged in on demand as `InputEvent::Gamepad` packets arrive. If absent,
//! returns a clean `NotImplemented` error without affecting keyboard/mouse sessions.
#![allow(unsafe_code)]

use tethercraft_core::TetherError;
use tethercraft_input::GamepadState;

/// Exact ABI layout of ViGEm's `XUSB_REPORT` (`ViGEm/Common.h`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct XusbReport {
    pub w_buttons: u16,
    pub b_left_trigger: u8,
    pub b_right_trigger: u8,
    pub s_thumb_lx: i16,
    pub s_thumb_ly: i16,
    pub s_thumb_rx: i16,
    pub s_thumb_ry: i16,
}

impl From<&GamepadState> for XusbReport {
    fn from(g: &GamepadState) -> Self {
        Self {
            w_buttons: g.buttons,
            b_left_trigger: g.left_trigger,
            b_right_trigger: g.right_trigger,
            s_thumb_lx: g.thumb_lx,
            s_thumb_ly: g.thumb_ly,
            s_thumb_rx: g.thumb_rx,
            s_thumb_ry: g.thumb_ry,
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    const VIGEM_ERROR_NONE: u32 = 0x2000_0000;

    type FnVigemAlloc = unsafe extern "C" fn() -> *mut c_void;
    type FnVigemFree = unsafe extern "C" fn(*mut c_void);
    type FnVigemConnect = unsafe extern "C" fn(*mut c_void) -> u32;
    type FnVigemDisconnect = unsafe extern "C" fn(*mut c_void);
    type FnTargetX360Alloc = unsafe extern "C" fn() -> *mut c_void;
    type FnTargetFree = unsafe extern "C" fn(*mut c_void);
    type FnTargetAdd = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
    type FnTargetRemove = unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32;
    type FnTargetX360Update = unsafe extern "C" fn(*mut c_void, *mut c_void, XusbReport) -> u32;

    struct VigemApi {
        _dll: HMODULE,
        client: *mut c_void,
        targets: [*mut c_void; 4],
        vigem_free: FnVigemFree,
        vigem_disconnect: FnVigemDisconnect,
        target_x360_alloc: FnTargetX360Alloc,
        target_free: FnTargetFree,
        target_add: FnTargetAdd,
        target_remove: FnTargetRemove,
        target_x360_update: FnTargetX360Update,
    }

    // SAFETY: All ViGEmClient calls are serialized behind the global `Mutex`.
    unsafe impl Send for VigemApi {}

    impl Drop for VigemApi {
        fn drop(&mut self) {
            unsafe {
                for t in &mut self.targets {
                    if !t.is_null() {
                        let _ = (self.target_remove)(self.client, *t);
                        (self.target_free)(*t);
                        *t = std::ptr::null_mut();
                    }
                }
                if !self.client.is_null() {
                    (self.vigem_disconnect)(self.client);
                    (self.vigem_free)(self.client);
                    self.client = std::ptr::null_mut();
                }
                if !self._dll.is_null() {
                    let _ = FreeLibrary(self._dll);
                }
            }
        }
    }

    unsafe fn load_sym<T: Copy>(dll: HMODULE, name: &std::ffi::CStr) -> Option<T> {
        let p = GetProcAddress(dll, name.as_ptr().cast::<u8>())?;
        Some(std::mem::transmute_copy(&p))
    }

    impl VigemApi {
        fn try_init() -> Result<Self, TetherError> {
            unsafe {
                let dll = LoadLibraryA(c"ViGEmClient.dll".as_ptr().cast::<u8>());
                if dll.is_null() {
                    return Err(TetherError::NotImplemented(
                        "ViGEmClient.dll not found on host (install ViGEmBus for virtual gamepad)"
                            .to_string(),
                    ));
                }
                let Some(vigem_alloc) = load_sym::<FnVigemAlloc>(dll, c"vigem_alloc") else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_alloc".to_string(),
                    ));
                };
                let Some(vigem_free) = load_sym::<FnVigemFree>(dll, c"vigem_free") else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_free".to_string(),
                    ));
                };
                let Some(vigem_connect) = load_sym::<FnVigemConnect>(dll, c"vigem_connect") else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_connect".to_string(),
                    ));
                };
                let Some(vigem_disconnect) =
                    load_sym::<FnVigemDisconnect>(dll, c"vigem_disconnect")
                else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_disconnect".to_string(),
                    ));
                };
                let Some(target_x360_alloc) =
                    load_sym::<FnTargetX360Alloc>(dll, c"vigem_target_x360_alloc")
                else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_target_x360_alloc".to_string(),
                    ));
                };
                let Some(target_free) = load_sym::<FnTargetFree>(dll, c"vigem_target_free") else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_target_free".to_string(),
                    ));
                };
                let Some(target_add) = load_sym::<FnTargetAdd>(dll, c"vigem_target_add") else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_target_add".to_string(),
                    ));
                };
                let Some(target_remove) = load_sym::<FnTargetRemove>(dll, c"vigem_target_remove")
                else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_target_remove".to_string(),
                    ));
                };
                let Some(target_x360_update) =
                    load_sym::<FnTargetX360Update>(dll, c"vigem_target_x360_update")
                else {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "ViGEmClient.dll missing vigem_target_x360_update".to_string(),
                    ));
                };

                let client = vigem_alloc();
                if client.is_null() {
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::Invalid(
                        "vigem_alloc returned null".to_string(),
                    ));
                }
                let rc = vigem_connect(client);
                if rc != VIGEM_ERROR_NONE {
                    vigem_free(client);
                    let _ = FreeLibrary(dll);
                    return Err(TetherError::NotImplemented(format!(
                        "ViGEmBus driver connect failed (0x{rc:08x})"
                    )));
                }
                Ok(Self {
                    _dll: dll,
                    client,
                    targets: [std::ptr::null_mut(); 4],
                    vigem_free,
                    vigem_disconnect,
                    target_x360_alloc,
                    target_free,
                    target_add,
                    target_remove,
                    target_x360_update,
                })
            }
        }

        fn update(&mut self, state: &GamepadState) -> Result<(), TetherError> {
            let slot = usize::from(state.index);
            if slot >= self.targets.len() {
                return Err(TetherError::Invalid(
                    "gamepad slot out of range".to_string(),
                ));
            }
            unsafe {
                if self.targets[slot].is_null() {
                    let t = (self.target_x360_alloc)();
                    if t.is_null() {
                        return Err(TetherError::Invalid(
                            "vigem_target_x360_alloc returned null".to_string(),
                        ));
                    }
                    let rc = (self.target_add)(self.client, t);
                    if rc != VIGEM_ERROR_NONE {
                        (self.target_free)(t);
                        return Err(TetherError::Invalid(format!(
                            "vigem_target_add failed (0x{rc:08x})"
                        )));
                    }
                    self.targets[slot] = t;
                }
                let report = XusbReport::from(state);
                let rc = (self.target_x360_update)(self.client, self.targets[slot], report);
                if rc != VIGEM_ERROR_NONE {
                    return Err(TetherError::Invalid(format!(
                        "vigem_target_x360_update failed (0x{rc:08x})"
                    )));
                }
            }
            Ok(())
        }
    }

    static VIGEM: OnceLock<Mutex<Result<VigemApi, String>>> = OnceLock::new();

    pub fn inject_gamepad(state: &GamepadState) -> Result<(), TetherError> {
        let cell =
            VIGEM.get_or_init(|| Mutex::new(VigemApi::try_init().map_err(|e| e.to_string())));
        let mut guard = cell
            .lock()
            .map_err(|_| TetherError::Invalid("gamepad backend lock poisoned".to_string()))?;
        match guard.as_mut() {
            Ok(api) => api.update(state),
            Err(msg) => Err(TetherError::NotImplemented(msg.clone())),
        }
    }
}

/// Inject a virtual Xbox 360 gamepad state update on the host.
pub fn inject_gamepad(state: &GamepadState) -> Result<(), TetherError> {
    #[cfg(windows)]
    {
        win::inject_gamepad(state)
    }
    #[cfg(not(windows))]
    {
        let _ = state;
        Err(TetherError::NotImplemented(
            "virtual gamepad injection is Windows (ViGEmBus) only".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xusb_report_matches_c_abi_size_and_fields() {
        assert_eq!(std::mem::size_of::<XusbReport>(), 12);
        let g = GamepadState {
            index: 1,
            buttons: 0x1000,
            left_trigger: 64,
            right_trigger: 200,
            thumb_lx: -16384,
            thumb_ly: 16384,
            thumb_rx: 1000,
            thumb_ry: -1000,
        };
        let r = XusbReport::from(&g);
        assert_eq!(r.w_buttons, 0x1000);
        assert_eq!(r.b_left_trigger, 64);
        assert_eq!(r.b_right_trigger, 200);
        assert_eq!(r.s_thumb_lx, -16384);
        assert_eq!(r.s_thumb_ly, 16384);
        assert_eq!(r.s_thumb_rx, 1000);
        assert_eq!(r.s_thumb_ry, -1000);
    }
}
