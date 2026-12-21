//! A wallpaper-only layer below groups. Explorer retains its files and layout.
use crate::{desktop, model::State, ui::HEADER};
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
unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    hw: HWND,
    obj: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if obj == OBJID_CLIENT && hw == list() {
        let owner = OWNER.load(Ordering::Relaxed);
        if !owner.is_null() {
            PostMessageW(owner, REFRESH, 0, 0);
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
unsafe fn icons(state: &State) -> Vec<RECT> {
    let mut names = Vec::new();
    for id in [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY] {
        let mut buf = [0; 260];
        if SHGetFolderPathW(null_mut(), id as _, null_mut(), 0, buf.as_mut_ptr()) != 0 {
            continue;
        }
        let dir = PathBuf::from(String::from_utf16_lossy(
            &buf[..buf.iter().position(|v| *v == 0).unwrap_or(260)],
        ));
        for p in state.groups.iter().flat_map(|g| &g.items) {
            if p.parent() != Some(dir.as_path()) || !p.is_file() {
                continue;
            }
            if !p
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("lnk") || s.eq_ignore_ascii_case("url"))
            {
                continue;
            }
            for s in [p.file_stem(), p.file_name()].into_iter().flatten() {
                names.push(s.to_string_lossy().to_lowercase());
            }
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
        if !names.contains(&name) {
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
            out.push(*r)
        }
    }
    out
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
        EndPaint(hw, &ps);
        return 0;
    }
    DefWindowProcW(hw, msg, wp, lp)
}
pub struct Layer {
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
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
        let mut layer = Self {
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
        self.rects = icons(state);
        self.layout(state, hidden);
        self.lower()
    }
    pub fn is_backdrop(&self, hw: HWND) -> bool {
        !hw.is_null() && self.hw == hw
    }
    pub unsafe fn lower(&self) {
        if !self.hw.is_null() {
            desktop::maintain(self.hw)
        }
    }
    pub unsafe fn layout(&self, state: &State, hidden: bool) {
        if self.hw.is_null() {
            return;
        }
        if hidden || state.groups.is_empty() {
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
            let h = if g.collapsed { HEADER } else { g.h };
            add(CreateRoundRectRgn(
                g.x - x,
                g.y - y,
                g.x - x + g.w + 1,
                g.y - y + h + 1,
                18,
                18,
            ));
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
