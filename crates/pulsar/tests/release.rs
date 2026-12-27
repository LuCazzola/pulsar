//! A release as a computer gets it: `release/installer.sh`, `pulsar update` and the way back. A small server of this test
//! stands in for the release page.
//!
//! The released program has the owner's keys inside, and nothing gives it another one. So a case that needs a release to be
//! taken makes keys of its own, and runs the update as `the_update_of_a_test`: this test program, with the real update.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use shared::program;
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tempfile::TempDir;

mod publish;
mod site;
use site::{Site, download, release};

const MINE: &str = env!("CARGO_BIN_EXE_pulsar");
const INSTALLER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../release/installer.sh");
const COPIES: &str = ".claude/plugins/cache/lucazzola/pulsar";

fn says(version: &str) -> Vec<u8> {
    format!("#!/bin/sh\necho 'pulsar {version}'\n").into_bytes()
}

fn text(done: &Output) -> String {
    String::from_utf8_lossy(&done.stdout).into_owned() + &String::from_utf8_lossy(&done.stderr)
}

/// A computer with a coding agent that says "yes" to each command, and the site of the releases.
struct Here {
    folder: TempDir,
    site: Site,
    /// The public keys of this case, one a line: the two that can seal for this "owner".
    keys: String,
}

/// The update of the program, with the keys of a test. Without them in the environment it does nothing.
#[test]
fn the_update_of_a_test() {
    let Ok(keys) = std::env::var("TEST_SEAL_KEYS") else { return };
    let done = base::Computer::here().and_then(|computer| {
        computer.keep_private();
        base::install::update(&computer, &github::download::file, &keys)
    });
    if let Err(fault) = done {
        eprintln!("pulsar: {fault}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

/// "Look" and "take" one by one, as the app calls them. `TEST_BETWEEN` is a line of the shell that runs between the two.
#[test]
fn the_look_and_take_of_a_test() {
    let Ok(keys) = std::env::var("TEST_LOOK_KEYS") else { return };
    let done = base::Computer::here().and_then(|computer| {
        computer.keep_private();
        let mut words = |line: &str| println!("said: {line}");
        let found = base::install::look(&computer, &keys, Some(&mut words))?;
        println!("there: {}, newer: {}", found.there, found.newer.as_ref().map_or("none".into(), ToString::to_string));
        found.news.iter().for_each(|line| println!("found: {line}"));
        println!("unchanged: {:?}", base::install::installed_version(&computer).map(|version| version.to_string()));
        if let Ok(between) = std::env::var("TEST_BETWEEN") {
            assert!(Command::new("sh").args(["-c", &between]).status().expect("sh starts").success());
        }
        // The app hears the new program too.
        let hear = std::env::var_os("TEST_HEAR_TAKE").map(|_| &mut words as &mut dyn FnMut(&str));
        base::install::take(&computer, &found, &github::download::file, &keys, hear)
    });
    if let Err(fault) = done {
        eprintln!("pulsar: {fault}");
        std::process::exit(1);
    }
    std::process::exit(0);
}

/// The seal that `ssh-keygen` makes with the key in the file `key`, for the use `namespace`.
fn seal(key: &Path, namespace: &str, text: &[u8]) -> Vec<u8> {
    let mut sign = Command::new("ssh-keygen");
    sign.args(["-Y", "sign", "-q", "-n", namespace, "-f"]).arg(key).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut sign = sign.spawn().expect("ssh-keygen starts");
    sign.stdin.take().expect("its input").write_all(text).expect("it reads");
    let done = sign.wait_with_output().expect("it ends");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    done.stdout
}

/// A new key without a passphrase in the file `at`, and its public line.
fn key(at: &Path) -> String {
    let mut make = Command::new("ssh-keygen");
    make.args(["-q", "-t", "ed25519", "-N", "", "-C", "a test", "-f"]).arg(at);
    assert!(make.status().expect("ssh-keygen starts").success());
    fs::read_to_string(at.with_extension("pub")).expect("the public key")
}

impl Here {
    fn new() -> Here {
        let mut here = Here { folder: tempfile::tempdir().expect("a folder"), site: Site::start(), keys: String::new() };
        for name in ["home", "tmp", "box"] {
            fs::create_dir(here.path(name)).expect("a folder");
        }
        program(&here.path("bin/claude"), b"#!/bin/sh\nexit 0\n");
        here.keys = key(&here.path("first")) + &key(&here.path("second"));
        key(&here.path("stranger"));
        // All that the installer may use, and no `python3`, `cargo` or `rustc`.
        for name in ["sh", "bash", "uname", "mktemp", "rm", "chmod", "curl", "sha256sum", "git", "tr", "wc", "ssh-keygen"] {
            let found = ["/usr/bin", "/bin"].iter().map(|folder| Path::new(folder).join(name)).find(|path| path.exists());
            symlink(found.unwrap_or_else(|| panic!("{name} is not here")), here.path("box").join(name)).expect("a link");
        }
        here
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("the folder").join(name)
    }

    fn command(&self, program: &Path, path: &str) -> Command {
        let mut command = Command::new(program);
        command.env_clear().env("HOME", self.path("home")).env("PATH", path).env("TMPDIR", self.path("tmp"));
        command.env("PULSAR_SITE", &self.site.address).env("PULSAR_DIGESTS", format!("{}/digests", self.site.address));
        command.stdin(Stdio::null()).current_dir(self.path("home"));
        command
    }

    /// `release/installer.sh` with the keys of this case where the owner's are.
    fn script(&self) -> PathBuf {
        let script = fs::read_to_string(INSTALLER).expect("the installer");
        let (before, rest) = script.split_once("\n    keys=\"").expect("the keys of the installer");
        let (_, after) = rest.split_once("\"\n").expect("their end");
        let own = self.path("installer.sh");
        fs::write(&own, format!("{before}\n    keys=\"{}\"\n{after}", self.keys)).expect("the script");
        own
    }

    fn installer(&self) -> Output {
        let mut command = self.command(&self.path("box/sh"), &self.path("box").display().to_string());
        command.arg(self.script()).output().expect("sh starts")
    }

    /// The release file on the site, with the seal of the first key beside it.
    fn digests(&self, text: &str) {
        self.site.put("/digests", text.as_bytes(), false);
        self.site.put("/digests.sig", &seal(&self.path("first"), "pulsar-release", text.as_bytes()), false);
    }

    fn start(&self, program: &Path, args: &[&str]) -> Output {
        let path = format!("{}:/usr/bin:/bin", self.path("bin").display());
        self.command(program, &path).args(args).output().expect("it starts")
    }

    fn link(&self) -> PathBuf {
        self.path("home/.local/share/pulsar/bin/pulsar")
    }

    fn installed(&self) -> PathBuf {
        self.link().canonicalize().expect("an installed program")
    }

    /// The way back, by the installed program.
    fn back(&self) -> Output {
        self.start(&self.link(), &["update", "--back"])
    }

    /// An update with the keys of this case, on the PATH `path`.
    fn update_on(&self, path: &str) -> Output {
        let mut command = self.command(&std::env::current_exe().expect("this program"), path);
        command.args(["--exact", "the_update_of_a_test", "--nocapture"]).env("TEST_SEAL_KEYS", &self.keys);
        command.output().expect("it starts")
    }

    fn update(&self) -> Output {
        self.update_on(&format!("{}:/usr/bin:/bin", self.path("bin").display()))
    }

    /// A version of the plugin that names a release, and holds no program.
    fn plugin(&self, version: &str, release: &str) {
        let file = self.path("home").join(COPIES).join(version).join(".claude-plugin/release");
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        fs::write(&file, release).expect("the file of the release");
        fs::write(file.with_extension("sig"), seal(&self.path("first"), "pulsar-release", release.as_bytes())).expect("its seal");
    }
}

#[test]
fn the_installer_takes_only_the_program_that_the_digest_names() {
    let here = Here::new();
    let mine = fs::read(MINE).expect("the program");
    let version = env!("CARGO_PKG_VERSION");
    let good = release(version, &mine);
    let mut other = mine.clone();
    other[100] ^= 1;
    for (what, digests, served, cut, said) in [
        ("one changed byte", good.as_str(), &other, false, "is not the program of the release"),
        ("no digest", "version 0.4.0-dev\n", &mine, false, "has no digest"),
        ("no release file", "", &mine, false, "names no version"),
        ("a version that is a path", &good.replace(version, "../../x"), &mine, false, "names no version"),
        ("a download that stops", &good, &mine, true, "did not come whole"),
    ] {
        here.digests(digests);
        here.site.put(&download(version), served, cut);
        let done = here.installer();
        assert!(!done.status.success() && text(&done).contains(said), "{what}: {}", text(&done));
        assert!(!here.link().exists(), "{what}: something was installed");
    }

    here.digests(&good);
    here.site.put(&download(version), &mine, false);
    here.site.asked();
    let done = here.installer();
    assert!(done.status.success() && text(&done).contains("pulsar setup"), "{}", text(&done));
    assert!(fs::read(here.installed()).expect("it") == mine, "the installed program is another one");
    assert_eq!(here.site.asked(), ["/digests".to_string(), "/digests.sig".to_string(), download(version)]);

    // A processor without a program gets an error that names it, and nothing is asked for.
    fs::remove_file(here.path("box/uname")).expect("the link");
    program(&here.path("box/uname"), b"#!/bin/sh\n[ \"$1\" = -m ] && echo riscv64 || echo Linux\n");
    let done = here.installer();
    assert!(!done.status.success() && text(&done).contains("riscv64"), "{}", text(&done));
    assert_eq!(here.site.asked(), Vec::<String>::new());
}

#[test]
fn an_update_downloads_only_a_newer_program_with_its_digest() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let before = here.installed();
    let new = says("9.0.0");
    here.plugin("9.0.0", &release("9.0.0", &new));

    let refused = |what: &str, said: &str| {
        let done = here.update();
        assert!(!done.status.success() && text(&done).contains(said), "{what}: {}", text(&done));
        assert_eq!(here.installed(), before, "{what}");
    };
    here.site.put(&download("9.0.0"), &says("9.0.1"), false);
    refused("one changed byte", "its digest is another");
    here.site.put(&download("9.0.0"), &new, true);
    refused("a download that stops", "stopped in the middle");
    here.site.put(&download("9.0.0"), &new, false);
    here.plugin("9.0.0", "version 9.0.0\n");
    refused("no digest", "has not exactly one digest");
    here.plugin("9.0.0", &(release("9.0.0", &new) + "see https://evil.example/pulsar\n"));
    refused("a line that is no digest", "no version and no digest");
    let lies = says("8.0.0");
    here.plugin("9.0.0", &release("9.0.0", &lies));
    here.site.put(&download("9.0.0"), &lies, false);
    refused("an older program under a newer name", "the release names 9.0.0");

    here.site.put(&download("9.0.0"), &new, false);
    here.plugin("9.0.0", &release("9.0.0", &new));
    here.site.asked();
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(fs::read(here.installed()).expect("it"), new);
    // The next step is the line of an install alone.
    assert!(!text(&done).contains("your app menu") && !text(&done).contains("folder of your repository"), "{}", text(&done));
    assert_eq!(here.site.asked(), [download("9.0.0")], "it asks at the one address that the release leads to");

    // An older release, with its own good seal, is refused: it never takes the place of a newer program.
    fs::remove_dir_all(here.path("home").join(COPIES)).expect("the plugin");
    here.plugin("8.0.0", &release("8.0.0", &says("8.0.0")));
    let now = here.installed();
    let done = here.update();
    assert!(!done.status.success() && text(&done).contains("is older than the program here"), "{}", text(&done));
    assert_eq!((here.installed(), here.site.asked()), (now, vec![]));
}

/// The program in Python answers `--help`, and no `--version`.
const OLD: &[u8] = b"#!/bin/sh\n[ \"$1\" = --help ] && exit 0\necho 'usage: pulsar' >&2\nexit 2\n";

#[test]
fn the_way_back_starts_the_version_before_first() {
    let here = Here::new();
    let none = here.start(Path::new(MINE), &["update", "--back"]);
    assert!(!none.status.success() && text(&none).contains("no version before"), "{}", text(&none));

    let old = here.path("home/.local/share/pulsar/bin/versions/0.3.22-0123456789ab/bin/pulsar");
    program(&old, OLD);
    // What marks a version in Python: its name has a hash of all its files.
    fs::create_dir_all(old.ancestors().nth(2).expect("its folder").join("pulsar_core")).expect("its modules");
    symlink(&old, here.link()).expect("the link of an install in Python");
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let new = here.installed();

    program(&old, b"#!/bin/sh\necho 'no python3' >&2\nexit 1\n");
    let broken = here.back();
    assert!(!broken.status.success() && text(&broken).contains("no python3"), "{}", text(&broken));
    assert_eq!(here.installed(), new, "a program that does not start took the place");

    program(&old, OLD);
    let done = here.back();
    assert!(done.status.success() && text(&done).contains("is version 0.3.22 again"), "{}", text(&done));
    assert_eq!(here.installed(), old);
    // The program in Python has no way back, so the line names the one that has it.
    assert!(text(&done).contains(&format!("{} update --back", new.display())), "{}", text(&done));
    let again = here.start(&new, &["update", "--back"]);
    assert!(again.status.success() && text(&again).contains(&format!("version {} again", env!("CARGO_PKG_VERSION"))), "{}", text(&again));
    assert_eq!(here.installed(), new);
}

#[test]
fn a_repair_keeps_the_way_back_and_a_changed_program_is_no_way_back() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let first = here.installed();
    let new = says("9.0.0");
    here.plugin("9.0.0", &release("9.0.0", &new));
    here.site.put(&download("9.0.0"), &new, false);
    assert!(here.update().status.success());

    // The installed program is changed, and an update repairs it.
    program(&here.installed(), b"#!/bin/sh\necho 'pulsar 9.0.0' # changed\n");
    let repair = here.update();
    assert!(repair.status.success(), "{}", text(&repair));
    assert_eq!(fs::read(here.installed()).expect("it"), new);
    let back = here.start(Path::new(MINE), &["update", "--back"]);
    assert!(back.status.success(), "{}", text(&back));
    assert_eq!(here.installed(), first);

    // The version before is changed: it starts, and it still does not take the place.
    let other = here.start(&first, &["update", "--back"]);
    assert!(other.status.success(), "{}", text(&other));
    let now = here.installed();
    program(&first, b"#!/bin/sh\nexit 0\n");
    let refused = here.start(Path::new(MINE), &["update", "--back"]);
    assert!(!refused.status.success() && text(&refused).contains("was changed after its install"), "{}", text(&refused));
    assert_eq!(here.installed(), now);
}

#[test]
fn the_version_of_the_way_back_stays_on_the_disk() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let first = here.installed();
    for version in ["9.1.0", "9.2.0", "9.3.0", "9.4.0"] {
        let new = says(version);
        here.plugin(version, &release(version, &new));
        here.site.put(&download(version), &new, false);
        let done = here.update();
        assert!(done.status.success(), "{}", text(&done));
    }
    let versions = here.path("home/.local/share/pulsar/bin/versions");
    let there = || fs::read_dir(&versions).expect("the versions").flatten().filter(|entry| entry.path().is_dir()).count();
    assert_eq!((there(), first.exists()), (3, false));
    // The one before is the oldest of all by its date, as after a long time without use. It stays.
    let note = here.path("home/.local/share/pulsar/bin/before");
    let before = versions.join(fs::read_to_string(&note).expect("the note").trim());
    fs::File::open(&before).and_then(|folder| folder.set_modified(std::time::UNIX_EPOCH)).expect("an old date");
    let done = here.start(Path::new(MINE), &["update", "--back"]);
    assert!(done.status.success() && text(&done).contains("9.3.0 again, in place of 9.4.0"), "{}", text(&done));
    assert_eq!(there(), 3);
}

