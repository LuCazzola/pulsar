//! The box of the setup command, made by `bwrap`: it writes in the fresh copy, its package cache and a temporary folder. It
//! sees nothing of the home folder but the installed tools and what the settings open, and no socket that is a file. It shares
//! the network, so it reaches `localhost` and the sockets with no file, such as those of an X server: a known limit.
use std::ffi::OsString;
use std::fs;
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

    fn hide(&mut self, path: &Path) {
        if path.is_dir() { self.add(&[&"--tmpfs", &path]) } else { self.add(&[&"--ro-bind", &"/dev/null", &path]) }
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
    let mut closed: Vec<PathBuf> = inside.hidden.iter().filter_map(|path| real(path)).filter(|path| !home.starts_with(path)).collect();
    closed.sort();
    closed.dedup();
    for path in closed.iter().filter(|path| !path.starts_with(&home)) {
        out.hide(path);
    }
    out.add(&[&"--tmpfs", &home]);
    let tools = TOOLS.iter().map(|path| computer.full(path));
    let mut opened: Vec<PathBuf> = Vec::new();
    for path in tools.chain(inside.reads.iter().cloned()) {
        if let Some(to) = real(&path).filter(|to| !home.starts_with(to)) {
            opened.extend([path, to]);
        }
    }
    opened.sort_by_key(|path| (path.components().count(), path.clone()));
    opened.dedup();
    for path in &opened {
        out.add(&[&"--ro-bind", &real(path).unwrap_or_else(|| path.clone()), path]);
    }
    for path in closed.iter().filter(|path| opened.iter().any(|open| path.starts_with(open))) {
        out.hide(path);
    }
    // The copy lies inside pulsar's own hidden folder, so it opens after that is closed.
    for path in std::iter::once(inside.work).chain(inside.writes.iter().map(PathBuf::as_path)) {
        fs::create_dir_all(path).map_err(|error| Fault::at(path, error))?;
        let path = path.canonicalize().map_err(|error| Fault::at(path, error))?;
        out.add(&[&"--bind", &path, &path]);
        if path != inside.work {
            closed.iter().filter(|closed| **closed != path && closed.starts_with(&path)).for_each(|closed| out.hide(closed));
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
