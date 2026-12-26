//! What came back from a place, taken as the work of an enemy: plain files alone, under names that lead nowhere else, up to a
//! limit, with no link and no right to run. Then the private words are cut out, or the file is held back.
use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use base::text::printable;
use rustix::io::Errno;
use tar::{Archive, EntryType, PaxExtensions};

use crate::names::Names;

const FILES_MOST: u64 = 50_000;
const DEEP: usize = 30;
/// The longest name of one folder or file, in bytes.
const NAME_BYTES: usize = 200;
/// A text up to this size is cleaned. A larger one is held back when it names something private.
const TEXT_MOST: u64 = 20_000_000;
/// A long name or an extra header is read into the memory whole.
const HEADER_MOST: u64 = 100_000;

/// Why nothing of an archive is taken.
#[derive(Debug)]
pub enum Unsafe {
    /// In words of ours.
    Refused(String),
    /// It ends too early, or has another form.
    Broken,
    /// Something went wrong on this computer.
    Here(io::Error),
}

impl fmt::Display for Unsafe {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Unsafe::Refused(why) => to.write_str(why),
            Unsafe::Broken => to.write_str("they are no whole archive"),
            Unsafe::Here(error) => error.fmt(to),
        }
    }
}

#[derive(Debug, Default)]
pub struct Taken {
    pub files: u64,
    /// What was not taken, without private words.
    pub left: Vec<String>,
    /// The files that name something private.
    pub held: Vec<String>,
}

/// An empty folder here, whatever stood there. A link goes, and what it led to stays.
fn new_folder(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(about) if about.is_dir() => fs::remove_dir_all(path)?,
        Ok(_) => fs::remove_file(path)?,
        Err(_) => {}
    }
    DirBuilder::new().mode(0o700).create(path)
}

/// A safe path inside the results. None for a name that leads out, or that a terminal would not show as it is.
fn path_in(name: &[u8]) -> Option<PathBuf> {
    let name = std::str::from_utf8(name).ok()?;
    let parts: Vec<&str> = name.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    let good = |part: &&str| *part != ".." && printable(part) && !part.contains('\\') && part.len() <= NAME_BYTES;
    let inside = !name.starts_with('/') && !parts.is_empty() && parts.len() <= DEEP && parts.iter().all(good);
    inside.then(|| parts.iter().collect())
}

/// The words of a header that holds only a name or more settings.
fn header(entry: &mut impl Read, size: u64) -> Result<Vec<u8>, Unsafe> {
    if size > HEADER_MOST {
        return Err(Unsafe::Broken);
    }
    let mut words = Vec::new();
    entry.take(HEADER_MOST).read_to_end(&mut words).map_err(|_| Unsafe::Broken)?;
    if words.len() as u64 == size { Ok(words) } else { Err(Unsafe::Broken) }
}