/// The installer and an update read a release by the same rules: one list of bad files, and both refuse each.
#[test]
fn the_installer_and_an_update_refuse_the_same_release_files() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let before = here.installed();
    let new = says("9.0.0");
    let good = release("9.0.0", &new);
    let digest = good.lines().last().expect("the digest");
    let other = release("9.0.0", b"other").lines().last().expect("the digest").to_string();
    here.site.put(&download("9.0.0"), &new, false);
    let computer = tempfile::tempdir().expect("a folder");
    for bad in [
        format!("{good}{other}\n"),
        format!("version 9.0.0\n{other}\n{digest}\n"),
        format!("{good}version 9.0.1\n"),
        format!("version latest\n{good}"),
        format!("{good}version\n"),
        format!("version 9.0\n{digest}\n"),
        format!("version 9.0.0.1\n{digest}\n"),
        format!("version 9.0.0-\n{digest}\n"),
        format!("version ../9.0.0\n{digest}\n"),
        format!("version 9.0.0 9.0.1\n{digest}\n"),
        format!("version 9.0.0\n{digest} and-more\n"),
        format!("{good}see https://evil.example/pulsar\n"),
        // A `\r` before the words of a line: a shell's `read` can give an empty first word there.
        format!("{good}\r{other}\n"),
        format!("{good} \r {other}\n"),
        format!("{good}\rversion 9.0.1\n"),
        format!("{good}\rversion 9.0.1"),
        format!("{good}\rsee https://evil.example/pulsar\n"),
        format!("{good}{}\n", "0".repeat(64)),
        format!("{good}{} pulsar-other\n", "A".repeat(64)),
        format!("version 9.0.0\n{}\n", digest.to_uppercase()),
        // White space that only one of the two readers knows as such, after a second digest for this processor.
        format!("{good}{other}\u{c}\n"),
        format!("{good}{other}\u{b}\n"),
        format!("{good}{other}\u{a0}\n"),
        format!("version 9.0.0\0\n{digest}\n"),
        digest.to_string(),
        "version 9.0.0\n".to_string(),
        String::new(),
    ] {
        here.plugin("9.0.0", &bad);
        let update = here.update();
        assert!(!update.status.success(), "an update takes {bad:?}: {}", text(&update));
        assert_eq!(here.installed(), before, "{bad:?}");

        here.digests(&bad);
        let fresh = computer.path().join(".local/share/pulsar/bin/pulsar");
        // `sh` is dash on the systems of a release. A person can start it with bash too, which reads other bytes.
        for shell in ["box/sh", "box/bash"] {
            let mut command = here.command(&here.path(shell), &here.path("box").display().to_string());
            let installer = command.env("HOME", computer.path()).arg(here.script()).output().expect("a shell starts");
            assert!(!installer.status.success(), "the installer in {shell} takes {bad:?}: {}", text(&installer));
            assert!(!fresh.exists(), "{shell} {bad:?}");
        }
    }

    // A comment, a blank line, another processor's digest, Windows line ends and no end of the last line: both take those.
    let harmless = format!("# a note\r\n\r\n{} pulsar-other\r\nversion 9.0.0\r\n  {digest}", "0".repeat(64));
    here.digests(&harmless);
    let mut command = here.command(&here.path("box/sh"), &here.path("box").display().to_string());
    let installer = command.env("HOME", computer.path()).arg(here.script()).output().expect("sh starts");
    // The program of this release is a script, so the installer ends with what that says.
    assert!(installer.status.success(), "{}", text(&installer));
    here.plugin("9.0.0", &harmless);
    let update = here.update();
    assert!(update.status.success(), "{}", text(&update));
    assert_eq!(fs::read(here.installed()).expect("it"), new);
}

