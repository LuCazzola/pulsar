//! The agents' collected work, in real repositories and with a stand-in for `gh`. `fixed/writes.json` has what the program before
//! wrote on GitHub.
//!
//! Programs come from the PATH of a process, so a look is this test program once more, with the variable `CHILD`.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use shared::{mallory, owner};
use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use base::repository::Clone;
use base::{Computer, files};
use github::collection::{Carried, Collected, Word, keep_open};
use github::way::Collection;
use serde_json::{Map, Value, json};

const URL: &str = "https://github.com/acme/demo.git";
const MAIN: &str = "agents/pulsar/main";
const GOAL: &str = "agents/pulsar/rust";
const CHILD: &str = "PULSAR_TEST_COLLECTS";
const CONFIG: &str = "[identity]\ngithub_app = \"pulsar-acme-demo\"\n";
const SETTINGS: &str = ".skills/pulsar/config.toml";
const REPO: &str = "/repos/acme/demo";

fn app() -> Value {
    json!({"login": "pulsar-acme-demo[bot]", "id": 4242, "type": "Bot"})
}

fn review(state: &str, creator: Value, says: &str) -> Value {
    json!({"context": "pulsar/review", "state": state, "creator": creator, "description": says})
}

fn pull(number: u64, author: Value, from: &str, into: &str, sha: &str) -> Value {
    json!({"number": number, "node_id": format!("P_{number}"), "title": "x", "state": "open", "user": author,
           "head": {"ref": from, "sha": sha, "repo": {"id": 10}}, "base": {"ref": into, "repo": {"id": 10}}})
}

/// The head of the pull request with this number, before its merge.
fn reviewed(number: u64) -> String {
    format!("{number:040}")
}

/// A computer, a GitHub, and a collection branch on which one approved pull request was merged.
struct Place {
    folder: tempfile::TempDir,
    /// What a test wants GitHub to say. `publish` adds the usual answers.
    answers: Map<String, Value>,
    closed: Vec<Value>,
    /// GitHub's record of the collection branch, the newest first.
    record: Vec<Value>,
    /// The time of the next command of git: each commit is later than the one before.
    clock: Cell<u32>,
}

impl Place {
    fn new() -> Place {
        let mut place = Place {
            folder: tempfile::tempdir().expect("a folder"),
            answers: Map::new(),
            closed: vec![],
            record: vec![],
            clock: Cell::new(1_766_600_000),
        };
        let hub = place.at().join("hub.git").display().to_string();
        place.write("home/.gitconfig", &format!("[url \"{hub}\"]\n\tinsteadOf = {URL}\n[user]\n\tname = acme\n\temail = a@example.com\n"));
        shared::program(&place.at().join("bin/gh"), shared::stand_in("gh-of-github", place.at()));
        place.git(&["init", "-q", "--bare", "-b", "main", &hub]);
        place.git(&["init", "-q", "-b", "main", "."]);
        place.git(&["remote", "add", "origin", URL]);
        place.commit(&[(SETTINGS, CONFIG), ("b.py", "1\n2\n3\n")]);
        place.git(&["push", "-q", "origin", "main"]);
        place.routine("demo-n", MAIN);
        place.git(&["switch", "-q", "-c", MAIN]);
        place.approved(1, "a.py", "one");
        place
    }

    fn at(&self) -> &Path {
        self.folder.path()
    }

    fn write(&self, name: &str, text: &str) {
        files::write_whole(&self.at().join(name), text).expect("a file");
    }

    fn routine(&self, id: &str, target: &str) {
        let routine = json!({"id": id, "repo": "demo", "url": URL, "constellation": "n", "agents": [], "target": target});
        self.write(&format!("state/routines/{id}.json"), &routine.to_string());
    }

