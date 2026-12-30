//! The copies of the program on this computer: `pulsar install` and `pulsar update`.
//!
//! An install puts the program into `<state>/bin/versions/<version>-<hash>/bin/pulsar`, and then moves one link,
//! `<state>/bin/pulsar`, onto it. That move is a single step, so a timer, a hook or a session that names the link gets the old
//! program or the new one. The versions are inside `<state>/bin/` because a session's sandbox lets it read that folder.
//!
//! An update takes the [`release`] that the plugin names, with the owner's seal, and downloads its program. It runs no
//! program that a plugin holds: that one has no seal. The note
//! `<state>/bin/before` names the version that was installed before, for the way back. It can be the program in Python.
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, SystemTime};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::{Errno, ioctl_fionread};

use crate::computer::variable;
use crate::programs::end_of;
use crate::release::{self, Fetch, Release};
use crate::text::{last_line, sha256};
use crate::version::Version;
use crate::{Computer, Fault, Result, claude_code, fail, files, news, old_runs};

/// A slow computer needs less, and a program that hangs does not hold the install for ever.
const START_SECONDS: u64 = 60;
/// Versions that stay on the disk: a process that just started may still read an older one.
const KEEP: usize = 3;
/// This very program, also when an update has replaced its file since it started.
const MYSELF: &str = "/proc/self/exe";

/// The version that the program at `path` says, when it starts.
fn started(path: &Path) -> Result<Version> {
    let mut ask = Command::new(path);
    ask.arg("--version");
    let said = end_of(ask, Some(START_SECONDS));
    let version = said.text().strip_prefix("pulsar ").and_then(Version::of);
    match version.filter(|_| said.ok) {
        Some(version) => Ok(version),
        None if said.err.is_empty() => Err(Fault::at(path, "does not start, or does not say its version")),
        None => Err(Fault::at(path, format!("does not start: {}", last_line(&said.err)))),
    }
}

/// `pulsar install`: this program becomes the installed one, and a terminal finds it. The installed program itself stays:
/// only `pulsar update` replaces it, by a sealed release. True when the app menu has pulsar's icon now.
pub fn install(computer: &Computer) -> Result<bool> {
    let installed = computer.installed();
    let me = std::env::current_exe().map_err(|error| Fault::at(Path::new(MYSELF), error))?;
    if versions(computer).canonicalize().is_ok_and(|versions| me.starts_with(versions)) {
        tell_of_copies(computer, &Version::mine());
        let newest = newest_release(computer, &Version::mine(), release::KEYS)?;
        let newer = newest.is_some_and(|(release, _)| release.version > Version::mine());
        let why = if newer { "`pulsar update` downloads the newer one of the plugin" } else { "no plugin here has a newer one" };
        computer.tell(format!("{} stays, version {}: {why}", installed.display(), Version::mine()));
    } else {
        let program = fs::read(MYSELF).map_err(|error| Fault::at(&me, error))?;
        put(computer, &program).map_err(|fault| Fault::new(format!("nothing is installed: {fault}")))?;
        computer.tell(format!("installed {}, version {}, from {}", installed.display(), Version::mine(), me.display()));
    }
    link_for_terminal(computer)?;
    Ok(icon_in_the_menu(computer))
}

/// `pulsar update`: the coding agent updates its plugin, and what that plugin brings becomes the installed program.
pub fn update(computer: &Computer, fetch: Fetch, keys: &str) -> Result<()> {
    let found = look(computer, keys, None)?;
    // In one go nothing lies between the two halves, so the release is not read a second time.
    install_found(computer, &found, fetch, None)
}

/// What [`look`] found, for [`take`].
pub struct Look {
    /// The version that is on this computer.
    pub there: Version,
    /// The newer one that the plugin names, with the owner's seal.
    pub newer: Option<Version>,
    /// The lines that tell what is new in it. They are a stranger's text, made safe for a terminal.
    pub news: Vec<String>,
    release: Option<Release>,
}

/// Why an account of the coding agent has nothing to update from, with the command that adds it there. For a screen: the
/// person did not choose the account, so the words name it.
pub fn plugin_missing(computer: &Computer) -> Option<String> {
    if !claude_code::plugin_folders(computer).is_empty() {
        return None;
    }
    let account = claude_code::session_account(computer);
    let with = claude_code::account_env(computer, &account).map_or_else(String::new, |(name, folder)| format!("{name}='{folder}' "));
    Some(format!(
        "the account of {} in {} has no plugin of pulsar, so there is nothing to update from. To add it there, run in a \
         terminal:\n{with}claude plugin marketplace add LuCazzola/skills && {with}claude plugin install pulsar@lucazzola",
        claude_code::NAME,
        account.display()
    ))
}

