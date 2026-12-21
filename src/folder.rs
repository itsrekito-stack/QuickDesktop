use crate::{dropout::shortcut, model::State, ui};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

pub fn folder(state: &State, group: usize, row: i32, x: i32, y: i32) -> Option<PathBuf> {
    let g = state.groups.get(group)?;
    let p = &g.items[ui::hit(g, x, y, row)?];
    p.is_dir().then(|| p.clone())
}

// Only an explicit drop onto a directory moves shortcut files.
// MoveFileW fails if a different file already occupies the destination.
fn move_one(src: &Path, dir: &Path) -> std::io::Result<()> {
    if !shortcut(src) || !src.is_file() || !dir.is_dir() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let dest = dir.join(src.file_name().ok_or(std::io::ErrorKind::InvalidInput)?);
    if src == dest {
        return Ok(());
    }
    if unsafe { MoveFileW(crate::wide(src).as_ptr(), crate::wide(dest).as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
pub fn transfer(state: &mut State, paths: &[PathBuf], dir: &Path) -> Vec<String> {
    let mut errors = vec![];
    for p in paths {
        match move_one(p, dir) {
            Ok(()) => {
                for group in &mut state.groups {
                    group.items.retain(|item| item != p)
                }
            }
            Err(e) => errors.push(format!("{} — {e}", p.display())),
        }
    }
    errors
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_drop_preserves_collisions() {
        let root = std::env::temp_dir().join(format!("quickdesktop-drop-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let target = root.join("Папка");
        std::fs::create_dir(&target).unwrap();
        let a = root.join("A.lnk");
        let b = root.join("B.url");
        let text = root.join("note.txt");
        for p in [&a, &b, &text] {
            std::fs::write(p, b"new").unwrap()
        }
        std::fs::write(target.join("B.url"), b"existing").unwrap();
        let mut state = State::default();
        state.groups[0].items = vec![target.clone(), a.clone(), b.clone(), text.clone()];
        assert_eq!(folder(&state, 0, 0, 45, 75), Some(target.clone()));
        assert_eq!(
            transfer(&mut state, &[a.clone(), b.clone(), text.clone()], &target).len(),
            2
        );
        assert!(!a.exists() && b.exists() && text.exists());
        assert_eq!(std::fs::read(target.join("A.lnk")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("B.url")).unwrap(), b"existing");
        assert_eq!(state.groups[0].items, [target, b, text]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
