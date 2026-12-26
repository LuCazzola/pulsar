//! Checks of the former shell suite of the runner that no other case covered: what a run refuses, waits for and tells,
//! and the workflow that posts the status on the owner's own pull requests.
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use contract::world::{ACME, CONFIG};
use contract::{World, json_file, program, world};
use serde_json::{Value, json};

const SETTINGS: &str = ".skills/pulsar/config.toml";

/// Agents that may write code, in a repository whose timers are there.
fn team(config: &str, agents: &[&str], constellations: &[(&str, &str)]) -> World {
    let world = world!(config);
    for name in agents {
        world.agent(name, "code");
    }
    for (name, table) in constellations {
        world.constellation(name, table);
    }
    world.sync();
    world
}

fn zoe() -> World {
    team(CONFIG, &["zoe"], &[("squad", "agents = [\"zoe\"]\n")])
}

fn last(world: &World, id: &str) -> Value {
    world.runs(id).pop().unwrap_or_else(|| panic!("{id} has no record"))
}

/// A session that lasts until the case writes the file `go`.
fn held(world: &World) -> Value {
    let command = format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display());
    json!({"report": "Did it.", "calls": [{"tool": "Bash", "input": {"command": command}}]})
}

#[test]
fn a_session_on_another_account_changes_no_timer_and_is_told() {
    let mut world = zoe();
    let other = world.path("home/.claude-personal");
    fs::create_dir_all(&other).expect("another account");
    world.set("CLAUDE_CONFIG_DIR", &other.display().to_string());
    let ran = world.pulsar(&["sync"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let note = format!("this session uses the Claude account in {}", other.display());
    assert!(format!("{}{}", ran.out, ran.err).contains(&note), "{ran:?}");
    for unit in fs::read_dir(world.path("units")).expect("the units") {
        let text = fs::read_to_string(unit.expect("a unit").path()).expect("its text");
        assert!(!text.contains("CLAUDE_CONFIG_DIR"), "{text}");
    }
}

#[test]
fn a_session_that_could_not_work_is_blocked_and_no_success() {
    let world = zoe();
    world.plays("zoe", json!([{"report": "blocked: gh has no login (HTTP 401)."}]));
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert!(ran.out.contains("demo-zoe: blocked"), "{ran:?}");
    assert_eq!(last(&world, "demo-zoe")["outcome"], "blocked");
    let list = world.pulsar(&["list"]);
    assert!(!list.lines_with(&["demo-zoe", "last: blocked"]).is_empty(), "{list:?}");
}

#[test]
fn a_report_that_is_a_link_is_not_read() {
    let world = zoe();
    world.write("secret", "GH_TOKEN=of-the-owner");
    let link = format!("ln -sf '{}' .pulsar-run/report.md", world.path("secret").display());
    world.plays("zoe", json!([{"calls": [{"tool": "Bash", "input": {"command": link}, "inside": true}]}]));
    let ran = world.pulsar(&["run", "demo-zoe"]);
    let [session] = &world.sessions()[..] else { panic!("one session: {ran:?}") };
    assert_eq!(session["calls"][0]["result"]["ok"], true, "no link was made: {session}");
    assert!(!format!("{}{}", ran.out, ran.err).contains("of-the-owner"), "{ran:?}");
    for run in fs::read_dir(world.path("state/runs/demo-zoe")).expect("the runs") {
        let run = run.expect("a run").path();
        for name in ["meta.json", "report.md"] {
            let text = fs::read_to_string(run.join(name)).unwrap_or_default();
            assert!(!text.contains("of-the-owner"), "{name}: {text}");
        }
    }
}

#[test]
fn a_session_that_was_ended_while_a_background_task_ran_is_taken_up_again() {
    let world = zoe();
    fs::create_dir_all(world.path("other")).expect("a folder");
    let real = fs::read_link(world.path("bin/claude")).expect("the stand-in");
    symlink(real, world.path("other/claude")).expect("the stand-in under another path");
    let (flag, real) = (world.path("background"), world.path("other/claude"));
    world.program(
        "claude",
        &format!(
            "case \" $* \" in *' -p '*) if [ -e '{flag}' ]; then rm '{flag}'; \
             echo 'Background tasks still running 10m after the last turn (subagent); stopping them.' >&2; fi;; esac\n\
             exec '{real}' \"$@\"",
            flag = flag.display(),
            real = real.display()
        ),
    );
    world.write("background", "");
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("demo-zoe: cut"), "{ran:?}");
    assert!(world.path("state/resume/demo-zoe.json").is_file(), "no note of the cut session: {ran:?}");
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert!(ran.out.contains("demo-zoe: success"), "{ran:?}");
    assert_eq!(world.sessions().last().expect("a session")["resumed"], true, "{ran:?}");
    assert!(!world.path("state/resume/demo-zoe.json").exists(), "{ran:?}");
}

#[test]
fn a_conflict_stops_the_sync_and_names_the_file() {
    let world = zoe();
    world.git(&["fetch", "-q", "origin"], "");
    world.git(&["checkout", "-q", "-b", "side", "origin/agents/pulsar/main"], "");
    world.write("demo/README.md", "# the agent\n");
    world.git(&["commit", "-q", "-a", "-m", "agent work"], "");
    world.git(&["push", "-q", "origin", "side:agents/pulsar/main"], "");
    world.git(&["checkout", "-q", "main"], "");
    world.merge(ACME, &[("README.md", "# the owner\n")]);
    let ran = world.pulsar(&["sync"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(format!("{}{}", ran.out, ran.err).contains("cannot take `main`: both changed README.md"), "{ran:?}");
}

#[test]
fn the_page_is_told_of_one_agent_that_did_not_start_and_forgets_it() {
    let world = zoe();
    let trouble = || fs::read_to_string(world.path("state/page/demo/trouble.json")).unwrap_or_default();
    let key = world.path("config/demo.app.pem");
    fs::rename(&key, world.path("away")).expect("the key");
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(trouble().contains("The zoe did not start"), "{}: {ran:?}", trouble());
    fs::rename(world.path("away"), &key).expect("the key");
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(!trouble().contains("did not start"), "{}", trouble());
}

#[test]
fn the_setup_command_does_not_run_before_the_app_is_known() {
    let config = format!("{CONFIG}[environment]\nsetup = \"echo built\"\nsetup_roles = [\"code\"]\n");
    let world = team(&config, &["zoe"], &[("squad", "agents = [\"zoe\"]\n")]);
    // Each box that is not the smallest one of the preflight is noted. The setup command runs in one.
    let boxed = world.path("boxed");
    world.program("bwrap", &format!("for last; do :; done; [ \"$last\" = true ] && exit 0; : > '{}'; exit 97", boxed.display()));
    let key = world.path("config/demo.app.pem");
    fs::rename(&key, world.path("away")).expect("the key");
    for id in ["demo-zoe", "demo-squad"] {
        let ran = world.pulsar(&["run", id]);
        assert_ne!(ran.code, Some(0), "{ran:?}");
        assert!(!boxed.exists(), "the setup command ran: {ran:?}");
    }
    fs::rename(world.path("away"), &key).expect("the key");
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert!(boxed.exists(), "the case does not see the setup command: {ran:?}");
}

#[test]
fn one_session_of_a_run_that_goes_on_does_not_start_on_files_of_a_later_pulsar() {
    let world = team(CONFIG, &["zoe", "max"], &[("squad", "agents = [\"zoe\", \"max\"]\n")]);
    world.plays("zoe", json!([held(&world)]));
    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the first session", || world.sessions().len() == 1);
    // A later pulsar is told by a setting on safety that this one does not know, and not by a number.
    world.merge(ACME, &[(SETTINGS, &CONFIG.replace("[sandbox]\n", "[sandbox]\nof_a_later_pulsar = true\n"))]);
    world.write("go", "");
    let ran = run.end();
    assert_eq!(world.worked(), ["zoe"], "{ran:?}");
    let logs = world.pulsar(&["logs", "demo-max", "-n", "1"]);
    assert!(logs.out.contains("of_a_later_pulsar"), "{logs:?} after {ran:?}");
    // Nor does the next run start at all.
    let ran = world.pulsar(&["run", "demo-squad"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(ran.err.contains("of_a_later_pulsar") && ran.err.contains("pulsar update"), "{ran:?}");
    assert_eq!(world.worked(), ["zoe"], "{ran:?}");
}

#[test]
fn state_is_not_published_by_default() {
    let world = zoe();
    let ran = world.pulsar(&["publish", "demo"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("demo: state off"), "{ran:?}");
}

#[test]
fn an_agent_session_cannot_approve() {
    let mut world = zoe();
    let sha = "a".repeat(40);
    let pull = json!({"number": 7, "title": "A change", "head": {"sha": sha, "ref": "mine"}, "base": {"ref": "main"}});
    world.github.answer("GET /repos/acme/demo/pulls/7", 200, pull);
    let posted =
        |world: &World| world.github.requests().iter().filter(|asked| asked.path.contains("/statuses/") && asked.method == "POST").count();
    world.set("PULSAR_CAN", "review");
    let ran = world.pulsar(&["approve", "7"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(ran.err.contains("an agent session does not approve"), "{ran:?}");
    assert_eq!(posted(&world), 0);
}

#[test]
fn an_agent_at_work_elsewhere_is_waited_for_and_a_stop_ends_the_wait() {
    let world = team(CONFIG, &["zoe", "max"], &[("alone", "agents = [\"zoe\"]\n"), ("squad", "agents = [\"zoe\", \"max\"]\n")]);
    world.plays("zoe", json!([held(&world), {"report": "Did it."}]));
    world.plays("max", json!([{"report": "Did it."}]));
    let waits = || {
        let note = world.path("state/active/demo-squad.json");
        note.is_file() && json_file(&note).to_string().contains("\"waits\":true")
    };
    let held_run = world.start(&["run", "demo-alone"]);
    world.wait_for("the session of the other constellation", || world.sessions().len() == 1);

    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the wait for zoe", waits);
    let stopped = world.pulsar(&["stop", "squad"]);
    assert_eq!(stopped.code, Some(0), "{stopped:?}");
    let ran = run.end();
    assert_eq!(world.sessions().len(), 1, "the stop did not end the wait: {ran:?}");

    let run = world.start(&["run", "demo-squad"]);
    world.wait_for("the wait for zoe", waits);
    world.write("go", "");
    let (first, ran) = (held_run.end(), run.end());
    assert_eq!((first.code, ran.code), (Some(0), Some(0)), "{first:?} {ran:?}");
    assert!(!ran.lines_with(&["zoe", "waits"]).is_empty(), "{ran:?}");
    assert_eq!(world.worked(), ["zoe", "zoe", "max"], "{ran:?}");
}

#[test]
fn nothing_is_synced_or_run_with_a_sandbox_that_is_not_verified() {
    let world = zoe();
    world.merge(ACME, &[(SETTINGS, &CONFIG.replace("verified = \"2026-12-24\"", "verified = \"\""))]);
    let synced = world.pulsar(&["sync"]);
    assert_ne!(synced.code, Some(0), "{synced:?}");
    for id in ["demo-zoe", "demo-squad"] {
        let ran = world.pulsar(&["run", id]);
        let said = format!("{}{}", ran.out, ran.err);
        assert_ne!(ran.code, Some(0), "{ran:?}");
        assert!(said.contains("sync failed, nothing ran: ") && said.contains("the checks did not pass on this computer"), "{ran:?}");
    }
    assert!(world.sessions().is_empty());
}

#[test]
fn without_a_terminal_and_an_app_the_command_says_where_to_make_it() {
    let world = zoe();
    for file in ["config/demo.app.pem", "config/demo.app.env"] {
        fs::remove_file(world.path(file)).expect("it was there");
    }
    let ran = world.pulsar(&["app"]);
    assert_ne!(ran.code, Some(0), "{ran:?}");
    assert!(format!("{}{}", ran.out, ran.err).contains("run `pulsar app` in your own terminal"), "{ran:?}");
}

#[test]
fn a_token_that_a_killed_run_left_is_removed() {
    let world = zoe();
    world.write("state/runs/demo-zoe/old/gh/hosts.yml", "stale");
    let ran = world.pulsar(&["run", "demo-zoe"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(!world.path("state/runs/demo-zoe/old/gh").exists(), "{ran:?}");
}

/// The text of the owner's workflow.
fn workflow() -> String {
    let file = program::repository().join("templates/github/workflows/pulsar-owner.yml");
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

/// Who opened the pull request, and who made the last change to it.
type By = (&'static str, u32);
const OWN: By = ("owner", 7);

/// One event, as GitHub gives it to the workflow.
struct Event {
    author: By,
    sender: By,
    into: &'static str,
    kind: &'static str,
}

const PLAIN: Event = Event { author: OWN, sender: OWN, into: "main", kind: "User" };

/// Run the script of the workflow against a stand-in `gh`. Whether it posted the status.
fn posts(world: &World, script: &Path, event: Event) -> bool {
    let out = world.path("owner.out");
    let _ = fs::remove_file(&out);
    let mut command = world.command(Path::new("bash"));
    command.arg(script).envs([
        ("REPO", "a/b"),
        ("SHA", "x"),
        ("HEAD", "mine"),
        ("NUMBER", "5"),
        ("BASE", "main"),
        ("INTO", event.into),
        ("OWNER_TYPE", event.kind),
        ("OWNER_ID", "7"),
        ("AUTHOR", event.author.0),
        ("SENDER", event.sender.0),
    ]);
    command.env("AUTHOR_ID", event.author.1.to_string()).env("SENDER_ID", event.sender.1.to_string());
    let done = command.output().expect("bash starts");
    let said = format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(!said.contains("Traceback") || said.contains("TOMLDecodeError") || said.contains("CalledProcessError"), "{said}");
    out.is_file()
}

/// A commit as GitHub lists it.
fn commit(sha: &str, author: Option<By>, committer: Option<By>) -> Value {
    let who = |by: Option<By>| by.map(|(login, id)| json!({"login": login, "id": id}));
    json!({"sha": sha, "author": who(author), "committer": who(committer)})
}

#[test]
fn the_owners_workflow_posts_a_status_for_the_owner_alone_and_with_any_doubt_none() {
    let (bob, web, bot): (By, By, By) = (("bob", 8), ("web-flow", 9), ("pulsar-acme-demo[bot]", 10));
    let world = world!();
    let text = workflow();
    let (_, run) = text.split_once("run: |\n").expect("the script of the step");
    let script: String = run.lines().map(|line| format!("{}\n", line.get(10..).unwrap_or(""))).collect();
    world.write("owner.sh", &script);
    let script = world.path("owner.sh");
    world.program(
        "gh",
        &format!(
            "cd '{at}'\ncase \"$*\" in *contents*) cat owner.toml;; *activity*) cat owner.activity;; *statuses*) echo posted >> owner.out;; \
             *commits*page=1) test -e owner.down && exit 1; cat owner.commits;; *commits*) echo '[]';; esac",
            at = world.path("").display()
        ),
    );
    let pushed = |by: By| {
        let push = json!([{"after": "x", "activity_type": "branch_creation", "actor": {"login": by.0, "id": by.1}}]);
        world.write("owner.activity", &push.to_string());
    };
    let commits = |all: &[Value]| world.write("owner.commits", &json!(all).to_string());
    let config = |text: &str| world.write("owner.toml", text);
    let status = |event: Event| posts(&world, &script, event);

    pushed(OWN);
    commits(&[commit("x", Some(OWN), Some(OWN))]);
    config("[identity]\ngithub_app = \"pulsar-acme-demo\"\n[review]\nscope = \"agents\"\n");
    assert!(status(PLAIN), "the owner's pull request gets the status");
    pushed(bob);
    assert!(!status(PLAIN), "a push of somebody else in GitHub's record");
    pushed(OWN);
    assert!(!status(Event { into: "release", ..PLAIN }), "into another branch than the default one");
    for (why, author, sender) in [
        ("another person who can push", bob, bob),
        ("changed by another person", OWN, bob),
        ("an account that only has the owner's old name", ("owner", 70), ("owner", 70)),
        ("the agents' app", bot, bot),
        ("changed by the agents' app", OWN, bot),
        ("another bot", ("dependabot[bot]", 11), ("dependabot[bot]", 11)),
    ] {
        // The commits and GitHub's record of pushes are the owner's, so only what the event says holds these.
        assert!(!status(Event { author, sender, ..PLAIN }), "{why}");
    }
    for by in [Some(bot), Some(bob), None] {
        commits(&[commit("w", by, by), commit("x", Some(OWN), Some(OWN))]);
        assert!(!status(PLAIN), "a commit of {by:?} before the owner's");
    }
    commits(&[commit("x", Some(OWN), Some(bob))]);
    assert!(!status(PLAIN), "a commit that names the owner and that another person made");
    commits(&[commit("x", Some(OWN), Some(web))]);
    assert!(status(PLAIN), "a commit that the owner made on GitHub's page");
    commits(&[commit("y", Some(OWN), Some(OWN))]);
    assert!(!status(PLAIN), "another last commit than the one that gets the status");
    commits(&[commit("x", Some(OWN), Some(OWN))]);
    world.write("owner.down", "");
    assert!(!status(PLAIN), "without the list of commits");
    fs::remove_file(world.path("owner.down")).expect("it was there");
    config("[review]\nscope = \"all\"\n");
    assert!(!status(PLAIN), "with the reviewer for every pull request");

    commits(&[commit("x", Some(bob), Some(bob))]);
    pushed(bob);
    let by_bob = |id: u32| Event { author: ("bob", id), sender: ("bob", id), kind: "Organization", ..PLAIN };
    config("[trust]\npeople = [\"bob\"]\n");
    assert!(!status(by_bob(8)), "in an organization nobody passes by default");
    config("[trust]\ncontrol = [\"eve\", \"Bob:8\"]\n");
    assert!(status(by_bob(8)), "in an organization the people of control pass, by their id");
    assert!(!status(by_bob(80)), "with another id");

    commits(&[commit("x", Some(OWN), Some(OWN))]);
    pushed(OWN);
    for text in ["not toml", "[review]\nscope = 'all'", "[review]\nscope=\"some\"", "[review", "[trust]\ncontrol = 3\n[review]\nscope = 3"]
    {
        config(&format!("{text}\n"));
        assert!(!status(PLAIN), "with the config: {text}");
    }
    config("");
    assert!(status(PLAIN), "so only the config held it");
}

#[test]
fn the_owners_workflow_runs_for_no_fork_and_no_branch_of_the_agents() {
    let text = workflow();
    let rule = text.lines().find(|line| line.starts_with("    if: ")).expect("the condition of the job");
    for part in [
        "!startsWith(github.head_ref, 'agents/pulsar/') &&",
        "!startsWith(github.head_ref, 'claude/') &&",
        "&& github.event.pull_request.head.repo.full_name == github.repository }}",
    ] {
        assert!(rule.contains(part), "{rule}");
    }
    assert!(!rule.contains("||"), "{rule}");
}

#[test]
fn a_working_copy_borrows_no_objects() {
    let world = zoe();
    world.plays("zoe", json!([{"report": "nothing to do"}]));
    let ran = world.pulsar(&["run", "demo-zoe"]);
    let [session] = &world.sessions()[..] else { panic!("one session: {ran:?}") };
    let copy = Path::new(session["work"].as_str().expect("the working copy"));
    assert!(copy.join(".git/HEAD").is_file(), "{session:#}");
    assert!(!copy.join(".git/objects/info/alternates").exists(), "it reads from a repository outside: {ran:?}");
}
