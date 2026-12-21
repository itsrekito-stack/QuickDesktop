use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::DRAWITEMSTRUCT, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const FIELD: i32 = 100;
type Name = [u16; 129];

struct Info {
    name: Name,
    title: String,
    light: bool,
}
unsafe fn rounded(dc: HDC, r: RECT, color: u32, radius: i32) {
    let brush = CreateSolidBrush(color);
    if radius == 0 {
        FillRect(dc, &r, brush);
        DeleteObject(brush);
        return;
    }
    let old = SelectObject(dc, brush);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(dc, pen);
    SelectObject(dc, old);
    DeleteObject(brush);
}
unsafe fn text(dc: HDC, s: &str, mut r: RECT, px: i32, color: u32, center: bool) {
    let font = CreateFontW(
        -px,
        0,
        0,
        0,
        if px > 17 { 600 } else { 500 },
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        0,
        0,
        CLEARTYPE_QUALITY as _,
        0,
        windows_sys::core::w!("Segoe UI"),
    );
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        crate::wide(s).as_ptr(),
        -1,
        &mut r,
        DT_VCENTER | DT_SINGLELINE | if center { DT_CENTER } else { DT_LEFT },
    );
    SelectObject(dc, old);
    DeleteObject(font);
}
unsafe extern "system" fn dialog(h: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, lp);
        let info = &*(lp as *const Info);
        SetDlgItemTextW(h, FIELD, info.name.as_ptr());
        SendDlgItemMessageW(h, FIELD, 0xc5, 128, 0);
        SendDlgItemMessageW(h, FIELD, 0xb1, 0, -1);
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        SetWindowRgn(
            h,
            CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, 22, 22),
            1,
        );
        SetForegroundWindow(h);
        SetFocus(GetDlgItem(h, FIELD));
        return 0;
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Info;
    if ptr.is_null() {
        return 0;
    }
    let light = (*ptr).light;
    let (bg, fg, field, secondary, accent) = if light {
        (0xfaf8f6, 0x231e19, 0xffffff, 0xeae5e0, 0xc9601a)
    } else {
        (0x282420, 0xfffbf7, 0x39332e, 0x453f39, 0xffbc76)
    };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r = std::mem::zeroed();
            GetClientRect(h, &mut r);
            rounded(dc, r, bg, 0);
            let mut input = std::mem::zeroed();
            GetWindowRect(GetDlgItem(h, FIELD), &mut input);
            MapWindowPoints(null_mut(), h, (&mut input as *mut RECT).cast(), 2);
            let margin = input.left - 12;
            text(
                dc,
                &(*ptr).title,
                RECT {
                    left: margin,
                    top: 4,
                    right: r.right - margin,
                    bottom: input.top - 10,
                },
                21,
                fg,
                false,
            );
            InflateRect(&mut input, 12, 10);
            rounded(dc, input, field, 12);
            rounded(
                dc,
                RECT {
                    left: input.left + 4,
                    right: input.right - 4,
                    top: input.bottom - 2,
                    bottom: input.bottom + 1,
                },
                accent,
                3,
            );
            EndPaint(h, &ps);
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, fg);
            SetBkColor(dc, field);
            SetDCBrushColor(dc, field);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DRAWITEM => {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            let primary = d.CtlID == IDOK as u32;
            rounded(d.hDC, d.rcItem, bg, 0);
            let mut r = d.rcItem;
            if d.itemState & 1 != 0 {
                InflateRect(&mut r, -2, -2);
            }
            rounded(d.hDC, r, if primary { accent } else { secondary }, 12);
            let mut buf = [0u16; 64];
            let n = GetWindowTextW(d.hwndItem, buf.as_mut_ptr(), 64);
            text(
                d.hDC,
                &String::from_utf16_lossy(&buf[..n as usize]),
                r,
                15,
                if primary {
                    if light {
                        0xffffff
                    } else {
                        0x281a0b
                    }
                } else {
                    fg
                },
                true,
            );
            if d.itemState & 16 != 0 {
                InflateRect(&mut r, -4, -4);
                DrawFocusRect(d.hDC, &r);
            }
        }
        WM_LBUTTONDOWN => {
            ReleaseCapture();
            SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as _, 0);
        }
        WM_COMMAND if wp as u16 == IDOK as u16 => {
            let mut name = [0u16; 129];
            let n = GetDlgItemTextW(h, FIELD, name.as_mut_ptr(), 129);
            if !String::from_utf16_lossy(&name[..n as usize])
                .trim()
                .is_empty()
            {
                (*ptr).name = name;
                EndDialog(h, n as isize);
            } else {
                SetFocus(GetDlgItem(h, FIELD));
            }
        }
        WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || wp as u16 == IDCANCEL as u16 => {
            EndDialog(h, 0);
        }
        _ => return 0,
    }
    1
}
pub unsafe fn ask(title: &str, old: &str, light: bool) -> Option<String> {
    let style = WS_POPUP | (DS_SETFONT | DS_CENTER) as u32;
    let mut t = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        3,
        0,
        0,
        230,
        98,
        0,
        0,
    ];
    t.extend(title.encode_utf16());
    t.push(0);
    t.push(10);
    t.extend("Segoe UI\0".encode_utf16());
    for (id, class, extra, x, y, width, height, label) in [
        (FIELD, 0x81, ES_AUTOHSCROLL as u32, 19, 34, 192, 12, ""),
        (
            IDOK,
            0x80,
            BS_OWNERDRAW as u32,
            151,
            64,
            67,
            22,
            if !title.starts_with("Переименовать") {
                "Создать"
            } else {
                "Сохранить"
            },
        ),
        (
            IDCANCEL,
            0x80,
            BS_OWNERDRAW as u32,
            82,
            64,
            63,
            22,
            "Отмена",
        ),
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
            height,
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
    let mut info = Info {
        name,
        title: title.to_owned(),
        light,
    };
    let n = DialogBoxIndirectParamW(
        GetModuleHandleW(null_mut()),
        aligned.as_ptr().cast(),
        null_mut(),
        Some(dialog),
        (&mut info as *mut Info) as isize,
    );
    if n <= 0 {
        return None;
    }
    let value = String::from_utf16_lossy(&info.name[..n as usize])
        .trim()
        .to_owned();
    (!value.is_empty()).then_some(value)
}
