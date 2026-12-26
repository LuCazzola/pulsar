//! A release as a computer gets it: `release/installer.sh`, `pulsar update` and the way back. A small server of this test
//! stands in for the release page.
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use tempfile::TempDir;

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

/// `cp` writes it: a program that another test starts at this moment would hold a file of ours open.
fn program(path: &Path, bytes: &[u8]) {
    let text = path.with_extension("text");
    fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    fs::write(&text, bytes).expect("a file");
    fs::set_permissions(&text, fs::Permissions::from_mode(0o755)).expect("a program can start");
    assert!(Command::new("cp").arg(&text).arg(path).status().expect("cp starts").success());
    fs::remove_file(text).expect("the text");
}

/// A computer with a coding agent that says "yes" to each command, and the site of the releases.
struct Here {
    folder: TempDir,
    site: Site,
}

impl Here {
    fn new() -> Here {
        let here = Here { folder: tempfile::tempdir().expect("a folder"), site: Site::start() };
        for name in ["home", "tmp", "box"] {
            fs::create_dir(here.path(name)).expect("a folder");
        }
        program(&here.path("bin/claude"), b"#!/bin/sh\nexit 0\n");
        // All that the installer may use, and no `python3`, `cargo` or `rustc`.
        for name in ["sh", "bash", "uname", "mktemp", "rm", "chmod", "curl", "sha256sum", "git", "tr", "wc"] {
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

    fn installer(&self) -> Output {
        let mut command = self.command(&self.path("box/sh"), &self.path("box").display().to_string());
        command.arg(INSTALLER).output().expect("sh starts")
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

    fn update(&self, args: &[&str]) -> Output {
        self.start(&self.link(), &[&["update"], args].concat())
    }

    /// A version of the plugin that names a release, and holds no program.
    fn plugin(&self, version: &str, release: &str) {
        let file = self.path("home").join(COPIES).join(version).join(".claude-plugin/release");
        fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        fs::write(file, release).expect("the file of the release");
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
        here.site.put("/digests", digests.as_bytes(), false);
        here.site.put(&download(version), served, cut);
        let done = here.installer();
        assert!(!done.status.success() && text(&done).contains(said), "{what}: {}", text(&done));
        assert!(!here.link().exists(), "{what}: something was installed");
    }

    here.site.put("/digests", good.as_bytes(), false);
    here.site.put(&download(version), &mine, false);
    here.site.asked();
    let done = here.installer();
    assert!(done.status.success() && text(&done).contains("pulsar setup"), "{}", text(&done));
    assert!(fs::read(here.installed()).expect("it") == mine, "the installed program is another one");
    assert_eq!(here.site.asked(), ["/digests".to_string(), download(version)]);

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
        let done = here.update(&[]);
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
    let done = here.update(&[]);
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(fs::read(here.installed()).expect("it"), new);
    assert_eq!(here.site.asked(), [download("9.0.0")], "it asks at the one address that the release leads to");

    // An older release never takes the place of a newer program. The installed one is a script, so this program asks.
    fs::remove_dir_all(here.path("home").join(COPIES)).expect("the plugin");
    here.plugin("8.0.0", &release("8.0.0", &says("8.0.0")));
    let now = here.installed();
    let done = here.start(Path::new(MINE), &["update"]);
    assert!(done.status.success() && text(&done).contains("it stays"), "{}", text(&done));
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
    let broken = here.update(&["--back"]);
    assert!(!broken.status.success() && text(&broken).contains("no python3"), "{}", text(&broken));
    assert_eq!(here.installed(), new, "a program that does not start took the place");

    program(&old, OLD);
    let done = here.update(&["--back"]);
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
    assert!(here.update(&[]).status.success());

    // The installed program is changed, and an update repairs it.
    program(&here.installed(), b"#!/bin/sh\necho 'pulsar 9.0.0' # changed\n");
    let repair = here.start(Path::new(MINE), &["update"]);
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
        // The installed program is a script from the second step on, so this program asks.
        let done = here.start(Path::new(MINE), &["update"]);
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
        let update = here.update(&[]);
        assert!(!update.status.success(), "an update takes {bad:?}: {}", text(&update));
        assert_eq!(here.installed(), before, "{bad:?}");

        here.site.put("/digests", bad.as_bytes(), false);
        let fresh = computer.path().join(".local/share/pulsar/bin/pulsar");
        // `sh` is dash on the systems of a release. A person can start it with bash too, which reads other bytes.
        for shell in ["box/sh", "box/bash"] {
            let mut command = here.command(&here.path(shell), &here.path("box").display().to_string());
            let installer = command.env("HOME", computer.path()).arg(INSTALLER).output().expect("a shell starts");
            assert!(!installer.status.success(), "the installer in {shell} takes {bad:?}: {}", text(&installer));
            assert!(!fresh.exists(), "{shell} {bad:?}");
        }
    }

    // A comment, a blank line, another processor's digest, Windows line ends and no end of the last line: both take those.
    let harmless = format!("# a note\r\n\r\n{} pulsar-other\r\nversion 9.0.0\r\n  {digest}", "0".repeat(64));
    here.site.put("/digests", harmless.as_bytes(), false);
    let mut command = here.command(&here.path("box/sh"), &here.path("box").display().to_string());
    let installer = command.env("HOME", computer.path()).arg(INSTALLER).output().expect("sh starts");
    // The program of this release is a script, so the installer ends with what that says.
    assert!(installer.status.success(), "{}", text(&installer));
    here.plugin("9.0.0", &harmless);
    let update = here.update(&[]);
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
    here.site.put(&download("9.0.0"), &slow, false);
    here.site.put(&download("9.5.0"), &fast, false);
    let (other, newer) = (Arc::downgrade(&here), release("9.5.0", &fast));
    here.site.meanwhile(&download("9.0.0"), move || {
        let here = other.upgrade().expect("the computer");
        here.plugin("9.5.0", &newer);
        let done = here.start(Path::new(MINE), &["update"]);
        assert!(done.status.success(), "{}", text(&done));
    });
    let done = here.start(Path::new(MINE), &["update"]);
    assert!(done.status.success() && text(&done).contains("9.5.0, newer"), "{}", text(&done));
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
        let done = here.start(Path::new(MINE), &["update"]);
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

    here.site.put("/digests", release(version, &mine).as_bytes(), false);
    for program in ["curl", "sha256sum", "git"] {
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