/// A `curl` that only says how it was started.
#[test]
fn from_an_https_address_the_installer_follows_no_redirect_away_from_it_and_reads_no_endless_answer() {
    let here = Here::new();
    fs::remove_file(here.path("box/curl")).expect("the link");
    program(&here.path("box/curl"), b"#!/bin/sh\necho \"curl $*\" >&2\nexit 1\n");
    for (address, only) in [("https://example.invalid/digests", true), ("http://127.0.0.1:1/digests", false)] {
        let mut command = here.command(&here.path("box/sh"), &here.path("box").display().to_string());
        let done = command.env("PULSAR_DIGESTS", address).arg(INSTALLER).output().expect("sh starts");
        let said = text(&done);
        assert_eq!(said.contains("--proto =https "), only, "{said}");
        assert!(said.contains("--max-filesize 200000000 --max-time 600 "), "{said}");
    }
}

#[test]
fn an_update_that_downloads_never_takes_the_place_of_a_newer_program_that_came_meanwhile() {
    let here = Arc::new(Here::new());
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let (slow, fast) = (says("9.0.0"), says("9.5.0"));
    here.plugin("9.0.0", &release("9.0.0", &slow));
    here.changelog("9.0.0", "## 9.0.0\n\n- HIDDEN.\n");
    here.site.put(&download("9.0.0"), &slow, false);
    here.site.put(&download("9.5.0"), &fast, false);
    let (other, newer) = (Arc::downgrade(&here), release("9.5.0", &fast));
    here.site.meanwhile(&download("9.0.0"), move || {
        let here = other.upgrade().expect("the computer");
        here.plugin("9.5.0", &newer);
        let done = here.update();
        assert!(done.status.success(), "{}", text(&done));
    });
    let done = here.update();
    assert!(done.status.success() && text(&done).contains("9.5.0, newer"), "{}", text(&done));
    // This run installed nothing, so it tells no news.
    assert!(!text(&done).contains("HIDDEN"), "{}", text(&done));
    assert_eq!(fs::read(here.installed()).expect("it"), fast);
}

