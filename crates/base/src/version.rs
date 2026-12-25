//! The version of a program, and which of two is newer.
use std::fmt;

/// In the order of Semantic Versioning: `0.4.0-dev` comes before `0.4.0`, and `0.4.0-rc.9` before `0.4.0-rc.10`.
///
/// It holds letters, digits, `.` and `-` only, so it can be part of a file's name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    numbers: [u64; 3],
    /// What it is before its release. The order of the two is the order of the versions.
    stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Before(Vec<Part>),
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Number(u64),
    Word(String),
}

impl Version {
    /// None for a text that is no version.
    pub fn of(text: &str) -> Option<Version> {
        let (numbers, before) = text.split_once('-').map_or((text, None), |(numbers, before)| (numbers, Some(before)));
        let numbers: Vec<u64> = numbers.split('.').map(number).collect::<Option<_>>()?;
        let stage = match before {
            None => Stage::Released,
            Some(parts) => Stage::Before(parts.split('.').map(part).collect::<Option<_>>()?),
        };
        Some(Version { numbers: numbers.try_into().ok()?, stage })
    }

    /// The version of the program that runs.
    pub fn mine() -> Version {
        Version::of(env!("CARGO_PKG_VERSION")).expect("Cargo takes no other version")
    }
}

fn number(text: &str) -> Option<u64> {
    text.bytes().all(|c| c.is_ascii_digit()).then(|| text.parse().ok()).flatten()
}

fn part(text: &str) -> Option<Part> {
    let word = !text.is_empty() && text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    number(text).map(Part::Number).or_else(|| word.then(|| Part::Word(text.into())))
}

impl fmt::Display for Version {
    fn fmt(&self, to: &mut fmt::Formatter) -> fmt::Result {
        let [major, minor, patch] = self.numbers;
        write!(to, "{major}.{minor}.{patch}")?;
        let Stage::Before(parts) = &self.stage else { return Ok(()) };
        for (at, part) in parts.iter().enumerate() {
            to.write_str(if at == 0 { "-" } else { "." })?;
            match part {
                Part::Number(number) => write!(to, "{number}")?,
                Part::Word(word) => to.write_str(word)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_have_an_order_and_nothing_else_is_one() {
        let ordered = ["0.3.22", "0.4.0-2", "0.4.0-dev", "0.4.0-rc", "0.4.0-rc.9", "0.4.0-rc.10", "0.4.0", "0.10.0", "99.0.0"];
        let read: Vec<Version> = ordered.iter().map(|text| Version::of(text).expect("a version")).collect();
        assert!(read.is_sorted_by(|one, next| one < next), "{read:?}");
        assert_eq!(read.iter().map(Version::to_string).collect::<Vec<_>>(), ordered);
        for text in ["", "1.2", "1.2.3.4", "1.2.x", "+1.2.3", "1.2.3-", "1.2.3-a..b", "1.2.3-../x", "1.2.3 ", "99999999999999999999.0.0"] {
            assert_eq!(Version::of(text), None, "{text:?}");
        }
        assert_eq!(Version::mine().to_string(), env!("CARGO_PKG_VERSION"));
    }
}
