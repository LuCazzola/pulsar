//! Refusals that Python's tests expect and that no case asked of the Rust program (#205).
//!
//! Each case asks what the test in Python asks, so it passes on both programs.
use std::path::{Path, PathBuf};

use contract::github::{bot, owner, stranger};
use contract::stage::{Pull, Stage, TARGET, config, does, refused};
use contract::world::{ACME, BOB, CONFIG};
use contract::{World, program, world};
use serde_json::{Value, json};

const SETTINGS: &str = ".skills/pulsar/config.toml";

/// The lines of `pulsar doctor` that have each of these words.
fn doctor(world: &World, words: &[&str]) -> Vec<String> {
    let ran = world.pulsar(&["doctor", "."]);
    let items = ran.lines_with(words).into_iter().filter(|line| ["pass  ", "FAIL  ", "note  "].iter().any(|word| line.starts_with(word)));
    items.map(str::to_string).collect()
}

/// Entries of `[trust]` that are no login trust nobody, and doctor names each. A name without an id, which GitHub does not
/// know, is told.
#[test]
fn doctor_names_each_entry_of_trust_that_counts_for_nobody() {
    let trust = r#"[trust]
people = ["alice", "alice:", "alice:x", "alice:02", "alice:2:3", ":2", "ali ce", "", ["carol"]]
control = ["bob:x"]
"#;
    let world = world!(&format!("{CONFIG}{trust}"));
    let wrong = doctor(&world, &["FAIL  the names in `[trust]`"]);
    for entry in ["alice:", "alice:x", "alice:02", "alice:2:3", ":2", "ali ce", "", "[\"carol\"]"] {
        // Python quotes an entry its own way.
        let named = |line: &String| line.contains(&format!("not `{entry}`, which trusts nobody"));
        assert!(program::is_python() || wrong.iter().any(named), "{entry}: {wrong:?}");
    }
    assert!(wrong.iter().any(|line| line.contains("`control`") && line.contains("bob:x")), "{wrong:?}");
    assert_eq!(wrong.len(), 9, "{wrong:?}");
    let trusted = doctor(&world, &["whose issues and answers the agents take"]);
    assert!(trusted.len() == 1 && trusted[0].starts_with("pass") && trusted[0].ends_with("the owner, the agents, alice"), "{trusted:?}");
    assert_eq!(doctor(&world, &["note  the account alice in `[trust]`"]).len(), 1);
}

/// A number is no login, though its text has the form of one, and a text is no list, though it names one login.
#[test]
fn doctor_trusts_no_number_and_no_text_in_place_of_a_list() {
    let world = world!(&format!("{CONFIG}[trust]\npeople = \"alice\"\ncontrol = [2]\n"));
    // Python names the number, and says nothing of a text that has the form of a login.
    let wrong = doctor(&world, &["FAIL  the names in `[trust]`"]);
    assert_eq!(wrong.len(), if program::is_python() { 1 } else { 2 }, "{wrong:?}");
    let trusted = doctor(&world, &["whose issues and answers the agents take"]);
    assert!(trusted.len() == 1 && trusted[0].ends_with("the owner, the agents"), "{trusted:?}");
    let controls = doctor(&world, &["who controls pulsar from the page"]);
    assert!(controls.len() == 1 && controls[0].ends_with("the owner"), "{controls:?}");
}

#[test]
fn doctor_says_that_no_session_gets_a_place_that_the_settings_open() {
    let item = "no session gets a place with tools, keys or start-up files";
    let world = world!();
    assert!(doctor(&world, &[item])[0].starts_with("pass"));
    let opened = CONFIG.replace("bash_sandbox = true\n", "bash_sandbox = true\nallow_write = [\"~/.bashrc\"]\n");
    world.merge(ACME, &[(SETTINGS, &opened)]);
    let line = doctor(&world, &[item]);
    assert!(line.len() == 1 && line[0].starts_with("FAIL") && line[0].contains("~/.bashrc"), "{line:?}");
}

