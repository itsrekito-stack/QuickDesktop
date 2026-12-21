use crate::model::Group;
use std::{
    cell::RefCell,
    collections::HashMap,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{
            Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON},
            WindowsAndMessaging::*,
        },
    },
};

pub const HEADER: i32 = 40;
const PAD: i32 = 8;
struct Grid {
    cols: i32,
    width: i32,
    height: i32,
    size: i32,
    rows: i32,
}
impl Grid {
    fn new(g: &Group) -> Self {
        let size = g.size.clamp(16, 96);
        let width = (g.w - 2 * PAD).max(1);
        let cols = (width / (size + 52).max(84)).max(1);
        let height = size + 38;
        Self {
            cols,
            width: width / cols,
            height,
            size,
            rows: ((g.h - HEADER - 2 * PAD) / height).max(1),
        }
    }
}

pub fn max_scroll(g: &Group) -> i32 {
    let grid = Grid::new(g);
    ((g.items.len() as i32 + grid.cols - 1) / grid.cols - grid.rows).max(0)
}

pub fn hit(g: &Group, x: i32, y: i32, scroll: i32) -> Option<usize> {
    let grid = Grid::new(g);
    let x = x - PAD;
    let y = y - HEADER - PAD;
    if g.collapsed
        || x < 0
        || y < 0
        || y >= g.h - HEADER - 2 * PAD
        || x >= grid.width * grid.cols
        || y / grid.height >= grid.rows
    {
        return None;
    }
    let i =
        ((scroll.clamp(0, max_scroll(g)) + y / grid.height) * grid.cols + x / grid.width) as usize;
    (i < g.items.len()).then_some(i)
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                DestroyIcon(self.0);
            }
        }
    }
}
thread_local! {static ICONS:RefCell<HashMap<PathBuf,Icon>>=RefCell::new(HashMap::new());}

unsafe fn draw_icon(dc: HDC, path: &Path, x: i32, y: i32, size: i32) {
    let cached = ICONS.with(|c| c.borrow().get(path).map(|i| i.0));
    let icon = cached.unwrap_or_else(|| {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut info: SHFILEINFOW = zeroed();
        SHGetFileInfoW(
            name.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON,
        );
        ICONS.with(|c| {
            let mut cache = c.borrow_mut();
            if cache.len() >= 512 {
                cache.clear();
            }
            cache.insert(path.to_owned(), Icon(info.hIcon));
        });
        info.hIcon
    });
    let handle = if icon.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        icon
    };
    DrawIconEx(dc, x, y, handle, size, size, 0, null_mut(), DI_NORMAL);
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
unsafe fn label(dc: HDC, s: &str, mut r: RECT, color: u32, align: u32) {
    let text: Vec<u16> = s.encode_utf16().collect();
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        text.as_ptr(),
        text.len() as i32,
        &mut r,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
    );
}
unsafe fn font(size: i32, weight: i32) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        w!("Segoe UI"),
    )
}

pub unsafe fn paint(hwnd: HWND, g: &Group, light: bool, scroll: i32, selected: &[usize]) {
    let mut ps: PAINTSTRUCT = zeroed();
    let target = BeginPaint(hwnd, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(hwnd, &mut r);
    let (width, height) = (r.right, r.bottom);
    let dc = CreateCompatibleDC(target);
    let bitmap = CreateCompatibleBitmap(target, width, height);
    if !bitmap.is_null() && !dc.is_null() {
        let old = SelectObject(dc, bitmap);
        render(dc, g, light, scroll, selected, r);
        BitBlt(target, 0, 0, width, height, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
    }
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

unsafe fn render(dc: HDC, g: &Group, light: bool, scroll: i32, selected: &[usize], r: RECT) {
    // GDI colors are BGR.
    let (body, bar, fg, muted, highlight, edge) = if light {
        (0xfcfaf8, 0xf5efe9, 0x302318, 0x79624c, 0xffe6ce, 0xe4d9ce)
    } else {
        (0x241e1a, 0x302923, 0xfcf7f3, 0xd5bfa9, 0x654932, 0x493e35)
    };
    let w = r.right;
    fill(dc, r, body);
    fill(dc, rect(0, 0, w, HEADER), bar);
    SetBkMode(dc, TRANSPARENT as i32);
    let title = font(16, 600);
    let regular = font(13, 400);
    let prev = SelectObject(dc, title);
    label(
        dc,
        if g.collapsed { "›" } else { "⌄" },
        rect(4, -2, 32, HEADER - 2),
        muted,
        DT_CENTER,
    );
    label(dc, &g.name, rect(34, 0, w - 55, HEADER), fg, DT_LEFT);
    SelectObject(dc, regular);
    label(
        dc,
        &g.items.len().to_string(),
        rect(w - 54, 0, w - 16, HEADER),
        muted,
        DT_RIGHT,
    );
    if !g.collapsed {
        let grid = Grid::new(g);
        let max = max_scroll(g);
        let scroll = scroll.clamp(0, max);
        if g.items.is_empty() {
            label(
                dc,
                "Drop files or shortcuts here",
                rect(8, HEADER, w - 8, r.bottom),
                muted,
                DT_CENTER,
            );
        }
        let first = (scroll * grid.cols) as usize;
        for (i, path) in g
            .items
            .iter()
            .skip(first)
            .take((grid.rows * grid.cols) as usize)
            .enumerate()
        {
            let x = PAD + i as i32 % grid.cols * grid.width;
            let y = HEADER + PAD + i as i32 / grid.cols * grid.height;
            if selected.contains(&(first + i)) {
                fill(
                    dc,
                    rect(x + 2, y + 2, x + grid.width - 2, y + grid.height - 2),
                    highlight,
                );
            }
            draw_icon(dc, path, x + (grid.width - grid.size) / 2, y + 7, grid.size);
            let name = if path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url")
            }) {
                path.file_stem()
            } else {
                path.file_name()
            };
            label(
                dc,
                &name.unwrap_or(path.as_os_str()).to_string_lossy(),
                rect(
                    x + 4,
                    y + grid.size + 8,
                    x + grid.width - 4,
                    y + grid.height - 4,
                ),
                fg,
                DT_CENTER,
            );
        }
        if max > 0 {
            let track = r.bottom - HEADER - 16;
            let thumb = (track * grid.rows / (max + grid.rows)).max(12);
            let y = HEADER + 8 + (track - thumb) * scroll / max;
            fill(dc, rect(w - 6, y, w - 3, y + thumb), muted);
        }
    }
    let brush = CreateSolidBrush(edge);
    FrameRect(dc, &r, brush);
    DeleteObject(brush);
    SelectObject(dc, prev);
    DeleteObject(title);
    DeleteObject(regular);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_hit_and_scroll() {
        let mut g = Group {
            w: 200,
            h: 196,
            size: 32,
            items: vec![PathBuf::new(); 5],
            ..Group::default()
        };
        assert_eq!(max_scroll(&g), 1);
        assert_eq!(hit(&g, 20, 20, 0), None);
        assert_eq!(hit(&g, 20, 60, 1), Some(2));
        assert_eq!(hit(&g, 120, 130, 1), None);
        g.collapsed = true;
        assert_eq!(hit(&g, 20, 60, 1), None);
    }
}
