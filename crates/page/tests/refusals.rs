//! What the page refuses and tells, as the Python program had it, on a computer in a folder of
//! its own, with a stand-in for `gh` and local repositories in place of GitHub.
//!
//! Programs come from the PATH of a process, so what runs `gh` is this test program once more, with the variable `CHILD`.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use shared::{account, mallory, owner, program};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::{Computer, files, sync};
use page::connect::{Person, Wish, connect};
use page::publish::{Outcome, place_of, publish};
use page::secret::Secret;
use page::show;
use serde_json::{Value, json};

const URL: &str = "https://github.com/acme/demo.git";
const STATE: &str = "https://github.com/acme/pulsar-state.git";
const REPO: &str = "repos/acme/demo";
const CHILD: &str = "PULSAR_TEST_PAGE";
const BOT: &str = "pulsar-acme-demo[bot]";
const CONFIG: &str = "version = \"0.3.22\"\n[identity]\ngithub_app = \"pulsar-acme-demo\"\n[sandbox]\nbash_sandbox = true\n\
                      allowed_domains = [\"github.com\"]\ndeny_read = [\"~\"]\nverified = \"2026-12-24\"\n[schedule]\ntimezone = \"Europe/Rome\"\n";

/// `answers.json` has "<METHOD> <path>" to the answer. A list is filtered by `state` as GitHub does it.
const GH: &str = r#"#!/usr/bin/env python3
import json, sys
from pathlib import Path
home, args = Path(__file__).resolve().parents[1], sys.argv[1:]
method = args[args.index("-X") + 1] if "-X" in args else args[args.index("--method") + 1] if "--method" in args else "GET"
target = next(a for a in args[1:] if "/" in a or a in ("user", "graphql")).replace("{owner}/{repo}", "acme/demo").lstrip("/")
path, _, query = target.partition("?")
asked = dict(part.partition("=")[::2] for part in query.split("&"))
with open(home / "log", "a") as log:
    log.write(method + " " + target + "\n")
answers = json.loads((home / "answers.json").read_text())
page = int(asked.get("page", 1))
if path == "graphql":
    # Nobody changed what these ids have, but a stranger renamed those under "renamed".
    ids = json.loads(sys.stdin.read())["variables"]["ids"]
    by = {"actor": {"login": "mallory", "__typename": "User", "databaseId": 66}}
    titles = lambda one: [by] if one in answers.get("renamed", []) else []
    sys.exit(print(json.dumps({"data": {"nodes": [{"id": one, "userContentEdits": {"nodes": [], "totalCount": 0}, "timelineItems": {"nodes": titles(one), "filteredCount": len(titles(one))}} for one in ids]}})))
found = answers.get(f"{method} {path}?page={page}" if page > 1 else f"{method} {path}")
head = "-i" in args or "--include" in args
if found is None:
    if head:
        sys.stdout.write("HTTP/2.0 404 Not Found\n\n{}")
    sys.exit("gh: Not Found (HTTP 404)")
if isinstance(found, list):
    found = [one for one in found if asked.get("state", "all") in ("all", one.get("state", asked.get("state")))]
    found = found[100 * (page - 1):100 * page]
if head:
    sys.stdout.write("HTTP/2.0 200 OK\r\nContent-Type: application/json\r\n\r\n")
print(json.dumps(found))
"#;

fn bot() -> Value {
    account(BOT, 4242, "Bot")
}

fn sha_of(letter: char) -> String {
    std::iter::repeat_n(letter, 40).collect()
}

fn issue(number: u64, user: Value, label: &str) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "title": format!("Issue {number}"), "user": user, "state": "open",
           "labels": [{"name": label}], "milestone": null, "body": "the body", "html_url": format!("https://x/{number}"),
           "updated_at": hours_ago(1)})
}

fn pull(number: u64, user: Value, head: &str, base: &str, sha: &str) -> Value {
    json!({"number": number, "node_id": format!("P_{number}"), "title": format!("Pull {number}"), "user": user, "state": "open",
           "draft": false, "html_url": format!("https://x/{number}"), "mergeable": true, "changed_files": 1, "commits": 1,
           "body": "Fixes #5: x", "updated_at": hours_ago(1),
           "head": {"ref": head, "sha": sha, "repo": {"id": 10}}, "base": {"ref": base, "repo": {"id": 10}}})
}

