//! The private state repository on GitHub: one commit that is replaced at each change.
//!
//! The runner writes it with the person's own `gh` login on this computer, so no new secret exists. No agent's session reaches
//! it: the sandbox hides the login, and a session's token opens the project alone, which [`crate::setup::readers`] measures.
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::LazyLock;

use base::text::{pattern, plain_line, slug};
use base::{Computer, Fault, Result, fail, files};
use regex::Regex;
use serde_json::Value;

use crate::github_api::{ask, ask_since};
use crate::remote::{BRANCH, NotWritten, Remote};
use crate::secret::{Keys, is_sealed};

const README: &str = "# State of pulsar\n\nPulsar's runner writes this repository, and the control page reads it. Keep it private.\n\
                      Its history is replaced at each change: keep nothing of your own here.\n";
const MARK: &str = "# State of pulsar";
/// Of GitHub's record of pushes, 100 on each.
const PAGES_MOST: usize = 50;

/// Who GitHub says pushed a commit, as it writes an account, and when.
pub type Push = (Value, String);

/// What the repository holds now.
#[derive(Debug, Default)]
pub struct Tree {
    /// The commit, "" when the repository is empty.
    pub head: String,
    /// The blob of each file by its path, "" for what is no plain file.
    pub files: BTreeMap<String, String>,
}

impl Tree {
    /// The files that pulsar does not know. They stay, and they stop nothing: who has the page's token could stop the page with
    /// one of them.
    pub fn odd(&self) -> Vec<&str> {
        static OURS: LazyLock<Regex> =
            LazyLock::new(|| pattern(r"\A[\w.-]+/[\w.-]+/(state\.json|(requests|media)/[^/]+)\z|\Achanged/[0-9a-f]{64}\z"));
        self.files.keys().map(String::as_str).filter(|path| *path != "README.md" && !OURS.is_match(path)).collect()
    }
}

/// The new content of each path, None for one that goes.
pub type Changes = BTreeMap<String, Option<Vec<u8>>>;

pub struct StateBox {
    /// Its name on GitHub.
    pub full: String,
    /// The files of this computer about it.
    folder: PathBuf,
    remote: Remote,
}

impl StateBox {
    pub fn of(computer: &Computer, full: &str) -> StateBox {
        let folder = computer.state.join("page").join(slug(full));
        StateBox { full: full.into(), remote: Remote { full: full.into(), folder: folder.join("state.git") }, folder }
    }

    /// What the loop of the page remembers of it.
    pub(crate) fn memory(&self) -> PathBuf {
        self.folder.join("look.json")
    }

    /// When the page's loop last wrote what was due, in seconds since 1970. None when it never did.
    pub fn last_look(&self) -> Option<f64> {
        files::note(&self.memory()).get("written").and_then(Value::as_f64)
    }

    /// GitHub's number of the repository. A fault unless GitHub says, now, that it is private and has this name.
    pub fn private(&self) -> Result<u64> {
        let answer = ask(&format!("repos/{}", self.full))?;
        let (full, about) = (&self.full, &answer.body);
        if answer.status != 200 {
            return fail(format!("{full} cannot be read (GitHub answered {}), so nothing is written", answer.status));
        }
        if about["private"] != true {
            return fail(format!("{full} is not private, so nothing is written: make it private on GitHub"));
        }
        let name = about["full_name"].as_str().unwrap_or("");
        if !name.eq_ignore_ascii_case(full) {
            return fail(format!("{full} is now {}: give it its name again on GitHub", plain_line(name)));
        }
        about["id"].as_u64().ok_or_else(|| Fault::new(format!("GitHub gave no number of {full}, so nothing is written")))
    }

    /// Whether this computer wrote into this very repository before, by its own note and GitHub's number of it. What lies in the
    /// repository now proves nothing: who has the page's token can replace it all.
    fn wrote_here(&self) -> bool {
        let noted = files::text(&self.folder.join("wrote")).ok().flatten().and_then(|text| text.trim().parse::<u64>().ok());
        noted.is_some() && ask(&format!("repos/{}", self.full)).is_ok_and(|now| now.status == 200 && now.body["id"].as_u64() == noted)
    }

