//! A3: SYSTEM service plus per-session helper.
//!
//! A service runs in session 0, which has no desktop: it cannot capture the
//! screen, show the host panel or ask the user to accept a peer. So the
//! service does not host itself. It starts `tethercraft host` (with its panel)
//! inside the active console session, as the logged-on user, and keeps it
//! alive: a crash or a console session switch (logoff, fast user switching)
//! relaunches it; a deliberate close of the panel (exit code 0) is respected
//! until the next session change. The password and the machine identity key
//! reach the helper over a stdin pipe, never on the command line.
//!
//! Not covered yet: RDP sessions (console only), and the logon screen, UAC
//! prompts and Ctrl+Alt+Del, which need a SYSTEM token in the user session.

// The launcher is Windows-only; the pure policy and quoting are tested everywhere.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

use tethercraft_core::TetherError;

/// Quote one argument for a Windows command line (MSVC rules): backslashes
/// are literal unless they precede a quote, where they are doubled.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

pub fn command_line(exe: &str, args: &[String]) -> String {
    let mut parts = vec![quote_arg(exe)];
    parts.extend(args.iter().map(|a| quote_arg(a)));
    parts.join(" ")
}

/// A helper process running in a user session.
#[cfg(windows)]
pub struct Helper {
    process: windows_sys::Win32::Foundation::HANDLE,
    pub session: u32,
}

/// What became of a helper since the last look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperState {
    Running,
    /// Exit code 0: the user closed the panel on purpose.
    Closed,
    /// Any other exit: crash or error, relaunch.
    Failed(u32),
}

/// The session attached to the physical console, if any.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn active_console_session() -> Option<u32> {
    // SAFETY: no arguments, returns a plain integer.
    let s = unsafe { windows_sys::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId() };
    (s != u32::MAX).then_some(s)
}

#[cfg(not(windows))]
pub fn active_console_session() -> Option<u32> {
    None
}

#[cfg(windows)]
fn last_error(what: &str) -> TetherError {
    TetherError::Invalid(format!("{what}: {}", std::io::Error::last_os_error()))
}

/// Start `exe args` in `session` as the user logged on there, with that user's
/// environment, on the interactive desktop, and `stdin_payload` on its stdin.
/// Needs LocalSystem (WTSQueryUserToken); fails when nobody is logged on.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn launch_in_session(
    session: u32,
    exe: &str,
    args: &[String],
    stdin_payload: &[u8],
) -> Result<Helper, TetherError> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT,
    };
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Environment::{
        CreateEnvironmentBlock, DestroyEnvironmentBlock,
    };
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::RemoteDesktop::WTSQueryUserToken;
    use windows_sys::Win32::System::Threading::{
        CreateProcessAsUserW, CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION,
        STARTF_USESTDHANDLES, STARTUPINFOW,
    };

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let mut cmd = wide(&command_line(exe, args));
    let mut desktop = wide("winsta0\\default");

    // SAFETY: every pointer below is either a stack local of the right type,
    // a buffer that outlives the call, or a handle the OS just returned. All
    // handles are closed on every path before returning.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if WTSQueryUserToken(session, &mut token) == 0 {
            return Err(last_error("no user token for the console session"));
        }
        let mut env: *mut core::ffi::c_void = std::ptr::null_mut();
        if CreateEnvironmentBlock(&mut env, token, 0) == 0 {
            env = std::ptr::null_mut();
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        let mut read: HANDLE = std::ptr::null_mut();
        let mut write: HANDLE = std::ptr::null_mut();
        if CreatePipe(&mut read, &mut write, &sa, 0) == 0 {
            if !env.is_null() {
                DestroyEnvironmentBlock(env);
            }
            CloseHandle(token);
            return Err(last_error("stdin pipe"));
        }
        // Only the read end goes to the child.
        SetHandleInformation(write, HANDLE_FLAG_INHERIT, 0);

        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.lpDesktop = desktop.as_mut_ptr();
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = read;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessAsUserW(
            token,
            std::ptr::null(),
            cmd.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            env,
            std::ptr::null(),
            &si,
            &mut pi,
        );
        let launch_err = (ok == 0).then(|| last_error("CreateProcessAsUser"));
        CloseHandle(read);
        if !env.is_null() {
            DestroyEnvironmentBlock(env);
        }
        CloseHandle(token);
        if let Some(e) = launch_err {
            CloseHandle(write);
            return Err(e);
        }
        CloseHandle(pi.hThread);
        let mut written = 0u32;
        let wrote = WriteFile(
            write,
            stdin_payload.as_ptr(),
            stdin_payload.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        CloseHandle(write);
        let helper = Helper {
            process: pi.hProcess,
            session,
        };
        if wrote == 0 || written as usize != stdin_payload.len() {
            helper.stop();
            return Err(TetherError::Invalid(
                "could not hand the launch secrets to the helper".to_string(),
            ));
        }
        Ok(helper)
    }
}