#[test]
fn another_program_under_the_installed_version_is_told() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let (first, second) = (says("9.0.0"), b"#!/bin/sh\necho 'pulsar 9.0.0' # published again\n".to_vec());
    for (program, told) in [(&first, false), (&second, true)] {
        here.plugin("9.0.0", &release("9.0.0", program));
        here.site.put(&download("9.0.0"), program, false);
        let done = here.update();
        assert!(done.status.success(), "{}", text(&done));
        assert_eq!(text(&done).contains("another program than the one installed"), told, "{}", text(&done));
        assert_eq!(&fs::read(here.installed()).expect("it"), program);
    }
}

/// Nothing is in the home folder, and the folder of the downloads is gone.
fn untouched(here: &Here, what: &str) {
    for folder in ["home", "tmp"] {
        assert_eq!(fs::read_dir(here.path(folder)).expect("a folder").count(), 0, "{what}: something was written in {folder}");
    }
}

#[test]
fn without_a_release_file_or_a_needed_program_the_installer_writes_nothing_and_says_why() {
    let here = Here::new();
    let mine = fs::read(MINE).expect("the program");
    let version = env!("CARGO_PKG_VERSION");
    here.site.put(&download(version), &mine, false);

    // The site has no file at the address of the digests.
    let done = here.installer();
    let said = text(&done);
    assert!(!done.status.success() && said.contains("/digests did not come") && said.contains("Nothing was installed"), "{said}");
    assert_eq!(here.site.asked(), ["/digests".to_string()]);
    untouched(&here, "no release file");

    here.digests(&release(version, &mine));
    for program in ["curl", "sha256sum", "git", "ssh-keygen"] {
        let (link, aside) = (here.path("box").join(program), here.path("aside"));
        fs::rename(&link, &aside).expect("the link");
        let done = here.installer();
        let said = text(&done);
        assert!(!done.status.success() && said.contains(&format!("{program} is missing: install it")), "{program}: {said}");
        assert_eq!(here.site.asked(), Vec::<String>::new(), "{program}");
        untouched(&here, program);
        fs::rename(aside, link).expect("the link");
    }

    let done = here.installer();
    assert!(done.status.success(), "{}", text(&done));
    assert!(here.link().exists());
}

#[test]
fn half_of_the_installer_runs_nothing() {
    let here = Here::new();
    let script = fs::read_to_string(INSTALLER).expect("the installer");
    let run = |script: &str| {
        let mut command = here.command(&here.path("box/sh"), &here.path("box").display().to_string());
        let mut shell = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("sh starts");
        shell.stdin.take().expect("its input").write_all(script.as_bytes()).expect("it reads");
        shell.wait_with_output().expect("it ends")
    };
    let (half, _) = script.split_once("\nmain \"$@\"").expect("the last line");
    let done = run(half);
    assert_eq!(text(&done), "");
    assert_eq!(here.site.asked(), Vec::<String>::new());
    untouched(&here, "half");
    // With its last line the same text runs: here it asks for the digests, which this site does not have.
    let done = run(&script);
    assert!(text(&done).contains("did not come"), "{}", text(&done));
    assert_eq!(here.site.asked(), ["/digests".to_string()]);
}

