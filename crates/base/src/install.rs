//! The copies of the program on this computer: `pulsar install` and `pulsar update`.
//!
//! An install puts the program into `<state>/bin/versions/<version>-<hash>/bin/pulsar`, and then moves one link,
//! `<state>/bin/pulsar`, onto it. That move is a single step, so a timer, a hook or a session that names the link gets the old
//! program or the new one. The versions are inside `<state>/bin/` because a session's sandbox lets it read that folder.
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use ring::digest::{SHA256, digest};

use crate::computer::variable;
use crate::programs::end_of;
use crate::text::last_line;
use crate::version::Version;
use crate::{Computer, Fault, Result, claude_code, fail, files};

/// A slow computer needs less, and a program that hangs does not hold the install for ever.
const START_SECONDS: u64 = 60;
/// Versions that stay on the disk: a process that just started may still read an older one.
const KEEP: usize = 3;
/// This very program, also when an update has replaced its file since it started.
const MYSELF: &str = "/proc/self/exe";

/// A program that started and said its version.
struct Program {
    path: PathBuf,
    version: Version,
}

impl Program {
    fn at(path: &Path) -> Result<Program> {
        let mut ask = Command::new(path);
        ask.arg("--version");
        let said = end_of(ask, Some(START_SECONDS));
        let version = said.text().strip_prefix("pulsar ").and_then(Version::of);
        match version.filter(|_| said.ok) {
            Some(version) => Ok(Program { path: path.into(), version }),
            None if said.err.is_empty() => Err(Fault::at(path, "does not start, or does not say its version")),
            None => Err(Fault::at(path, format!("does not start: {}", last_line(&said.err)))),
        }
    }

    /// Let it install itself, in the place of this process.
    fn installs_itself(&self) -> Fault {
        Fault::at(&self.path, Command::new(&self.path).arg("install").exec())
    }
}

/// `pulsar install`: this program becomes the installed one, and a terminal finds it. The installed program itself takes the
/// newest one that a plugin brought.
pub fn install(computer: &Computer) -> Result<()> {
    let installed = computer.installed();
    let me = std::env::current_exe().map_err(|error| Fault::at(Path::new(MYSELF), error))?;
    if versions(computer).canonicalize().is_ok_and(|versions| me.starts_with(versions)) {
        if let Some(newest) = newest_in_plugins(computer)?.filter(|newest| newest.version > Version::mine()) {
            return Err(newest.installs_itself());
        }
        computer.tell(format!("{} stays, version {}: no plugin here has a newer one", installed.display(), Version::mine()));
    } else {
        let program = fs::read(MYSELF).map_err(|error| Fault::at(&me, error))?;
        put(computer, &program).map_err(|fault| Fault::new(format!("nothing is installed: {fault}")))?;
        computer.tell(format!("installed {}, version {}, from {}", installed.display(), Version::mine(), me.display()));
    }
    link_for_terminal(computer)
}

/// `pulsar update`: the coding agent updates its plugin, and the program of that plugin installs itself.
pub fn update(computer: &Computer) -> Result<()> {
    let mine = Version::mine();
    if claude_code::plugin_copies(computer).is_empty() {
        return fail(
            "no coding agent on this computer has the pulsar plugin, so there is nothing to update from: \
             README.md has the command that installs pulsar",
        );
    }
    for mut command in claude_code::update_commands(computer) {
        let words: Vec<_> = std::iter::once(command.get_program()).chain(command.get_args()).map(|word| word.to_string_lossy()).collect();
        computer.tell(format!("$ {}", words.join(" ")));
        let why = match command.status() {
            Ok(status) if status.success() => continue,
            Ok(status) => status.to_string(),
            Err(error) => error.to_string(),
        };
        return fail(format!("{} did not update the plugin ({why}), so the program stays {mine}", claude_code::NAME));
    }
    // The plugin's own program can run this, beside an installed one that is newer.
    let here = installed_version(computer).map_or(mine.clone(), |installed| installed.max(mine));
    match newest_in_plugins(computer)? {
        Some(newest) if newest.version >= here => Err(newest.installs_itself()),
        _ => {
            computer.tell(format!("the program here is {here}, newer than the plugin's: it stays"));
            Ok(())
        }
    }
}

