#![windows_subsystem = "windows"]
mod desktop;
mod layer;
mod model;
mod rename;
mod tray;
mod ui;
use model::{Group, State};
use std::{
    cell::RefCell,
    ffi::{OsStr, OsString},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
const CLASS: *const u16 = w!("QuickDesktop.Group");
const TRAY: u32 = WM_APP + 1;
struct View {
    hw: HWND,
    row: i32,
    sel: Vec<usize>,
}
#[derive(Clone, Copy)]
struct Drag {
    source: HWND,
    start: POINT,
    kind: u8,
    rect: [i32; 4],
    moved: bool,
}
struct App {
    layer: layer::Layer,
    state: State,
    views: Vec<View>,
    owner: HWND,
    hidden: bool,
    drag: Option<Drag>,
    restart: u32,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe fn window() -> HWND {
    CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_LAYERED,
        CLASS,
        w!("QuickDesktop"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    )
}
unsafe fn cursor() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    p
}
unsafe fn alert(s: &str) {
    MessageBoxW(
        null_mut(),
        wide(s).as_ptr(),
        w!("QuickDesktop"),
        MB_ICONWARNING,
    );
}
unsafe fn place(hw: HWND, g: &Group) {
    let h = if g.collapsed { ui::HEADER } else { g.h };
    SetWindowPos(
        hw,
        null_mut(),
        g.x,
        g.y,
        g.w,
        h,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    SetWindowRgn(hw, CreateRoundRectRgn(0, 0, g.w + 1, h + 1, 18, 18), 1);
    InvalidateRect(hw, null(), 0);
}
unsafe fn fit(g: &mut Group) {
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as _;
    if GetMonitorInfoW(
        MonitorFromPoint(POINT { x: g.x, y: g.y }, MONITOR_DEFAULTTONEAREST),
        &mut info,
    ) != 0
    {
        let r = info.rcWork;
        g.w = g.w.clamp(210, (r.right - r.left).max(210));
        g.h = g.h.clamp(160, (r.bottom - r.top).max(160));
        g.x = g.x.clamp(r.left, (r.right - g.w).max(r.left));
        g.y = g.y.clamp(
            r.top,
            (r.bottom - if g.collapsed { ui::HEADER } else { g.h }).max(r.top),
        );
    }
}
unsafe fn pick(owner: HWND) -> Option<PathBuf> {
    let mut buf = [0u16; 32768];
    let mut o: OPENFILENAMEW = std::mem::zeroed();
    o.lStructSize = std::mem::size_of_val(&o) as _;
    o.hwndOwner = owner;
    o.lpstrFile = buf.as_mut_ptr();
    o.nMaxFile = buf.len() as _;
    o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_NODEREFERENCELINKS | OFN_EXPLORER;
    if GetOpenFileNameW(&mut o) == 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|v| *v == 0)?]).into())
}
impl App {
    unsafe fn spawn(&mut self) {
        let g = &mut self.state.groups[self.views.len()];
        fit(g);
        let hw = window();
        if hw.is_null() {
            alert("Could not create group");
            PostQuitMessage(1);
            return;
        }
        self.views.push(View {
            hw,
            row: 0,
            sel: vec![],
        });
        DragAcceptFiles(hw, 1);
        place(hw, g);
        ui::paint(hw, g, self.state.light, 0, &[]);
        ShowWindow(hw, SW_SHOWNOACTIVATE);
        desktop::attach(hw);
    }
    unsafe fn sync(&mut self) {
        for (v, g) in self.views.iter_mut().zip(&self.state.groups) {
            v.row = v.row.min(ui::max_scroll(g));
            v.sel.clear();
            place(v.hw, g);
        }
        self.layer.refresh(&self.state, self.hidden);
        if let Err(e) = self.state.save() {
            alert(&format!("Layout could not be saved. {e}"))
        }
    }
    unsafe fn visible(&mut self, show: bool) {
        self.hidden = !show;
        self.layer.layout(&self.state, self.hidden);
        for v in &self.views {
            ShowWindow(v.hw, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if show {
                desktop::maintain(v.hw);
                self.layer.lower();
            }
        }
    }
    unsafe fn menu(&mut self, i: Option<usize>) {
        let m = CreatePopupMenu();
        let entry = |id: usize, label: &str, checked: bool| {
            AppendMenuW(
                m,
                if checked { MF_CHECKED } else { MF_STRING },
                id,
                wide(label).as_ptr(),
            );
        };
        if let Some(k) = i {
            let g = &self.state.groups[k];
            entry(10, "Add file or shortcut…", false);
            entry(11, "Rename…", false);
            if !self.views[k].sel.is_empty() {
                entry(12, "Remove from &group", false);
            }
            entry(13, "Sort by name", false);
            for size in [24, 32, 48, 64] {
                entry(size, &format!("Icons  {size} px"), g.size == size as i32);
            }
            entry(14, "Delete group…", false);
            AppendMenuW(m, MF_SEPARATOR, 0, null());
        }
        entry(1, "Create group…", false);
        entry(2, "Collapse all", false);
        entry(3, "Expand all", false);
        entry(
            4,
            if self.hidden {
                "Show groups"
            } else {
                "Hide groups"
            },
            false,
        );
        entry(5, "Lock layout", self.state.locked);
        entry(6, "Light theme", self.state.light);
        entry(7, "Restore groups", false);
        entry(8, "Exit QuickDesktop", false);
        let p = cursor();
        SetForegroundWindow(self.owner);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            self.owner,
            null(),
        );
        DestroyMenu(m);
        PostMessageW(self.owner, WM_NULL, 0, 0);
        let k = i.unwrap_or(0);
        match id {
            1 => {
                let Some(name) = rename::ask("New group") else {
                    return;
                };
                self.state.groups.push(Group {
                    name,
                    x: p.x - 100,
                    y: p.y - 20,
                    ..Group::default()
                });
                self.spawn();
                self.visible(true);
            }
            2 | 3 => {
                for g in &mut self.state.groups {
                    g.collapsed = id == 2;
                    fit(g);
                }
            }
            4 => self.visible(self.hidden),
            5 => self.state.locked = !self.state.locked,
            6 => self.state.light = !self.state.light,
            7 => {
                for g in &mut self.state.groups {
                    fit(g)
                }
                self.visible(true);
            }
            8 => {
                PostQuitMessage(0);
                return;
            }
            10 => {
                if let Some(path) = pick(self.owner) {
                    self.state.add(k, vec![path]);
                }
            }
            11 => {
                if let Some(name) = rename::ask(&self.state.groups[k].name) {
                    self.state.groups[k].name = name
                }
            }
            12 => {
                let sel = &mut self.views[k].sel;
                sel.sort_unstable();
                for n in sel.iter().rev() {
                    self.state.groups[k].items.remove(*n);
                }
            }
            13 => self.state.groups[k].items.sort_by_cached_key(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
            }),
            14 => {
                if MessageBoxW(
                    self.owner,
                    w!("Delete this group? Files will stay in place."),
                    w!("QuickDesktop"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) != IDYES
                {
                    return;
                }
                self.state.groups.remove(k);
                DestroyWindow(self.views.remove(k).hw);
            }
            24 | 32 | 48 | 64 => self.state.groups[k].size = id,
            _ => return,
        }
        self.sync();
    }