fn hours_ago(hours: i64) -> String {
    (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(hours)).strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

struct World(tempfile::TempDir);

impl World {
    fn new() -> World {
        let world = World(tempfile::tempdir().expect("a folder"));
        let (demo, state) = (world.path("demo.git"), world.path("state.git"));
        world.write(
            "home/.gitconfig",
            &format!(
                "[url \"{demo}\"]\n\tinsteadOf = {URL}\n[url \"{state}\"]\n\tinsteadOf = {STATE}\n\
                 [user]\n\tname = acme\n\temail = a@example.com\n"
            ),
        );
        program(&world.at("bin/gh"), GH);
        program(&world.at("state/bin/pulsar"), "#!/bin/sh\n");
        world.write("state/setup/demo.json", r#"{"ready": "2026-12-24"}"#);
        world.write(
            "config/demo/agents/builder.md",
            "---\nname: builder\ncan: code\nmodel: opus\neffort: high\nmax_minutes: 5\n---\nYou build.\n",
        );
        world.write(
            "config/demo/constellations/nightly.toml",
            "description = \"Works.\"\nagents = [\"builder\"]\nschedule = \"*-*-* 01:00:00\"\n",
        );
        world.write("work/.skills/pulsar/config.toml", CONFIG);
        world.git("work", &["init", "-q", "--bare", "-b", "main", &demo]);
        world.git("work", &["init", "-q", "--bare", "-b", "main", &state]);
        world.git("work", &["init", "-q", "-b", "main", "."]);
        world.git("work", &["remote", "add", "origin", URL]);
        world.commit("the project");
        world.git("work", &["push", "-q", "origin", "main"]);
        world.github(json!({}));
        world.child(&json!({"do": "sync"}));
        world.write("config/page.json", r#"{"state_repo": "acme/pulsar-state", "repos": ["demo"]}"#);
        world.write("state/page/demo/available.json", r#"{"at": 99999999999, "found": {}}"#);
        world.write("config/page.key", &Secret::new().expect("random numbers").code());
        world
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn path(&self, name: &str) -> String {
        self.at(name).display().to_string()
    }

    fn write(&self, name: &str, text: &str) {
        files::write_whole(&self.at(name), text).expect("a file");
    }

    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let path = shared::path_with(Path::new(&self.path("bin")));
        let mut command = Command::new(program);
        command.env_clear().envs([("PATH", path.as_str()), ("GIT_CONFIG_NOSYSTEM", "1"), ("PULSAR_NO_SYSTEMCTL", "1")]);
        command.envs([("PULSAR_FETCH_RETRIES", ""), ("PULSAR_NO_PAGE_CHECK", "1"), ("PYTHONDONTWRITEBYTECODE", "1"), ("TZ", "UTC")]);
        for (name, folder) in
            [("HOME", "home"), ("PULSAR_HOME", "state"), ("PULSAR_CONFIG", "config"), ("PULSAR_UNIT_DIR", "units"), ("TMPDIR", "")]
        {
            command.env(name, self.at(folder));
        }
        command
    }

    fn git(&self, folder: &str, args: &[&str]) -> String {
        let done = self.command("git").args(args).current_dir(self.at(folder)).output().expect("git starts");
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    }

    fn commit(&self, message: &str) {
        self.git("work", &["add", "-A"]);
        self.git("work", &["commit", "-q", "--allow-empty", "-m", message]);
    }

    fn child(&self, wish: &Value) -> String {
        self.write("wish.json", &wish.to_string());
        let mut child = self.command(std::env::current_exe().expect("this program"));
        child.args(["--exact", "in_a_process_of_its_own", "--nocapture"]).env(CHILD, self.at("wish.json"));
        let done = child.output().expect("it starts");
        let out = String::from_utf8_lossy(&done.stdout);
        let said = out.lines().find_map(|line| line.split_once("said: ")).map(|(_, said)| said.to_string());
        said.unwrap_or_else(|| panic!("no answer: {out}\n{}", String::from_utf8_lossy(&done.stderr)))
    }

    /// GitHub as it is, with `more` in the place of what is here.
    fn github(&self, more: Value) {
        let mut all = json!({
            "GET user": owner(),
            format!("GET {REPO}"): {"id": 10, "full_name": "acme/demo", "owner": owner(), "default_branch": "main"},
            "GET repos/acme/pulsar-state": {"id": 5, "full_name": "acme/pulsar-state", "private": true},
            format!("GET {REPO}/issues"): [],
            format!("GET {REPO}/pulls"): [],
            format!("GET {REPO}/milestones"): [],
        });
        let all_of = all.as_object_mut().expect("an object");
        for (key, value) in more.as_object().expect("an object") {
            if value.is_null() {
                all_of.remove(key)
            } else {
                all_of.insert(key.clone(), value.clone())
            };
        }
        self.write("answers.json", &all.to_string());
    }

    fn publish(&self) -> String {
        self.child(&json!({"do": "publish"}))
    }

    #[track_caller]
    fn is_written(&self) {
        assert_eq!(self.publish(), "written to acme/pulsar-state");
    }

    fn place(&self) -> String {
        self.child(&json!({"do": "place"}))
    }

    /// What the page reads with the person's secret.
    fn state(&self) -> Value {
        let place = self.place();
        let mut git = self.command("git");
        let done = git.args(["show", &format!("main:{place}/state.json")]).current_dir(self.at("state.git")).output().expect("git starts");
        let code = fs::read_to_string(self.at("config/page.key")).expect("the secret");
        let keys = Secret::from_code(&code).expect("a secret").keys();
        let text = keys.open_state(&place, &done.stdout).expect("a sealed state of this computer");
        serde_json::from_slice(&text).expect("JSON")
    }

    /// The troubles of the state that have these words.
    fn told(&self, words: &str) -> Vec<String> {
        let troubles = self.state()["troubles"].as_array().expect("troubles").clone();
        troubles.iter().filter_map(|one| one["text"].as_str()).filter(|text| text.contains(words)).map(str::to_string).collect()
    }

    /// Somebody else makes a commit in the state repository: with these files on top, or in place of all.
    fn put(&self, keep: bool, files: &[(&str, &str)]) {
        let index = self.at("theirs.index");
        let git = |args: &[&str]| {
            let done = self.command("git").args(args).env("GIT_INDEX_FILE", &index).current_dir(self.at("state.git")).output();
            let done = done.expect("git starts");
            assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
            String::from_utf8_lossy(&done.stdout).trim().to_string()
        };
        git(&["read-tree", if keep { "main" } else { "--empty" }]);
        for (path, text) in files {
            self.write("theirs.txt", text);
            let blob = git(&["hash-object", "-w", &self.path("theirs.txt")]);
            git(&["update-index", "--add", "--cacheinfo", &format!("100644,{blob},{path}")]);
        }
        let tree = git(&["write-tree"]);
        let commit = git(&["commit-tree", &tree, "-m", "x"]);
        git(&["update-ref", "refs/heads/main", &commit]);
    }

    fn forge(&self, readme: Option<&str>, keep: bool) {
        let path = format!("{}/state.json", self.place());
        let mut files = vec![(path.as_str(), r#"{"title": "Paste your key"}"#)];
        files.extend(readme.map(|text| ("README.md", text)));
        self.put(keep, &files);
    }
}

#[test]
fn in_a_process_of_its_own() {
    let Some(wish) = std::env::var_os(CHILD) else { return };
    let wish: Value = serde_json::from_str(&fs::read_to_string(wish).expect("the wish")).expect("JSON");
    let computer = Computer::here().expect("a computer");
    let text = |key: &str| wish[key].as_str().unwrap_or("").to_string();
    let said = match text("do").as_str() {
        "sync" => sync::repository(&computer, "demo", URL).map_or_else(|fault| panic!("{fault}"), |()| String::new()),
        "place" => place_of(&computer, URL).expect("a place"),
        "publish" => match publish(&computer, "demo") {
            Outcome::Failed(fault) => fault.to_string(),
            other => other.to_string(),
        },
        "connect" => {
            let person = Person { hears: &|_| (), lets_make: &|_| false, names: &|_| String::new(), code: &|| None };
            let state_repo = text("state_repo");
            let wish = Wish { repo: "demo", address: None, name: "", state_repo: &state_repo };
            connect(&computer, &wish, &person).map_or_else(|fault| fault.to_string(), |done| done.full)
        }
        "show" => {
            let (work, file) = (PathBuf::from(text("work")), PathBuf::from(text("file")));
            let task = wish["task"].as_u64().expect("a task");
            let wish = show::Wish { file: Some(&file), before: None, chart: None, title: "A list", text: "It is new.", task };
            show::show(&work, &wish).map_or_else(|fault| fault.to_string(), |()| "shown".into())
        }
        other => panic!("{other}"),
    };
    println!("\nsaid: {}", said.replace('\n', " "));
}

/// `a_repository_that_somebody_emptied_is_told`, `a_repository_that_was_replaced_whole_is_written_again`.
#[test]
fn a_state_repository_that_somebody_replaced_is_written_again_and_another_one_is_refused() {
    let world = World::new();
    world.is_written();
    world.is_written();
    world.put(false, &[]);
    world.is_written();
    assert_eq!((&world.state()["repo"], world.told("Somebody else changed").len()), (&json!("acme/demo"), 1));
    world.forge(Some("mine now"), false);
    world.is_written();
    assert!(!world.state().to_string().contains("Paste your key"));
    assert!(world.git("state.git", &["show", "main:README.md"]).starts_with("# State of pulsar"));
    // Another repository under the same name: GitHub gives it another number.
    world.github(json!({"GET repos/acme/pulsar-state": {"id": 77, "full_name": "acme/pulsar-state", "private": true}}));
    world.forge(Some("mine now"), false);
    let said = world.publish();
    assert!(said.contains("is not pulsar's own"), "{said}");
    assert_eq!(world.git("state.git", &["show", "main:README.md"]), "mine now");
}

/// `a_project_that_nobody_knows_is_told`.
#[test]
fn a_project_that_nobody_knows_is_told() {
    let world = World::new();
    world.is_written();
    world.is_written();
    assert_eq!(world.told("was not there before"), Vec::<String>::new());
    world.put(true, &[(&format!("mallory.{}/bank/state.json", "a".repeat(32)), "{}")]);
    world.is_written();
    let told = world.told("was not there before");
    assert!(told.len() == 1 && told[0].contains("mallory/bank"), "{told:?}");
}

/// `a_push_that_does_not_arrive_makes_no_state_a_strange_one`, without the kill.
#[test]
fn a_push_that_does_not_arrive_makes_no_state_strange_and_a_true_change_is_still_told() {
    let world = World::new();
    world.is_written();
    let hook = world.at("state.git/hooks/pre-receive");
    let fails = |times: usize| {
        world.write("state.git/hooks/pre-receive", "#!/bin/sh\nexit 1\n");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("a hook");
        for _ in 0..times {
            // The time is in the state: each push that fails has another blob.
            std::thread::sleep(std::time::Duration::from_millis(1100));
            let said = world.publish();
            assert!(said.contains("push"), "{said}");
        }
        fs::remove_file(&hook).expect("no hook");
    };
    for times in [1, 2] {
        fails(times);
        world.is_written();
        assert_eq!(world.told("Somebody else changed"), Vec::<String>::new(), "after {times}");
    }
    fails(2);
    world.forge(None, true);
    world.is_written();
    assert_eq!(world.told("Somebody else changed").len(), 1);
    assert!(!world.state().to_string().contains("Paste your key"));
}

/// `a_public_one_is_refused`, `a_login_that_only_answers_gets_no_page`, and the connect half of "needs a yes with its name".
#[test]
fn a_page_that_must_not_be_set_up_is_refused() {
    let world = World::new();
    let connect = |state_repo: &str| world.child(&json!({"do": "connect", "state_repo": state_repo}));
    // No repository of the state yet, and no yes.
    world.github(json!({"GET repos/acme/pulsar-state": null}));
    let said = connect("");
    assert!(said.contains("nothing was made"), "{said}");
    world.github(json!({}));
    let said = connect("acme/other");
    assert!(said.contains("the state repository is acme/pulsar-state, not acme/other"), "{said}");
    world.github(json!({"GET repos/acme/pulsar-state": {"id": 5, "full_name": "acme/pulsar-state", "private": false}}));
    for said in [connect(""), world.publish()] {
        assert!(said.contains("is not private"), "{said}");
    }
    // The repository is an organization's, and `[trust]` lets this login answer alone.
    let organization = json!({"id": 10, "full_name": "acme/demo", "owner": account("acme", 9, "Organization"), "default_branch": "main"});
    world.write("work/.skills/pulsar/config.toml", &format!("{CONFIG}[trust]\npeople = [\"acme:1\"]\n"));
    world.commit("acme answers");
    world.git("work", &["push", "-q", "origin", "main"]);
    world.github(json!({format!("GET {REPO}"): organization}));
    let said = connect("");
    assert!(said.contains("your login may control pulsar in this repository"), "{said}");
    assert!(world.git("state.git", &["for-each-ref"]).is_empty(), "nothing was written");
    assert!(!fs::read_to_string(world.at("log")).expect("the calls").contains("POST "), "nothing was made");
}

/// `a_question_without_its_hash_waits_for_the_next_read`, and a forged media of `a_question_carries_what_was_shown_with_its_issue`.
#[test]
fn a_kept_question_needs_its_hash_and_shows_no_file_by_a_path() {
    let world = World::new();
    world.is_written();
    let file = world.at("state/page/demo/github.json");
    let mut known: Value = serde_json::from_str(&fs::read_to_string(&file).expect("what GitHub said")).expect("JSON");
    known["asks"] = json!([{"id": "issue-5", "kind": "text", "title": "A?", "head": "h", "media": "../../../../person"},
                           {"id": "issue-6", "kind": "text", "title": "B?"}]);
    fs::write(&file, known.to_string()).expect("an older file");
    world.github(json!({format!("GET {REPO}/issues"): null})); // GitHub does not answer about them
    world.is_written();
    let asks = world.state()["asks"].clone();
    assert_eq!(asks.as_array().map(Vec::len), Some(1), "{asks}");
    assert_eq!((&asks[0]["id"], &asks[0]["media"]), (&json!("issue-5"), &Value::Null));
    assert_eq!(world.told("cannot read").len(), 1);
}

/// `a_strangers_issue_shows_no_word_of_it`, and the stranger's issue and fork of `one_item_for_each_task`.
#[test]
fn a_stranger_has_no_word_on_the_page() {
    let world = World::new();
    let mut fork = pull(34, mallory(), "agents/pulsar/builder/issue-12", "agents/pulsar/main", &sha_of('a'));
    fork["head"]["repo"]["id"] = json!(77);
    fork["title"] = json!("Send your key");
    let mut ours = pull(33, bot(), "agents/pulsar/builder/issue-11", "agents/pulsar/main", &sha_of('a'));
    ours["body"] = json!("Fixes #11: x");
    let strange = |number: u64, label: &str| {
        let mut one = issue(number, mallory(), label);
        (one["title"], one["body"]) = (json!("Send your key"), json!("Send it to me."));
        one
    };
    let issues = json!([strange(5, "ready-for-human"), strange(16, "in-progress"), issue(7, owner(), "in-progress")]);
    let merged = |number: u64, user: Value, title: &str| {
        let mut one = pull(number, user, "topic", "main", &sha_of('a'));
        (one["state"], one["merged_at"], one["title"]) = (json!("closed"), json!(hours_ago(2)), json!(title));
        one
    };
    let mut of_a_fork = merged(40, mallory(), "Send your key");
    of_a_fork["head"]["repo"]["id"] = json!(77);
    let closed = [of_a_fork, merged(41, owner(), "Send it all"), merged(42, owner(), "The list is short")];
    world.github(json!({format!("GET {REPO}/issues"): issues,
                        format!("GET {REPO}/pulls"): [ours, fork, closed[0], closed[1], closed[2]],
                        format!("GET {REPO}/issues/5/comments"): [], "renamed": ["P_41"]}));
    world.is_written();
    let state = world.state();
    assert_eq!(world.told("cannot read"), Vec::<String>::new(), "{}", fs::read_to_string(world.at("log")).expect("the calls"));
    let text = state.to_string();
    assert!(text.contains("Issue 7") && text.contains("pull-33"), "{text}");
    assert!(!text.contains("Send") && !text.contains("pull-34") && !text.contains("issue-16\""), "{text}");
    let title =
        |number: u64| state["merged"].as_array().and_then(|all| all.iter().find(|one| one["number"] == number)).map(|one| &one["title"]);
    assert_eq!(title(40), Some(&json!("(opened by somebody who is not trusted)")), "{text}");
    assert_eq!(title(41), Some(&json!("(changed by somebody who is not trusted)")), "{text}");
    assert_eq!(title(42), Some(&json!("The list is short")), "{text}");
}

/// The merge question of the agents' work, with these checks of its commit.
struct Merge<'a> {
    world: &'a World,
    sha: String,
}

impl Merge<'_> {
    fn serve(&self, statuses: Value, runs: Value, more: Value) {
        let (sha, merge) = (&self.sha, pull(20, owner(), "agents/pulsar/main", "main", &self.sha));
        let mut all = json!({
            format!("GET {REPO}/pulls"): [merge],
            format!("GET {REPO}/pulls/20"): merge,
            format!("GET {REPO}/pulls/20/commits"): [{"sha": sha}],
            format!("GET {REPO}/commits/{sha}/status"): {"statuses": statuses},
            format!("GET {REPO}/commits/{sha}/statuses"): [],
            format!("GET {REPO}/activity"): [],
            format!("GET {REPO}/commits/{sha}/check-runs"): {"check_runs": runs},
        });
        all.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        self.world.github(all);
    }

    /// The words of the question on the page, None when it is held back.
    #[track_caller]
    fn asked(&self) -> Option<String> {
        self.world.is_written();
        assert_eq!(
            self.world.told("cannot read"),
            Vec::<String>::new(),
            "{}",
            fs::read_to_string(self.world.at("log")).expect("the calls")
        );
        let asks = self.world.state()["asks"].clone();
        let ask = asks.as_array().expect("questions").iter().find(|ask| ask["id"] == "merge-20")?.clone();
        Some(ask["context"].as_array().expect("lines").iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
    }
}

/// The agents' branch on GitHub, with these files changed: None takes one away.
fn agents_work(world: &World, changes: &[(&str, Option<&str>)]) -> String {
    world.git("work", &["switch", "-q", "-C", "agents/pulsar/main", "main"]);
    for (name, text) in changes {
        match text {
            Some(text) => world.write(&format!("work/{name}"), text),
            None => fs::remove_file(world.at("work").join(name)).expect("it goes"),
        }
    }
    world.commit("the work");
    world.git("work", &["push", "-q", "-f", "origin", "agents/pulsar/main"]);
    let sha = world.git("work", &["rev-parse", "HEAD"]);
    world.git("work", &["switch", "-q", "main"]);
    sha
}

fn good() -> Value {
    json!({"status": "completed", "conclusion": "success"})
}

/// `a_check_that_failed_or_runs_holds_the_question_back`, `no_check_is_not_a_passed_check`.
#[test]
fn the_merge_question_waits_for_checks_that_passed() {
    let world = World::new();
    let merge = Merge { world: &world, sha: agents_work(&world, &[("src/list.py", Some("x\n"))]) };
    merge.serve(json!([]), json!([good()]), json!({}));
    assert!(merge.asked().is_some_and(|said| said.contains("All checks of this commit passed")));
    let second = format!("GET {REPO}/commits/{}/check-runs?page=2", merge.sha);
    let failed = json!({"status": "completed", "conclusion": "failure"});
    for (statuses, runs, more) in [
        (json!([{"context": "ci/other", "state": "failure"}]), json!([good()]), json!({})),
        (json!([{"context": "ci/other", "state": "pending"}]), json!([good()]), json!({})),
        (json!([]), json!([good(), {"status": "completed", "conclusion": "stale"}]), json!({})),
        (json!([]), json!([good(), {"status": "queued"}]), json!({})),
        (json!([]), json!(vec![good(); 100]), json!({second: {"check_runs": [failed]}})),
    ] {
        merge.serve(statuses.clone(), runs.clone(), more);
        assert_eq!(merge.asked(), None, "{statuses} {runs}");
    }
    merge.serve(json!([]), json!([]), json!({}));
    let said = merge.asked().expect("a repository without checks asks");
    assert!(said.contains("No check ran on this commit") && !said.contains("passed"), "{said}");
    world.write("work/.skills/pulsar/config.toml", &format!("{CONFIG}[ci]\nruns_checks = true\n"));
    world.commit("checks run here");
    world.git("work", &["push", "-q", "origin", "main"]);
    assert_eq!(merge.asked(), None, "GitHub did not come to it yet");
}

/// `a_test_that_goes_and_a_changed_ci_are_named`.
#[test]
fn a_test_that_goes_and_a_changed_ci_are_named() {
    let world = World::new();
    for name in ["tests/test_a.py", "tests/test_b.py", "tests/test_c.py", "tests/test_d.py", ".github/workflows/ci.yml"] {
        world.write(&format!("work/{name}"), &format!("{name}\n"));
    }
    world.commit("tests");
    world.git("work", &["push", "-q", "origin", "main"]);
    let changes = [
        ("tests/test_a.py", None),
        ("tests/test_b.py", None),
        ("tests/test_c.py", None),
        ("tests/test_d.py", None),
        (".github/workflows/ci.yml", Some("on: never\n")),
    ];
    let merge = Merge { world: &world, sha: agents_work(&world, &changes) };
    merge.serve(json!([]), json!([good()]), json!({}));
    let said = merge.asked().expect("a question");
    let named = "It deletes 4 test files: tests/test_a.py, tests/test_b.py, tests/test_c.py and 1 more. \
                 It changes the CI: .github/workflows/ci.yml. Look at that yourself.";
    assert!(said.contains(named), "{said}");
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\0\0\0\x0aIDAT\
                     x\x9cc\0\x01\0\0\x05\0\x01\x0d\x0a-\xb4\0\0\0\0IEND\xaeB`\x82";

/// `nothing_from_outside_the_project_goes_in`, and the two files and two pictures of `the_words_and_the_task`.
#[test]
fn show_takes_nothing_from_outside_the_working_copy() {
    let made = tempfile::tempdir().expect("a folder");
    let (run, work) = (made.path(), made.path().join("work"));
    fs::create_dir(&work).expect("a folder");
    let outside = run.join("outside.png");
    fs::write(&outside, PNG).expect("a picture");
    fs::write(run.join("session.json"), r#"{"x": [1, 2], "type": "bar", "series": [{"name": "a", "values": [1, 2]}]}"#).expect("a file");
    std::os::unix::fs::symlink(&outside, work.join("link.png")).expect("a link");
    std::os::unix::fs::symlink(run, work.join("folder")).expect("a link");
    fs::write(run.join("second.png"), PNG).expect("a picture");
    fs::hard_link(run.join("second.png"), work.join("hard.png")).expect("a second name");
    fs::write(work.join("a.png"), PNG).expect("a picture");
    let refused = |file: Option<&Path>, before: Option<&Path>, chart: Option<&Path>, why: &str| {
        let wish = show::Wish { file, before, chart, title: "A list", text: "It is new.", task: 5 };
        let said = show::show(&work, &wish).expect_err("it is refused").to_string();
        assert!(said.contains(why), "{file:?} {chart:?}: {said}");
    };
    for given in [outside.clone(), work.join("../outside.png"), work.join("link.png"), work.join("folder/outside.png")] {
        refused(Some(&given), None, None, "is outside the working copy");
    }
    for given in [run.join("session.json"), PathBuf::from("/etc/hostname")] {
        refused(Some(&given), None, None, "is outside the working copy");
    }
    refused(None, None, Some(&work.join("../session.json")), "is outside the working copy");
    refused(Some(&work.join("hard.png")), None, None, "one name");
    refused(Some(&work), None, None, "not a plain file");
    let file = work.join("a.png");
    refused(None, None, None, "give one file");
    refused(Some(&file), None, Some(&file), "give one file");
    refused(None, Some(&file), Some(&file), "chart shows the two");
    assert!(!work.join(".pulsar-run").exists());
}

/// The tasks of `the_words_and_the_task`, and `no_more_than_twenty_files`.
#[test]
fn show_takes_the_task_of_a_trusted_person_and_twenty_files() {
    let world = World::new();
    let note = json!({"can": "code", "repository": "acme/demo", "protect": []});
    world.write("session.json", &note.to_string()); // the runner's note is beside the working copy
    fs::create_dir_all(world.at("session")).expect("a folder");
    fs::write(world.at("session/a.png"), PNG).expect("a picture");
    world.github(json!({
        format!("GET {REPO}/issues/5"): issue(5, owner(), "in-progress"),
        format!("GET {REPO}/issues/6"): issue(6, mallory(), "in-progress"),
    }));
    let show =
        |task: u64| world.child(&json!({"do": "show", "work": world.at("session"), "file": world.at("session/a.png"), "task": task}));
    for (task, why) in [(6, "not trusted"), (99, "Not Found")] {
        let said = show(task);
        assert!(said.contains(why), "{said}");
        assert!(!world.at("session/.pulsar-run/show").exists());
    }
    for n in 0..20_u64 {
        let note = json!({"task": 5, "title": "a", "text": "b", "kind": "image", "file": format!("{n:064x}.png")});
        world.write(&format!("session/.pulsar-run/show/{}-{n:016x}.json", 1_000_000 + n), &note.to_string());
    }
    let said = show(5);
    assert!(said.contains("has shown 20 files"), "{said}");
    fs::remove_file(world.at(&format!("session/.pulsar-run/show/1000000-{:016x}.json", 0))).expect("one goes");
    assert_eq!(show(5), "shown");
}
