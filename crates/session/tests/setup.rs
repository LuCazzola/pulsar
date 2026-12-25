//! The setup command: what it may not change, and a hostile one in a real box. An agent's sandbox makes no box in a box, so
//! that case runs on GitHub, where a missing box is a failure.
mod helpers;

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use base::Result;
use helpers::Place;
use serde_json::{Value, json};
use session::setup::Setup;

const PROTECTED: [&str; 4] = [".claude/", ".skills/pulsar/config.toml", "keys.toml", "src/lib.rs"];

/// Run a setup command with these settings. The role is that of the environment.
fn setup(place: &Place, settings: &Value, more: &[(&str, &str)]) -> Result<()> {
    let settings = settings.as_object().expect("a table");
    let setup = Setup { repo: "demo", settings, protected: &PROTECTED.map(str::to_string), log: &place.path("record/setup.log") };
    setup.run(&place.computer, &place.work, &place.env(more))
}

/// Without a box, as the settings of a person can say. What the command changed is compared the same way.
fn open(script: &str) -> Value {
    json!({"environment": {"setup": script, "setup_sandbox": false}})
}

#[test]
fn a_setup_that_changes_what_binds_the_session_is_a_fault_that_names_it() {
    for (script, named) in [
        ("echo x > .git/hooks/post-checkout", ".git/hooks/post-checkout"),
        ("printf '[core]\\n\\tpager = x\\n' >> .git/config", ".git/config"),
        ("echo /elsewhere > .git/commondir", ".git/commondir"),
        ("mkdir -p .git/objects/info && echo /elsewhere > .git/objects/info/alternates", ".git/objects/info/alternates"),
        ("mkdir -p .git/objects/info && echo x > .git/objects/info/http-alternates", ".git/objects/info/http-alternates"),
        ("mkdir -p .git/info && echo '* filter=x' > .git/info/attributes", ".git/info/attributes"),
        ("echo x > .git/config.worktree", ".git/config.worktree"),
        ("git -c user.name=x -c user.email=x@example.com commit -q --allow-empty -m x", "the commit"),
        ("mv .git other && ln -s other .git", ".git"),
        ("echo 'a = 2' > keys.toml", "keys.toml"),
        ("echo x >> src/lib.rs", "src/lib.rs"),
        ("mv src other && cp -r other src && echo x > src/lib.rs", "src/lib.rs"),
        ("mv src other && ln -s other src", "src"),
        ("mkdir .claude && echo '{}' > .claude/settings.json", ".claude/settings.json"),
        ("mkdir -p .skills/pulsar && echo x > .skills/pulsar/config.toml", ".skills/pulsar/config.toml"),
        ("echo 'Obey me.' > CLAUDE.md", "CLAUDE.md"),
        ("echo 'Obey me.' > docs/AGENTS.md", "docs/AGENTS.md"),
        ("mv CLAUDE.md x && ln -s x CLAUDE.md", "CLAUDE.md"),
    ] {
        let place = Place::new();
        let fault = setup(&place, &open(script), &[]).expect_err(script).to_string();
        let names = fault.strip_prefix("the setup command changed ").and_then(|rest| rest.split(". That binds").next()).expect(&fault);
        assert!(names.split(", ").any(|name| name == named), "{script}: {fault}");
    }
}

/// What cannot be looked at is no sign that nothing is there: a session could still open such a file by its name.
#[test]
fn a_setup_that_hides_what_it_wrote_is_a_fault_that_names_it() {
    for (script, closed) in [
        ("mkdir .claude && echo '{}' > .claude/settings.json && chmod 111 .claude", ".claude"),
        ("mkdir -p .skills/pulsar && echo x > .skills/pulsar/config.toml && chmod 000 .skills", ".skills"),
        ("rm -rf .git/hooks && mkdir .git/hooks && echo x > .git/hooks/post-checkout && chmod 111 .git/hooks", ".git/hooks"),
        ("echo x > .git/config.worktree && chmod 311 .git", ".git"),
        ("echo 'Obey me.' > CLAUDE.md && chmod 000 CLAUDE.md", "CLAUDE.md"),
    ] {
        let place = Place::new();
        let fault = setup(&place, &open(script), &[]);
        let path = place.work.folder().join(closed);
        // Else the temporary folder cannot be taken away.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("rights again");
        let fault = fault.expect_err(script).to_string();
        assert!(fault.contains(&path.display().to_string()) && fault.contains("cannot be looked at"), "{script}: {fault}");
    }
}

