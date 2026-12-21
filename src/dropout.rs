use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows::{
    core::{Interface, VARIANT},
    Win32::{Foundation::POINT, System::Com::*, UI::Shell::*},
};
use windows_sys::Win32::{Storage::FileSystem::CopyFileW, UI::Shell::SHGetFolderPathW};

unsafe fn folder(id: u32) -> Option<PathBuf> {
    let mut buf = [0; 260];
    if SHGetFolderPathW(null_mut(), id as _, null_mut(), 0, buf.as_mut_ptr()) != 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|v| *v == 0)?]).into())
}

pub fn shortcut(p: &Path) -> bool {
    p.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("lnk") || s.eq_ignore_ascii_case("url"))
}

// Existing desktop links are only revealed. Never overwrite another shortcut.
pub unsafe fn reveal(p: &Path) -> std::io::Result<(PathBuf, bool)> {
    let desktop = folder(CSIDL_DESKTOPDIRECTORY).ok_or(std::io::ErrorKind::NotFound)?;
    if !p.exists() {
        return Err(std::io::ErrorKind::NotFound.into());
    }
    if p.parent() == Some(desktop.as_path())
        || p.parent() == folder(CSIDL_COMMON_DESKTOPDIRECTORY).as_deref()
    {
        return Ok((p.to_owned(), false));
    }
    if !shortcut(p) {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    let dest = desktop.join(p.file_name().ok_or(std::io::ErrorKind::InvalidInput)?);
    if CopyFileW(crate::wide(p).as_ptr(), crate::wide(&dest).as_ptr(), 1) == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok((dest, true))
}

unsafe fn view() -> windows::core::Result<IFolderView> {
    let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    let loc = VARIANT::from(CSIDL_DESKTOP as i32);
    let dispatch = shell.FindWindowSW(
        &loc,
        &VARIANT::default(),
        SWC_DESKTOP,
        &mut 0,
        SWFO_NEEDDISPATCH,
    )?;
    let browser: IShellBrowser = dispatch
        .cast::<IServiceProvider>()?
        .QueryService(&SID_STopLevelBrowser)?;
    browser.QueryActiveShellView()?.cast()
}

pub unsafe fn selected() -> windows::core::Result<Vec<PathBuf>> {
    let selection: IShellItemArray = view()?.Items(SVGIO_SELECTION)?;
    let mut paths = Vec::new();
    for i in 0..selection.GetCount()? {
        let item = selection.GetItemAt(i)?;
        if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            paths.push(path);
        }
    }
    Ok(paths)
}

/// Explorer keeps virtual group members in its ListView. Deselect only those
/// entries after the shell finishes a selection gesture.
pub unsafe fn deselect_grouped(state: &crate::model::State) -> windows::core::Result<()> {
    let targets: std::collections::HashSet<_> = selected()?
        .into_iter()
        .filter(|p| state.groups.iter().any(|g| g.items.contains(p)))
        .collect();
    if targets.is_empty() {
        return Ok(());
    }
    let view = view()?;
    for i in 0..view.ItemCount(SVGIO_ALLVIEW)? {
        let Ok(item) = view.Item(i) else { continue };
        if item.is_null() {
            continue;
        }
        let mut buf = [0; 260];
        let remove = SHGetPathFromIDListW(item, &mut buf).as_bool()
            && targets.contains(&PathBuf::from(OsString::from_wide(
                &buf[..buf.iter().position(|v| *v == 0).unwrap_or(260)],
            )));
        CoTaskMemFree(Some(item.cast()));
        if remove {
            view.SelectItem(i, SVSI_DESELECT.0 as _)?;
        }
    }
    Ok(())
}

pub unsafe fn position(paths: &[PathBuf], x: i32, y: i32) -> windows::core::Result<bool> {
    let mut placed = 0;
    let view = view()?;
    let mut step = POINT { x: 76, y: 84 };
    let _ = view.GetSpacing(&mut step);
    for i in 0..view.ItemCount(SVGIO_ALLVIEW)? {
        let Ok(item) = view.Item(i) else { continue };
        if item.is_null() {
            continue;
        }
        let mut buf = [0; 260];
        if SHGetPathFromIDListW(item, &mut buf).as_bool() {
            let path = PathBuf::from(OsString::from_wide(
                &buf[..buf.iter().position(|v| *v == 0).unwrap_or(260)],
            ));
            if let Some(n) = paths.iter().position(|p| p == &path) {
                let pt = POINT {
                    x: x - 18 + (n as i32 % 4) * step.x,
                    y: y - 18 + (n as i32 / 4) * step.y,
                };
                if view
                    .SelectAndPositionItems(
                        1,
                        &item.cast_const(),
                        Some(&pt),
                        SVSI_POSITIONITEM.0 as _,
                    )
                    .is_ok()
                {
                    placed += 1;
                }
            }
        }
        CoTaskMemFree(Some(item.cast()));
    }
    Ok(placed == paths.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_shortcuts() {
        for (p, ok) in [
            ("a.LNK", true),
            ("b.url", true),
            ("doc.pdf", false),
            ("folder", false),
        ] {
            assert_eq!(super::shortcut(std::path::Path::new(p)), ok)
        }
    }
}
