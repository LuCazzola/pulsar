//! What the tests of this crate share: a computer in a temporary folder, with one constellation.
#[path = "../../../base/tests/shared/mod.rs"]
mod shared;

use std::path::PathBuf;

use base::{Computer, Routine};
use serde_json::json;

pub const ID: &str = "demo-squad";

pub struct Place {
    folder: tempfile::TempDir,
    pub computer: Computer,
}

impl Place {
    pub fn new() -> Place {
        let folder = tempfile::tempdir().expect("a folder");
        let computer = shared::computer(&folder.path().join("home"), folder.path());
        Place { folder, computer }
    }

    /// The same computer for another thread.
    pub fn again(&self) -> Computer {
        shared::computer(&self.path("home"), self.folder.path())
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn write(&self, name: &str, text: &str) {
        shared::write(&self.path(name), text);
    }

    #[allow(dead_code)] // one test program uses it
    pub fn squad(&self) -> Routine {
        let routine = json!({"id": ID, "repo": "demo", "constellation": "squad", "url": "https://github.com/acme/demo", "agents": ["zoe"]});
        Routine(routine.as_object().expect("a table").clone())
    }
}