/// Write the files of `archive` into the new `folder`, with no private word in them. The held ones go into `held/` beside it.
pub fn unpack(archive: File, folder: &Path, names: &Names, most: u64) -> Result<Taken, Unsafe> {
    let held_in = folder.with_file_name("held");
    new_folder(folder).and_then(|()| new_folder(&held_in)).map_err(Unsafe::Here)?;
    if archive.metadata().map_err(Unsafe::Here)?.len() == 0 {
        return Err(Unsafe::Broken);
    }
    let (mut out, mut total, mut count) = (Taken::default(), 0u64, 0);
    let mut long_name = None;
    let mut archive = Archive::new(io::BufReader::new(archive));
    // Raw: the crate would read a long name of any size into the memory.
    for entry in archive.entries().map_err(|_| Unsafe::Broken)?.raw(true) {
        let mut entry = entry.map_err(|_| Unsafe::Broken)?;
        let (kind, size) = (entry.header().entry_type(), entry.size());
        match kind {
            EntryType::GNULongName => {
                let mut name = header(&mut entry, size)?;
                name.truncate(name.iter().position(|byte| *byte == 0).unwrap_or(name.len()));
                long_name = Some(name);
                continue;
            }
            EntryType::XHeader => {
                let words = header(&mut entry, size)?;
                for setting in PaxExtensions::new(&words) {
                    let setting = setting.map_err(|_| Unsafe::Broken)?;
                    match setting.key_bytes() {
                        b"path" => long_name = Some(setting.value_bytes().to_vec()),
                        // The entry would have another length than its own header says.
                        b"size" => return Err(Unsafe::Broken),
                        _ => {}
                    }
                }
                continue;
            }
            EntryType::GNULongLink | EntryType::XGlobalHeader => {
                header(&mut entry, size)?;
                continue;
            }
            _ => {}
        }
        count += 1;
        if count > FILES_MOST {
            return Err(Unsafe::Refused(format!("the results have more than {FILES_MOST} files")));
        }
        let name = long_name.take().unwrap_or_else(|| entry.header().path_bytes().into_owned());
        if kind.is_dir() || name.iter().all(|byte| b"./".contains(byte)) {
            continue;
        }
        total = total.saturating_add(size);
        if total > most {
            return Err(Unsafe::Refused("the results are larger than the limit of this place".into()));
        }
        let shown = String::from_utf8_lossy(&name).into_owned();
        let plain = path_in(&name).filter(|_| kind.is_file() && names.clean(&shown) == shown);
        let Some(path) = plain else {
            let seen: String = shown.chars().map(|c| if matches!(c, ' '..='~') { c } else { '?' }).collect();
            out.left.push(names.clean(&seen).chars().take(200).collect());
            continue;
        };
        let to = folder.join(path);
        let shown = shown.chars().take(200).collect();
        match take(&mut entry, size, &to, names) {
            Ok(true) => out.files += 1,
            Ok(false) => {
                fs::rename(&to, held_in.join(format!("{}.file", out.held.len()))).map_err(Unsafe::Here)?;
                out.held.push(shown);
            }
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Err(Unsafe::Broken),
            Err(error) if [Errno::NOSPC, Errno::DQUOT, Errno::IO].iter().any(|bad| error.raw_os_error() == Some(bad.raw_os_error())) => {
                return Err(Unsafe::Here(error));
            }
            // The same name twice, a file where a folder must be, a path that is too long: the others still come.
            Err(_) => out.left.push(shown),
        }
    }
    Ok(out)
}

