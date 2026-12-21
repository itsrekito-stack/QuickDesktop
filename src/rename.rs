use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::HWND, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
};

const FIELD: i32 = 100;
type Name = [u16; 129];

unsafe extern "system" fn dialog(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(h, GWLP_USERDATA, lp);
            SetDlgItemTextW(h, FIELD, lp as *const u16);
            SendDlgItemMessageW(h, FIELD, 0x00c5, 128, 0); // EM_SETLIMITTEXT
            SendDlgItemMessageW(h, FIELD, 0x00b1, 0, -1); // EM_SETSEL
        }
        WM_COMMAND if wp as u16 == IDOK as u16 => {
            let buf = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut u16;
            let n = GetDlgItemTextW(h, FIELD, buf, 129);
            if n > 0 {
                EndDialog(h, n as isize);
            }
        }
        WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || wp as u16 == IDCANCEL as u16 => {
            EndDialog(h, 0);
        }
        _ => return 0,
    }
    1
}

pub unsafe fn ask(title: &str, old: &str) -> Option<String> {
    // Standard DLGTEMPLATE, followed by three DWORD-aligned DLGITEMTEMPLATEs.
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_CENTER) as u32;
    let mut t = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        3,
        0,
        0,
        200,
        57,
        0,
        0,
    ];
    t.extend(title.encode_utf16());
    t.push(0);
    t.push(10);
    t.extend("Segoe UI\0".encode_utf16());
    for (id, class, extra, x, y, width, label) in [
        (
            FIELD,
            0x81,
            WS_BORDER | ES_AUTOHSCROLL as u32,
            8,
            8,
            184,
            "",
        ),
        (IDOK, 0x80, BS_DEFPUSHBUTTON as u32, 86, 33, 50, "OK"),
        (IDCANCEL, 0x80, 0, 142, 33, 50, "Отмена"),
    ] {
        if t.len() & 1 != 0 {
            t.push(0);
        }
        let s = WS_CHILD | WS_VISIBLE | WS_TABSTOP | extra;
        t.extend([
            s as u16,
            (s >> 16) as u16,
            0,
            0,
            x,
            y,
            width,
            16,
            id as u16,
            0xffff,
            class,
        ]);
        t.extend(label.encode_utf16());
        t.extend([0, 0]);
    }
    t.push(0);
    let aligned: Vec<u32> = t
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| p[0] as u32 | ((p[1] as u32) << 16))
        .collect();
    let mut name: Name = [0; 129];
    for (dest, c) in name[..128].iter_mut().zip(old.encode_utf16()) {
        *dest = c;
    }
    let n = DialogBoxIndirectParamW(
        GetModuleHandleW(null_mut()),
        aligned.as_ptr().cast(),
        null_mut(),
        Some(dialog),
        name.as_mut_ptr() as isize,
    );
    if n <= 0 {
        return None;
    }
    let value = String::from_utf16_lossy(&name[..n as usize])
        .trim()
        .to_owned();
    (!value.is_empty()).then_some(value)
}