#[cfg(windows)]
impl Helper {
    #[allow(unsafe_code)]
    pub fn state(&self) -> HelperState {
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        // SAFETY: self.process is a live process handle owned by this value.
        unsafe {
            if WaitForSingleObject(self.process, 0) == WAIT_TIMEOUT {
                return HelperState::Running;
            }
            let mut code = 1u32;
            if GetExitCodeProcess(self.process, &mut code) == 0 {
                return HelperState::Failed(u32::MAX);
            }
            if code == 0 {
                HelperState::Closed
            } else {
                HelperState::Failed(code)
            }
        }
    }

    /// Terminate (if still running) and release the handle.
    #[allow(unsafe_code)]
    pub fn stop(self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::TerminateProcess;
        // SAFETY: self.process is a live process handle owned by this value;
        // it is closed exactly once here because `self` is consumed.
        unsafe {
            if self.state() == HelperState::Running {
                TerminateProcess(self.process, 0);
            }
            CloseHandle(self.process);
        }
    }
}

/// What the supervisor should do this tick. Pure, so the policy is tested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorStep {
    Keep,
    /// Stop the current helper (if any) and start one in this session.
    Launch(u32),
    /// Stop the current helper (if any) and wait.
    Idle,
}

/// `current`: session and state of the running helper, if any.
/// `closed_in`: session in which the user closed the panel on purpose.
pub fn decide(
    console: Option<u32>,
    current: Option<(u32, HelperState)>,
    closed_in: Option<u32>,
) -> SupervisorStep {
    match (console, current) {
        (None, _) => SupervisorStep::Idle,
        (Some(s), Some((hs, HelperState::Running))) if hs == s => SupervisorStep::Keep,
        (Some(s), Some((hs, HelperState::Closed))) if hs == s => SupervisorStep::Idle,
        (Some(s), _) if closed_in == Some(s) => SupervisorStep::Idle,
        (Some(s), _) => SupervisorStep::Launch(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_follows_msvc_rules() {
        assert_eq!(quote_arg("host"), "host");
        assert_eq!(quote_arg(""), "\"\"");
        assert_eq!(
            quote_arg("C:\\Program Files\\x.exe"),
            "\"C:\\Program Files\\x.exe\""
        );
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(
            quote_arg("C:\\dir with space\\"),
            "\"C:\\dir with space\\\\\""
        );
        assert_eq!(
            command_line(
                "C:\\T C\\t.exe",
                &["host".to_string(), "--port".to_string()]
            ),
            "\"C:\\T C\\t.exe\" host --port"
        );
    }

    #[test]
    fn supervisor_policy() {
        use HelperState::*;
        use SupervisorStep::*;
        assert_eq!(decide(None, Some((1, Running)), None), Idle);
        assert_eq!(decide(Some(1), None, None), Launch(1));
        assert_eq!(decide(Some(1), Some((1, Running)), None), Keep);
        // Crash: relaunch.
        assert_eq!(decide(Some(1), Some((1, Failed(3))), None), Launch(1));
        // User closed the panel: respect it in this session...
        assert_eq!(decide(Some(1), Some((1, Closed)), None), Idle);
        assert_eq!(decide(Some(1), None, Some(1)), Idle);
        // ...but a new console session (logoff/logon, user switch) starts again.
        assert_eq!(decide(Some(2), Some((1, Running)), Some(1)), Launch(2));
        assert_eq!(decide(Some(2), None, Some(1)), Launch(2));
    }
}