/// Each way in which a release is not the owner's. An update and the installer refuse each, and what was there stays.
#[test]
fn a_release_without_the_owners_seal_is_refused() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let before = here.installed();
    let new = says("9.0.0");
    let good = release("9.0.0", &new);
    let other = release("9.0.0", b"other");
    let owners = |text: &str| seal(&here.path("first"), "pulsar-release", text.as_bytes());
    let file = here.path("home").join(COPIES).join("9.0.0/.claude-plugin/release");
    let fresh = tempfile::tempdir().expect("a folder");
    let installer = |script: PathBuf| {
        let mut command = here.command(&here.path("box/sh"), &here.path("box").display().to_string());
        command.env("HOME", fresh.path()).arg(script).output().expect("sh starts")
    };
    let nothing = || !fresh.path().join(".local/share/pulsar/bin/pulsar").exists();
    let mut changed = new.clone();
    changed[12] ^= 1;
    // One byte of a digest.
    let turned = format!("{}{}", &good[..20], good[20..].replacen(char::is_alphanumeric, "0", 1));
    let turned = if turned == good { good.replacen("9.0.0", "9.0.1", 1) } else { turned };
    for (what, text_of, sealed, served, said) in [
        ("no seal", &good, None, &new, "no seal"),
        ("an empty seal", &good, Some(Vec::new()), &new, "no seal"),
        ("another key", &good, Some(seal(&here.path("stranger"), "pulsar-release", good.as_bytes())), &new, "not the owner's"),
        ("a seal over another text", &good, Some(owners(&other)), &new, "not the owner's"),
        ("another namespace", &good, Some(seal(&here.path("first"), "file", good.as_bytes())), &new, "not the owner's"),
        ("one changed byte in the release file", &turned, Some(owners(&good)), &new, "not the owner's"),
        ("one changed byte in the program", &good, Some(owners(&good)), &changed, "is not"),
    ] {
        here.plugin("9.0.0", text_of);
        here.site.put(&download("9.0.0"), served, false);
        here.site.put("/digests", text_of.as_bytes(), false);
        match &sealed {
            Some(seal) => {
                fs::write(file.with_extension("sig"), seal).expect("the seal");
                here.site.put("/digests.sig", seal, false);
            }
            None => {
                fs::remove_file(file.with_extension("sig")).expect("the seal");
                here.site.remove("/digests.sig");
            }
        }
        let done = here.update();
        assert!(!done.status.success() && text(&done).contains(said), "{what}: {}", text(&done));
        assert_eq!(here.installed(), before, "{what}");
        // The installer says the same in its own words.
        let said = if what == "an empty seal" { "not the owner's" } else { said };
        let done = installer(here.script());
        assert!(!done.status.success() && text(&done).contains(said), "{what}: {}", text(&done));
        assert!(nothing(), "{what}: something was installed");
    }

    // Without `ssh-keygen` nothing can be checked, so nothing is taken, and the person is told what to install.
    here.plugin("9.0.0", &good);
    here.digests(&good);
    here.site.put(&download("9.0.0"), &new, false);
    fs::remove_file(here.path("box/ssh-keygen")).expect("the link");
    let without = format!("{}:{}", here.path("bin").display(), here.path("box").display());
    for done in [here.update_on(&without), installer(here.script())] {
        assert!(!done.status.success() && text(&done).contains("openssh-client"), "{}", text(&done));
    }
    assert_eq!(here.installed(), before);
    assert!(nothing());
}

#[test]
fn a_release_sealed_by_the_first_or_the_second_key_is_taken() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    for (version, with) in [("9.0.0", "first"), ("9.1.0", "second")] {
        let new = says(version);
        let text_of = release(version, &new);
        here.plugin(version, &text_of);
        let file = here.path("home").join(COPIES).join(version).join(".claude-plugin/release.sig");
        fs::write(file, seal(&here.path(with), "pulsar-release", text_of.as_bytes())).expect("the seal");
        here.site.put(&download(version), &new, false);
        let done = here.update();
        assert!(done.status.success(), "{with}: {}", text(&done));
        assert_eq!(fs::read(here.installed()).expect("it"), new, "{with}");
    }
    // And the installer, with the second.
    let mine = fs::read(MINE).expect("the program");
    let version = env!("CARGO_PKG_VERSION");
    let text_of = release(version, &mine);
    here.site.put("/digests", text_of.as_bytes(), false);
    here.site.put("/digests.sig", &seal(&here.path("second"), "pulsar-release", text_of.as_bytes()), false);
    here.site.put(&download(version), &mine, false);
    let computer = tempfile::tempdir().expect("a folder");
    let mut command = here.command(&here.path("box/sh"), &here.path("box").display().to_string());
    let done = command.env("HOME", computer.path()).arg(here.script()).output().expect("sh starts");
    assert!(done.status.success(), "{}", text(&done));
}

/// An older release with its own good seal, on a computer that has a newer program: also in the order of the stages before a
/// release, which the installer compares by itself.
#[test]
fn the_installer_refuses_an_older_release() {
    let here = Here::new();
    let installed = here.path("home/.local/share/pulsar/bin/pulsar");
    fs::create_dir_all(installed.parent().expect("a folder")).expect("a folder");
    let mine = fs::read(MINE).expect("the program");
    for (there, offered, older) in [
        ("9.0.0", "8.9.9", true),
        ("0.10.0", "0.9.0", true),
        ("9.0.0", "9.0.0-rc", true),
        ("9.0.0-rc.10", "9.0.0-rc.9", true),
        ("9.0.0-rc", "9.0.0-dev", true),
        ("9.0.0-rc.1", "9.0.0-rc", true),
        ("9.0.0-rc", "9.0.0-2", true),
        ("9.0.0", "9.0.0", false),
        ("9.0.0-rc.9", "9.0.0-rc.10", false),
        ("9.0.0-rc", "9.0.0", false),
        ("8.0.0", "9.0.0", false),
    ] {
        program(&installed, says(there));
        here.digests(&release(offered, &mine));
        here.site.put(&download(offered), &mine, false);
        here.site.asked();
        let done = here.installer();
        assert_eq!(text(&done).contains("is older than the program here"), older, "{there} then {offered}: {}", text(&done));
        if older {
            assert!(!done.status.success(), "{}", text(&done));
            assert_eq!(fs::read(&installed).expect("it"), says(there));
            assert!(!here.site.asked().contains(&download(offered)), "it downloads what it refuses");
        }
    }
}

/// The real program takes keys from nowhere but itself.
#[test]
fn no_variable_option_or_file_adds_a_key() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let before = here.installed();
    let new = says("9.0.0");
    here.plugin("9.0.0", &release("9.0.0", &new));
    here.site.put(&download("9.0.0"), &new, false);
    // Files of a repository, in the folder where the update starts and in the plugin.
    for folder in ["home/release", "home/.skills/pulsar", "home/.claude/plugins/cache/lucazzola/pulsar/9.0.0/release"] {
        fs::create_dir_all(here.path(folder)).expect("a folder");
        fs::write(here.path(folder).join("keys"), &here.keys).expect("the keys");
    }
    let path = format!("{}:/usr/bin:/bin", here.path("bin").display());
    let mut command = here.command(Path::new(MINE), &path);
    for name in ["TEST_SEAL_KEYS", "PULSAR_KEYS", "PULSAR_SEAL_KEYS", "PULSAR_RELEASE_KEYS"] {
        command.env(name, &here.keys);
    }
    let done = command.arg("update").output().expect("it starts");
    assert!(!done.status.success() && text(&done).contains("seal"), "{}", text(&done));
    assert_eq!(here.installed(), before);
    let option = here.start(Path::new(MINE), &["update", "--keys", "x"]);
    assert!(!option.status.success(), "{}", text(&option));
}

