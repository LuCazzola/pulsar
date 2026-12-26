//! Files that can be damaged, and that a stop in the middle must not break.
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::Value;

use crate::{Computer, Fault, Result, Table};

/// Replace a file in one step: who reads it at that moment sees the old one or the new one. A link at `path` is replaced
/// and never followed. The file keeps its mode.
pub fn write_whole(path: &Path, content: &str) -> Result<()> {
    write_bytes(path, content.as_bytes())
}

/// The same for a file that is no text.
pub fn write_bytes(path: &Path, content: &[u8]) -> Result<()> {
    let mode = fs::symlink_metadata(path).ok().filter(fs::Metadata::is_file).map(|about| about.permissions().mode() & 0o7777);
    replace(path, content, 0o666, mode)
}

/// The same for a key: only its owner reads it, from its first byte, whatever the umask is and the old file was.
pub fn write_private(path: &Path, content: &str) -> Result<()> {
    replace(path, content.as_bytes(), 0o600, Some(0o600))
}

/// The new file starts with the mode `first`, and takes the mode `mode` before it has its name.
fn replace(path: &Path, content: &[u8], first: u32, mode: Option<u32>) -> Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let folder = path.parent().ok_or_else(|| Fault::at(path, "is no file"))?;
    fs::create_dir_all(folder).map_err(|error| Fault::at(folder, error))?;
    let name = path.file_name().map(|name| name.to_string_lossy().chars().take(40).collect::<String>()).unwrap_or_default();
    // A new name, never one that is there: `create_new` follows no link.
    let (part, mut file) = loop {
        let part = folder.join(format!(".{name}.{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        match OpenOptions::new().write(true).create_new(true).mode(first).open(&part) {
            Ok(file) => break (part, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(Fault::at(path, error)),
        }
    };
    let written = file
        .write_all(content)
        .and_then(|()| mode.map_or(Ok(()), |mode| file.set_permissions(fs::Permissions::from_mode(mode))))
        .and_then(|()| fs::rename(&part, path));
    written.map_err(|error| {
        let _ = fs::remove_file(&part);
        Fault::at(path, error)
    })
}

/// The first link on the way from `folder` to `name` in it, the file itself too.
pub fn link_in(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    Path::new(name)
        .components()
        .map(|part| {
            at.push(part);
            at.clone()
        })
        .find(|at| at.is_symlink())
}

/// Replace the file `name` in a checkout. A repository can hold a link under any name, and a write through it would land
/// wherever the link leads. So a link on the way is a fault, and nothing is written.
pub fn write_inside(folder: &Path, name: &str, content: &str) -> Result<()> {
    if let Some(link) = link_in(folder, name) {
        return Err(Fault::at(&link, "is a link, so nothing was written: put a plain file or folder there"));
    }
    write_whole(&folder.join(name), content)
}

/// Take a file away. One that is not there is no fault.
pub fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(Fault::at(path, error)),
        _ => Ok(()),
    }
}

/// The text of a file, None when there is none.
pub fn text(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| Fault::at(path, "is no text in UTF-8")),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(Fault::at(path, error)),
    }
}

/// The JSON object in a file. None when there is no file.
pub fn object(path: &Path) -> Result<Option<Table>> {
    let Some(text) = text(path)? else { return Ok(None) };
    match serde_json::from_str(&text) {
        Ok(Value::Object(table)) => Ok(Some(table)),
        Ok(_) => Err(Fault::at(path, "is damaged: it holds no JSON object")),
        Err(error) => Err(Fault::at(path, format!("is damaged: {error}"))),
    }
}

/// The same for a note that the program can do without: a damaged one counts as empty.
pub fn note(path: &Path) -> Table {
    object(path).ok().flatten().unwrap_or_default()
}

/// The files of a folder with this ending, sorted. A folder that is not there has none.
pub fn with_ending(folder: &Path, ending: &str) -> Vec<PathBuf> {
    let there = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut found: Vec<PathBuf> = there.filter(|path| path.extension().is_some_and(|its| its == ending)).collect();
    found.sort();
    found
}

/// A lock of this computer, held until it is dropped or the process ends. None when another process has it and `wait` is off.
pub fn lock(computer: &Computer, name: &str, wait: bool) -> Result<Option<File>> {
    lock_at(&computer.state.join("locks").join(name), wait)
}

pub fn lock_at(path: &Path, wait: bool) -> Result<Option<File>> {
    let folder = path.parent().ok_or_else(|| Fault::at(path, "is no file"))?;
    fs::create_dir_all(folder).map_err(|error| Fault::at(folder, error))?;
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(path).map_err(|error| Fault::at(path, error))?;
    if wait {
        file.lock().map_err(|error| Fault::at(path, error))?;
        return Ok(Some(file));
    }
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(Fault::at(path, error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_replaced_and_not_followed() {
        let folder = tempfile::tempdir().expect("a folder");
        let (link, theirs) = (folder.path().join("link"), folder.path().join("theirs"));
        fs::write(&theirs, "theirs").expect("a file");
        std::os::unix::fs::symlink(&theirs, &link).expect("a link");
        write_whole(&link, "mine").expect("it is written");
        assert_eq!((fs::read_to_string(&theirs).expect("it"), fs::read_to_string(&link).expect("it")), ("theirs".into(), "mine".into()));
        assert_eq!(fs::read_dir(folder.path()).expect("it").count(), 2, "a part of the write stays behind");
    }

    /// A repository can hold links under the names that a part of a write could get.
    #[test]
    fn a_link_at_the_name_of_a_part_is_not_followed() {
        let folder = tempfile::tempdir().expect("a folder");
        let (file, theirs) = (folder.path().join("a"), folder.path().join("theirs"));
        fs::write(&theirs, "theirs").expect("a file");
        // The other cases of this process count on too, so many names are taken.
        let links: Vec<_> = (0..1000).map(|count| folder.path().join(format!(".a.{}-{count}", std::process::id()))).collect();
        links.iter().for_each(|link| std::os::unix::fs::symlink(&theirs, link).expect("a link"));
        write_whole(&file, "mine").expect("it is written");
        assert_eq!((fs::read_to_string(&theirs).expect("it"), fs::read_to_string(&file).expect("it")), ("theirs".into(), "mine".into()));
        assert!(file.symlink_metadata().expect("it").is_file() && links.iter().all(|link| link.is_symlink()));
    }

    /// The write itself fails, after the new file is there: a process that may make no file longer than nothing runs this
    /// case a second time.
    #[test]
    fn a_write_that_fails_leaves_the_old_file_and_nothing_else() {
        const AT: &str = "PULSAR_TEST_NO_ROOM";
        if let Some(path) = std::env::var_os(AT) {
            assert!(write_whole(Path::new(&path), "new").is_err(), "there was room");
            return;
        }
        let folder = tempfile::tempdir().expect("a folder");
        let old = folder.path().join("a");
        fs::write(&old, "old").expect("a file");
        let case = "files::tests::a_write_that_fails_leaves_the_old_file_and_nothing_else";
        // With the signal ignored, a write past the limit is an error and does not end the process.
        let ran = std::process::Command::new("sh")
            .args(["-c", "trap '' XFSZ && ulimit -f 0 && exec \"$0\" \"$@\""])
            .arg(std::env::current_exe().expect("this program"))
            .args(["--exact", case])
            .env(AT, &old)
            .output()
            .expect("a shell");
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{ran:?}");
        assert_eq!(fs::read_to_string(&old).expect("it"), "old");
        assert_eq!(fs::read_dir(folder.path()).expect("it").count(), 1, "a part of the write stays behind");
    }
}
