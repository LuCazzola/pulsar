//! The files of a repository, which anybody can have written.
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use base::{Fault, Result};

/// No manifest is longer. What stands behind it is not read.
const BYTES_MOST: u64 = 4_000_000;

/// A checkout whose files are only read. A link that leads out of it, or into git's own folder, leads nowhere here, and
/// neither does a pipe or a device: a read of one could have no end.
pub struct Material {
    root: PathBuf,
}

impl Material {
    pub fn at(root: &Path) -> Result<Material> {
        Ok(Material { root: root.canonicalize().map_err(|error| Fault::at(root, error))? })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn real(&self, name: &str) -> Option<PathBuf> {
        let real = self.root.join(name).canonicalize().ok()?;
        let inside = real.strip_prefix(&self.root).ok()?;
        (!inside.iter().any(|part| part == ".git")).then_some(real)
    }

    pub fn is_file(&self, name: &str) -> bool {
        self.real(name).is_some_and(|path| path.is_file())
    }

    pub fn is_folder(&self, name: &str) -> bool {
        self.real(name).is_some_and(|path| path.is_dir())
    }

    /// The text of a file, "" when there is none.
    pub fn text(&self, name: &str) -> String {
        let mut bytes = Vec::new();
        if let Some(path) = self.real(name).filter(|path| path.is_file()) {
            // What came before a fault is kept: this only looks for a proposal, and the person reads that.
            let _ = File::open(path).and_then(|file| file.take(BYTES_MOST).read_to_end(&mut bytes));
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// The names in a folder, sorted.
    pub fn names(&self, folder: &str) -> Vec<String> {
        let there = self.real(folder).and_then(|path| fs::read_dir(path).ok());
        let mut names: Vec<String> =
            there.into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok()).collect();
        names.sort();
        names
    }
}
