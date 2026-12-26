//! The world of one case: a temporary folder with all that the program under test can reach.
//!
//! ```text
//! home/      the home folder           state/    PULSAR_HOME        bin/     the stand-ins, first on the PATH
//! config/    PULSAR_CONFIG             units/    PULSAR_UNIT_DIR    tmp/     TMPDIR
//! demo.git/  the repository on GitHub  demo/     the person's checkout of it
//! scenes/    what the coding agent plays          seen/     what it saw and did
//! systemctl  what systemd was told, one call a line
//! ```
//!
//! The program starts with an empty environment and gets only what is set here, so nothing of the person or of the
//! session around the suite reaches it.
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::github::{self, GitHub, REPOSITORY};
use crate::program;

/// `.skills/pulsar/config.toml` of a repository whose setup is finished. It has no setup command, so no case that
/// uses it needs a box.
pub const CONFIG: &str = r#"
version = "0.3.22"
[identity]
github_app = "pulsar-acme-demo"
[sandbox]
bash_sandbox = true
allowed_domains = ["github.com", "api.github.com"]
deny_read = ["~"]
verified = "2026-12-24"
[limits]
free_gb = 0
[schedule]
timezone = "Europe/Rome"
"#;

/// What `pulsar setup` leaves when all its gates pass.
const SET_UP: &str = r#"{"ready": "2026-12-24"}"#;
/// The longest that one start of the program may take.
pub(crate) const LIMIT: Duration = Duration::from_secs(50);
/// The seconds that [`World::wait_for`] waits instead, for a program that is known to bring nothing about.
pub const PATIENCE: &str = "CONTRACT_PATIENCE";
/// Where the real programs are. A case never uses the PATH of the person.
pub(crate) const SYSTEM: &str = "/usr/bin:/bin";
/// Programs that act outside the case. The stand-in for `claude`, `gh`, `systemctl`, `systemd-run` and `loginctl`
/// answers; it refuses the others, so a case that needs one sees that it has none.
const STAND_INS: &[&str] = &[
    "claude",
    "gh",
    "systemctl",
    "systemd-run",
    "loginctl",
    "ssh",
    "sbatch",
    "squeue",
    "sacct",
    "scancel",
    "docker",
    "podman",
    "apptainer",
    "xdg-open",
];

/// Where a case with boxes has its folder, when cargo's folder for tests is `place`. A box puts an empty folder over
/// `/tmp`, and that alone would hide the home folder of a case in it. So when `place` is under `/tmp`, as in a checkout
/// there, it is `/var/tmp`.
pub fn folder_for_boxes(place: &str) -> PathBuf {
    fs::create_dir_all(place).expect("cargo's folder for tests"); // cargo makes it once, and not again when it is gone
    let place = Path::new(place).canonicalize().expect("the folder is there");
    if place.starts_with("/tmp") { PathBuf::from("/var/tmp") } else { place }
}

pub struct World {
    folder: TempDir,
    pub github: GitHub,
    env: BTreeMap<OsString, OsString>,
    /// What GitHub recorded on the default branch, the newest first.
    activity: Mutex<Vec<Value>>,
}

