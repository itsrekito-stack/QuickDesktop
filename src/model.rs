use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct State {
    pub groups: Vec<Group>,
    pub light: bool,
    pub locked: bool,
    #[serde(default = "enabled")]
    pub magnets: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub collapsed: bool,
    #[serde(default)]
    pub vertical: bool,
    pub items: Vec<PathBuf>,
    pub size: i32,
}

impl Default for Group {
    fn default() -> Self {
        Self {
            name: "QuickDesktop".into(),
            x: 120,
            y: 80,
            w: 400,
            h: 300,
            collapsed: false,
            vertical: false,
            items: vec![],
            size: 32,
        }
    }
}

fn enabled() -> bool {
    true
}
impl Default for State {
    fn default() -> Self {
        Self {
            groups: vec![Group::default()],
            light: false,
            locked: false,
            magnets: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Layout {
    version: u64,
    state: State,
}

fn path() -> io::Result<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .filter(|s| !s.is_empty())
        .map(|s| PathBuf::from(s).join("QuickDesktop").join("layout.json"))
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "Missing LOCALAPPDATA"))
}

fn decode(data: &[u8]) -> io::Result<State> {
    let json: serde_json::Value = serde_json::from_slice(data)?;
    let state: State = match json.get("version") {
        None => serde_json::from_value(json)?, // Legacy unversioned layout.
        Some(v) if v.as_u64() == Some(1) => serde_json::from_value::<Layout>(json)?.state,
        Some(_) => {
            return Err(io::Error::new(
                ErrorKind::Unsupported,
                "Unknown layout version",
            ))
        }
    };
    for g in &state.groups {
        if !(1..=32768).contains(&g.w)
            || !(1..=32768).contains(&g.h)
            || !(1..=256).contains(&g.size)
            || g.x.unsigned_abs() > 1_000_000
            || g.y.unsigned_abs() > 1_000_000
        {
            return Err(io::Error::new(ErrorKind::InvalidData, "Invalid geometry"));
        }
    }
    Ok(state)
}

// Keep staging files on the destination volume. Never truncate a live layout.
fn replace(file: &Path, data: &[u8]) -> io::Result<()> {
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut writer = fs::File::create(&temp)?;
    writer.write_all(data)?;
    writer.sync_all()?;
    drop(writer);
    fs::rename(temp, file)
}

impl State {
    pub fn load() -> Self {
        path().map(|p| Self::read(&p)).unwrap_or_default()
    }

    fn read(file: &Path) -> Self {
        [file.to_owned(), file.with_extension("bak")]
            .into_iter()
            .find_map(|p| decode(&fs::read(p).ok()?).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(&path()?)
    }

    fn write(&self, file: &Path) -> io::Result<()> {
        let data = serde_json::to_vec_pretty(&Layout {
            version: 1,
            state: self.clone(),
        })?;
        decode(&data)?;
        fs::create_dir_all(file.parent().unwrap())?;
        let backup = file.with_extension("bak");
        match fs::read(file) {
            Ok(old) => match decode(&old) {
                Ok(_) => replace(&backup, &old)?,
                Err(e) if e.kind() == ErrorKind::Unsupported => return Err(e),
                Err(_) => {
                    // Retain the last working backup after a recovery.
                    decode(&fs::read(&backup)?)?;
                }
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {
                if !backup.try_exists()? {
                    replace(&backup, &data)?;
                }
            }
            Err(e) => return Err(e),
        }
        replace(file, &data)
    }

    pub fn add(&mut self, to: usize, paths: Vec<PathBuf>) {
        if to >= self.groups.len() {
            return;
        }
        for (i, group) in self.groups.iter_mut().enumerate() {
            if i != to {
                group.items.retain(|p| !paths.contains(p));
            }
        }
        let dest = &mut self.groups[to].items;
        for p in paths {
            if !dest.contains(&p) {
                dest.push(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_is_virtual_and_unique() {
        let mut s = State::default();
        s.groups.push(Group::default());
        s.add(0, vec!["a".into(), "b".into()]);
        s.add(5, vec!["a".into()]);
        assert_eq!(s.groups[0].items.len(), 2);
        s.add(1, vec!["b".into(), "a".into(), "b".into()]);
        assert!(s.groups[0].items.is_empty());
        assert_eq!(s.groups[1].items, [PathBuf::from("b"), PathBuf::from("a")]);
    }

    #[test]
    fn restart_recovery_and_version_guard() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("quickdesktop-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let p = dir.join("layout.json");
        let mut s = State::default();
        s.groups[0].collapsed = true;
        s.groups[0].x = -500;
        s.groups[0].name = "Игры".into();
        s.write(&p)?;
        let recovered = State::read(&p);
        assert!(recovered.groups[0].collapsed);
        assert_eq!(recovered.groups[0].x, -500);
        s.groups.clear();
        s.write(&p)?;
        assert!(State::read(&p).groups.is_empty());
        fs::write(&p, b"{")?;
        assert_eq!(State::read(&p).groups[0].name, "Игры");
        s.write(&p)?;
        let future = br#"{"version":2}"#;
        fs::write(&p, future)?;
        assert_eq!(s.write(&p).unwrap_err().kind(), ErrorKind::Unsupported);
        assert_eq!(fs::read(&p)?, future);
        fs::remove_dir_all(dir)
    }
}