    /// A program on this computer, with nothing of the session around the test.
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let path = format!("{}:{}", self.at().join("bin").display(), std::env::var("PATH").expect("a PATH"));
        let mut command = Command::new(program);
        command.env_clear().envs([("PATH", path.as_str()), ("GIT_CONFIG_NOSYSTEM", "1"), ("PULSAR_NO_SYSTEMCTL", "1")]);
        command.envs([("PULSAR_FETCH_RETRIES", ""), ("PULSAR_NO_PAGE_CHECK", "1"), ("PYTHONDONTWRITEBYTECODE", "1")]);
        for (name, folder) in
            [("HOME", "home"), ("PULSAR_HOME", "state"), ("PULSAR_CONFIG", "config"), ("PULSAR_UNIT_DIR", "units"), ("TMPDIR", "")]
        {
            command.env(name, self.at().join(folder));
        }
        command
    }

    fn git(&self, args: &[&str]) -> String {
        let work = self.at().join("work");
        fs::create_dir_all(&work).expect("a folder");
        self.clock.set(self.clock.get() + 1);
        let mut git = self.command("git");
        git.env("GIT_COMMITTER_DATE", format!("@{} +0000", self.clock.get())).args(args).current_dir(work);
        said(git.output().expect("git starts"))
    }

    /// The commit of the checkout, after these files are in it.
    fn commit(&self, files: &[(&str, &str)]) -> String {
        for (name, text) in files {
            self.write(&format!("work/{name}"), text);
            self.git(&["add", name]);
        }
        self.git(&["commit", "-q", "-m", "x"]);
        self.head()
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    /// The owner changes the default branch.
    fn on_main(&self, files: &[(&str, &str)]) -> String {
        self.git(&["switch", "-q", "main"]);
        let commit = self.commit(files);
        self.git(&["push", "-q", "origin", "main"]);
        self.git(&["switch", "-q", MAIN]);
        commit
    }

    /// The squash of an agent's pull request, which the reviewer approved.
    fn approved(&mut self, number: u64, file: &str, text: &str) -> String {
        let commit = self.commit(&[(file, text)]);
        self.merged(number, &commit);
        commit
    }

    /// GitHub says that `commit` came from an approved pull request.
    fn merged(&mut self, number: u64, commit: &str) {
        self.merged_into(number, commit, MAIN);
    }

    fn merged_into(&mut self, number: u64, commit: &str, target: &str) {
        let mut pull = pull(number, app(), &format!("agents/pulsar/builder/issue-{number}"), target, &reviewed(number));
        for (key, value) in [("state", "closed"), ("merged_at", "2026-12-22T00:00:00Z"), ("merge_commit_sha", commit)] {
            pull[key] = value.into();
        }
        self.closed.push(pull);
        let says = format!("The reviewer approved #{number} into {target}");
        self.reviews(&reviewed(number), json!([review("success", app(), &says)]));
    }

    /// A goal's branch from the collection branch, with one approved pull request on it. It is on GitHub.
    fn goal(&mut self) -> String {
        self.git(&["switch", "-q", "-c", GOAL]);
        let commit = self.commit(&[("goal.py", "one")]);
        self.merged_into(2, &commit, GOAL);
        self.git(&["push", "-q", "origin", GOAL]);
        self.git(&["switch", "-q", MAIN]);
        commit
    }

    /// The checks of a commit ended so.
    fn checks(&mut self, commit: &str, end: &str) {
        let runs = json!({"check_runs": [{"status": "completed", "conclusion": end}]});
        self.answers.insert(format!("GET {REPO}/commits/{commit}/check-runs"), runs);
        self.answers.insert(format!("GET {REPO}/commits/{commit}/status"), json!({"statuses": []}));
    }

    /// The way of the goal's branch into the collection branch, in the words of the child.
    fn carried(&self) -> String {
        self.publish();
        let done = self
            .command(std::env::current_exe().expect("this program"))
            .args(["--exact", "a_look_in_a_process_of_its_own", "--nocapture"])
            .env(CHILD, "carry")
            .output();
        let said = said(done.expect("the look starts"));
        let line = said.lines().find_map(|line| line.strip_prefix("said: ")).unwrap_or_else(|| panic!("no look: {said}"));
        serde_json::from_str(line).expect("its words")
    }

    /// The commit of a branch on GitHub.
    fn there(&self, branch: &str) -> String {
        self.git(&["ls-remote", "origin", &format!("refs/heads/{branch}")]).split_whitespace().next().unwrap_or("").to_string()
    }

    fn reviews(&mut self, commit: &str, statuses: Value) {
        self.answers.insert(format!("GET {REPO}/commits/{commit}/statuses"), statuses);
    }

    fn pushed(&mut self, who: Value, kind: &str, before: &str, after: &str) {
        self.record.insert(0, json!({"actor": who, "activity_type": kind, "before": before, "after": after}));
    }

    /// The collection branch goes to GitHub, with one open pull request of the owner for it.
    fn publish(&self) -> String {
        self.git(&["push", "-q", "-f", "origin", MAIN]);
        let head = self.head();
        let ours = pull(20, owner(), MAIN, "main", &head);
        let pulls: Vec<Value> = self.closed.iter().cloned().chain([ours.clone()]).collect();
        let mut all = Map::from_iter([
            ("GET user".to_string(), owner()),
            (format!("GET {REPO}"), json!({"id": 10, "owner": owner(), "default_branch": "main"})),
            (format!("GET {REPO}/pulls"), json!(pulls)),
            (format!("POST {REPO}/pulls"), ours),
            (format!("GET {REPO}/activity"), json!(self.record)),
            (format!("GET {REPO}/milestones"), json!([])),
            (format!("POST {REPO}/statuses/{head}"), json!({})),
            (format!("GET {REPO}/commits/{head}/statuses"), json!([])),
            (format!("GET {REPO}/commits/{head}/status"), json!({"statuses": []})),
            (format!("GET {REPO}/commits/{head}/check-runs"), json!({"check_runs": []})),
        ]);
        all.extend(self.answers.clone());
        self.write("answers.json", &json!(all).to_string());
        head
    }

    fn log(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.at().join("log")).unwrap_or_default();
        self.write("log", "");
        text.lines().map(|line| serde_json::from_str(line).expect("a call")).collect()
    }

    /// What Rust says and does.
    fn rust(&self) -> Seen {
        self.publish();
        let done = self
            .command(std::env::current_exe().expect("this program"))
            .args(["--exact", "a_look_in_a_process_of_its_own", "--nocapture"])
            .env(CHILD, "1")
            .output();
        let said = said(done.expect("the look starts"));
        let line = said.lines().find_map(|line| line.strip_prefix("said: ")).unwrap_or_else(|| panic!("no look: {said}"));
        Seen::of(serde_json::from_str(line).expect("its words"), &self.log())
    }

    #[track_caller]
    fn gets_the_word(&self) {
        let seen = self.rust();
        assert_eq!((seen.why.as_str(), seen.posts()), ("", 1));
    }

    /// The word is withheld, and the reason has these words.
    #[track_caller]
    fn is_refused(&self, why: &str) {
        let seen = self.rust();
        assert!(seen.why.contains(why) && seen.posts() == 0, "{seen:?}");
    }
}

