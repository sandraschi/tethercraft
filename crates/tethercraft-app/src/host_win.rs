//! Win32 pieces of the host panel: capture exclusion and the global
//! emergency hotkey. Kept tiny and isolated because they need `unsafe`.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Emergency key that ends the live session from any window.
pub const HOTKEY_LABEL: &str = "Ctrl+Alt+Shift+E";

/// Hide a window from screen capture (WGC, DXGI duplication, BitBlt), so the
/// remote side never sees the host panel or its prompt. Returns false when the
/// OS refused (older than Windows 10 2004) or the handle is not Win32.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn exclude_from_capture(handle: raw_window_handle::RawWindowHandle) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
    };
    let raw_window_handle::RawWindowHandle::Win32(h) = handle else {
        return false;
    };
    let hwnd = h.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    // SAFETY: hwnd comes from the live eframe window owned by this process and
    // is only read by the call; no memory is passed or retained.
    unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0 }
}

#[cfg(not(windows))]
pub fn exclude_from_capture(_handle: raw_window_handle::RawWindowHandle) -> bool {
    false
}

/// Register the global hotkey on its own thread. Each press sets `hit` and
/// calls `wake`. Returns false when the key is taken by another program; the
/// panel then still honours the same chord while it has focus.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn spawn_hotkey(hit: Arc<AtomicBool>, wake: Box<dyn Fn() + Send>) -> bool {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    const VK_E: u32 = 0x45;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: a null hwnd binds the hotkey to this thread's queue; the
        // registration lives as long as the thread, which is the process.
        let ok = unsafe {
            RegisterHotKey(
                std::ptr::null_mut(),
                1,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                VK_E,
            ) != 0
        };
        let _ = tx.send(ok);
        if !ok {
            return;
        }
        // SAFETY: MSG is plain data and fully written by GetMessageW.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            // SAFETY: valid out-pointer to a stack MSG; null hwnd reads this thread's queue.
            let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
            if r <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                hit.store(true, Ordering::Relaxed);
                wake();
            }
        }
    });
    rx.recv().unwrap_or(false)
}

#[cfg(not(windows))]
pub fn spawn_hotkey(_hit: Arc<AtomicBool>, _wake: Box<dyn Fn() + Send>) -> bool {
    false
}

/// Play an in-memory WAV asynchronously. The buffer must outlive playback,
/// hence `'static`.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn play_wav_async(wav: &'static [u8]) {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // SAFETY: SND_MEMORY reads the WAV from this pointer; the slice is 'static,
    // so it stays valid for the whole asynchronous playback.
    unsafe {
        PlaySoundW(
            wav.as_ptr() as *const u16,
            std::ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

#[cfg(not(windows))]
pub fn play_wav_async(_wav: &'static [u8]) {}
