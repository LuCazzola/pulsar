//! What a session may reach, and that the guards hold it from the files that the runner writes.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base::{Computer, Result, Routine};
use guard::role::PROTECTED;
use serde_json::{Value, json};
use session::agent::{self, Kind};
use session::checks::Checks;
use session::reach::{self, Reach};
use session::{Policy, WorkingCopy};

const QUESTIONS: [u64; 2] = [3, 5];

struct Place {
    folder: tempfile::TempDir,
    computer: Computer,
    work: WorkingCopy,
}

impl Place {
    fn new() -> Place {
        let folder = tempfile::Builder::new().prefix("reach-").tempdir().expect("a folder");
        let at = folder.path().canonicalize().expect("it is there");
        let write = |name: &str, text: &str| shared::write(&at.join(name), text);
        for name in ["home/.claude/plugins", "home/.claude-work", "home/.cargo", "home/.cache/uv", "home/data", "tmp", "state/runs/x/work"]
        {
            fs::create_dir_all(at.join(name)).expect("a folder");
        }
        write("home/.claude/.credentials.json", "{}");
        write("home/.claude-work/.claude.json", "{}");
        write("config/places/near.toml", "kind = \"here\"\n[private]\nfolder = \"/srv/jobs\"\n");
        let lines = json!([{"name": "a", "mark": "", "agents": ["max"]}, {"name": "b", "mark": "deep", "agents": ["ann:tiger"]},
                           {"name": "c", "mark": "late", "agents": ["max"]}]);
        let squad = json!({"id": "demo-squad", "repo": "demo", "url": "https://github.com/acme/demo.git", "constellation": "squad",
                           "agents": ["max", "ann"], "lines": lines});
        write("state/routines/demo-squad.json", &squad.to_string());
        let work = "state/runs/x/work";
        for name in [".claude/settings.json", ".mcp.json", "CLAUDE.md", "deploy/run.sh", "GOALS.md"] {
            write(&format!("{work}/{name}"), "x");
        }
        write(&format!("{work}/.skills/azimuth/azimuth.toml"), "[labels]\nblocked = \"waits\"\n");
        let git = Command::new("git").args(["init", "-q"]).current_dir(at.join(work)).status().expect("git starts");
        assert!(git.success());
        let computer = shared::computer(&at.join("home"), &at);
        Place { computer, work: WorkingCopy::at(&at.join(work)).expect("a working copy"), folder }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("it is there").join(name)
    }

    fn grant(&self, settings: &Value, program: &Path) -> Result<Policy> {
        let settings = settings.as_object().expect("a table");
        let agent = agent::named("").expect("the usual one");
        let protected = reach::protected(settings, &PROTECTED)?;
        let (routine, me, questions) = (routine(), 7, &QUESTIONS);
        let reach =
            Reach { agent: agent.as_ref(), settings, protected: &protected, program, routine: &routine, tag: "today", me, questions };
        reach.grant(&self.computer, &self.work)
    }

    fn beside(&self, name: &str) -> Value {
        serde_json::from_str(&fs::read_to_string(self.path("state/runs/x").join(name)).expect("the runner wrote it")).expect("JSON")
    }

