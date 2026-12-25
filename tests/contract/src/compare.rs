//! Python and the Rust program on a copy of a real state folder: does each report the same facts?
//!
//! The owner runs this on folders that no agent reads, so it copies only the files of [`STATE`] and [`SETTINGS`], follows
//! no link, and writes in neither folder. A program it starts gets a home of its own, a stand-in for each program that
//! acts outside, and a git that reaches this computer alone.
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use rustix::fs::OFlags;
use serde_json::Value;
use tempfile::TempDir;

use crate::world::write_program;

/// What is copied of the state folder. `*.x` is each name that ends in `.x`, and `/` at the end makes the folder alone.
/// Nothing here holds a key, a token or a login, and no note of a session that runs: a copy of it reads as a run that died.
const STATE: &[&str] = &[
    "routines/*.json",
    "runs/*/*/", // a run without a record still counts
    "runs/*/*/meta.json",
    "paused/*",
    "setup/*.json",
    "page/live.json",
    "page/*/requests.log",
    "page/*/trouble.json",
];
/// What is copied of the folder of the settings. The app's key and its file, and `page.json`, are not of these.
const SETTINGS: &[&str] = &[
    "*.toml",
    "*.md",
    "*/*.md",
    "agents/*.md",
    "constellations/*.toml",
    "methods/*.md",
    "*/agents/*.md",
    "*/constellations/*.toml",
    "*/methods/*.md",
    "places/*.toml",
];

/// Programs that act outside, or that a program looks for.
const STAND_INS: &[&str] =
    &["apptainer", "claude", "docker", "gh", "loginctl", "podman", "sbatch", "ssh", "systemctl", "systemd-run", "xdg-open"];

/// What no comparison sees of `status`: a program reaches no service here, and no note of a running session is copied.
const NOT_IN_STATUS: &str =
    "not in the comparison of `status`: what needs GitHub (the tasks of each line, the open pull requests), and who is at work";

/// The items of `doctor` that this computer alone decides. Each other one needs GitHub, the account of the agents or the
/// programs on the person's PATH, and a comparison has none of them.
const OF_THIS_COMPUTER: &[&str] = &[
    "runner installed",
    "the settings that this computer accepted can be read",
    "the repository's pulsar files are of this version",
    "timers in step with the default branch",
    "constellation ",
    "the control page",
];
const NOT_IN_DOCTOR: &str = "not in the comparison of `doctor`: the words after each item, and what needs GitHub, the account of the \
                             agents or the programs on your PATH";

/// The lines of `doctor` that two programs can be held to: each item of [`OF_THIS_COMPUTER`] with its word, and each line
/// that is no item, such as a fault. The count at the end goes, because it counts what was left out.
fn of_this_computer(lines: Vec<String>) -> Vec<String> {
    let kept = |line: String| {
        let Some((word @ ("pass" | "FAIL" | "note"), rest)) = line.split_once(' ') else {
            let count = line.split_once(" failed").is_some_and(|(count, _)| count.parse::<u32>().is_ok());
            return (!count).then_some(line);
        };
        let item = rest.trim_start().split(": ").next().unwrap_or_default();
        OF_THIS_COMPUTER.iter().any(|one| item.starts_with(one)).then(|| format!("{word}  {item}"))
    };
    lines.into_iter().filter_map(kept).collect()
}

/// A difference that `COVERAGE.md` names: in a command that starts with `command`, a line with `line` in it. `coverage`
/// are words of that file, so an entry goes when its text goes.
pub struct Known {
    pub command: &'static str,
    pub line: &'static str,
    pub coverage: &'static str,
}

/// `list`, `status` and `logs` have none.
pub const KNOWN: &[Known] = &[Known {
    command: "doctor",
    line: "the repository's pulsar files are of this version",
    coverage: "The line on the version of the repository's files is a note",
}];

/// One line that differs: what each program said there, if it said a line.
pub struct Difference {
    pub command: String,
    pub python: Option<String>,
    pub rust: Option<String>,
    pub known: Option<&'static Known>,
}

