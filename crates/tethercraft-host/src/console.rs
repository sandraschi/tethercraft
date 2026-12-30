//! Keeps black console windows off the screen.

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::process::Command;

/// A helper program that opens no console window of its own. Without this,
/// every start flashes one when TetherCraft itself has no console.
pub fn quiet_command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    cmd
}

/// Close the console Windows opened only for this process, as versions before
/// Windows 11 24H2 do for a start from the Start menu. A console shared with a
/// shell is left alone.
pub fn detach_own_console() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
        let mut ids = [0u32; 2];
        // SAFETY: the buffer holds the two entries announced; FreeConsole takes
        // no pointers.
        unsafe {
            if GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 {
                FreeConsole();
            }
        }
    }
}