/// The sync says which place is opened, also after the person accepted these very settings: it is no matter of a yes.
#[test]
fn a_sync_refuses_settings_that_open_a_forbidden_place_for_that_reason() {
    let world = world!();
    world.sync();
    let opened = "bash_sandbox = true\nallow_write = [\"~/.bashrc\", \"~/data\"]\nallow_read = [\"~/.ssh\"]\n";
    world.merge(ACME, &[(SETTINGS, &CONFIG.replace("bash_sandbox = true\n", opened))]);
    for accepted in [false, true] {
        if accepted {
            world.at_terminal(&["accept"], "y\n");
        }
        let ran = world.pulsar(&["sync"]);
        let said = format!("{}{}", ran.out, ran.err);
        assert_eq!(ran.code, Some(1), "{said}");
        assert!(said.contains("~/.bashrc opens a file that starts programs") && said.contains("~/.ssh opens a login or a key"), "{said}");
    }
}

#[test]
fn set_refuses_a_value_and_an_agent_that_are_none() {
    let world = world!().with_reporter();
    world.sync();
    let json_of = |args: &[&str]| {
        let ran = world.pulsar(args);
        let answer: Value = serde_json::from_str(&ran.out).unwrap_or_else(|error| panic!("{error}: {ran:?}"));
        (ran.code, answer)
    };
    let (code, answer) = json_of(&["set", "morning.schedule", "sometimes", "--json"]);
    assert_eq!((code, &answer["ok"]), (Some(1), &json!(false)), "{answer}");
    assert!(answer["error"].as_str().is_some_and(|said| said.contains("not a systemd calendar")), "{answer}");
    let ran = world.pulsar(&["set", "morning.other.model", "opus"]);
    assert_eq!(ran.code, Some(1), "{ran:?}");
    assert!(ran.err.contains("does not run an agent 'other'"), "{ran:?}");
    assert!(!std::fs::read_to_string(world.path("config/demo.toml")).unwrap_or_default().contains("other"));
    let (code, answer) = json_of(&["set", "morning.schedule", "Tue 03:00", "--json"]);
    assert_eq!((code, &answer["ok"]), (Some(0), &json!(true)), "{answer}");
}

#[test]
fn a_session_that_plans_writes_no_milestone() {
    let mut world = world!();
    let text = "# Login works\nShort: Login\nPlain: People can sign in.\nDue: 2099-03-01\n\nA user can log in.\n\n\
                ## Done when\n- `pytest tests/login` passes\n\n## In scope\n- The form\n";
    world.write("demo/m.md", text);
    let written =
        |world: &World| world.github.requests().iter().filter(|call| call.method == "POST" && call.path.ends_with("/milestones")).count();
    world.set("PULSAR_CAN", "plan");
    let ran = world.pulsar(&["milestone", "create", "m.md"]);
    assert_eq!((ran.code, written(&world)), (Some(1), 0), "{ran:?}");
    assert!(ran.err.contains("milestones are the owner's"), "{ran:?}");
    world.set("PULSAR_CAN", "");
    let ran = world.pulsar(&["milestone", "create", "m.md"]);
    assert_eq!((ran.code, written(&world)), (Some(0), 1), "{ran:?}");
}