/// Write one file, new and with no right to run, and take the private words out of it. Whether that was possible.
fn take(from: &mut impl Read, size: u64, to: &Path, names: &Names) -> io::Result<bool> {
    if let Some(folder) = to.parent() {
        DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    }
    // `create_new` follows no link and opens no file that is there.
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(to)?;
    if io::copy(from, &mut file)? != size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    file.flush()?;
    if size <= TEXT_MOST {
        let bytes = fs::read(to)?;
        if !bytes.contains(&0)
            && let Ok(text) = String::from_utf8(bytes)
        {
            let clean = names.clean(&text);
            if clean != text {
                fs::write(to, clean)?;
            }
            return Ok(true);
        }
    }
    Ok(!names.in_file(to)?)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;

    /// One entry of an archive, in the form of `ustar`.
    fn entry(name: &str, kind: u8, link: &str, text: &[u8]) -> Vec<u8> {
        let mut head = vec![0u8; 512];
        let mut put = |at: usize, bytes: &[u8]| head[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, name.as_bytes());
        put(100, b"0004777\0");
        put(108, b"0000000\0");
        put(116, b"0000000\0");
        put(124, format!("{:011o}\0", text.len()).as_bytes());
        put(136, b"00000000000\0");
        put(148, b"        ");
        put(156, &[kind]);
        put(157, link.as_bytes());
        put(257, b"ustar\x0000");
        let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        head.extend(text);
        head.resize(head.len().next_multiple_of(512), 0);
        head
    }

    fn unpacked(at: &Path, entries: &[Vec<u8>], most: u64) -> Result<Taken, Unsafe> {
        let mut file = tempfile::tempfile().expect("a file");
        file.write_all(&entries.concat()).and_then(|()| file.write_all(&[0; 1024])).expect("it is written");
        io::Seek::rewind(&mut file).expect("its start");
        let names = Names::new(&["zofia".into(), "anna".into()]).expect("a pattern");
        unpack(file, &at.join("results"), &names, most)
    }

    fn files_in(folder: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for path in fs::read_dir(folder).expect("a folder").flatten().map(|entry| entry.path()) {
            let about = fs::symlink_metadata(&path).expect("it is there");
            assert!(about.is_dir() || about.is_file() && about.mode() & 0o7777 == 0o600, "{} is no plain file", path.display());
            if about.is_dir() { found.extend(files_in(&path)) } else { found.push(path) }
        }
        found.sort();
        found
    }

    /// The archive of the outside case with this name, and more.
    #[test]
    fn an_archive_of_an_enemy_writes_nothing_outside() {
        let case = tempfile::tempdir().expect("a folder");
        let outside = case.path().join("outside");
        fs::create_dir(&outside).expect("a folder");
        let there = outside.display().to_string();
        let (file, hard, link, device, pipe, long, pax) = (b'0', b'1', b'2', b'3', b'6', b'L', b'x');
        let entries = [
            entry("../beside", file, "", b"x"),
            entry("a/../../beside", file, "", b"x"),
            entry(&format!("{there}/absolute"), file, "", b"x"),
            entry("way", link, &there, b""),
            entry("way/through", file, "", b"x"),
            entry("hard", hard, "/etc/passwd", b""),
            entry("disk", device, "", b""),
            entry("pipe", pipe, "", b""),
            entry("good.sh", file, "", b"fine"),
            // The name that counts comes in an entry before it.
            entry("././@LongLink", long, "", format!("{there}/long\0").as_bytes()),
            entry("innocent", file, "", b"x"),
            entry("pax", pax, "", b"18 path=../beside\n"),
            entry("innocent", file, "", b"x"),
            entry("twice", file, "", b"1"),
            entry("twice", file, "", b"2"),
            entry("b\x1b[2J", file, "", b"x"),
            entry("of-zofia", file, "", b"x"),
            entry("letter", file, "", b"by Zofia"),
            entry("binary", file, "", b"\0by zofia"),
        ];
        let taken = unpacked(case.path(), &entries, 1000).expect("the good files come");
        let results = case.path().join("results");
        assert_eq!(files_in(&results), ["good.sh", "letter", "twice", "way/through"].map(|name| results.join(name)));
        assert_eq!(fs::read_to_string(results.join("letter")).ok().as_deref(), Some("by [hidden]"));
        assert_eq!(fs::read_to_string(results.join("twice")).ok().as_deref(), Some("1"));
        assert_eq!((taken.files, taken.left.len(), &taken.held[..]), (4, 12, &["binary".to_string()][..]), "{taken:?}");
        assert!(!taken.left.concat().contains("zofia"), "{taken:?}");
        assert!(files_in(&outside).is_empty() && !case.path().join("beside").exists(), "a file was written outside");
    }

    /// Folders count too, and make no file here.
    #[test]
    fn an_archive_with_too_many_files_is_refused() {
        let case = tempfile::tempdir().expect("a folder");
        let entries = vec![entry("d", b'5', "", b""); 50_001];
        let why = unpacked(case.path(), &entries, 1000).expect_err("it is refused").to_string();
        assert!(why.contains("more than 50000 files"), "{why}");
    }

    #[test]
    fn an_archive_that_is_too_large_or_cut_is_refused() {
        let case = tempfile::tempdir().expect("a folder");
        let refused = |entries: &[Vec<u8>]| unpacked(case.path(), entries, 1000).expect_err("it is refused").to_string();
        let (one, cut) = (entry("a", b'0', "", &[1; 600]), &entry("a", b'0', "", &[1; 5000])[..1024]);
        assert!(refused(&[one, entry("b", b'0', "", &[1; 600])]).contains("larger"));
        assert!(refused(&[entry("long", b'L', "", &[b'n'; 200_000])]).contains("no whole archive"));
        assert!(refused(&[entry("pax", b'x', "", b"10 size=1\n"), entry("a", b'0', "", b"12")]).contains("no whole archive"));
        assert!(refused(&[vec![7; 512]]).contains("no whole archive"));
        let mut file = tempfile::tempfile().expect("a file");
        let names = Names::new(&[]).expect("a pattern");
        let broken = unpack(file.try_clone().expect("the same"), &case.path().join("results"), &names, 9000);
        assert!(matches!(broken, Err(Unsafe::Broken)), "an empty answer is no archive");
        file.write_all(cut).and_then(|()| io::Seek::rewind(&mut file)).expect("it is written");
        let broken = unpack(file, &case.path().join("results"), &names, 9000);
        assert!(matches!(broken, Err(Unsafe::Broken)), "{broken:?}");
    }
}