fn said(done: Output) -> String {
    let (out, err) = (String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success(), "{out}\n{err}");
    out.trim().to_string()
}

#[derive(Debug)]
struct Seen {
    /// Why the word is withheld, "" when it is given.
    why: String,
    /// Each call that changes something: the method, the path and the body.
    writes: Vec<Value>,
    asked: Vec<String>,
}

impl Seen {
    fn of(why: String, log: &[Value]) -> Seen {
        let (asked, writes): (Vec<Value>, Vec<Value>) = log.iter().cloned().partition(|call| call[0] == "GET");
        Seen { why, writes, asked: asked.iter().filter_map(|call| call[1].as_str()).map(str::to_string).collect() }
    }

    fn posts(&self) -> usize {
        self.writes.iter().filter(|call| call[1].as_str().is_some_and(|path| path.contains("/statuses/"))).count()
    }

    /// The calls without their bodies.
    fn calls(&self) -> Vec<String> {
        self.writes.iter().map(|call| format!("{} {}", call[0].as_str().unwrap_or(""), call[1].as_str().unwrap_or(""))).collect()
    }
}

#[test]
fn a_look_in_a_process_of_its_own() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let computer = Computer::here().expect("a computer");
    if std::env::var(CHILD).is_ok_and(|what| what == "carry") {
        let clone = Clone::open(&computer, "demo", URL).expect("a clone");
        let [goal, next] = [GOAL, MAIN].map(|name| Collection::of(name, "main").expect("a collection branch"));
        let said = Collected::of(&computer, &clone).and_then(|work| {
            let said = work.carry(&goal, &next, None)?;
            if said == Carried::Conflict {
                let task = work.ask_for_merge(&goal, &next, 3, "ready-for-agent")?;
                println!("\nasked: {task:?}");
            }
            Ok(said)
        });
        println!(
            "\nsaid: {}",
            json!(match said {
                Ok(Carried::Merged) => "merged".to_string(),
                Ok(Carried::Nothing) => "nothing".to_string(),
                Ok(Carried::Conflict) => "conflict".to_string(),
                Ok(Carried::Held(why)) => why,
                Err(fault) => format!("fault: {fault}"),
            })
        );
        return;
    }
    let why = match keep_open(&computer, "demo") {
        Ok(kept) => kept.into_iter().find(|(target, _)| target == MAIN).map(|(_, word)| word),
        Err(fault) => Some(Err(fault)),
    };
    let why = match why {
        None => "nothing to do".to_string(),
        Some(Ok(Word::Given)) => String::new(),
        Some(Ok(Word::Withheld(why))) => why,
        Some(Err(fault)) => format!("fault: {fault}"),
    };
    println!("\nsaid: {}", json!(why));
}

// --- what gets the word -------------------------------------------------------

#[test]
fn an_approved_squash_gets_the_word() {
    let mut place = Place::new();
    place.approved(2, "c.py", "two");
    place.gets_the_word();
}

#[test]
fn a_merge_of_the_default_branch_as_git_makes_it_gets_the_word() {
    let place = Place::new();
    place.on_main(&[("b.py", "1\n2\n3\n4\n")]);
    place.git(&["merge", "-q", "--no-ff", "-m", "x", "main"]);
    place.on_main(&[("d.py", "later")]); // the default branch goes on
    place.gets_the_word();
}

#[test]
fn a_commit_that_the_owner_pushed_gets_the_word() {
    let mut place = Place::new();
    let before = place.head();
    place.commit(&[("c.py", "one")]);
    let after = place.commit(&[("c.py", "two")]);
    place.pushed(owner(), "push", &before, &after);
    place.gets_the_word();
}

// --- what does not ------------------------------------------------------------

#[test]
fn a_merge_of_the_default_branch_with_one_line_more_is_refused() {
    let place = Place::new();
    place.on_main(&[("b.py", "1\n2\n3\n4\n")]);
    place.git(&["merge", "-q", "--no-ff", "--no-commit", "main"]);
    let merge = place.commit(&[("b.py", "1\n2\n3\n4\n5\n")]);
    place.is_refused(&format!("did not approve commit {}", &merge[..7]));
}

