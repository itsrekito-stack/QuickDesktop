#![windows_subsystem = "windows"]
mod desktop;
mod dropout;
mod folder;
mod hotkey;
mod layer;
mod magnet;
mod model;
mod preview;
mod rename;
mod thumbs;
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
const CREATE_GROUP: u32 = WM_APP + 23;
const TRAY: u32 = WM_APP + 1;
unsafe fn shell_drop(h: HDROP) -> (Vec<PathBuf>, bool, POINT) {
    let mut files: Vec<PathBuf> = Vec::new();

    for j in 0..DragQueryFileW(h, u32::MAX, null_mut(), 0) {
        let mut b = vec![0; DragQueryFileW(h, j, null_mut(), 0) as usize + 1];
        let n = DragQueryFileW(h, j, b.as_mut_ptr(), b.len() as _) as usize;
        if n > 0 {
            files.push(OsString::from_wide(&b[..n]).into())
        }
    }
    let mut pt = POINT { x: 0, y: 0 };
    let inside = DragQueryPoint(h, &mut pt) != 0;
    DragFinish(h);
    (files, inside, pt)
}
struct View {
    hw: HWND,
    row: i32,
    sel: Vec<usize>,
    hover: Option<usize>,
}
#[derive(Clone, Copy)]
struct Drag {
    source: HWND,
    item: Option<usize>,
    start: POINT,
    kind: u8,
    rect: [i32; 4],
    moved: bool,
}
struct App {
    preview: Option<preview::Preview>,
    peek_at: Option<(usize, usize)>,
    undo: folder::Undo,
    pending: Vec<(Vec<PathBuf>, i32, i32, u8)>,
    layer: layer::Layer,
    state: State,
    views: Vec<View>,
    owner: HWND,
    hidden: bool,
    drag: Option<Drag>,
    ghost: Option<ui::DragImage>,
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
    let (w, h) = g.visible_size();
    SetWindowPos(
        hw,
        null_mut(),
        g.x,
        g.y,
        w,
        h,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );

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
        g.x =
            g.x.clamp(r.left, (r.right - g.visible_size().0).max(r.left));
        g.y = g.y.clamp(r.top, (r.bottom - g.visible_size().1).max(r.top));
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
            alert("Не удалось создать группу");
            PostQuitMessage(1);
            return;
        }
        self.views.push(View {
            hw,
            row: 0,
            sel: vec![],
            hover: None,
        });
        // Suppress the Windows 11 active-window frame, including during drag.
        let no_border = 0xfffffffeu32;
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            hw,
            windows_sys::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR as _,
            (&no_border as *const u32).cast(),
            4,
        );
        DragAcceptFiles(hw, 1);
        place(hw, g);
        ui::paint(hw, g, self.state.light, 0, &[], None);
        ShowWindow(hw, SW_SHOWNOACTIVATE);
        desktop::attach(hw);
    }
    unsafe fn sync(&mut self) {
        self.dismiss();
        for (v, g) in self.views.iter_mut().zip(&self.state.groups) {
            v.row = v.row.min(ui::max_scroll(g));
            v.sel.clear();
            v.hover = None;
            place(v.hw, g);
        }
        self.layer.refresh(&self.state, self.hidden);
        if let Err(e) = self.state.save() {
            alert(&format!("Не удалось сохранить расположение. {e}"))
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
    unsafe fn undo_move(&mut self) {
        let errors = self.undo.apply(&mut self.state);
        if !errors.is_empty() {
            alert(&format!("Не удалось вернуть файлы\n{}", errors.join("\n")))
        }
    }
    unsafe fn drop_into_folder(&mut self, paths: &[PathBuf], dir: &std::path::Path) {
        let errors = folder::transfer(&mut self.state, paths, dir, &mut self.undo);
        self.sync();
        if !errors.is_empty() {
            alert(&format!(
                "Не удалось переместить в «{}»\n{}",
                dir.display(),
                errors.join("\n")
            ))
        }
    }
    unsafe fn create(&mut self, p: POINT) {
        self.create_with(p, Vec::new())
    }
    unsafe fn group_selection(&mut self, k: usize) {
        let g = &self.state.groups[k];
        let mut selected = self.views[k].sel.clone();
        selected.sort_unstable();
        let paths = selected
            .into_iter()
            .filter_map(|n| g.items.get(n).cloned())
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return;
        }
        let (w, h) = g.visible_size();
        let mut p = POINT {
            x: g.x + w + 108,
            y: g.y + 20,
        };
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(
            MonitorFromWindow(self.views[k].hw, MONITOR_DEFAULTTONEAREST),
            &mut info,
        ) != 0
            && p.x + 300 > info.rcWork.right
        {
            if g.x - 408 >= info.rcWork.left {
                p.x = g.x - 308
            } else {
                p.x = g.x + 100;
                p.y = g.y + h + 28
            }
        }
        self.create_with(p, paths);
    }
    unsafe fn create_with(&mut self, p: POINT, paths: Vec<PathBuf>) {
        self.dismiss();
        let title = if paths.is_empty() {
            "Создать группу".to_owned()
        } else {
            format!("Группа из выделенного ({})", paths.len())
        };
        let Some(name) = rename::ask(&title, "Новая группа", self.state.light) else {
            return;
        };
        let index = self.state.groups.len();
        self.state.groups.push(Group {
            name,
            x: p.x - 100,
            y: p.y - 20,
            ..Group::default()
        });
        self.state.add(index, paths);
        let _ = dropout::deselect_grouped(&self.state);
        self.spawn();
        self.visible(true);
        self.sync();
    }
    unsafe fn menu(&mut self, i: Option<usize>) {
        self.dismiss();
        let m = CreatePopupMenu();
        let entry = |menu: HMENU, id: usize, label: &str, checked: bool| {
            AppendMenuW(
                menu,
                if checked { MF_CHECKED } else { MF_STRING },
                id,
                wide(label).as_ptr(),
            );
        };
        let sep = |menu: HMENU| {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        };
        let sub = |menu: HMENU, label: &str| {
            let child = CreatePopupMenu();
            AppendMenuW(menu, MF_POPUP, child as usize, wide(label).as_ptr());
            child
        };
        if let Some(k) = i {
            let g = &self.state.groups[k];
            if !self.views[k].sel.is_empty() {
                entry(m, 19, "В новую группу…\tCtrl+G", false);
                entry(m, 12, "&Убрать из группы", false);
                sep(m);
            }
            entry(m, 10, "Добавить файл или ярлык…", false);
            entry(m, 11, "&Переименовать…", false);
            entry(
                m,
                15,
                if g.collapsed {
                    "Развернуть группу"
                } else {
                    "Свернуть группу"
                },
                false,
            );
            entry(m, 16, "Заголовок слева", g.vertical);
            entry(m, 13, "Сортировать по имени", false);
            let icons = sub(m, "Размер значков");
            for size in [24, 32, 48, 64] {
                entry(icons, size, &format!("{size} пикс."), g.size == size as i32);
            }
            sep(m);
        }
        if self.undo.len() > 0 {
            entry(
                m,
                17,
                &format!("&Отменить перенос ({})", self.undo.len()),
                false,
            );
        }
        entry(m, 1, "&Создать группу…", false);
        let all = if i.is_some() {
            sub(m, "Все группы")
        } else {
            m
        };
        entry(all, 2, "Свернуть все", false);
        entry(all, 3, "Развернуть все", false);
        entry(
            all,
            4,
            if self.hidden {
                "Показать группы"
            } else {
                "Скрыть группы"
            },
            false,
        );
        entry(all, 7, "Вернуть группы на экран", false);
        sep(all);
        entry(all, 18, "Привязка к краям", self.state.magnets);
        entry(all, 5, "Закрепить расположение", self.state.locked);
        entry(all, 6, "Светлая тема", self.state.light);
        sep(m);
        if i.is_some() {
            entry(m, 14, "Удалить группу…", false)
        } else {
            entry(m, 8, "Выйти из QuickDesktop", false)
        }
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
            1 => return self.create(p),
            17 => self.undo_move(),
            18 => self.state.magnets = !self.state.magnets,
            19 => return self.group_selection(k),
            16 => {
                let g = &mut self.state.groups[k];
                g.vertical = !g.vertical;
                fit(g);
                self.views[k].row = 0;
            }
            15 => {
                let g = &mut self.state.groups[k];
                g.collapsed = !g.collapsed;
                fit(g);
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
                if let Some(name) = rename::ask(
                    "Переименовать группу",
                    &self.state.groups[k].name,
                    self.state.light,
                ) {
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
                    w!("Удалить группу? Файлы и ярлыки останутся на месте."),
                    w!("QuickDesktop"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) != IDYES
                {
                    return;
                }
                self.undo.group_removed(k);
                self.state.groups.remove(k);
                DestroyWindow(self.views.remove(k).hw);
            }
            24 | 32 | 48 | 64 => self.state.groups[k].size = id,
            _ => return,
        }
        self.sync();
    }

    unsafe fn peek_target(&self, point: POINT) -> Option<(usize, usize)> {
        let target = WindowFromPoint(point);
        let i = self.views.iter().position(|v| v.hw == target)?;
        let group = &self.state.groups[i];
        let index = ui::hit(
            group,
            point.x - group.x,
            point.y - group.y,
            self.views[i].row,
        )?;
        Some((i, index))
    }
    unsafe fn dismiss(&mut self) {
        KillTimer(self.owner, preview::TIMER);
        self.peek_at = None;
        self.preview = None;
    }
    unsafe fn event(&mut self, hw: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        if hw == self.owner {
            if msg == WM_TIMER && wp == layer::CLEAR_TIMER {
                KillTimer(hw, wp);
                if !self.hidden && self.drag.is_none() && GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
                    let _ = dropout::deselect_grouped(&self.state);
                }
                return Some(0);
            }
            if msg == layer::BOX_EVENT || (msg == WM_TIMER && wp == layer::BOX_TIMER) {
                self.layer.selection(hw, msg, wp, lp);
                return Some(0);
            }
            if msg == WM_HOTKEY && wp == hotkey::GROUP {
                if hotkey::desktop_active() && self.drag.is_none() {
                    match dropout::selected() {
                        Ok(mut paths) => {
                            if !self.hidden {
                                paths.retain(|p| {
                                    !self.state.groups.iter().any(|g| g.items.contains(p))
                                });
                            }
                            if !paths.is_empty() {
                                self.create_with(cursor(), paths)
                            }
                        }
                        Err(_) => alert("Не удалось прочитать выделение рабочего стола."),
                    }
                }
                return Some(0);
            }
            if msg == WM_TIMER && wp == preview::TIMER {
                let p = cursor();
                if self.peek_at.is_none() || self.peek_target(p) != self.peek_at {
                    self.dismiss();
                    return Some(0);
                }
                if self.preview.is_none() {
                    KillTimer(hw, preview::TIMER);
                    if let Some((i, n)) = self.peek_at {
                        let path = &self.state.groups[i].items[n];
                        if path.is_dir() {
                            self.preview = preview::Preview::show(
                                path,
                                p,
                                self.state.light,
                                self.drag.is_some(),
                            );
                            SetTimer(hw, preview::TIMER, 150, None);
                        }
                    }
                }
                return Some(0);
            }
            if msg == thumbs::READY {
                thumbs::receive();
                for v in &self.views {
                    InvalidateRect(v.hw, null(), 0);
                }
                return Some(0);
            }
            if msg == CREATE_GROUP {
                self.create(cursor());
                return Some(0);
            }
            if msg == WM_TIMER && wp == 75 {
                KillTimer(hw, 75);
                self.pending.retain_mut(|(paths, x, y, retries)| {
                    *retries -= 1;
                    !dropout::position(paths, *x, *y).unwrap_or(false) && *retries > 0
                });
                if !self.pending.is_empty() {
                    SetTimer(hw, 75, 300, None);
                }
                self.layer.refresh(&self.state, self.hidden);
                return Some(0);
            }
            if msg == WM_SETTINGCHANGE {
                for v in &self.views {
                    InvalidateRect(v.hw, null(), 0);
                }
            }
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
        if msg == WM_MOUSEMOVE && self.drag.is_none_or(|d| d.kind == 4) {
            let next = self.peek_target(cursor());
            if next != self.peek_at {
                self.dismiss();
                self.peek_at = next;
                if next.is_some() {
                    SetTimer(self.owner, preview::TIMER, 550, None);
                }
            }
        } else if matches!(
            msg,
            WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_RBUTTONUP
                | WM_CANCELMODE
                | WM_CAPTURECHANGED
                | WM_KEYDOWN
                | WM_MOUSEWHEEL
                | WM_DROPFILES
        ) {
            self.dismiss();
        }
        if self.drag.is_some_and(|d| d.source == hw && d.kind == 4)
            && matches!(
                msg,
                WM_MOUSEMOVE | WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE | WM_KEYDOWN
            )
        {
            let src = &self.state.groups[i];
            let pt = POINT {
                x: src.x + lp as i16 as i32,
                y: src.y + (lp >> 16) as i16 as i32,
            };
            let target = if msg == WM_MOUSEMOVE {
                WindowFromPoint(pt)
            } else {
                null_mut()
            };
            for (k, view) in self.views.iter_mut().enumerate() {
                if k == i {
                    continue;
                }
                let group = &self.state.groups[k];
                let hover = if target == view.hw {
                    ui::hit(group, pt.x - group.x, pt.y - group.y, view.row)
                        .filter(|n| group.items[*n].is_dir())
                } else {
                    None
                };
                if view.hover != hover {
                    view.hover = hover;
                    InvalidateRect(view.hw, null(), 0);
                }
            }
        }
        if msg == WM_KEYDOWN
            && wp == VK_Z as usize
            && GetKeyState(VK_CONTROL as i32) < 0
            && self.drag.is_none()
            && self.undo.len() > 0
        {
            self.undo_move();
            self.sync();
            return Some(0);
        }
        if msg == WM_KEYDOWN
            && wp == VK_G as usize
            && GetKeyState(VK_CONTROL as i32) < 0
            && lp & (1 << 30) == 0
            && self.drag.is_none()
        {
            self.group_selection(i);
            return Some(0);
        }
        let snapped = if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP) {
            self.drag
                .filter(|d| d.kind == 0 && d.source == hw && !self.state.locked)
                .map(|d| {
                    let g = &self.state.groups[i];
                    let p = POINT {
                        x: g.x + lp as i16 as i32,
                        y: g.y + (lp >> 16) as i16 as i32,
                    };
                    magnet::position(
                        &self.state,
                        i,
                        d.rect[0] + p.x - d.start.x,
                        d.rect[1] + p.y - d.start.y,
                        p,
                    )
                })
        } else {
            None
        };
        let v = &mut self.views[i];
        let g = &mut self.state.groups[i];
        let x = lp as i16 as i32;
        let y = (lp >> 16) as i16 as i32;
        let hit = ui::hit(g, x, y, v.row);
        match msg {
            WM_PAINT => ui::paint(hw, g, self.state.light, v.row, &v.sel, v.hover),
            WM_CLOSE => self.visible(false),
            WM_DROPFILES => {
                let (files, inside, pt) = shell_drop(wp as HDROP);
                if inside && files.iter().any(|p| p.is_file()) {
                    if let Some(dir) = folder::folder(&self.state, i, v.row, pt.x, pt.y) {
                        self.drop_into_folder(&files, &dir);
                        return Some(0);
                    }
                }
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
                        alert("Windows не удалось открыть этот объект.")
                    }
                }
            }
            WM_LBUTTONDOWN => {
                let kind = if g.on_header(x, y) {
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
                    item: hit,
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
            WM_KEYDOWN if wp == VK_ESCAPE as usize && self.drag.is_some() => {
                self.ghost = None;
                self.drag = None;
                v.hover = None;
                ReleaseCapture();
                InvalidateRect(hw, null(), 0);
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                if msg == WM_CANCELMODE && GetCapture() == hw {
                    ReleaseCapture();
                }
                self.ghost = None;
                self.drag = None;
                v.hover = None;
                InvalidateRect(hw, null(), 0);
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
                        if self.ghost.is_none() {
                            if let Some(path) = d.item.and_then(|n| g.items.get(n)) {
                                self.ghost = ui::DragImage::new(path, g.size.clamp(16, 96));
                            }
                        }
                        if let Some(image) = &self.ghost {
                            image.follow(g.x + x, g.y + y);
                        }
                        let hover = hit.filter(|n| v.sel.len() == 1 && !v.sel.contains(n));
                        if v.hover != hover {
                            v.hover = hover;
                            InvalidateRect(hw, null(), 0);
                        }
                        IDC_HAND
                    } else {
                        if !self.state.locked {
                            let [a, b, c, e] = d.rect;
                            if d.kind == 0 {
                                (g.x, g.y) = snapped.unwrap_or((a + dx, b + dy));
                            }
                            if d.kind & 1 != 0 {
                                g.w = (c + dx).clamp(210, 8192)
                            }
                            if d.kind & 2 != 0 {
                                g.h = (e + dy).clamp(160, 8192)
                            }
                            v.row = v.row.min(ui::max_scroll(g));
                            if d.kind == 0 {
                                SetWindowPos(
                                    hw,
                                    null_mut(),
                                    g.x,
                                    g.y,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            } else {
                                place(hw, g);
                            }
                        }
                        IDC_SIZEALL
                    }
                } else if g.on_header(x, y) {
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
                self.ghost = None;
                let mut d = self.drag.take()?;
                if !d.moved {
                    let dx = g.x + x - d.start.x;
                    let dy = g.y + y - d.start.y;
                    d.moved = dx.abs() >= GetSystemMetrics(SM_CXDRAG)
                        || dy.abs() >= GetSystemMetrics(SM_CYDRAG);
                    if d.moved && d.kind == 0 && !self.state.locked {
                        (g.x, g.y) = snapped.unwrap_or((d.rect[0] + dx, d.rect[1] + dy));
                    }
                }
                ReleaseCapture();
                if v.hover.take().is_some() {
                    InvalidateRect(hw, null(), 0);
                }
                if d.kind == 4 {
                    if d.moved {
                        let paths: Vec<PathBuf> =
                            v.sel.iter().map(|n| g.items[*n].clone()).collect();
                        let mut point = POINT {
                            x: g.x + x,
                            y: g.y + y,
                        };
                        let target = WindowFromPoint(point);
                        if paths.iter().any(|p| p.is_file()) {
                            if let Some(to) = self.views.iter().position(|v| v.hw == target) {
                                let mut client = point;
                                if ScreenToClient(target, &mut client) != 0 {
                                    if let Some(dir) = folder::folder(
                                        &self.state,
                                        to,
                                        self.views[to].row,
                                        client.x,
                                        client.y,
                                    ) {
                                        self.drop_into_folder(&paths, &dir);
                                        return Some(0);
                                    }
                                }
                            }
                        }
                        if target == hw {
                            let v = &mut self.views[i];
                            let g = &mut self.state.groups[i];
                            if let ([src], Some(dst)) = (v.sel.as_slice(), hit) {
                                if *src != dst && *src < g.items.len() {
                                    g.items.swap(*src, dst);
                                    v.sel = vec![dst];
                                    InvalidateRect(hw, null(), 0);
                                    if let Err(e) = self.state.save() {
                                        alert(&format!("Не удалось сохранить порядок. {e}"))
                                    }
                                }
                            }
                            return Some(0);
                        }
                        if let Some(to) = self.views.iter().position(|v| v.hw == target) {
                            if to != i {
                                self.state.add(to, paths);
                                self.sync()
                            }
                        } else {
                            let list = layer::list();
                            if !list.is_null() && (target == list || self.layer.is_backdrop(target))
                            {
                                ScreenToClient(list, &mut point);
                                let mut done = Vec::new();
                                let mut created = false;
                                let mut error = None;
                                for p in &paths {
                                    match dropout::reveal(p) {
                                        Ok((dest, new)) => {
                                            created |= new;
                                            done.push(dest);
                                            self.state.groups[i].items.retain(|a| a != p);
                                        }
                                        Err(e) => error = Some(e),
                                    }
                                }
                                if !done.is_empty() {
                                    self.sync();
                                    self.pending.push((done, point.x, point.y, 6));
                                    SetTimer(self.owner, 75, if created { 400 } else { 30 }, None);
                                }
                                if let Some(e) = error {
                                    alert(&format!("Файл остался в группе. {e}"))
                                }
                            }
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
    APP.with(|a| {
        let Ok(mut app) = a.try_borrow_mut() else {
            if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_CLOSE)
                && InSendMessage() != 0
            {
                PostMessageW(hw, msg, wp, lp);
                return Some(0);
            }
            if msg == WM_CLOSE {
                return Some(0);
            }
            return None;
        };
        app.as_mut()?.event(hw, msg, wp, lp)
    })
    .unwrap_or_else(|| DefWindowProcW(hw, msg, wp, lp))
}
fn main() {
    unsafe {
        let create = std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--create-group");
        if CreateMutexW(null(), 0, w!("Local\\QuickDesktop.1")).is_null()
            || GetLastError() == ERROR_ALREADY_EXISTS
        {
            if create {
                let owner = FindWindowW(CLASS, w!("QuickDesktop.Owner"));
                if !owner.is_null() {
                    let mut pid = 0;
                    GetWindowThreadProcessId(owner, &mut pid);
                    AllowSetForegroundWindow(pid);
                    PostMessageW(owner, CREATE_GROUP, 0, 0);
                }
            }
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
        SetWindowTextW(owner, w!("QuickDesktop.Owner"));
        thumbs::init(owner);
        let mut app = App {
            owner,
            views: vec![],
            state: State::load(),
            hidden: false,
            drag: None,
            ghost: None,
            pending: vec![],
            preview: None,
            peek_at: None,
            undo: folder::Undo::default(),
            layer: layer::Layer::new(owner),
            restart: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        for _ in 0..app.state.groups.len() {
            app.spawn()
        }
        app.layer.refresh(&app.state, false);
        let foreground = hotkey::listen(owner);
        tray::set(owner, true);
        APP.with(|a| *a.borrow_mut() = Some(app));
        if create {
            PostMessageW(owner, CREATE_GROUP, 0, 0);
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        hotkey::stop(foreground);
        tray::set(owner, false);
        CoUninitialize();
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut std::ffi::c_void;
    }
    #[test]
    fn shell_shortcut_drop_uses_client_coordinates() {
        let mut path = wide(r"C:\Desktop\Мой ярлык.lnk");
        path.push(0);
        let header = [20u32, 145, 73, 0, 1];
        unsafe {
            let block = GlobalAlloc(0, 20 + path.len() * 2);
            assert!(!block.is_null());
            std::ptr::copy_nonoverlapping(header.as_ptr(), block.cast(), 5);
            std::ptr::copy_nonoverlapping(
                path.as_ptr(),
                block.cast::<u8>().add(20).cast(),
                path.len(),
            );
            let (files, inside, pt) = shell_drop(block);
            assert!(inside);
            assert_eq!((pt.x, pt.y), (145, 73));
            assert_eq!(files, [PathBuf::from(r"C:\Desktop\Мой ярлык.lnk")]);
            let g = Group {
                items: vec!["one".into(), "folder".into()],
                ..Group::default()
            };
            assert_eq!(ui::hit(&g, pt.x, pt.y, 0), Some(1));
        }
    }
}