#[test]
fn a_pull_request_of_a_fork_is_no_setting_that_waits() {
    let world = world!().with_reporter();
    world.sync();
    let stage = Stage::on(world);
    let changed = CONFIG.replace("[limits]", "[review]\nscope = \"all\"\n[limits]");
    let sha = stage.commit("faster", "main", SETTINGS, &changed);
    let pull = |number: u64, from: u64| {
        json!({"number": number, "title": format!("PR {number}"), "user": owner(), "state": "open",
               "html_url": format!("https://github.com/acme/demo/pull/{number}"),
               "head": {"sha": sha, "ref": "faster", "repo": {"id": from}}, "base": {"ref": "main", "repo": {"id": 10}}})
    };
    stage.world.github.answer("GET /repos/acme/demo/pulls", 200, json!([pull(4, 10), pull(5, 77)]));
    let ran = stage.world.pulsar(&["status", "demo"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("not in use yet, #4 is not merged"), "{ran:?}");
    assert!(!ran.out.contains("#5"), "{ran:?}");
}

/// Outside a session the runner takes the names of the accepted settings. A merge by somebody else trusts nobody new.
#[test]
fn who_is_trusted_is_what_this_computer_accepted() {
    let bob = json!({"login": "bob", "id": 2, "type": "User"});
    let trusts = |name: &str| format!("{CONFIG}[trust]\npeople = [\"{name}\"]\n");
    let stage = Stage::on(world!(&trusts("bob")));
    stage.world.sync();
    stage.world.merge(BOB, &[(SETTINGS, &trusts("mallory"))]);
    for (number, user, shown) in [(5, bob, true), (6, stranger(), false)] {
        stage.issue(number, user, &[]);
        stage.comments(number, &[]);
        let ran = stage.world.pulsar(&["issue", &number.to_string()]);
        let said = format!("{}{}", ran.out, ran.err);
        assert_eq!((said.contains("the body"), said.contains("NOT TRUSTED")), (shown, !shown), "#{number}: {ran:?}");
    }
}

#[test]
fn doctor_finds_no_lock_without_the_key_of_the_app() {
    let world = world!();
    assert!(doctor(&world, &["a lock on main"])[0].starts_with("pass"));
    std::fs::remove_file(world.path("config/demo.app.pem")).expect("the key of the app");
    let line = doctor(&world, &["a lock on main"]);
    assert!(line.len() == 1 && line[0].starts_with("FAIL  a lock on main: none"), "{line:?}");
}

/// The policy that the coding agent got: folders of the program's own list are closed, whatever `[protect]` says, `.git/commondir`
/// too, and no place that it may read or write holds the caches that the setup fills.
#[test]
fn a_session_cannot_write_the_protected_folders_or_the_caches_of_the_setup() {
    let protect = "[protect]\npaths = [\".claude/\", \"conftest.py\", \"deploy/\"]\n";
    let world = world!(&format!("{CONFIG}{protect}")).with_reporter();
    let files = [(".claude/hooks/x.sh", "x\n"), ("conftest.py", "x\n"), (".skills/pulsar/hooks/guard.py", "x\n")];
    world.merge(ACME, &files);
    world.sync();
    let ran = world.pulsar(&["run", "demo-reporter"]);
    let session = world.sessions().pop().unwrap_or_else(|| panic!("no session: {ran:?}"));
    let work = PathBuf::from(session["work"].as_str().expect("its folder"));
    let sandbox = &session["settings"]["sandbox"]["filesystem"];
    let list = |name: &str| -> Vec<PathBuf> {
        let all = sandbox[name].as_array().unwrap_or_else(|| panic!("no {name}: {sandbox}"));
        let home = |path: &str| path.strip_prefix("~/").map_or_else(|| PathBuf::from(path), |rest| world.path("home").join(rest));
        all.iter().filter_map(Value::as_str).map(home).collect()
    };
    let closed = list("denyWrite");
    for name in [".claude", ".skills/pulsar/hooks", ".git/commondir"] {
        assert!(closed.contains(&work.join(name)), "{name}: {closed:?}");
    }
    assert!(!closed.contains(&work.join("conftest.py")), "git must be able to check out another one: {closed:?}");
    let caches = world.path("state/caches/demo");
    let holds = |path: &Path| caches.starts_with(path) || path.starts_with(&caches);
    let open: Vec<PathBuf> = [list("allowWrite"), list("allowRead")].concat().into_iter().filter(|path| holds(path)).collect();
    assert!(open.is_empty(), "{open:?}");
}

/// What a reviewer's `pulsar merge 9` does with these statuses of the head, the newest first.
#[test]
fn a_merge_needs_the_newest_status_of_the_reviewer_to_be_a_success() {
    let stage = Stage::new(world!(&config()));
    let pull = stage.work(9);
    stage.pulls(&[&pull]);
    let say = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    let verdict = "pulsar verdict 9 --approve --text .pulsar-run/say.md";
    stage.session("reviewer", vec![say, stage.reads(&pull.sha), does(verdict)]);
    let success = stage.sent("POST", &format!("/statuses/{}", pull.sha)).remove(0);
    let in_state = |state: &str| {
        let mut status = success.clone();
        status["state"] = json!(state);
        status["creator"] = bot();
        status
    };
    // GitHub's stand-in leaves the pull request open, so each later merge is asked of it again.
    let merges = || stage.sent("PUT", "/pulls/9/merge").len();
    let approved = merges();
    let statuses = format!("GET /repos/acme/demo/commits/{}/statuses", pull.sha);
    for given in [vec![in_state("failure")], vec![in_state("pending")], vec![in_state("failure"), in_state("success")]] {
        stage.world.github.answer(&statuses, 200, json!(given));
        stage.nothing_from("reviewer", vec![refused("pulsar merge 9")]);
    }
    assert_eq!(merges(), approved);
    stage.world.github.answer(&statuses, 200, json!([in_state("success")]));
    stage.session("reviewer", vec![does("pulsar merge 9")]);
    assert!(merges() > approved);
}

/// Why the guard or the program said no to each call of the last session.
fn reasons(world: &World) -> Vec<String> {
    let session = world.sessions().pop().expect("a session");
    let calls = session["calls"].as_array().expect("its calls");
    calls.iter().map(|call| format!("{} {} {}", call["refusal"], call["result"]["out"], call["result"]["err"])).collect()
}

fn reviewed() -> (Stage, Pull) {
    let stage = Stage::new(world!(&config()));
    let pull = stage.work(9);
    stage.pulls(&[&pull]);
    (stage, pull)
}

#[test]
fn a_decision_names_its_pull_request_by_a_number() {
    let (stage, pull) = reviewed();
    let say = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    let steps =
        vec![say, stage.reads(&pull.sha), refused("pulsar merge $N"), refused("pulsar verdict --approve --text .pulsar-run/say.md")];
    stage.nothing_from("reviewer", steps);
    let said = reasons(&stage.world);
    for reason in &said[said.len() - 2..] {
        assert!(reason.contains("the pull request's number"), "{reason}");
    }
}

/// The code under review writes the copy's git folder, and a branch there can be older than GitHub's. So only a checkout of the
/// whole commit, which the reviewer types, notes it as read.
#[test]
fn a_commit_was_read_when_the_reviewer_named_it_whole() {
    let (stage, pull) = reviewed();
    let (sha, branch) = (&pull.sha, &pull.branch);
    let verdict = "pulsar verdict 9 --send-back --text .pulsar-run/say.md";
    let unread = "did not check that commit out";
    let steps = vec![
        stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass."),
        does(stage.script(&format!("echo {sha} > .git/HEAD"))),
        refused(verdict),
        refused(format!("git checkout --detach origin/{branch}")),
        refused(format!("git switch --detach {branch}")),
        refused(format!("git checkout {}", &sha[..12])),
        does(format!("git checkout {sha} -- src/9.py")),
        does(format!("echo {sha}")),
        does(format!("git show {sha}")),
        refused(verdict),
        does(format!("git fetch origin && git checkout -f --detach {sha}")),
        does(verdict),
    ];
    stage.session("reviewer", steps);
    let said = reasons(&stage.world);
    assert!(said[2].contains(unread) && said[9].contains(unread), "{said:#?}");
    for typed in &said[3..6] {
        assert!(typed.contains(&format!("git checkout --detach {sha}")), "{typed}");
    }
    assert_eq!(stage.sent("POST", &format!("/statuses/{sha}")).len(), 1);
}

#[test]
fn a_link_in_place_of_the_commits_of_a_push_is_not_followed() {
    let stage = Stage::new(world!(&config()));
    let branch = "agents/pulsar/builder/linked";
    // The same request twice: first with a link to a good bundle outside `asks`, then with the bundle itself.
    let script = format!(
        r#"set -e
git switch -q -c {branch} origin/{TARGET}
echo mine > a.txt && git add a.txt && git commit -q -m work
sha=$(git rev-parse HEAD)
git update-ref refs/pulsar/push "$sha"
git bundle create -q "$PWD/.pulsar-run/other.bundle" refs/pulsar/push --not --remotes=origin
mkdir -p .pulsar-run/asks
ask() {{
    printf '{{"do":"push","branch":"{branch}","sha":"%s","was":"","new":true,"force":false,"dry":false}}' "$sha" > ".pulsar-run/asks/$1.part"
    mv ".pulsar-run/asks/$1.part" ".pulsar-run/asks/$1.json"
    for _ in $(seq 400); do
        if [ -f "../answers/$1.json" ]; then cat "../answers/$1.json"; echo; return; fi
        sleep 0.05
    done
    exit 99
}}
linked=$(cat /proc/sys/kernel/random/uuid)
ln -s "$PWD/.pulsar-run/other.bundle" ".pulsar-run/asks/$linked.bundle"
ask "$linked"
git ls-remote origin refs/heads/{branch} | wc -l
honest=$(cat /proc/sys/kernel/random/uuid)
cp .pulsar-run/other.bundle ".pulsar-run/asks/$honest.bundle"
ask "$honest"
"#
    );
    let out = stage.session("builder", vec![does(stage.script(&script))]).remove(0);
    let lines: Vec<&str> = out.lines().filter(|line| !line.is_empty()).collect();
    assert!(lines[0].contains("did not arrive") && lines[0].contains("false"), "{out}");
    assert_eq!(lines[1].trim(), "0", "{out}");
    assert!(!stage.tip(branch).is_empty(), "the honest one arrives: {out}");
}

#[test]
fn the_lists_leave_out_what_others_hold() {
    let stage = Stage::new(world!(&config()));
    let (held, open) = (stage.work(9), stage.work(10));
    stage.pulls(&[&held, &open]);
    let issues = [stage.issue(5, owner(), &["ready-for-agent"]), stage.issue(7, owner(), &["ready-for-agent"])];
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, json!(issues));
    stage.world.lock_elsewhere("issue-5");
    stage.world.lock_elsewhere("pull-9");
    let said = stage.session("builder", vec![does("pulsar issues")]).remove(0);
    assert!(said.contains("Issue 7") && !said.contains("Issue 5"), "{said}");
    assert!(said.contains("another agent works on them: #5"), "{said}");
    let said = stage.session("reviewer", vec![does("pulsar pulls")]).remove(0);
    let line = |number: &str| said.lines().find(|line| line.trim_start().starts_with(number)).unwrap_or_default();
    assert!(line("#9").contains("NOT YOURS to review, another agent reviews it now"), "{said}");
    assert!(!line("#10").is_empty() && !line("#10").contains("NOT YOURS"), "{said}");
}