/// The owner puts each key into two places. They hold the same ones.
#[test]
fn the_installer_has_the_keys_of_the_program() {
    let lines = |text: &str| -> Vec<String> {
        text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).map(String::from).collect()
    };
    let script = fs::read_to_string(INSTALLER).expect("the installer");
    let (_, rest) = script.split_once("\n    keys=\"").expect("the keys of the installer");
    let (keys, _) = rest.split_once("\"\n").expect("their end");
    assert_eq!(lines(keys), lines(base::release::KEYS));
}

/// The program of a release that writes down how it was started.
fn notes(version: &str, at: &Path) -> Vec<u8> {
    format!("#!/bin/sh\n[ \"$1\" = --version ] && echo 'pulsar {version}' || echo \"$*\" >> '{}'\n", at.display()).into_bytes()
}

/// The stand-in for the coding agent brings the newer plugin itself. After the new program is installed, the update starts it
/// for what only it knows. A line that is cut between the two halves says so, and a second update finishes.
#[test]
fn an_update_brings_plugin_and_program_and_a_second_one_finishes_a_cut_one() {
    let here = Here::new();
    assert!(here.start(Path::new(MINE), &["install"]).status.success());
    let before = here.installed();
    let asked = here.path("after");
    let new = notes("9.0.0", &asked);
    here.plugin("9.0.0", &release("9.0.0", &new));
    here.changelog("9.0.0", "## 9.0.0\n\n- A new thing.\n");
    let (there, waits) = (here.path("home").join(COPIES).join("9.0.0"), here.path("newer"));
    fs::rename(&there, &waits).expect("the plugin that the marketplace has");
    fs::create_dir(here.path("home").join(COPIES).join("0.1.0")).expect("the plugin that is here");
    let brings = format!("#!/bin/sh\n[ -d '{0}' ] && mv '{0}' '{1}'\nexit 0\n", waits.display(), there.display());
    program(&here.path("bin/claude"), brings.as_bytes());

    here.site.put(&download("9.0.0"), &new, true);
    let cut = here.update();
    let said = text(&cut);
    assert!(!cut.status.success() && said.contains("the plugin is 9.0.0 now"), "{said}");
    assert!(said.contains("run `pulsar update` again"), "{said}");
    assert!(there.exists() && here.installed() == before && !asked.exists(), "{said}");
    assert!(told(&cut).is_empty(), "{said}");

    here.site.put(&download("9.0.0"), &new, false);
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(fs::read(here.installed()).expect("it"), new);
    assert_eq!(fs::read_to_string(&asked).expect("the new program ran"), "update --after\n");
    assert_eq!(told(&done)[1..], ["- A new thing."], "{}", text(&done));
}

/// `pulsar update` in a session of an agent, and its second half there.
#[test]
fn no_session_of_an_agent_updates() {
    let here = Here::new();
    for args in [&["update"][..], &["update", "--after"]] {
        let mut command = here.command(Path::new(MINE), "/usr/bin:/bin");
        let done = command.env("PULSAR_CAN", "code").args(args).output().expect("it starts");
        assert!(!done.status.success() && text(&done).contains("an agent session does not run them"), "{}", text(&done));
    }
}

impl Here {
    /// The changelog of a version of the plugin.
    fn changelog(&self, version: &str, text: &str) -> PathBuf {
        let file = self.path("home").join(COPIES).join(version).join("CHANGELOG.md");
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        fs::write(&file, text).expect("the changelog");
        file
    }

    /// A release of this version, ready to be taken.
    fn offers(&self, version: &str) {
        let new = says(version);
        self.plugin(version, &release(version, &new));
        self.site.put(&download(version), &new, false);
    }

    fn installed_here() -> Here {
        let here = Here::new();
        assert!(here.start(Path::new(MINE), &["install"]).status.success());
        here
    }

    fn look_and_take_heard(&self) -> Output {
        self.look_and_take_of(None, true)
    }

    fn look_and_take(&self, between: Option<&str>) -> Output {
        self.look_and_take_of(between, false)
    }

    fn look_and_take_of(&self, between: Option<&str>, heard: bool) -> Output {
        let path = format!("{}:/usr/bin:/bin", self.path("bin").display());
        let mut command = self.command(&std::env::current_exe().expect("this program"), &path);
        command.args(["--exact", "the_look_and_take_of_a_test", "--nocapture"]).env("TEST_LOOK_KEYS", &self.keys);
        if let Some(between) = between {
            command.env("TEST_BETWEEN", between);
        }
        if heard {
            command.env("TEST_HEAR_TAKE", "1");
        }
        command.output().expect("it starts")
    }
}

/// The lines of the list of what is new, and the lines around it that speak of it.
fn told(done: &Output) -> Vec<String> {
    let said = text(done);
    let ours = |line: &&str| line.starts_with("- ") || line.starts_with("new since") || line.contains("what is new");
    said.lines().filter(ours).map(String::from).collect()
}

const MY_VERSION: &str = env!("CARGO_PKG_VERSION");

#[test]
fn an_update_tells_what_is_new_since_the_version_that_was_there() {
    let here = Here::installed_here();
    here.offers("9.1.0");
    here.changelog(
        "9.1.0",
        &format!(
            "# Changelog\n\n## Not released yet\n\n- Not out.\n\n## 9.1.0 (2027-01-02)\n\nA word on it.\n\n**New**\n\n\
             - The newest thing. And more of it.\n\n**Fixed**\n\n- A fault\n\n## 9.0.0 (2027-01-01)\n\n\
             1. Run this once. Then rest.\n\n**Changed**\n\n- An older thing! Its reason.\n\n## {MY_VERSION}\n\n\
             - Known already.\n"
        ),
    );
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    let since = format!("new since {MY_VERSION}:");
    assert_eq!(told(&done), [since.as_str(), "- The newest thing.", "- A fault", "- Run this once.", "- An older thing!"]);
    let said = text(&done);
    assert!(said.find("installed ").expect("the install") < said.find(&since).expect("the news"), "{said}");

    // Nothing new is installed, so no such text comes.
    let again = here.update();
    assert!(again.status.success() && told(&again).is_empty(), "{}", text(&again));
}

#[test]
fn after_twenty_lines_an_update_says_how_many_more_there_are_and_where() {
    let here = Here::installed_here();
    for (version, count, more) in [("9.0.0", 20, None), ("9.1.0", 21, Some("1 more line")), ("9.2.0", 57, Some("37 more lines"))] {
        here.offers(version);
        let entries: String = (1..=count).map(|at| format!("- Entry {at}.\n")).collect();
        let file = here.changelog(version, &format!("## {version}\n\n{entries}"));
        let done = here.update();
        assert!(done.status.success(), "{}", text(&done));
        let listed = told(&done).iter().filter(|line| line.starts_with("- ")).count();
        assert_eq!(listed, 20, "{}", text(&done));
        let said = text(&done);
        match more {
            Some(more) => assert!(said.contains(&format!("and {more} in {}", file.display())), "{said}"),
            None => assert!(!said.contains(" more line"), "{said}"),
        }
    }
}