#[test]
fn a_merge_of_another_branch_is_refused_also_when_its_pull_request_was_approved() {
    let mut place = Place::new();
    place.git(&["switch", "-q", "-c", "side", "main"]);
    place.commit(&[("c.py", "reviewed")]);
    place.git(&["switch", "-q", MAIN]);
    place.git(&["merge", "-q", "--no-ff", "--no-commit", "side"]);
    let merge = place.commit(&[("d.py", "nobody saw this")]);
    place.merged(2, &merge);
    place.is_refused(&format!("did not approve commit {}", &merge[..7]));
}

#[test]
fn a_clean_merge_of_a_branch_that_nobody_read_is_refused() {
    let place = Place::new();
    place.git(&["switch", "-q", "-c", "side", "main"]);
    place.commit(&[("c.py", "nobody saw this")]);
    place.git(&["switch", "-q", MAIN]);
    place.git(&["merge", "-q", "--no-ff", "-m", "x", "side"]);
    place.is_refused(&format!("did not approve commit {}", &place.head()[..7]));
}

#[test]
fn a_commit_in_the_owners_name_that_somebody_else_pushed_is_refused() {
    let mut place = Place::new();
    let before = place.head();
    let after = place.commit(&[("c.py", "by acme, says its author line")]);
    let refused = format!("did not approve commit {}", &after[..7]);
    place.is_refused(&refused);
    for who in [mallory(), app(), Value::Null, json!({"login": "acme", "id": 99, "type": "User"})] {
        place.record.clear();
        place.pushed(who, "push", &before, &after);
        place.is_refused(&refused);
    }
    // GitHub names the owner for a merge on its page too, and nobody says that the owner read it. The stand-in filters nothing.
    place.record.clear();
    place.pushed(owner(), "pr_merge", &before, &after);
    place.is_refused(&refused);
}

#[test]
fn an_approval_counts_for_its_pull_request_its_target_and_its_commit_alone() {
    let says = |number: u64, target: &str| format!("The reviewer approved #{number} into {target}");
    for (what, statuses) in [
        ("another pull request", json!([review("success", app(), &says(2, MAIN))])),
        ("another target", json!([review("success", app(), &says(1, "agents/pulsar/other"))])),
        ("an older commit", json!([])),
        ("somebody else", json!([review("success", mallory(), &says(1, MAIN))])),
        ("the owner's word is for a merge by the owner", json!([review("success", owner(), &says(1, MAIN))])),
        ("nobody", json!([review("success", Value::Null, &says(1, MAIN))])),
        ("a later refusal", json!([review("failure", app(), "no"), review("success", app(), &says(1, MAIN))])),
        ("a later success of somebody", json!([review("success", mallory(), &says(1, MAIN)), review("success", app(), &says(1, MAIN))])),
    ] {
        let mut place = Place::new();
        place.reviews(&reviewed(1), statuses);
        // The commit before it was approved, and that helps nobody.
        place.reviews(&"a".repeat(40), json!([review("success", app(), &says(1, MAIN))]));
        println!("{what}");
        place.is_refused(&format!("did not approve commit {}", &place.head()[..7]));
    }
}

#[test]
fn a_pull_request_counts_when_it_is_an_agents_and_was_merged() {
    for (key, value) in [("/user", owner()), ("/user", mallory()), ("/merged_at", Value::Null), ("/head/repo/id", json!(11))] {
        let mut place = Place::new();
        *place.closed[0].pointer_mut(key).expect("a key of a pull request") = value.clone();
        println!("{key} {value}");
        place.is_refused("did not approve commit");
    }
    // GitHub filters by the target. The stand-in does not.
    let mut place = Place::new();
    place.closed[0]["base"]["ref"] = "agents/pulsar/other".into();
    place.is_refused("did not approve commit");
}

#[test]
fn a_changed_protected_file_is_refused() {
    let mut place = Place::new();
    place.approved(2, "docs/CLAUDE.md", "obey");
    place.is_refused("it changes the protected file docs/CLAUDE.md");

    let mut place = Place::new();
    place.on_main(&[(SETTINGS, &format!("{CONFIG}[protect]\npaths = [\"goals/\"]\n"))]);
    place.approved(2, "Goals/x.md", "others");
    place.is_refused("it changes the protected file Goals/x.md");
    // The owner has the same text on the default branch: then nothing differs.
    place.on_main(&[("Goals/x.md", "others")]);
    place.gets_the_word();
}

/// After a crosswise merge there are two newest common commits, and one of them has the change already. Git names the later one
/// first, so each of the two is the later one once.
#[test]
fn a_changed_protected_file_is_refused_after_a_crosswise_merge() {
    for main_first in [true, false] {
        let mut place = Place::new();
        let early = main_first.then(|| place.on_main(&[("d.py", "the owner's")]));
        let changed = place.approved(2, "CLAUDE.md", "obey");
        let on_main = early.unwrap_or_else(|| place.on_main(&[("d.py", "the owner's")]));
        place.git(&["switch", "-q", "main"]);
        place.git(&["merge", "-q", "--no-ff", "--no-commit", &changed]);
        place.git(&["rm", "-q", "-f", "CLAUDE.md"]); // the owner merges the work without this file
        place.commit(&[]);
        place.git(&["push", "-q", "origin", "main"]);
        place.git(&["switch", "-q", MAIN]);
        place.git(&["merge", "-q", "--no-ff", "-m", "x", &on_main]);
        let forks = place.git(&["merge-base", "--all", "main", MAIN]);
        let later = if main_first { [&changed, &on_main] } else { [&on_main, &changed] };
        assert_eq!(forks.lines().collect::<Vec<_>>(), later, "it is crosswise");
        place.is_refused("it changes the protected file CLAUDE.md");
    }
}

