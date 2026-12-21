use crate::{model::State, ui};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

pub fn folder(state: &State, group: usize, row: i32, x: i32, y: i32) -> Option<PathBuf> {
    let g = state.groups.get(group)?;
    let p = &g.items[ui::hit(g, x, y, row)?];
    p.is_dir().then(|| p.clone())
}

// A folder drop moves files on disk. A group drop only changes references.
// MoveFileW refuses an occupied destination, including during undo.
use std::{fs::File, io, os::windows::io::AsRawHandle};
use windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle;

#[derive(PartialEq)]
struct Stamp(u32, u32, u32, u64, std::time::SystemTime);
fn stamp(path: &Path) -> io::Result<Stamp> {
    let f = File::open(path)?;
    let mut info = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let meta = f.metadata()?;
    Ok(Stamp(
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        meta.len(),
        meta.modified()?,
    ))
}
fn move_file(src: &Path, dest: &Path) -> io::Result<()> {
    if !src.symlink_metadata()?.file_type().is_file() {
        return Err(io::Error::other("Переносить можно только файлы"));
    }
    if unsafe { MoveFileW(crate::wide(src).as_ptr(), crate::wide(dest).as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
struct Change {
    src: PathBuf,
    dest: PathBuf,
    identity: Option<Stamp>,
    slot: Option<(usize, usize)>,
}
#[derive(Default)]
pub struct Undo(Vec<Change>);
impl Undo {
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn group_removed(&mut self, k: usize) {
        for c in &mut self.0 {
            c.slot = c.slot.and_then(|(g, n)| {
                if g == k {
                    None
                } else {
                    Some((g - usize::from(g > k), n))
                }
            });
        }
    }
    pub fn apply(&mut self, state: &mut State) -> Vec<String> {
        let mut errors = vec![];
        self.0.sort_by_key(|c| c.slot);
        self.0.retain(|c| {
            let result = if c.identity.is_none() || stamp(&c.dest).ok() != c.identity {
                Err(io::Error::other("Файл изменился или недоступен"))
            } else {
                move_file(&c.dest, &c.src)
            };
            if let Err(e) = result {
                errors.push(format!("{} — {e}", c.src.display()));
                return true;
            }
            for g in &mut state.groups {
                g.items.retain(|p| p != &c.dest);
            }
            if let Some((g, n)) = c.slot {
                if let Some(group) = state.groups.get_mut(g) {
                    if !group.items.contains(&c.src) {
                        group.items.insert(n.min(group.items.len()), c.src.clone());
                    }
                }
            }
            false
        });
        errors
    }
}
pub fn transfer(state: &mut State, paths: &[PathBuf], dir: &Path, undo: &mut Undo) -> Vec<String> {
    let mut errors = vec![];
    let mut changes = vec![];
    for p in paths {
        let Some(name) = p.file_name() else { continue };
        let dest = dir.join(name);
        if dest == *p {
            continue;
        }
        match move_file(p, &dest) {
            Ok(()) => {
                let slot = state
                    .groups
                    .iter()
                    .enumerate()
                    .find_map(|(i, g)| g.items.iter().position(|a| a == p).map(|n| (i, n)));
                changes.push(Change {
                    identity: stamp(&dest).ok(),
                    src: p.clone(),
                    dest,
                    slot,
                });
            }
            Err(e) => errors.push(format!("{} — {e}", p.display())),
        }
    }
    if !changes.is_empty() {
        for g in &mut state.groups {
            g.items
                .retain(|item| !changes.iter().any(|c| &c.src == item));
        }
        undo.0 = changes;
    }
    errors
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_files_and_links_with_safe_undo() {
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
        let mut undo = Undo::default();
        let original = vec![target.clone(), a.clone(), b.clone(), text.clone()];
        state.groups[0].items = original.clone();
        assert_eq!(folder(&state, 0, 0, 45, 75), Some(target.clone()));
        assert_eq!(
            transfer(
                &mut state,
                &[text.clone(), b.clone(), a.clone()],
                &target,
                &mut undo
            )
            .len(),
            1
        );
        assert!(!a.exists() && b.exists() && !text.exists());
        assert_eq!(std::fs::read(target.join("note.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(target.join("B.url")).unwrap(), b"existing");
        assert_eq!(undo.len(), 2);
        assert!(undo.apply(&mut state).is_empty());
        assert_eq!(state.groups[0].items, original);
        assert_eq!(std::fs::read(&text).unwrap(), b"new");
        assert!(transfer(&mut state, &[text.clone(), a.clone()], &target, &mut undo).is_empty());
        std::fs::write(&a, b"another file").unwrap();
        std::fs::write(target.join("note.txt"), b"modified").unwrap();
        assert_eq!(undo.apply(&mut state).len(), 2);
        assert_eq!(std::fs::read(&a).unwrap(), b"another file");
        assert_eq!(std::fs::read(target.join("note.txt")).unwrap(), b"modified");
        std::fs::remove_dir_all(root).unwrap();
    }
}
