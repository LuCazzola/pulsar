//! Paths that were followed to their end, and files that a session could have replaced by a link.
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use rustix::fs::{CWD, FileType, Mode, OFlags, fstat, openat};

use crate::{Refused, Result, refuse};

/// Where things are on this computer. The program fills it in from its environment.
#[derive(Debug, Clone)]
pub struct Places {
    pub home: PathBuf,
    /// What the runner keeps: records, clones, and the folder of each session with its login.
    pub state: PathBuf,
    /// The session's own folder for temporary files.
    pub temporary: PathBuf,
}

/// An absolute path with no link and no `..` in it. Only such a path is compared with another. Its end need not be there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Real(PathBuf);

impl Real {
    pub fn of(path: &Path) -> Result<Real> {
        if !path.is_absolute() {
            return Err(Refused::unchecked(format!("{} is no whole path", path.display())));
        }
        let parts = |path: &Path| path.components().rev().map(|part| part.as_os_str().to_os_string()).collect::<Vec<OsString>>();
        let (mut at, mut left, mut links) = (PathBuf::from("/"), parts(path), 0);
        while let Some(part) = left.pop() {
            match Path::new(&part).components().next() {
                Some(Component::RootDir) => at = "/".into(),
                Some(Component::ParentDir) => drop(at.pop()),
                Some(Component::Normal(name)) => {
                    let next = at.join(name);
                    match fs::symlink_metadata(&next) {
                        Ok(about) if about.is_symlink() => {
                            links += 1;
                            let to = fs::read_link(&next).map_err(|error| fault(&next, error))?;
                            if links > 40 {
                                return Err(fault(path, "its links have no end"));
                            }
                            left.extend(parts(&to)); // the root comes first when the link is absolute
                        }
                        Ok(_) => at = next,
                        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => at = next,
                        Err(error) => return Err(fault(&next, error)),
                    }
                }
                _ => {}
            }
        }
        Ok(Real(at))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Whether it is this place, or lies in it.
    pub fn is_in(&self, place: &Real) -> bool {
        self.0.starts_with(&place.0)
    }
}

fn fault(path: &Path, what: impl std::fmt::Display) -> Refused {
    Refused::unchecked(format!("{}: {what}", path.display()))
}

impl Places {
    /// A path as somebody wrote it, from this folder.
    pub fn from(&self, folder: &Path, written: &str) -> Result<PathBuf> {
        Ok(match written.strip_prefix('~') {
            Some("") => self.home.clone(),
            Some(rest) if rest.starts_with('/') => self.home.join(rest.trim_start_matches('/')),
            Some(_) => return refuse(format!("{written} begins with `~`: write the whole path")),
            None => folder.join(written),
        })
    }
}

/// `cd ..` as the shell does it: the name before goes away, also when it is a link.
pub fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out
}

/// The bytes of the plain file `name` in a folder that a session could write, or None. No part of the path below `folder` is
/// a link, and the file has one name only, so it is never a file from somewhere else.
pub fn plain_file(folder: &Path, name: &str, most: u64) -> Option<Vec<u8>> {
    let there = OFlags::RDONLY | OFlags::CLOEXEC;
    let mut at = openat(CWD, folder, there | OFlags::DIRECTORY, Mode::empty()).ok()?;
    let (above, last) = name.rsplit_once('/').unwrap_or(("", name));
    for part in above.split('/').filter(|part| !part.is_empty()) {
        at = openat(&at, part, there | OFlags::DIRECTORY | OFlags::NOFOLLOW, Mode::empty()).ok()?;
    }
    let file = openat(&at, last, there | OFlags::NOFOLLOW | OFlags::NONBLOCK, Mode::empty()).ok()?;
    let about = fstat(&file).ok()?;
    let plain = FileType::from_raw_mode(about.st_mode) == FileType::RegularFile && about.st_nlink == 1;
    if !plain || u64::try_from(about.st_size).ok()? > most {
        return None;
    }
    let mut bytes = Vec::new();
    File::from(file).take(most).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_path_is_followed_to_its_end() {
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path().canonicalize().expect("its real path");
        fs::create_dir_all(top.join("a/b")).expect("folders");
        symlink("a/b", top.join("near")).expect("a link");
        symlink(&top, top.join("a/b/up")).expect("a link");
        symlink("round", top.join("round")).expect("a link");
        let real = |path: &str| Real::of(&top.join(path)).map(|real| real.0);
        assert_eq!(real("near/new/x"), Ok(top.join("a/b/new/x")));
        assert_eq!(real("near/../x"), Ok(top.join("a/x")), "`..` counts from where the link leads");
        assert_eq!(real("near/up/a/./c"), Ok(top.join("a/c")));
        assert_eq!(real("gone/../../x"), Ok(top.parent().expect("above").join("x")));
        assert!(real("round/x").is_err());
        assert!(Real::of(Path::new("a")).is_err());
        assert!(!Real(top.join("ab")).is_in(&Real(top.join("a"))), "a name that begins the same is another place");
    }

    #[test]
    fn a_link_is_no_plain_file() {
        let made = tempfile::tempdir().expect("a folder");
        let top = made.path();
        fs::create_dir(top.join("in")).expect("a folder");
        fs::write(top.join("in/file"), "text").expect("a file");
        symlink("in", top.join("way")).expect("a link");
        symlink("in/file", top.join("link")).expect("a link");
        assert_eq!(plain_file(top, "in/file", 100).as_deref(), Some(&b"text"[..]));
        for name in ["way/file", "link", "in", "gone", "in/file/x"] {
            assert_eq!(plain_file(top, name, 100), None, "{name}");
        }
        assert_eq!(plain_file(top, "in/file", 3), None, "it is too long");
        fs::hard_link(top.join("in/file"), top.join("second")).expect("a second name");
        assert_eq!(plain_file(top, "second", 100), None);
    }
}