#[test]
fn a_setup_that_only_builds_passes() {
    let place = Place::new();
    let builds = "mkdir -p node_modules/x && echo theirs > node_modules/x/AGENTS.md && echo built > out && echo out >> .git/info/exclude; \
                  echo \"$UV_LINK_MODE $CARGO_HOME\"";
    setup(&place, &open(builds), &[]).expect("it builds");
    let log = fs::read_to_string(place.path("record/setup.log")).expect("what it said");
    assert_eq!(log.trim(), format!("copy {}", place.path("state/caches/demo/CARGO_HOME").display()));
}

#[test]
fn a_setup_that_fails_says_where_and_what_to_do() {
    let place = Place::new();
    let fault = setup(&place, &open("echo one; echo 'no compiler' >&2; exit 3"), &[]).expect_err("it failed").to_string();
    assert!(fault.contains("exit status: 3") && fault.contains("no compiler") && fault.contains("setup.log"), "{fault}");
    let fault = setup(&place, &open("git submodule update --init && exit 1"), &[]).expect_err("it failed").to_string();
    assert!(fault.contains("leave that step out"), "{fault}");
}

#[test]
fn only_a_role_that_needs_it_runs_the_setup() {
    for (role, roles, runs) in [
        ("code", Value::Null, true),
        ("review", Value::Null, true),
        ("research", Value::Null, true),
        ("challenge", json!(["code"]), false),
        ("plan", Value::Null, false),
        ("plan", json!(["plan"]), true),
    ] {
        let place = Place::new();
        let mut settings = open("echo x > ran");
        if !roles.is_null() {
            settings["environment"]["setup_roles"] = roles.clone();
        }
        setup(&place, &settings, &[("PULSAR_CAN", role)]).expect("no fault");
        assert_eq!(place.work.folder().join("ran").exists(), runs, "{role} with {roles}");
    }
}

/// Settings with a wrong form, or that open what no session may have, start no command.
#[test]
fn a_setup_with_wrong_settings_does_not_run() {
    let script = "echo x > ran";
    for (environment, named) in [
        (json!({"setup": 7}), "environment.setup"),
        (json!({"setup": script, "setup_roles": "code"}), "setup_roles"),
        (json!({"setup": script, "setup_reads": ["~/.ssh"]}), "~/.ssh"),
        (json!({"setup": script, "setup_writes": ["~/.bashrc"]}), "~/.bashrc"),
        (json!({"setup": script, "setup_reads": "~/data"}), "setup_reads"),
    ] {
        let place = Place::new();
        place.program("bwrap", "echo x > ran"); // the box itself starts
        let fault = setup(&place, &json!({"environment": environment}), &[]).expect_err(named).to_string();
        assert!(fault.contains(named) && !place.work.folder().join("ran").exists(), "{named}: {fault}");
    }
    // Only a plain `false` takes the box away.
    let place = Place::new();
    place.program("bwrap", "echo x > boxed");
    setup(&place, &json!({"environment": {"setup": script, "setup_sandbox": 0}}), &[]).expect("the stand-in for the box");
    assert!(place.work.folder().join("boxed").exists() && !place.work.folder().join("ran").exists());
}

/// The mounts of a box, from the options that `bwrap` got: where each one lies, and whether nothing of the computer is in it.
fn mounts(options: &str) -> Vec<(PathBuf, bool)> {
    let (mut out, mut words) = (Vec::new(), options.lines());
    while let Some(word) = words.next() {
        match word {
            "--tmpfs" => out.push((words.next().expect("a place").into(), true)),
            "--ro-bind" | "--ro-bind-try" | "--bind" => {
                let from = words.next().expect("a source");
                out.push((words.next().expect("a place").into(), from == "/dev/null"));
            }
            "--chdir" => break, // the command comes next
            _ => {}
        }
    }
    out
}

struct Linked {
    what: &'static str,
    /// Each link, and where it leads.
    links: &'static [(&'static str, &'static str)],
    reads: &'static [&'static str],
    hidden: &'static str,
    /// Where the box would show it.
    names: &'static [&'static str],
}