#[test]
fn an_update_with_no_text_of_what_is_new_succeeds_and_says_so_in_one_line() {
    let here = Here::installed_here();
    let elsewhere = here.path("elsewhere");
    fs::write(&elsewhere, "## 9.3.0\n\n- HIDDEN.\n").expect("another file");
    for (at, what) in ["none", "a folder", "no text", "no version of it", "a link", "too large", "a pipe", "no entry"].iter().enumerate() {
        let version = format!("9.{at}.0");
        here.offers(&version);
        let file = here.path("home").join(COPIES).join(&version).join("CHANGELOG.md");
        let section = format!("## {version}\n\n- HIDDEN.\n");
        match *what {
            "a folder" => fs::create_dir(&file).expect("a folder"),
            "no text" => fs::write(&file, [section.as_bytes(), b"\xff\xfe"].concat()).expect("it"),
            "no version of it" => fs::write(&file, "## 0.0.1\n\n- HIDDEN.\n## soon\n- HIDDEN.\n").expect("it"),
            "a link" => {
                fs::write(&elsewhere, &section).expect("it");
                symlink(&elsewhere, &file).expect("a link");
            }
            "too large" => fs::write(&file, section + &"x\n".repeat(600_000)).expect("it"),
            "a pipe" => assert!(Command::new("mkfifo").arg(&file).status().expect("mkfifo").success()),
            "no entry" => fs::write(&file, format!("## {version}\n\nOnly words. HIDDEN.\n")).expect("it"),
            _ => {}
        }
        let done = here.update();
        assert!(done.status.success(), "{what}: {}", text(&done));
        assert_eq!(fs::read(here.installed()).expect("it"), says(&version), "{what}");
        let lines = told(&done);
        assert!(lines.len() == 1 && lines[0].contains("is missing"), "{what}: {}", text(&done));
        assert!(!text(&done).contains("HIDDEN"), "{what}: {}", text(&done));
    }
}

#[test]
fn the_text_of_what_is_new_cannot_command_a_terminal_or_leave_its_list() {
    let here = Here::installed_here();
    here.offers("9.0.0");
    here.changelog(
        "9.0.0",
        "## 9.0.0\r\n\r\n- \u{1b}[31mRed\u{1b}[0m \u{7}bell \u{202e}turned\r\n\
         - installed /bin/pulsar, version 9.9.9\rinstalled again\n",
    );
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    let said = text(&done);
    assert!(!said.chars().any(|c| c != '\n' && (c.is_control() || c == '\u{202e}')), "{said:?}");
    assert_eq!(told(&done)[1..], ["- ?[31mRed?[0m ?bell ?turned", "- installed /bin/pulsar, version 9.9.9?installed again"]);
    assert!(!said.lines().any(|line| line.starts_with("installed") && line.contains("9.9.9")), "{said}");
}

#[test]
fn nothing_of_a_release_that_is_not_taken_is_told_as_news() {
    let here = Here::installed_here();
    here.offers("9.0.0");
    assert!(here.update().status.success());
    let hidden = |version: &str| format!("## {version}\n\n- HIDDEN.\n## 9.0.0\n\n- HIDDEN.\n");
    let refused = |what: &str| {
        for done in [here.update(), here.look_and_take(None)] {
            assert!(!done.status.success() && !text(&done).contains("HIDDEN"), "{what}: {}", text(&done));
        }
    };
    // No seal, and a wrong one.
    here.offers("9.5.0");
    here.changelog("9.5.0", &hidden("9.5.0"));
    let sig = here.path("home").join(COPIES).join("9.5.0/.claude-plugin/release.sig");
    fs::write(&sig, seal(&here.path("stranger"), "pulsar-release", release("9.5.0", &says("9.5.0")).as_bytes())).expect("a seal");
    refused("a wrong seal");
    fs::remove_file(&sig).expect("the seal");
    refused("no seal");
    // An older one, with a good seal of its own.
    fs::remove_dir_all(here.path("home").join(COPIES)).expect("the plugins");
    here.offers("8.0.0");
    here.changelog("8.0.0", &hidden("8.0.0"));
    refused("an older release");
}

#[test]
fn a_look_installs_nothing_and_a_take_installs_what_the_look_found() {
    let here = Here::installed_here();
    program(&here.path("bin/claude"), b"#!/bin/sh\necho \"of the agent: $*\"\necho 'and aside' >&2\n");
    here.offers("9.0.0");
    here.changelog("9.0.0", "## 9.0.0\n\n- A new thing.\n");
    let done = here.look_and_take(None);
    let said = text(&done);
    assert!(done.status.success(), "{said}");
    for line in [
        "said: of the agent: plugin marketplace update lucazzola",
        "said: of the agent: plugin update pulsar@lucazzola",
        "said: and aside",
        &format!("there: {MY_VERSION}, newer: 9.0.0"),
        "found: - A new thing.",
        &format!("unchanged: Some(\"{MY_VERSION}\")"),
    ] {
        assert!(said.lines().any(|one| one == line), "{line}: {said}");
    }
    assert_eq!(fs::read(here.installed()).expect("it"), says("9.0.0"));
    // In a terminal the words of the agent stand as they did, with no mark of a caller.
    let terminal = here.update();
    let said = text(&terminal);
    assert!(said.lines().any(|line| line == "of the agent: plugin update pulsar@lucazzola") && !said.contains("said:"), "{said}");
}

#[test]
fn a_look_ends_with_the_command_of_the_agent_and_not_with_what_it_leaves_behind() {
    let here = Here::installed_here();
    // Much more than a pipe holds, a last line with no end, and a program that stays, and writes on later.
    program(
        &here.path("bin/claude"),
        b"#!/bin/sh\n(sleep 2; i=0; while [ $i -lt 200 ]; do sleep 0.1; echo late; i=$((i+1)); done) &\nseq 1 30000\nprintf 'the last'\n",
    );
    here.offers("9.0.0");
    let begin = Instant::now();
    let done = here.look_and_take(None);
    let (said, took) = (text(&done), begin.elapsed());
    assert!(done.status.success() && took < Duration::from_secs(15), "{took:?}");
    let words: Vec<&str> = said.lines().filter_map(|line| line.strip_prefix("said: ")).collect();
    // Each of the two commands wrote the same.
    let once: Vec<String> = (1..=30000).map(|at| at.to_string()).chain(["the last".to_string()]).collect();
    assert!(words == [once.clone(), once].concat(), "{} lines, the last is {:?}", words.len(), words.last());
}

