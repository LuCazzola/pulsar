//! A release as a computer gets it: `release/installer.sh`, `pulsar update` and the way back. A small server of this test
//! stands in for the release page.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use contract::World;
use contract::world::CONFIG;
use tempfile::TempDir;

const MINE: &str = env!("CARGO_BIN_EXE_pulsar");
const INSTALLER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../release/installer.sh");
const PYTHON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bin/pulsar");
const COPIES: &str = ".claude/plugins/cache/lucazzola/pulsar";

/// What the page gives at a path. `cut`: it says the whole length, sends the half and hangs up.
#[derive(Clone)]
struct File {
    bytes: Vec<u8>,
    cut: bool,
}

#[derive(Default)]
struct Page {
    files: BTreeMap<String, File>,
    asked: Vec<String>,
}

struct Site {
    address: String,
    page: Arc<Mutex<Page>>,
}

impl Site {
    fn start() -> Site {
        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", server.local_addr().expect("its address"));
        let page = Arc::new(Mutex::new(Page::default()));
        let shown = page.clone();
        std::thread::spawn(move || {
            for mut line in server.incoming().flatten() {
                let mut heard = BufReader::new(line.try_clone().expect("the line"));
                let mut first = String::new();
                let _ = heard.read_line(&mut first);
                let mut header = String::new();
                while heard.read_line(&mut header).is_ok_and(|length| length > 2) {
                    header.clear();
                }
                let path = first.split(' ').nth(1).unwrap_or_default().to_string();
                let found = {
                    let mut page = shown.lock().expect("the page");
                    page.asked.push(path.clone());
                    page.files.get(&path).cloned()
                };
                let (status, File { bytes, cut }) =
                    found.map_or(("404 Not Found", File { bytes: vec![], cut: false }), |file| ("200 OK", file));
                let _ = write!(line, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len());
                let _ = line.write_all(if cut { &bytes[..bytes.len() / 2] } else { &bytes });
            }
        });
        Site { address, page }
    }

    fn put(&self, path: &str, bytes: &[u8], cut: bool) {
        self.page.lock().expect("the page").files.insert(path.to_string(), File { bytes: bytes.to_vec(), cut });
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut self.page.lock().expect("the page").asked)
    }
}

fn cpu() -> &'static str {
    std::env::consts::ARCH
}

fn download(version: &str) -> String {
    format!("/releases/download/v{version}/pulsar-{}-linux", cpu())
}

/// The file of a release with the digest of `program`.
fn release(version: &str, program: &[u8]) -> String {
    let sum: String = ring::digest::digest(&ring::digest::SHA256, program).as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    format!("# of a test\nversion {version}\n{sum} pulsar-{}-linux\n", cpu())
}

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
        for name in ["sh", "uname", "mktemp", "rm", "chmod", "curl", "sha256sum", "git"] {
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

/// Each file of the person's state, settings, keys and timers, with its bytes. The programs are in `state/bin`.
fn kept(world: &World) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders: Vec<PathBuf> = ["state", "config", "units"].iter().map(|name| world.path(name)).collect();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder").flatten() {
            let path = entry.path();
            if path == world.path("state/bin") || path.extension().is_some_and(|end| end == "lock") {
                continue;
            }
            match entry.file_type().expect("its kind") {
                kind if kind.is_dir() => folders.push(path),
                kind if kind.is_file() => {
                    files.insert(path.clone(), fs::read(&path).expect("a file"));
                }
                _ => {}
            }
        }
    }
    files
}

fn faults(said: &str) -> BTreeSet<String> {
    let item = |line: &str| line.strip_prefix("FAIL  ").map(|rest| rest.split(':').next().unwrap_or(rest).to_string());
    said.lines().filter_map(item).collect()
}