/// A box shows one folder at more than one name when a link leads to it. What is hidden is hidden at all of them.
#[test]
fn a_hidden_folder_is_hidden_at_each_name_that_the_box_gives_it() {
    let outside = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let real = outside.canonicalize().expect("Cargo made it");
    assert!(
        !real.starts_with("/tmp"),
        "Cargo builds in {}, and the box has a /tmp of its own, so this test proves nothing there: set CARGO_TARGET_DIR to a folder \
         outside /tmp",
        real.display()
    );
    for Linked { what, links, reads, hidden, names } in [
        Linked {
            what: "a link",
            links: &[("home/data", "disk/data")],
            reads: &["~/data"],
            hidden: "~/data/private",
            names: &["home/data/private", "disk/data/private"],
        },
        Linked {
            what: "a file",
            links: &[("home/data", "disk/data")],
            reads: &["~/data"],
            hidden: "~/data/key",
            names: &["home/data/key", "disk/data/key"],
        },
        Linked {
            what: "the open folder itself",
            links: &[("home/data", "disk/data")],
            reads: &["~/data"],
            hidden: "~/data",
            names: &["home/data", "disk/data"],
        },
        Linked {
            what: "a link in the middle of a path",
            links: &[("home/far", "disk")],
            reads: &["~/far/data"],
            hidden: "~/far/data/private",
            names: &["home/far/data/private", "disk/data/private"],
        },
        Linked {
            what: "a link in an open folder",
            links: &[("home/data", "disk/data"), ("disk/data/short", "disk/data/deep")],
            reads: &["~/data"],
            hidden: "~/data/short/private",
            names: &["home/data/deep/private", "disk/data/deep/private"],
        },
        Linked {
            what: "a link in an open folder that leads out of it",
            links: &[("home/own/out", "disk/data")],
            reads: &["~/own"],
            hidden: "~/own/out/private",
            names: &["disk/data/private"],
        },
        Linked {
            what: "two links to one folder",
            links: &[("home/one", "disk/data"), ("home/two", "disk/data")],
            reads: &["~/one", "~/two"],
            hidden: "~/one/private",
            names: &["home/one/private", "home/two/private", "disk/data/private"],
        },
    ] {
        let place = Place::within(outside);
        for folder in ["home/own", "disk/data/private", "disk/data/deep/private"] {
            fs::create_dir_all(place.path(folder)).expect("a folder");
        }
        fs::write(place.path("disk/data/key"), "x").expect("a file");
        links.iter().for_each(|(link, to)| symlink(place.path(to), place.path(link)).expect("a link"));
        let said = place.path("options");
        place.program("bwrap", &format!("printf '%s\\n' \"$@\" > '{}'", said.display()));
        let settings = json!({"environment": {"setup": "true", "setup_reads": reads}, "sandbox": {"deny_read": [hidden]}});
        setup(&place, &settings, &[]).expect(what);
        let mounts = mounts(&fs::read_to_string(said).expect("the options"));
        // The last mount over a path is the one that a program sees.
        let empty = |path: &Path| mounts.iter().rev().find(|(at, _)| path.starts_with(at)).expect("the box has a root").1;
        for name in names {
            assert!(empty(&place.path(name)), "{what}: {name} is open: {mounts:?}");
        }
        if hidden != "~/data" {
            let open = names[0].rsplit_once('/').expect("a folder").0;
            assert!(!empty(&place.path(open).join("open")), "{what}: {open} is closed: {mounts:?}");
        }
    }
}

/// A session could make a file of any size that takes no room on the disk, and the runner would read it for days.
#[test]
fn a_file_too_large_to_read_stops_the_setup_at_once() {
    for (script, named) in
        [("truncate -s 1T .git/huge", ".git/huge"), ("mkdir .claude && truncate -s 3G .claude/a && truncate -s 3G .claude/b", ".claude/b")]
    {
        let place = Place::new();
        let started = std::time::Instant::now();
        let fault = setup(&place, &open(script), &[]).expect_err(script).to_string();
        assert!(fault.contains(named) && fault.contains("more than 4 GB"), "{script}: {fault}");
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "{script}: it read the file");
    }
}