/// The first half of an update: the coding agent updates its plugin, and no program is installed. With `said`, each line
/// that the commands of the coding agent write goes there, as it is; without it they write to the terminal themselves.
pub fn look(computer: &Computer, keys: &str, mut said: Option<&mut dyn FnMut(&str)>) -> Result<Look> {
    let mine = Version::mine();
    if claude_code::plugin_folders(computer).is_empty() {
        return fail(
            "no coding agent on this computer has the pulsar plugin, so there is nothing to update from: \
             README.md has the command that installs pulsar",
        );
    }
    for mut command in claude_code::update_commands(computer) {
        let words: Vec<_> = std::iter::once(command.get_program()).chain(command.get_args()).map(|word| word.to_string_lossy()).collect();
        computer.tell(format!("$ {}", words.join(" ")));
        let ended = match &mut said {
            Some(said) => heard(&mut command, said),
            None => command.status(),
        };
        let why = match ended {
            Ok(status) if status.success() => continue,
            Ok(status) => status.to_string(),
            Err(error) => error.to_string(),
        };
        return fail(format!("{} did not update the plugin ({why}), so the program stays {mine}", claude_code::NAME));
    }
    let there = installed_version(computer).unwrap_or(mine);
    let here = present(computer);
    tell_of_copies(computer, &here);
    let (release, folder) = newest_release(computer, &here, keys)?.unzip();
    let newer = release.as_ref().map(|release| release.version.clone()).filter(|version| *version > there);
    let news = folder.zip(newer.as_ref()).map_or_else(Vec::new, |(folder, newer)| news::since(&folder, &there, newer));
    Ok(Look { there, newer, news, release })
}

/// The second half, some time after [`look`]: install exactly the release that it found. Another one in the plugin's
/// folder by now is refused. `said` is as in [`look`], for what the installed program writes when it finishes the update.
pub fn take(computer: &Computer, found: &Look, fetch: Fetch, keys: &str, said: Option<&mut dyn FnMut(&str)>) -> Result<()> {
    let here = present(computer);
    let now = newest_release(computer, &here, keys)?.map(|(release, _)| release);
    if now != found.release {
        return fail(format!(
            "the plugin names another release than the one that was looked at, so nothing is installed and {here} stays: \
             look again, or run `pulsar update`"
        ));
    }
    install_found(computer, found, fetch, said)
}

/// The version that no release may go under. The plugin's own program can run this, beside an installed one that is newer.
fn present(computer: &Computer) -> Version {
    let mine = Version::mine();
    installed_version(computer).map_or(mine.clone(), |installed| installed.max(mine))
}

/// Install what was found, tell what is new in it, and let the installed program finish. The news comes before that last
/// step, so a fault of it stays the last thing that a person reads.
fn install_found(computer: &Computer, found: &Look, fetch: Fetch, said: Option<&mut dyn FnMut(&str)>) -> Result<()> {
    let here = present(computer);
    match &found.release {
        Some(release) => {
            let cut = |fault: Fault| {
                let plugin = &release.version;
                if *plugin <= here {
                    return fault;
                }
                Fault::new(format!(
                    "{fault}\nthe plugin is {plugin} now and the program is still {here}: run `pulsar update` again, which finishes it"
                ))
            };
            let installed = install_release(computer, release, &here, fetch).map_err(cut)?;
            let linked = link_for_terminal(computer);
            icon_in_the_menu(computer);
            // Whatever became of the link: the next update finds this program installed, and would tell nothing.
            if installed {
                found.news.iter().for_each(|line| computer.tell(line));
            }
            // The new program is in its place already, so these are other words than those of `cut`.
            linked.map_err(|fault| {
                Fault::new(format!(
                    "{fault}\nthe program {} is installed, and only the link for a terminal failed.\nRepair what the line above \
                     names, and run `pulsar update` again, which makes the link",
                    present(computer)
                ))
            })?;
        }
        None => computer.tell(format!("no plugin here names a release of the owner that is newer than {here}: it stays")),
    }
    hand_over(computer, said)
}

