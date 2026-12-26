//! `pulsar setup clean`: what a repository still has from before 0.3.19, and nobody with this version uses. It is taken out in
//! one pull request, which also brings the words that the project added for an agent. A person merges it.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base::ordered::{Json, Ordered};
use base::programs::{FETCH, Said, git, git_far};
use base::repository::{CONFIG as MARKER, Clone};
use base::text::{last_line, pattern, plain_line};
use base::{Computer, Fault, Result, Table, fail, files, github, local, routines, tables};
use regex::Regex;

use crate::compare::{State, section, stamp, state_of, text_of};
use crate::templates::{HEADING, RULES, SECTION, known_rule, mark};

/// The first version whose team is the person's.
pub const SINCE: &str = "0.3.19";
const BRANCH: &str = "pulsar-clean";
const TITLE: &str = "Take pulsar's own files out of the repository";
const PLACE: &str = ".skills/pulsar";
/// What a repository does not have any more, below `PLACE`.
const OLD_FILES: [&str; 4] = ["PROTOCOL.md", "RECORD.md", "WRITING.md", "SHOW.md"];
const OLD_FOLDERS: [&str; 4] = ["hooks", "agents", "constellations", "methods"];
/// The settings of the coding agent, and what the command of one of pulsar's hooks in it names.
const SETTINGS: &str = ".claude/settings.json";
const HOOKS: [&str; 2] = [".skills/pulsar/hooks/guard.py", "/pulsar\" sync ."];

/// What becomes of a file that is not only pulsar's.
#[derive(Debug, PartialEq)]
enum After {
    Text(String),
    /// Nothing is left in it.
    Gone,
}

/// Each path that a clean-up changes or takes out.
pub fn leftovers(root: &Path) -> Result<Vec<String>> {
    let mut out = old_files(root)?;
    out.extend(changed(root)?.into_iter().map(|(path, ..)| path.to_string()));
    Ok(out)
}

/// Whether a commit has something of an older pulsar, by the paths in it.
pub fn left_in<'a>(mut paths: impl Iterator<Item = &'a str>) -> bool {
    paths.any(|path| {
        let Some(name) = path.strip_prefix(PLACE).and_then(|rest| rest.strip_prefix('/')) else { return false };
        let folder = |folder: &&str| name.strip_prefix(*folder).is_some_and(|rest| rest.starts_with('/'));
        OLD_FILES.contains(&name) || OLD_FOLDERS.iter().any(folder)
    })
}