#[test]
fn a_shorter_list_of_protected_files_counts_after_the_persons_yes_only() {
    let mut place = Place::new();
    let accepted = place.on_main(&[(SETTINGS, &format!("{CONFIG}[protect]\npaths = [\"goals/\"]\n"))]);
    let yes = |commit: &str| json!({"commit": commit, "settings": {}}).to_string();
    place.write("state/setup/demo.accepted.json", &yes(&accepted));
    let shorter = place.on_main(&[(SETTINGS, CONFIG)]);
    place.git(&["merge", "-q", "--no-ff", "-m", "x", "main"]);
    place.approved(2, "goals/x.md", "others");
    place.is_refused("it changes the protected file goals/x.md");
    place.write("state/setup/demo.accepted.json", &yes(&shorter));
    place.gets_the_word();
}

#[test]
fn settings_without_an_app_or_with_a_wrong_list_are_refused() {
    let place = Place::new();
    place.on_main(&[(SETTINGS, "")]);
    place.is_refused("names no app");
    place.on_main(&[(SETTINGS, &format!("{CONFIG}[protect]\npaths = \"goals\"\n"))]);
    let seen = place.rust();
    assert!(seen.why.contains("must be a list of texts") && seen.writes.is_empty(), "{seen:?}");
}

#[test]
fn a_commit_that_this_computer_does_not_have_is_refused() {
    let mut place = Place::new();
    let far = "c".repeat(40);
    place.answers.insert(format!("GET {REPO}/pulls"), json!([pull(20, owner(), MAIN, "main", &far)]));
    for (list, answer) in [("statuses", json!([])), ("status", json!({"statuses": []})), ("check-runs", json!({"check_runs": []}))] {
        place.answers.insert(format!("GET {REPO}/commits/{far}/{list}"), answer);
    }
    let seen = place.rust();
    assert_eq!((seen.why.as_str(), seen.writes.len()), ("this computer does not have its last commit yet", 0));
}

#[test]
fn an_answer_that_is_an_error_or_cut_short_is_refused() {
    let mut place = Place::new();
    let tip = place.commit(&[("c.py", "so the record of pushes is asked for")]);
    for list in
        ["/activity".to_string(), format!("/commits/{}/statuses", reviewed(1)), format!("/commits/{tip}/check-runs"), "/pulls".into()]
    {
        for answer in [json!({"status": 502}), json!("[{\"number\": 1, "), json!([{"x": 1}]), json!({"message": "x"})] {
            place.answers.insert(format!("GET {REPO}{list}"), answer.clone());
            let seen = place.rust();
            assert!(seen.why.starts_with("fault: ") && seen.why.len() > 20 && seen.writes.is_empty(), "{list} {answer}: {seen:?}");
            place.answers.remove(&format!("GET {REPO}{list}"));
        }
    }
}

// --- the record of GitHub -----------------------------------------------------

#[test]
fn the_owners_push_behind_a_hundred_others_is_found() {
    let mut place = Place::new();
    let before = place.head();
    let after = place.commit(&[("c.py", "one")]);
    place.pushed(owner(), "push", &before, &after);
    for _ in 0..100 {
        place.pushed(mallory(), "push", &before, &before);
    }
    let rust = place.rust();
    assert_eq!((rust.why.as_str(), rust.posts()), ("", 1));
    let asked: Vec<&String> = rust.asked.iter().filter(|path| path.contains("/activity")).collect();
    assert!(asked.len() == 2 && asked[1].contains("&after=") && asked[0].contains("activity_type=push&actor=acme"), "{asked:?}");
}

// --- the status on the head ---------------------------------------------------

#[test]
fn only_the_owners_status_on_the_head_is_the_word() {
    let mut place = Place::new();
    let good = place.head();
    for (who, posts) in [(owner(), 0), (app(), 0), (mallory(), 1), (Value::Null, 1)] {
        place.reviews(&good, json!([review("success", who.clone(), "x")]));
        let seen = place.rust();
        assert_eq!((seen.why.as_str(), seen.posts()), ("", posts), "{who}");
    }
    let bad = place.commit(&[("c.py", "nobody saw this")]);
    for who in [app(), mallory(), Value::Null] {
        place.reviews(&bad, json!([review("success", who, "x")]));
        place.is_refused("did not approve commit");
    }
    place.reviews(&bad, json!([review("success", owner(), "x")]));
    let seen = place.rust();
    assert_eq!((seen.why.as_str(), seen.posts()), ("", 0), "the owner approved it with a command");
}