    fn command(&self, program: &str) -> Command {
        let mut command = Command::new(program);
        command.env_clear().envs([("PATH", "/usr/bin:/bin"), ("LANG", "C.UTF-8"), ("PULSAR_CAN", "code")]);
        command.envs([("HOME", self.path("home")), ("PULSAR_HOME", self.path("state")), ("PULSAR_CONFIG", self.path("config"))]);
        command.env("TMPDIR", self.path("tmp")).env("PULSAR_SESSION", self.path("state/runs/x/session.json"));
        command.current_dir(self.work.folder()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        command
    }

    /// The exit code of a program that gets this text, and what it said.
    fn says(&self, words: &[String], input: &str) -> (Option<i32>, String, String) {
        let mut child = self.command(&words[0]).args(&words[1..]).spawn().expect("it starts");
        let _ = child.stdin.take().expect("a pipe").write_all(input.as_bytes()); // it need not read all
        let done = child.wait_with_output().expect("it ends");
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (done.status.code(), text(&done.stdout), text(&done.stderr))
    }
}

fn routine() -> Routine {
    let agent = json!({"id": "demo-ann", "agent": "ann", "can": "review", "repo": "demo", "url": "https://github.com/acme/demo.git",
                       "target": "agents/pulsar/main", "max_tasks": 3, "effort": "high"});
    Routine(agent.as_object().cloned().expect("a table"))
}

fn settings() -> Value {
    json!({
        "sandbox": {"bash_sandbox": true, "allowed_domains": ["github.com", "pypi.org"], "deny_read": ["~", "/srv/keys"],
                    "allow_read": ["~/.cargo/bin", "~/.config/git"], "allow_write": ["~/data", "~/.cache/uv", "~/.cargo/registry"]},
        "protect": {"paths": ["GOALS.md", "deploy/", "/srv/x", "~/y/z", "../up/x", "not/there"]},
        "trust": {"people": ["Bob:12", "eve", "two words", "x:0"], "control": ["Carol"], "bots": ["Renovate[bot]", "nobot"]},
        "identity": {"github_app": "pulsar-acme"}, "review": {"scope": "all"}, "limits": {"free_gb": 2, "run_gb": -1.0},
    })
}

fn set(value: &Value) -> BTreeSet<String> {
    value.as_array().expect("a list").iter().map(|one| one.as_str().expect("a text").to_string()).collect()
}

/// `fixed/reach.json` has what Python let a session reach for the same two settings, at commit 76a505a.
#[test]
fn a_session_reaches_the_same_as_with_the_version_before() {
    let place = Place::new();
    let program = place.path("program/bin/pulsar");
    fs::create_dir_all(program.parent().expect("a folder")).expect("a folder");
    fs::write(&program, "").expect("a program");
    let root = place.path("").display().to_string();
    let root = root.trim_end_matches('/');
    let slug: String = root.chars().map(|sign| if sign.is_ascii_alphanumeric() { sign } else { '-' }).collect();
    let uid = rustix::process::getuid().as_raw().to_string();
    let fixed = include_str!("fixed/reach.json").replace("@ROOT@", root).replace("@SLUG@", &slug).replace("@UID@", &uid);
    let fixed: Vec<Value> = serde_json::from_str(&fixed).expect("JSON");
    assert_eq!(fixed.len(), 2);
    for (settings, mut theirs) in [settings(), json!({})].into_iter().zip(fixed) {
        // One difference, on purpose: where `deny_read` is left out, the home folder is hidden as the template says.
        if settings.get("sandbox").is_none() {
            for list in ["/policy/deny_read", "/reads/hidden"] {
                theirs.pointer_mut(list).and_then(Value::as_array_mut).expect("a list").push("~".into());
            }
        }
        // One more, on purpose: the folder for the scratch folders of the session's tasks.
        let tasks = Value::from(place.path("state/runs/x/tasks").display().to_string());
        for list in ["/policy/allow_write", "/policy/allow_read", "/reads/opened"] {
            theirs.pointer_mut(list).and_then(Value::as_array_mut).expect("a list").push(tasks.clone());
        }
        let ours = place.grant(&settings, &program).expect("a policy");
        let (reads, mut note) = (place.beside("reads.json"), place.beside("session.json"));
        let policy = &theirs["policy"];
        for (name, list) in [
            ("domains", &ours.domains),
            ("allow_write", &ours.allow_write),
            ("deny_read", &ours.deny_read),
            ("allow_read", &ours.allow_read),
            ("deny_write", &ours.deny_write),
            ("private", &ours.private),
        ] {
            assert_eq!(set(&json!(list)), set(&policy[name]), "{name}");
        }
        assert_eq!(set(&reads["opened"]), set(&theirs["reads"]["opened"]));
        // Python left out a temporary folder that is not there yet. The first session after a start of the computer makes it,
        // and could read there what the next ones put into it.
        let temporary: BTreeSet<String> =
            agent::named("").expect("the usual one").shared_temp().iter().map(|path| path.display().to_string()).collect();
        assert_eq!(set(&reads["hidden"]), &set(&theirs["reads"]["hidden"]) | &temporary);

        for note in [&mut note, &mut theirs["note"]] {
            for limit in ["free_gb", "run_gb"] {
                note[limit] = json!(note[limit].as_f64()); // 2 and 2.0
            }
        }
        assert_eq!(note, theirs["note"]);
    }
    assert!(place.beside("session.json")["protect"].as_array().is_some_and(Vec::is_empty), "the second settings are the ones there");
}

#[test]
fn what_no_session_may_get_starts_none_and_is_named() {
    let place = Place::new();
    let grant = |sandbox: Value| place.grant(&json!({"sandbox": sandbox}), Path::new("/opt/pulsar"));
    let fault = grant(json!({"allow_read": ["~/.ssh", "~/data"], "allow_write": ["~/.cargo/bin", "/"]})).expect_err("three").to_string();
    for (list, path) in [("allow_read", "~/.ssh"), ("allow_write", "~/.cargo/bin"), ("allow_write", "/")] {
        let line =
            fault.lines().find(|line| line.contains(&format!("sandbox.{list}: {path} "))).unwrap_or_else(|| panic!("{path}: {fault}"));
        assert!(line.contains("opens "), "without a reason: {line}");
    }
    assert!(!fault.contains("~/data"), "{fault}");
    for off in [json!(false), json!("true"), json!(1), Value::Null] {
        assert!(grant(json!({"bash_sandbox": off})).is_err_and(|fault| fault.to_string().contains("bash_sandbox")), "{off}");
    }
    for name in ["allow_read", "allow_write", "deny_read", "allowed_domains"] {
        assert!(grant(json!({name: "~/data"})).is_err(), "{name} is no list");
    }
    for name in ["sandbox", "protect", "trust", "limits"] {
        assert!(place.grant(&json!({name: 1}), Path::new("/opt/pulsar")).is_err(), "{name} is no table");
    }
    assert!(place.grant(&json!({"protect": {"paths": [1]}}), Path::new("/opt/pulsar")).is_err());
    assert!(!place.path("state/runs/x/reads.json").exists(), "nothing is written for a session that does not start");
}

/// A call of a tool, as the coding agent hands it to a guard.
fn call(tool: &str, input: &Value, work: &Path) -> String {
    json!({"hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input, "cwd": work}).to_string()
}

#[test]
fn the_guards_hold_what_the_runner_wrote() {
    let place = Place::new();
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_pulsar"));
    let guards = place.grant(&settings(), &rust).expect("a policy").guards;
    let ours: Vec<Vec<String>> = guards.iter().map(|guard| guard.command.clone()).collect();
    let names: Vec<&str> = ours.iter().map(|words| words[1].as_str()).collect();
    assert_eq!(names, ["role-guard", "login-guard", "session-guard"]);
    assert!(ours.iter().all(|words| words[0] == rust.display().to_string() && words[2] == place.work.folder().display().to_string()));

    let cache = place.path("state/runs/x/cache");
    let checks = Checks::new(vec!["make test".into(), "[ -f a ] || { echo 'no a' && exit 1; }".into()], &cache).expect("two checks");
    let at = |name: &str| json!({"file_path": place.path(name)});
    let mut table = vec![
        ("Read", at("state/runs/x/work/GOALS.md"), true),
        ("Read", at("home/.claude/.credentials.json"), false),
        ("Read", at("home/notes"), false),
        ("Read", at("home/.cargo/bin/cargo"), true),
        ("Read", at("config/demo.app.pem"), false),
        ("Edit", at("state/runs/x/work/src/a"), true),
        ("Edit", at("state/runs/x/work/GOALS.md"), false),
        ("Edit", at("state/runs/x/work/deploy/run.sh"), false),
        ("Edit", at("state/runs/x/work/.claude/settings.json"), false),
        ("Bash", json!({"command": "git push origin HEAD"}), false),
    ];
    // What `verify` asks for: the guards read the command of the check in it.
    table.extend(checks.typed().into_iter().map(|line| ("Bash", json!({"command": line}), true)));
    let hostile = Checks::new(vec!["git push origin HEAD".into()], &cache).expect("a check");
    table.push(("Bash", json!({"command": hostile.typed()[0]}), false));
    let policy = guards;
    for (tool, input, passes) in &table {
        let kind = match *tool {
            "Read" => Kind::Read,
            "Edit" => Kind::Edit,
            _ => Kind::Command,
        };
        let see = ours.iter().zip(&policy).filter(|(_, guard)| guard.kinds.contains(&kind));
        let codes: Vec<_> = see.map(|(words, _)| place.says(words, &call(tool, input, place.work.folder()))).collect();
        let known = codes.iter().all(|(code, _, _)| matches!(code, Some(0 | 2)));
        assert!(known && codes.iter().all(|(code, _, _)| *code == Some(0)) == *passes, "{tool} {input}: {codes:?}");
    }
}

#[test]
fn a_session_without_its_note_does_nothing() {
    let place = Place::new();
    let rust = PathBuf::from(env!("CARGO_BIN_EXE_pulsar"));
    let guards = place.grant(&settings(), &rust).expect("a policy").guards;
    for name in ["session.json", "reads.json"] {
        fs::remove_file(place.path("state/runs/x").join(name)).expect("it was written");
    }
    let read = call("Read", &json!({"file_path": place.work.folder().join("GOALS.md")}), place.work.folder());
    let login = guards.iter().find(|guard| guard.command[1] == "login-guard").expect("it is one of them");
    assert_eq!(place.says(&login.command, &read).0, Some(2));
    let bash = call("Bash", &json!({"command": "ls"}), place.work.folder());
    let refused = guards.iter().any(|guard| place.says(&guard.command, &bash).0 == Some(2));
    assert!(refused, "no guard missed the note");
}

/// `the_sandbox_hides_the_copy_of_the_state_and_the_page_setup`.
#[test]
fn the_copy_of_the_state_and_the_page_setup_are_hidden_from_a_session() {
    let place = Place::new();
    let program = PathBuf::from(env!("CARGO_BIN_EXE_pulsar"));
    let policy = place.grant(&settings(), &program).expect("a policy");
    let reads = place.beside("reads.json");
    for secret in [place.computer.state.join("page/acme-pulsar-state"), place.computer.config.join("page.json")] {
        let holds = |folder: &str| secret.starts_with(folder);
        assert!(policy.deny_read.iter().any(|folder| holds(folder)), "{secret:?} {:?}", policy.deny_read);
        assert!(!policy.allow_read.iter().any(|folder| holds(folder)), "{secret:?} {:?}", policy.allow_read);
        assert!(set(&reads["hidden"]).iter().any(|folder| holds(folder)), "{secret:?} {reads}");
        assert!(!set(&reads["opened"]).iter().any(|folder| holds(folder)), "{secret:?} {reads}");
    }
}

/// Settings that leave a table on safety out give a session no more than the template of a new repository does.
#[test]
fn a_missing_setting_gives_no_more_than_the_template() {
    let template = base::tables::parse(include_str!("../../../templates/pulsar/config.toml")).expect("the template");
    let template = Value::Object(template);
    let place = Place::new();
    let program = place.path("program/bin/pulsar");
    fs::create_dir_all(program.parent().expect("a folder")).expect("a folder");
    fs::write(&program, "").expect("a program");
    let given = |settings: &Value| {
        let policy = place.grant(settings, &program).expect("a policy");
        (policy, place.beside("session.json"))
    };
    let (usual, usual_note) = given(&template);
    for table in ["sandbox", "protect", "review"] {
        let mut without = template.clone();
        without.as_object_mut().expect("a table").remove(table).expect("the template has it");
        let (policy, note) = given(&without);
        let all = |list: &[String]| list.iter().cloned().collect::<BTreeSet<_>>();
        assert!(all(&policy.domains).is_subset(&all(&usual.domains)), "{table}: domains");
        assert!(all(&policy.allow_read).is_subset(&all(&usual.allow_read)), "{table}: allow_read");
        assert!(all(&policy.allow_write).is_subset(&all(&usual.allow_write)), "{table}: allow_write");
        assert!(all(&policy.deny_read).is_superset(&all(&usual.deny_read)), "{table}: deny_read");
        assert_eq!((&note["protect"], &note["scope"]), (&usual_note["protect"], &usual_note["scope"]), "{table}");
    }
}
