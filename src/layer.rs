//! A wallpaper-only layer below groups. Explorer retains its files and layout.
use crate::{desktop, model::State};
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
    sync::atomic::{AtomicPtr, Ordering},
};
use windows::{
    core::{Interface, VARIANT},
    Win32::{
        Foundation::HWND as Window,
        UI::Accessibility::{AccessibleObjectFromWindow, IAccessible},
    },
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Accessibility::*, Shell::*, WindowsAndMessaging::*},
    },
};

static OWNER: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());
pub const REFRESH: u32 = WM_APP + 9;
pub const TIMER: usize = 74;
pub const CLEAR_TIMER: usize = 80;
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    event: u32,
    hw: HWND,
    obj: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_CAPTURESTART || event == EVENT_SYSTEM_CAPTUREEND {
        if hw == list() {
            let owner = OWNER.load(Ordering::Relaxed);
            if !owner.is_null() {
                let p = crate::cursor();
                let coords = ((p.y as u16 as usize) << 16) | (p.x as u16 as usize);
                PostMessageW(owner, BOX_EVENT, event as _, coords as isize);
            }
        }
        return;
    }
    if obj == OBJID_CLIENT && hw == list() {
        let owner = OWNER.load(Ordering::Relaxed);
        if !owner.is_null() {
            if matches!(
                event,
                EVENT_OBJECT_SELECTION | EVENT_OBJECT_SELECTIONADD | EVENT_OBJECT_SELECTIONWITHIN
            ) {
                SetTimer(owner, CLEAR_TIMER, 35, None);
            } else {
                PostMessageW(owner, REFRESH, 0, 0);
            }
        }
    }
}
pub unsafe fn list() -> HWND {
    let host = desktop::icon_host();
    if host.is_null() {
        return null_mut();
    }
    let view = FindWindowExW(host, null_mut(), w!("SHELLDLL_DefView"), null());
    if view.is_null() {
        return null_mut();
    }
    FindWindowExW(view, null_mut(), w!("SysListView32"), null())
}
type Link = (PathBuf, RECT);
thread_local! {static LINKS:std::cell::RefCell<Vec<Link>>=const{std::cell::RefCell::new(Vec::new())};}
unsafe fn icons(state: &State, links: &mut Vec<Link>) -> Vec<RECT> {
    let mut names = std::collections::HashMap::new();
    let mut stems = std::collections::HashMap::new();
    for id in [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY] {
        let mut buf = [0; 260];
        if SHGetFolderPathW(null_mut(), id as _, null_mut(), 0, buf.as_mut_ptr()) != 0 {
            continue;
        }
        let dir = PathBuf::from(String::from_utf16_lossy(
            &buf[..buf.iter().position(|v| *v == 0).unwrap_or(260)],
        ));
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(name) = p.file_name() {
                names.insert(name.to_string_lossy().to_lowercase(), p.clone());
            }
            if let Some(stem) = p.file_stem() {
                stems
                    .entry(stem.to_string_lossy().to_lowercase())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(p));
            }
        }
    }
    // Prefer exact names, especially when an MP3 and MP4 share a stem.
    for (name, path) in stems {
        if let Some(path) = path {
            names.entry(name).or_insert(path);
        }
    }
    let mut out = vec![];
    let hw = list();
    if names.is_empty() || hw.is_null() {
        return out;
    }
    let mut ptr = null_mut();
    if AccessibleObjectFromWindow(Window(hw), OBJID_CLIENT as u32, &IAccessible::IID, &mut ptr)
        .is_err()
        || ptr.is_null()
    {
        return out;
    }
    let acc = IAccessible::from_raw(ptr);
    let mut found = Vec::new();
    for i in 1..=acc.accChildCount().unwrap_or(0) {
        let child = VARIANT::from(i);
        let Ok(s) = acc.get_accName(&child) else {
            continue;
        };
        let name = s.to_string().to_lowercase();
        if !names.contains_key(&name) {
            continue;
        }
        let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
        if acc
            .accLocation(&mut x, &mut y, &mut width, &mut height, &child)
            .is_ok()
            && (1..=512).contains(&width)
            && (1..=512).contains(&height)
        {
            found.push((
                name,
                RECT {
                    left: x,
                    top: y - 2,
                    right: x + width,
                    bottom: y + height + 3,
                },
            ));
        }
    }
    for (name, r) in &found {
        if found.iter().filter(|(n, _)| n == name).count() == 1 {
            let path = &names[name];
            if state.groups.iter().any(|g| g.items.contains(path)) {
                // Explorer can extend the selection label below its accessible bounds.
                let mut mask = *r;
                mask.bottom += 18;
                out.push(mask);
            } else if crate::dropout::shortcut(path) {
                links.push((path.clone(), *r));
            }
        }
    }
    out
}
// Click-through surface below the group backdrops. Only repaint the corner
// occupied by the Shell overlay, leaving the actual ListView as input target.
unsafe fn icon_size() -> i32 {
    use windows_sys::Win32::System::Registry::*;
    let mut size = 32u32;
    let mut bytes = 4;
    let status = RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\Shell\\Bags\\1\\Desktop"),
        w!("IconSize"),
        RRF_RT_REG_DWORD,
        null_mut(),
        (&mut size as *mut u32).cast(),
        &mut bytes,
    );
    if status == 0 {
        size.clamp(16, 256) as i32
    } else {
        32
    }
}
fn origin(r: &RECT, size: i32) -> (i32, i32) {
    ((r.left + r.right - size) / 2, r.top + 4)
}
unsafe fn corners(hw: HWND, links: Vec<Link>) {
    if hw.is_null() {
        return;
    }
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let size = icon_size();
    let badge = (size / 2).max(12);
    let region = CreateRectRgn(0, 0, 0, 0);
    for (_, r) in &links {
        let (a, b) = origin(r, size);
        let clip = CreateRectRgn(a - x, b + size - badge - y, a + badge - x, b + size - y);
        CombineRgn(region, region, clip, RGN_OR);
        DeleteObject(clip);
    }
    LINKS.with(|l| *l.borrow_mut() = links);
    SetWindowPos(
        hw,
        null_mut(),
        x,
        y,
        GetSystemMetrics(SM_CXVIRTUALSCREEN),
        GetSystemMetrics(SM_CYVIRTUALSCREEN),
        SWP_NOACTIVATE | SWP_NOZORDER,
    );
    if SetWindowRgn(hw, region, 1) == 0 {
        DeleteObject(region);
        ShowWindow(hw, SW_HIDE);
        return;
    }
    if IsWindowVisible(hw) == 0 {
        ShowWindow(hw, SW_SHOWNOACTIVATE);
    }
    InvalidateRect(hw, null(), 0);
}
unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if msg == WM_PAINT {
        let mut ps = std::mem::zeroed();
        let dc = BeginPaint(hw, &mut ps);
        FillRect(dc, &ps.rcPaint, GetSysColorBrush(COLOR_DESKTOP));
        PaintDesktop(dc);
        if GetWindowLongPtrW(hw, GWLP_USERDATA) == 1 {
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let size = icon_size();
            LINKS.with(|l| {
                for (path, r) in l.borrow().iter() {
                    let (a, b) = origin(r, size);
                    crate::ui::draw_icon(dc, path, a - x, b - y, size);
                }
            });
        }
        paint_box(dc);
        EndPaint(hw, &ps);
        return 0;
    }
    DefWindowProcW(hw, msg, wp, lp)
}
pub struct Layer {
    corners: HWND,
    hw: HWND,
    rects: Vec<RECT>,
    hooks: Vec<HWINEVENTHOOK>,
}
impl Layer {
    pub unsafe fn new(owner: HWND) -> Self {
        OWNER.store(owner, Ordering::Relaxed);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: w!("QuickDesktop.Wallpaper"),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let hw = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class.lpszClassName,
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        let corners = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class.lpszClassName,
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null_mut(),
        );
        SetLayeredWindowAttributes(hw, 0, 255, LWA_ALPHA);
        SetWindowLongPtrW(corners, GWLP_USERDATA, 1);
        SetLayeredWindowAttributes(corners, 0, 255, LWA_ALPHA);
        let mut layer = Self {
            corners,
            hw,
            rects: vec![],
            hooks: vec![],
        };
        layer.watch();
        layer
    }
    pub unsafe fn watch(&mut self) {
        for h in self.hooks.drain(..) {
            UnhookWinEvent(h);
        }
        let mut pid = 0;
        let hw = list();
        if hw.is_null() {
            return;
        }
        GetWindowThreadProcessId(hw, &mut pid);
        for event in [
            EVENT_OBJECT_SELECTION,
            EVENT_OBJECT_SELECTIONADD,
            EVENT_OBJECT_SELECTIONWITHIN,
            EVENT_SYSTEM_CAPTURESTART,
            EVENT_SYSTEM_CAPTUREEND,
            EVENT_OBJECT_REORDER,
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_DESTROY,
        ] {
            self.hooks.push(SetWinEventHook(
                event,
                event,
                null_mut(),
                Some(changed),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ));
        }
    }
    pub unsafe fn refresh(&mut self, state: &State, hidden: bool) {
        let mut links = vec![];
        self.rects = icons(state, &mut links);
        corners(self.corners, links);
        self.layout(state, hidden);
        self.lower()
    }
    pub fn is_backdrop(&self, hw: HWND) -> bool {
        !hw.is_null() && self.hw == hw
    }
    pub unsafe fn selection(&self, owner: HWND, msg: u32, wp: usize, lp: isize) {
        let now = crate::cursor();
        if msg == BOX_EVENT && wp == EVENT_SYSTEM_CAPTURESTART as usize {
            let start = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            BOX.with(|b| b.set(Some((start, start))));
            SetTimer(owner, BOX_TIMER, 16, None);
            return;
        }
        let end = msg == BOX_EVENT
            || windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(1) >= 0;
        if end {
            KillTimer(owner, BOX_TIMER);
            if BOX.with(|b| b.get().is_some()) {
                SetTimer(owner, CLEAR_TIMER, 35, None);
            }
        }
        let redraw = BOX.with(|b| {
            let Some((start, last)) = b.get() else {
                return false;
            };
            if end {
                b.set(None);
                return true;
            }
            if last.x == now.x && last.y == now.y {
                return false;
            }
            b.set(Some((start, now)));
            true
        });
        if redraw {
            for h in [self.hw, self.corners] {
                if !h.is_null() && IsWindowVisible(h) != 0 {
                    InvalidateRect(h, null(), 0);
                }
            }
        }
    }
    pub unsafe fn lower(&self) {
        if !self.hw.is_null() {
            desktop::maintain(self.hw)
        }
        if !self.corners.is_null() {
            desktop::maintain(self.corners)
        }
    }
    pub unsafe fn layout(&self, state: &State, hidden: bool) {
        if self.hw.is_null() {
            return;
        }
        if hidden || state.groups.is_empty() || self.rects.is_empty() {
            ShowWindow(self.hw, SW_HIDE);
            return;
        }
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let region = CreateRectRgn(0, 0, 0, 0);
        let add = |r: HRGN| {
            CombineRgn(region, region, r, RGN_OR);
            DeleteObject(r);
        };
        for r in &self.rects {
            add(CreateRectRgn(
                r.left - x,
                r.top - y,
                r.right - x,
                r.bottom - y,
            ));
        }
        for g in &state.groups {
            let (w, h) = g.visible_size();
            let clip =
                CreateRoundRectRgn(g.x - x, g.y - y, g.x - x + w + 1, g.y - y + h + 1, 18, 18);
            CombineRgn(region, region, clip, RGN_DIFF);
            DeleteObject(clip);
        }
        SetWindowPos(
            self.hw,
            null_mut(),
            x,
            y,
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        if SetWindowRgn(self.hw, region, 1) == 0 {
            DeleteObject(region);
            ShowWindow(self.hw, SW_HIDE);
            return;
        }
        if IsWindowVisible(self.hw) == 0 {
            ShowWindow(self.hw, SW_SHOWNOACTIVATE);
            self.lower();
        }
        InvalidateRect(self.hw, null(), 0);
    }
}
pub const BOX_EVENT: u32 = WM_APP + 37;
pub const BOX_TIMER: usize = 79;
thread_local! {static BOX:std::cell::Cell<Option<(POINT,POINT)>>=const{std::cell::Cell::new(None)};}
unsafe fn paint_box(dc: HDC) {
    let Some((a, b)) = BOX.with(|v| v.get()) else {
        return;
    };
    if (a.x - b.x).abs() < 3 || (a.y - b.y).abs() < 3 {
        return;
    }
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let r = RECT {
        left: a.x.min(b.x) - x,
        top: a.y.min(b.y) - y,
        right: a.x.max(b.x) - x,
        bottom: a.y.max(b.y) - y,
    };
    let color = GetSysColor(COLOR_HIGHLIGHT);
    let pixel = CreateCompatibleBitmap(dc, 1, 1);
    let mem = CreateCompatibleDC(dc);
    let prev = SelectObject(mem, pixel);
    // Explorer uses a slightly different fill and outline for the default blue selection.
    let fill = if color == 0xd47800 { 0xe07000 } else { color };
    SetPixel(mem, 0, 0, fill);
    AlphaBlend(
        dc,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        mem,
        0,
        0,
        1,
        1,
        BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 64,
            AlphaFormat: 0,
        },
    );
    FrameRect(dc, &r, GetSysColorBrush(COLOR_HIGHLIGHT));
    SelectObject(mem, prev);
    DeleteDC(mem);
    DeleteObject(pixel);
}
