//! The release that a plugin names, from 0.4.0 on: its version, and the SHA-256 of the program for each processor.
//!
//! The plugin holds no program. It holds this file, `.claude-plugin/release`, and `release/installer.sh` reads the same one:
//!
//! ```text
//! version 0.4.0
//! <64 hex digits> pulsar-aarch64-linux
//! <64 hex digits> pulsar-x86_64-linux
//! ```
//!
//! The file leads to one address for each name, on pulsar's own release page. A download counts only with the digest of
//! this file, so no other place and no changed byte can bring a program.
use std::fs;
use std::path::Path;

use ring::digest::{SHA256, digest};

use crate::computer::variable;
use crate::version::Version;
use crate::{Fault, Result, fail};

/// Where the plugin has it, from the plugin's folder.
pub const FILE: &str = ".claude-plugin/release";

/// Bring the whole file at an address. The caller has the network: this crate has none.
pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>>;

#[derive(Debug)]
pub struct Release {
    pub version: Version,
    /// The name of a file of the release, and its digest in small hex digits.
    digests: Vec<(String, String)>,
}

/// The file of a release for the processor of this computer.
pub fn name() -> String {
    format!("pulsar-{}-linux", std::env::consts::ARCH)
}

impl Release {
    /// A line in another form is a fault: a file that is read in part could name an old program.
    pub fn read(path: &Path) -> Result<Release> {
        let text = fs::read_to_string(path).map_err(|error| Fault::at(path, error))?;
        let (mut version, mut digests) = (None, Vec::new());
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')) {
            let words: Vec<&str> = line.split_whitespace().collect();
            match words[..] {
                ["version", said] if version.is_none() => {
                    let named = Version::of(said).ok_or_else(|| Fault::at(path, "names a version that is none"))?;
                    version = Some(named);
                }
                [sum, file] if sum.len() == 64 && sum.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) => {
                    digests.push((file.to_string(), sum.to_string()));
                }
                _ => return Err(Fault::at(path, format!("has a line that is no version and no digest: {}", crate::text::cut(line, 80)))),
            }
        }
        match version {
            Some(version) => Ok(Release { version, digests }),
            None => Err(Fault::at(path, "names no version")),
        }
    }

    /// The digest of this computer's program. Without one nothing is downloaded.
    fn sum(&self) -> Result<&str> {
        let name = name();
        let mut found = self.digests.iter().filter(|(file, _)| *file == name);
        match (found.next(), found.next()) {
            (Some((_, sum)), None) => Ok(sum),
            _ => fail(format!("the release {} has not exactly one digest for {name}, so it is not installed", self.version)),
        }
    }

    /// Whether these bytes are the program of this release.
    pub fn is(&self, program: &[u8]) -> bool {
        let said: String = digest(&SHA256, program).as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        self.sum().is_ok_and(|sum| sum == said)
    }

    /// The program of this release, from its page, or a fault. `PULSAR_SITE` names another page for a test: the digest
    /// holds there too.
    pub fn program(&self, fetch: Fetch) -> Result<Vec<u8>> {
        self.sum()?;
        let site = variable("PULSAR_SITE").unwrap_or_else(|| "https://github.com/LuCazzola/pulsar".into());
        let address = format!("{}/releases/download/v{}/{}", site.trim_end_matches('/'), self.version, name());
        let program = fetch(&address)?;
        if !self.is(&program) {
            return fail(format!("{address} is not the program that the release {} names: its digest is another", self.version));
        }
        Ok(program)
    }
}