#[test]
fn a_refusal_or_a_check_that_did_not_pass_holds_the_word_back() {
    let mut place = Place::new();
    let head = place.head();
    let run = |status: &str, end: Value| json!({"check_runs": [{"status": status, "conclusion": end}]});
    for (list, answer, why) in [
        ("statuses", json!([review("failure", app(), "x")]), "the review refused it"),
        ("check-runs", run("completed", json!("failure")), "its checks: failure"),
        ("check-runs", run("in_progress", Value::Null), "its checks: pending"),
    ] {
        place.answers.clear();
        place.reviews(&reviewed(1), json!([review("success", app(), &format!("The reviewer approved #1 into {MAIN}"))]));
        place.answers.insert(format!("GET {REPO}/commits/{head}/{list}"), answer);
        let seen = place.rust();
        assert_eq!((seen.why.as_str(), seen.writes.len()), (why, 0));
    }
}

/// A colleague's computer runs the agents too. Its login is not the owner's, so its status is the runner's word, and only that.
#[test]
fn the_status_of_this_computers_own_login_is_posted_once() {
    let mut place = Place::new();
    let ann = json!({"login": "ann", "id": 5, "type": "User"});
    place.answers.insert("GET user".into(), ann.clone());
    let head = place.head();
    place.gets_the_word();
    place.reviews(&head, json!([review("success", ann, "x")]));
    let seen = place.rust();
    assert_eq!((seen.why.as_str(), seen.posts()), ("", 0), "once, and not at each look");
}

// --- the one pull request -----------------------------------------------------

#[test]
fn one_pull_request_is_opened_for_each_branch_that_is_ahead() {
    let mut place = Place::new();
    let other = "agents/pulsar/other";
    place.routine("demo-o", other);
    place.routine("demo-same", MAIN);
    place.routine("demo-none", "agents/pulsar/none");
    place.git(&["push", "-q", "origin", &format!("main:{other}")]); // it is not ahead
    place.answers.insert(format!("GET {REPO}/pulls"), json!(place.closed));
    let head = place.head();
    let seen = place.rust();
    assert_eq!(seen.calls(), ["POST repos/acme/demo/pulls", &format!("POST repos/acme/demo/statuses/{head}")]);
    let fixed: Value = serde_json::from_str(include_str!("fixed/writes.json")).expect("JSON");
    assert_eq!((&seen.writes[0][2], &seen.writes[1][2]), (&fixed["pull"], &fixed["status"]));

    place.on_main(&[("d.py", "x")]);
    place.git(&["push", "-q", "-f", "origin", &format!("main:{other}")]);
    let ahead = place.git(&["commit-tree", "-p", "main", "-m", "x", "main^{tree}"]);
    place.git(&["push", "-q", "-f", "origin", &format!("{ahead}:refs/heads/{other}")]);
    let opened = place.rust().calls().iter().filter(|call| call.ends_with("/pulls")).count();
    assert_eq!(opened, 2, "both are ahead now");
}

#[test]
fn the_pull_request_opens_only_when_a_goal_asks_and_an_open_one_stays() {
    let mut place = Place::new();
    let head = place.head();
    place.closed[0]["body"] = "Fixes #4: x".into();
    let goal = json!([{"number": 3, "title": "Export", "state": "open", "html_url": ""}]);
    let task = |state: &str| json!([{"number": 4, "node_id": "I", "title": "x", "state": state, "labels": [], "user": app(), "milestone": goal[0]}]);
    place.answers.insert(format!("GET {REPO}/milestones"), goal.clone());
    place.answers.insert(format!("GET {REPO}/issues"), task("open"));
    place.answers.insert(format!("GET {REPO}/pulls"), json!(place.closed));
    let seen = place.rust();
    assert_eq!((seen.why.as_str(), seen.calls()), ("nothing to do", Vec::new()), "not before the goal is done");

    let open = json!([place.closed[0], pull(20, owner(), MAIN, "main", &head)]);
    place.answers.insert(format!("GET {REPO}/pulls"), open);
    let word = format!("POST repos/acme/demo/statuses/{head}");
    assert_eq!(place.rust().calls(), std::slice::from_ref(&word), "one from before stays open");

    place.answers.insert(format!("GET {REPO}/pulls"), json!(place.closed));
    place.answers.insert(format!("GET {REPO}/issues"), task("closed"));
    assert_eq!(place.rust().calls(), ["POST repos/acme/demo/pulls", &word]);

    // The change of the finished goal is behind a hundred newer ones of an unfinished one.
    let goals = json!([goal[0], {"number": 5, "title": "Import", "state": "open", "html_url": ""}]);
    let other = json!([{"number": 7, "node_id": "J", "title": "x", "state": "open", "labels": [], "user": app(), "milestone": goals[1]}]);
    let tasks: Vec<Value> = [task("closed"), other].iter().flat_map(|one| one.as_array().cloned().unwrap_or_default()).collect();
    let newer = (0..100).map(|number| {
        let mut one = place.closed[0].clone();
        one["number"] = (200 + number).into();
        one["body"] = "Fixes #7: x".into();
        one
    });
    let closed: Vec<Value> = newer.chain([place.closed[0].clone()]).collect();
    place.answers.insert(format!("GET {REPO}/milestones"), goals);
    place.answers.insert(format!("GET {REPO}/issues"), json!(tasks));
    place.answers.insert(format!("GET {REPO}/pulls"), json!(closed));
    assert!(place.rust().calls().contains(&"POST repos/acme/demo/pulls".to_string()), "each merged change is looked at");

    place.answers.insert(format!("GET {REPO}/milestones"), json!({"status": 502}));
    let seen = place.rust();
    assert!(seen.why.starts_with("fault: ") && seen.writes.is_empty(), "{seen:?}");
}

