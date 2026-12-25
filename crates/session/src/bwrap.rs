//! The box of the setup command, made by `bwrap`: it writes in the fresh copy, its package cache and a temporary folder. It
//! sees nothing of the home folder but the installed tools and what the settings open, and no socket that is a file. It shares
//! the network, so it reaches `localhost` and the sockets with no file, such as those of an X server: a known limit.
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use base::{Computer, Fault, Result};

pub const PROGRAM: &str = "bwrap";
/// The tools in the home folder that a build needs: programs, and no login.
const TOOLS: &[&str] = &[
    "~/.local/bin",
    "~/bin",
    "~/.local/lib",
    "~/.local/share/uv/python",
    "~/.local/share/uv/tools",
    "~/.cargo/bin",
    "~/.rustup",
    "~/.nvm",
    "~/.fnm",
    "~/.local/share/fnm",
    "~/.volta",
    "~/.pyenv",
    "~/.rbenv",
    "~/.rvm",
    "~/.asdf",
    "~/.local/share/mise",
    "~/.sdkman",
    "~/.bun",
    "~/.deno",
    "~/.juliaup",
    "~/.ghcup",
    "~/.elan",
    "~/.opam",
    "~/.nix-profile",
    "~/.linuxbrew",
    "~/go/bin",
    "~/miniconda3",
    "~/anaconda3",
    "~/miniforge3",
    "~/mambaforge",
    "~/micromamba",
    "~/.local/share/pnpm",
];
/// Where some systems keep their programs.
const RUN: [&str; 2] = ["/run/current-system", "/run/opengl-driver"];

/// What the command may reach. Its `/tmp`, `/dev` and `/run` are its own.
pub struct Reach<'a> {
    pub work: &'a Path,
    /// The folders that it may change, beside `work`. One that is not there is made.
    pub writes: Vec<PathBuf>,
    /// What it sees of the home folder beside the tools.
    pub reads: Vec<PathBuf>,
    /// What it does not see, also inside a folder that is open.
    pub hidden: Vec<PathBuf>,
    /// What it may read in `work` and not change.
    pub held: Vec<PathBuf>,
}

/// The options of `bwrap`, in their order: a later one lies over an earlier one.
struct Options(Vec<OsString>);

impl Options {
    fn add(&mut self, words: &[&dyn AsRef<std::ffi::OsStr>]) {
        self.0.extend(words.iter().map(|word| word.as_ref().to_owned()));
    }

    /// Lay an empty folder, or an empty file, over a place in the box.
    fn hide(&mut self, at: &Path, is_folder: bool) {
        if is_folder { self.add(&[&"--tmpfs", &at]) } else { self.add(&[&"--ro-bind", &"/dev/null", &at]) }
    }
}

/// A folder or a file of the computer that is open in the box.
#[derive(PartialEq, Eq)]
struct Open {
    /// Its name in the box. A folder has two when the settings open it through a link.
    at: PathBuf,
    /// Its real path on the computer.
    from: PathBuf,
}

/// What the box does not show: the real path of it, and whether it is a folder.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Closed(PathBuf, bool);

impl Closed {
    /// None when nothing is there. What cannot be looked at is a fault: it can be there, and the box would show it.
    fn of(path: &Path) -> Result<Option<Closed>> {
        match path.canonicalize().and_then(|real| Ok(Closed(real.clone(), fs::metadata(real)?.is_dir()))) {
            Ok(closed) => Ok(Some(closed)),
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
            Err(error) => Err(Fault::new(format!(
                "{} cannot be looked at, so the box of the setup command cannot hide it: {error}. Correct its rights, or take it out of \
                 `sandbox.deny_read`",
                path.display()
            ))),
        }
    }

    /// Its name in the box where `open` shows it. A real path has no link in it, so the way from the open folder is the same.
    fn shown_by(&self, open: &Open) -> Option<PathBuf> {
        let below = self.0.strip_prefix(&open.from).ok()?;
        // An empty end would leave a slash behind, and the name of a file has none.
        Some(if below.as_os_str().is_empty() { open.at.clone() } else { open.at.join(below) })
    }
}

/// The arguments with which `bwrap` runs the shell line `setup` in the box.
pub fn arguments(computer: &Computer, setup: &str, inside: &Reach) -> Result<Vec<OsString>> {
    let real = |path: &Path| path.canonicalize().ok();
    let home = real(&computer.home).unwrap_or_else(|| computer.home.clone());
    let mut out = Options(Vec::new());
    out.add(&[&"--ro-bind", &"/", &"/", &"--dev", &"/dev", &"--proc", &"/proc", &"--unshare-pid", &"--unshare-ipc", &"--unshare-uts"]);
    out.add(&[&"--die-with-parent", &"--new-session", &"--tmpfs", &"/tmp", &"--tmpfs", &"/run"]);
    // Who knows the names of hosts is often in /run.
    let names = real(Path::new("/etc/resolv.conf")).and_then(|file| file.parent().map(Path::to_path_buf));
    let names = names.filter(|folder| folder.starts_with("/run") && folder != Path::new("/run"));
    for path in RUN.iter().map(PathBuf::from).chain(names) {
        out.add(&[&"--ro-bind-try", &path, &path]);
    }
    let mut closed = Vec::new();
    for path in &inside.hidden {
        // A folder above the home folder is hidden too, and the home folder is made anew in it. The whole system cannot be.
        closed.extend(Closed::of(path)?.filter(|closed| closed.0.parent().is_some()));
    }
    closed.sort();
    closed.dedup();
    for Closed(path, is_folder) in closed.iter().filter(|closed| !closed.0.starts_with(&home)) {
        out.hide(path, *is_folder);
    }
    out.add(&[&"--tmpfs", &home]);
    let tools = TOOLS.iter().map(|path| computer.full(path));
    let mut opened: Vec<Open> = Vec::new();
    for path in tools.chain(inside.reads.iter().cloned()) {
        if let Some(from) = real(&path).filter(|from| !home.starts_with(from)) {
            opened.extend([Open { at: path, from: from.clone() }, Open { at: from.clone(), from }]);
        }
    }
    opened.sort_by_key(|open| (open.at.components().count(), open.at.clone()));
    opened.dedup();
    for Open { at, from } in &opened {
        out.add(&[&"--ro-bind", from, at]);
    }
    // After all of them, because one open folder can lie over a part of another. Sorted, so that a folder is there before the
    // empty one inside it.
    let names = |closed: &Closed| opened.iter().filter_map(|open| Some((closed.shown_by(open)?, closed.1))).collect::<Vec<_>>();
    for (at, is_folder) in closed.iter().flat_map(names).collect::<BTreeSet<_>>() {
        out.hide(&at, is_folder);
    }
    // The copy lies inside pulsar's own hidden folder, so it opens after that is closed.
    for path in std::iter::once(inside.work).chain(inside.writes.iter().map(PathBuf::as_path)) {
        fs::create_dir_all(path).map_err(|error| Fault::at(path, error))?;
        let path = path.canonicalize().map_err(|error| Fault::at(path, error))?;
        out.add(&[&"--bind", &path, &path]);
        if path != inside.work {
            let below = closed.iter().filter(|closed| closed.0 != path && closed.0.starts_with(&path));
            below.for_each(|Closed(path, is_folder)| out.hide(path, *is_folder));
        }
    }
    for path in &inside.held {
        if real(path).as_ref() == Some(path) && path.starts_with(inside.work) {
            out.add(&[&"--ro-bind", path, path]);
        }
    }
    out.add(&[&"--chdir", &inside.work, &"/bin/sh", &"-c", &setup]);
    Ok(out.0)
}
