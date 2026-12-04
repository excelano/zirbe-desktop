// The one module that calls Win32 directly, and so the one that allows unsafe
// code: bringing the running window forward on a second launch, and asking
// whether a process is still alive.
//
// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

#![allow(unsafe_code)]

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{CloseHandle, HWND, STILL_ACTIVE};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

pub fn window(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Brings the window forward only while it still belongs to the process that
/// recorded it, since Windows reuses a closed window's handle.
pub fn raise(process: u32, window: isize) -> bool {
    let window = HWND(window as *mut _);
    // SAFETY: each call takes the handle by value and validates it itself; a
    // handle that names no window has no owning process.
    unsafe {
        let mut owner = 0;
        GetWindowThreadProcessId(window, Some(&mut owner));
        if owner != process {
            return false;
        }
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window).as_bool()
    }
}

pub fn running(process: u32) -> bool {
    // SAFETY: the handle OpenProcess returns is used once and closed here.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
            return false;
        };
        let mut code = 0;
        let alive = GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(handle);
        alive
    }
}
