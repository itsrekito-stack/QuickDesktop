use std::{mem, ptr};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
            NOTIFYICONDATAW,
        },
        WindowsAndMessaging::{CreateIcon, DestroyIcon, HICON, WM_APP},
    },
};

unsafe fn grid_icon() -> HICON {
    let mut mask = [0xffu8; 128];
    let mut pixels = [0u32; 1024];
    for y in 0..32 {
        for x in 0..32 {
            if (2..15).contains(&(x % 16)) && (2..15).contains(&(y % 16)) {
                let i = (31 - y) * 32 + x;
                mask[i / 8] &= !(0x80 >> (x % 8));
                pixels[i] = if x < 16 && y < 16 {
                    0xff9adfff
                } else {
                    0xff398bfa
                };
            }
        }
    }
    CreateIcon(
        GetModuleHandleW(ptr::null()),
        32,
        32,
        1,
        32,
        mask.as_ptr(),
        pixels.as_ptr().cast(),
    )
}

// Legacy callbacks carry the mouse message directly in lParam.
pub unsafe fn set(hwnd: HWND, show: bool) {
    let mut data = NOTIFYICONDATAW {
        cbSize: mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..mem::zeroed()
    };
    if !show {
        Shell_NotifyIconW(NIM_DELETE, &data);
        return;
    }
    data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    data.uCallbackMessage = WM_APP + 1;
    data.hIcon = grid_icon();
    for (i, c) in "QuickDesktop".encode_utf16().enumerate() {
        data.szTip[i] = c;
    }
    if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
    if !data.hIcon.is_null() {
        DestroyIcon(data.hIcon);
    }
}
