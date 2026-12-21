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
            Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_SYSICONINDEX},
            WindowsAndMessaging::*,
        },
    },
};

pub const HEADER: i32 = 40;
const PAD: i32 = 8;
impl Group {
    pub fn offset(&self) -> (i32, i32) {
        if self.vertical {
            (HEADER, 0)
        } else {
            (0, HEADER)
        }
    }
    pub fn visible_size(&self) -> (i32, i32) {
        match (self.collapsed, self.vertical) {
            (true, true) => (HEADER, self.h),
            (true, false) => (self.w, HEADER),
            _ => (self.w, self.h),
        }
    }
    pub fn on_header(&self, x: i32, y: i32) -> bool {
        if self.vertical {
            x < HEADER
        } else {
            y < HEADER
        }
    }
}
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
        let width = (g.w - g.offset().0 - 2 * PAD).max(1);
        let cols = (width / (size + 52).max(84)).max(1);
        let height = size + 38;
        Self {
            cols,
            width: width / cols,
            height,
            size,
            rows: ((g.h - g.offset().1 - 2 * PAD) / height).max(1),
        }
    }
}

pub fn max_scroll(g: &Group) -> i32 {
    let grid = Grid::new(g);
    ((g.items.len() as i32 + grid.cols - 1) / grid.cols - grid.rows).max(0)
}