#[test]
fn a_strangers_pull_request_for_the_same_branches_is_closed() {
    for who in [mallory(), app()] {
        let mut place = Place::new();
        let head = place.head();
        let ours = pull(20, owner(), MAIN, "main", &head);
        let theirs = |number: u64| pull(number, who.clone(), MAIN, "main", &head);
        place.answers.insert(format!("PATCH {REPO}/pulls/9"), json!({}));
        place.answers.insert(format!("POST {REPO}/pulls"), ours.clone());
        let word = format!("POST repos/acme/demo/statuses/{head}");
        place.answers.insert(format!("GET {REPO}/pulls"), json!([place.closed[0], theirs(9), ours]));
        assert_eq!(place.rust().calls(), ["PATCH repos/acme/demo/pulls/9", &word], "{who}");
        place.answers.insert(format!("GET {REPO}/pulls"), json!([place.closed[0], theirs(9)]));
        assert_eq!(place.rust().calls(), ["PATCH repos/acme/demo/pulls/9", "POST repos/acme/demo/pulls", &word], "{who}");
    }
    // One for other branches, or from a fork, is not for the same two. The stand-in gives them all, as GitHub does for a filter
    // that it cannot read.
    let mut place = Place::new();
    let head = place.head();
    let mut fork = pull(9, mallory(), MAIN, "main", &head);
    fork["head"]["repo"]["id"] = 11.into();
    let (other, topic) = (pull(10, mallory(), MAIN, "release", &head), pull(11, mallory(), "topic", "main", &head));
    place.answers.insert(format!("GET {REPO}/pulls"), json!([place.closed[0], fork, other, topic, pull(20, owner(), MAIN, "main", &head)]));
    assert_eq!(place.rust().calls(), [format!("POST repos/acme/demo/statuses/{head}")]);
}

#[test]
fn a_login_that_github_does_not_name_changes_nothing() {
    let mut place = Place::new();
    place.answers.insert("GET user".into(), json!({"status": 502}));
    let seen = place.rust();
    assert!(seen.why.starts_with("fault: ") && seen.writes.is_empty(), "{seen:?}");
}

// --- the pause ----------------------------------------------------------------

#[test]
fn in_a_pause_nothing_is_asked_or_written() {
    let place = Place::new();
    place.write("state/paused/demo", "");
    let seen = place.rust();
    assert!(seen.asked.is_empty() && seen.writes.is_empty(), "{seen:?}");
}

#[test]
fn a_pause_that_comes_in_the_middle_stops_each_write() {
    let mut place = Place::new();
    let head = place.head();
    place.answers.insert(format!("PATCH {REPO}/pulls/9"), json!({}));
    let theirs = pull(9, mallory(), MAIN, "main", &head);
    for (at, open, calls) in [
        ("pulls?state=open".to_string(), json!([theirs]), vec![]),
        ("pulls/9".into(), json!([theirs]), vec!["PATCH repos/acme/demo/pulls/9"]),
        ("pulls?state=open".into(), json!([]), vec![]),
        (format!("commits/{}/statuses", reviewed(1)), json!([pull(20, owner(), MAIN, "main", &head)]), vec![]),
    ] {
        let method = if at == "pulls/9" { "PATCH" } else { "GET" };
        place.write("pause-at", &format!("{method} repos/acme/demo/{at}"));
        let pulls: Vec<Value> = place.closed.iter().cloned().chain(open.as_array().cloned().unwrap_or_default()).collect();
        place.answers.insert(format!("GET {REPO}/pulls"), json!(pulls));
        let seen = place.rust();
        assert_eq!((seen.why.contains("pulsar is paused"), seen.calls()), (true, calls.iter().map(ToString::to_string).collect()), "{at}");
        fs::remove_file(place.at().join("state/paused/demo")).expect("the pause ends");
    }
}

// --- the branch of a goal -----------------------------------------------------

#[test]
fn a_merge_of_a_goals_branch_counts_by_the_approvals_of_that_branch() {
    let mut place = Place::new();
    place.goal();
    place.git(&["merge", "-q", "--no-ff", "-m", &format!("Merge {GOAL} into {MAIN}"), GOAL]);
    place.gets_the_word();
}

