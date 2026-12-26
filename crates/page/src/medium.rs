//! A picture or a clip: its type comes from its bytes, never from its name.
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::LazyLock;

use base::text::sha256;
use base::{Fault, Result, fail};
use regex::bytes::Regex;
use rustix::fs::{Mode, OFlags, openat};
use serde::{Serialize, Serializer};

const FILE_MB: u64 = 8;
pub(crate) const FILE_BYTES: u64 = FILE_MB * 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpg,
    Webp,
    Gif,
    Mp4,
    Webm,
}

impl Format {
    const ALL: [Format; 6] = [Format::Png, Format::Jpg, Format::Webp, Format::Gif, Format::Mp4, Format::Webm];

    fn ending(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Webp => "webp",
            Format::Gif => "gif",
            Format::Mp4 => "mp4",
            Format::Webm => "webm",
        }
    }

    pub fn is_video(self) -> bool {
        matches!(self, Format::Mp4 | Format::Webm)
    }

    /// The type that the bytes earn, None for any other content. It walks the structure to the end of the file. So a text
    /// behind the first bytes of a picture is no picture, and neither is half a file.
    fn of(data: &[u8]) -> Result<Option<Format>> {
        let has = |at: usize, sign: &[u8]| data.get(at..).is_some_and(|rest| rest.starts_with(sign));
        let (format, whole) = if has(0, b"\x89PNG\r\n\x1a\n") && has(12, b"IHDR") {
            (Format::Png, png_is_whole(data))
        } else if has(0, b"\xff\xd8\xff") {
            let zeros = data.iter().rev().take_while(|byte| **byte == 0).count();
            (Format::Jpg, data[..data.len() - zeros].ends_with(b"\xff\xd9"))
        } else if has(0, b"GIF87a") || has(0, b"GIF89a") {
            (Format::Gif, data.ends_with(b";"))
        } else if has(0, b"RIFF") && has(8, b"WEBP") {
            let size = data[4..8].iter().rev().fold(0, |size, byte| size << 8 | usize::from(*byte));
            (Format::Webp, size + 8 == data.len())
        } else if has(4, b"ftyp") && [&b"iso"[..], b"mp4", b"avc1", b"M4V ", b"dash", b"MSNV"].iter().any(|brand| has(8, brand)) {
            (Format::Mp4, mp4_is_whole(data)?)
        } else if has(0, b"\x1aE\xdf\xa3") {
            (Format::Webm, webm_is_whole(data).unwrap_or(false))
        } else {
            return Ok(None);
        };
        Ok(whole.then_some(format))
    }
}

/// A whole number of `size` bytes, the highest first. None when the data ends before it.
fn number(data: &[u8], at: usize, size: usize) -> Option<u64> {
    Some(data.get(at..at.checked_add(size)?)?.iter().fold(0, |all, byte| all << 8 | u64::from(*byte)))
}

/// Part after part, up to the one that says it is the last.
fn png_is_whole(data: &[u8]) -> bool {
    let mut at = 8;
    while let (Some(size), Some(kind)) = (number(data, at, 4), data.get(at + 4..at + 8)) {
        at += size as usize + 12; // with its size, its name and its sum
        if kind == b"IEND" {
            return at == data.len();
        }
    }
    false
}

/// Whole boxes from the first byte to the last, with a picture track that a browser plays.
fn mp4_is_whole(data: &[u8]) -> Result<bool> {
    static TRACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s-u)stsd.{12}(.{4})").expect("a pattern of the program"));
    // Any other gives a black picture in a browser, and no error.
    const PLAYS: [&[u8]; 5] = [b"avc1", b"avc3", b"av01", b"vp08", b"vp09"];
    let (mut at, mut movie, mut frames) = (0, &data[..0], false);
    while at < data.len() {
        let left = (data.len() - at) as u64;
        let (Some(size), Some(kind)) = (number(data, at, 4), data.get(at + 4..at + 8)) else { return Ok(false) };
        let (size, head) = match size {
            0 => (left, 8), // up to the end of the file
            1 => match number(data, at + 8, 8) {
                Some(size) => (size, 16),
                None => return Ok(false),
            },
            size => (size, 8),
        };
        if size < head || size > left {
            return Ok(false);
        }
        let (content, end) = (at + head as usize, at + size as usize);
        if kind == b"moov" && movie.is_empty() {
            movie = &data[content..end];
        }
        frames |= kind == b"mdat";
        at = end;
    }
    if movie.is_empty() || !frames {
        return Ok(false);
    }
    if !TRACK.captures_iter(movie).any(|track| PLAYS.contains(&&track[1])) {
        return fail("a browser does not play this video: write it as H.264, VP9 or AV1");
    }
    Ok(true)
}