pub fn hit(g: &Group, x: i32, y: i32, scroll: i32) -> Option<usize> {
    let grid = Grid::new(g);
    let x = x - g.offset().0 - PAD;
    let y = y - g.offset().1 - PAD;
    if g.collapsed
        || x < 0
        || y < 0
        || y >= g.h - g.offset().1 - 2 * PAD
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

pub unsafe fn draw_icon(dc: HDC, path: &Path, x: i32, y: i32, size: i32) {
    if !crate::dropout::shortcut(path) && crate::thumbs::draw(dc, path, x, y, size) {
        return;
    }
    let cached = ICONS.with(|c| c.borrow().get(path).map(|i| i.0));
    let icon = cached.unwrap_or_else(|| {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut info: SHFILEINFOW = zeroed();
        let images = SHGetFileInfoW(
            name.as_ptr(),
            0,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX,
        );
        if images != 0 {
            info.hIcon =
                windows_sys::Win32::UI::Controls::ImageList_GetIcon(images as _, info.iIcon, 0);
        }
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

pub(crate) fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}
pub(crate) unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
pub(crate) unsafe fn label(dc: HDC, s: &str, mut r: RECT, color: u32, align: u32) {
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
pub(crate) unsafe fn font(size: i32, weight: i32) -> HFONT {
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
        ANTIALIASED_QUALITY as u32,
        0,
        w!("Segoe UI"),
    )
}

// Tint the wallpaper in the same surface as the icons. The desktop never
// needs a second moving cutout. The body uses 20% tint and 80% wallpaper.
fn tint(pixel: u32, bgr: u32) -> u32 {
    let rgb = ((bgr & 255) << 16) | (bgr & 0xff00) | ((bgr >> 16) & 255);
    let ch =
        |shift: u32| ((((pixel >> shift) & 255) * 4 + ((rgb >> shift) & 255) + 2) / 5) << shift;
    ch(0) | ch(8) | ch(16)
}
fn rounded(pixel: u32, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let dx = x.min(w - 1 - x);
    let dy = y.min(h - 1 - y);
    if dx >= 9 || dy >= 9 {
        return pixel | 0xff000000;
    }
    let distance = (((17 - 2 * dx).pow(2) + (17 - 2 * dy).pow(2)) as f32).sqrt();
    let alpha = ((19.0 - distance) * 127.5).clamp(0.0, 255.0) as u32;
    let ch = |shift: u32| ((((pixel >> shift) & 255) * alpha + 127) / 255) << shift;
    (alpha << 24) | ch(0) | ch(8) | ch(16)
}
pub unsafe fn paint(
    hwnd: HWND,
    g: &Group,
    light: bool,
    scroll: i32,
    selected: &[usize],
    hover: Option<usize>,
) {
    let mut ps: PAINTSTRUCT = zeroed();
    let target = BeginPaint(hwnd, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(hwnd, &mut r);
    let (width, height) = (r.right, r.bottom);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        ..zeroed()
    };
    let dc = CreateCompatibleDC(target);
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(target, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bitmap.is_null() && !dc.is_null() && width > 0 && height > 0 {
        let old = SelectObject(dc, bitmap);
        let len = width as usize * height as usize;
        FillRect(dc, &r, GetSysColorBrush(COLOR_DESKTOP));
        SetViewportOrgEx(dc, -g.x, -g.y, null_mut());
        PaintDesktop(dc);
        SetViewportOrgEx(dc, 0, 0, null_mut());
        GdiFlush();
        let (body, bar) = if light {
            (0xfcfaf8, 0xf5efe9)
        } else {
            (0x342d26, 0x57483a)
        };
        for (y, row) in std::slice::from_raw_parts_mut(bits.cast::<u32>(), len)
            .chunks_exact_mut(width as usize)
            .enumerate()
        {
            for (x, pixel) in row.iter_mut().enumerate() {
                let color = if g.on_header(x as i32, y as i32) {
                    bar
                } else {
                    body
                };
                *pixel = tint(*pixel, color);
            }
        }
        render(dc, g, light, scroll, selected, hover, r);
        GdiFlush();
        for (y, row) in std::slice::from_raw_parts_mut(bits.cast::<u32>(), len)
            .chunks_exact_mut(width as usize)
            .enumerate()
        {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = rounded(*pixel, x as i32, y as i32, width, height);
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            null_mut(),
            std::ptr::null(),
            &SIZE {
                cx: width,
                cy: height,
            },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
    }
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}
unsafe fn render(
    dc: HDC,
    g: &Group,
    light: bool,
    scroll: i32,
    selected: &[usize],
    hover: Option<usize>,
    r: RECT,
) {
    // GDI colors are BGR.
    let (fg, muted, highlight) = if light {
        (0x302318, 0x79624c, 0xffe6ce)
    } else {
        (0xfcf7f3, 0xd5bfa9, 0x654932)
    };
    let w = if g.vertical { r.bottom } else { r.right };

    SetBkMode(dc, TRANSPARENT as i32);
    let title = font(15, 600);
    let regular = font(14, 400);
    let prev = SelectObject(dc, title);
    let saved = SaveDC(dc);
    if g.vertical {
        SetGraphicsMode(dc, GM_ADVANCED);
        SetWorldTransform(
            dc,
            &XFORM {
                eM11: 0.,
                eM12: -1.,
                eM21: 1.,
                eM22: 0.,
                eDx: 0.,
                eDy: r.bottom as f32,
            },
        );
    }
    label(
        dc,
        match (g.vertical, g.collapsed) {
            (true, true) => "⌄",
            (true, false) => "⌃",
            (false, true) => "›",
            (false, false) => "⌄",
        },
        rect(7, -2, 33, HEADER - 2),
        muted,
        DT_CENTER,
    );
    label(dc, &g.name, rect(36, 0, w - 55, HEADER), fg, DT_LEFT);
    SelectObject(dc, regular);
    label(
        dc,
        &g.items.len().to_string(),
        rect(w - 54, 0, w - 16, HEADER),
        muted,
        DT_RIGHT,
    );
    RestoreDC(dc, saved);
    SelectObject(dc, regular);
    let w = r.right;
    let (ox, oy) = g.offset();
    if !g.collapsed {
        let grid = Grid::new(g);
        let max = max_scroll(g);
        let scroll = scroll.clamp(0, max);
        if g.items.is_empty() {
            label(
                dc,
                "Перетащите сюда файлы или ярлыки",
                rect(ox + 8, oy, w - 8, r.bottom),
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
            let x = ox + PAD + i as i32 % grid.cols * grid.width;
            let y = oy + PAD + i as i32 / grid.cols * grid.height;
            if hover == Some(first + i) {
                fill(
                    dc,
                    rect(x + 2, y + 2, x + grid.width - 2, y + grid.height - 2),
                    if light { 0xffd5a5 } else { 0x975528 },
                );
            } else if selected.contains(&(first + i)) {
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
            let track = r.bottom - oy - 16;
            let thumb = (track * grid.rows / (max + grid.rows)).max(12);
            let y = oy + 8 + (track - thumb) * scroll / max;
            fill(dc, rect(w - 6, y, w - 3, y + thumb), muted);
        }
    }

    SelectObject(dc, prev);
    DeleteObject(title);
    DeleteObject(regular);
}

// One click-through surface per active drag. It never accepts a drop.
pub struct DragImage {
    hw: HWND,
    size: i32,
}
impl Drop for DragImage {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hw);
        }
    }
}
impl DragImage {
    pub unsafe fn new(path: &Path, size: i32) -> Option<Self> {
        let hw = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            size,
            size,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        if hw.is_null() {
            return None;
        }
        let surface = Self { hw, size };
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..zeroed()
        };
        let mut bits = null_mut();
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bitmap);
        let len = (size * size) as usize;
        let r = rect(0, 0, size, size);
        fill(dc, r, 0);
        draw_icon(dc, path, 0, 0, size);
        GdiFlush();
        let black = std::slice::from_raw_parts(bits.cast::<u32>(), len).to_vec();
        fill(dc, r, 0xffffff);
        draw_icon(dc, path, 0, 0, size);
        GdiFlush();
        for (light, dark) in std::slice::from_raw_parts_mut(bits.cast::<u32>(), len)
            .iter_mut()
            .zip(black)
        {
            let alpha = 255 - (*light & 255).saturating_sub(dark & 255);
            *light = (alpha << 24) | (dark & 0xffffff);
        }
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 212,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            hw,
            null_mut(),
            std::ptr::null(),
            &SIZE { cx: size, cy: size },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        (ok != 0).then_some(surface)
    }
    pub unsafe fn follow(&self, x: i32, y: i32) {
        SetWindowPos(
            self.hw,
            HWND_TOP,
            x - self.size / 2,
            y - self.size / 2,
            self.size,
            self.size,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOSIZE,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_only_opacity() {
        assert_eq!(tint(0, 0xff), 0x330000);
        assert_eq!(tint(0xffffff, 0), 0xcccccc);
    }
    #[test]
    fn edges_are_premultiplied() {
        assert_eq!(rounded(0xffffff, 0, 0, 400, 300), 0);
        assert_eq!(rounded(0x112233, 9, 0, 400, 300), 0xff112233);
        for x in 0..10 {
            let p = rounded(0xffffff, x, 3, 400, 300);
            assert_eq!(p & 255, p >> 24);
        }
    }
    #[test]
    fn side_header_keeps_row_order() {
        let mut g = Group {
            vertical: true,
            items: vec![PathBuf::new(); 5],
            ..Group::default()
        };
        assert!(g.on_header(20, 120));
        assert_eq!(hit(&g, 20, 120, 0), None);
        assert_eq!(hit(&g, 80, 30, 0), Some(0));
        assert_eq!(hit(&g, 190, 30, 0), Some(1));
        g.collapsed = true;
        assert_eq!(g.visible_size(), (HEADER, g.h));
        assert_eq!(hit(&g, 80, 30, 0), None);
    }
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