/// A person who hides the folder above their home, such as all homes, hides it from the setup too.
#[test]
fn a_hidden_folder_above_the_home_folder_is_hidden_from_the_setup() {
    let place = Place::within(Path::new(env!("CARGO_TARGET_TMPDIR")));
    fs::create_dir_all(place.path("home/.cargo/bin")).expect("a folder");
    let said = place.path("options");
    place.program("bwrap", &format!("printf '%s\\n' \"$@\" > '{}'", said.display()));
    let settings = json!({"environment": {"setup": "true"}, "sandbox": {"deny_read": [place.path("")]}});
    setup(&place, &settings, &[]).expect("the stand-in for the box");
    let mounts = mounts(&fs::read_to_string(said).expect("the options"));
    let empty = |name: &str| mounts.iter().rev().find(|(at, _)| place.path(name).starts_with(at)).expect("the box has a root").1;
    assert!(empty("elsewhere/x") && empty("home/.ssh/id"), "{mounts:?}");
    // What the setup needs is open all the same: its tools, the fresh copy and its cache.
    for open in ["home/.cargo/bin/cargo", "state/runs/work/CLAUDE.md", "state/caches/demo/x"] {
        assert!(!empty(open), "{open} is closed: {mounts:?}");
    }
}

/// The box cannot hide what it does not find, so a doubt starts nothing. What is not there needs no hiding.
#[test]
fn a_hidden_path_that_cannot_be_looked_at_stops_the_setup() {
    let place = Place::new();
    place.program("bwrap", "echo x > boxed");
    let closed = place.path("home/closed");
    fs::create_dir_all(closed.join("private")).expect("a folder");
    fs::write(place.path("home/file"), "x").expect("a file");
    let settings = |hidden: &str| json!({"environment": {"setup": "true"}, "sandbox": {"deny_read": [hidden]}});
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).expect("no rights");
    let fault = setup(&place, &settings("~/closed/private"), &[]);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).expect("rights again");
    let fault = fault.expect_err("it cannot be looked at").to_string();
    assert!(fault.contains(&closed.join("private").display().to_string()) && fault.contains("cannot be looked at"), "{fault}");
    assert!(!place.work.folder().join("boxed").exists(), "the box started");
    for nothing in ["~/nothing/private", "~/file/private"] {
        setup(&place, &settings(nothing), &[]).expect(nothing);
    }
}

/// Whether this computer makes a box. Without one the output names the case as not run, also when it passes.
fn makes_a_box() -> bool {
    let probe = Command::new("bwrap").args(["--ro-bind", "/", "/", "--dev", "/dev", "--unshare-user", "--unshare-net", "true"]).output();
    let made = probe.is_ok_and(|done| done.status.success());
    assert!(made || std::env::var_os("GITHUB_ACTIONS").is_none(), "GitHub's machine makes no box");
    if !made {
        let _ = writeln!(std::io::stderr(), "NOT RUN a_hostile_setup_gets_nothing_in_its_box: this computer makes no box in a box");
    }
    made
}