/// What one command said in both programs.
pub struct Compared {
    pub command: String,
    pub python: Vec<String>,
    pub rust: Vec<String>,
}

#[derive(Default)]
pub struct Report {
    pub compared: Vec<Compared>,
    pub differences: Vec<Difference>,
    /// What was not compared, and why. Each one counts as a difference.
    pub missed: Vec<String>,
    /// What the list names, and the copy does not have.
    pub left_out: Vec<PathBuf>,
}

impl Report {
    pub fn count(&self) -> usize {
        self.differences.iter().filter(|difference| difference.known.is_none()).count() + self.missed.len()
    }

    /// What a person reads. The last line says `the same`, or how many differences there are.
    pub fn text(&self) -> String {
        let mut out: Vec<String> = self.left_out.iter().map(|path| format!("left out, it is a link: {}", path.display())).collect();
        out.extend(self.compared.iter().map(|one| format!("compared: pulsar {}", one.command)));
        out.extend(self.missed.iter().map(|why| format!("not compared: {why}")));
        if self.compared.iter().any(|one| one.command.starts_with("status ")) {
            out.push(NOT_IN_STATUS.into());
        }
        if self.compared.iter().any(|one| one.command.starts_with("doctor ")) {
            out.push(NOT_IN_DOCTOR.into());
        }
        for difference in &self.differences {
            let known = difference.known.map(|known| format!(" (known, COVERAGE.md: \"{}\")", known.coverage));
            out.push(format!("\ndifference in `pulsar {}`{}", difference.command, known.unwrap_or_default()));
            out.push(format!("  Python: {}", difference.python.as_deref().unwrap_or("(no line)")));
            out.push(format!("  Rust:   {}", difference.rust.as_deref().unwrap_or("(no line)")));
        }
        out.push(match self.count() {
            0 => "the same".into(),
            1 => "1 difference".into(),
            many => format!("{many} differences"),
        });
        out.join("\n") + "\n"
    }
}

/// Compare the programs `python` and `rust` on copies of the folders `state` and `settings`. `known` is [`KNOWN`].
pub fn compare(state: &Path, settings: &Path, python: &Path, rust: &Path, known: &'static [Known]) -> Result<Report, String> {
    let [python, rust] = [python, rust].map(|program| program.canonicalize().map_err(|error| fault(program, &error)));
    let (python, rust) = (python?, rust?);
    // git reads the clone from another folder, so a path that counts from here does not do.
    let [state, settings] = [state, settings].map(|given| given.canonicalize().map_err(|error| fault(given, &error)));
    let (state, settings) = (state?, settings?);
    let folder = TempDir::with_prefix("pulsar-compare-").map_err(|error| format!("no temporary folder: {error}"))?;
    let at = folder.path().canonicalize().map_err(|error| fault(folder.path(), &error))?;
    let desk = Desk { at };
    let mut report = Report::default();
    for (from, name, list) in [(&state, "state", STATE), (&settings, "config", SETTINGS)] {
        if !from.is_dir() {
            return Err(format!("{} is no folder", from.display()));
        }
        copy(from, &desk.at.join("kept").join(name), list, &mut report.left_out)?;
    }
    desk.stand_ins()?;
    let routines = desk.routines(&mut report.missed)?;
    let mut commands = vec![vec!["list".to_string()]];
    let mut repositories: Vec<(&str, &str)> = routines.iter().map(|one| (one.repository.as_str(), one.url.as_str())).collect();
    repositories.sort_unstable();
    repositories.dedup_by_key(|one| one.0);
    let mut gitconfig = String::new();
    for (repository, url) in repositories {
        match desk.mirror(&state, repository)? {
            Some(mirror) => {
                gitconfig += &format!("[url \"{}\"]\n\tinsteadOf = \"{url}\"\n", mirror.display());
                commands.push(vec!["status".into(), repository.into()]);
                commands.push(vec!["doctor".into(), desk.checkout(&mirror, repository, url)?.display().to_string()]);
            }
            // Without its default branch, `status` would only say that it reaches no repository.
            None => report.missed.push(format!("pulsar status {repository}: the state folder has no clone of it")),
        }
    }
    commands.extend(routines.iter().map(|one| ["logs", &one.id, "-n", "1000000"].map(String::from).to_vec()));
    for args in commands {
        let ours = desk.start(&rust, &args, &gitconfig)?;
        let theirs = desk.start(&python, &args, &gitconfig)?;
        let (ours, theirs) = match args[0].as_str() {
            "doctor" => (of_this_computer(ours), of_this_computer(theirs)),
            _ => (ours, theirs),
        };
        // The path of the checkout is of the temporary folder, and says nothing.
        let command = if args[0] == "doctor" { "doctor <checkout>".to_string() } else { args.join(" ") };
        report.differences.extend(differences(&command, &theirs, &ours, known));
        report.compared.push(Compared { command, python: theirs, rust: ours });
    }
    Ok(report)
}