/// The header of a WebM file, then one segment that ends with the file.
fn webm_is_whole(data: &[u8]) -> Option<bool> {
    static KIND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u)\x42\x82[\x84-\x88]webm").expect("a pattern of the program"));
    /// Where a content begins, and how long it is. A stream that was written live names no length.
    fn size(data: &[u8], at: usize) -> Option<(usize, Option<usize>)> {
        let length = data.get(at)?.leading_zeros() as usize + 1; // the zeros say how many more bytes the number has
        if length > 8 {
            return None;
        }
        let unknown = (1 << (7 * length)) - 1;
        let value = number(data, at, length)? & unknown;
        Some((at + length, (value != unknown).then_some(value as usize)))
    }
    let (start, long) = size(data, 4)?;
    let segment = start.checked_add(long?)?;
    if !KIND.is_match(data.get(start..segment)?) || !data[segment..].starts_with(b"\x18S\x80g") {
        return Some(false);
    }
    let (start, long) = size(data, segment + 4)?;
    Some(long.is_none_or(|long| start.checked_add(long) == Some(data.len())))
}

/// The name under which a file is kept and served: the hash of its content, and the ending of its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileName {
    hash: String,
    format: Format,
}

impl FileName {
    /// None for a text of any other form, such as a path.
    pub fn read(text: &str) -> Option<FileName> {
        let (hash, ending) = text.split_once('.')?;
        let format = Format::ALL.into_iter().find(|format| format.ending() == ending)?;
        let is_hash = hash.len() == 64 && hash.bytes().all(|sign| matches!(sign, b'0'..=b'9' | b'a'..=b'f'));
        is_hash.then(|| FileName { hash: hash.into(), format })
    }

    pub fn is_video(&self) -> bool {
        self.format.is_video()
    }
}

impl fmt::Display for FileName {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        write!(to, "{}.{}", self.hash, self.format.ending())
    }
}

impl Serialize for FileName {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

/// A whole picture or clip that the page can show. Only [`Medium::of`] makes one.
#[derive(Debug)]
pub struct Medium {
    name: FileName,
    bytes: Vec<u8>,
}

impl Medium {
    /// `called` is for the fault alone.
    pub fn of(bytes: Vec<u8>, called: &str) -> Result<Medium> {
        if bytes.len() as u64 > FILE_BYTES {
            return fail(format!("{called} is larger than {FILE_MB} MB: make it smaller or shorter"));
        }
        let Some(format) = Format::of(&bytes)? else {
            return fail(format!("{called} is not a whole png, jpg, webp, gif, mp4 or webm file, whatever its name says"));
        };
        Ok(Medium { name: FileName { hash: sha256(&bytes), format }, bytes })
    }

