//! Keep groups immediately above the desktop without owning Explorer windows.
use std::ptr::null_mut;
use windows_sys::{
    core::w,
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
};

pub unsafe fn icon_host() -> HWND {
    unsafe {
        let shell = GetShellWindow();
        let none = null_mut();
        if shell.is_null()
            || !FindWindowExW(shell, none, w!("SHELLDLL_DefView"), std::ptr::null()).is_null()
        {
            return shell;
        }
        // Older shell layouts can place the icon view inside a separate WorkerW.
        let mut worker = none;
        for _ in 0..64 {
            worker = FindWindowExW(none, worker, w!("WorkerW"), std::ptr::null());
            if worker.is_null() {
                break;
            }
            if !FindWindowExW(worker, none, w!("SHELLDLL_DefView"), std::ptr::null()).is_null() {
                return worker;
            }
        }
        shell
    }
}

pub unsafe fn attach(hwnd: HWND) {
    unsafe { maintain(hwnd) }
}

pub unsafe fn maintain(hwnd: HWND) {
    unsafe {
        let host = icon_host();
        let mut after = HWND_BOTTOM;
        if !host.is_null() {
            let previous = GetWindow(host, GW_HWNDPREV);
            if previous == hwnd {
                return;
            }
            // Never insert after a topmost window: that could elevate our group.
            if !previous.is_null()
                && GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
            {
                after = previous;
            }
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        if SetWindowPos(hwnd, after, 0, 0, 0, 0, flags) == 0 {
            // Explorer may have disappeared between lookup and placement.
            SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags);
        }
    }
}