struct Routine {
    id: String,
    repository: String,
    url: String,
}

fn fault(path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

/// Copy the files of `from` that `list` names to `to`, and note each link that stands where a listed name is.
fn copy(from: &Path, to: &Path, list: &[&str], left_out: &mut Vec<PathBuf>) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|error| fault(to, &error))?;
    for pattern in list {
        let folder_alone = pattern.ends_with('/');
        let parts: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
        walk(from, to, &parts, folder_alone, left_out)?;
    }
    left_out.sort();
    left_out.dedup();
    Ok(())
}

fn walk(from: &Path, to: &Path, parts: &[&str], folder_alone: bool, left_out: &mut Vec<PathBuf>) -> Result<(), String> {
    let Some((part, rest)) = parts.split_first() else { return Ok(()) };
    for entry in fs::read_dir(from).map_err(|error| fault(from, &error))? {
        let entry = entry.map_err(|error| fault(from, &error))?;
        let name = entry.file_name();
        if !matches(part, &name) {
            continue;
        }
        let (path, target) = (entry.path(), to.join(&name));
        let kind = entry.file_type().map_err(|error| fault(&path, &error))?; // of the link itself
        if kind.is_symlink() {
            left_out.push(path);
        } else if rest.is_empty() && !folder_alone {
            if kind.is_file() {
                file(&path, &target, left_out)?;
            }
        } else if kind.is_dir() {
            if rest.is_empty() {
                fs::create_dir_all(&target).map_err(|error| fault(&target, &error))?;
            } else {
                walk(&path, &target, rest, folder_alone, left_out)?;
            }
        }
    }
    Ok(())
}

fn matches(part: &str, name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    part.strip_prefix('*').map_or_else(|| name == part.as_bytes(), |end| name.ends_with(end.as_bytes()))
}

fn file(from: &Path, to: &Path, left_out: &mut Vec<PathBuf>) -> Result<(), String> {
    let no_link = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed();
    let mut source = OpenOptions::new().read(true).custom_flags(no_link).open(from).map_err(|error| fault(from, &error))?;
    let about = source.metadata().map_err(|error| fault(from, &error))?;
    if !about.is_file() || about.nlink() > 1 {
        left_out.push(from.to_path_buf()); // another name of it can be a key's
        return Ok(());
    }
    let folder = to.parent().ok_or_else(|| fault(to, &"it is in no folder"))?;
    fs::create_dir_all(folder).map_err(|error| fault(folder, &error))?;
    let mut target = File::create(to).map_err(|error| fault(to, &error))?;
    std::io::copy(&mut source, &mut target).map_err(|error| fault(from, &error))?;
    Ok(())
}

/// The temporary folder: `kept/` has the copy, and each start of a program gets `now/`, a copy of that copy, so both
/// programs see the same files at the same path.
struct Desk {
    at: PathBuf,
}

