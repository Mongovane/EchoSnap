/// Detects Windows privilege elevation and UIPI input blocking against
/// elevated foreground windows (common with games or anti-cheat launchers).
pub fn is_process_elevated() -> bool {
    #[cfg(windows)]
    {
        win_imp::is_current_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Returns `true` if the current foreground window appears to be elevated while
/// EchoSnap is running as a standard user (meaning Windows UIPI will block `SendInput`).
pub fn foreground_likely_blocked_by_uipi() -> bool {
    #[cfg(windows)]
    {
        win_imp::foreground_blocked()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Returns the current screen cursor position in virtual screen coordinates, if available.
pub fn cursor_position() -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        win_imp::cursor_pos()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Returns the current foreground window handle (`HWND` cast to `isize`) on Windows.
pub fn foreground_window_handle() -> Option<isize> {
    #[cfg(windows)]
    {
        win_imp::fg_hwnd()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Returns the current foreground window title on Windows.
pub fn foreground_window_title() -> Option<String> {
    #[cfg(windows)]
    {
        win_imp::fg_title()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Checks whether the active foreground window matches a comma-separated whitelist.
/// Empty filter matches every window; on non-Windows platforms always returns `true`.
pub fn matches_window_filter(filter: &str) -> bool {
    let patterns: Vec<String> = filter
        .split([',', '，', ';', '；'])
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if patterns.is_empty() {
        return true;
    }
    #[cfg(windows)]
    {
        let title = foreground_window_title().unwrap_or_default().to_ascii_lowercase();
        patterns.iter().any(|p| title.contains(p))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Marks a Windows floating HUD window as non-activating, click-through tool window
/// (`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT`) so it never steals focus
/// or intercepts game clicks.
pub fn apply_hud_exstyle(raw_hwnd: isize) {
    #[cfg(windows)]
    {
        win_imp::apply_hud_exstyle(raw_hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = raw_hwnd;
    }
}

#[cfg(windows)]
mod win_imp {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, POINT};
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextW,
        GetWindowThreadProcessId, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    fn token_is_elevated(process: HANDLE) -> Result<bool, windows::core::Error> {
        let mut token = HANDLE::default();
        unsafe {
            OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        }
        let _guard = HandleGuard(token);

        let mut elevation = TOKEN_ELEVATION::default();
        let mut return_len = 0u32;
        unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut return_len,
            )?;
        }
        Ok(elevation.TokenIsElevated != 0)
    }

    pub fn is_current_elevated() -> bool {
        token_is_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
    }

    pub fn foreground_blocked() -> bool {
        if is_current_elevated() {
            return false;
        }
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
            Ok(proc_handle) => {
                let _guard = HandleGuard(proc_handle);
                token_is_elevated(proc_handle).unwrap_or(false)
            }
            Err(err) => err.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }

    pub fn cursor_pos() -> Option<(i32, i32)> {
        let mut pt = POINT::default();
        unsafe { GetCursorPos(&mut pt) }.ok()?;
        Some((pt.x, pt.y))
    }

    pub fn fg_hwnd() -> Option<isize> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            None
        } else {
            Some(hwnd.0 as isize)
        }
    }

    pub fn fg_title() -> Option<String> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if len <= 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }

    pub fn apply_hud_exstyle(raw_hwnd: isize) {
        if raw_hwnd == 0 {
            return;
        }
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let added = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | added);
        }
    }
}
