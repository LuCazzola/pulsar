//! What the tests of this crate share: a computer in a temporary folder, with one constellation.
use std::fs;
use std::path::{Path, PathBuf};

use base::systemd::Systemd;
use base::{Computer, Routine};
use serde_json::json;

pub const ID: &str = "demo-squad";

pub struct Place {
    folder: tempfile::TempDir,
    pub computer: Computer,
}

fn computer_in(folder: &Path) -> Computer {
    let at = |name: &str| folder.join(name);
    Computer::at(&at("home"), at("state"), at("config"), Systemd { units: at("units"), live: false }, Vec::new())
}

impl Place {
    pub fn new() -> Place {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = computer_in(folder.path());
        Place { folder, computer }
    }

    /// The same computer for another thread.
    pub fn again(&self) -> Computer {
        computer_in(self.folder.path())
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(path, text).expect("a file");
    }

    pub fn squad(&self) -> Routine {
        let routine = json!({"id": ID, "repo": "demo", "constellation": "squad", "url": "https://github.com/acme/demo", "agents": ["zoe"]});
        Routine(routine.as_object().expect("a table").clone())
    }
}

#[allow(dead_code)] // one test program uses it
pub fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("the top of the repository")
}
