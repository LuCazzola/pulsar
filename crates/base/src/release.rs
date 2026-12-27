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
//!
//! Beside it is `release.sig`, the owner's seal over its exact bytes: `ssh-keygen -Y sign`, namespace [`NAMESPACE`]. The
//! file counts only when `ssh-keygen -Y verify` takes the seal for one of the owner's [`KEYS`], so who can write to a
//! repository still cannot name another program. The keys are a part of the program: no variable and no file adds one.
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::computer::variable;
use crate::programs::{answer_to, find};
use crate::text::sha256;
use crate::version::Version;
use crate::{Fault, Result, fail};

/// Where the plugin has it, from the plugin's folder.
pub const FILE: &str = ".claude-plugin/release";

/// The owner's public keys, one a line. Only a test gives others, to the functions themselves.
pub const KEYS: &str = include_str!("../../../release/keys");
/// What a seal is for. A seal that the same key made for another use counts for nothing.
const NAMESPACE: &str = "pulsar-release";
/// The name that the seal is checked under.
const SIGNER: &str = "pulsar-release";

/// Bring the whole file at an address. The caller has the network: this crate has none.
pub type Fetch<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>>;

#[derive(Debug, PartialEq, Eq)]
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
    /// The release that the file at `path` names, when its seal is of one of `keys`. `aside` is a folder of this person
    /// alone, for what `ssh-keygen` reads. The bytes that were checked are the ones that are read.
    ///
    /// A line in another form is a fault: a file that is read in part could name an old program.
    pub fn read(path: &Path, keys: &str, aside: &Path) -> Result<Release> {
        let bytes = fs::read(path).map_err(|error| Fault::at(path, error))?;
        sealed(path, &bytes, keys, aside)?;
        let text = String::from_utf8(bytes).map_err(|_| Fault::at(path, "is no text"))?;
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
        let said = sha256(program);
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

/// A fault unless the file beside `path`, `<name>.sig`, is the seal of one of `keys` over `bytes`.
fn sealed(path: &Path, bytes: &[u8], keys: &str, aside: &Path) -> Result<()> {
    let signers: String = keys
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|key| format!("{SIGNER} namespaces=\"{NAMESPACE}\" {key}\n"))
        .collect();
    if signers.is_empty() {
        return Err(Fault::at(path, "cannot be checked: this program has no key for the owner's seal, so it takes no release"));
    }
    let path_variable = std::env::var_os("PATH").unwrap_or_default();
    let Some(program) = find("ssh-keygen", &path_variable) else {
        return Err(Fault::at(
            path,
            "cannot be checked for the owner's seal: ssh-keygen is missing. Install it (the package openssh-client), then run this again",
        ));
    };
    let seal = path.with_added_extension("sig");
    let seal = fs::read(&seal).ok().filter(|seal| !seal.is_empty()).ok_or_else(|| Fault::at(path, "has no seal of the owner beside it"))?;
    let own = aside.join(format!("seal-{}", std::process::id()));
    let (signers_file, seal_file) = (own.join("signers"), own.join("seal"));
    let written = fs::create_dir_all(&own).and_then(|()| fs::write(&signers_file, signers)).and_then(|()| fs::write(&seal_file, seal));
    written.map_err(|error| Fault::at(&own, error))?;
    let mut check = Command::new(program);
    check.args(["-Y", "verify", "-I", SIGNER, "-n", NAMESPACE, "-f"]).arg(&signers_file).arg("-s").arg(&seal_file);
    let said = answer_to(check, bytes, Some(60));
    let _ = fs::remove_dir_all(&own); // two small files of no secret
    if said.ok { Ok(()) } else { Err(Fault::at(path, "has a seal that is not the owner's over this file, so it is refused")) }
}