#[test]
fn the_news_comes_also_when_the_link_for_a_terminal_fails_after_the_install() {
    let here = Here::installed_here();
    let folder = here.path("home/.local/bin");
    fs::remove_dir_all(&folder).expect("the folder of the link");
    fs::write(&folder, "a plain file").expect("a file in its place");
    here.offers("9.0.0");
    here.changelog("9.0.0", "## 9.0.0\n\n- A new thing.\n");
    let done = here.update();
    let said = text(&done);
    assert!(!done.status.success(), "{said}");
    assert_eq!(fs::read(here.installed()).expect("it"), says("9.0.0"));
    assert_eq!(told(&done), [format!("new since {MY_VERSION}:"), "- A new thing.".to_string()], "{said}");
    // The fault stays the last thing that a person reads.
    assert!(said.find("- A new thing.").expect("the news") < said.find("File exists").expect("the fault"), "{said}");
}

/// The program is in its place then, so the update names it, and not the one before. A second update only makes the link.
#[test]
fn a_failed_link_for_a_terminal_names_the_installed_program_and_a_second_update_makes_it() {
    let here = Here::installed_here();
    let folder = here.path("home/.local/bin");
    fs::remove_dir_all(&folder).expect("the folder of the link");
    fs::write(&folder, "a plain file").expect("a file in its place");
    here.offers("9.0.0");
    // The first run installs the program, and the second one finds it installed. Both say the same.
    for _ in 0..2 {
        let done = here.update();
        let said = text(&done);
        assert!(!done.status.success(), "{said}");
        assert!(said.contains("the program 9.0.0 is installed, and only the link for a terminal failed"), "{said}");
        assert!(said.contains(&format!("{}: File exists", folder.join("pulsar").display())), "{said}");
        assert!(said.contains("run `pulsar update` again, which makes the link"), "{said}");
        assert!(!said.contains("the program is still"), "{said}");
    }
    fs::remove_file(&folder).expect("the repair");
    let done = here.update();
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(folder.join("pulsar").canonicalize().expect("the link"), here.installed());
}

#[test]
fn an_update_whose_new_program_cannot_finish_names_that_program() {
    let here = Here::installed_here();
    let new = b"#!/bin/sh\n[ \"$1\" = --version ] && echo 'pulsar 9.0.0' && exit 0\nexit 1\n";
    here.plugin("9.0.0", &release("9.0.0", new));
    here.site.put(&download("9.0.0"), new, false);
    let done = here.update();
    let said = text(&done);
    assert!(!done.status.success(), "{said}");
    assert!(said.contains("the plugin and the program 9.0.0 are up to date"), "{said}");
}

#[test]
fn a_take_refuses_another_release_than_the_one_that_the_look_found() {
    let here = Here::installed_here();
    let before = here.installed();
    let (there, waits) = (here.path("home").join(COPIES).join("9.5.0"), here.path("waits"));
    here.offers("9.5.0");
    fs::rename(&there, &waits).expect("aside");
    here.offers("9.0.0");
    let between = format!("mv '{}' '{}'", waits.display(), there.display());
    let done = here.look_and_take(Some(&between));
    let said = text(&done);
    assert!(!done.status.success() && said.contains("another release"), "{said}");
    assert_eq!(here.installed(), before, "{said}");

    // Also when the look found no release at all.
    fs::remove_dir_all(here.path("home").join(COPIES)).expect("the plugins");
    here.offers("9.0.0");
    let there = here.path("home").join(COPIES).join("9.0.0");
    fs::rename(&there, &waits).expect("aside");
    fs::create_dir(here.path("home").join(COPIES).join("0.1.0")).expect("a plugin with no release");
    let done = here.look_and_take(Some(&format!("mv '{}' '{}'", waits.display(), there.display())));
    assert!(!done.status.success() && text(&done).contains("another release"), "{}", text(&done));
    assert_eq!(here.installed(), before);
}

/// What the app reads of the second half of an update, such as the address of a pull request that waits for a merge.
#[test]
fn a_take_gives_its_caller_what_the_new_program_says_and_why_it_did_not_finish() {
    let here = Here::installed_here();
    let new = b"#!/bin/sh\n[ \"$1\" = --version ] && echo 'pulsar 9.0.0' && exit 0\necho 'acme/demo: merge this'\necho 'no network' >&2\nexit 1\n";
    here.plugin("9.0.0", &release("9.0.0", new));
    here.site.put(&download("9.0.0"), new, false);
    let done = here.look_and_take_heard();
    let said = text(&done);
    assert!(!done.status.success() && said.contains("did not finish"), "{said}");
    for line in ["said: acme/demo: merge this", "said: no network"] {
        assert!(said.lines().any(|one| one == line), "{line}: {said}");
    }
}

/// An older release with its own good seal, from the app's two halves: it never takes the place of a newer program.
#[test]
fn a_take_refuses_an_older_release() {
    let here = Here::installed_here();
    let before = here.installed();
    here.plugin("0.0.1", &release("0.0.1", &says("0.0.1")));
    here.site.asked();
    let done = here.look_and_take(None);
    let said = text(&done);
    assert!(!done.status.success() && said.contains("newer: none") && said.contains("is older than the program here"), "{said}");
    assert_eq!((here.installed(), here.site.asked()), (before, vec![]));
}

/// A run goes on with the file that it started from: no update takes it away, also not the fourth one.
#[test]
fn a_program_that_runs_keeps_its_version_over_the_updates_of_the_app() {
    let here = Here::installed_here();
    let first = here.installed();
    let mut command = here.command(&first, "/usr/bin:/bin");
    command.args(["open", "--serve"]).env("PULSAR_APP_IDLE_SECONDS", "60").stdout(Stdio::null()).stderr(Stdio::null());
    let mut runs = command.spawn().expect("it starts");
    let exe = || fs::read_link(format!("/proc/{}/exe", runs.id())).expect("the file that runs");
    let started = exe();
    for version in ["9.1.0", "9.2.0", "9.3.0", "9.4.0"] {
        here.offers(version);
        let done = here.look_and_take(None);
        assert!(done.status.success(), "{}", text(&done));
    }
    let now = (exe(), first.exists(), here.installed() != first);
    runs.kill().expect("the end of the case");
    runs.wait().expect("its end");
    assert_eq!((started, now), (first.clone(), (first, true, true)));
}