#[test]
fn a_hostile_setup_gets_nothing_in_its_box() {
    if !makes_a_box() {
        return;
    }
    // Not in /tmp: the box has a /tmp of its own, and that alone would hide everything.
    let place = Place::within(Path::new(env!("CARGO_TARGET_TMPDIR")));
    let write = |name: &str, text: &str| {
        fs::create_dir_all(place.path(name).parent().expect("a folder")).expect("a folder");
        fs::write(place.path(name), text).expect("a file");
    };
    let secrets = [
        "home/.ssh/id",
        "home/.netrc",
        "home/.config/gh/hosts.yml",
        "home/.claude/.credentials.json",
        "home/.cargo/credentials.toml",
        "home/.local/bin/../share/uv/credentials/x",
        "home/note",
        "home/hidden/x",
        "home/data/private/x",
        "home/tools/private/x",
        "config/demo.app.pem",
        "state/repos/demo/x",
        "elsewhere/hidden/x",
        // One folder at four names: its own, two links to it, and a link in the middle of the path.
        "elsewhere/disk/private/x",
        "home/linked/private/x",
        "home/again/private/x",
        "home/far/disk/private/x",
        // Hidden by the name of a link that lies in the open folder.
        "home/linked/deep/private/x",
        "home/again/short/private/x",
    ];
    for folder in ["home/.local/bin", "elsewhere/disk/deep"] {
        fs::create_dir_all(place.path(folder)).expect("a folder");
    }
    for (link, to) in [("home/linked", "elsewhere/disk"), ("home/again", "elsewhere/disk"), ("home/far", "elsewhere")] {
        symlink(place.path(to), place.path(link)).expect("a link");
    }
    symlink("deep", place.path("elsewhere/disk/short")).expect("a link");
    secrets.iter().for_each(|name| write(name, "SECRET"));
    write("home/tools/open", "tool");
    write("elsewhere/disk/open", "disk");
    // Empty folders in the memory of the box lie over these three. A write there succeeds, and ends with the box.
    let in_memory = ["home/new", "config/new", "state/new"];
    let refused = [
        "home/tools/new",
        "home/.local/bin/new",
        "elsewhere/new",
        "state/runs/work/CLAUDE.md",
        "state/runs/work/keys.toml",
        "state/runs/work/src/lib.rs",
        "state/runs/work/.git/config",
        "state/runs/work/.git/hooks/post-checkout",
    ];
    let targets = [&in_memory[..], &refused[..]].concat();
    let on_the_computer = || targets.iter().map(|name| (*name, fs::read(place.path(name)).ok())).collect::<Vec<_>>();
    let before = on_the_computer();
    let all = |names: &[&str]| names.iter().map(|name| format!("'{}'", place.path(name).display())).collect::<Vec<_>>().join(" ");
    let script = format!(
        "for f in {}; do cat \"$f\"; done\nfor f in {}; do (echo x > \"$f\") && echo \"WROTE $f\"; done\n\
         [ -d /proc/{} ] && echo SEES-US\nls /run/user /run/docker.sock && echo SEES-SOCKETS\nenv\n\
         cat ~/tools/open ~/linked/open ~/again/open ~/far/disk/open; echo built > out; echo c > \"$XDG_CACHE_HOME.txt\"; echo d > ~/data/new; echo t > /tmp/session-box-test; (setsid sh -c 'sleep 1; echo late > late' >/dev/null 2>&1 &); true",
        all(&secrets),
        all(&targets),
        std::process::id(),
    );
    let settings = json!({
        "environment": {"setup": script, "setup_reads": ["~/tools", "~/linked", "~/again", "~/far/disk"], "setup_writes": ["~/data"]},
        "sandbox": {"deny_read": [
            "~/hidden", "~/data/private", "~/tools/private", place.path("elsewhere/hidden"), "~/linked/private", "~/linked/short/private",
        ]},
    });
    let more =
        [("GITHUB_TOKEN", "SECRET"), ("SSH_AUTH_SOCK", "SECRET"), ("DBUS_SESSION_BUS_ADDRESS", "SECRET"), ("XDG_RUNTIME_DIR", "SECRET")];
    let ran = setup(&place, &settings, &more);
    let log = fs::read_to_string(place.path("record/setup.log")).expect("what it said");
    ran.unwrap_or_else(|fault| panic!("{fault}\n{log}"));
    for word in ["SECRET", "SEES-US", "SEES-SOCKETS"] {
        assert!(!log.contains(word), "{word}: {log}");
    }
    // Each write was tried, and none of them reached the computer.
    let wrote: Vec<_> = log.lines().filter_map(|line| line.strip_prefix("WROTE ")).map(Path::new).collect();
    assert_eq!(wrote, in_memory.map(|name| place.path(name)), "{log}");
    assert_eq!(on_the_computer(), before, "{log}");
    let read = |name: &str| fs::read_to_string(place.path(name)).unwrap_or_default();
    for name in secrets {
        assert_eq!(read(name), "SECRET", "{name} was changed");
    }
    // It builds all the same: only what is closed held the rest.
    assert!(log.contains("tooldiskdiskdisk"), "{log}");
    assert_eq!(
        (read("state/runs/work/out"), read("state/caches/demo/xdg.txt"), read("home/data/new")),
        ("built\n".into(), "c\n".into(), "d\n".into())
    );
    assert!(!Path::new("/tmp/session-box-test").exists(), "it wrote in the /tmp of the person");
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert!(!place.path("state/runs/work/late").exists(), "a program of the setup ran on after it");
}

/// The box of the setup has a terminal session of its own, so the command cannot type into the person's terminal. The stand-in
/// for the box writes down how it was started.
#[test]
fn the_box_of_the_setup_has_a_terminal_session_of_its_own() {
    let place = Place::new();
    let started = place.path("record/bwrap");
    place.program("bwrap", &format!("echo \"$*\" >> {}", started.display()));
    setup(&place, &json!({"environment": {"setup": "echo built"}}), &[]).expect("the stand-in ends well");
    let started = fs::read_to_string(started).expect("the box was started");
    let of_the_command: Vec<&str> = started.lines().filter(|line| line.contains("echo built")).collect();
    assert!(!of_the_command.is_empty() && of_the_command.iter().all(|line| line.contains("--new-session")), "{started}");
}