    pub fn name(&self) -> &FileName {
        &self.name
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// The bytes of a plain file, `most` and one more at most. It is opened once, from the open folder: no link is followed, and a
/// pipe holds nobody up. A second name could be that of a file of the person, so such a file is refused.
pub(crate) fn read_plain(folder: impl AsFd, name: &Path, most: u64) -> Result<Vec<u8>> {
    let called = name.file_name().unwrap_or(name.as_os_str()).to_string_lossy();
    let unread = |error: std::io::Error| Fault::new(format!("{called} cannot be read ({error}); a link is not taken"));
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(openat(folder, name, flags, Mode::empty()).map_err(|error| unread(error.into()))?);
    let about = file.metadata().map_err(unread)?;
    if !about.is_file() || about.nlink() != 1 {
        return fail(format!("{called} is not a plain file with one name"));
    }
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes).map_err(unread)?;
    Ok(bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn part(kind: &[u8], data: &[u8]) -> Vec<u8> {
        [&(data.len() as u32).to_be_bytes()[..], kind, data, &[0; 4]].concat()
    }

    /// Whole for the walk through its parts. Nobody looks into them.
    pub fn png(shade: u8) -> Vec<u8> {
        [b"\x89PNG\r\n\x1a\n".to_vec(), part(b"IHDR", &[0; 13]), part(b"IDAT", &[shade; 20]), part(b"IEND", b"")].concat()
    }

    fn a_box(kind: &[u8], data: &[u8]) -> Vec<u8> {
        [&(data.len() as u32 + 8).to_be_bytes()[..], kind, data].concat()
    }

    fn mp4(brand: &[u8], codec: &[u8]) -> Vec<u8> {
        let track = a_box(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &a_box(codec, &[0; 20])].concat());
        [a_box(b"ftyp", &[brand, &[0, 0, 2, 0]].concat()), a_box(b"moov", &track), a_box(b"mdat", b"frames")].concat()
    }

    fn whole() -> Vec<(Format, Vec<u8>)> {
        vec![
            (Format::Png, png(0)),
            (Format::Jpg, b"\xff\xd8\xff\xe0data\xff\xd9".to_vec()),
            (Format::Gif, b"GIF89a data;".to_vec()),
            (Format::Webp, b"RIFF\x08\0\0\0WEBPdata".to_vec()),
            (Format::Mp4, mp4(b"isom", b"avc1")),
            (Format::Webm, b"\x1aE\xdf\xa3\x87\x42\x82\x84webm\x18S\x80g\x83abc".to_vec()),
        ]
    }

    #[test]
    fn a_type_comes_from_the_whole_file() {
        let of = |data: &[u8]| Format::of(data).expect("no fault");
        for (format, data) in whole() {
            assert_eq!(of(&data), Some(format));
            assert_eq!(of(&[&data[..], b"a secret"].concat()), None, "{format:?}: a text hides behind the end");
            assert_eq!(of(&data[..data.len() - 1]), None, "{format:?}: half a file");
        }
        for data in [
            &b"a secret"[..],
            b"<svg xmlns='http://www.w3.org/2000/svg'/>",
            b"<!doctype html>",
            b"",
            &[&png(0)[..33], b"a secret"].concat(),
            &mp4(b"qt  ", b"avc1"),
            &mp4(b"avif", b"avc1"),
            b"\x1aE\xdf\xa3\x87\x42\x82\x84mkv1\x18S\x80g\x83abc",
        ] {
            assert_eq!(of(data), None, "{}", String::from_utf8_lossy(data));
        }
        let live = [&b"\x1aE\xdf\xa3\x01\0\0\0\0\0\0\x08\x42\x82\x85webm\0\x18S\x80g\x01"[..], &[0xff; 7], b"abc"].concat();
        assert_eq!(of(&live), Some(Format::Webm), "written live, with no length");
        assert!(Format::of(&mp4(b"isom", b"mp4v")).is_err_and(|why| why.to_string().contains("H.264")));
    }

    #[test]
    fn broken_input_is_no_panic() {
        for (_, data) in whole() {
            for at in 0..data.len() {
                let _ = Format::of(&data[..at]);
                for byte in [0, 1, 0x7f, 0x80, 0xff] {
                    for many in [1, 8] {
                        let mut broken = data.clone();
                        broken[at..].iter_mut().take(many).for_each(|there| *there = byte);
                        let _ = Format::of(&broken);
                    }
                }
            }
        }
    }

    #[test]
    fn a_name_is_no_path() {
        let hash = "0123456789abcdef".repeat(4);
        let name = format!("{hash}.png");
        assert_eq!(FileName::read(&name).map(|name| name.to_string()), Some(name.clone()));
        for wrong in ["../session.json", "a.png", &hash, &format!("{hash}.svg"), &format!("{name}\n"), &name.to_uppercase()] {
            assert_eq!(FileName::read(wrong), None, "{wrong}");
        }
    }
}