/// The newest program that a plugin brought. An old one that does not start, or that cannot say its version as those in
/// Python, is passed over. One that should be the newest is a fault: an update that did nothing would look like one that worked.
fn newest_in_plugins(computer: &Computer) -> Result<Option<Program>> {
    let (mut newest, mut faults) = (None::<Program>, Vec::new());
    for path in claude_code::plugin_copies(computer) {
        match Program::at(&path) {
            Ok(program) if newest.as_ref().is_none_or(|newest| program.version > newest.version) => newest = Some(program),
            Ok(_) => {}
            Err(fault) => faults.push((claude_code::version_of_copy(&path), fault)),
        }
    }
    let best = newest.as_ref().map_or_else(Version::mine, |newest| newest.version.clone().max(Version::mine()));
    match faults.into_iter().find(|(version, _)| version.as_ref().is_none_or(|version| *version > best)) {
        Some((_, fault)) => fail(format!("the program of the new plugin is not installed, and what was there stays: {fault}")),
        None => Ok(newest),
    }
}

fn versions(computer: &Computer) -> PathBuf {
    computer.state.join("bin/versions")
}

/// The version of the installed program, from the name of its folder.
/// The version of the installed program, None without one.
pub fn installed_version(computer: &Computer) -> Option<Version> {
    let program = computer.installed().canonicalize().ok()?;
    let folder = program.strip_prefix(versions(computer).canonicalize().ok()?).ok()?.iter().next()?;
    Version::of(folder.to_str()?.rsplit_once('-')?.0)
}

/// Make this program the installed one, in one step. One that does not start changes nothing.
pub fn put(computer: &Computer, program: &[u8]) -> Result<()> {
    let (link, versions) = (computer.installed(), versions(computer));
    let _alone = files::lock(computer, "install.lock", true)?;
    if link.is_symlink() && holds(&link, program) {
        return Ok(());
    }
    let part = versions.join(".part");
    let made = place(&versions, &part, program);
    let _ = fs::remove_dir_all(&part); // it is there only after a fault, or beside a place that was good already
    let place = made?;
    let to = Path::new("versions").join(place.file_name().unwrap_or_default()).join("bin/pulsar");
    let new = versions.join(".link");
    files::remove(&new)?; // an install that was stopped left it
    symlink(to, &new).and_then(|()| fs::rename(&new, &link)).map_err(|error| Fault::at(&link, error))?;
    let _ = File::open(&place).and_then(|folder| folder.set_modified(SystemTime::now())); // the order in which they were installed
    forget_old(&versions, &place);
    Ok(())
}

/// The installed program, when its file is still the one that was installed: the name of its folder has the hash of then.
pub fn whole(computer: &Computer) -> Result<PathBuf> {
    let link = computer.installed();
    let file = link.canonicalize().map_err(|_| Fault::at(&link, "is not there. Run `pulsar install` from the plugin"))?;
    let hash = mark(&fs::read(&file).map_err(|error| Fault::at(&file, error))?);
    let name = file.ancestors().nth(2).and_then(Path::file_name).unwrap_or_default().to_string_lossy();
    // `<version>-<hash>`, or `<version>-<hash>.<count>`.
    if name.rsplit_once('-').and_then(|(_, end)| end.split('.').next()) == Some(&hash) {
        return Ok(link);
    }
    Err(Fault::at(
        &file,
        "is not as this program installs it: somebody changed it, or it is the program in Python. Run `pulsar install` from the plugin. A \
         local change is lost then",
    ))
}

/// A fault when the installed program is another one than `plugin`.
pub fn is_the_plugins(computer: &Computer, plugin: &Path) -> Result<()> {
    let theirs = fs::read(plugin).map_err(|error| Fault::at(plugin, error))?;
    if holds(&computer.installed(), &theirs) {
        return Ok(());
    }
    fail("the installed program differs from the plugin's: `pulsar install` from the plugin replaces it, and a local change is lost")
}

/// The start of the hash of a program, which is in the name of its folder.
fn mark(program: &[u8]) -> String {
    digest(&SHA256, program).as_ref().iter().take(6).map(|byte| format!("{byte:02x}")).collect()
}

/// Whether the file is this program, byte for byte.
fn holds(file: &Path, program: &[u8]) -> bool {
    fs::read(file).is_ok_and(|there| there == program)
}