/// The program of the outside suite that stands in for `gh`, `claude` and `systemctl`. Only its own package gets its path
/// from Cargo, so this builds it beside the program.
fn stand_in() -> String {
    let beside = Path::new(MINE).with_file_name("stand-in");
    let built = Command::new(env!("CARGO")).args(["build", "--quiet", "-p", "contract", "--bin", "stand-in"]).status();
    assert!(built.expect("Cargo starts").success() && beside.is_file(), "the stand-in is not built");
    beside.display().to_string()
}

/// The step from 0.3.22, with the real program in Python on a linked repository with a team, settings, timers and a run.
#[test]
fn a_computer_of_0_3_22_keeps_its_state_and_can_go_back() {
    let world = World::new(&stand_in(), CONFIG).with_reporter().before_setup();
    let site = Site::start();
    let run = |program: &Path, args: &[&str]| world.command(program).args(args).stdin(Stdio::null()).output().expect("it starts");
    let done = |program: &Path, args: &[&str]| {
        let done = run(program, args);
        assert!(done.status.success(), "{args:?}: {}", text(&done));
        text(&done)
    };
    // Its setup, to the last gate: one yes, the person's merge, and the rest.
    done(Path::new(PYTHON), &["install"]);
    let planned = world.python_at_terminal(&["setup"], "y\n");
    assert_eq!(planned.code, Some(3), "{}", planned.out);
    world.merge_setup();
    done(Path::new(PYTHON), &["setup", "apply"]);
    let link = world.path("state/bin/pulsar");
    done(&link, &["sync"]);
    done(&link, &["set", "reporter.model", "haiku"]);
    world.write(
        "state/runs/demo-morning/20261224-070000/meta.json",
        r#"{"id": "demo-morning", "started": "2026-12-24T07:00:00", "outcome": "done"}"#,
    );
    let python = link.canonicalize().expect("the program in Python");
    let faults_before = faults(&text(&run(&link, &["doctor", "."])));
    // Each gate is measured, and none asks for anything.
    let asks_nothing = || {
        let said = done(&link, &["setup", "status"]);
        assert!(said.contains("pass  health") && said.contains("All gates pass"), "{said}");
    };
    asks_nothing();
    let before = kept(&world);
    assert!(before.keys().any(|path| path.extension().is_some_and(|end| end == "timer")), "no timer is in the case");

    let mine = fs::read(MINE).expect("the program");
    let version = env!("CARGO_PKG_VERSION");
    site.put("/digests", release(version, &mine).as_bytes(), false);
    site.put(&download(version), &mine, false);
    let installed = world
        .command(Path::new("sh"))
        .arg(INSTALLER)
        .env("PULSAR_SITE", &site.address)
        .env("PULSAR_DIGESTS", format!("{}/digests", site.address))
        .env("TMPDIR", world.path("tmp"))
        .current_dir(world.path("tmp"))
        .stdin(Stdio::null())
        .output()
        .expect("sh starts");
    assert!(installed.status.success(), "{}", text(&installed));
    assert!(fs::read(&link).expect("the installed program") == mine);
    let after = kept(&world);
    let changed: Vec<_> = before.keys().chain(after.keys()).filter(|path| before.get(*path) != after.get(*path)).collect();
    assert_eq!(changed, Vec::<&PathBuf>::new());
    let faults_after = faults(&text(&run(&link, &["doctor", "."])));
    assert!(faults_after.is_subset(&faults_before), "new faults: {:?}", faults_after.difference(&faults_before));
    asks_nothing();

    let back = done(&link, &["update", "--back"]);
    assert!(back.contains("is version 0.3.22 again"), "{back}");
    assert_eq!(link.canonicalize().expect("a program"), python);
    done(&link, &["sync"]);
    assert!(done(&link, &["list"]).contains("demo-morning"));

    // The time of the timer comes: the command of its service, through the installed link.
    let runs = || fs::read_dir(world.path("state/runs/demo-morning")).expect("the runs").count();
    let earlier = runs();
    let words = world.timer_command("demo-morning");
    let fired = done(&link, &words.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(runs(), earlier + 1, "no run began: {fired}");
}
