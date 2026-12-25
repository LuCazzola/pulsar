//! The files among the requests as the state repository on GitHub has them: git says which commit added each one, and GitHub's
//! record of pushes says who sent that commit.
use std::collections::BTreeSet;

use base::{Result, trouble};
use guard::trust::Account;
use jiff::Timestamp;
use page::statebox::{StateBox, Tree};

use crate::inbox::{Came, Letter, StateFiles};

/// The state repository at one fetch of it.
pub(crate) struct InState<'a> {
    pub state: &'a StateBox,
    pub tree: &'a Tree,
}

impl StateFiles for InState<'_> {
    fn under(&self, folder: &str, since: Timestamp) -> Result<Vec<Letter>> {
        let mut found = Vec::new();
        for (path, blob) in self.tree.files.iter().filter(|(path, _)| path.starts_with(folder)) {
            // What is no plain file has no blob, and nothing added it.
            let commit = if blob.is_empty() { String::new() } else { self.state.added_by(&self.tree.head, path, blob)? };
            found.push((path, blob, commit));
        }
        let wanted: BTreeSet<String> = found.iter().map(|(_, _, commit)| commit.clone()).filter(|commit| !commit.is_empty()).collect();
        let pushes = if found.is_empty() { Default::default() } else { self.state.pushes(&wanted, &trouble::time(since))? };
        let letter = |(path, blob, commit): (&String, &String, String)| {
            let came = if commit.is_empty() {
                Came::Mixed
            } else {
                match pushes.get(&commit).and_then(|(actor, at)| Some((actor, at.parse().ok()?))) {
                    // An account in a form that nobody knows is nobody, who may control nothing.
                    Some((actor, at)) => Came::From(serde_json::from_value::<Account>(actor.clone()).unwrap_or_default(), at),
                    None => Came::Unnamed(self.state.written_at(&commit).ok().and_then(|written| written.parse().ok())),
                }
            };
            Letter { path: path.clone(), sum: Some(blob.clone()).filter(|blob| !blob.is_empty()), came }
        };
        Ok(found.into_iter().map(letter).collect())
    }

    fn read(&self, letter: &Letter, most: usize) -> Result<Option<Vec<u8>>> {
        let Some(blob) = &letter.sum else { return Ok(Some(Vec::new())) };
        if self.state.size(blob)? > most as u64 {
            return Ok(None);
        }
        self.state.read(Some(blob)).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use base::Computer;
    use base::programs::git;
    use base::systemd::Systemd;

    use super::*;

    /// `the_size_comes_before_the_content`: the object of a large file is cut short here, so a read of its content fails.
    #[test]
    fn a_file_that_is_too_large_is_never_read() {
        let made = tempfile::tempdir().expect("a folder");
        let at = |name: &str| made.path().join(name);
        let timer = Systemd { units: at("units"), live: false };
        let computer = Computer::at(&at("home"), at("state"), at("config"), timer, Vec::new());
        let folder = at("state/page/acme-pulsar-state/state.git");
        fs::create_dir_all(&folder).expect("a folder");
        assert!(git(&folder, &["init", "-q", "--bare"]).ok);
        let state = StateBox::of(&computer, "acme/pulsar-state");
        let blob = state.store(&vec![b'x'; 900_000]).expect("a blob");
        let object = folder.join("objects").join(&blob[..2]).join(&blob[2..]);
        let bytes = fs::read(&object).expect("the object, where the state box keeps it");
        fs::set_permissions(&object, fs::Permissions::from_mode(0o600)).expect("it can change");
        fs::write(&object, &bytes[..bytes.len() / 2]).expect("half of it");
        assert!(state.read(Some(&blob)).is_err(), "its content cannot be read");
        let tree = Tree::default();
        let letter = Letter { path: "a/b/requests/x.json".into(), sum: Some(blob), came: Came::Mixed };
        assert_eq!(InState { state: &state, tree: &tree }.read(&letter, 20_000).expect("only its size was asked"), None);
    }
}