/// The folder of a version, with this program in it. It is made beside its place, and gets its name when it is whole.
fn place(versions: &Path, part: &Path, program: &[u8]) -> Result<PathBuf> {
    if part.exists() {
        fs::remove_dir_all(part).map_err(|error| Fault::at(part, error))?; // an install that was stopped left it
    }
    let file = part.join("bin/pulsar");
    let written = fs::create_dir_all(part.join("bin")).and_then(|()| {
        let mut to = OpenOptions::new().write(true).create_new(true).mode(0o755).open(&file)?;
        to.write_all(program)?;
        to.set_permissions(fs::Permissions::from_mode(0o755))?; // whatever the umask is
        to.sync_all() // the computer may stop between the copy and the move
    });
    written.map_err(|error| Fault::at(&file, error))?;
    let version = Program::at(&file)?.version;
    let hash = mark(program);
    // A place whose file was changed after its install stays, and is not used: a session may run it.
    for count in 1.. {
        let place = versions.join(if count == 1 { format!("{version}-{hash}") } else { format!("{version}-{hash}.{count}") });
        if holds(&place.join("bin/pulsar"), program) {
            return Ok(place);
        }
        if !place.exists() {
            fs::rename(part, &place).map_err(|error| Fault::at(&place, error))?;
            return Ok(place);
        }
    }
    unreachable!("the count has no end")
}

/// Take old versions away: not the last ones, and none that a process runs, such as a session of many hours.
fn forget_old(versions: &Path, place: &Path) {
    let running: HashSet<PathBuf> = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|process| fs::read_link(process.path().join("exe")).ok())
        .collect();
    let runs = |folder: &Path| folder.join("bin/pulsar").canonicalize().is_ok_and(|program| running.contains(&program));
    let named = |path: &Path| path.file_name().is_some_and(|name| !name.as_encoded_bytes().starts_with(b"."));
    let there = fs::read_dir(versions).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut old: Vec<PathBuf> = there.filter(|path| path != place && path.is_dir() && named(path)).collect();
    old.sort_by_key(|path| std::cmp::Reverse(path.metadata().and_then(|about| about.modified()).ok()));
    for folder in old.iter().skip(KEEP - 1).filter(|folder| !runs(folder)) {
        let _ = fs::remove_dir_all(folder); // the next install tries again
    }
}

/// The folder of the person's PATH that has the link for a terminal.
fn folder_for_terminal(computer: &Computer) -> PathBuf {
    variable("PULSAR_LINK_DIR").map_or_else(|| computer.home.join(".local/bin"), PathBuf::from)
}

/// The link through which a terminal finds the installed program. None when it is not there, or leads elsewhere.
pub fn in_terminal(computer: &Computer) -> Option<PathBuf> {
    let link = folder_for_terminal(computer).join("pulsar");
    (link.is_symlink() && claude_code::same(&link, &computer.installed())).then_some(link)
}

/// Only a session of a coding agent has the plugin's folder on its PATH. A terminal finds the command through a link in a
/// folder of the person's PATH.
fn link_for_terminal(computer: &Computer) -> Result<()> {
    let installed = computer.installed();
    let folder = folder_for_terminal(computer);
    let link = folder.join("pulsar");
    if link.is_symlink() && claude_code::same(&link, &installed) {
        computer.tell(format!("the command `pulsar` in a terminal is {}", link.display()));
    } else if link.is_symlink() || link.exists() {
        computer.tell(format!("{} is another file, so it stays. In a terminal, run {}", link.display(), installed.display()));
    } else {
        fs::create_dir_all(&folder).and_then(|()| symlink(&installed, &link)).map_err(|error| Fault::at(&link, error))?;
        computer.tell(format!("the command `pulsar` in a terminal is {}", link.display()));
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !std::env::split_paths(&path).any(|on_path| computer.full(&on_path.to_string_lossy()) == folder) {
        let shell = if variable("SHELL").is_some_and(|shell| shell.ends_with("zsh")) { "~/.zshrc" } else { "~/.bashrc" };
        computer.tell(format!(
            "{0} is not on the PATH, so a terminal does not find `pulsar`. This line repairs it:\n\
             echo 'export PATH=\"{0}:$PATH\"' >> {shell} && . {shell}",
            folder.display()
        ));
    }
    Ok(())
}