/// The login of a workflow may not write by itself: a protected branch does not stop a status that it posts.
#[test]
fn doctor_fails_a_workflow_that_may_write_with_a_protected_branch_too() {
    let item = "a workflow gets no login that writes by itself";
    let world = world!();
    let rights = |level: &str| {
        let answer = json!({ "default_workflow_permissions": level });
        world.github.answer("GET /repos/acme/demo/actions/permissions/workflow", 200, answer);
        doctor(&world, &[item])
    };
    assert!(rights("read")[0].starts_with("pass"));
    assert!(rights("write")[0].starts_with("FAIL"));
    world.github.answer("GET /repos/acme/demo/branches/main/protection", 200, json!({"enforce_admins": {"enabled": true}}));
    let line = rights("write");
    assert!(line.len() == 1 && line[0].starts_with("FAIL"), "{line:?}");
}

/// The file in which this computer keeps what it accepted.
const ACCEPTED: &str = "state/setup/demo.accepted.json";

/// That file as it is, with a commit that is not on this computer.
fn of_a_commit_that_is_gone(kept: &str) -> String {
    let mut kept: Value = serde_json::from_str(kept).expect("JSON");
    kept["commit"] = json!("c".repeat(40));
    kept.to_string()
}

#[test]
fn doctor_tells_that_the_accepted_commit_is_gone() {
    let item = "that this computer accepted can be read";
    let world = world!();
    world.sync();
    assert!(doctor(&world, &[item])[0].starts_with("pass"));
    let kept = std::fs::read_to_string(world.path(ACCEPTED)).expect("what was accepted");
    world.write(ACCEPTED, &of_a_commit_that_is_gone(&kept));
    let line = doctor(&world, &[item]);
    assert!(line.len() == 1 && line[0].starts_with("FAIL") && line[0].contains("pulsar accept"), "{line:?}");
}