/// Who changed the default branch, for [`World::merge`]: the login and its id.
pub type Person = (&'static str, u32);
/// The owner, whose own `gh` this computer has.
pub const ACME: Person = ("acme", 1);
/// Somebody else who may merge.
pub const BOB: Person = ("bob", 2);

/// A start of the program that still runs. It ends with the case.
pub struct Running {
    pub(crate) child: Child,
    pub(crate) said: String,
    pub(crate) out: File,
    pub(crate) err: File,
    /// What the program says on its terminal, when it has one.
    pub(crate) heard: Option<JoinHandle<String>>,
}

/// How one start of the program ended.
#[derive(Debug)]
pub struct Ran {
    /// None when a signal ended it.
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl Ran {
    /// The lines of the output that have each of these words.
    pub fn lines_with(&self, words: &[&str]) -> Vec<&str> {
        self.out.lines().filter(|line| words.iter().all(|word| line.contains(word))).collect()
    }
}

impl World {
    /// Use `world!()`, which knows where cargo put the stand-in.
    pub fn new(stand_in: &str, config: &str) -> World {
        World::within(&std::env::temp_dir(), stand_in, config)
    }

    /// Use `world_with_boxes!(config)`. This case has the real `bwrap`, and its folder is in
    /// [`folder_for_boxes`] of `place`.
    pub fn with_boxes(place: &str, stand_in: &str, config: &str) -> World {
        let world = World::within(&folder_for_boxes(place), stand_in, config);
        fs::remove_file(world.path("bin/bwrap")).expect("the stand-in was there");
        world
    }

    fn within(place: &Path, stand_in: &str, config: &str) -> World {
        let folder = tempfile::Builder::new().prefix("contract-").tempdir_in(place).expect("a temporary folder");
        let at = folder.path().canonicalize().expect("the folder is there");
        let github = GitHub::start();
        for name in ["home/.claude", "state/setup", "config", "units", "tmp", "bin", "run", "scenes", "seen"] {
            fs::create_dir_all(at.join(name)).expect("a folder of the case");
        }
        for name in ["state", "config", "run", "tmp"] {
            fs::set_permissions(at.join(name), fs::Permissions::from_mode(0o700)).expect("a private folder");
        }
        let world = World { env: environment(&at, &github), folder, github, activity: Mutex::default() };
        world.write("github", &world.github.url());
        // Each is a link to the one compiled program, which reads from the link what it stands in for and in which case.
        // No shell starts before it. All cases share the program, so nobody may write to it through a link.
        // A test outside this package has no such program, and names a command instead, such as `true`.
        if Path::new(stand_in).is_absolute() {
            fs::set_permissions(stand_in, fs::Permissions::from_mode(0o555)).expect("the stand-in that cargo built");
            for name in STAND_INS {
                symlink(stand_in, world.path("bin").join(name)).expect("a stand-in on the PATH");
            }
        } else {
            for name in STAND_INS {
                world.program(name, &format!("exec '{stand_in}'"));
            }
        }
        // The preflight asks for the smallest box, which an agent's sandbox refuses. This answers that question alone.
        world.program(
            "bwrap",
            r#"for last; do :; done; [ "$last" = true ] && exit 0; echo 'this case has no box: world_with_boxes!' >&2; exit 97"#,
        );
        // Git finds the repository through its address on GitHub, and still names that address, as it does for a person.
        world.program("git", r#"[ "$*" = "remote get-url origin" ] && set -- config --get remote.origin.url; exec /usr/bin/git "$@""#);
        world.write("home/.claude/.credentials.json", "{}");
        // No upkeep in the background: git starts it after many commands, and a case lives too short to gain by it.
        world.write(
            "home/.gitconfig",
            &format!(
                "[maintenance]\n\tauto = false\n[gc]\n\tauto = 0\n[receive]\n\tautogc = false\n\
                 [user]\n\tname = acme\n\temail = acme@example.com\n[url \"{}\"]\n\tinsteadOf = https://github.com/{REPOSITORY}.git\n",
                at.join("demo.git").display()
            ),
        );
        world.write("config/demo.app.env", &format!("CLIENT_ID={}\n", github::CLIENT_ID));
        world.write("config/demo.app.pem", &github::key().0);
        world.write("state/setup/demo.json", SET_UP);
        world.repository(config);
        world
    }

    /// The repository on GitHub with one commit, and the person's checkout. A push with a session's login is refused,
    /// as GitHub does: only a session has a `gh` configuration of its own.
    fn repository(&self, config: &str) {
        let bare = self.path("demo.git");
        self.git(&["init", "-q", "--bare", "-b", "main", &bare.display().to_string()], "");
        self.program_at(
            &bare.join("hooks/pre-receive"),
            r#"[ -z "$GH_CONFIG_DIR" ] || { echo 'Resource not accessible by integration' >&2; exit 1; }"#,
        );
        let mut stream = String::from("commit refs/heads/main\ncommitter acme <acme@example.com> 1782000000 +0000\ndata 4\ninit\n");
        for (path, text) in [(".skills/pulsar/config.toml", config), ("README.md", "# demo\n")] {
            stream += &format!("M 100644 inline {path}\ndata {}\n{text}\n", text.len());
        }
        self.git(&["-C", &bare.display().to_string(), "fast-import", "--quiet"], &stream);
        self.git(&["clone", "-q", &format!("https://github.com/{REPOSITORY}.git"), &self.checkout().display().to_string()], "");
    }

    /// Git of the person. The answer is its output.
    pub fn git(&self, args: &[&str], input: &str) -> String {
        let mut child = self
            .command(Path::new("git"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("git starts");
        child.stdin.take().expect("a pipe").write_all(input.as_bytes()).expect("git reads its input");
        let done = child.wait_with_output().expect("git ends");
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    }

    /// The commit of the default branch on GitHub.
    pub fn main(&self) -> String {
        self.git(&["-C", &self.path("demo.git").display().to_string(), "rev-parse", "main"], "")
    }

    /// A place in the folder of the case.
    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("the folder is there").join(name)
    }

    pub fn checkout(&self) -> PathBuf {
        self.path("demo")
    }

    /// Write a file of the case, and the folders above it. Only this user can read it.
    pub fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().expect("a folder above it")).expect("the folder of the file");
        fs::write(&path, text).expect("a file of the case");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("a private file");
    }

    /// Put a shell script on the PATH of the case, before the system's programs.
    pub fn program(&self, name: &str, script: &str) {
        self.program_at(&self.path("bin").join(name), script);
    }

    fn program_at(&self, path: &Path, script: &str) {
        let _ = fs::remove_file(path); // a stand-in there is a link: the script takes its place, and is not written into it
        write_program(path, format!("#!/bin/sh\n{script}\n"));
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("a program can start");
    }

    /// The person's own team for the repository: one agent `reporter`, alone in the constellation `morning`, which
    /// starts each day at 07:00.
    pub fn with_reporter(self) -> World {
        self.write(
            "config/demo/agents/reporter.md",
            "---\nname: reporter\ncan: code\nmodel: opus\nmax_minutes: 5\n---\nWrite the report.\n",
        );
        self.write(
            "config/demo/constellations/morning.toml",
            "description = \"Write a report.\"\nagents = [\"reporter\"]\nschedule = \"*-*-* 07:00:00\"\n",
        );
        self
    }

    /// The repository before pulsar: no file of pulsar, one check in its `Makefile`, and a GitHub that keeps what is
    /// written to it. The app is made already. A wait for the person's merge ends at once.
    pub fn before_setup(mut self) -> World {
        fs::remove_file(self.path("state/setup/demo.json")).expect("the finished setup");
        fs::remove_dir_all(self.checkout().join(".skills")).expect("the files of pulsar");
        self.github.keep();
        self.program("socat", "exit 0");
        self.set("PULSAR_SETUP_WAIT", "0");
        self.merge(ACME, &[("Makefile", "test:\n\ttrue\n")]);
        self
    }

    /// The owner merges the pull request of the setup.
    pub fn merge_setup(&self) {
        let before = self.main();
        self.git(&["push", "-q", "origin", "refs/heads/pulsar-init:refs/heads/main"], "");
        self.recorded(ACME, &before);
        self.github.kept(|kept| {
            for pull in kept.lists.get_mut("pulls").into_iter().flatten() {
                pull["state"] = json!("closed");
                pull["merged_at"] = json!("2026-12-24T07:00:00Z");
            }
        });
    }

    /// What the coding agent plays when it is `agent`: a list with one entry for each of its sessions. The last entry
    /// repeats. The keys of an entry, each of which can be left out:
    ///
    /// - `calls`: the tool calls that it tries, `{"tool": "Bash", "input": {"command": "..."}}`. Each goes through
    ///   the hooks in `--settings` first. `Bash`, `Read`, `Write` and `Edit` are then done, with the session's own
    ///   environment. One with `"inside": true` stands for what a program in the session does, and no hook sees it.
    /// - `report`: the text of `.pulsar-run/report.md`
    /// - `text`: its last message
    /// - `sleep`: seconds before the first call
    /// - `until`: a file of the case that it waits for, before its first call
    /// - `cost`: in dollars
    /// - `error`: true for a session that failed
    /// - `dies`: what it says on standard error when it ends with no result
    pub fn plays(&self, agent: &str, sessions: Value) {
        self.write(&format!("scenes/{agent}.json"), &sessions.to_string());
    }

    /// The program itself, such as the answer of `claude auth status`: `{"login": {...}, "version": "..."}`.
    pub fn agent_program(&self, about: Value) {
        self.write("scenes/program.json", &about.to_string());
    }

    /// The sessions that the coding agent had, in their order. Each has `args`, `prompt`, `settings`, `env`, `work`,
    /// `agent`, and `calls`: those of the scene, with `allowed`, and what came out of the ones that ran.
    pub fn sessions(&self) -> Vec<Value> {
        files_in(&self.path("seen")).iter().map(|path| json_file(path)).collect()
    }

    /// The records of the runs of an agent or a constellation, the oldest first.
    pub fn runs(&self, id: &str) -> Vec<Value> {
        files_in(&self.path("state/runs").join(id))
            .iter()
            .map(|run| run.join("meta.json"))
            .filter(|meta| meta.is_file())
            .map(|meta| json_file(&meta))
            .collect()
    }

    /// What systemd was told, one call in each entry.
    pub fn systemctl(&self) -> Vec<String> {
        fs::read_to_string(self.path("systemctl")).unwrap_or_default().lines().map(str::to_string).collect()
    }

    /// Do what systemd does when the time of a timer comes: start the command of its service. The timer must be
    /// there and switched on. The program under test takes the place of the installed one, which this case has not.
    pub fn timer_fires(&self, id: &str) -> Ran {
        let words = self.timer_command(id);
        self.pulsar(&words.iter().map(String::as_str).collect::<Vec<_>>())
    }

    /// What the service of a timer gives to the installed program. The timer must be there and switched on.
    pub fn timer_command(&self, id: &str) -> Vec<String> {
        let told = self.systemctl();
        let last = told.iter().rfind(|call| call.contains(&format!("pulsar-{id}.timer")));
        assert!(last.is_some_and(|call| call.contains("enable")), "systemd has no timer for {id}: {told:?}");
        assert!(self.path("units").join(format!("pulsar-{id}.timer")).is_file(), "the timer of {id} has no file");
        let service = fs::read_to_string(self.path("units").join(format!("pulsar-{id}.service"))).expect("the service of the timer");
        let start = service.lines().find_map(|line| line.strip_prefix("ExecStart=")).expect("a command in the service");
        let mut words = start.split_whitespace();
        assert_eq!(words.next().map(PathBuf::from), Some(self.path("state/bin/pulsar")), "a timer starts the installed program");
        words.map(String::from).collect()
    }

    /// Set a variable for the program.
    pub fn set(&mut self, name: &str, value: &str) {
        self.env.insert(name.into(), value.into());
    }

    /// A command with the environment of the case and no other, in the checkout when that is there.
    pub fn command(&self, program: &Path) -> Command {
        // The program is named from the top. For a bare name and a `PATH` of its own, Rust forks this whole program in
        // place of `posix_spawn`, and such a fork holds up each case that runs at that moment.
        let mut command = Command::new(self.found(program));
        let here = if self.checkout().is_dir() { self.checkout() } else { self.path("") };
        command.env_clear().envs(&self.env).current_dir(here);
        command
    }

    /// Where `program` is for this case: a bare name is looked up on the case's `PATH`, as a start would.
    fn found(&self, program: &Path) -> PathBuf {
        let bare = program.components().count() == 1;
        let path = self.env.get(OsStr::new("PATH")).filter(|_| bare);
        let found = path.and_then(|path| std::env::split_paths(path).map(|folder| folder.join(program)).find(|file| file.is_file()));
        found.unwrap_or_else(|| program.to_path_buf())
    }

    /// Start the program under test in the checkout, with nobody at a terminal, and wait for its end.
    pub fn pulsar(&self, args: &[&str]) -> Ran {
        self.start(args).end()
    }

    /// The same on another computer of the person: its state is its own, and GitHub, the team and the app are the same.
    /// Its first command is `sync`.
    pub fn pulsar_on(&self, computer: &str, args: &[&str]) -> Ran {
        let state = self.path(&format!("state-{computer}"));
        if !state.is_dir() {
            self.write(&format!("state-{computer}/setup/demo.json"), SET_UP);
            fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).expect("a private folder");
        }
        let units = self.path(&format!("units-{computer}"));
        self.start_with(args, &[("PULSAR_HOME", &state), ("PULSAR_UNIT_DIR", &units)], Stdio::null()).end()
    }

    /// Start the program as [`World::pulsar`] does, and do not wait.
    pub fn start(&self, args: &[&str]) -> Running {
        self.start_with(args, &[], Stdio::null())
    }

    /// Start the program as a script does that pipes `typed` into it, and wait for its end. Nobody is at a terminal, so
    /// a yes that comes this way is nobody's.
    pub fn piped(&self, args: &[&str], typed: &str) -> Ran {
        let (theirs, mut ours) = std::io::pipe().expect("a pipe");
        ours.write_all(typed.as_bytes()).expect("the script writes");
        drop(ours);
        self.start_with(args, &[], theirs.into()).end()
    }

    /// The same with the program that `pulsar install` put on this computer: a timer starts that one.
    pub fn start_installed(&self, args: &[&str]) -> Running {
        self.start_program(&self.path("state/bin/pulsar"), args, &[], Stdio::null())
    }

    /// Put another program in the place of the installed one, in one step. It notes the words that start it in the file `new`,
    /// and then does what the program under test does.
    pub fn replace_installed(&self) {
        let (part, noted, does) = (self.path("state/bin/.new"), self.path("new"), program::under_test());
        // In Python: the program of today starts the new one with the Python that runs it.
        let script = "#!/usr/bin/env python3\nimport json, os, sys\nwith open(NOTED, 'a') as file:\n    \
                      file.write(json.dumps(sys.argv[1:]) + '\\n')\nos.execv(DOES, [DOES, *sys.argv[1:]])\n";
        write_program(&part, script.replace("NOTED", &format!("{noted:?}")).replace("DOES", &format!("{does:?}")));
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).expect("a program can start");
        fs::rename(&part, self.path("state/bin/pulsar")).expect("an installed program");
    }

    pub(crate) fn start_with(&self, args: &[&str], env: &[(&str, &Path)], input: Stdio) -> Running {
        self.start_program(&program::starts(args), args, env, input)
    }

    fn start_program(&self, program: &Path, args: &[&str], env: &[(&str, &Path)], input: Stdio) -> Running {
        let (out, err) = (tempfile::tempfile().expect("a file"), tempfile::tempfile().expect("a file"));
        let give = |file: &File| Stdio::from(file.try_clone().expect("the same file"));
        let child = self
            .command(program)
            .args(args)
            .envs(env.iter().copied())
            .stdin(input)
            .stdout(give(&out))
            .stderr(give(&err))
            .spawn()
            .expect("PULSAR_BIN can start");
        Running { child, said: args.join(" "), out, err, heard: None }
    }

    /// Start the program with a person at a terminal, who types `typed`, and wait for its end. What it says on the
    /// terminal is in `out`.
    pub fn at_terminal(&self, args: &[&str], typed: &str) -> Ran {
        self.start_at_terminal(args, typed).end()
    }

    /// The same with the program of today, in Python, whatever program is under test.
    pub fn python_at_terminal(&self, args: &[&str], typed: &str) -> Ran {
        self.at_terminal_of(&program::python(), args, typed).end()
    }

    /// The same, and do not wait.
    pub fn start_at_terminal(&self, args: &[&str], typed: &str) -> Running {
        self.at_terminal_of(&program::under_test(), args, typed)
    }

    fn at_terminal_of(&self, program: &Path, args: &[&str], typed: &str) -> Running {
        let ours = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a terminal");
        grantpt(&ours).and_then(|()| unlockpt(&ours)).expect("the terminal opens");
        let name = ptsname(&ours, Vec::new()).expect("its name").into_string().expect("a path");
        let theirs = File::options().read(true).write(true).open(name).expect("the other end of the terminal");
        let give = || Stdio::from(theirs.try_clone().expect("the same terminal"));
        let mut command = self.command(program);
        let child = command.args(args).stdin(give()).stdout(give()).stderr(give()).spawn().expect("PULSAR_BIN can start");
        drop((command, theirs)); // the terminal ends when the program has closed it
        let mut ours = File::from(ours);
        ours.write_all(typed.as_bytes()).expect("the person types");
        let heard = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = std::io::Read::read_to_end(&mut ours, &mut bytes); // a closed terminal is an error, after all that it said
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let empty = || tempfile::tempfile().expect("a file");
        Running { child, said: args.join(" "), out: empty(), err: empty(), heard: Some(heard) }
    }

    /// Wait until `there` is true: something that a program in the background does.
    pub fn wait_for(&self, what: &str, there: impl Fn() -> bool) {
        let set = std::env::var(PATIENCE).ok();
        let limit = set.map_or(LIMIT, |text| Duration::from_secs(text.parse().expect("CONTRACT_PATIENCE is a number of seconds")));
        let end = Instant::now() + limit;
        while !there() {
            assert!(Instant::now() < end, "after {limit:?} still not: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// `who` merges these files into the default branch, with all else that changed in the checkout. GitHub records it.
    pub fn merge(&self, who: Person, files: &[(&str, &str)]) -> String {
        for (path, text) in files {
            self.write(&format!("demo/{path}"), text);
        }
        let before = self.main();
        for args in [&["add", "-A"][..], &["commit", "-q", "-m", "a change"], &["push", "-q", "origin", "HEAD:main"]] {
            self.git(args, "");
        }
        self.recorded(who, &before);
        self.main()
    }

    /// GitHub's record says that `who` moved the default branch from `before` to where it is now.
    fn recorded(&self, who: Person, before: &str) {
        let mut all = self.activity.lock().expect("no case failed in it");
        let entry = json!({"id": all.len() + 1, "before": before, "after": self.main(), "activity_type": "pr_merge",
                           "timestamp": "2026-12-24T07:00:00Z", "actor": {"login": who.0, "id": who.1, "type": "User"}});
        all.insert(0, entry);
        self.github.answer(&format!("GET /repos/{REPOSITORY}/activity"), 200, Value::Array(all.clone()));
    }

    /// Another computer of somebody works on `name`, such as `issue-5`: its lock lies on GitHub.
    pub fn lock_elsewhere(&self, name: &str) {
        let hub = self.path("demo.git").display().to_string();
        let empty = self.git(&["-C", &hub, "hash-object", "-t", "tree", "-w", "--stdin"], "");
        let note = json!({"owner": "0123456789abcdef/max", "computer": "attic", "sign": "a"}).to_string();
        let lock = self.git(&["-C", &hub, "commit-tree", "-m", &note, &empty], "");
        self.git(&["-C", &hub, "update-ref", &format!("refs/pulsar/locks/{name}"), &lock], "");
    }

    /// An agent of the person's own team, that may do what the role `can` may.
    pub fn agent(&self, name: &str, can: &str) {
        let text = format!("---\nname: {name}\ncan: {can}\nmodel: opus\nmax_minutes: 5\n---\nDo the work of {name}.\n");
        self.write(&format!("config/demo/agents/{name}.md"), &text);
    }

    /// A constellation of the person's own team.
    pub fn constellation(&self, name: &str, table: &str) {
        self.write(&format!("config/demo/constellations/{name}.toml"), table);
    }

    /// The timers and the notes that a run starts from.
    pub fn sync(&self) {
        let ran = self.pulsar(&["sync"]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
    }

    /// The agents that had a session, in their order.
    pub fn worked(&self) -> Vec<String> {
        self.sessions().iter().map(|session| session["agent"].as_str().unwrap_or("").to_string()).collect()
    }
}

impl Running {
    /// Whether it still runs.
    pub fn goes_on(&mut self) -> bool {
        self.child.try_wait().expect("the program can be waited for").is_none()
    }

    /// Wait for its end.
    pub fn end(mut self) -> Ran {
        let end = Instant::now() + LIMIT;
        let mut status = self.child.try_wait().expect("the program can be waited for");
        while status.is_none() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            status = self.child.try_wait().expect("the program can be waited for");
        }
        let mut ran = Ran { code: status.and_then(|status| status.code()), out: text_of(&self.out), err: text_of(&self.err) };
        assert!(status.is_some(), "`pulsar {}` had no end after {LIMIT:?}: {ran:?}", self.said);
        if let Some(heard) = self.heard.take() {
            ran.out = heard.join().expect("the terminal was read");
        }
        ran
    }

    /// Wait until `found` gives something, which this program brings about.
    pub fn until<T>(&mut self, what: &str, found: impl Fn() -> Option<T>) -> T {
        let end = Instant::now() + LIMIT;
        loop {
            let over = self.child.try_wait().expect("the program can be waited for").is_some();
            if let Some(found) = found() {
                return found;
            }
            assert!(!over && Instant::now() < end, "`pulsar {}` did not bring: {what}. It said {:?}", self.said, text_of(&self.err));
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill(); // nothing, when it ended
        let _ = self.child.wait();
    }
}

fn environment(at: &Path, github: &GitHub) -> BTreeMap<OsString, OsString> {
    let mut env: BTreeMap<OsString, OsString> = BTreeMap::new();
    for (name, place) in [
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "home/.config"),
        ("XDG_DATA_HOME", "home/.local/share"),
        ("XDG_STATE_HOME", "home/.local/state"),
        ("XDG_CACHE_HOME", "home/.cache"),
        ("XDG_RUNTIME_DIR", "run"),
        ("TMPDIR", "tmp"),
        ("PULSAR_HOME", "state"),
        ("PULSAR_CONFIG", "config"),
        ("PULSAR_UNIT_DIR", "units"),
        ("PULSAR_LINK_DIR", "home/.local/bin"),
    ] {
        env.insert(name.into(), at.join(place).into());
    }
    for (name, value) in [
        ("LANG", "C.UTF-8"),
        ("USER", "acme"),
        ("PULSAR_NO_PAGE_CHECK", "1"),
        ("PULSAR_GITHUB_API", &github.url()),
        ("PULSAR_FETCH_RETRIES", ""),
    ] {
        env.insert(name.into(), value.into());
    }
    env.insert("PATH".into(), format!("{}:{SYSTEM}", at.join("bin").display()).into());
    env
}

/// Write a file that a case then starts. `tee` does it: all cases share this process, so a program that another case
/// starts at this moment would hold the file open for writing, and Linux starts no such file ("Text file busy").
pub fn write_program(path: &Path, text: impl AsRef<[u8]>) {
    let mut tee = Command::new("tee").arg(path).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().expect("tee starts");
    tee.stdin.take().expect("a pipe").write_all(text.as_ref()).expect("tee reads its input");
    assert!(tee.wait().expect("tee ends").success(), "no program at {}", path.display());
}

fn text_of(mut file: &File) -> String {
    use std::io::{Read, Seek};
    let mut bytes = Vec::new();
    file.rewind().and_then(|()| file.read_to_end(&mut bytes)).expect("what the program said");
    String::from_utf8_lossy(&bytes).into_owned()
}

/// What is in a folder, in the order of the names. Nothing when there is no folder.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    found.sort();
    found
}

pub fn json_file(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
