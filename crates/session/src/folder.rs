//! A folder that a session could write, by its open handle. Each step goes from the open folder to a name in it and follows no
//! link. So a program that is left over can change a folder into a link at any moment, and nothing outside is reached.
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, mkdirat, openat, readlinkat, renameat, statat, unlinkat};
use rustix::io::Errno;

const FOLDER: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);
const FILE: OFlags = OFlags::NOFOLLOW.union(OFlags::NONBLOCK).union(OFlags::CLOEXEC);

pub(crate) struct Folder(OwnedFd);

/// What stands under a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stands {
    Nothing,
    Folder,
    /// Its size, and how many names it has.
    File(u64, u64),
    /// Where it leads.
    Link(OsString),
    /// A device, a pipe or a socket.
    Other,
}

impl Folder {
    /// The folder at a path whose upper part no session can write.
    pub fn at(path: &Path) -> io::Result<Folder> {
        Ok(Folder(openat(CWD, path, FOLDER, Mode::empty())?))
    }

    pub fn inner(&self, name: &OsStr) -> io::Result<Folder> {
        Ok(Folder(openat(&self.0, name, FOLDER, Mode::empty())?))
    }

    /// The folder above a path in this one, and the last name. A link on the way is an error.
    pub fn above<'a>(&self, path: &'a Path) -> io::Result<(Folder, &'a OsStr)> {
        let mut at = self.inner(OsStr::new("."))?;
        let mut parts = path.components().peekable();
        while let Some(part) = parts.next() {
            let Component::Normal(part) = part else { break };
            if parts.peek().is_none() {
                return Ok((at, part));
            }
            at = at.inner(part)?;
        }
        Err(io::Error::new(ErrorKind::InvalidInput, "no path inside the folder"))
    }

    pub fn stands(&self, name: &OsStr) -> io::Result<Stands> {
        let about = match statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW) {
            Err(Errno::NOENT) => return Ok(Stands::Nothing),
            about => about?,
        };
        Ok(match FileType::from_raw_mode(about.st_mode) {
            FileType::Directory => Stands::Folder,
            #[allow(clippy::unnecessary_cast)] // the two processors have another type for the second
            FileType::RegularFile => Stands::File(about.st_size as u64, about.st_nlink as u64),
            FileType::Symlink => Stands::Link(OsString::from_vec(readlinkat(&self.0, name, Vec::new())?.into_bytes())),
            _ => Stands::Other,
        })
    }

    /// The names in the folder, in order.
    pub fn names(&self) -> io::Result<Vec<OsString>> {
        let mut names = Vec::new();
        for entry in Dir::read_from(&self.0)? {
            let entry = entry?;
            let name = entry.file_name().to_bytes();
            if name != b"." && name != b".." {
                names.push(OsStr::from_bytes(name).to_os_string());
            }
        }
        names.sort();
        Ok(names)
    }

    /// Open a file to read it.
    pub fn open(&self, name: &OsStr) -> io::Result<File> {
        Ok(openat(&self.0, name, OFlags::RDONLY.union(FILE), Mode::empty())?.into())
    }

    /// The bytes of a plain file, None when there is none or it is larger than `most`. A file with a second name counts as
    /// none: that name could be the one of a file of the person.
    pub fn read(&self, name: &OsStr, most: u64) -> Option<Vec<u8>> {
        let mut file = self.open(name).ok()?;
        let about = file.metadata().ok().filter(|about| about.is_file() && about.nlink() == 1 && about.len() <= most)?;
        let mut bytes = Vec::with_capacity(about.len().try_into().ok()?);
        (&mut file).take(most).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Write into the file that is there: the sandbox of a program that is left over holds this very file, and a new one under
    /// the name would be free of that. What is no plain file is replaced.
    pub fn write(&self, name: &OsStr, content: &[u8]) -> io::Result<()> {
        if let Ok(there) = openat(&self.0, name, OFlags::WRONLY.union(FILE), Mode::empty()) {
            let mut there = File::from(there);
            let about = there.metadata()?;
            if about.is_file() && about.nlink() == 1 {
                there.set_len(0)?;
                return there.write_all(content);
            }
        }
        let part = format!(".pulsar-{}", std::process::id());
        let new = OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::CREATE | OFlags::EXCL;
        File::from(openat(&self.0, &part, new, Mode::from_raw_mode(0o600))?).write_all(content)?;
        Ok(renameat(&self.0, &part, &self.0, name)?)
    }

    /// A new file. Nothing may stand under its name.
    pub fn create(&self, name: &OsStr, mode: u32) -> io::Result<File> {
        let new = OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::CREATE | OFlags::EXCL;
        Ok(openat(&self.0, name, new, Mode::from_raw_mode(mode))?.into())
    }

    pub fn make(&self, name: &OsStr) -> io::Result<()> {
        Ok(mkdirat(&self.0, name, Mode::from_raw_mode(0o777))?)
    }

    /// Take away what stands under a name. Of a link only the link goes, also inside a folder.
    pub fn remove(&self, name: &OsStr) -> io::Result<()> {
        match self.stands(name)? {
            Stands::Nothing => Ok(()),
            Stands::Folder => fs::remove_dir_all(Path::new("/proc/self/fd").join(self.0.as_raw_fd().to_string()).join(name)),
            _ => Ok(unlinkat(&self.0, name, AtFlags::empty())?),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_write_follows_no_link() {
        let around = tempfile::tempdir().expect("a folder");
        let (theirs, inside) = (around.path().join("theirs"), around.path().join("inside"));
        fs::create_dir(&inside).expect("a folder");
        fs::write(&theirs, "theirs").expect("a file");
        symlink(&theirs, inside.join("linked")).expect("a link");
        fs::write(inside.join("plain"), "old").expect("a file");
        let folder = Folder::at(&inside).expect("it opens");
        for name in ["plain", "linked"] {
            folder.write(OsStr::new(name), b"new").expect("written");
            assert_eq!(fs::read_to_string(inside.join(name)).expect("it"), "new", "{name}");
        }
        assert_eq!(fs::read_to_string(&theirs).expect("it"), "theirs");
    }
}
