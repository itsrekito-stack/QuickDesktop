use crate::ui::{fill, font, label, rect};
use std::{
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};

pub const TIMER: usize = 76;
const WIDTH: i32 = 286;

fn entries(path: &Path) -> Vec<String> {
    let Ok(files) = path.read_dir() else {
        return vec!["Нет доступа к папке".into()];
    };
    let mut names: Vec<_> = files
        .take(32)
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().to_string_lossy().into_owned();
            (!name.eq_ignore_ascii_case("desktop.ini") && !name.eq_ignore_ascii_case("thumbs.db"))
                .then_some(name)
        })
        .take(6)
        .collect();
    if names.len() > 5 {
        names[5] = "Ещё…".into()
    }
    if names.is_empty() {
        names.push("Папка пуста".into())
    }
    names
}
pub struct Preview(HWND);
impl Drop for Preview {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Preview {
    pub unsafe fn show(dir: &Path, point: POINT, light: bool, dragging: bool) -> Option<Self> {
        let names = entries(dir);
        let height = 56 + names.len() as i32 * 24;
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return None;
        }
        let bounds = mi.rcWork;
        let x = if point.x + WIDTH + 36 < bounds.right {
            point.x + 36
        } else {
            point.x - WIDTH - 36
        };
        let y = (point.y + 12).min(bounds.bottom - height).max(bounds.top);
        let hw = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            null(),
            WS_POPUP,
            x,
            y,
            WIDTH,
            height,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        if hw.is_null() {
            return None;
        }
        let surface = Self(hw);
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, WIDTH, height);
        ReleaseDC(null_mut(), screen);
        if dc.is_null() || bitmap.is_null() {
            DeleteDC(dc);
            DeleteObject(bitmap);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let (bg, fg, accent) = if light {
            (0xfffbf7, 0x31271e, 0x994710)
        } else {
            (0x302923, 0xfaf5ef, 0xffcb8c)
        };
        fill(dc, rect(0, 0, WIDTH, height), bg);
        SetBkMode(dc, TRANSPARENT as _);
        let title = font(16, 600);
        let body = font(14, 400);
        let prev = SelectObject(dc, title);
        let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        let heading = if dragging {
            format!("Переместить в «{name}»")
        } else {
            name.into_owned()
        };
        label(dc, &heading, rect(16, 5, WIDTH - 14, 41), accent, DT_LEFT);
        SelectObject(dc, body);
        for (i, s) in names.iter().enumerate() {
            let y = 42 + i as i32 * 24;
            label(dc, s, rect(16, y, WIDTH - 14, y + 24), fg, DT_LEFT);
        }
        SelectObject(dc, prev);
        DeleteObject(body);
        DeleteObject(title);
        let ok = UpdateLayeredWindow(
            hw,
            null_mut(),
            &POINT { x, y },
            &SIZE {
                cx: WIDTH,
                cy: height,
            },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            null(),
            ULW_OPAQUE,
        );
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        if ok == 0 {
            return None;
        }
        SetWindowRgn(
            hw,
            CreateRoundRectRgn(0, 0, WIDTH + 1, height + 1, 18, 18),
            1,
        );
        ShowWindow(hw, SW_SHOWNOACTIVATE);
        Some(surface)
    }
}