impl Desk {
    fn stand_ins(&self) -> Result<(), String> {
        let bin = self.at.join("bin");
        fs::create_dir_all(&bin).map_err(|error| fault(&bin, &error))?;
        for name in STAND_INS {
            let path = bin.join(name);
            write_program(&path, format!("#!/bin/sh\necho '{name}: a comparison reaches no service' >&2\nexit 1\n"));
            let run = std::os::unix::fs::PermissionsExt::from_mode(0o700);
            fs::set_permissions(&path, run).map_err(|error| fault(&path, &error))?;
        }
        // The two programs that both need, as the person's shell finds them.
        for name in ["git", "python3"] {
            let search = std::env::var_os("PATH").unwrap_or_default();
            let found = std::env::split_paths(&search).map(|folder| folder.join(name)).find(|path| path.is_absolute() && path.is_file());
            if let Some(found) = found {
                symlink(&found, bin.join(name)).map_err(|error| fault(&found, &error))?;
            }
        }
        Ok(())
    }

    /// The routines of the copy. A damaged one is left to the programs, which both name it.
    fn routines(&self, missed: &mut Vec<String>) -> Result<Vec<Routine>, String> {
        let folder = self.at.join("kept/state/routines");
        let mut routines = Vec::new();
        for entry in fs::read_dir(&folder).into_iter().flatten() {
            let path = entry.map_err(|error| fault(&folder, &error))?.path();
            let value: Value = fs::read(&path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
            let [id, repository, url] = ["id", "repo", "url"].map(|key| value[key].as_str().unwrap_or("").to_string());
            let plain = |name: &str| matches!(Path::new(name).components().collect::<Vec<_>>()[..], [Component::Normal(_)]);
            let quotable = |url: &str| !url.is_empty() && !url.contains(|sign: char| sign.is_control() || "\"\\".contains(sign));
            if plain(&repository) && !id.is_empty() && !id.starts_with('-') && quotable(&url) {
                routines.push(Routine { id, repository, url });
            } else {
                missed.push(format!("the routine of {}: it names no id, repository and address", path.display()));
            }
        }
        if routines.is_empty() {
            return Err("the state folder has no routine, so there is nothing to compare".into());
        }
        routines.sort_by(|one, other| one.id.cmp(&other.id));
        Ok(routines)
    }

    /// The branches that the clone of `repository` last saw on GitHub, as a repository of the temporary folder. No file of
    /// the clone is copied: git reads its commits. None without a clone.
    fn mirror(&self, state: &Path, repository: &str) -> Result<Option<PathBuf>, String> {
        let mut clone = state.to_path_buf();
        for part in ["repos", repository, "base", ".git"] {
            clone.push(part);
            if !fs::symlink_metadata(&clone).is_ok_and(|about| about.is_dir()) {
                return Ok(None);
            }
        }
        let mirror = self.at.join("mirror").join(repository);
        let head = fs::read_to_string(clone.join("refs/remotes/origin/HEAD")).unwrap_or_default();
        let main = head.trim().strip_prefix("ref: refs/remotes/origin/").unwrap_or("main");
        let head = format!("refs/heads/{main}");
        let git = |args: &[&OsStr]| {
            let done = self.command(Path::new("git")).args(args).output().map_err(|error| format!("git does not start: {error}"))?;
            let said = || String::from_utf8_lossy(&done.stderr).trim().to_string();
            if done.status.success() { Ok(()) } else { Err(format!("the clone of {repository} is not read: {}", said())) }
        };
        git(&["init", "-q", "--bare"].map(OsStr::new).into_iter().chain([mirror.as_os_str()]).collect::<Vec<_>>())?;
        let branches = ["+refs/remotes/origin/*:refs/heads/*", "^refs/remotes/origin/HEAD"];
        let fetch = [OsStr::new("-C"), mirror.as_os_str(), OsStr::new("fetch"), OsStr::new("-q"), OsStr::new("--no-tags")];
        git(&fetch.into_iter().chain([clone.as_os_str()]).chain(branches.map(OsStr::new)).collect::<Vec<_>>())?;
        let point = [OsStr::new("-C"), mirror.as_os_str(), OsStr::new("symbolic-ref"), OsStr::new("HEAD"), OsStr::new(&head)];
        git(&point)?;
        Ok(Some(mirror))
    }

    /// A checkout of the default branch for `doctor`, as the person has one: its `origin` is the address of the routine.
    fn checkout(&self, mirror: &Path, repository: &str, url: &str) -> Result<PathBuf, String> {
        let checkout = self.at.join("checkouts").join(repository);
        let git = |args: &[&OsStr]| {
            let done = self.command(Path::new("git")).args(args).output().map_err(|error| format!("git does not start: {error}"))?;
            let said = || String::from_utf8_lossy(&done.stderr).trim().to_string();
            if done.status.success() { Ok(()) } else { Err(format!("no checkout of {repository}: {}", said())) }
        };
        git(&[OsStr::new("clone"), OsStr::new("-q"), mirror.as_os_str(), checkout.as_os_str()])?;
        git(&["-C".as_ref(), checkout.as_os_str(), "remote".as_ref(), "set-url".as_ref(), "origin".as_ref(), url.as_ref()])?;
        Ok(checkout)
    }

    /// A program with an empty environment but for what is set here.
    fn command(&self, program: &Path) -> Command {
        let now = |name: &str| self.at.join("now").join(name);
        let mut command = Command::new(program);
        command.env_clear().stdin(Stdio::null()).current_dir(&self.at);
        command.env("PATH", format!("{}:/usr/bin:/bin", self.at.join("bin").display()));
        command.env("HOME", now("home")).env("PULSAR_HOME", now("state")).env("PULSAR_CONFIG", now("config"));
        command.env("PULSAR_UNIT_DIR", now("units")).env("PULSAR_NO_SYSTEMCTL", "1").env("PULSAR_NO_PAGE_CHECK", "1");
        command.env("GIT_ALLOW_PROTOCOL", "file").env("PULSAR_GITHUB_API", "http://127.0.0.1:9"); // nothing listens there
        command.env("PULSAR_FETCH_RETRIES", "0").env("TMPDIR", &self.at).env("LANG", "C.UTF-8");
        command.envs(std::env::var_os("TZ").map(|zone| ("TZ", zone)));
        command
    }

    /// The lines of one command on a fresh copy, without the empty ones: what it said, what it said of faults, and its end.
    fn start(&self, program: &Path, args: &[String], gitconfig: &str) -> Result<Vec<String>, String> {
        let now = self.at.join("now");
        if now.exists() {
            fs::remove_dir_all(&now).map_err(|error| fault(&now, &error))?;
        }
        for (name, list) in [("state", STATE), ("config", SETTINGS)] {
            copy(&self.at.join("kept").join(name), &now.join(name), list, &mut Vec::new())?;
        }
        let home = now.join("home");
        fs::create_dir_all(&home).map_err(|error| fault(&home, &error))?;
        fs::write(home.join(".gitconfig"), gitconfig).map_err(|error| fault(&home, &error))?;
        let done = self.command(program).args(args).output().map_err(|error| fault(program, &error))?;
        let lines =
            |text: &[u8]| String::from_utf8_lossy(text).lines().filter(|line| !line.is_empty()).map(str::to_string).collect::<Vec<_>>();
        let mut said = lines(&done.stdout);
        let mut faults = lines(&done.stderr);
        // Of a Python traceback the last line says what failed.
        if let Some(first) = faults.iter().position(|line| line.starts_with("Traceback ")) {
            let last = faults.pop().unwrap_or_default();
            faults.truncate(first);
            faults.push(last);
        }
        said.extend(faults.into_iter().map(|line| format!("(error) {line}")));
        if done.status.code() != Some(0) {
            let end = done.status.code().map_or_else(|| "a signal".into(), |code| format!("code {code}"));
            said.push(format!("(ends with {end})"));
        }
        Ok(said)
    }
}

/// The lines that are not in the longest run of lines that both have in their order, side by side.
fn differences(command: &str, python: &[String], rust: &[String], known: &'static [Known]) -> Vec<Difference> {
    let mut same = Vec::new();
    shared(python, rust, (0, 0), &mut same);
    same.push((python.len(), rust.len())); // the end closes the last place
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    for (next_i, next_j) in same {
        pair(command, known, python[i..next_i].to_vec(), rust[j..next_j].to_vec(), &mut out);
        (i, j) = (next_i + 1, next_j + 1);
    }
    out
}

/// Where the lines of that longest run stand, counted from `at`. No record of a run is ever deleted, so an output is
/// long: equal ends are taken off first, and the rest is halved (Hirschberg), so memory grows with the lines alone.
fn shared(python: &[String], rust: &[String], at: (usize, usize), out: &mut Vec<(usize, usize)>) {
    let front = python.iter().zip(rust).take_while(|(one, other)| one == other).count();
    out.extend((0..front).map(|n| (at.0 + n, at.1 + n)));
    let (python, rust, at) = (&python[front..], &rust[front..], (at.0 + front, at.1 + front));
    let back = python.iter().rev().zip(rust.iter().rev()).take_while(|(one, other)| one == other).count();
    let (python, end) = python.split_at(python.len() - back);
    let rust = &rust[..rust.len() - back];
    if let [line] = python {
        out.extend(rust.iter().position(|other| other == line).map(|j| (at.0, at.1 + j)));
    } else if !python.is_empty() && !rust.is_empty() {
        let half = python.len() / 2;
        let ahead = lengths(python[..half].iter(), rust.iter());
        let behind = lengths(python[half..].iter().rev(), rust.iter().rev());
        let cut = (0..=rust.len()).max_by_key(|&j| ahead[j] + behind[rust.len() - j]).unwrap_or_default();
        shared(&python[..half], &rust[..cut], at, out);
        shared(&python[half..], &rust[cut..], (at.0 + half, at.1 + cut), out);
    }
    out.extend((0..end.len()).map(|n| (at.0 + python.len() + n, at.1 + rust.len() + n)));
}

/// For each `j`: how long the run is that all of `python` has in common with the first `j` lines of `rust`.
fn lengths<'a>(python: impl Iterator<Item = &'a String>, rust: impl Iterator<Item = &'a String> + Clone) -> Vec<usize> {
    let mut row = vec![0; rust.clone().count() + 1];
    for line in python {
        let mut before = 0; // what `row[j]` was for the lines before this one
        for (j, other) in rust.clone().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if line == other { before + 1 } else { above.max(row[j]) };
            before = above;
        }
    }
    row
}

/// The lines of one place that differ. A known one is taken out first, so it takes no other line with it.
fn pair(command: &str, list: &'static [Known], python: Vec<String>, rust: Vec<String>, out: &mut Vec<Difference>) {
    let known = |line: &str| list.iter().find(|known| command.starts_with(known.command) && line.contains(known.line));
    let one = |python: Option<String>, rust: Option<String>, known| Difference { command: command.into(), python, rust, known };
    let mut theirs = Vec::new();
    for line in python {
        match known(&line) {
            Some(why) => out.push(one(Some(line), None, Some(why))),
            None => theirs.push(line),
        }
    }
    let mut ours = Vec::new();
    for line in rust {
        match known(&line) {
            Some(why) => out.push(one(None, Some(line), Some(why))),
            None => ours.push(line),
        }
    }
    let (mut theirs, mut ours) = (theirs.into_iter(), ours.into_iter());
    loop {
        match (theirs.next(), ours.next()) {
            (None, None) => return,
            (python, rust) => out.push(one(python, rust, None)),
        }
    }
}
