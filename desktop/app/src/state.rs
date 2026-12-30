//! The small files The Gate keeps. Each is written whole or not at all, by one writer at a time, and
//! one that cannot be read is kept aside, never written over.

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    PathBuf::from(name)
}

/// Held until dropped. It works between the window and the server, not only between threads.
fn lock(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = File::options().create(true).append(true).open(beside(path, ".lock"))?;
    file.lock()?;
    Ok(file)
}

/// What the file holds, or the default if there is none. A damaged file is moved aside. An error
/// means the file is there and must not be written over. Call with the lock held.
fn open<T: DeserializeOwned + Default>(path: &Path) -> Result<T, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(value),
        Err(why) => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let aside = beside(path, &format!(".unreadable-{now}"));
            std::fs::rename(path, &aside).map_err(|e| format!("{}: {e}", path.display()))?;
            eprintln!("the-gate: {} could not be read ({why}); kept as {}", path.display(), aside.display());
            Ok(T::default())
        }
    }
}

pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    // Files are replaced in one step, so a plain read never sees half of one.
    if let Some(value) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return value;
    }
    if !path.exists() {
        return T::default();
    }
    lock(path).ok().and_then(|_held| open(path).ok()).unwrap_or_default()
}

/// Reads, changes and writes the file as one step.
pub fn update<T: DeserializeOwned + Serialize + Default>(path: &Path, edit: impl FnOnce(&mut T)) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let _held = lock(path).map_err(failed)?;
    let mut value = open(path)?;
    edit(&mut value);
    let text = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    let temporary = beside(path, &format!(".new-{}", std::process::id()));
    File::create(&temporary)
        .and_then(|mut file| file.write_all(&text).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn nothing_is_lost() {
        let dir = std::env::temp_dir().join(format!("gate-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("sub/list.json");
        type List = HashMap<String, u32>;
        assert!(read::<List>(&file).is_empty());
        // Writers at the same time each keep what the others wrote.
        std::thread::scope(|scope| {
            for i in 0..16 {
                let file = &file;
                scope.spawn(move || update::<List>(file, |all| { all.insert(i.to_string(), i); }).unwrap());
            }
        });
        assert_eq!(read::<List>(&file).len(), 16);
        std::fs::write(&file, "{\"half").unwrap();
        update::<List>(&file, |all| { all.insert("new".into(), 1); }).unwrap();
        assert_eq!(read::<List>(&file).len(), 1);
        let aside: Vec<_> = std::fs::read_dir(file.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".unreadable-")).collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read_to_string(aside[0].path()).unwrap(), "{\"half");
        // What cannot be opened at all is left as it is.
        std::fs::create_dir_all(dir.join("folder.json")).unwrap();
        assert!(update::<List>(&dir.join("folder.json"), |_| ()).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
