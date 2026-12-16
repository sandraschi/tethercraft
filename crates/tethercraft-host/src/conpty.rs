//! Windows ConPTY interactive terminal backend (`CreatePseudoConsole`).
//!
//! Spawns a real interactive shell (`powershell.exe -NoLogo` or `cmd.exe`)
//! attached to a Windows Pseudo Console so remote controllers get a live
//! interactive terminal over `TermOpen` / `TermData` / `TermClose`, gated by
//! `Permission::Terminal`.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr;
use std::sync::mpsc;

use tethercraft_core::TetherError;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, COORD, HPCON};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
    TerminateProcess, UpdateProcThreadAttribute, EXTENDED_STARTUPINFO_PRESENT,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

struct SendHandle(HANDLE);
// SAFETY: Win32 pipe `HANDLE`s can be transferred to a dedicated reader thread.
unsafe impl Send for SendHandle {}

/// Live Windows ConPTY shell session with RAII cleanup.
pub struct ConPtyShell {
    hpc: HPCON,
    in_write: HANDLE,
    proc_handle: HANDLE,
    thread_handle: HANDLE,
}

// SAFETY: `ConPtyShell` owns exclusive Win32 handles and is used from the serve loop.
unsafe impl Send for ConPtyShell {}

impl ConPtyShell {
    /// Spawn a live ConPTY shell with dimensions `(cols, rows)` and stream its
    /// stdout/stderr bytes to `out_tx`.
    pub fn spawn(cols: u16, rows: u16, out_tx: mpsc::Sender<Vec<u8>>) -> Result<Self, TetherError> {
        let cols_i16 = cols.clamp(40, 300) as i16;
        let rows_i16 = rows.clamp(10, 120) as i16;

        // SAFETY: Standard Win32 ConPTY creation sequence: two pipes,
        // `CreatePseudoConsole`, `STARTUPINFOEXW` with
        // `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`, and `CreateProcessW`.
        unsafe {
            let mut pty_in_read: HANDLE = ptr::null_mut();
            let mut pty_in_write: HANDLE = ptr::null_mut();
            let mut pty_out_read: HANDLE = ptr::null_mut();
            let mut pty_out_write: HANDLE = ptr::null_mut();

            if CreatePipe(&mut pty_in_read, &mut pty_in_write, ptr::null(), 0) == 0 {
                return Err(TetherError::Invalid(
                    "conpty input CreatePipe failed".to_string(),
                ));
            }
            if CreatePipe(&mut pty_out_read, &mut pty_out_write, ptr::null(), 0) == 0 {
                CloseHandle(pty_in_read);
                CloseHandle(pty_in_write);
                return Err(TetherError::Invalid(
                    "conpty output CreatePipe failed".to_string(),
                ));
            }

            let mut hpc: HPCON = 0;
            let size = COORD {
                X: cols_i16,
                Y: rows_i16,
            };
            let hr = CreatePseudoConsole(size, pty_in_read, pty_out_write, 0, &mut hpc);
            // ConPTY duplicates/owns its ends; close our copies immediately.
            CloseHandle(pty_in_read);
            CloseHandle(pty_out_write);
            if hr != 0 {
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
                return Err(TetherError::Invalid(format!(
                    "CreatePseudoConsole failed: 0x{hr:08x}"
                )));
            }

            // Prepare STARTUPINFOEXW attribute list for ConPTY attachment.
            let mut attr_size: usize = 0;
            InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut attr_size);
            let mut attr_buf = vec![0u8; attr_size.max(64)];
            let attr_list = attr_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            if InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) == 0 {
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
                return Err(TetherError::Invalid(
                    "InitializeProcThreadAttributeList failed".to_string(),
                ));
            }

            if UpdateProcThreadAttribute(
                attr_list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                hpc as *const c_void,
                std::mem::size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null(),
            ) == 0
            {
                DeleteProcThreadAttributeList(attr_list);
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
                return Err(TetherError::Invalid(
                    "UpdateProcThreadAttribute failed".to_string(),
                ));
            }

            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = attr_list;

            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmd: Vec<u16> = "cmd.exe\0".encode_utf16().collect();
            let ok = CreateProcessW(
                ptr::null(),
                cmd.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT,
                ptr::null(),
                ptr::null(),
                &si.StartupInfo,
                &mut pi,
            );
            DeleteProcThreadAttributeList(attr_list);
            if ok == 0 {
                ClosePseudoConsole(hpc);
                CloseHandle(pty_in_write);
                CloseHandle(pty_out_read);
                return Err(TetherError::Invalid(
                    "conpty CreateProcessW failed".to_string(),
                ));
            }

            let read_handle = SendHandle(pty_out_read);
            std::thread::spawn(move || {
                let h = read_handle;
                let mut buf = [0u8; 4096];
                loop {
                    let mut read_bytes: u32 = 0;
                    let ok = ReadFile(
                        h.0,
                        buf.as_mut_ptr(),
                        buf.len() as u32,
                        &mut read_bytes,
                        ptr::null_mut(),
                    );
                    if ok == 0 || read_bytes == 0 {
                        break;
                    }
                    if out_tx.send(buf[..read_bytes as usize].to_vec()).is_err() {
                        break;
                    }
                }
                CloseHandle(h.0);
            });

            Ok(Self {
                hpc,
                in_write: pty_in_write,
                proc_handle: pi.hProcess,
                thread_handle: pi.hThread,
            })
        }
    }

    /// Write raw keyboard/command bytes into the ConPTY input pipe.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), TetherError> {
        if bytes.is_empty() || self.in_write == INVALID_HANDLE_VALUE || self.in_write.is_null() {
            return Ok(());
        }
        let mut written: u32 = 0;
        // SAFETY: `self.in_write` is a live anonymous pipe write handle owned by `Self`.
        let ok = unsafe {
            WriteFile(
                self.in_write,
                bytes.as_ptr(),
                bytes.len().min(65_536) as u32,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(TetherError::Invalid("conpty WriteFile failed".to_string()));
        }
        Ok(())
    }
}

impl Drop for ConPtyShell {
    fn drop(&mut self) {
        // SAFETY: Cleanly terminates child process, closes ConPTY, and releases Win32 handles.
        unsafe {
            if !self.proc_handle.is_null() && self.proc_handle != INVALID_HANDLE_VALUE {
                TerminateProcess(self.proc_handle, 0);
                CloseHandle(self.proc_handle);
            }
            if !self.thread_handle.is_null() && self.thread_handle != INVALID_HANDLE_VALUE {
                CloseHandle(self.thread_handle);
            }
            if self.hpc != 0 {
                ClosePseudoConsole(self.hpc);
            }
            if !self.in_write.is_null() && self.in_write != INVALID_HANDLE_VALUE {
                CloseHandle(self.in_write);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn conpty_runs_echo_and_returns_output() -> Result<(), TetherError> {
        let (tx, rx) = mpsc::channel();
        let mut shell = ConPtyShell::spawn(80, 24, tx)?;
        shell.write(b"echo TETHER_CONPTY_OK\r\n")?;
        // Generous deadline: this spins a real shell, and under full-workspace
        // test parallelism spawning it can take several seconds.
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut combined = String::new();
        while Instant::now() < deadline {
            if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(150)) {
                combined.push_str(&String::from_utf8_lossy(&chunk));
                if combined.contains("TETHER_CONPTY_OK") {
                    break;
                }
            }
        }
        assert!(
            combined.contains("TETHER_CONPTY_OK"),
            "ConPTY output missing marker: {combined:?}"
        );
        Ok(())
    }
}