    unsafe fn event(&mut self, hw: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if hw == self.owner {
            if msg == layer::REFRESH || msg == WM_SETTINGCHANGE {
                SetTimer(hw, layer::TIMER, 150, None);
                return Some(0);
            }
            if msg == WM_TIMER && wp == layer::TIMER {
                KillTimer(hw, wp);
                self.layer.refresh(&self.state, self.hidden);
                return Some(0);
            }
        }
        if msg == self.restart && hw == self.owner {
            self.layer.watch();
            self.layer.refresh(&self.state, self.hidden);
            tray::set(hw, true);
            self.visible(!self.hidden);
            return Some(0);
        }
        if hw == self.owner && msg == WM_CLOSE {
            PostQuitMessage(0);
            return Some(0);
        }
        if msg == TRAY {
            match lp as u32 {
                WM_RBUTTONUP | WM_LBUTTONUP => self.menu(None),
                _ => {}
            }
            return Some(0);
        }
        if msg == WM_DISPLAYCHANGE && hw == self.owner {
            for g in &mut self.state.groups {
                fit(g)
            }
            self.sync();
            return Some(0);
        }
        let i = self.views.iter().position(|v| v.hw == hw)?;
        let v = &mut self.views[i];
        let g = &mut self.state.groups[i];
        let x = lp as i16 as i32;
        let y = (lp >> 16) as i16 as i32;
        let hit = ui::hit(g, x, y, v.row);
        match msg {
            WM_PAINT => ui::paint(hw, g, self.state.light, v.row, &v.sel),
            WM_CLOSE => self.visible(false),
            WM_DROPFILES => {
                let h = wp as HDROP;
                let mut files = vec![];
                for j in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0) {
                    let mut b = vec![0; DragQueryFileW(h, j, null_mut(), 0) as usize + 1];
                    let n = DragQueryFileW(h, j, b.as_mut_ptr(), b.len() as _) as usize;
                    if n > 0 {
                        files.push(OsString::from_wide(&b[..n]).into())
                    }
                }
                DragFinish(h);
                self.state.add(i, files);
                self.sync();
            }
            WM_MOUSEWHEEL => {
                v.row = (v.row - ((wp >> 16) as i16 as i32).signum()).clamp(0, ui::max_scroll(g));
                InvalidateRect(hw, null(), 0);
            }
            WM_RBUTTONUP => {
                if let Some(n) = hit {
                    if !v.sel.contains(&n) {
                        v.sel = vec![n]
                    }
                } else {
                    v.sel.clear()
                }
                self.menu(Some(i));
                InvalidateRect(hw, null(), 0);
            }
            WM_LBUTTONDBLCLK => {
                if let Some(n) = hit {
                    let path = wide(&g.items[n]);
                    if ShellExecuteW(
                        null_mut(),
                        null(),
                        path.as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    ) as usize
                        <= 32
                    {
                        alert("Windows could not open this item.")
                    }
                }
            }
            WM_LBUTTONDOWN => {
                let kind = if y < ui::HEADER {
                    0
                } else if !self.state.locked && (x >= g.w - 8 || y >= g.h - 8) {
                    (if x >= g.w - 8 { 1 } else { 0 }) | (if y >= g.h - 8 { 2 } else { 0 })
                } else {
                    if let Some(n) = hit {
                        if wp & 8 != 0 {
                            if v.sel.contains(&n) {
                                v.sel.retain(|a| *a != n)
                            } else {
                                v.sel.push(n)
                            }
                        } else if !v.sel.contains(&n) {
                            v.sel = vec![n]
                        }
                    } else {
                        v.sel.clear()
                    }
                    InvalidateRect(hw, null(), 0);
                    if v.sel.is_empty() {
                        return Some(0);
                    }
                    4
                };
                self.drag = Some(Drag {
                    source: hw,
                    start: POINT {
                        x: g.x + x,
                        y: g.y + y,
                    },
                    kind,
                    rect: [g.x, g.y, g.w, g.h],
                    moved: false,
                });
                SetForegroundWindow(hw);
                SetCapture(hw);
                desktop::maintain(hw);
                self.layer.lower();
            }
            WM_CAPTURECHANGED => {
                self.drag = None;
            }
            WM_MOUSEMOVE => {
                let icon = if let Some(d) = &mut self.drag {
                    if d.source != hw {
                        return None;
                    }
                    let dx = g.x + x - d.start.x;
                    let dy = g.y + y - d.start.y;
                    d.moved |= dx.abs() >= GetSystemMetrics(SM_CXDRAG)
                        || dy.abs() >= GetSystemMetrics(SM_CYDRAG);
                    if !d.moved {
                        return Some(0);
                    }
                    if d.kind == 4 {
                        IDC_HAND
                    } else {
                        if !self.state.locked {
                            let [a, b, c, e] = d.rect;
                            if d.kind == 0 {
                                g.x = a + dx;
                                g.y = b + dy;
                            }
                            if d.kind & 1 != 0 {
                                g.w = (c + dx).clamp(210, 8192)
                            }
                            if d.kind & 2 != 0 {
                                g.h = (e + dy).clamp(160, 8192)
                            }
                            v.row = v.row.min(ui::max_scroll(g));
                            place(hw, g);
                            self.layer.layout(&self.state, self.hidden);
                        }
                        IDC_SIZEALL
                    }
                } else if y < ui::HEADER {
                    IDC_HAND
                } else if !self.state.locked && x >= g.w - 8 && y >= g.h - 8 {
                    IDC_SIZENWSE
                } else if !self.state.locked && x >= g.w - 8 {
                    IDC_SIZEWE
                } else if !self.state.locked && y >= g.h - 8 {
                    IDC_SIZENS
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(null_mut(), icon));
            }
            WM_LBUTTONUP => {
                if self.drag?.source != hw {
                    return None;
                }
                let d = self.drag.take()?;
                ReleaseCapture();
                if d.kind == 4 {
                    if d.moved {
                        let paths = v.sel.iter().map(|n| g.items[*n].clone()).collect();
                        let target = WindowFromPoint(POINT {
                            x: g.x + x,
                            y: g.y + y,
                        });
                        if let Some(to) = self.views.iter().position(|v| v.hw == target) {
                            self.state.add(to, paths);
                            self.sync()
                        }
                    } else if wp & 8 == 0 {
                        v.sel = hit.into_iter().collect();
                        InvalidateRect(hw, null(), 0);
                    }
                } else {
                    if d.kind == 0 && !d.moved {
                        g.collapsed = !g.collapsed
                    }
                    fit(g);
                    self.sync();
                    desktop::maintain(hw);
                    self.layer.lower();
                }
            }
            _ => return None,
        }
        Some(0)
    }
}
unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as _;
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut()?.event(hw, msg, wp, lp))
        .unwrap_or_else(|| DefWindowProcW(hw, msg, wp, lp))
}
fn main() {
    unsafe {
        if CreateMutexW(null(), 0, w!("Local\\QuickDesktop.1")).is_null()
            || GetLastError() == ERROR_ALREADY_EXISTS
        {
            return;
        }
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _);
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let owner = window();
        if owner.is_null() {
            return;
        }
        let mut app = App {
            owner,
            views: vec![],
            state: State::load(),
            hidden: false,
            drag: None,
            layer: layer::Layer::new(owner),
            restart: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        for _ in 0..app.state.groups.len() {
            app.spawn()
        }
        app.layer.refresh(&app.state, false);
        tray::set(owner, true);
        APP.with(|a| *a.borrow_mut() = Some(app));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        tray::set(owner, false);
        CoUninitialize();
    }
}
