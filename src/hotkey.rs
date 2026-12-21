use std::{
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
static OWNER: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());
pub const GROUP: usize = 823;

pub unsafe fn desktop_active() -> bool {
    let foreground = GetForegroundWindow();
    if foreground.is_null()
        || (foreground != GetShellWindow() && foreground != crate::desktop::icon_host())
    {
        return false;
    }
    let mut info: GUITHREADINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as _;
    GetGUIThreadInfo(0, &mut info) != 0
        && info.hwndFocus == crate::layer::list()
        && !info.hwndFocus.is_null()
}
unsafe fn refresh() {
    let hwnd = OWNER.load(Ordering::Relaxed);
    if hwnd.is_null() {
        return;
    }
    UnregisterHotKey(hwnd, GROUP as i32);
    let fg = GetForegroundWindow();
    if !fg.is_null() && (fg == GetShellWindow() || fg == crate::desktop::icon_host()) {
        RegisterHotKey(hwnd, GROUP as i32, MOD_CONTROL | MOD_NOREPEAT, VK_G as u32);
    }
}
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    refresh()
}
pub unsafe fn listen(owner: HWND) -> HWINEVENTHOOK {
    OWNER.store(owner, Ordering::Relaxed);
    let hook = SetWinEventHook(
        EVENT_SYSTEM_FOREGROUND,
        EVENT_SYSTEM_FOREGROUND,
        null_mut(),
        Some(changed),
        0,
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    if !hook.is_null() {
        refresh()
    }
    hook
}
pub unsafe fn stop(h: HWINEVENTHOOK) {
    let owner = OWNER.swap(null_mut(), Ordering::Relaxed);
    UnregisterHotKey(owner, GROUP as i32);
    if !h.is_null() {
        UnhookWinEvent(h);
    }
}