/// The files that are pulsar's alone. A link is named itself, and never what it leads to.
fn old_files(root: &Path) -> Result<Vec<String>> {
    fn below(root: &Path, name: String, out: &mut Vec<String>) -> Result<()> {
        let path = root.join(&name);
        match fs::symlink_metadata(&path) {
            Err(_) => {}
            Ok(about) if !about.is_dir() => out.push(name),
            Ok(_) => {
                for entry in fs::read_dir(&path).map_err(|error| Fault::at(&path, error))? {
                    let entry = entry.map_err(|error| Fault::at(&path, error))?.file_name();
                    let entry = entry.to_str().ok_or_else(|| Fault::at(&path, "holds a file whose name is no text"))?;
                    if entry != "__pycache__" {
                        below(root, format!("{name}/{entry}"), out)?;
                    }
                }
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    for name in OLD_FOLDERS.iter().chain(&OLD_FILES) {
        let mut found = Vec::new();
        below(root, format!("{PLACE}/{name}"), &mut found)?;
        found.sort();
        out.extend(found);
    }
    Ok(out)
}

/// The shared files that change: the path, what becomes of it, and what that is in words.
fn changed(root: &Path) -> Result<Vec<(&'static str, After, &'static str)>> {
    let mut out = Vec::new();
    if let Some(after) = text_of(root, SETTINGS)?.and_then(|text| without_hooks(&text)) {
        out.push((SETTINGS, after, "without pulsar's hooks"));
    }
    if let Some(text) = text_of(root, RULES.target)?.and_then(|text| own_rules(&text)) {
        out.push((RULES.target, After::Text(text), "the project's own rules alone"));
    }
    Ok(out)
}

/// The settings of the coding agent without pulsar's hooks. None when they have none, or another form: then they are the
/// person's own.
fn without_hooks(text: &str) -> Option<After> {
    let Json::Object(Ordered(mut all)) = serde_json::from_str(text).ok()? else { return None };
    let at = all.iter().position(|(name, _)| name == "hooks")?;
    let Json::Object(Ordered(events)) = &mut all[at].1 else { return None };
    let mut found = false;
    for (_, entries) in events.iter_mut() {
        let Json::List(entries) = entries else { return None };
        let mut kept = Vec::new();
        for mut entry in std::mem::take(entries) {
            let Json::Object(Ordered(fields)) = &mut entry else { return None };
            let Json::List(hooks) = &mut fields.iter_mut().find(|(name, _)| name == "hooks")?.1 else { return None };
            let before = hooks.len();
            hooks.retain(|hook| !matches!(hook.get("command"), Some(Json::Text(command)) if is_pulsars(command)));
            found |= hooks.len() < before;
            if hooks.len() == before || !hooks.is_empty() {
                kept.push(entry);
            }
        }
        *entries = kept;
    }
    if !found {
        return None;
    }
    events.retain(|(_, entries)| *entries != Json::List(Vec::new()));
    if events.is_empty() {
        all.remove(at);
    }
    if all.is_empty() {
        return Some(After::Gone);
    }
    Some(After::Text(serde_json::to_string_pretty(&Ordered(all)).ok()? + "\n"))
}

fn is_pulsars(command: &str) -> bool {
    HOOKS.iter().any(|name| command.contains(name))
}

/// The project's rules out of an old RULES.md, in the form of today. None when it has that form already.
fn own_rules(text: &str) -> Option<String> {
    const OWN: &str = "## Project rules";
    static ROW: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\|\s*`?([A-Za-z]+\d+|\d+)`?\s*\|"));
    static HIDDEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)<!--.*?-->"));
    if !text.contains(OWN) {
        return None;
    }
    let mut out = RULES.text.to_string();
    for line in text.lines() {
        if ROW.captures(line).is_some_and(|row| !known_rule(&row[1], line.trim())) {
            out += &format!("{}\n", line.trim());
        }
    }
    let own = section(text, OWN).unwrap_or_default();
    let words = HIDDEN.replace_all(own.split_once('\n').map_or("", |(_, rest)| rest), "");
    let words = words.lines().filter(|line| !line.starts_with('|')).collect::<Vec<_>>().join("\n");
    if !words.trim().is_empty() {
        out += &format!("\n{}\n", words.trim());
    }
    Some(out)
}

/// Clean one checkout, and give a line for each thing that was done. `notes` are the project's words for its agents, by the
/// name of the file. One that the repository has stays. A link on the way to any of them is a fault, before the first change.
pub fn clean(root: &Path, notes: &[(String, String)]) -> Result<Vec<String>> {
    let (old, changed) = (old_files(root)?, changed(root)?);
    let new = notes.iter().map(|(name, text)| (format!("{PLACE}/notes/{name}"), name, text));
    let new: Vec<_> = new.filter(|(path, ..)| fs::symlink_metadata(root.join(path)).is_err()).collect();
    // An old file that is a link goes itself, so for these only the folder counts.
    let folders = old.iter().filter_map(|path| Some(path.rsplit_once('/')?.0));
    let ways = folders.chain(changed.iter().map(|(path, ..)| *path)).chain(new.iter().map(|(path, ..)| path.as_str()));
    if let Some(link) = ways.filter_map(|path| files::link_in(root, path)).next() {
        return Err(Fault::at(&link, "is a link, so nothing was changed: put a plain file or folder there"));
    }

    let mut out = Vec::new();
    for (path, name, text) in new {
        files::write_inside(root, &path, text)?;
        out.push(format!("add {path}: what this project adds for its {}", name.trim_end_matches(".md")));
    }
    for path in old {
        let folder = Path::new(&path).parent().unwrap_or(Path::new(PLACE));
        files::remove(&root.join(&path))?;
        // The folders above it go too, up to the first one that still holds something.
        let above = folder.ancestors().take_while(|folder| *folder != Path::new(PLACE));
        let _ = above.map(|folder| fs::remove_dir(root.join(folder))).take_while(std::result::Result::is_ok).count();
        out.push(plain_line(&format!("take out {path}")));
    }
    for (path, after, what) in changed {
        match after {
            After::Text(text) => files::write_inside(root, path, &text)?,
            After::Gone => files::remove(&root.join(path))?,
        }
        out.push(format!("{path}: {what}"));
    }
    Ok(out)
}

/// What the way over from before 0.3.19 noted on this computer (`crossing.py`). None when it did not run here.
fn way_over(computer: &Computer, repo: &str) -> Result<Option<Table>> {
    files::object(&computer.state.join("setup").join(format!("{repo}.team.json")))
}

/// The notes that came from the repository, and that the person did not change since: only these go back. One that the person
/// wrote is private.
pub fn notes_taken(computer: &Computer, repo: &str) -> Result<Vec<(String, String)>> {
    let over = way_over(computer, repo)?.unwrap_or_default();
    let mut out = Vec::new();
    for (path, known) in tables::table(&over, "notes") {
        let Some(name) = path.strip_prefix("notes/").filter(|name| !name.contains('/') && name.ends_with(".md")) else { continue };
        if let Some(text) = text_of(&local::own_folder(computer, repo), path)?.filter(|text| known == &mark(text)) {
            out.push((name.to_string(), text));
        }
    }
    Ok(out)
}

/// A copy of the default branch, beside the checkout of the person. It goes with this value.
pub(crate) struct Copy {
    base: PathBuf,
    around: tempfile::TempDir,
}

impl Copy {
    pub(crate) fn of(clone: &Clone) -> Result<Copy> {
        let around = tempfile::Builder::new().prefix("pulsar-clean-").tempdir();
        let around = around.map_err(|error| Fault::new(format!("no folder for a copy: {error}")))?;
        let copy = Copy { base: clone.folder.clone(), around };
        let to = copy.folder();
        done(git(&copy.base, &["worktree", "add", "-q", "--detach", &to.to_string_lossy(), &clone.main()]))?;
        Ok(copy)
    }

    pub(crate) fn folder(&self) -> PathBuf {
        self.around.path().join("copy")
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        git(&self.base, &["worktree", "remove", "--force", &self.folder().to_string_lossy()]);
    }
}

fn done(said: Said) -> Result<()> {
    if said.ok { Ok(()) } else { fail(format!("nothing was opened: {}", last_line(&said.err))) }
}

/// A clean-up that is committed in a copy, and that waits for a yes.
pub struct Cleanup {
    copy: Copy,
    root: PathBuf,
    url: String,
    default: String,
    /// What it does, one line each.
    pub lines: Vec<String>,
    /// The texts of the project that the person did not say yes to yet, so that it does not bring them.
    pub waiting: Vec<String>,
}

impl Cleanup {
    /// Of the repository that this folder is in. None when nothing is left to clean.
    pub fn of(computer: &Computer, folder: &Path) -> Result<Option<Cleanup>> {
        let top = git(folder, &["rev-parse", "--show-toplevel"]);
        if !top.ok {
            return fail(format!("{} is not in a git repository", folder.display()));
        }
        let root = PathBuf::from(top.text());
        let url = routines::address_in(&root).filter(|url| routines::github_name(url).is_some());
        let url = url.ok_or_else(|| Fault::at(&root, "has no remote `origin` on GitHub"))?;
        let repo = routines::short_name(computer, &url)?;
        let clone = Clone::open(computer, &repo, &url)?;
        let copy = Copy::of(&clone)?;
        let at = copy.folder();
        let over = way_over(computer, &repo)?;
        let has_agents = old_files(&at)?.iter().any(|path| path.starts_with(&format!("{PLACE}/agents/")));
        if over.is_none() && has_agents && !routines::of(computer, &repo).is_empty() {
            return fail(format!(
                "the agents of {repo} on this computer still come from the repository, and this would take them away. \
                 Run `pulsar sync` once with a version from {SINCE} to 0.3.22: it brings them to your own files"
            ));
        }
        let lines = clean(&at, &notes_taken(computer, &repo)?)?;
        if lines.is_empty() {
            return Ok(None);
        }
        let shared = text_of(&at, SECTION.target)?.unwrap_or_default();
        if let Some(old) = section(&shared, HEADING).filter(|old| state_of(Some(old), SECTION) == State::Update) {
            files::write_inside(&at, SECTION.target, &shared.replacen(old.trim(), SECTION.text.trim(), 1))?;
        }
        // A repository that names its version keeps a true one, so that an older program does not take these files for its own.
        if text_of(&at, MARKER)?.is_some_and(|text| tables::parse(&text).is_ok_and(|config| config.contains_key("version"))) {
            stamp(&at)?;
        }
        done(git(&at, &["add", "-A"]))?;
        done(git(&at, &["commit", "-q", "-m", TITLE]))?;
        let over = over.unwrap_or_default();
        let waiting = tables::table(&over, "waits").keys().filter(|name| name.starts_with("notes/")).cloned().collect();
        Ok(Some(Cleanup { copy, root, url, default: clone.default, lines, waiting }))
    }

    pub fn branch(&self) -> &'static str {
        BRANCH
    }

    /// Push it and open its pull request, after the person's yes. An open one gets the new commit. The answer is its address.
    pub fn open(&self) -> Result<String> {
        done(git_far(&self.copy.folder(), &["push", "-q", "--force", &self.url, &format!("HEAD:refs/heads/{BRANCH}")], FETCH))?;
        let (owner, name) = routines::github_name(&self.url).ok_or_else(|| Fault::new(format!("{} is not on GitHub", self.url)))?;
        let (pulls, default) = (format!("repos/{owner}/{name}/pulls"), &self.default);
        let there = github::ask(&self.root, &format!("{pulls}?state=open&head={owner}:{BRANCH}&base={default}"))?;
        let pull = match there.get(0) {
            Some(pull) => pull.clone(),
            None => github::make(&self.root, &pulls, &[("title", TITLE), ("head", BRANCH), ("base", default), ("body", &self.body())])?,
        };
        Ok(pull["html_url"].as_str().map_or_else(|| format!("#{}", pull["number"]), str::to_string))
    }

    fn body(&self) -> String {
        let lines = self.lines.iter().map(|line| format!("- {line}\n")).collect::<String>();
        format!(
            "Pulsar has its own files on each computer now, so a repository does not need them.\n\n\
             **Merge this when everybody who runs pulsar here has version {SINCE} or later.** An older one takes its agents from the \
             files that this takes out, and stops without them.\n\n\
             - Who runs here, with which model and which text, is each person's own choice now. A merge cannot change it.\n\
             - `{PLACE}/` keeps `config.toml` and the project's own rules, with `notes/<agent>.md` for what the project adds for one \
             agent. Read the notes: they come from your old agent files.\n\n{lines}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_hooks_of_pulsar_go() {
        let ours = r#"{"command":"python3 .skills/pulsar/hooks/guard.py"}"#;
        let after = |text: String| without_hooks(&text);
        assert_eq!(after(format!(r#"{{"hooks":{{"Stop":[{{"hooks":[{ours}]}}]}}}}"#)), Some(After::Gone));
        let kept = after(format!(r#"{{"z":1,"hooks":{{"Stop":[{{"hooks":[{ours},{{"command":"x"}}]}},{{"hooks":[]}}]}},"a":2}}"#));
        let Some(After::Text(kept)) = kept else { panic!("{kept:?}") };
        let kept: String = kept.split_whitespace().collect();
        assert_eq!(kept, r#"{"z":1,"hooks":{"Stop":[{"hooks":[{"command":"x"}]},{"hooks":[]}]},"a":2}"#);
        for other in ["", "[]", "{}", r#"{"hooks":[]}"#, r#"{"hooks":{"Stop":{}}}"#, r#"{"hooks":{"Stop":[{"hooks":[{"command":"x"}]}]}}"#]
        {
            assert_eq!(after(other.into()), None, "{other}");
        }
    }

    #[test]
    fn a_clean_up_follows_no_link() {
        let folder = tempfile::tempdir().expect("a folder");
        let (root, theirs) = (folder.path().join("repo"), folder.path().join("theirs"));
        let write = |path: PathBuf| {
            fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
            fs::write(path, "x").expect("a file");
        };
        write(theirs.join("agents/planner.md"));
        fs::create_dir_all(root.join(PLACE)).expect("a folder");
        std::os::unix::fs::symlink(theirs.join("agents"), root.join(PLACE).join("agents")).expect("a link");
        assert_eq!(clean(&root, &[]).expect("it is cleaned"), ["take out .skills/pulsar/agents"], "the link itself goes");
        fs::remove_dir_all(root.join(".skills")).expect("the folder goes");
        fs::create_dir_all(theirs.join("pulsar")).expect("a folder");
        write(theirs.join("pulsar/agents/planner.md"));
        std::os::unix::fs::symlink(&theirs, root.join(".skills")).expect("a link");
        let notes = [("planner.md".to_string(), "x".to_string())];
        assert!(clean(&root, &[]).is_err() && clean(&root, &notes).is_err());
        assert!(theirs.join("agents/planner.md").exists() && theirs.join("pulsar/agents/planner.md").exists());
        assert!(!theirs.join("pulsar/notes").exists());

        // The settings of the coding agent, of which nothing would be left. The link is seen before anything changes.
        let (root, theirs) = (folder.path().join("other"), folder.path().join("claude"));
        write(root.join(PLACE).join("SHOW.md"));
        write(theirs.join("settings.json"));
        let ours = r#"{"hooks":{"Stop":[{"hooks":[{"command":"python3 .skills/pulsar/hooks/guard.py"}]}]}}"#;
        fs::write(theirs.join("settings.json"), ours).expect("the settings");
        std::os::unix::fs::symlink(&theirs, root.join(".claude")).expect("a link");
        let fault = clean(&root, &notes).expect_err("a link on the way").to_string();
        assert!(fault.contains(&root.join(".claude").display().to_string()), "{fault}");
        assert_eq!(fs::read_to_string(theirs.join("settings.json")).expect("it is still there"), ours);
        assert!(root.join(PLACE).join("SHOW.md").exists() && !root.join(PLACE).join("notes").exists(), "nothing changed");
    }
}