    /// Fetch what is there. A repository without pulsar's README is somebody's work, and its history is never replaced. `ours`:
    /// blobs that this computer wrote there, which show that it is pulsar's also when its README was changed.
    pub fn fetch(&self, ours: &BTreeSet<String>) -> Result<Tree> {
        let Some(head) = self.remote.fetch()? else { return Ok(Tree::default()) };
        let listed = self.remote.git(&["ls-tree", "-r", "-z", &head])?;
        let line = |line: &str| {
            let (about, path) = line.split_once('\t')?;
            let blob = match about.split(' ').collect::<Vec<_>>()[..] {
                ["100644" | "100755", "blob", blob] => blob,
                _ => "",
            };
            Some((path.to_string(), blob.to_string()))
        };
        let tree = Tree { files: String::from_utf8_lossy(&listed).split('\0').filter_map(line).collect(), head };
        let is_marked = || Ok::<_, Fault>(self.read(tree.files.get("README.md"))?.starts_with(MARK.as_bytes()));
        if !tree.files.is_empty() && !is_marked()? && !tree.files.values().any(|blob| ours.contains(blob)) && !self.wrote_here() {
            let named: String = plain_line(tree.odd().first().unwrap_or(&"README.md")).chars().take(80).collect();
            return fail(format!(
                "{} is not pulsar's own ({named}), so nothing is written: give pulsar a repository of its own",
                self.full
            ));
        }
        Ok(tree)
    }

    /// Each sealed state that is there, with its folder.
    pub(crate) fn sealed_states(&self, tree: &Tree) -> Result<Vec<(String, Vec<u8>)>> {
        let mut found = Vec::new();
        for (path, blob) in &tree.files {
            if let Some(place) = path.strip_suffix("/state.json") {
                let file = self.read(Some(blob))?;
                if is_sealed(&file) {
                    found.push((place.to_string(), file));
                }
            }
        }
        Ok(found)
    }

    /// The content of a file of the [`Tree`], empty for none.
    pub fn read(&self, blob: Option<&String>) -> Result<Vec<u8>> {
        blob.filter(|blob| !blob.is_empty()).map_or(Ok(Vec::new()), |blob| self.remote.git(&["cat-file", "blob", blob]))
    }

    /// The computers that one `state.json` names: a sealed one that `keys` open, or a plain one of an older pulsar.
    pub fn computers_in(&self, tree: &Tree, path: &str, keys: Option<&Keys>) -> Vec<Value> {
        let text = self.read(tree.files.get(path)).ok().and_then(|file| match path.strip_suffix("/state.json") {
            Some(place) if is_sealed(&file) => keys?.open_state(place, &file),
            _ => Some(file),
        });
        let state = text.and_then(|text| serde_json::from_slice::<Value>(&text).ok());
        state.and_then(|state| state["computers"].as_array().cloned()).unwrap_or_default()
    }

    /// The commit of the branch, "" when the repository is empty, and GitHub's mark of the answer. None: it is still the one of
    /// `etag`, and this costs nothing.
    pub fn head(&self, etag: &str) -> Result<(Option<String>, String)> {
        let answer = ask_since(&format!("repos/{}/git/ref/heads/main", self.full), etag)?;
        match answer.status {
            304 => Ok((None, etag.into())),
            404 | 409 => Ok((Some(String::new()), String::new())), // 409: the repository is empty
            200 => Ok((Some(answer.body["object"]["sha"].as_str().unwrap_or("").into()), answer.etag)),
            status => fail(format!("GitHub answered {status} for {}", self.full)),
        }
    }