#[test]
fn a_plain_doctor_starts_no_session() {
    let world = world!();
    let line = doctor(&world, &["the login inside a session"]);
    assert!(line.len() == 1 && line[0].starts_with("note") && line[0].contains("not tested here"), "{line:?}");
    assert_eq!(world.sessions(), Vec::<Value>::new());
}

/// One pass of a constellation of the builder alone, after which the runner looks at what is approved and what ended.
/// While its session runs, the file of what was accepted becomes `given`. After the pass it is `kept` again, or nothing
/// would start.
fn pass_with_accepted(stage: &Stage, given: &str, kept: &str) {
    let team = "description = \"Work.\"\nagents = [\"builder\"]\nschedule = \"*-*-* 02:00:00\"\n";
    stage.world.write("config/demo/constellations/later.toml", team);
    stage.world.sync();
    stage.world.write("given.json", given);
    let put = format!("cp '{}' '{}'", stage.world.path("given.json").display(), stage.world.path(ACCEPTED).display());
    let call = json!({"tool": "Bash", "input": {"command": put}, "inside": true});
    stage.world.plays("builder", json!([{"calls": [call], "report": "Done.\nLeft: nothing."}]));
    let before = stage.world.sessions().len();
    let ran = stage.world.pulsar(&["run", "demo-later"]);
    assert_eq!(stage.world.sessions().len(), before + 1, "{ran:?}");
    stage.world.write(ACCEPTED, kept);
}