/// Run a command of the coding agent, and give the caller each line that it writes, to either output, in their order. It
/// gets no input: nobody sees a question of it to answer. The end of the command ends the wait: a program that it leaves
/// behind holds the pipe open, so nobody waits for the pipe's end.
fn heard(command: &mut Command, said: &mut dyn FnMut(&str)) -> io::Result<ExitStatus> {
    let (mut read, write) = io::pipe()?;
    command.stdin(Stdio::null()).stdout(write.try_clone()?).stderr(write);
    let mut child = command.spawn()?;
    // The command holds the writing end until it gets another one, and until then the reading has no end.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let (mut line, mut bytes) = (Vec::new(), [0; 4096]);
    loop {
        let ended = child.try_wait()?;
        // Take what is in the pipe now and no more, so one that writes on holds nothing up. After the end of the command,
        // that is all that it wrote.
        let mut waiting = ioctl_fionread(&read)?;
        while waiting > 0 {
            let most = usize::try_from(waiting).map_or(bytes.len(), |waiting| waiting.min(bytes.len()));
            let count = read.read(&mut bytes[..most])?;
            if count == 0 {
                break;
            }
            waiting = waiting.saturating_sub(count as u64);
            for part in bytes[..count].split_inclusive(|byte| *byte == b'\n') {
                line.extend_from_slice(part);
                if line.pop_if(|byte| *byte == b'\n').is_some() {
                    said(&String::from_utf8_lossy(&line));
                    line.clear();
                }
            }
        }
        if ended.is_some() {
            break;
        }
        // Wake for the next words, or soon, to see whether the command ended.
        let mut on = [PollFd::new(&read, PollFlags::IN)];
        match poll(&mut on, Timespec::try_from(Duration::from_millis(10)).ok().as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
        // Nobody can write any more, and nothing is left to read: only the end of the command is to come.
        if on[0].revents().contains(PollFlags::HUP) && ioctl_fionread(&read)? == 0 {
            break;
        }
    }
    if !line.is_empty() {
        said(&String::from_utf8_lossy(&line));
    }
    child.wait()
}

/// The installed program looks after what only it knows, such as the templates of its release. It is the one with the seal.
fn hand_over(computer: &Computer, said: Option<&mut dyn FnMut(&str)>) -> Result<()> {
    let program = computer.installed();
    if !program.exists() {
        return Ok(());
    }
    let mut after = Command::new(&program);
    after.args(["update", "--after"]);
    let ended = match said {
        Some(said) => heard(&mut after, said),
        None => after.status(),
    };
    if ended.is_ok_and(|status| status.success()) {
        return Ok(());
    }
    fail(format!(
        "the plugin and the program {} are up to date, and the rest of the update did not finish: run `pulsar update` again",
        present(computer)
    ))
}

/// A program inside a plugin has no seal, so it is never run. Who has one is told why nothing came of it.
fn tell_of_copies(computer: &Computer, here: &Version) {
    let copies = claude_code::plugin_copies(computer);
    if let Some(version) = copies.iter().filter_map(|copy| claude_code::version_of_copy(copy)).filter(|version| version > here).max() {
        computer.tell(format!("the plugin {version} holds a program, which has no seal of the owner: it is not run"));
    }
}

/// Download the program of a release and install it. An older one never takes the place of a newer one. True when this run
/// installed the program.
fn install_release(computer: &Computer, release: &Release, here: &Version, fetch: Fetch) -> Result<bool> {
    let version = &release.version;
    let mut now = false;
    if version < here {
        return fail(format!(
            "the release {version} of the plugin is older than the program here, {here}, so it is refused and {here} stays. \
             `pulsar update --back` returns to the version before"
        ));
    } else if fs::read(computer.installed()).is_ok_and(|there| release.is(&there)) {
        computer.tell(format!("{} is the program of the release {version} already", computer.installed().display()));
    } else {
        // A repair of a file that was changed here is no news. Another program under the version that was installed is.
        let again = installed_version(computer).as_ref() == Some(version) && whole(computer).is_ok();
        let done = release.program(fetch).and_then(|program| install_bytes(computer, &program, Some(version)));
        match done.map_err(|fault| Fault::new(format!("nothing is installed, and what was there stays: {fault}")))? {
            Put::Newer(newer) => computer.tell(format!("the program here is {newer}, newer than the plugin's: it stays")),
            Put::Installed => {
                now = true;
                if again {
                    computer.tell(format!(
                        "the release {version} names another program than the one installed under that version: it was published \
                         again, and it takes its place"
                    ));
                }
                computer.tell(format!(
                    "installed {}, version {version}. `pulsar update --back` returns to the one before",
                    computer.installed().display()
                ));
            }
        }
    }
    Ok(now)
}

/// The newest release that a plugin names, and the folder of that plugin. A file that cannot be read is a fault when it should be newer than `here`.
fn newest_release(computer: &Computer, here: &Version, keys: &str) -> Result<Option<(Release, PathBuf)>> {
    let mut newest: Option<(Release, PathBuf)> = None;
    for folder in claude_code::plugin_folders(computer) {
        let file = folder.join(release::FILE);
        if !file.exists() {
            continue;
        }
        match Release::read(&file, keys, &computer.state) {
            Ok(release) if newest.as_ref().is_none_or(|(newest, _)| release.version > newest.version) => {
                newest = Some((release, folder));
            }
            Ok(_) => {}
            Err(fault) => {
                if folder.file_name().and_then(|name| Version::of(name.to_str()?)).is_none_or(|version| version > *here) {
                    return Err(fault);
                }
            }
        }
    }
    Ok(newest)
}

fn versions(computer: &Computer) -> PathBuf {
    computer.state.join("bin/versions")
}

/// The version of the installed program, None without one.
pub fn installed_version(computer: &Computer) -> Option<Version> {
    Version::of(&version_of(&installed_folder(computer)?))
}

/// Make this program the installed one, in one step. One that does not start changes nothing.
pub fn put(computer: &Computer, program: &[u8]) -> Result<()> {
    install_bytes(computer, program, None).map(drop)
}

/// What became of a program that was to be installed.
enum Put {
    Installed,
    /// This newer one is installed, so nothing changed.
    Newer(Version),
}

/// The same, and with `expected` a program that says another version changes nothing, and neither does one that is older
/// than the installed one.
fn install_bytes(computer: &Computer, program: &[u8], expected: Option<&Version>) -> Result<Put> {
    let (link, versions) = (computer.installed(), versions(computer));
    let _alone = files::lock(computer, "install.lock", true)?;
    // Under the lock: another update may have installed a newer one while this one was downloaded.
    if let Some(newer) = expected.and_then(|expected| installed_version(computer).filter(|installed| installed > expected)) {
        return Ok(Put::Newer(newer));
    }
    if link.is_symlink() && holds(&link, program) {
        return Ok(Put::Installed);
    }
    // Kept until the link has moved.
    let _no_run = old_is_installed(computer).then(|| old_runs::hold_off(computer)).transpose()?;
    let part = versions.join(".part");
    let made = place(&versions, &part, program, expected);
    let _ = fs::remove_dir_all(&part); // it is there only after a fault, or beside a place that was good already
    let place = made?;
    let name = PathBuf::from(place.file_name().unwrap_or_default());
    // The same version again, such as the repair of a changed file, is no step to go back from: the note keeps its name.
    let before = installed_folder(computer).filter(|before| version_of(before) != version_of(&name)).or_else(|| before_folder(computer));
    if let Some(before) = &before {
        files::write_whole(&note_before(computer), &format!("{}\n", before.display()))?;
    }
    point_to(computer, &name)?;
    let kept: Vec<PathBuf> = std::iter::once(place).chain(before.map(|before| versions.join(before))).collect();
    forget_old(&versions, &kept);
    Ok(Put::Installed)
}

/// Move the link onto the program of one folder of the versions, in one step.
fn point_to(computer: &Computer, name: &Path) -> Result<()> {
    let (link, versions) = (computer.installed(), versions(computer));
    let to = Path::new("versions").join(name).join("bin/pulsar");
    let new = versions.join(".link");
    files::remove(&new)?; // an install that was stopped left it
    symlink(to, &new).and_then(|()| fs::rename(&new, &link)).map_err(|error| Fault::at(&link, error))?;
    let _ = File::open(versions.join(name)).and_then(|folder| folder.set_modified(SystemTime::now())); // the order of use
    Ok(())
}

/// The version in the name of a folder, `<version>-<hash>` or `<version>-<hash>.<count>`.
fn version_of(folder: &Path) -> String {
    folder.to_string_lossy().rsplit_once('-').map_or_else(String::new, |(version, _)| version.to_string())
}

/// Whether the program still has the hash that the name of its folder has from its install.
fn as_installed(folder: &Path, program: &[u8]) -> bool {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    name.rsplit_once('-').and_then(|(_, end)| end.split('.').next()) == Some(&mark(program))
}

/// The folder of the installed program, by its name in the versions. None without one.
fn installed_folder(computer: &Computer) -> Option<PathBuf> {
    let program = computer.installed().canonicalize().ok()?;
    let inside = program.strip_prefix(versions(computer).canonicalize().ok()?).ok()?;
    inside.iter().next().map(PathBuf::from)
}

/// Whether the folder of a version has the program in Python.
fn is_python(folder: &Path) -> bool {
    folder.join("pulsar_core").is_dir()
}

fn old_is_installed(computer: &Computer) -> bool {
    installed_folder(computer).is_some_and(|folder| is_python(&versions(computer).join(folder)))
}

fn note_before(computer: &Computer) -> PathBuf {
    computer.state.join("bin/before")
}

/// The folder that the note names, when it is still there. It is one name, never a way to another place.
fn before_folder(computer: &Computer) -> Option<PathBuf> {
    let text = fs::read_to_string(note_before(computer)).ok()?;
    let name = Path::new(text.trim());
    let one = name.file_name() == Some(name.as_os_str());
    (one && versions(computer).join(name).join("bin/pulsar").is_file()).then(|| name.into())
}

/// The version that [`back`] would return to. None when there is none.
pub fn version_before(computer: &Computer) -> Option<String> {
    let now = installed_folder(computer)?;
    let before = before_folder(computer).filter(|before| *before != now)?;
    Some(version_of(&before))
}

/// The file of the program that [`back`] would return to.
pub fn program_before(computer: &Computer) -> Option<PathBuf> {
    before_folder(computer).map(|folder| versions(computer).join(folder).join("bin/pulsar"))
}

/// `pulsar update --back`: the version that was installed before takes its place again, once it has started.
pub fn back(computer: &Computer) -> Result<()> {
    let _alone = files::lock(computer, "install.lock", true)?;
    let versions = versions(computer);
    let now = installed_folder(computer);
    let before = before_folder(computer).filter(|before| Some(before) != now.as_ref());
    let (Some(now), Some(before)) = (now, before) else {
        return fail("there is no version before this one on this computer, so nothing changes");
    };
    let folder = versions.join(&before);
    let program = folder.join("bin/pulsar");
    // The name of a folder in Python has the hash of all its files, `pulsar_core/` too, and not that of this one file. So
    // only its start is asked for.
    let python = is_python(&folder);
    if !python && !as_installed(&folder, &fs::read(&program).map_err(|error| Fault::at(&program, error))?) {
        return Err(Fault::at(&program, "was changed after its install, so nothing changes"));
    }
    // `--help`, not `--version`: the program in Python knows no other.
    let mut ask = Command::new(&program);
    ask.arg("--help").env_remove("PULSAR_SESSION").env_remove("PULSAR_STARTED_AGAIN"); // with these Python starts as another one
    let said = end_of(ask, Some(START_SECONDS));
    if !said.ok {
        return Err(Fault::at(&program, format!("does not start, so nothing changes: {}", last_line(&said.err))));
    }
    let _no_run = (old_is_installed(computer) && !python).then(|| old_runs::hold_off(computer)).transpose()?;
    files::write_whole(&note_before(computer), &format!("{}\n", now.display()))?;
    point_to(computer, &before)?;
    computer.tell(format!(
        "{} is version {} again, in place of {}. To take {} again: {} update --back",
        computer.installed().display(),
        version_of(&before),
        version_of(&now),
        version_of(&now),
        versions.join(&now).join("bin/pulsar").display()
    ));
    Ok(())
}

/// The installed program, when its file is still the one that was installed: the name of its folder has the hash of then.
pub fn whole(computer: &Computer) -> Result<PathBuf> {
    let link = computer.installed();
    let file = link
        .canonicalize()
        .map_err(|_| Fault::at(&link, "is not there. Run `pulsar update`, or `pulsar install` with a downloaded program"))?;
    let program = fs::read(&file).map_err(|error| Fault::at(&file, error))?;
    if file.ancestors().nth(2).is_some_and(|folder| as_installed(folder, &program)) {
        return Ok(link);
    }
    Err(Fault::at(
        &file,
        "is not as this program installs it: somebody changed it, or it is the program in Python. Run `pulsar update`, or \
         `pulsar install` with a downloaded program. A local change is lost then",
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
    sha256(program)[..12].to_string()
}

/// Whether the file is this program, byte for byte.
fn holds(file: &Path, program: &[u8]) -> bool {
    fs::read(file).is_ok_and(|there| there == program)
}

/// The folder of a version, with this program in it. It is made beside its place, and gets its name when it is whole.
fn place(versions: &Path, part: &Path, program: &[u8], expected: Option<&Version>) -> Result<PathBuf> {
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
    let version = started(&file)?;
    if let Some(expected) = expected.filter(|expected| **expected != version) {
        return fail(format!("the downloaded program says version {version}, and the release names {expected}"));
    }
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

/// Take old versions away: not the last ones, none of `kept`, and none that a process runs, such as a session of many hours.
/// The first of `kept` is the new one, and it counts as one of the last.
fn forget_old(versions: &Path, kept: &[PathBuf]) {
    let running: HashSet<PathBuf> = fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|process| fs::read_link(process.path().join("exe")).ok())
        .collect();
    let runs = |folder: &Path| folder.join("bin/pulsar").canonicalize().is_ok_and(|program| running.contains(&program));
    let named = |path: &Path| path.file_name().is_some_and(|name| !name.as_encoded_bytes().starts_with(b"."));
    let there = fs::read_dir(versions).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut old: Vec<PathBuf> = there.filter(|path| kept.first() != Some(path) && path.is_dir() && named(path)).collect();
    old.sort_by_key(|path| std::cmp::Reverse(path.metadata().and_then(|about| about.modified()).ok()));
    for folder in old.iter().skip(KEEP - 1).filter(|folder| !kept.contains(folder) && !runs(folder)) {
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

/// A computer whose menu cannot be written has the program all the same. True when the icon is there.
fn icon_in_the_menu(computer: &Computer) -> bool {
    menu_entry(computer).unwrap_or_else(|fault| {
        computer.warn(format!("the app menu gets no icon: {fault}"));
        false
    })
}

/// The line by which an entry of the app menu is known as pulsar's own.
const OURS: &str = "X-Pulsar=app";

/// The icon in the app menu, which opens the local app. Each install writes the same two files again. False when another
/// program's entry stays in its place.
fn menu_entry(computer: &Computer) -> Result<bool> {
    let data = variable("XDG_DATA_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let data = data.unwrap_or_else(|| computer.home.join(".local/share"));
    let entry = data.join("applications/pulsar.desktop");
    let there = fs::symlink_metadata(&entry).is_ok();
    if there && !fs::read_to_string(&entry).is_ok_and(|text| text.lines().any(|line| line == OURS)) {
        computer.tell(format!("{} is not of pulsar, so it stays: the app menu gets no icon", entry.display()));
        return Ok(false);
    }
    // A quoted word of `Exec` takes a `\` before these, and the file reads each `\` once more.
    let mut program = String::new();
    for sign in computer.installed().to_string_lossy().chars() {
        match sign {
            '"' | '`' | '$' => program.extend(["\\\\", &sign.to_string()]),
            '\\' => program.push_str("\\\\\\\\"),
            '%' => program.push_str("%%"),
            _ => program.push(sign),
        }
    }
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Pulsar\nComment=Agents that work alone\nExec=\"{program}\" open\n\
         Icon=pulsar\nTerminal=false\nCategories=Development;\n{OURS}\n"
    );
    for (file, text) in [(data.join("icons/hicolor/scalable/apps/pulsar.svg"), ICON), (entry, text.as_str())] {
        let folder = file.parent().ok_or_else(|| Fault::at(&file, "is no file"))?;
        fs::create_dir_all(folder).map_err(|error| Fault::at(folder, error))?;
        files::write_whole(&file, text)?;
    }
    Ok(true)
}

/// A star with its two beams.
const ICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\">\
    <rect width=\"64\" height=\"64\" rx=\"14\" fill=\"#171a2e\"/>\
    <path d=\"M14 54 50 10\" stroke=\"#8f9cff\" stroke-width=\"4\" stroke-linecap=\"round\"/>\
    <circle cx=\"32\" cy=\"32\" r=\"11\" fill=\"#fff\"/></svg>\n";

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