    fn line(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.remote.git(args)?).trim().to_string())
    }

    /// The commit that added a file: exactly one new file, on top of one commit. "" when the history says anything else, or
    /// when somebody put another file in its place later.
    pub fn added_by(&self, head: &str, path: &str, blob: &str) -> Result<String> {
        let path_alone = format!(":(literal){path}");
        let commits = self.line(&["log", "--format=%H", head, "--", &path_alone])?;
        let [commit] = commits.split_whitespace().collect::<Vec<_>>()[..] else { return Ok(String::new()) };
        if self.line(&["rev-list", "--parents", "-1", commit])?.split_whitespace().count() != 2 {
            return Ok(String::new());
        }
        let changed = self.remote.git(&["diff-tree", "-r", "-z", "--no-commit-id", "--name-status", commit])?;
        let changed = String::from_utf8_lossy(&changed);
        let same = self.line(&["rev-parse", "--verify", &format!("{commit}:{path}")])? == blob;
        let alone = changed.split('\0').filter(|part| !part.is_empty()).eq(["A", path]);
        Ok(if alone && same { commit.into() } else { String::new() })
    }

    /// GitHub's own record of who pushed which commit as the branch's head. A commit names any author it likes; this record
    /// names the login that pushed. It is read, newest first, until each `wanted` commit is found or the pushes are older than
    /// `since`: another computer that serves another repository pushes here too.
    pub fn pushes(&self, wanted: &BTreeSet<String>, since: &str) -> Result<BTreeMap<String, Push>> {
        let mut found = BTreeMap::new();
        let mut path = Some(format!("repos/{}/activity?ref=refs/heads/main&per_page=100", self.full));
        for _ in 0..PAGES_MOST {
            let Some(asked) = path else { break };
            let answer = ask(&asked)?;
            let Some(listed) = answer.body.as_array().filter(|_| answer.status == 200) else {
                return fail(format!("GitHub did not say who pushed to {} (it answered {})", self.full, answer.status));
            };
            let time = |entry: &Value| entry["timestamp"].as_str().unwrap_or("").to_string();
            for entry in listed.iter().filter(|entry| entry["ref"] == BRANCH) {
                found.insert(entry["after"].as_str().unwrap_or("").to_string(), (entry["actor"].clone(), time(entry)));
            }
            let oldest = listed.iter().map(time).min().unwrap_or_default();
            path = answer.next.filter(|_| wanted.iter().any(|commit| !found.contains_key(commit)) && *oldest >= *since);
        }
        Ok(found)
    }

    /// The time that a commit gives itself, which anybody can choose.
    pub fn written_at(&self, commit: &str) -> Result<String> {
        self.line(&["log", "-1", "--format=%cI", commit])
    }

    /// The bytes of a blob, without reading them.
    pub fn size(&self, blob: &str) -> Result<u64> {
        let said = self.line(&["cat-file", "-s", blob])?;
        said.parse().map_err(|_| Fault::new(format!("git gave no size of {blob}")))
    }

    /// Keep this content here. The answer is its blob.
    pub fn store(&self, data: &[u8]) -> Result<String> {
        self.remote.store(data)
    }

    /// Push the files with `changes` in the place of `tree`, only if the branch is still there: else nothing changed. While a
    /// request that was not handled is in it, the new commit keeps its history, which says who pushed that request.
    pub fn replace(&self, tree: &Tree, changes: &Changes) -> Result<String, NotWritten> {
        let number = self.private()?;
        let mut blobs = tree.files.clone();
        for (path, data) in changes {
            match data {
                Some(data) => blobs.insert(path.clone(), self.remote.store(data)?),
                None => blobs.remove(path),
            };
        }
        blobs.insert("README.md".into(), self.remote.store(README.as_bytes())?);
        let waits = blobs.keys().any(|path| path.contains("/requests/"));
        let commit = self.remote.commit(&blobs, "pulsar state", Some(&tree.head).filter(|head| waits && !head.is_empty()))?;
        self.remote.push(&tree.head, &commit)?;
        files::write_whole(&self.folder.join("wrote"), &format!("{number}\n"))?;
        self.remote.run(&["gc", "--auto", "-q"], &[], &[]); // without it the folder is only larger
        Ok(commit)
    }
}