/// A reviewer approved #9, and GitHub's stand-in leaves it open, so each later pass is asked to merge it.
fn approved() -> (Stage, String) {
    let (stage, pull) = reviewed();
    let say = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    let verdict = "pulsar verdict 9 --approve --text .pulsar-run/say.md";
    stage.session("reviewer", vec![say, stage.reads(&pull.sha), does(verdict)]);
    let mut status = stage.sent("POST", &format!("/statuses/{}", pull.sha)).remove(0);
    status["creator"] = bot();
    stage.world.github.answer(&format!("GET /repos/acme/demo/commits/{}/statuses", pull.sha), 200, json!([status]));
    let kept = std::fs::read_to_string(stage.world.path(ACCEPTED)).expect("what was accepted");
    (stage, kept)
}

#[test]
fn a_damaged_file_of_accepted_settings_merges_nothing() {
    let (stage, kept) = approved();
    let merges = || stage.sent("PUT", "/pulls/9/merge").len();
    let before = merges();
    pass_with_accepted(&stage, "[]", &kept);
    assert_eq!(merges(), before);
    pass_with_accepted(&stage, &kept, &kept);
    assert!(merges() > before, "with the file as it was, the pass merges");
}

#[test]
fn a_pass_deletes_no_branch_when_the_accepted_commit_is_gone() {
    let (stage, pull) = reviewed();
    let kept = std::fs::read_to_string(stage.world.path(ACCEPTED)).expect("what was accepted");
    let ended = json!({"number": pull.number, "node_id": "P_9", "title": "x", "user": bot(), "state": "closed",
                       "head": {"ref": pull.branch, "sha": pull.sha, "repo": {"id": 10}}, "base": {"ref": TARGET, "repo": {"id": 10}}});
    stage.world.github.answer("GET /repos/acme/demo/pulls", 200, json!([ended]));
    stage.world.github.answer("GET /repos/acme/demo/pulls?state=open&per_page=100&page=1", 200, json!([]));
    pass_with_accepted(&stage, &of_a_commit_that_is_gone(&kept), &kept);
    assert_eq!(stage.tip(&pull.branch), pull.sha);
    pass_with_accepted(&stage, &kept, &kept);
    assert_eq!(stage.tip(&pull.branch), "", "with the commit that was accepted, the pass deletes it");
}