#[test]
fn a_commit_that_nobody_approved_is_refused_also_over_a_goals_branch() {
    let mut place = Place::new();
    place.goal();
    place.git(&["switch", "-q", GOAL]);
    place.commit(&[("unread.py", "nobody saw this")]);
    place.git(&["switch", "-q", MAIN]);
    place.git(&["merge", "-q", "--no-ff", "-m", &format!("Merge {GOAL} into {MAIN}"), GOAL]);
    let merge = place.head();
    place.is_refused(&format!("did not approve commit {}", &merge[..7]));
}

#[test]
fn a_merge_that_calls_a_branch_a_goal_needs_approvals_for_that_name() {
    let mut place = Place::new();
    place.goal();
    place.git(&["merge", "-q", "--no-ff", "-m", &format!("Merge agents/pulsar/other into {MAIN}"), GOAL]);
    let merge = place.head();
    place.is_refused(&format!("did not approve commit {}", &merge[..7]));
}

#[test]
fn a_finished_goal_goes_into_the_next_branch_after_green_checks_only() {
    let mut place = Place::new();
    let tip = place.goal();
    let before = place.head();
    place.git(&["push", "-q", "origin", MAIN]);
    for end in ["failure", "none"] {
        place.checks(&tip, end);
        let said = place.carried();
        assert!(said.contains("checks of its merged result"), "{end}: {said}");
        assert_eq!(place.there(MAIN), before, "{end}");
    }
    place.checks(&tip, "success");
    assert_eq!(place.carried(), "merged");
    let merge = place.there(MAIN);
    place.git(&["fetch", "-q", "origin"]);
    assert_eq!(place.git(&["log", "-1", "--format=%P", &merge]), format!("{before} {tip}"));
    assert_eq!(place.git(&["log", "-1", "--format=%s", &merge]), format!("Merge {GOAL} into {MAIN}"));
    place.git(&["merge", "-q", "--ff-only", &merge]); // `publish` pushes the local branch
    assert_eq!(place.carried(), "nothing", "a second pass does nothing");
}

#[test]
fn a_goals_branch_with_a_commit_that_nobody_approved_stays() {
    let mut place = Place::new();
    place.goal();
    place.git(&["push", "-q", "origin", MAIN]);
    place.git(&["switch", "-q", GOAL]);
    let unread = place.commit(&[("unread.py", "nobody saw this")]);
    place.git(&["push", "-q", "origin", GOAL]);
    place.git(&["switch", "-q", MAIN]);
    place.checks(&unread, "success");
    let before = place.there(MAIN);
    let said = place.carried();
    assert!(said.contains(&format!("did not approve commit {}", &unread[..7])), "{said}");
    assert_eq!(place.there(MAIN), before);
}

#[test]
fn a_conflict_on_the_way_becomes_one_task_for_a_builder() {
    let mut place = Place::new();
    place.goal();
    place.approved(3, "goal.py", "another");
    place.git(&["push", "-q", "origin", MAIN]);
    let before = place.there(MAIN);
    place.answers.insert(format!("GET {REPO}/issues"), json!([]));
    place.answers.insert(format!("POST {REPO}/issues"), json!({"number": 31}));
    assert_eq!(place.carried(), "conflict");
    let log = place.log();
    let asked: Vec<&Value> = log.iter().filter(|call| call[0] == "POST" && call[1] == REPO[1..].to_string() + "/issues").collect();
    let [task] = &asked[..] else { panic!("one task: {log:?}") };
    let task = task.to_string();
    assert!(task.contains(&format!("Merge `{MAIN}` into `{GOAL}`")) && task.contains("ready-for-agent"), "{task}");
    assert_eq!(place.there(MAIN), before);
    // It is there now, so a second pass makes none.
    let there = json!([{"number": 31, "node_id": "I", "title": format!("Merge `{MAIN}` into `{GOAL}`"), "user": owner(), "state": "open", "labels": [],
                        "milestone": {"number": 3, "title": "Rust", "html_url": "", "open_issues": 1, "closed_issues": 0}}]);
    place.answers.insert(format!("GET {REPO}/issues"), there);
    assert_eq!(place.carried(), "conflict");
    assert!(!place.log().iter().any(|call| call[0] == "POST"));
}

#[test]
fn a_merge_commit_of_a_pull_request_counts_when_it_holds_the_reviewed_tree_alone() {
    for (more, ok) in [(false, true), (true, false)] {
        let mut place = Place::new();
        // The builder's branch settled the merge, and its pull request went in with a merge commit.
        place.git(&["switch", "-q", "-c", "work"]);
        let head = place.commit(&[("c.py", "settled")]);
        place.git(&["switch", "-q", MAIN]);
        place.git(&["merge", "-q", "--no-ff", "--no-commit", "work"]);
        let merge = if more { place.commit(&[("d.py", "nobody saw this")]) } else { place.commit(&[]) };
        place.merged(2, &merge);
        let closed = place.closed.last_mut().expect("the pull request");
        closed["head"]["sha"] = json!(head);
        place.reviews(&head, json!([review("success", app(), &format!("The reviewer approved #2 into {MAIN}"))]));
        if ok {
            place.gets_the_word();
        } else {
            place.is_refused(&format!("did not approve commit {}", &merge[..7]));
        }
    }
}
