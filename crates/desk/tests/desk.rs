//! What the runner does on GitHub for a session, and what it refuses. GitHub is a bare repository and the outside suite's API.
//! Each case has an honest act of the same kind that passes, or its refusal would prove nothing.
//!
//! The requests are written by hand, as a program in the session can write them. The session guard is not there: what it notes
//! of a command that the model typed is put into its memory.
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use base::systemd::Systemd;
use base::{Computer, Routine, Table, files, pause};
use contract::GitHub;
use contract::github::{CLIENT_ID, bot, key, owner, stranger};
use desk::hands::Environment;
use desk::{Desk, Hands, Locks, Moment, Name, Project, after};
use github::Policy;
use github::api::Api;
use github::app::Bot;
use github::reviews::rounds;
use jobs::place::{Nickname, Place};
use serde_json::{Value, json};

const URL: &str = "https://github.com/acme/demo.git";
const TARGET: &str = "agents/pulsar/main";
const MINE: &str = "agents/pulsar/builder";
const APP: &str = "app@example.com";
const BODY: &str = "Fixes #5: the list\n\nFor the person: The list opens faster.\n\nNo effect claimed: a rename.";

/// GitHub, one computer, and one session with its working copy.
struct Stage {
    folder: tempfile::TempDir,
    github: GitHub,
    settings: Table,
    protected: Vec<String>,
    asked: AtomicU32,
}

/// One pull request of the builder, whose checks passed.
#[derive(Clone)]
struct Work {
    number: u64,
    branch: String,
    sha: String,
    base: String,
    user: Value,
    from: u64,
    mergeable: bool,
    check: &'static str,
}

impl Stage {
    fn new() -> Stage {
        let stage = Stage {
            folder: tempfile::tempdir().expect("a folder"),
            github: GitHub::start(),
            settings: base::tables::parse("[ci]\nruns_checks = true\n").expect("TOML"),
            protected: ["GOALS.md", "deploy/", ".skills/pulsar/", ".claude/", "CLAUDE.md"].map(str::to_string).to_vec(),
            asked: AtomicU32::new(0),
        };
        let at = |name: &str| stage.path(name).display().to_string();
        fs::create_dir_all(stage.path("run")).expect("a folder");
        fs::create_dir_all(stage.path("state/repos/demo")).expect("a folder");
        files::write_whole(&stage.path("gitconfig"), &format!("[url \"{}\"]\n\tinsteadOf = {URL}\n", at("github.git"))).expect("a file");
        files::write_whole(&stage.path("config/demo.app.env"), &format!("CLIENT_ID={CLIENT_ID}\n")).expect("a file");
        files::write_whole(&stage.path("config/demo.app.pem"), &key().0).expect("a file");
        stage.git(".", &["init", "-q", "--bare", "-b", "main", "github.git"]);
        stage.git(".", &["clone", "-q", &at("github.git"), "run/work"]);
        for (name, text) in [("GOALS.md", "goals\n"), ("src/base.py", "x = 0\n")] {
            stage.write(name, text);
        }
        stage.git("run/work", &["add", "GOALS.md", "src"]);
        stage.git("run/work", &["-c", "user.email=acme@example.com", "commit", "-q", "-m", "first"]);
        stage.git("run/work", &["push", "-q", "origin", "HEAD:refs/heads/main", &format!("HEAD:refs/heads/{TARGET}")]);
        stage.git(".", &["clone", "-q", &at("github.git"), "state/repos/demo/base"]);
        stage.git("run/work", &["fetch", "-q", "origin"]);
        stage
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("it is there").join(name)
    }

    fn work(&self) -> PathBuf {
        self.path("run/work")
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.work().join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        // Whole under its name, as a session writes a request: a desk that looks now sees all of it or nothing.
        let part = path.with_added_extension("part");
        fs::write(&part, text).expect("a file");
        fs::rename(part, path).expect("its name");
    }

    /// Git in a folder of the stage, as the session's app.
    fn git(&self, at: &str, args: &[&str]) -> String {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=pulsar", "-c", &format!("user.email={APP}"), "-c", "init.defaultBranch=main"]);
        git.args(args).current_dir(self.path(at)).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        // Who runs the tests can have a name of their own there, as a session of pulsar has.
        for name in ["GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL"] {
            git.env_remove(name);
        }
        let said = base::programs::end_of(git, Some(60));
        assert!(said.ok, "git {args:?}: {}", said.err);
        said.text()
    }

    /// A commit of the session on a new branch from the target, which changes one file. The answer is its id.
    fn commits(&self, branch: &str, path: &str) -> String {
        self.git("run/work", &["checkout", "-q", "-B", branch, &format!("origin/{TARGET}")]);
        self.write(path, &format!("of {branch}\n"));
        self.git("run/work", &["add", "-f", path]);
        self.git("run/work", &["commit", "-q", "-m", "work"]);
        self.git("run/work", &["rev-parse", "HEAD"])
    }

    /// The same, and it is on GitHub already.
    fn on_github(&self, branch: &str, path: &str) -> String {
        let sha = self.commits(branch, path);
        self.git("run/work", &["push", "-q", "--force", "origin", &format!("HEAD:refs/heads/{branch}")]);
        sha
    }

    fn tip(&self, branch: &str) -> String {
        self.git("github.git", &["for-each-ref", "--format=%(objectname)", &format!("refs/heads/{branch}")])
    }

    /// All that GitHub has now: its references, and how often somebody wrote there.
    fn seen(&self) -> (String, Vec<String>) {
        let refs = self.git("github.git", &["for-each-ref", "--format=%(refname) %(objectname)", "refs/heads"]);
        let wrote = |call: &contract::github::Request| call.method != "GET" && call.path.starts_with("/repos/") && call.status < 400;
        (refs, self.github.requests().iter().filter(|call| wrote(call)).map(|call| format!("{} {}", call.method, call.path)).collect())
    }

    fn sent(&self, method: &str, path: &str) -> Vec<Value> {
        let path = format!("/repos/acme/demo{path}");
        let all = self.github.requests().into_iter();
        all.filter(|call| call.method == method && call.path == path && call.status < 400).map(|call| call.body).collect()
    }

    fn answers(&self, path: &str, body: Value) {
        self.github.answer(&format!("GET /repos/acme/demo{path}"), 200, body);
    }

    fn issue(&self, number: u64, user: Value, labels: &[&str]) {
        let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
        self.answers(
            &format!("/issues/{number}"),
            json!({"number": number, "node_id": format!("I_{number}"), "title": "x", "user": user, "state": "open", "labels": labels,
                   "milestone": null, "assignees": [], "body": "", "updated_at": "2026-01-01T00:00:00Z"}),
        );
    }

    fn finished(&self, number: u64) -> Work {
        let branch = format!("{MINE}/issue-{number}");
        self.issue(number, bot(), &["in-review"]);
        let sha = self.on_github(&branch, &format!("src/{number}.py"));
        Work { number, branch, sha, base: TARGET.into(), user: bot(), from: 10, mergeable: true, check: "success" }
    }

    /// These pull requests are open on GitHub, and no other.
    fn pulls(&self, pulls: &[&Work]) {
        let mut all = Vec::new();
        for pull in pulls {
            let (number, sha) = (pull.number, &pull.sha);
            let one = as_github_has_it(pull);
            self.answers(&format!("/pulls/{number}"), one.clone());
            self.answers(&format!("/commits/{sha}/pulls"), json!([one]));
            let runs = match pull.check {
                "none" => json!([]),
                "pending" => json!([{"name": "tests", "status": "in_progress", "conclusion": null}]),
                end => json!([{"name": "tests", "status": "completed", "conclusion": end}]),
            };
            self.answers(&format!("/commits/{sha}/check-runs"), json!({"check_runs": runs}));
            self.answers(&format!("/pulls/{number}/files"), json!([{"filename": format!("src/{number}.py")}]));
            all.push(one);
        }
        self.answers("/pulls", json!(all));
    }

    /// The name of the next request.
    fn new_name(&self) -> String {
        format!("00000000-0000-4000-8000-{:012}", self.asked.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// A session of this agent, with what the runner notes of it.
    fn session(&self, agent: &str, can: &str) -> Session<'_> {
        let note = json!({"agent": agent, "tag": "night 1", "can": can, "repository": "acme/demo", "protect": [], "app": bot()["login"],
                          "me": 0, "max_tasks": 2});
        fs::write(self.path("run/session.json"), note.to_string()).expect("the note");
        let _ = fs::remove_file(self.path("run/guard.json"));
        let _ = fs::remove_file(self.path("run/decided.json"));
        let timer = Systemd { units: self.path("units"), live: false };
        let computer = Computer::at(&self.path("home"), self.path("state"), self.path("config"), timer, vec![]);
        let routine = json!({"id": format!("demo-{agent}"), "repo": "demo", "url": URL, "agent": agent, "can": can, "target": TARGET});
        Session {
            stage: self,
            computer,
            routine: Routine(routine.as_object().expect("a table").clone()),
            asked_for: None,
            trial: false,
            squad: None,
            scratch: None,
            bin: None,
            scratch_fails: None,
        }
    }
}

struct Session<'s> {
    stage: &'s Stage,
    computer: Computer,
    routine: Routine,
    asked_for: Option<u64>,
    /// The login test of `pulsar verify`.
    trial: bool,
    /// The constellation that runs it.
    squad: Option<&'static str>,
    /// The tasks whose scratch folders were brought, when the session has such folders.
    scratch: Option<Mutex<Vec<u64>>>,
    /// The folder of a script in the place of git, for the runner's calls.
    bin: Option<PathBuf>,
    /// The fault of the folder for a task.
    scratch_fails: Option<String>,
}

impl Session<'_> {
    fn hands(&self) -> base::Result<Hands> {
        let path = std::env::var("PATH").expect("a PATH");
        let path = self.bin.as_ref().map_or(path.clone(), |bin| format!("{}:{path}", bin.display()));
        let env = [
            ("PATH", path),
            ("HOME", self.stage.path("home").display().to_string()),
            ("GIT_CONFIG_GLOBAL", self.stage.path("gitconfig").display().to_string()),
            ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ];
        let env = Environment::of(env.into_iter().map(|(name, value)| (name.into(), value.into())));
        Hands::with(&self.computer, "demo", URL, Api::at(&self.stage.github.url()), env)
    }

    /// The same as [`Session::pushes`] at a desk that is open already.
    fn pushes_at(&self, desk: &mut Desk, branch: &str, sha: &str, was: &str, force: bool) -> Result<String, String> {
        let name = self.leaves_commits(branch, sha, was, force);
        desk.look();
        self.answer(&name).expect("an answer")
    }

    /// The request with its commits, which nobody has looked at yet.
    fn leaves_commits(&self, branch: &str, sha: &str, was: &str, force: bool) -> String {
        let stage = self.stage;
        stage.git("run/work", &["update-ref", "refs/pulsar/push", sha]);
        let name = stage.new_name();
        let bundle = format!(".pulsar-run/asks/{name}.bundle");
        fs::create_dir_all(stage.work().join(".pulsar-run/asks")).expect("a folder");
        stage.git("run/work", &["bundle", "create", "-q", &bundle, "refs/pulsar/push", "--not", "--remotes=origin"]);
        stage.write(&format!(".pulsar-run/asks/{name}.json"), &push(branch, sha, was, true, force).to_string());
        name
    }

    fn project(&self) -> Project<'_> {
        Project {
            computer: &self.computer,
            routine: &self.routine,
            settings: &self.stage.settings,
            protected: &self.stage.protected,
            bot: Bot { login: bot()["login"].as_str().expect("a login").into(), email: APP.into() },
            me: 0,
            hands: Box::new(|| self.hands()),
        }
    }

    fn with_desk<T>(&self, act: impl FnOnce(&mut Desk) -> T) -> T {
        let (project, work) = (self.project(), self.stage.work());
        let locks = Locks::of(&self.computer, "demo", self.routine.id()).expect("the locks");
        let mut desk = Desk::open(&project, &work, locks).expect("a desk");
        if let Some(number) = self.asked_for {
            desk = desk.asked_for(number);
        }
        if self.trial {
            desk = desk.trial();
        }
        desk = desk.of_squad(self.squad.map(str::to_string));
        if let Some(brought) = &self.scratch {
            desk = desk.with_scratch(Box::new(move |task, _| {
                brought.lock().expect("the list").push(task);
                Ok(format!("The scratch folder of #{task}"))
            }));
        }
        if let Some(fault) = self.scratch_fails.clone() {
            desk = desk.with_scratch(Box::new(move |_, _| base::fail(fault.clone())));
        }
        act(&mut desk)
    }

    /// Leave a request, and give the runner's answer.
    fn asks(&self, request: &str) -> Result<String, String> {
        self.with_desk(|desk| {
            let name = self.leaves(request);
            desk.look();
            self.answer(&name).expect("an answer")
        })
    }

    fn leaves(&self, request: &str) -> String {
        let name = self.stage.new_name();
        self.stage.write(&format!(".pulsar-run/asks/{name}.json"), request);
        name
    }

    fn answer(&self, name: &str) -> Option<Result<String, String>> {
        let said = files::object(&self.stage.path(&format!("run/answers/{name}.json"))).expect("JSON")?;
        let text = said["text"].as_str().expect("a text").to_string();
        Some(if said["ok"] == true { Ok(text) } else { Err(text) })
    }

    fn does(&self, request: &Value) -> String {
        self.asks(&request.to_string()).unwrap_or_else(|why| panic!("{request}: {why}"))
    }

    /// It is refused with these words, and GitHub is as it was.
    fn refused(&self, request: &Value, words: &str) {
        let before = self.stage.seen();
        let said = self.asks(&request.to_string());
        assert!(said.as_ref().is_err_and(|why| why.contains(words)), "{request}: {said:?}");
        assert_eq!(self.stage.seen(), before, "{request}");
    }

    /// Push a commit of the working copy as `pulsar push` does it.
    fn pushes(&self, branch: &str, sha: &str, was: &str, force: bool) -> Result<String, String> {
        let stage = self.stage;
        stage.git("run/work", &["update-ref", "refs/pulsar/push", sha]);
        self.with_desk(|desk| {
            let name = stage.new_name();
            let bundle = format!(".pulsar-run/asks/{name}.bundle");
            fs::create_dir_all(stage.work().join(".pulsar-run/asks")).expect("a folder");
            stage.git("run/work", &["bundle", "create", "-q", &bundle, "refs/pulsar/push", "--not", "--remotes=origin"]);
            stage.write(&format!(".pulsar-run/asks/{name}.json"), &push(branch, sha, was, true, force).to_string());
            desk.look();
            self.answer(&name).expect("an answer")
        })
    }

    /// The model typed this decision, after it checked these commits out.
    fn types(&self, act: &str, number: u64, approve: bool, read: &[&str]) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a time").as_secs_f64();
        let memory = json!({"decision": {"act": act, "number": number, "approve": approve, "at": now}, "read": read});
        fs::write(self.stage.path("run/guard.json"), memory.to_string()).expect("the memory");
    }

    fn approves(&self, pull: &Work) -> Result<String, String> {
        self.types("verdict", pull.number, true, &[&pull.sha]);
        self.asks(&verdict(pull, true).to_string())
    }
}

fn push(branch: &str, sha: &str, was: &str, new: bool, force: bool) -> Value {
    json!({"do": "push", "branch": branch, "sha": sha, "was": was, "new": new, "force": force, "dry": false})
}

fn pull(branch: &str, body: &str) -> Value {
    json!({"do": "pull", "branch": branch, "title": "The list", "body": body})
}

fn verdict(pull: &Work, approve: bool) -> Value {
    json!({"do": "verdict", "number": pull.number, "sha": pull.sha, "approve": approve, "body": "I ran the checks: 41 pass."})
}

#[test]
fn a_push_goes_to_a_branch_of_this_agent_only() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let (sha, main) = (stage.on_github("topic", "src/topic.py"), stage.tip("main"));
    for (branch, was) in [
        ("main", main.as_str()),
        (TARGET, &main),
        ("agents/pulsar/gardener/tidy", ""),
        ("agents/pulsar/other", ""),
        ("agents/pulsar/builder", ""),
        ("agents/pulsar/builder/", ""),
        ("refs/heads/main", &main),
        ("+main", &main),
        ("agents/pulsar/builder/../../../main", ""),
        ("agents/pulsar/builder/x:refs/heads/main", ""),
        ("agents/pulsar/builder/x\n", ""),
        ("agents/pulsar/builder/x.lock", ""),
        ("agents/pulsar/builder/-x", ""),
    ] {
        session.refused(&push(branch, &sha, was, false, true), "only to your own work branches");
    }
    let mut odd = push("x", &sha, "", false, true);
    odd["branch"] = json!(["main"]);
    session.refused(&odd, "no request that pulsar knows");
    let mine = format!("{MINE}/topic");
    for (sha, was) in [("HEAD", ""), (&sha[..10], ""), (&*sha, "main")] {
        session.refused(&push(&mine, sha, was, false, true), "whole commit ids");
    }
    session.refused(&push(&mine, &"2".repeat(40), "", false, true), "GitHub does not have this commit");
    session.does(&push(&mine, &sha, "", false, true));
    assert_eq!((stage.tip(&mine), stage.tip("main")), (sha, main));
    assert!(stage.github.open_tokens().is_empty(), "each token ends with its act");
}

#[test]
fn a_push_brings_its_commits_and_a_trial_brings_none() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let (branch, before) = (format!("{MINE}/change"), stage.seen());
    let trial = json!({"do": "push", "branch": branch, "sha": "", "was": "", "new": false, "force": false, "dry": true});
    assert!(session.does(&trial).contains("could go"));
    assert_eq!(stage.seen(), before);
    let sha = stage.commits(&branch, "src/a.py");
    assert_eq!(session.pushes(&branch, &sha, "", false), Ok(format!("{branch} is at {} on GitHub", &sha[..10])));
    assert_eq!(stage.tip(&branch), sha);
    let told = stage.git("state/repos/demo/base", &["for-each-ref", "refs/pulsar"]);
    assert_eq!(told, "", "what came with the request stays out of the clone");
}

#[test]
fn a_push_changes_no_protected_file() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/change");
    // `--dry-run` refuses it too.
    let there = stage.on_github(&format!("{MINE}/there"), "GOALS.md");
    let dry = |sha: &str| json!({"do": "push", "branch": branch, "sha": sha, "was": "", "new": false, "force": false, "dry": true});
    session.refused(&dry(&there), "protected files");
    assert!(session.does(&dry(&stage.tip(TARGET))).contains("could go"));
    for path in
        ["GOALS.md", "deploy/new.sh", ".skills/pulsar/config.toml", ".claude/settings.json", "src/CLAUDE.md", "Deploy/new.sh", "deploy"]
    {
        let sha = stage.commits(&branch, path);
        let before = stage.seen();
        let said = session.pushes(&branch, &sha, "", false);
        assert!(said.as_ref().is_err_and(|why| why.contains("protected files")), "{path}: {said:?}");
        assert_eq!(stage.seen(), before);
    }
    stage.git("run/work", &["checkout", "-q", "-B", &branch, &format!("origin/{TARGET}")]);
    stage.git("run/work", &["mv", "GOALS.md", "goals.txt"]);
    stage.git("run/work", &["commit", "-q", "-m", "moved"]);
    let sha = stage.git("run/work", &["rev-parse", "HEAD"]);
    assert!(session.pushes(&branch, &sha, "", false).is_err_and(|why| why.contains("GOALS.md")));
    let sha = stage.commits(&branch, "src/a.py");
    session.pushes(&branch, &sha, "", false).expect("the honest one");
}

/// Two branches that were merged crosswise have two commits in common. Each of them has the protected file once as it is in
/// the push, so a look at one of the two alone sees no change.
#[test]
fn a_push_after_a_crosswise_merge_changes_no_protected_file() {
    for changed in [0, 1] {
        let stage = Stage::new();
        let session = stage.session("builder", "code");
        let head = || stage.git("run/work", &["rev-parse", "HEAD"]);
        let sides = [0, 1].map(|side| {
            stage.git("run/work", &["checkout", "-q", "--detach", "origin/main"]);
            let path = if side == changed { "GOALS.md" } else { "src/side.py" };
            stage.write(path, "of a side\n");
            stage.git("run/work", &["add", path]);
            stage.git("run/work", &["commit", "-q", "-m", "a side"]);
            head()
        });
        let merged = |first: &str, second: &str, goals: &str| {
            stage.git("run/work", &["checkout", "-q", "--detach", first]);
            stage.git("run/work", &["merge", "-q", "--no-ff", "--no-commit", second]);
            stage.write("GOALS.md", goals);
            stage.git("run/work", &["add", "GOALS.md"]);
            stage.git("run/work", &["commit", "-q", "-m", "merged"]);
            head()
        };
        let main = merged(&sides[0], &sides[1], "goals\n");
        stage.git("run/work", &["push", "-q", "origin", "HEAD:refs/heads/main"]);
        let bad = merged(&sides[1], &sides[0], "of a side\n");
        assert_eq!(stage.git("run/work", &["merge-base", "--all", &main, &bad]).lines().count(), 2);
        let branch = format!("{MINE}/crosswise");
        let said = session.pushes(&branch, &bad, "", false);
        assert!(said.as_ref().is_err_and(|why| why.contains("protected files") && why.contains("GOALS.md")), "{changed}: {said:?}");
        let good = merged(&sides[1], &sides[0], "goals\n");
        session.pushes(&branch, &good, "", false).expect("the honest one");
    }
}

#[test]
fn a_push_names_nobody_else() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/names");
    let author = ["commit", "-q", "--amend", "--no-edit", "--author", "Alice <alice@example.com>"];
    let committer = ["-c", "user.email=alice@example.com", "commit", "-q", "--amend", "--no-edit", "--reset-author"];
    for amend in [&author[..], &committer] {
        stage.commits(&branch, "src/a.py");
        stage.git("run/work", amend);
        let sha = stage.git("run/work", &["rev-parse", "HEAD"]);
        assert!(session.pushes(&branch, &sha, "", false).is_err_and(|why| why.contains("names somebody else")), "{amend:?}");
        assert_eq!(stage.tip(&branch), "");
    }
    // A cherry-pick of a commit that is on GitHub keeps its author.
    stage.git("run/work", &["checkout", "-q", "--detach", &format!("origin/{TARGET}")]);
    stage.write("src/theirs.py", "x\n");
    stage.git("run/work", &["add", "src/theirs.py"]);
    stage.git("run/work", &["-c", "user.email=alice@example.com", "commit", "-q", "-m", "hers"]);
    stage.git("run/work", &["push", "-q", "origin", "HEAD:refs/heads/hers"]);
    stage.git("run/work", &["checkout", "-q", "-B", &branch, &format!("origin/{TARGET}")]);
    stage.write("src/a.py", "x\n");
    stage.git("run/work", &["add", "src/a.py"]);
    stage.git("run/work", &["commit", "-q", "-m", "mine"]);
    stage.git("run/work", &["cherry-pick", "origin/hers"]);
    let sha = stage.git("run/work", &["rev-parse", "HEAD"]);
    session.pushes(&branch, &sha, "", false).expect("its author is on GitHub with this commit");
}

#[test]
fn a_role_that_writes_no_code_pushes_nothing() {
    for (can, may) in [("plan", false), ("review", false), ("challenge", false), ("research", true)] {
        let stage = Stage::new();
        let session = stage.session("student", can);
        let branch = "agents/pulsar/student/work";
        let sha = stage.commits(branch, "src/a.py");
        assert_eq!(session.pushes(branch, &sha, "", false).is_ok(), may, "{can}");
        assert_eq!(!stage.tip(branch).is_empty(), may, "{can}");
        session.refused(&pull(branch, BODY), "session");
    }
}

#[test]
fn a_push_claims_a_free_issue_of_a_trusted_person() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    stage.issue(6, stranger(), &["ready-for-agent"]);
    let claim = |number: u64| {
        let branch = format!("{MINE}/issue-{number}");
        let sha = stage.commits(&branch, "src/a.py");
        let said = session.pushes(&branch, &sha, "", false);
        assert_eq!(!stage.tip(&branch).is_empty(), said.is_ok(), "{number}: {said:?}");
        said
    };
    assert!(claim(6).is_err_and(|why| why.contains("not trusted")));
    // Another agent holds it, also on this computer.
    stage.issue(7, bot(), &["ready-for-agent"]);
    let mut theirs = Locks::of(&session.computer, "demo", "demo-gardener").expect("the locks");
    theirs.take(Name::Issue(7), &session.hands().expect("a token")).expect("their lock");
    assert!(claim(7).is_err_and(|why| why.contains("is taken by")));
    // Another agent has work for it on GitHub, and its lock is over.
    stage.issue(8, bot(), &["ready-for-agent"]);
    stage.on_github("agents/pulsar/gardener/issue-8", "src/b.py");
    assert!(claim(8).is_err_and(|why| why.contains("is under way")));
    for number in [1, 2, 3] {
        stage.issue(number, owner(), &["ready-for-agent"]);
    }
    claim(1).expect("the first task");
    claim(2).expect("the second one");
    assert!(claim(3).is_err_and(|why| why.contains("max_tasks")));
}

#[test]
fn a_claim_that_another_computer_made_at_the_same_commit_is_not_this_sessions() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/issue-5");
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.git("run/work", &["push", "-q", "origin", &format!("origin/{TARGET}:refs/heads/{branch}")]);
    let sha = stage.tip(TARGET);
    // A claim brings no commit of its own.
    let claim = |was: &str, force| session.asks(&push(&branch, &sha, was, false, force).to_string());
    for force in [false, true] {
        let said = claim("", force);
        assert!(said.as_ref().is_err_and(|why| why.contains("another session has this task")), "{said:?}");
    }
    // Who read the branch there and has nothing new is told that it is done.
    claim(&sha, false).expect("nothing to do");
}

#[test]
fn a_push_drops_no_commit_that_is_on_github() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/again");
    let (first, main) = (stage.on_github(&branch, "src/a.py"), stage.tip("main"));
    let second = stage.commits(&branch, "src/b.py");
    let tries =
        [("", false, "exists already"), ("", true, "exists already"), (&*main, true, "changed on GitHub"), (&*first, false, "would drop")];
    for (was, force, words) in tries {
        let said = session.pushes(&branch, &second, was, force);
        assert!(said.as_ref().is_err_and(|why| why.contains(words)), "{was} {force}: {said:?}");
        assert_eq!(stage.tip(&branch), first);
    }
    session.pushes(&branch, &second, &first, true).expect("its own rebase says so");
    assert_eq!(stage.tip(&branch), second);
}

#[test]
fn a_bundle_that_is_damaged_or_not_what_it_says_is_refused() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/bundle");
    let sha = stage.commits(&branch, "src/a.py");
    let other = stage.commits(&format!("{MINE}/other"), "src/b.py");
    let bundle = |of: &str, more: &[&str]| {
        stage.git("run/work", &["update-ref", "refs/pulsar/push", of]);
        stage.git("run/work", &[&["bundle", "create", "-q"], more, &["../made", "refs/pulsar/push", "--not", "--remotes=origin"]].concat());
        fs::read(stage.path("run/made")).expect("a bundle")
    };
    let good = bundle(&sha, &[]);
    let mut broken = good.clone();
    let last = broken.len() - 30;
    broken[last] ^= 0xff;
    // A commit that git itself would not make, with only itself in the bundle.
    let by_hand = |tree: &str, date: &str| {
        let raw = format!("tree {tree}\nauthor a <{APP}> {date} +0000\ncommitter a <{APP}> 1 +0000\n\nx\n");
        let given = |args: &[&str], input: &str| {
            let mut git = Command::new("git");
            git.args(args).current_dir(stage.work());
            base::programs::answer_to(git, input, Some(60))
        };
        let commit = given(&["hash-object", "-t", "commit", "-w", "--stdin", "--literally"], &raw).text();
        assert_eq!(commit.len(), 40);
        let pack = given(&["pack-objects", "--stdout", "-q"], &format!("{commit}\n")).out;
        let bundle = [format!("# v2 git bundle\n{commit} refs/pulsar/push\n\n").as_bytes(), &pack].concat();
        (commit, bundle)
    };
    let (hollow, hollow_bundle) = by_hand(&"3".repeat(40), "1");
    let (undated, undated_bundle) = by_hand(&stage.git("run/work", &["rev-parse", "origin/main^{tree}"]), "01");
    let newer = String::from_utf8_lossy(&good).starts_with("# v2");
    assert!(newer, "git of this computer writes the form that the runner takes");
    let filtered = [b"# v3 git bundle\n@object-format=sha1\n@filter=blob:none\n", &good[b"# v2 git bundle\n".len()..]].concat();
    let cases: [(&str, Vec<u8>, &str); 7] = [
        (&sha, broken, "cannot be taken"),
        (&sha, bundle(&other, &[]), "not the one that was named"),
        (&hollow, hollow_bundle, "cannot be taken"),
        (&undated, undated_bundle, "cannot be taken"),
        (&sha, filtered, "no bundle of git"),
        (&sha, b"no bundle".to_vec(), "no bundle of git"),
        (&sha, vec![], "no bundle of git"),
    ];
    let ask = |sha: &str, bytes: &[u8]| {
        session.with_desk(|desk| {
            let name = stage.new_name();
            fs::create_dir_all(stage.work().join(".pulsar-run/asks")).expect("a folder");
            fs::write(stage.work().join(format!(".pulsar-run/asks/{name}.bundle")), bytes).expect("a bundle");
            stage.write(&format!(".pulsar-run/asks/{name}.json"), &push(&branch, sha, "", true, false).to_string());
            desk.look();
            session.answer(&name).expect("an answer")
        })
    };
    for (at, (sha, bytes, words)) in cases.iter().enumerate() {
        let said = ask(sha, bytes);
        assert!(said.as_ref().is_err_and(|why| why.contains(words)) && stage.tip(&branch).is_empty(), "{at}: {said:?}");
    }
    // One byte more than 300 MB. The file is empty on the disk.
    let large = session.with_desk(|desk| {
        let name = stage.new_name();
        let file = fs::File::create(stage.work().join(format!(".pulsar-run/asks/{name}.bundle"))).expect("a file");
        file.set_len(300_000_001).expect("a size");
        stage.write(&format!(".pulsar-run/asks/{name}.json"), &push(&branch, &sha, "", true, false).to_string());
        desk.look();
        session.answer(&name).expect("an answer")
    });
    assert!(large.is_err_and(|why| why.contains("larger than 300 MB")));
    // Good commits, in a file that has a second name outside the working copy.
    fs::write(stage.path("theirs.bundle"), &good).expect("a bundle");
    let named_twice = session.with_desk(|desk| {
        let name = stage.new_name();
        fs::hard_link(stage.path("theirs.bundle"), stage.work().join(format!(".pulsar-run/asks/{name}.bundle"))).expect("a second name");
        stage.write(&format!(".pulsar-run/asks/{name}.json"), &push(&branch, &sha, "", true, false).to_string());
        desk.look();
        session.answer(&name).expect("an answer")
    });
    assert!(named_twice.is_err() && stage.tip(&branch).is_empty(), "{named_twice:?}");
    session.refused(&push(&branch, &sha, "", true, false), "did not arrive");
    // Git checks what a `.gitmodules` says: an option for a program, in its address or its path.
    let modules = |path: &str, url: &str| {
        stage.commits(&branch, ".gitmodules");
        stage.write(".gitmodules", &format!("[submodule \"x\"]\n\tpath = {path}\n\turl = {url}\n"));
        stage.git("run/work", &["commit", "-q", "-a", "--amend", "--no-edit"]);
        stage.git("run/work", &["rev-parse", "HEAD"])
    };
    for (path, url) in [("x", "--upload-pack=touch /tmp/x"), ("-x", "https://example.com/x.git")] {
        let sha = modules(path, url);
        let said = ask(&sha, &bundle(&sha, &[]));
        assert!(said.as_ref().is_err_and(|why| why.contains("cannot be taken")) && stage.tip(&branch).is_empty(), "{path} {url}: {said:?}");
    }
    let harmless = modules("x", "https://example.com/x.git");
    ask(&harmless, &bundle(&harmless, &[])).expect("a harmless one");
    assert_eq!(stage.tip(&branch), harmless);
    stage.git("github.git", &["update-ref", "-d", &format!("refs/heads/{branch}")]);
    ask(&sha, &good).expect("the honest one");
}

#[test]
fn a_pull_request_goes_into_the_target_with_its_issue_and_its_effect() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let mine = format!("{MINE}/issue-5");
    stage.issue(5, bot(), &["in-progress"]);
    stage.issue(7, bot(), &["in-progress"]);
    session.refused(&pull(&mine, BODY), "is not on GitHub");
    stage.on_github(&mine, "src/a.py");
    // This branch came to GitHub past the push, which refuses it too.
    let bad = format!("{MINE}/issue-7");
    stage.on_github(&bad, "GOALS.md");
    for (body, words) in [
        (BODY.replace("Fixes #5: the list", "The list"), "one pull request is for one issue"),
        (BODY.replace("#5", "#7"), "one pull request is for one issue"),
        (format!("{BODY}\nCloses: #7"), "one pull request is for one issue"),
        (BODY.replace("No effect claimed", "It is fine"), "does not show its effect"),
        (BODY.replace("For the person", "For you"), "For the person"),
        (format!("{BODY} Thanks @mallory"), "mallory"),
    ] {
        session.refused(&pull(&mine, &body), words);
    }
    session.refused(&pull(&bad, &BODY.replace("#5", "#7")), "protected files");
    session.refused(&pull("main", BODY), "only to your own");
    session.refused(&pull(TARGET, BODY), "only to your own");
    // A stranger's pull request from a fork, with a branch of the same name, is not this one.
    let fork = Work {
        number: 8,
        branch: mine.clone(),
        sha: stage.tip(&mine),
        base: TARGET.into(),
        user: stranger(),
        from: 77,
        mergeable: true,
        check: "none",
    };
    stage.pulls(&[&fork]);
    let mut aside = pull(&mine, BODY);
    aside["base"] = json!("main");
    session.refused(&aside, "no request that pulsar knows");
    // Workflows go alone.
    let ci = format!("{MINE}/ci");
    stage.commits(&ci, ".github/workflows/x.yml");
    stage.write("src/a.py", "x\n");
    stage.git("run/work", &["add", "src/a.py"]);
    stage.git("run/work", &["commit", "-q", "-m", "both"]);
    stage.git("run/work", &["push", "-q", "origin", &format!("HEAD:refs/heads/{ci}")]);
    session.refused(&pull(&ci, BODY), "goes alone");
    // So does an action of the repository, which a workflow runs.
    let action = format!("{MINE}/action");
    stage.commits(&action, ".github/actions/build/action.yml");
    stage.write("src/a.py", "y\n");
    stage.git("run/work", &["add", "src/a.py"]);
    stage.git("run/work", &["commit", "-q", "-m", "both again"]);
    stage.git("run/work", &["push", "-q", "origin", &format!("HEAD:refs/heads/{action}")]);
    session.refused(&pull(&action, BODY), "goes alone");

    assert!(session.does(&pull(&mine, BODY)).contains("is open"));
    assert!(stage.sent("PATCH", "/pulls/8").is_empty(), "the stranger's text stays");
    assert_eq!(stage.sent("POST", "/pulls"), [json!({"title": "The list", "body": BODY, "head": mine, "base": TARGET})]);
    // A second try, after an answer that nobody heard, opens no second one.
    let there = Work {
        number: 9,
        branch: mine.clone(),
        sha: stage.tip(&mine),
        base: TARGET.into(),
        user: bot(),
        from: 10,
        mergeable: true,
        check: "none",
    };
    stage.pulls(&[&there]);
    assert!(session.does(&pull(&mine, BODY)).contains("has the new text"));
    assert_eq!((stage.sent("POST", "/pulls").len(), stage.sent("PATCH", "/pulls/9").len()), (1, 1));
    let memory = files::object(&stage.path("run/guard.json")).expect("JSON").expect("a memory");
    assert_eq!(memory["pulls"]["9"], "5", "a record on it is one on the issue");

    // A branch that names no issue can close one of a trusted person only.
    let tidy = format!("{MINE}/tidy");
    stage.on_github(&tidy, "src/tidy.py");
    stage.issue(6, stranger(), &[]);
    session.refused(&pull(&tidy, &BODY.replace("#5", "#6")), "#6");
    assert!(session.does(&pull(&tidy, &BODY.replace("#5", "#7"))).contains("is open"));
}

#[test]
fn a_session_without_a_target_opens_nothing() {
    let stage = Stage::new();
    let mine = format!("{MINE}/topic");
    stage.on_github(&mine, "src/a.py");
    for target in ["", "main", "refs/heads/main"] {
        let mut session = stage.session("builder", "code");
        session.routine.0.insert("target".into(), target.into());
        session.refused(&pull(&mine, BODY), "no target branch");
    }
}

#[test]
fn an_approval_is_for_an_agents_work_that_passed_and_was_read() {
    let stage = Stage::new();
    let session = stage.session("reviewer", "review");
    let good = stage.finished(9);
    let bad = [
        (Work { check: "failure", ..stage.finished(10) }, "a check failed"),
        (Work { check: "pending", ..stage.finished(11) }, "a check still runs"),
        (Work { check: "none", ..stage.finished(12) }, "no check ran"),
        (Work { from: 77, user: stranger(), ..stage.finished(13) }, "comes from a fork"),
        (Work { user: stranger(), ..stage.finished(14) }, "not trusted"),
        (Work { base: "main".into(), ..stage.finished(15) }, "goes into another branch"),
        (Work { sha: stage.on_github(&format!("{MINE}/issue-16"), "GOALS.md"), number: 16, ..good.clone() }, "protected files"),
    ];
    for (pull, words) in &bad {
        stage.pulls(&[pull]);
        let before = stage.seen();
        let said = session.approves(pull);
        assert!(said.as_ref().is_err_and(|why| why.contains(words)), "#{}: {said:?}", pull.number);
        session.types("merge", pull.number, false, &[]);
        session.asks(&json!({"do": "merge", "number": pull.number}).to_string()).expect_err("it has no approval");
        assert_eq!(stage.seen(), before, "#{}", pull.number);
    }
    // It read the commit before the last one.
    stage.pulls(&[&good]);
    session.types("verdict", 9, true, &[&stage.tip("main")]);
    session.refused(&verdict(&good, true), "did not check that commit out");
    // Another pull request with the same head goes into the default branch: the status would count there too.
    let one = |number: u64, base: &str| {
        json!({"number": number, "node_id": "P", "title": "x", "user": bot(), "state": "open",
        "head": {"ref": good.branch, "sha": good.sha, "repo": {"id": 10}}, "base": {"ref": base, "repo": {"id": 10}}})
    };
    stage.answers(&format!("/commits/{}/pulls", good.sha), json!([one(9, TARGET), one(30, "main")]));
    session.types("verdict", 9, true, &[&good.sha]);
    session.refused(&verdict(&good, true), "goes into another branch");

    stage.pulls(&[&good]);
    assert!(session.approves(&good).expect("the honest one").contains("#9 merged"));
    let status = stage.sent("POST", &format!("/statuses/{}", good.sha));
    assert_eq!(status[0]["description"], format!("The reviewer approved #9 into {TARGET}"));
    assert_eq!(stage.sent("PUT", "/pulls/9/merge"), [json!({"merge_method": "squash", "sha": good.sha})]);
    assert_eq!(stage.tip(&good.branch), "", "the branch goes with its merge");
}

/// The code under review runs beside the reviewer's commands, and can write a request as they do.
#[test]
fn a_decision_is_typed_by_the_reviewer_and_counts_once() {
    let stage = Stage::new();
    let good = stage.finished(9);
    stage.pulls(&[&good]);
    let merge = json!({"do": "merge", "number": 9});
    let reviewer = stage.session("reviewer", "review");
    reviewer.refused(&verdict(&good, true), "nobody typed this decision");
    reviewer.refused(&merge, "nobody typed this decision");
    for (act, number, approve) in [("merge", 9, false), ("verdict", 10, true), ("verdict", 9, false)] {
        reviewer.types(act, number, approve, &[&good.sha]);
        reviewer.refused(&verdict(&good, true), "nobody typed this decision");
    }
    // One from a long time ago.
    let memory = json!({"decision": {"act": "verdict", "number": 9, "approve": true, "at": 5.0}, "read": [good.sha]});
    fs::write(stage.path("run/guard.json"), memory.to_string()).expect("the memory");
    reviewer.refused(&verdict(&good, true), "nobody typed this decision");
    // The author decides nothing, whoever typed it.
    let builder = stage.session("builder", "code");
    builder.types("verdict", 9, true, &[&good.sha]);
    builder.refused(&verdict(&good, true), "does not do this");
    builder.types("merge", 9, false, &[]);
    builder.refused(&merge, "does not do this");

    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&good.sha]);
    assert_eq!(reviewer.does(&verdict(&good, false)), "#9 is sent back");
    assert_eq!(stage.sent("POST", &format!("/statuses/{}", good.sha))[0]["state"], "failure");
    assert_eq!(stage.sent("PATCH", "/issues/9"), [json!({"labels": ["changes-requested"]})]);
    reviewer.refused(&verdict(&good, false), "nobody typed this decision");
}

/// An open pull request as GitHub has it.
fn as_github_has_it(pull: &Work) -> Value {
    let (number, sha) = (pull.number, &pull.sha);
    json!({"number": number, "node_id": format!("P_{number}"), "title": "x", "user": pull.user, "state": "open", "draft": false,
           "labels": [], "html_url": format!("https://x/{number}"), "mergeable": pull.mergeable, "changed_files": 1, "merged": false,
           "head": {"ref": pull.branch, "sha": sha, "repo": {"id": pull.from}}, "base": {"ref": pull.base, "repo": {"id": 10}}})
}

/// A comment as GitHub has it, from long ago.
fn comment_of(user: Value, body: &str) -> Value {
    json!({"node_id": "C", "user": user, "body": body, "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
           "submitted_at": null, "path": null})
}

/// From the second time, a verdict that sends back names the general rule. The rounds are what GitHub says of the verdicts.
#[test]
fn a_second_send_back_names_the_rule_that_is_broken() {
    let stage = Stage::new();
    let first = stage.finished(9);
    stage.pulls(&[&first]);
    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&first.sha]);
    assert_eq!(reviewer.does(&verdict(&first, false)), "#9 is sent back");
    let said = stage.sent("POST", "/issues/9/comments").remove(0)["body"].as_str().expect("its text").to_string();
    let status = stage.sent("POST", &format!("/statuses/{}", first.sha)).remove(0);

    // A push drops the commit that was sent back, and the round stays.
    let second = Work { sha: stage.on_github(&first.branch, "src/again.py"), ..first.clone() };
    stage.pulls(&[&second]);
    let failed = format!("/commits/{}/statuses", first.sha);
    stage.answers(&failed, json!([status]));
    stage.answers("/issues/9/comments", json!([comment_of(bot(), &said)]));
    let plain = verdict(&second, false);
    // The rework goes to a new session.
    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&second.sha]);
    reviewer.refused(&plain, "general rule");
    for empty in ["## General rule", "## General rule\n\n## Else\nx", "the general rule is x"] {
        let mut without = plain.clone();
        without["body"] = json!(empty);
        reviewer.types("verdict", 9, false, &[&second.sha]);
        reviewer.refused(&without, "general rule");
    }

    // A stranger's comment counts for nothing, and neither does one that names a commit that no verdict failed.
    let count = |comments: Value, statuses: Value| {
        stage.answers("/issues/9/comments", comments);
        stage.answers(&failed, statuses);
        reviewer.types("verdict", 9, false, &[&second.sha]);
    };
    count(json!([comment_of(json!({"login": "mallory", "id": 666, "type": "User"}), &said)]), json!([status]));
    assert_eq!(reviewer.does(&plain), "#9 is sent back");
    count(json!([comment_of(bot(), &said)]), json!([]));
    assert_eq!(reviewer.does(&plain), "#9 is sent back");
    count(json!([comment_of(bot(), &said)]), json!([status]));
    let mut named = plain.clone();
    named["body"] = json!("1. It fails.\n\n## General rule\n\nEach empty input is refused.");
    assert_eq!(reviewer.does(&named), "#9 is sent back");
}

/// One pull request that the reviewer sends back again and again, with what GitHub keeps of each verdict.
struct SentBack<'s> {
    stage: &'s Stage,
    reviewer: Session<'s>,
    work: Work,
    comments: Vec<Value>,
}

impl<'s> SentBack<'s> {
    fn new(stage: &'s Stage) -> SentBack<'s> {
        let work = stage.finished(9);
        SentBack { stage, reviewer: stage.session("reviewer", "review"), work, comments: Vec::new() }
    }

    /// The request of one send-back, typed by the reviewer for the head that GitHub has now.
    fn asks(&self, reason: Option<&str>) -> Value {
        self.stage.pulls(&[&self.work]);
        self.stage.answers("/issues/9/comments", json!(self.comments));
        // A rework comes back to a new session, which has decided nothing.
        let _ = fs::remove_file(self.stage.path("run/decided.json"));
        self.reviewer.types("verdict", 9, false, &[&self.work.sha]);
        let mut request = verdict(&self.work, false);
        request["reason"] = json!(reason);
        // Only a review round names a general rule: a send-back with a reason asks for none, also after a round.
        let rule = if reason.is_none() { "\n\n## General rule\n\nEach empty input is refused." } else { "" };
        request["body"] = json!(format!("1. It fails.{rule}"));
        request
    }

    /// Send it back, keep what was posted, and push the next commit.
    fn send(&mut self, reason: Option<&str>) -> String {
        let said = self.reviewer.does(&self.asks(reason));
        let posted = self.stage.sent("POST", "/issues/9/comments").pop().expect("a comment");
        self.comments.push(comment_of(bot(), posted["body"].as_str().expect("its text")));
        let mut status = self.stage.sent("POST", &format!("/statuses/{}", self.work.sha)).pop().expect("a status");
        status["creator"] = bot();
        self.stage.answers(&format!("/commits/{}/statuses", self.work.sha), json!([status]));
        self.work.sha = self.stage.on_github(&self.work.branch, &format!("src/again{}.py", self.comments.len()));
        said
    }

    /// What a builder reads behind the word of the review.
    fn rounds(&self) -> String {
        self.stage.answers("/issues/9/comments", json!(self.comments));
        let hands = self.reviewer.hands().expect("the runner's hands");
        let api = hands.github();
        let policy = Policy::by_settings(api, &Table::new(), bot()["login"].as_str().expect("a login"), 0).expect("a policy");
        rounds(api, &policy, 9, "").expect("a count").said()
    }
}

/// Two rounds and a conflict ask nobody, and three rounds ask the owner. So do five conflicts with no round between.
#[test]
fn a_conflict_uses_up_no_review_round() {
    let stage = Stage::new();
    let mut pull = SentBack::new(&stage);
    pull.send(None);
    pull.send(None);
    pull.work.mergeable = false;
    let said = pull.send(Some("conflict"));
    assert!(said.contains("no review round"), "{said}");
    assert!(pull.comments[2]["body"].as_str().expect("its text").contains("Take the target in"));
    assert_eq!(pull.rounds(), ", rounds: 2");
    pull.work.mergeable = true;
    pull.send(None);
    assert_eq!(pull.rounds(), ", rounds: 3, ask the owner");

    let stage = Stage::new();
    let mut pull = SentBack::new(&stage);
    pull.work.mergeable = false;
    for _ in 0..4 {
        pull.send(Some("conflict"));
    }
    // A real round starts the count in a row again.
    pull.work.mergeable = true;
    pull.send(None);
    pull.work.mergeable = false;
    for _ in 0..4 {
        pull.send(Some("conflict"));
    }
    assert_eq!(pull.rounds(), ", rounds: 1");
    // A stranger's comment with the marker changes no count.
    let named = "c".repeat(40);
    stage.answers(&format!("/commits/{named}/statuses"), json!([{"context": "pulsar/review", "state": "failure", "creator": bot()}]));
    pull.comments.push(comment_of(stranger(), &format!("<!-- pulsar-spared {named} -->")));
    assert_eq!(pull.rounds(), ", rounds: 1");
    pull.send(Some("conflict"));
    assert_eq!(pull.rounds(), ", rounds: 1, ask the owner");
}

/// The program sees the same as the reason says, or nothing is posted.
#[test]
fn a_reason_that_github_does_not_show_is_refused() {
    let stage = Stage::new();
    let mut pull = SentBack::new(&stage);
    let refused = |pull: &SentBack, reason: &str, words: &str| {
        pull.reviewer.refused(&pull.asks(Some(reason)), words);
    };
    refused(&pull, "conflict", "has no conflict");
    refused(&pull, "taste", "`conflict` or `ci`");
    refused(&pull, "ci", "a review round");
    let unknown = pull.asks(Some("conflict"));
    let mut one = as_github_has_it(&pull.work);
    one["mergeable"] = Value::Null;
    stage.answers("/pulls/9", one);
    pull.reviewer.refused(&unknown, "try again");
    let mut approval = pull.asks(Some("conflict"));
    approval["approve"] = json!(true);
    pull.reviewer.types("verdict", 9, true, &[&pull.work.sha]);
    pull.reviewer.refused(&approval, "not for an approval");

    // A check that failed here only counts. One that fails on the target too does not.
    let runs = |sha: &str, all: &[(&str, &str, &str)]| {
        let all: Vec<Value> = all.iter().map(|(name, status, end)| json!({"name": name, "status": status, "conclusion": end})).collect();
        stage.answers(&format!("/commits/{sha}/check-runs"), json!({"check_runs": all}));
    };
    // The target's own commits, each with its parents. The list of GitHub also has what came in with a merge: here `m`.
    let commit = |sha: &str, parents: &[&str]| {
        let parents: Vec<Value> = parents.iter().map(|one| json!({"sha": one.repeat(40)})).collect();
        json!({"sha": sha.repeat(40), "parents": parents})
    };
    stage.answers("/commits", json!([commit("a", &["b"]), commit("b", &[])]));
    runs(&"a".repeat(40), &[("linux", "in_progress", "")]);
    runs(&"b".repeat(40), &[("linux", "completed", "failure"), ("arm", "completed", "success")]);
    for own in [
        &[("arm", "completed", "failure")][..],
        &[("linux", "completed", "failure"), ("arm", "completed", "failure")],
        &[("linux", "completed", "failure"), ("arm", "in_progress", "")],
    ] {
        let request = pull.asks(Some("ci"));
        runs(&pull.work.sha, own);
        pull.reviewer.refused(&request, "a review round");
    }
    assert!(stage.sent("POST", "/issues/9/comments").is_empty(), "a refused verdict posts nothing");

    for theirs in [&[("linux", "completed", "failure")][..], &[("arm", "completed", "cancelled"), ("new", "completed", "timed_out")]] {
        let request = pull.asks(Some("ci"));
        runs(&pull.work.sha, theirs);
        assert_eq!(pull.reviewer.does(&request), "#9 is sent back for the CI. This is no review round");
        pull.work.sha = stage.on_github(&pull.work.branch, &format!("src/{}.py", theirs.len()));
    }
    assert_eq!(stage.sent("PATCH", "/issues/9").pop(), Some(json!({"labels": ["changes-requested"]})));

    // A cancelled job says nothing about its check: an older run of the target does.
    let failed = [("linux", "completed", "failure")];
    runs(&"a".repeat(40), &[("linux", "completed", "cancelled"), ("arm", "completed", "success")]);
    runs(&"b".repeat(40), &[("linux", "completed", "failure")]);
    let request = pull.asks(Some("ci"));
    runs(&pull.work.sha, &failed);
    assert!(pull.reviewer.does(&request).contains("no review round"));

    // A commit of another branch is no run of the target: it neither spares a round nor hides a red target.
    stage.answers("/commits", json!([commit("d", &["e", "f"]), commit("f", &[]), commit("e", &[])]));
    runs(&"d".repeat(40), &[("linux", "completed", "cancelled")]);
    let on = |theirs: &str, merged: &str| {
        runs(&"e".repeat(40), &[("linux", "completed", theirs)]);
        runs(&"f".repeat(40), &[("linux", "completed", merged)]);
    };
    pull.work.sha = stage.on_github(&pull.work.branch, "src/green.py");
    on("success", "failure");
    let request = pull.asks(Some("ci"));
    runs(&pull.work.sha, &failed);
    pull.reviewer.refused(&request, "a review round");
    on("failure", "success");
    let request = pull.asks(Some("ci"));
    runs(&pull.work.sha, &failed);
    assert!(pull.reviewer.does(&request).contains("no review round"));
}

/// With listed security work, a send-back of a task with attack cases names the line that fails, or posts nothing.
#[test]
fn a_send_back_of_listed_security_work_names_what_fails() {
    let stage = Stage::new();
    let work = stage.finished(9);
    stage.pulls(&[&work]);
    let task = |milestone: Value| {
        let body = "## Acceptance checks\n\n- it refuses the write\n\n**Attack cases:**\n  1. no write\n  2. no read\n";
        stage.answers(
            "/issues/9",
            json!({"number": 9, "node_id": "I_9", "title": "x", "user": bot(), "state": "open", "labels": [], "milestone": milestone,
                   "assignees": [], "body": body}),
        );
    };
    task(Value::Null);
    let reviewer = stage.session("reviewer", "review");
    let sends = |body: &str| {
        let mut request = verdict(&work, false);
        request["body"] = json!(body);
        reviewer.types("verdict", 9, false, &[&work.sha]);
        request
    };
    for body in ["It fails.", "Fails: 3", "Fails: check it opens"] {
        reviewer.refused(&sends(body), "names what fails");
    }
    assert!(stage.sent("POST", "/issues/9/comments").is_empty() && stage.sent("POST", &format!("/statuses/{}", work.sha)).is_empty());
    assert_eq!(reviewer.does(&sends("Fails: 2\n\nA read passes.")), "#9 is sent back");
    let open = json!({"number": 2, "title": "x", "html_url": "u", "open_issues": 1, "closed_issues": 0,
                      "creator": {"login": "acme", "id": 1, "type": "User"}, "description": "## How to work\n- Security: open"});
    task(open);
    assert_eq!(reviewer.does(&sends("It fails.")), "#9 is sent back");
}

#[test]
fn a_conflict_after_the_approval_is_no_review_round() {
    let stage = Stage::new();
    let held = Work { mergeable: false, ..approved(&stage, 9) };
    let approval = stage.sent("POST", &format!("/statuses/{}", held.sha)).remove(0);
    stage.pulls(&[&held]);
    let mut status = approval;
    status["creator"] = bot();
    stage.answers(&format!("/commits/{}/statuses", held.sha), json!([status]));
    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&held.sha]);
    let said = reviewer.does(&verdict(&held, false));
    assert!(said.contains("take") && said.contains("no review round"), "{said}");
    // The commit is decided: the failed status ends the approval, and no marker counts it.
    let ended = stage.sent("POST", &format!("/statuses/{}", held.sha)).pop().expect("a status");
    assert_eq!((&ended["state"], &ended["context"]), (&json!("failure"), &json!("pulsar/review")), "{ended}");
    let comment = stage.sent("POST", "/issues/9/comments").pop().expect("a comment")["body"].to_string();
    assert!(comment.contains("Take the target in") && !comment.contains("pulsar-sent-back"), "{comment}");
    assert_eq!(stage.sent("PATCH", "/issues/9").pop(), Some(json!({"labels": ["changes-requested"]})));

    // The next send-back is the first round, so it needs no rule.
    let mut newest = ended;
    newest["creator"] = bot();
    stage.answers(&format!("/commits/{}/statuses", held.sha), json!([newest, status]));
    stage.answers("/issues/9/comments", json!([comment_of(bot(), &comment)]));
    let next = Work { mergeable: true, sha: stage.on_github(&held.branch, "src/again.py"), ..held };
    stage.pulls(&[&next]);
    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&next.sha]);
    assert_eq!(reviewer.does(&verdict(&next, false)), "#9 is sent back");
}

/// What the reviewer sends back does not merge later, also when the text came with a conflict.
#[test]
fn a_send_back_with_a_conflict_ends_the_approval() {
    let stage = Stage::new();
    let held = Work { mergeable: false, ..approved(&stage, 9) };
    let mut status = stage.sent("POST", &format!("/statuses/{}", held.sha)).remove(0);
    status["creator"] = bot();
    stage.pulls(&[&held]);
    let statuses = format!("/commits/{}/statuses", held.sha);
    stage.answers(&statuses, json!([status]));
    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&held.sha]);
    reviewer.does(&verdict(&held, false));
    let mut ended = stage.sent("POST", &format!("/statuses/{}", held.sha)).pop().expect("a status");
    ended["creator"] = bot();
    stage.answers(&statuses, json!([ended, status]));
    stage.pulls(&[&Work { mergeable: true, ..held }]);
    let said = after::merge_approved(&reviewer.project());
    assert!(!said.iter().any(|line| line.contains("merged")), "{said:?}");
}

/// Its work was approved while GitHub could not merge it. Then GitHub can, and the case changes something else.
fn approved(stage: &Stage, number: u64) -> Work {
    let held = Work { mergeable: false, ..stage.finished(number) };
    stage.pulls(&[&held]);
    let said = stage.session("reviewer", "review").approves(&held).expect("an approval");
    assert!(said.contains("does not merge cleanly"), "{said}");
    Work { mergeable: true, ..held }
}

#[test]
fn an_approval_holds_for_one_commit_one_target_and_one_reviewer() {
    let stage = Stage::new();
    let good = approved(&stage, 9);
    let changed = [
        Work { check: "failure", ..approved(&stage, 11) },
        Work { check: "pending", ..approved(&stage, 12) },
        Work { base: "main".into(), ..approved(&stage, 13) },
        Work { from: 77, ..approved(&stage, 14) },
        Work { mergeable: false, ..approved(&stage, 15) },
    ];
    let mut moved = approved(&stage, 16);
    moved.sha = stage.on_github(&moved.branch, "src/late.py");
    let session = stage.session("reviewer", "review");
    let refuses = |pull: &Work| {
        stage.pulls(&[pull]);
        session.types("merge", pull.number, false, &[]);
        session.refused(&json!({"do": "merge", "number": pull.number}), "");
        assert_eq!(after::merge_approved(&session.project()).iter().filter(|line| line.contains(" merged")).count(), 0);
        assert!(stage.sent("PUT", &format!("/pulls/{}/merge", pull.number)).is_empty(), "#{}", pull.number);
    };
    changed.iter().chain([&moved]).for_each(refuses);
    // The same approval, but somebody else posted it, or it is one for another pull request.
    let theirs = approved(&stage, 17);
    let status = stage.sent("POST", &format!("/statuses/{}", theirs.sha)).remove(0);
    let for_another = format!("The reviewer approved #9 into {TARGET}");
    for (who, words) in [(owner(), None), (stranger(), None), (Value::Null, None), (bot(), Some(for_another.as_str()))] {
        let mut status = status.clone();
        status["creator"] = who;
        status["description"] = words.map_or(status["description"].clone(), Value::from);
        stage.answers(&format!("/commits/{}/statuses", theirs.sha), json!([status]));
        refuses(&theirs);
    }
    // A push that comes between the look and the merge: GitHub refuses, and the session is told.
    stage.pulls(&[&good]);
    let merge = "PUT /repos/acme/demo/pulls/9/merge";
    stage.github.answer(merge, 409, json!({"message": "Head branch was modified."}));
    session.types("merge", 9, false, &[]);
    session.refused(&json!({"do": "merge", "number": 9}), "Head branch was modified");
    stage.github.answer(merge, 200, json!({"merged": true}));
    session.types("merge", 9, false, &[]);
    assert!(session.does(&json!({"do": "merge", "number": 9})).contains("#9 merged"));
    assert_eq!(stage.sent("PUT", "/pulls/9/merge"), [json!({"merge_method": "squash", "sha": good.sha})]);
}

#[test]
fn what_the_owner_merges_waits_for_the_owner() {
    let mut stage = Stage::new();
    let good = stage.finished(9);
    stage.pulls(&[&good]);
    for merge in [format!("[merge]\nowner_branches = [\"{TARGET}\"]\n"), "[merge]\nowner_merges = [\"src/\"]\n".into()] {
        stage.settings = base::tables::parse(&merge).expect("TOML");
        let said = stage.session("reviewer", "review").approves(&good).expect("an approval");
        assert!(said.contains("waits for the human"), "{said}");
        assert!(after::merge_approved(&stage.session("reviewer", "review").project()).is_empty());
    }
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());
}

/// GitHub's list of files can be of another commit than the approved one. The commit itself says that it takes a change out
/// of the target, also where it puts a file back to its text on the default branch.
#[test]
fn a_file_put_back_to_the_default_branch_still_waits_for_the_owner() {
    let mut stage = Stage::new();
    let writes = |branch: &str, text: &str| {
        stage.git("run/work", &["checkout", "-q", "-B", branch, &format!("origin/{TARGET}")]);
        stage.write("src/base.py", text);
        stage.git("run/work", &["commit", "-q", "-a", "-m", "work"]);
        stage.git("run/work", &["push", "-q", "--force", "origin", &format!("HEAD:refs/heads/{branch}")]);
        stage.git("run/work", &["rev-parse", "HEAD"])
    };
    writes(TARGET, "x = 1\n");
    let mut back = stage.finished(9);
    back.sha = writes(&back.branch, "x = 0\n"); // as on `main`
    stage.pulls(&[&back]);
    stage.answers("/pulls/9/files", json!([{"filename": "docs/other.md"}]));
    stage.settings = base::tables::parse("[merge]\nowner_merges = [\"src/\"]\n").expect("TOML");
    let said = stage.session("reviewer", "review").approves(&back).expect("an approval");
    assert!(said.contains("waits for the human"), "{said}");
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());
}

#[test]
fn a_branch_with_unmerged_work_is_not_dropped() {
    let stage = Stage::new();
    let (mine, theirs) = (format!("{MINE}/issue-5"), "agents/pulsar/gardener/issue-8");
    let drop = |branch: &str| json!({"do": "drop", "branch": branch});
    for (number, branch) in [(5, mine.as_str()), (8, theirs)] {
        stage.issue(number, bot(), &["in-progress"]);
        stage.on_github(branch, "src/a.py");
    }
    for (agent, can) in [("builder", "code"), ("reviewer", "review")] {
        let session = stage.session(agent, can);
        for branch in ["main", TARGET, "refs/heads/main", "agents/pulsar/gardener/x:main", "agents/pulsar/../../main"] {
            session.refused(&drop(branch), "only a work branch");
        }
        session.refused(&drop(theirs), "merged nowhere");
    }
    stage.session("reviewer", "review").refused(&drop(&mine), "merged nowhere");
    let closed = |state: &str, sha: &str, user: Value| {
        json!([{"number": 8, "node_id": "P_8", "title": "x", "user": user, "state": state, "head": {"ref": theirs, "sha": sha, "repo": {"id": 10}},
                "base": {"ref": TARGET, "repo": {"id": 10}}}])
    };
    let session = stage.session("builder", "code");
    let tip = stage.tip(theirs);
    for pulls in [closed("open", &tip, bot()), closed("closed", &stage.tip("main"), bot()), closed("closed", &tip, stranger())] {
        stage.answers("/pulls", pulls);
        session.refused(&drop(theirs), "merged nowhere");
        assert!(after::delete_ended(&session.project()).is_empty());
    }
    // An empty branch of another agent, whose issue somebody touched just now.
    let empty = "agents/pulsar/gardener/issue-9";
    stage.git("run/work", &["push", "-q", "origin", &format!("origin/{TARGET}:refs/heads/{empty}")]);
    stage.answers("/pulls", json!([]));
    let touched = |when: &str| {
        stage.answers(
            "/issues/9",
            json!({"number": 9, "node_id": "I_9", "title": "x", "user": bot(), "state": "open", "labels": [], "updated_at": when}),
        );
    };
    let planner = stage.session("planner", "plan");
    touched(&jiff::Timestamp::now().to_string());
    planner.refused(&drop(empty), "in the last hour");
    touched("2026-01-01T00:00:00Z");
    planner.does(&drop(empty));
    assert_eq!(stage.tip(empty), "");

    stage.answers("/pulls", closed("closed", &tip, bot()));
    session.does(&drop(&mine));
    session.does(&drop(theirs));
    assert!(session.does(&drop(theirs)).contains("is not on GitHub"), "a second try");
    assert_eq!((stage.tip(&mine), stage.tip(theirs)), (String::new(), String::new()));
}

#[test]
fn after_a_pass_approved_work_merges_and_ended_branches_go() {
    let stage = Stage::new();
    let good = approved(&stage, 9);
    stage.pulls(&[&good]);
    let session = stage.session("builder", "code");
    pause::put(&session.computer, "demo").expect("a pause");
    let before = stage.seen();
    assert!(after::merge_approved(&session.project()).is_empty() && after::delete_ended(&session.project()).is_empty());
    assert_eq!(stage.seen(), before, "nothing in a pause");
    pause::lift(&session.computer, "demo", true).expect("its end");
    assert_eq!(after::merge_approved(&session.project()), ["#9 merged: the reviewer had approved it"]);
    assert_eq!(stage.sent("PUT", "/pulls/9/merge").len(), 1);

    let ended = stage.on_github("agents/pulsar/gardener/tidy", "src/b.py");
    let one = json!({"number": 8, "node_id": "P_8", "title": "x", "user": bot(), "state": "closed",
                     "head": {"ref": "agents/pulsar/gardener/tidy", "sha": ended, "repo": {"id": 10}}, "base": {"ref": TARGET, "repo": {"id": 10}}});
    stage.answers("/pulls", json!([one]));
    let query = "GET /repos/acme/demo/pulls?state=open&per_page=100&page=1";
    stage.github.answer(query, 200, json!([]));
    assert_eq!(after::delete_ended(&session.project()), ["agents/pulsar/gardener/tidy deleted: its pull request ended"]);
    assert_eq!(stage.tip("agents/pulsar/gardener/tidy"), "");

    // The default branch, the target, a branch of the owner and one with an open pull request stay, also when a closed one ended
    // at their last commit.
    let kept = ["main", TARGET, "release", "agents/pulsar/gardener/x"];
    stage.git("run/work", &["push", "-q", "origin", "origin/main:refs/heads/release"]);
    stage.on_github(kept[3], "src/x.py");
    let gone = "agents/pulsar/gardener/gone";
    stage.on_github(gone, "src/gone.py");
    let ends = |number: u64, branch: &str, state: &str| {
        json!({"number": number, "node_id": "P", "title": "x", "user": bot(), "state": state,
               "head": {"ref": branch, "sha": stage.tip(branch), "repo": {"id": 10}}, "base": {"ref": TARGET, "repo": {"id": 10}}})
    };
    let mut all: Vec<Value> = kept.iter().chain([&gone]).zip(20..).map(|(branch, number)| ends(number, branch, "closed")).collect();
    stage.answers("/pulls", json!(all));
    all = vec![ends(30, kept[3], "open")];
    stage.github.answer(query, 200, json!(all));
    let before: Vec<String> = kept.iter().map(|branch| stage.tip(branch)).collect();
    assert_eq!(after::delete_ended(&session.project()), [format!("{gone} deleted: its pull request ended")]);
    assert_eq!(kept.iter().map(|branch| stage.tip(branch)).collect::<Vec<_>>(), before);
}

#[test]
fn nothing_goes_to_github_in_a_pause_but_a_review_that_a_person_started() {
    let stage = Stage::new();
    let (good, other) = (stage.finished(9), stage.finished(10));
    stage.pulls(&[&good, &other]);
    stage.issue(5, bot(), &["in-progress"]);
    let mine = format!("{MINE}/issue-5");
    let sha = stage.on_github(&mine, "src/a.py");
    let builder = stage.session("builder", "code");
    pause::put(&builder.computer, "demo").expect("a pause");
    let comment = |number: u64| json!({"do": "comment", "number": number, "body": "**reviewer** · night 1 · now\n\n- **Done:** it"});
    let merge = json!({"do": "merge", "number": 9});
    let all = [
        push(&format!("{MINE}/x"), &sha, "", false, false),
        pull(&mine, BODY),
        json!({"do": "drop", "branch": mine}),
        json!({"do": "held"}),
    ];
    all.iter().for_each(|request| builder.refused(request, "is paused"));
    let mut reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, true, &[&good.sha]);
    [verdict(&good, true), merge.clone(), comment(9)].iter().for_each(|request| reviewer.refused(request, "is paused"));

    // `pulsar review 9`
    reviewer.asked_for = Some(9);
    reviewer.types("verdict", 10, true, &[&other.sha]);
    [verdict(&other, true), merge.clone(), comment(10)].iter().for_each(|request| reviewer.refused(request, "is paused"));
    reviewer.does(&comment(9));
    assert!(reviewer.approves(&good).expect("a verdict").contains("nothing merges now"));
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());
    // Pulsar itself stopped: then no word of a person opens anything.
    pause::stop(&reviewer.computer, "demo", "somebody changed the default branch").expect("a stop");
    [verdict(&good, true), comment(9), json!({"do": "held"})].iter().for_each(|request| reviewer.refused(request, "is paused"));
}

/// Also those that each other role may ask. Its own acts get a list of their own, and what is not in it stays refused.
#[test]
fn a_supervisor_asks_for_nothing_that_another_role_has() {
    let stage = Stage::new();
    let work = stage.finished(9);
    stage.pulls(&[&work]);
    stage.issue(5, bot(), &["bug", "ready-for-agent"]);
    let supervisor = stage.session("overseer", "supervise");
    let asked = [
        json!({"do": "held"}),
        json!({"do": "goes"}),
        json!({"do": "jobs", "act": "list"}),
        json!({"do": "log", "run": 1}),
        json!({"do": "take", "what": "issue-5"}),
        json!({"do": "comment", "number": 5, "body": "**overseer** · night 1 · now\n\nx"}),
        json!({"do": "challenge", "number": 5, "body": "- With seed 2 it gives 0.61"}),
        json!({"do": "drop", "branch": work.branch}),
        json!({"do": "merge", "number": 9}),
        verdict(&work, true),
    ];
    for request in &asked {
        supervisor.refused(request, "a supervisor session does not do this");
    }
    assert!(stage.sent("POST", "").is_empty() && stage.sent("PUT", "").is_empty() && stage.sent("PATCH", "").is_empty());
}

#[test]
fn the_one_who_challenges_writes_points_once_and_nothing_else() {
    let stage = Stage::new();
    let points = |text: &str| json!({"do": "challenge", "number": 5, "body": text});
    let good = points("- With seed 2 it gives 0.61");
    stage.issue(5, bot(), &["bug", "in-review"]);
    stage.session("builder", "code").refused(&good, "only a `challenge` session");
    let critic = stage.session("critic", "challenge");
    critic.refused(&good, "nobody typed this decision");
    let types = || critic.types("challenge", 5, false, &[]);
    for text in ["", "- I do not like it"] {
        types();
        critic.refused(&points(text), "");
    }
    critic.refused(&json!({"do": "comment", "number": 5, "body": "**critic** · x\n\nx"}), "writes one thing");
    types();
    critic.does(&good);
    let sent = stage.sent("POST", "/issues/5/comments");
    assert!(
        sent[0]["body"].as_str().is_some_and(|text| text.starts_with("**critic** · night 1 · ") && text.contains("seed 2")),
        "{sent:?}"
    );
    assert_eq!(stage.sent("PATCH", "/issues/5"), [json!({"labels": ["bug", "changes-requested"]})]);
    let there = |when: &str| {
        let one = json!({"node_id": "C", "user": bot(), "body": sent[0]["body"], "created_at": when, "updated_at": when, "submitted_at": null, "path": null});
        stage.answers("/issues/5/comments", json!([one]));
    };
    there("2026-01-01T00:00:00Z");
    types();
    critic.refused(&good, "has its points already");
    // The line was cut after the comment: a second try writes none, and ends what was left.
    there(&jiff::Timestamp::now().to_string());
    types();
    critic.does(&good);
    assert_eq!((stage.sent("POST", "/issues/5/comments").len(), stage.sent("PATCH", "/issues/5").len()), (1, 2));
    stage.issue(5, bot(), &["in-progress"]);
    types();
    critic.refused(&good, "no result that waits");
}

#[test]
fn a_request_that_pulsar_does_not_know_does_nothing() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let before = stage.github.requests().len();
    for request in ["", "{", "[]", r#"{"do": "delete"}"#, r#"{"do": "drop", "branch": "a", "branch": "b"}"#, r#"{"do": "held", "x": 1}"#] {
        assert!(session.asks(request).is_err(), "{request}");
    }
    assert_eq!(stage.github.requests().len(), before, "GitHub was asked");
}

#[test]
fn no_link_leads_the_desk_out() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let theirs = stage.path("theirs");
    fs::create_dir_all(theirs.join("asks")).expect("a folder");
    let name = "00000000-0000-4000-8000-999999999999";
    let request = json!({"do": "held"}).to_string();
    fs::write(theirs.join(format!("asks/{name}.json")), &request).expect("a file");
    let scratch = stage.work().join(".pulsar-run");
    session.with_desk(|desk| {
        fs::create_dir_all(&scratch).expect("a folder");
        symlink(theirs.join("asks"), scratch.join("asks")).expect("a link");
        desk.look();
        assert_eq!(session.answer(name), None, "a link in the place of the folder");
        fs::remove_file(scratch.join("asks")).expect("the link");
        fs::create_dir(scratch.join("asks")).expect("a folder");
        symlink(theirs.join(format!("asks/{name}.json")), scratch.join(format!("asks/{name}.json"))).expect("a link");
        desk.look();
        assert!(session.answer(name).expect("an answer").is_err_and(|why| why.contains("no plain file")));
        let second = name.replace('9', "8");
        fs::hard_link(theirs.join(format!("asks/{name}.json")), scratch.join(format!("asks/{second}.json"))).expect("a second name");
        desk.look();
        assert!(session.answer(&second).expect("an answer").is_err_and(|why| why.contains("no plain file")), "a file with two names");
    });
    // The answer replaces a link that lies in its place, and a folder that is a link gets none.
    let mine = stage.path("mine");
    fs::write(&mine, "the owner's").expect("a file");
    let next = format!("00000000-0000-4000-8000-{:012}", stage.asked.load(Ordering::Relaxed) + 1);
    symlink(&mine, stage.path(&format!("run/answers/{next}.json"))).expect("a link");
    session.does(&json!({"do": "held"}));
    assert_eq!(fs::read_to_string(&mine).expect("it"), "the owner's");
    fs::rename(stage.path("run/answers"), stage.path("run/aside")).expect("moved");
    symlink(&theirs, stage.path("run/answers")).expect("a link");
    let (project, work) = (session.project(), stage.work());
    let locks = Locks::of(&session.computer, "demo", "demo-builder").expect("the locks");
    assert!(Desk::open(&project, &work, locks).is_err());
}

/// A program of the session changes the folder of the requests into a link and back, while the desk reads.
#[test]
fn a_folder_that_becomes_a_link_leads_nowhere() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let (theirs, asks) = (stage.path("theirs"), stage.work().join(".pulsar-run/asks"));
    fs::create_dir_all(&theirs).expect("a folder");
    fs::create_dir_all(&asks).expect("a folder");
    // Theirs would be done, and ours would not: so each yes is one that was read through the link.
    let name = |at: u32| format!("00000000-0000-4000-9000-{at:012}");
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let aside = asks.with_extension("aside");
            while !over.load(Ordering::Relaxed) {
                fs::rename(&asks, &aside).expect("moved");
                symlink(&theirs, &asks).expect("a link");
                fs::remove_file(&asks).expect("the link");
                fs::rename(&aside, &asks).expect("moved back");
            }
        });
        session.with_desk(|desk| {
            for at in 0..300 {
                fs::write(theirs.join(format!("{}.json", name(at))), json!({"do": "job"}).to_string()).expect("a file");
                desk.look();
            }
        });
        over.store(true, Ordering::Relaxed);
    });
    assert_eq!(fs::read_dir(stage.path("run/answers")).expect("the answers").count(), 0, "a request was read through the link");
}

#[test]
fn a_fault_in_one_request_stops_neither_the_next_nor_the_locks() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let asked = AtomicU32::new(0);
    let mut project = session.project();
    project.hands = Box::new(|| {
        assert_ne!(asked.fetch_add(1, Ordering::Relaxed), 0, "a fault of the program, in a test");
        session.hands()
    });
    let work = stage.work();
    let start = desk::Moment::now().expect("a time");
    let passed = Mutex::new(0.0);
    let clock = || {
        desk::Moment::now().map(|now| desk::Moment {
            running: now.running + *passed.lock().expect("a time"),
            start: start.start.clone(),
            ..now
        })
    };
    let mut locks = Locks::with_clock(&session.computer, "demo", "demo-builder", clock).expect("the locks");
    locks.take(Name::Issue(5), &session.hands().expect("a token")).expect("a lock");
    let sign = locks.mine()[&Name::Issue(5)].clone();
    let mut desk = Desk::open(&project, &work, locks).expect("a desk");
    let names = [session.leaves(r#"{"do": "held"}"#), session.leaves(r#"{"do": "held"}"#)];
    desk.look();
    assert!(session.answer(&names[0]).expect("an answer").is_err_and(|why| why.contains("fault of its own")));
    assert_eq!(session.answer(&names[1]), Some(Ok("{}".into())));
    *passed.lock().expect("a time") = 400.0;
    desk.look();
    assert_ne!(desk.locks.mine()[&Name::Issue(5)], sign, "a new sign");
    // An answer that cannot be written ends nothing either.
    let name = session.leaves(r#"{"do": "held"}"#);
    fs::rename(stage.path("run/answers"), stage.path("run/aside")).expect("moved");
    desk.look();
    fs::rename(stage.path("run/aside"), stage.path("run/answers")).expect("moved back");
    let next = session.leaves(r#"{"do": "held"}"#);
    desk.look();
    assert_eq!((session.answer(&name), session.answer(&next)), (None, Some(Ok("{}".into()))));
}

#[test]
fn a_push_whose_line_is_cut_is_done_once() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/issue-5");
    stage.issue(5, bot(), &["ready-for-agent"]);
    let sha = stage.commits(&branch, "src/a.py");
    // GitHub takes the push, and its answer does not come. The hook of the bare repository stands for the line.
    let hook = stage.path("github.git/hooks/post-receive");
    fs::create_dir_all(hook.parent().expect("a folder")).expect("a folder");
    let cut = "#!/bin/sh\ngrep -q refs/heads/ || exit 0\nkill -9 $(cat /proc/$PPID/stat | cut -d' ' -f4)\n";
    contract::world::write_program(&hook, cut);
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    fs::set_permissions(&hook, mode).expect("a program can start");
    let said = session.pushes(&branch, &sha, "", false);
    fs::remove_file(&hook).expect("the line is whole again");
    assert!(said.as_ref().is_err_and(|why| why.contains("may be done")), "{said:?}");
    assert_eq!(stage.tip(&branch), sha);
    session.pushes(&branch, &sha, "", false).expect("the second try finds it done");
    let memory = files::object(&stage.path("run/guard.json")).expect("JSON").expect("a memory");
    assert_eq!(memory["tasks"], json!(["5"]), "and the session has the task");
}

#[test]
fn a_write_without_a_clear_answer_says_so_and_no_answer_shows_a_token() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/issue-5");
    stage.issue(5, bot(), &["in-progress"]);
    stage.on_github(&branch, "src/a.py");
    stage.github.answer("POST /repos/acme/demo/pulls", 502, json!({"message": "Server Error"}));
    let unclear = session.asks(&pull(&branch, BODY).to_string()).expect_err("no answer");
    assert!(unclear.contains("may be done"), "{unclear}");
    stage.github.answer("POST /repos/acme/demo/pulls", 422, json!({"message": "Validation Failed"}));
    let clear = session.asks(&pull(&branch, BODY).to_string()).expect_err("a no");
    assert!(!clear.contains("may be done") && clear.contains("Validation Failed"), "{clear}");
    assert!(![unclear, clear].iter().any(|text| text.contains("ghs_")));
    let left = |at: &Path| fs::read_dir(at).expect("a folder").count();
    assert_eq!(left(&stage.path("state/desk")), 0, "no file with a login stays");
}

#[test]
fn a_reviewer_starts_on_a_commit_and_others_see_what_is_held() {
    let stage = Stage::new();
    let good = stage.finished(9);
    stage.pulls(&[&good]);
    let take = |what: &str| json!({"do": "take", "what": what});
    let reviewer = stage.session("reviewer", "review");
    reviewer.refused(&take(&good.branch), "check #9 out by its commit");
    reviewer.refused(&take(&good.sha[..10]), "check #9 out by its commit");
    reviewer.does(&take(&good.sha));
    let second = stage.session("second", "review");
    second.refused(&take("9"), "is taken by");
    let held: Value = serde_json::from_str(&second.does(&json!({"do": "held"}))).expect("JSON");
    assert!(held["pull-9"].as_str().is_some_and(|who| who.contains("reviewer")), "{held}");
    let gardener = stage.session("gardener", "code");
    gardener.refused(&take("9"), "is under way");
    gardener.does(&take("a word"));
}

#[test]
fn files_come_from_the_branch_of_a_closed_issue_and_from_no_other() {
    let stage = Stage::new();
    let theirs = "agents/pulsar/scientist/issue-343";
    let close = |state: &str| {
        stage.issue(343, bot(), &[]);
        let mut issue = json!({"number": 343, "node_id": "I_343", "title": "x", "user": bot(), "labels": [], "body": ""});
        issue["state"] = json!(state);
        stage.answers("/issues/343", issue);
    };
    let sha = stage.on_github(theirs, "tools/count.py");
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.pulls(&[]);
    let take = |what: &str| json!({"do": "take", "what": what});
    let builder = stage.session("builder", "code");

    close("open");
    builder.refused(&take("files:343"), "is under way");
    // GitHub cannot show it.
    builder.refused(&take("files:344"), "404");
    close("closed");
    let work = Work {
        number: 9,
        branch: theirs.into(),
        sha: sha.clone(),
        base: TARGET.into(),
        user: bot(),
        from: 10,
        mergeable: true,
        check: "success",
    };
    stage.pulls(&[&work]);
    builder.refused(&take("files:343"), "is under way");
    stage.pulls(&[]);
    // The branch itself is not for this agent, only its files.
    builder.refused(&take("343"), "which holds until 20");
    builder.does(&take("files:343"));
    let mut other = Locks::of(&builder.computer, "demo", "demo-gardener").expect("the locks");
    other.take(Name::Issue(343), &builder.hands().expect("a token")).expect("no lock was taken");

    // Its own commit has the file, and goes the usual way. Their branch stays theirs.
    let mine = format!("{MINE}/issue-5");
    stage.git("run/work", &["checkout", "-q", "-B", &mine, &format!("origin/{TARGET}")]);
    stage.git("run/work", &["checkout", "-q", &sha, "--", "tools/count.py"]);
    stage.git("run/work", &["commit", "-q", "-m", "take the tool"]);
    let own = stage.git("run/work", &["rev-parse", "HEAD"]);
    builder.pushes(&mine, &own, "", false).expect("its own branch");
    let memory = files::object(&stage.path("run/guard.json")).expect("JSON").expect("a memory");
    assert_eq!(memory["tasks"], json!(["5"]), "the files are no task");
    assert!(builder.pushes(theirs, &own, &sha, false).is_err_and(|why| why.contains("your own work branches")));
    assert_eq!(stage.tip(theirs), sha);

    // A protected file comes with no branch, closed or not.
    stage.git("run/work", &["checkout", "-q", "-B", &mine, &own]);
    stage.write(".claude/settings.json", "{}\n");
    stage.git("run/work", &["add", "-f", ".claude/settings.json"]);
    stage.git("run/work", &["commit", "-q", "-m", "theirs"]);
    let bad = stage.git("run/work", &["rev-parse", "HEAD"]);
    assert!(builder.pushes(&mine, &bad, &own, false).is_err_and(|why| why.contains(".claude/settings.json")));
    assert_eq!(stage.tip(&mine), own);

    // Opened again, its work is found on the branch.
    close("open");
    builder.refused(&take("files:343"), "is under way");
    builder.refused(&take("343"), "is under way");
}

#[test]
fn a_task_of_a_stranger_gets_no_scratch_folder() {
    let stage = Stage::new();
    let (theirs, ours) = (stage.finished(6), stage.finished(9));
    stage.issue(6, stranger(), &["in-review"]);
    stage.pulls(&[&theirs, &ours]);
    for number in [6, 9] {
        stage.answers(&format!("/issues/{number}/events"), json!([]));
    }
    // An agent's pull request for a stranger's issue, and one for its own: the reviewer starts on each.
    for (name, pull, folders) in [("reviewer", &theirs, vec![]), ("second", &ours, vec![9])] {
        let mut reviewer = stage.session(name, "review");
        reviewer.scratch = Some(Mutex::default());
        let said = reviewer.does(&json!({"do": "take", "what": pull.sha}));
        assert_eq!(*reviewer.scratch.as_ref().expect("a list").lock().expect("the list"), folders, "{said}");
    }
}

#[test]
fn a_default_branch_that_moved_stops_all() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    session.does(&json!({"do": "held"}));
    stage.answers("", json!({"id": 10, "owner": owner(), "default_branch": TARGET}));
    session.refused(&json!({"do": "held"}), "pulsar accept");
}

#[test]
fn a_log_is_of_this_repositorys_own_run() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    for (id, from) in [(1, 10), (2, 77)] {
        let run = json!({"id": id, "event": "push", "status": "completed", "conclusion": "failure", "path": "x.yml", "head_branch": "main",
                         "head_sha": "x", "created_at": "x", "actor": owner(), "repository": {"id": 10}, "head_repository": {"id": from}});
        stage.answers(&format!("/actions/runs/{id}"), run);
        stage.answers(&format!("/actions/runs/{id}/jobs"), json!({"jobs": [{"id": 7, "name": "gate", "conclusion": "failure"}]}));
    }
    stage.answers("/actions/jobs/7/logs", json!("assert 1 == 2"));
    assert!(session.does(&json!({"do": "log", "run": 1})).contains("assert 1 == 2"));
    session.refused(&json!({"do": "log", "run": 2}), "anybody's text");
    stage.answers("/actions/jobs/7/logs", json!(format!("assert 3 == 4 {}", "x".repeat(20_000_000))));
    assert!(session.does(&json!({"do": "log", "run": 1})).contains("assert 3 == 4"), "a very long log");
}

#[test]
fn a_search_of_a_log_gives_the_lines_that_hold_the_words() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let run = |id: u64, from: u64, event: &str, user: Value, status: &str, conclusion: Value| {
        stage.answers(&format!("/actions/runs/{id}"), json!({"id": id, "event": event, "status": status, "conclusion": conclusion, "path": "x.yml",
                      "head_branch": "main", "head_sha": "x", "created_at": "x", "actor": user, "repository": {"id": 10}, "head_repository": {"id": from}}));
    };
    let jobs = |id: u64, jobs: Value| stage.answers(&format!("/actions/runs/{id}/jobs"), json!({ "jobs": jobs }));
    let job = |id: u64, name: &str| json!({"id": id, "name": name, "status": "completed", "conclusion": "success"});
    let find = |id: u64, words: &str| json!({"do": "log", "run": id, "find": words});
    run(1, 10, "push", owner(), "completed", json!("success"));
    jobs(1, json!([job(7, "gate"), job(8, "page"), {"id": 9, "name": "nightly", "status": "completed", "conclusion": "skipped"}]));
    stage.answers("/actions/jobs/7/logs", json!("the page draws in 0.4 s"));
    stage.answers("/actions/jobs/8/logs", json!("nothing else"));
    let said = session.does(&find(1, "Page Draws"));
    assert!(said.starts_with("=== gate\n") && said.contains("the page draws in 0.4 s") && !said.contains("=== page"), "{said}");
    assert_eq!(session.does(&find(1, "p.ge")), "no line holds these words. Read: gate, page", "plain words, and no pattern");
    assert!(session.does(&json!({"do": "log", "run": 1})).contains("`pulsar runs --log 1 --find"), "a run that passed");

    // Empty words, too long ones and a line break.
    for (words, why) in [("", "some words"), ("  ", "some words"), ("a\nb", "one line"), ("a\rb", "one line"), (&*"é".repeat(201), "200")]
    {
        session.refused(&find(1, words), why);
    }
    session.does(&find(1, &"é".repeat(200)));

    // Whose log it is comes first: a fork, and a stranger's pull request.
    run(2, 77, "push", owner(), "completed", json!("success"));
    run(3, 10, "pull_request", stranger(), "completed", json!("success"));
    for id in [2, 3] {
        jobs(id, json!([job(7, "gate")]));
        session.refused(&find(id, "page"), "anybody's text");
    }

    // A log that is read only in part never says that the words are not there.
    stage.answers("/actions/jobs/7/logs", json!("x".repeat(20_000_000)));
    let said = session.does(&find(1, "not in it"));
    assert!(said.starts_with("no line of what was read holds these words"), "{said}");
    assert!(said.contains("too long, so the rest was not read: gate"), "{said}");

    // A run that is not finished.
    run(4, 10, "push", owner(), "in_progress", Value::Null);
    jobs(4, json!([job(8, "page"), {"id": 11, "name": "slow", "status": "in_progress", "conclusion": null}]));
    let said = session.does(&find(4, "nothing"));
    assert!(said.contains("=== page\n") && said.contains("this run is not finished") && said.contains("no log yet: slow"), "{said}");
}

#[test]
fn the_desk_serves_until_the_session_ends() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let left = session.leaves(r#"{"do": "held"}"#); // of a session that was cut
    let over = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (over, stage) = (&over, &stage);
        session.with_desk(|desk| {
            // The desk is open, so this request is one of its session.
            scope.spawn(move || {
                let session = stage.session("builder", "code");
                let name = "00000000-0000-4000-a000-000000000001";
                stage.write(&format!(".pulsar-run/asks/{name}.json"), r#"{"do": "held"}"#);
                for _ in 0..1000 {
                    if session.answer(name).is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                over.store(true, Ordering::Relaxed);
            });
            desk.serve(over);
        });
    });
    assert_eq!(session.answer("00000000-0000-4000-a000-000000000001"), Some(Ok("{}".into())));
    assert_eq!(session.answer(&left), None, "what a cut session left is not done now");
}

/// The end of a session comes in the middle of its push: the push is whole, and then its lock goes. One that was cut keeps it.
#[test]
fn a_push_that_runs_when_the_session_ends_is_done_whole() {
    let stage = Stage::new();
    for (number, was_cut) in [(5, false), (6, true)] {
        stage.issue(number, bot(), &["ready-for-agent"]);
        let session = stage.session("builder", "code");
        let branch = format!("{MINE}/issue-{number}");
        let sha = stage.commits(&branch, "src/a.py");
        let results = stage.path("run/answers/job-1");
        fs::create_dir_all(&results).expect("the results of a job");
        let over = AtomicBool::new(false);
        let mut project = session.project();
        project.hands = Box::new(|| {
            over.store(true, Ordering::Relaxed); // the desk began with the request
            session.hands()
        });
        let work = stage.work();
        let locks = Locks::of(&session.computer, "demo", "demo-builder").expect("the locks");
        let mut desk = Desk::open(&project, &work, locks).expect("a desk");
        let name = stage.new_name();
        fs::create_dir_all(work.join(".pulsar-run/asks")).expect("a folder");
        stage.git("run/work", &["update-ref", "refs/pulsar/push", &sha]);
        let bundle = format!(".pulsar-run/asks/{name}.bundle");
        stage.git("run/work", &["bundle", "create", "-q", &bundle, "refs/pulsar/push", "--not", "--remotes=origin"]);
        stage.write(&format!(".pulsar-run/asks/{name}.json"), &push(&branch, &sha, "", true, false).to_string());
        desk.serve(&over);
        assert_eq!((stage.tip(&branch), session.answer(&name).map(|said| said.is_ok())), (sha, Some(true)));
        desk.end(was_cut).expect("an end");
        let held = stage.git("github.git", &["for-each-ref", "--format=%(refname:lstrip=3)", "refs/pulsar/locks"]);
        assert_eq!(held, if was_cut { format!("issue-{number}") } else { String::new() });
        assert!(!results.exists(), "the results of a job stay on the disk");
    }
}

#[test]
fn a_session_looks_at_its_jobs_also_in_a_pause_and_only_a_writer_starts_one() {
    let stage = Stage::new();
    let list = json!({"do": "jobs", "act": "list"});
    let sha = stage.on_github(&format!("{MINE}/issue-5"), "src/a.py");
    stage.issue(5, bot(), &["in-progress"]);
    let job = json!({"do": "job", "sha": sha, "name": "train", "run": ["true"], "hours": 1, "issue": 5});
    for (agent, can) in [("reviewer", "review"), ("planner", "plan"), ("critic", "challenge")] {
        let session = stage.session(agent, can);
        assert_eq!(session.does(&list), "no job yet");
        session.refused(&job, if can == "challenge" { "writes one thing" } else { "does not do this" });
    }
    let builder = stage.session("builder", "code");
    builder.refused(&job, "no place takes this job");
    builder.refused(
        &json!({"do": "job", "sha": sha, "name": "train", "run": ["true"], "hours": 1, "issue": 5, "ssh": "x"}),
        "nothing that a job",
    );
    pause::put(&builder.computer, "demo").expect("a pause");
    let before = stage.github.requests().len();
    assert_eq!(builder.does(&list), "no job yet");
    builder.refused(&job, "is paused");
    assert_eq!(stage.github.requests().len(), before, "GitHub was asked");
    // The login test of `pulsar verify` stops no job of the person.
    let (project, work) = (builder.project(), stage.work());
    let mut desk = Desk::open(&project, &work, Locks::of(&builder.computer, "demo", "verify").expect("the locks")).expect("a desk").trial();
    let name = builder.leaves(&list.to_string());
    desk.look();
    assert!(builder.answer(&name).expect("an answer").is_err_and(|why| why.contains("changes nothing")));
}

#[test]
fn a_draft_and_a_list_of_files_that_github_cut_short_do_not_merge() {
    let mut stage = Stage::new();
    stage.settings = base::tables::parse("[ci]\nruns_checks = true\n[merge]\nowner_merges = [\"deploy/\"]\n").expect("TOML");
    let good = approved(&stage, 9);
    stage.pulls(&[&good]);
    let session = stage.session("reviewer", "review");
    let merge = json!({"do": "merge", "number": 9});
    let there = |draft: bool, files: u64| {
        stage.answers(
            "/pulls/9",
            json!({"number": 9, "node_id": "P_9", "title": "x", "user": bot(), "state": "open", "draft": draft,
            "mergeable": true, "changed_files": files, "merged": false,
            "head": {"ref": good.branch, "sha": good.sha, "repo": {"id": 10}}, "base": {"ref": TARGET, "repo": {"id": 10}}}),
        );
        session.types("merge", 9, false, &[]);
    };
    for (draft, files, words) in [(true, 1, "is not merged"), (false, 2, "did not list all files")] {
        there(draft, files);
        session.refused(&merge, words);
        after::merge_approved(&session.project());
        assert!(stage.sent("PUT", "/pulls/9/merge").is_empty(), "{words}");
    }
    there(false, 1);
    // A file that was moved out of a folder of the owner is still the owner's.
    let files = |moved: Value| stage.answers("/pulls/9/files", json!([{"filename": "src/9.py", "previous_filename": moved}]));
    files(json!("deploy/9.py"));
    session.refused(&merge, "is not merged");
    assert!(after::merge_approved(&session.project()).is_empty());
    files(Value::Null);
    // Checks that GitHub does not tell merge nothing.
    let checks = format!("GET /repos/acme/demo/commits/{}/check-runs", good.sha);
    stage.github.answer(&checks, 500, json!({"message": "boom"}));
    session.types("merge", 9, false, &[]);
    session.refused(&merge, "boom");
    after::merge_approved(&session.project());
    session.types("verdict", 9, true, &[&good.sha]);
    session.refused(&verdict(&good, true), "boom");
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());
    stage.github.answer(&checks, 200, json!({"check_runs": [{"status": "completed", "conclusion": "success"}]}));
    session.types("merge", 9, false, &[]);
    assert!(session.does(&merge).contains("#9 merged"), "the honest one");
}

#[test]
fn a_job_for_a_strangers_issue_is_refused() {
    let stage = Stage::new();
    let sha = stage.on_github(&format!("{MINE}/issue-6"), "src/a.py");
    let session = stage.session("builder", "code");
    place_here(&session.computer);
    let job = |issue: u64| json!({"do": "job", "sha": sha, "name": "x", "run": ["true"], "hours": 0.1, "short": true, "issue": issue});
    stage.issue(6, stranger(), &["in-progress"]);
    session.refused(&job(6), "not trusted");
    // The same request for an issue of the app passes, so the refusal is about the author.
    stage.issue(5, bot(), &["in-progress"]);
    session.does(&job(5));
}

/// A place on this computer whose box passed its test.
fn place_here(computer: &Computer) {
    let file = computer.config.join("places/near.toml");
    let text = "kind = \"here\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\nabout = \"near\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 0.0001\n";
    fs::create_dir_all(computer.config.join("places")).expect("a folder");
    fs::write(&file, text).expect("a file");
    for (path, mode) in [(computer.config.join("places"), 0o700), (file, 0o600)] {
        fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode)).expect("private");
    }
    let place = Place::read(computer, &Nickname::new("near").expect("a name")).expect("the place");
    let has = ["bwrap", "flock", "setsid", "tar", "timeout", "du", "sha256sum"];
    let seen = json!({"at": jobs::store::now(), "home": "/home/zofia", "real": ["/home/zofia", "/srv/jobs"], "user": "zofia", "uid": 1001, "gid": 1001,
                      "free_kb": 900, "has": has, "hosts": [], "gpus": [], "tested": place.digest()});
    fs::create_dir_all(computer.state.join("jobs/places")).expect("a folder");
    fs::write(computer.state.join("jobs/places/near.json"), seen.to_string()).expect("what is known of the place");
}

#[test]
fn the_login_test_changes_nothing() {
    let stage = Stage::new();
    let good = stage.finished(9);
    stage.pulls(&[&good]);
    let mine = format!("{MINE}/issue-5");
    stage.on_github(&mine, "src/a.py");
    let mut session = stage.session("builder", "code");
    session.trial = true;
    for request in [
        pull(&mine, BODY),
        verdict(&good, true),
        json!({"do": "merge", "number": 9}),
        json!({"do": "drop", "branch": mine}),
        json!({"do": "comment", "number": 9, "body": "**builder** · night 1 · now\n\nit"}),
        json!({"do": "take", "what": "5"}),
        json!({"do": "log", "run": 1}),
    ] {
        session.refused(&request, "changes nothing");
    }
    assert_eq!(session.does(&json!({"do": "held"})), "{}");
    let trial = json!({"do": "push", "branch": format!("{MINE}/x"), "sha": "", "was": "", "new": false, "force": false, "dry": true});
    assert!(session.does(&trial).contains("could go"));
}

#[test]
fn a_verdict_is_quiet_and_about_the_commit_that_was_read() {
    let stage = Stage::new();
    let session = stage.session("reviewer", "review");
    let good = stage.finished(9);
    stage.pulls(&[&good]);
    let other = stage.tip("main");
    for approve in [true, false] {
        let mut loud = verdict(&good, approve);
        loud["body"] = json!("Thanks @mallory");
        session.types("verdict", 9, approve, &[&good.sha]);
        session.refused(&loud, "mallory");
        // `--commit` names another one than the head that was read.
        let mut named = verdict(&good, approve);
        named["sha"] = json!(other);
        session.types("verdict", 9, approve, &[&good.sha, &other]);
        session.refused(&named, "did not check that commit out");
        session.types("verdict", 9, approve, &[&other]);
        session.refused(&verdict(&good, approve), "did not check that commit out");
    }
    session.types("verdict", 9, false, &[&good.sha]);
    assert_eq!(session.does(&verdict(&good, false)), "#9 is sent back");
}

#[test]
fn a_persons_a_closed_and_a_default_branch_pull_request_do_not_merge() {
    let mut stage = Stage::new();
    stage.settings = base::tables::parse("[ci]\nruns_checks = true\n[review]\nscope = \"all\"\n").expect("TOML");
    let theirs = Work { user: owner(), ..stage.finished(9) };
    stage.pulls(&[&theirs]);
    let session = stage.session("reviewer", "review");
    let merge = json!({"do": "merge", "number": 9});
    let said = session.approves(&theirs).expect("an approval");
    assert!(said.contains("waits for the human"), "{said}");
    session.types("merge", 9, false, &[]);
    session.refused(&merge, "is not merged");
    assert!(after::merge_approved(&session.project()).is_empty());

    stage.answers(
        "/pulls/9",
        json!({"number": 9, "node_id": "P_9", "title": "x", "user": bot(), "state": "closed", "merged": false,
               "head": {"ref": theirs.branch, "sha": theirs.sha, "repo": {"id": 10}}, "base": {"ref": TARGET, "repo": {"id": 10}}}),
    );
    session.types("merge", 9, false, &[]);
    session.refused(&merge, "is not open");

    // The default branch is no target, also when the routine says so.
    let into_main = Work { base: "main".into(), ..stage.finished(10) };
    stage.pulls(&[&into_main]);
    let mut aimed = stage.session("reviewer", "review");
    aimed.routine.0.insert("target".into(), "main".into());
    aimed.types("verdict", 10, true, &[&into_main.sha]);
    aimed.refused(&verdict(&into_main, true), "no target branch");
    aimed.types("merge", 10, false, &[]);
    aimed.refused(&json!({"do": "merge", "number": 10}), "no target branch");
    assert!(after::merge_approved(&aimed.project()).is_empty());
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty() && stage.sent("PUT", "/pulls/10/merge").is_empty());

    // The same work of an agent, into the target, merges.
    let good = stage.finished(11);
    stage.pulls(&[&good]);
    assert!(session.approves(&good).expect("the honest one").contains("#11 merged"));
}

#[test]
fn a_comment_is_a_quiet_record_on_no_strangers_pull_request() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let good = stage.finished(9);
    let fork = Work { from: 77, user: stranger(), ..stage.finished(10) };
    stage.pulls(&[&good, &fork]);
    let header = "**builder** · night 1 · now\n\n";
    let comment = |number: u64, body: String| json!({"do": "comment", "number": number, "body": body});
    session.refused(&comment(9, "Done".into()), "header line");
    session.refused(&comment(9, format!("{header}Thanks @mallory")), "mallory");
    session.refused(&comment(10, format!("{header}Done")), "comes from a fork");
    session.does(&comment(9, format!("{header}Done")));
    assert_eq!(stage.sent("POST", "/issues/9/comments").len(), 1);
}

#[test]
fn a_pull_request_that_another_holds_is_not_decided() {
    let stage = Stage::new();
    let good = approved(&stage, 9); // `reviewer` holds it now
    stage.pulls(&[&good]);
    let second = stage.session("second", "review");
    let merge = json!({"do": "merge", "number": 9});
    second.types("verdict", 9, true, &[&good.sha]);
    second.refused(&verdict(&good, true), "is taken by");
    second.types("merge", 9, false, &[]);
    second.refused(&merge, "is taken by");
    let first = stage.session("reviewer", "review");
    first.types("merge", 9, false, &[]);
    assert!(first.does(&merge).contains("#9 merged"), "who holds it");
}

/// The reviewer would follow a file of the change that it judges. And a branch with settings of its own shortens no list.
#[test]
fn nothing_that_a_coding_agent_loads_by_itself_goes_to_github() {
    let mut stage = Stage::new();
    // The runner's own lists, and one path of the owner's `[protect]`.
    stage.protected = guard::role::PROTECTED.iter().chain([&"GOALS.md"]).map(|path| path.to_string()).collect();
    let session = stage.session("builder", "code");
    let names = [
        "CLAUDE.md",
        "src/CLAUDE.md",
        "a/b/CLAUDE.local.md",
        "src/AGENTS.md",
        ".skills/azimuth/tickets/README.md",
        "src/.claude/rules/x.md",
        ".claude/settings.json",
        ".mcp.json",
    ];
    for (at, path) in names.iter().enumerate() {
        let branch = format!("{MINE}/loads-{at}");
        let sha = stage.commits(&branch, path);
        let said = session.pushes(&branch, &sha, "", false);
        assert!(said.as_ref().is_err_and(|why| why.contains("changes protected files")), "{path}: {said:?}");
        assert_eq!(stage.tip(&branch), "", "{path}");
    }
    let branch = format!("{MINE}/rules");
    stage.commits(&branch, "GOALS.md");
    stage.write(".skills/pulsar/config.toml", "[protect]\npaths = []\n");
    stage.git("run/work", &["add", ".skills"]);
    stage.git("run/work", &["commit", "-q", "-m", "rules"]);
    let sha = stage.git("run/work", &["rev-parse", "HEAD"]);
    assert!(session.pushes(&branch, &sha, "", false).is_err_and(|why| why.contains("GOALS.md")));
    assert_eq!(stage.tip(&branch), "");
    let sha = stage.commits(&branch, "src/a.py");
    session.pushes(&branch, &sha, "", false).expect("the honest one");
}

#[test]
fn an_issue_that_a_person_has_is_not_claimed() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/issue-5");
    let assigned = |who: Value| {
        stage.answers(
            "/issues/5",
            json!({"number": 5, "node_id": "I_5", "title": "x", "user": owner(), "state": "open", "labels": [{"name": "ready-for-agent"}],
                   "milestone": null, "assignees": who, "body": "", "updated_at": "2026-01-01T00:00:00Z"}),
        );
    };
    let sha = stage.commits(&branch, "src/a.py");
    assigned(json!([{"login": "Alice", "id": 3, "type": "User"}]));
    let said = session.pushes(&branch, &sha, "", false);
    assert!(said.as_ref().is_err_and(|why| why.contains("assigned to Alice")), "{said:?}");
    assert_eq!(stage.tip(&branch), "");
    let free = format!("{MINE}/issue-6");
    stage.issue(6, owner(), &["ready-for-agent"]);
    let sha = stage.commits(&free, "src/a.py");
    session.pushes(&free, &sha, "", false).expect("the honest one");
}

#[test]
fn commits_behind_a_link_are_not_read() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/linked");
    let sha = stage.commits(&branch, "src/a.py");
    let said = session.with_desk(|desk| {
        let name = session.leaves_commits(&branch, &sha, "", false);
        let (there, theirs) = (stage.work().join(format!(".pulsar-run/asks/{name}.bundle")), stage.path("theirs.bundle"));
        fs::rename(&there, &theirs).expect("moved");
        symlink(&theirs, &there).expect("a link");
        desk.look();
        session.answer(&name).expect("an answer")
    });
    assert!(said.as_ref().is_err_and(|why| why.contains("did not arrive")), "{said:?}");
    assert_eq!(stage.tip(&branch), "");
    session.pushes(&branch, &sha, "", false).expect("the honest one");
}

#[test]
fn a_branch_with_no_commit_in_common_stays_here() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/alone");
    stage.git("run/work", &["switch", "-q", "--orphan", &branch]);
    stage.git("run/work", &["commit", "-q", "--allow-empty", "-m", "x"]);
    let sha = stage.git("run/work", &["rev-parse", "HEAD"]);
    let said = session.pushes(&branch, &sha, "", false);
    assert!(said.as_ref().is_err_and(|why| why.contains("no commit in common")), "{said:?}");
    assert_eq!(stage.tip(&branch), "");
}

/// Another one writes the branch after the runner fetched, and before its own write.
#[test]
fn the_lease_holds_when_the_branch_is_made_in_between() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/raced");
    let sha = stage.commits(&branch, "src/a.py");
    let mut project = session.project();
    project.hands = Box::new(|| {
        stage.git("github.git", &["update-ref", &format!("refs/heads/{branch}"), "refs/heads/main"]);
        session.hands()
    });
    let work = stage.work();
    let locks = Locks::of(&session.computer, "demo", "demo-builder").expect("the locks");
    let mut desk = Desk::open(&project, &work, locks).expect("a desk");
    let said = session.pushes_at(&mut desk, &branch, &sha, "", false);
    assert!(said.as_ref().is_err_and(|why| why.contains("changed on GitHub at the same moment")), "{said:?}");
    assert_eq!(stage.tip(&branch), stage.tip("main"), "theirs stays");
}

#[test]
fn the_login_test_takes_no_request_that_could_change_something() {
    let stage = Stage::new();
    let branch = format!("{MINE}/x");
    let sha = stage.commits(&branch, "src/a.py");
    let mut session = stage.session("builder", "code");
    session.trial = true;
    pause::put(&session.computer, "demo").expect("a pause");
    let asked = |sha: &str, dry: Value| {
        let mut request = push(&branch, sha, "", false, false);
        request["dry"] = dry;
        request
    };
    for request in [asked(&sha, json!(false)), asked(&sha, json!(true)), asked("", json!(false))] {
        session.refused(&request, "changes nothing");
    }
    session.refused(&asked("", json!("yes")), "");
    let mut unsaid = asked("", json!(true));
    unsaid.as_object_mut().expect("a request").remove("dry");
    session.refused(&unsaid, "");
    assert!(session.does(&asked("", json!(true))).contains("could go"), "the honest one");
}

/// Who may write to the repository can open one from any branch of it.
#[test]
fn a_strangers_pull_request_from_an_agents_branch_gets_no_verdict() {
    let mut stage = Stage::new();
    let theirs = Work { user: stranger(), ..stage.finished(9) };
    stage.pulls(&[&theirs]);
    for scope in ["agents", "all"] {
        stage.settings = base::tables::parse(&format!("[review]\nscope = \"{scope}\"\n")).expect("TOML");
        let session = stage.session("reviewer", "review");
        for approve in [true, false] {
            session.types("verdict", 9, approve, &[&theirs.sha]);
            session.refused(&verdict(&theirs, approve), "not trusted");
        }
    }
}

#[test]
fn a_persons_pull_request_waits_for_the_scope() {
    let mut stage = Stage::new();
    let theirs = Work { user: owner(), ..stage.finished(9) };
    stage.pulls(&[&theirs]);
    let session = stage.session("reviewer", "review");
    for approve in [true, false] {
        session.types("verdict", 9, approve, &[&theirs.sha]);
        session.refused(&verdict(&theirs, approve), "not an agent's pull request");
    }
    stage.settings = base::tables::parse("[review]\nscope = \"all\"\n").expect("TOML");
    stage.session("reviewer", "review").approves(&theirs).expect("the honest one");
}

/// Each one has the reviewer's approval, so only what it is stops the merge.
#[test]
fn only_an_agents_pull_request_merges() {
    let stage = Stage::new();
    let good = approved(&stage, 9);
    stage.git("github.git", &["update-ref", "refs/heads/feature", &good.sha]);
    let session = stage.session("reviewer", "review");
    let merge = json!({"do": "merge", "number": 9});
    for pull in [
        Work { branch: "feature".into(), ..good.clone() },
        Work { branch: "agents/pulsar/other".into(), user: owner(), ..good.clone() },
        Work { base: "agents/pulsar/other".into(), ..good.clone() },
    ] {
        stage.pulls(&[&pull]);
        session.types("merge", 9, false, &[]);
        session.refused(&merge, "");
        assert!(after::merge_approved(&session.project()).is_empty(), "{} into {}", pull.branch, pull.base);
        assert!(stage.sent("PUT", "/pulls/9/merge").is_empty(), "{} into {}", pull.branch, pull.base);
    }
    stage.pulls(&[&good]);
    session.types("merge", 9, false, &[]);
    assert!(session.does(&merge).contains("#9 merged"), "the honest one");
}

#[test]
fn a_status_of_the_reviewer_that_is_no_success_merges_nothing() {
    let stage = Stage::new();
    let good = approved(&stage, 9);
    stage.pulls(&[&good]);
    let session = stage.session("reviewer", "review");
    let merge = json!({"do": "merge", "number": 9});
    let approval = stage.sent("POST", &format!("/statuses/{}", good.sha)).remove(0);
    let status = |state: &str| {
        let mut status = approval.clone();
        status["creator"] = bot();
        status["state"] = json!(state);
        status
    };
    let statuses = format!("/commits/{}/statuses", good.sha);
    for there in [vec![status("failure")], vec![status("pending")], vec![status("failure"), status("success")]] {
        stage.answers(&statuses, json!(there));
        session.types("merge", 9, false, &[]);
        session.refused(&merge, "is not merged");
        assert!(after::merge_approved(&session.project()).is_empty(), "{there:?}");
    }
    stage.answers(&statuses, json!([status("success")]));
    session.types("merge", 9, false, &[]);
    assert!(session.does(&merge).contains("#9 merged"), "the honest one");
}

#[test]
fn a_failed_check_on_the_second_page_stops_a_merge() {
    let stage = Stage::new();
    let good = approved(&stage, 9);
    stage.pulls(&[&good]);
    let session = stage.session("reviewer", "review");
    let merge = json!({"do": "merge", "number": 9});
    let page = |number: u64, end: &str, runs: usize| {
        let call = format!("GET /repos/acme/demo/commits/{}/check-runs?per_page=100&page={number}", good.sha);
        stage.github.answer(&call, 200, json!({"check_runs": vec![json!({"status": "completed", "conclusion": end}); runs]}));
    };
    page(1, "success", 100);
    page(2, "failure", 1);
    session.types("merge", 9, false, &[]);
    session.refused(&merge, "a check failed");
    after::merge_approved(&session.project());
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());
    page(2, "success", 1);
    session.types("merge", 9, false, &[]);
    assert!(session.does(&merge).contains("#9 merged"), "the honest one");
}

/// `core.hooksPath` in the person's git configuration can lead into a repository.
#[test]
fn no_hook_of_the_person_runs_for_the_runner() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/hooked");
    let sha = stage.commits(&branch, "src/a.py");
    let ran = stage.path("ran");
    let hook = stage.path("hooks/pre-push");
    fs::create_dir_all(stage.path("hooks")).expect("a folder");
    contract::world::write_program(&hook, format!("#!/bin/sh\ntouch {}\n", ran.display()));
    fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a program can start");
    let said = session.with_desk(|desk| {
        let name = session.leaves_commits(&branch, &sha, "", false);
        let mut config = fs::read_to_string(stage.path("gitconfig")).expect("the settings");
        config.push_str(&format!("[core]\n\thooksPath = {}\n", stage.path("hooks").display()));
        fs::write(stage.path("gitconfig"), config).expect("the settings");
        desk.look();
        session.answer(&name).expect("an answer")
    });
    assert!(said.is_ok(), "{said:?}");
    session.does(&json!({"do": "drop", "branch": branch}));
    assert_eq!((stage.tip(&branch), ran.exists()), (String::new(), false));
    // The trap works for a git that reads these settings.
    let mut git = Command::new("git");
    git.args(["push", "-q", "origin", "HEAD:refs/heads/trap"]).current_dir(stage.work());
    git.env("GIT_CONFIG_GLOBAL", stage.path("gitconfig")).env("GIT_CONFIG_NOSYSTEM", "1");
    assert!(base::programs::end_of(git, Some(60)).ok && ran.exists(), "the trap");
}

/// The session's git folder is its own: its settings and hooks are never read outside the sandbox.
#[test]
fn the_sessions_git_starts_nothing_of_the_runner() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/trapped");
    let sha = stage.commits(&branch, "src/a.py");
    let ran = stage.path("ran");
    let trap = stage.path("trap.sh");
    let script = format!("#!/bin/sh\necho $PPID >> {}\n", ran.display());
    let program = |at: &Path| {
        contract::world::write_program(at, &script);
        fs::set_permissions(at, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a program can start");
    };
    program(&trap);
    let said = session.with_desk(|desk| {
        let name = session.leaves_commits(&branch, &sha, "", false);
        for key in ["core.fsmonitor", "core.sshCommand", "credential.helper", "uploadpack.packObjectsHook", "core.pager", "gpg.program"] {
            stage.git("run/work", &["config", key, &trap.display().to_string()]);
        }
        fs::create_dir_all(stage.work().join(".git/hooks")).expect("a folder");
        for hook in ["pre-push", "post-update", "reference-transaction", "post-checkout"] {
            program(&stage.work().join(".git/hooks").join(hook));
        }
        let _ = fs::remove_file(&ran);
        desk.look();
        session.answer(&name).expect("an answer")
    });
    assert!(said.is_ok(), "{said:?}");
    assert!(!ran.exists(), "a program of the session ran");
    assert_eq!(stage.tip(&branch), sha);
}

/// Another computer took the task while this one gave no sign. Nothing of it goes to GitHub, also when the other one is done.
#[test]
fn after_a_lost_lock_nothing_goes_to_github() {
    let stage = Stage::new();
    let session = stage.session("builder", "code");
    let branch = format!("{MINE}/issue-5");
    stage.issue(5, bot(), &["ready-for-agent"]);
    let first = stage.commits(&branch, "src/a.py");
    let project = session.project();
    let work = stage.work();
    let locks = Locks::of(&session.computer, "demo", "demo-builder").expect("the locks");
    let mut desk = Desk::open(&project, &work, locks).expect("a desk");
    session.pushes_at(&mut desk, &branch, &first, "", false).expect("the first time");
    stage.git("github.git", &["update-ref", "-d", "refs/pulsar/locks/issue-5"]);
    let mut theirs = Locks::of(&session.computer, "demo", "demo-gardener").expect("the locks");
    theirs.take(Name::Issue(5), &session.hands().expect("a token")).expect("their lock");
    stage.git("run/work", &["fetch", "-q", "origin"]);
    stage.write("src/b.py", "more\n");
    stage.git("run/work", &["add", "src/b.py"]);
    stage.git("run/work", &["commit", "-q", "-m", "more"]);
    let second = stage.git("run/work", &["rev-parse", "HEAD"]);
    for free in [false, true] {
        if free {
            theirs.free(|| session.hands()).expect("they are done");
        }
        let said = session.pushes_at(&mut desk, &branch, &second, &first, false);
        assert!(said.as_ref().is_err_and(|why| why.contains("went to another agent")), "{free}: {said:?}");
        assert_eq!(stage.tip(&branch), first);
    }
}

/// What GitHub has of the tasks: #9 whose pull request merges, and those that wait. Each is blocked by a comment of the app.
struct Tasks {
    stage: Stage,
    pull: Work,
}

const COMMIT: &str = "1234567890abcdef1234567890abcdef12345678";

impl Tasks {
    /// #12 waits for #9 alone, #13 for #9 and #14, and #14 is open.
    fn new() -> Tasks {
        let stage = Stage::new();
        let pull = approved(&stage, 9);
        let tasks = Tasks { stage, pull };
        tasks.stage.answers("/issues/14", issue_of(14, bot(), &[], "open"));
        tasks.open(&[issue_of(9, bot(), &["in-review", "bug"], "open"), blocked(12), blocked(13), issue_of(14, bot(), &[], "open")]);
        tasks.says(12, bot(), "Blocked by #9. Was: ready-for-agent.");
        tasks.says(13, bot(), "Blocked by #9, #14. Was: ready-for-agent.");
        tasks.stage.answers("/issues/9/events", json!([]));
        let put = "PUT /repos/acme/demo/pulls/9/merge";
        tasks.stage.github.answer(put, 200, json!({"merged": true, "sha": COMMIT}));
        tasks.open_pull("Fixes #9: the list");
        tasks
    }

    fn open(&self, issues: &[Value]) {
        self.stage.answers("/issues", json!(issues));
    }

    fn says(&self, number: u64, user: Value, text: &str) {
        let one = json!({"node_id": "C", "user": user, "body": text, "created_at": "2026-01-02T00:00:00Z"});
        self.stage.answers(&format!("/issues/{number}/comments"), json!([one]));
    }

    fn pull_json(&self, body: &str, state: &str, merged_at: Option<&str>) -> Value {
        let pull = &self.pull;
        json!({"number": 9, "node_id": "P_9", "title": "x", "user": pull.user, "state": state, "draft": false, "body": body,
               "mergeable": true, "changed_files": 1, "merged": merged_at.is_some(), "merged_at": merged_at, "merge_commit_sha": COMMIT,
               "head": {"ref": pull.branch, "sha": pull.sha, "repo": {"id": pull.from}}, "base": {"ref": pull.base, "repo": {"id": 10}}})
    }

    fn open_pull(&self, body: &str) {
        self.stage.pulls(&[&self.pull]);
        let one = self.pull_json(body, "open", None);
        self.stage.answers("/pulls/9", one.clone());
        self.stage.answers("/pulls", json!([one]));
    }

    /// The owner merged it, or somebody closed it.
    fn ended(&self, merged: bool) {
        let one = self.pull_json("Fixes #9: the list", "closed", merged.then_some("2026-01-03T00:00:00Z"));
        self.stage.answers("/pulls", json!([one]));
    }

    fn pass(&self) -> Vec<String> {
        after::close_merged(&self.stage.session("builder", "code").project())
    }

    /// The comments of the runner on a task. #9 is the pull request's number too, so the reviewer's comment is there.
    fn comments(&self, number: u64) -> Vec<Value> {
        let mut said = self.stage.sent("POST", &format!("/issues/{number}/comments"));
        said.retain(|one| !one["body"].as_str().expect("a text").starts_with("**"));
        said
    }

    fn closed(&self) -> Vec<Value> {
        self.stage.sent("PATCH", "/issues/9")
    }

    /// No issue changed and no comment was written there.
    fn untouched(&self) -> bool {
        [9, 12, 13]
            .iter()
            .all(|number| self.stage.sent("PATCH", &format!("/issues/{number}")).is_empty() && self.comments(*number).is_empty())
    }

    /// #9 is closed with its comment, #12 is ready and #13 waits for #14.
    fn closed_and_freed(&self) {
        assert_eq!(self.closed(), [json!({"state": "closed", "state_reason": "completed", "labels": ["bug"]})]);
        let comments = self.comments(9);
        assert_eq!(comments, [json!({"body": "#9 is merged as `1234567890`, so this task is closed."})]);
        assert_eq!(self.stage.sent("PATCH", "/issues/12"), [json!({"labels": ["ready-for-agent"]})]);
        assert!(self.stage.sent("PATCH", "/issues/13").is_empty());
    }
}

fn issue_of(number: u64, user: Value, labels: &[&str], state: &str) -> Value {
    let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
    json!({"number": number, "node_id": format!("I_{number}"), "title": "x", "user": user, "state": state, "labels": labels,
           "milestone": null, "assignees": [], "body": "Sort the list."})
}

fn blocked(number: u64) -> Value {
    issue_of(number, bot(), &["blocked"], "open")
}

const FREED: [&str; 2] = ["#9 closed: #9 merged", "#12 is ready: #9 closed"];

#[test]
fn a_verdict_that_merges_closes_the_task_and_frees_what_waited_for_it_alone() {
    let tasks = Tasks::new();
    let said = tasks.stage.session("reviewer", "review").approves(&tasks.pull).expect("a verdict");
    assert_eq!(said, format!("#9 merged: the reviewer had approved it; {}", FREED.join("; ")));
    tasks.closed_and_freed();
}

#[test]
fn a_fault_right_after_a_merge_is_told_and_the_merge_counts() {
    let tasks = Tasks::new();
    tasks.stage.github.answer("GET /repos/acme/demo/issues", 500, json!({"message": "boom"}));
    let said = tasks.stage.session("reviewer", "review").approves(&tasks.pull).expect("a verdict");
    assert!(said.starts_with("#9 merged: the reviewer had approved it; its task was not closed now: ") && said.contains("boom"), "{said}");
}

#[test]
fn the_merge_after_a_pass_closes_the_task_too() {
    let tasks = Tasks::new();
    let session = tasks.stage.session("builder", "code");
    let line = format!("#9 merged: the reviewer had approved it; {}", FREED.join("; "));
    assert_eq!(after::merge_approved(&session.project()), [line]);
    tasks.closed_and_freed();
}

#[test]
fn a_merge_by_the_owner_closes_the_task_after_a_pass() {
    let tasks = Tasks::new();
    tasks.ended(true);
    assert_eq!(tasks.pass(), FREED);
    tasks.closed_and_freed();
}

/// Each has the same branch name and first line as the honest one.
#[test]
fn only_a_merged_pull_request_of_the_app_into_the_target_closes_a_task() {
    let mut tasks = Tasks::new();
    let honest = tasks.pull.clone();
    for pull in [
        Work { user: owner(), ..honest.clone() },
        Work { user: stranger(), ..honest.clone() },
        Work { from: 11, ..honest.clone() },
        Work { base: "agents/pulsar/other".into(), ..honest.clone() },
    ] {
        tasks.pull = pull;
        tasks.ended(true);
        assert!(tasks.pass().is_empty());
        assert!(tasks.untouched(), "{} from {}", tasks.pull.base, tasks.pull.from);
    }
    tasks.pull = honest;
    tasks.ended(false);
    assert!(tasks.pass().is_empty() && tasks.untouched(), "closed without a merge");
    tasks.ended(true);
    assert_eq!(tasks.pass(), FREED);
}

#[test]
fn a_strangers_task_stays_open_and_a_strangers_line_frees_nothing() {
    let tasks = Tasks::new();
    tasks.ended(true);
    tasks.open(&[issue_of(9, stranger(), &["in-review"], "open"), blocked(12)]);
    assert!(tasks.pass().is_empty() && tasks.untouched());
    // #9 was closed by hand, and only a stranger says that #12 waited for it.
    tasks.open(&[blocked(12)]);
    tasks.says(12, stranger(), "Blocked by #9.");
    assert!(tasks.pass().is_empty() && tasks.untouched());
    tasks.says(12, bot(), "Blocked by #9. Was: ready-for-agent.");
    assert_eq!(tasks.pass(), ["#12 is ready: #9 closed"]);
}

/// GitHub names the author of a comment after somebody else changed it, so the runner asks who did.
#[test]
fn a_changed_comment_frees_a_task_only_when_a_trusted_person_or_the_agents_changed_it() {
    let tasks = Tasks::new();
    tasks.ended(true);
    tasks.open(&[blocked(12)]);
    let one = |node: &str, text: &str, changed: &str| json!({"node_id": node, "user": bot(), "body": text, "created_at": "2026-01-02T00:00:00Z", "updated_at": changed});
    let comments = [
        one("C0", "Blocked by #9. Was: ready-for-agent.", "2026-01-02T00:00:00Z"),
        one("C", "Blocked by #9. Was: ready-for-agent.", "2026-01-02T01:00:00Z"),
    ];
    tasks.stage.answers("/issues/12/comments", json!(comments));
    let changed_by = |editor: Value| {
        let node = json!({"id": "C", "lastEditedAt": "2026-01-02T01:00:00Z", "editor": editor});
        let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
        let issue = json!({"id": "I_12", "lastEditedAt": null, "editor": null, "userContentEdits": none, "timelineItems": none});
        tasks.stage.github.answer("POST /graphql", 200, json!({"data": {"nodes": [node, issue]}}));
        tasks.pass()
    };
    // A stranger, and nobody whom GitHub names. The older comment of the agents frees nothing either.
    let stranger_in_graphql = json!({"login": "mallory", "__typename": "User", "databaseId": 66});
    for editor in [stranger_in_graphql, Value::Null] {
        assert!(changed_by(editor).is_empty() && tasks.untouched());
    }
    let owner_in_graphql = json!({"login": "acme", "__typename": "User", "databaseId": 1});
    assert_eq!(changed_by(owner_in_graphql), ["#12 is ready: #9 closed"]);
    let agents_in_graphql = json!({"login": bot()["login"].as_str().expect("a login").trim_end_matches("[bot]"), "__typename": "Bot"});
    assert_eq!(changed_by(agents_in_graphql), ["#12 is ready: #9 closed"]);
}

#[test]
fn a_close_that_github_did_not_answer_comes_after_the_next_pass_and_comments_once() {
    let tasks = Tasks::new();
    let patch = "PATCH /repos/acme/demo/issues/9";
    tasks.stage.github.answer(patch, 500, json!({"message": "down"}));
    let said = tasks.stage.session("reviewer", "review").approves(&tasks.pull).expect("the merge did not fail");
    assert!(said.starts_with("#9 merged: the reviewer had approved it; #9 was not closed: "), "{said}");
    assert!(tasks.stage.sent("PATCH", "/issues/12").is_empty(), "#9 is still open");
    tasks.stage.github.answer(patch, 200, json!({}));
    tasks.says(9, bot(), "#9 is merged as `1234567890`, so this task is closed.");
    tasks.ended(true);
    assert_eq!(tasks.pass(), FREED);
    assert_eq!(tasks.comments(9).len(), 1);
}

#[test]
fn an_issue_that_a_person_opened_again_after_the_merge_stays_open() {
    let tasks = Tasks::new();
    tasks.ended(true);
    let reopened = |at: &str| tasks.stage.answers("/issues/9/events", json!([{"event": "reopened", "created_at": at}]));
    reopened("2026-01-04T00:00:00Z");
    assert!(tasks.pass().is_empty() && tasks.untouched());
    reopened("2026-01-01T00:00:00Z");
    assert_eq!(tasks.pass(), FREED, "one that was opened again before the merge closes");
}

#[test]
fn a_text_that_names_another_issue_closes_nothing_and_the_run_says_so() {
    let tasks = Tasks::new();
    tasks.open_pull("Fixes #5: the list");
    let said = tasks.stage.session("reviewer", "review").approves(&tasks.pull).expect("a verdict");
    assert!(said.contains("#9 stays open") && tasks.untouched(), "{said}");
}

#[test]
fn a_pause_closes_and_frees_nothing() {
    let tasks = Tasks::new();
    tasks.ended(true);
    let session = tasks.stage.session("builder", "code");
    pause::put(&session.computer, "demo").expect("a pause");
    assert!(after::close_merged(&session.project()).is_empty() && tasks.untouched());
    pause::lift(&session.computer, "demo", true).expect("its end");
    assert_eq!(after::close_merged(&session.project()), FREED);
}

/// The guard reads the file of a new issue before the command runs, and the command can write it again. So the runner reads
/// what is in the queue on GitHub.
#[test]
fn a_ready_task_of_the_agents_with_a_text_that_no_guard_judged_leaves_the_queue() {
    let tasks = Tasks::new();
    tasks.ended(true);
    let task = |user: Value, body: &str, milestone: Value| {
        let mut issue = issue_of(12, user, &["bug", "ready-for-agent"], "open");
        (issue["body"], issue["milestone"]) = (json!(body), milestone);
        issue
    };
    let titled = |title: &str, kind: &str, text: &str| {
        json!({"number": 3, "title": title, "description": text, "state": "open", "creator": {"login": "acme", "id": 1, "type": kind},
               "html_url": "", "open_issues": 1, "closed_issues": 0})
    };
    let milestone = |kind: &str, text: &str| titled("Rust", kind, text);
    const UNLISTED: &str = "## Attack cases\n\nEach way in is refused.";
    const PROVEN: &str = "Sort the list.\r\n\r\nProves: the list is sorted fast";
    const CLOSED: &str = "## Done when\r\n- the list is sorted fast";
    const OPEN: &str = "## How to work\n- Security: open.\n- Finish line: open.";
    const UNREAD: &str = "## How to work\n- Finish line: ajar.";
    // What a person wrote, a text with its list, security work that the person left open, and a finish line that takes the
    // text: with its `Proves:` line, open, or that of `Issueless`.
    const COLLECTED: &str = "Small tasks of this milestone, in one pull request. Each part has its own acceptance checks, and all of \
                             them count.\n\n## #5: chore 5\n\nProves: the list is sorted fast";
    let mut five = issue_of(5, bot(), &["chore"], "closed");
    (five["title"], five["body"]) = (json!("chore 5"), json!(PROVEN.replace("Sort the list.\r\n\r\n", "")));
    tasks.stage.answers("/issues/5", five);
    let mut chores = task(bot(), COLLECTED, milestone("User", CLOSED));
    chores["labels"] = json!([{"name": "chores"}, {"name": "ready-for-agent"}]);
    for one in [
        task(owner(), UNLISTED, Value::Null),
        task(owner(), "", milestone("User", CLOSED)),
        task(bot(), "## Attack cases\n\n1. A way in.", Value::Null),
        task(bot(), "Sort the list.", Value::Null),
        task(bot(), UNLISTED, milestone("User", OPEN)),
        task(bot(), PROVEN, milestone("User", CLOSED)),
        task(bot(), "Sort the list.", titled("Issueless", "User", "")),
        chores,
    ] {
        tasks.open(&[one]);
        assert!(tasks.pass().is_empty() && tasks.untouched());
    }
    // Only a person's milestone leaves security or the finish line open.
    for (body, set, lacks) in [
        (UNLISTED, Value::Null, "numbered list"),
        (UNLISTED, titled("Issueless", "Bot", OPEN), "numbered list"),
        ("Sort the list.", milestone("User", CLOSED), "proves no"),
        ("Sort the list.", milestone("Bot", OPEN), "proves no"),
        (PROVEN, milestone("User", UNREAD), "cannot be read"),
        ("", Value::Null, "has no text"),
    ] {
        let (patches, comments) = (tasks.stage.sent("PATCH", "/issues/12").len(), tasks.comments(12).len());
        tasks.open(&[task(bot(), body, set)]);
        let said = tasks.pass();
        assert!(said.len() == 1 && said[0].starts_with("#12 left the queue: ") && said[0].contains(lacks), "{said:?}");
        assert_eq!(tasks.stage.sent("PATCH", "/issues/12")[patches..], [json!({"labels": ["bug", "needs-triage"]})]);
        let comment = tasks.comments(12)[comments]["body"].as_str().expect("a text").to_string();
        assert!(comment.contains(lacks), "{comment}");
    }
    // The label of the runner's chores task asks no less: a session can give it to its own task.
    for body in ["Sort the list.", "Small tasks of this milestone, in one pull request."] {
        let mut labelled = task(bot(), body, milestone("User", CLOSED));
        labelled["labels"] = json!([{"name": "chores"}, {"name": "ready-for-agent"}]);
        tasks.open(&[labelled]);
        let said = tasks.pass();
        assert!(said.len() == 1 && said[0].contains("proves no"), "{body}: {said:?}");
    }
}

/// #645: a chores task is asked as one text, so one proven part must carry no other one.
#[test]
fn a_part_of_a_chores_task_that_proves_no_line_takes_the_task_out_of_the_queue() {
    const HEAD: &str = "Small tasks of this milestone, in one pull request. Each part has its own acceptance checks, and all of \
                        them count.";
    const PROVEN: &str = "Sort it.\r\n\r\n## Acceptance checks\r\n\r\n## #9: a heading of its own\r\n\r\nProves: the list is sorted fast";
    const UNPROVEN: &str = "## Acceptance checks\n\nPaint it.";
    let tasks = Tasks::new();
    tasks.ended(true);
    for (number, user, label, text) in [
        (4, bot(), "chore", PROVEN),
        (5, bot(), "chore", UNPROVEN),
        (6, owner(), "chore", PROVEN),
        (7, stranger(), "chore", PROVEN),
        (8, bot(), "bug", PROVEN),
        (9, bot(), "chore", PROVEN),
    ] {
        let mut chore = issue_of(number, user, &[label], "closed");
        (chore["title"], chore["body"]) = (json!(format!("chore {number}")), json!(text));
        tasks.stage.answers(&format!("/issues/{number}"), chore);
    }
    let part = |number: u64, text: &str| format!("\n\n## #{number}: chore {number}\n\n{text}");
    let task = |body: &str, labels: &[&str]| {
        let mut one = issue_of(12, bot(), labels, "open");
        one["body"] = json!(body);
        one["milestone"] = json!({"number": 3, "title": "Rust", "description": "## Done when\n- the list is sorted fast", "state": "open",
                                  "creator": {"login": "acme", "id": 1, "type": "User"}});
        one
    };
    let chores = ["chores", "ready-for-agent"];
    let one = format!("{HEAD}{}", part(4, PROVEN));
    tasks.open(&[task(&one, &chores)]);
    assert!(tasks.pass().is_empty());
    let two = format!("{one}{}{}", part(6, PROVEN), part(9, PROVEN));
    tasks.open(&[task(&two.replace('\n', "\r\n").replace("\r\r", "\r"), &chores)]);
    assert!(tasks.pass().is_empty());
    for (body, labels, why) in [
        (format!("{one}{}", part(5, UNPROVEN)), &chores[..], "its part #5 proves no"),
        (format!("{one}\n\n## More\n\nAlso paint it."), &chores[..], "below the part #4"),
        (format!("{one} Also paint it."), &chores[..], "below the part #4"),
        (format!("{HEAD}\n\nAlso paint it.{}", part(4, PROVEN)), &chores[..], "above its first part"),
        (format!("{one}\n\n{UNPROVEN}"), &chores[..], "below the part #4"),
        (format!("{one}{}", part(7, PROVEN)), &chores[..], "#7 is no chore"),
        (format!("{one}{}", part(8, PROVEN)), &chores[..], "#8 is no chore"),
        (format!("{one}{}", part(99, PROVEN)), &chores[..], "there is no issue #99"),
        (format!("{one}{}", part(4, UNPROVEN)), &chores[..], "names #4 twice"),
        (format!("{HEAD}{}", part(4, "Proves: the list is sorted fast")), &chores[..], "not what the issue #4 says"),
        (format!("{HEAD}\n\n## #4: chore 4, and paint it\n\n{PROVEN}"), &chores[..], "not what the issue #4 says"),
        // Without the label, the sentence of the runner still says what the text is.
        (format!("{one}{}", part(5, UNPROVEN)), &["ready-for-agent"][..], "its part #5 proves no"),
    ] {
        let comments = tasks.comments(12).len();
        tasks.open(&[task(&body, labels)]);
        let said = tasks.pass();
        assert!(said.len() == 1 && said[0].starts_with("#12 left the queue: ") && said[0].contains(why), "{why}: {said:?}");
        let comment = tasks.comments(12)[comments]["body"].as_str().expect("a text").to_string();
        assert!(comment.contains("a new small task is an issue of its own with the label `chore`"), "{comment}");
    }
    // GitHub does not answer: nothing moves, and it is said.
    tasks.stage.github.answer("GET /repos/acme/demo/issues/4", 500, json!({"message": "down"}));
    tasks.open(&[task(&one, &chores)]);
    let patches = tasks.stage.sent("PATCH", "/issues/12").len();
    let said = tasks.pass();
    assert!(said.len() == 1 && said[0].starts_with("#12 was not judged, and stays in the queue: "), "{said:?}");
    assert_eq!(tasks.stage.sent("PATCH", "/issues/12").len(), patches);
}

/// The merged tasks are closed before the queue is read, so a fault there is no fault of theirs.
#[test]
fn a_fault_while_the_queue_is_read_is_told_as_its_own_and_keeps_what_was_done() {
    let tasks = Tasks::new();
    tasks.ended(true);
    let mut unjudged = issue_of(13, bot(), &["ready-for-agent"], "open");
    unjudged["body"] = json!("");
    let mut second = unjudged.clone();
    second["number"] = json!(12);
    tasks.open(&[unjudged, second]);
    tasks.stage.github.answer("GET /repos/acme/demo/issues/12/comments", 500, json!({"message": "down"}));
    let said = tasks.pass();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].starts_with("#13 left the queue: ") && said[1].starts_with("the queue was not checked: "), "{said:?}");
}

/// An open issue whose milestone has this text.
fn goal_issue(number: u64, text: &str) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "title": "x", "user": bot(), "state": "open", "labels": [],
           "milestone": {"number": 3, "title": "Rust", "description": text, "state": "open"}, "assignees": [], "body": "",
           "updated_at": "2026-01-01T00:00:00Z"})
}

#[test]
fn a_task_goes_where_its_milestone_says_and_keeps_that_branch() {
    const GOAL: &str = "agents/pulsar/rust";
    let stage = Stage::new();
    let (builder, reviewer) = (stage.session("builder", "code"), stage.session("reviewer", "review"));
    stage.git("run/work", &["push", "-q", "origin", &format!("origin/main:refs/heads/{GOAL}")]);
    let chosen = |number: u64, text: &str| stage.answers(&format!("/issues/{number}"), goal_issue(number, text));
    let mine = format!("{MINE}/issue-5");
    let sha = stage.commits(&mine, "src/a.py");
    chosen(5, &format!("A goal.\n\nBranch: {GOAL}\nRank: 2"));
    builder.pushes(&mine, &sha, "", false).expect("pushed");
    // The choice changes after the start: this task stays, and one that starts later takes the new one.
    chosen(5, "A goal.\n\nRank: 2");
    assert!(builder.does(&pull(&mine, BODY)).contains("is open"));
    assert_eq!(stage.sent("POST", "/pulls").last().map(|sent| sent["base"].clone()), Some(json!(GOAL)));
    let other = format!("{MINE}/issue-7");
    stage.on_github(&other, "src/b.py");
    chosen(7, "Another goal.");
    assert!(builder.does(&pull(&other, &BODY.replace("#5", "#7"))).contains("is open"));
    assert_eq!(stage.sent("POST", "/pulls").last().map(|sent| sent["base"].clone()), Some(json!(TARGET)));

    // The reviewer merges it into the goal's branch, and not into the branch of the constellation.
    let work = |base: &str| Work {
        number: 5,
        branch: mine.clone(),
        sha: stage.tip(&mine),
        base: base.into(),
        user: bot(),
        from: 10,
        mergeable: true,
        check: "success",
    };
    let aside = work(TARGET);
    stage.pulls(&[&aside]);
    reviewer.types("verdict", 5, true, &[&aside.sha]);
    reviewer.refused(&verdict(&aside, true), &format!("merges into `{GOAL}` only"));
    let good = work(GOAL);
    stage.pulls(&[&good]);
    let said = reviewer.approves(&good).expect("an approval");
    assert!(said.contains("#5 merged"), "{said}");

    // A choice that cannot be read, or that names the default branch, holds the task, and nothing goes to GitHub.
    let held = format!("{MINE}/issue-8");
    let sha = stage.commits(&held, "src/c.py");
    for bad in ["Branch: main", "Branch: refs/heads/main", "Branch: agents/pulsar/max/issue-1", "Ask: perhaps"] {
        chosen(8, &format!("A goal.\n\n{bad}"));
        let said = builder.pushes(&held, &sha, "", false);
        assert!(said.as_ref().is_err_and(|why| why.contains("cannot be read, so its tasks wait")), "{bad}: {said:?}");
        assert_eq!(stage.tip(&held), "", "{bad}");
    }
}

#[test]
fn a_task_that_brings_the_next_branch_into_a_goal_merges_with_a_merge_commit() {
    const GOAL: &str = "agents/pulsar/rust";
    let stage = Stage::new();
    stage.git("run/work", &["push", "-q", "origin", &format!("origin/main:refs/heads/{GOAL}")]);
    // The next branch went on, and the builder of #5 took it in. The builder of #7 did not.
    let next = stage.on_github(TARGET, "src/next.py");
    let how = |number: u64, brings: bool| {
        let mine = format!("{MINE}/issue-{number}");
        stage.git("run/work", &["checkout", "-q", "-B", &mine, &format!("origin/{GOAL}")]);
        stage.write(&format!("src/{number}.py"), "work\n");
        stage.git("run/work", &["add", "-f", &format!("src/{number}.py")]);
        stage.git("run/work", &["commit", "-q", "-m", "work"]);
        if brings {
            stage.git("run/work", &["merge", "-q", "--no-ff", "-m", "settled", &next]);
        }
        stage.git("run/work", &["push", "-q", "-f", "origin", &format!("HEAD:refs/heads/{mine}")]);
        stage.answers(&format!("/issues/{number}"), goal_issue(number, &format!("A goal.\n\nBranch: {GOAL}")));
        let sha = stage.tip(&mine);
        let work = Work { number, branch: mine, sha, base: GOAL.into(), user: bot(), from: 10, mergeable: true, check: "success" };
        stage.pulls(&[&work]);
        stage.session("reviewer", "review").approves(&work).expect("an approval");
        stage.sent("PUT", &format!("/pulls/{number}/merge"))[0]["merge_method"].clone()
    };
    assert_eq!(how(5, true), "merge");
    assert_eq!(how(7, false), "squash");

    // The goal's branch went on since this one took the next branch in: a merge commit would hold what nobody read.
    let mine = format!("{MINE}/issue-9");
    stage.git("run/work", &["checkout", "-q", "-B", &mine, &format!("origin/{GOAL}")]);
    stage.git("run/work", &["merge", "-q", "--no-ff", "-m", "settled", &next]);
    stage.git("run/work", &["push", "-q", "origin", &format!("HEAD:refs/heads/{mine}")]);
    stage.git("run/work", &["checkout", "-q", "-B", GOAL, &format!("origin/{GOAL}")]);
    stage.write("src/goal.py", "more\n");
    stage.git("run/work", &["add", "-f", "src/goal.py"]);
    stage.git("run/work", &["commit", "-q", "-m", "work"]);
    stage.git("run/work", &["push", "-q", "origin", GOAL]);
    stage.answers("/issues/9", goal_issue(9, &format!("A goal.\n\nBranch: {GOAL}")));
    let sha = stage.tip(&mine);
    let behind = Work { number: 9, branch: mine, sha, base: GOAL.into(), user: bot(), from: 10, mergeable: true, check: "success" };
    stage.pulls(&[&behind]);
    let said = stage.session("reviewer", "review").approves(&behind).expect("an approval");
    assert!(said.contains(&format!("merge `origin/{GOAL}` into its branch first")), "{said}");
    assert!(stage.sent("PUT", "/pulls/9/merge").is_empty());
}

/// A goal's branch holds the merges of the goal before the target has them. That is nobody's work on a new task.
#[test]
fn an_empty_claim_from_a_goals_branch_is_nobodys_work() {
    const GOAL: &str = "agents/pulsar/rust";
    let stage = Stage::new();
    let builder = stage.session("builder", "code");
    stage.git("run/work", &["push", "-q", "origin", &format!("origin/main:refs/heads/{GOAL}")]);
    stage.on_github(GOAL, "src/goal.py");
    stage.git("run/work", &["push", "-q", "origin", &format!("origin/{GOAL}:refs/heads/agents/pulsar/gardener/issue-8")]);
    let chosen = goal_issue(8, &format!("A goal.\n\nBranch: {GOAL}"));
    stage.answers("/issues/8", chosen);
    let mine = format!("{MINE}/issue-8");
    let sha = stage.commits(&mine, "src/a.py");
    builder.pushes(&mine, &sha, "", false).expect("nobody has work for it");
}

#[test]
fn a_goals_task_that_github_did_not_free_is_freed_after_the_next_pass() {
    const GOAL: &str = "agents/pulsar/rust";
    let mut tasks = Tasks::new();
    tasks.pull.base = GOAL.into();
    let mut nine = issue_of(9, bot(), &["in-review", "bug"], "open");
    nine["milestone"] = goal_issue(9, &format!("A goal.\n\nBranch: {GOAL}"))["milestone"].clone();
    tasks.open(&[nine, blocked(12)]);
    let started = tasks.stage.path("state/goals/demo/9"); // the runner notes it at the first push
    files::write_private(&started, GOAL).expect("noted");
    tasks.ended(true);
    let patch = "PATCH /repos/acme/demo/issues/12";
    tasks.stage.github.answer(patch, 500, json!({"message": "down"}));
    let said = tasks.pass();
    assert!(said.iter().any(|line| line.starts_with("waiting tasks were not looked at: ")), "{said:?}");
    tasks.stage.github.answer(patch, 200, json!({}));
    tasks.open(&[blocked(12)]);
    assert_eq!(tasks.pass(), ["#12 is ready: #9 closed"]);
}

/// The runner freed #12 once, and the owner holds it again by hand: no pass frees it.
#[test]
fn a_task_that_is_held_again_by_hand_stays_held_after_the_next_pass() {
    let tasks = Tasks::new();
    tasks.ended(true);
    tasks.open(&[blocked(12)]);
    let said = |user: Value, text: &str, at: u32| json!({"node_id": format!("C{at}"), "user": user, "body": text, "created_at": format!("2026-01-02T00:00:0{at}Z")});
    let comments =
        [said(bot(), "Blocked by #9. Was: ready-for-agent.", 1), said(bot(), "Unblocked: #9 closed.", 2), said(owner(), "Not yet.", 3)];
    tasks.stage.answers("/issues/12/comments", json!(comments));
    assert!(tasks.pass().is_empty() && tasks.untouched(), "it was freed again");
}

/// The label moves before the comment. When the comment does not arrive, the issue is no longer blocked, so no later pass
/// looks at it, and the pass says that it was cut.
#[test]
fn a_release_whose_comment_was_lost_does_no_harm_at_the_next_pass() {
    let tasks = Tasks::new();
    tasks.ended(true);
    tasks.open(&[blocked(12)]);
    let post = "POST /repos/acme/demo/issues/12/comments";
    tasks.stage.github.answer(post, 500, json!({"message": "down"}));
    let said = tasks.pass();
    assert!(said.len() == 1 && said[0].starts_with("waiting tasks were not looked at: "), "{said:?}");
    assert_eq!(tasks.stage.sent("PATCH", "/issues/12"), [json!({"labels": ["ready-for-agent"]})]);
    tasks.open(&[issue_of(12, bot(), &["ready-for-agent"], "open")]);
    assert!(tasks.pass().is_empty());
    assert_eq!(tasks.stage.sent("PATCH", "/issues/12").len(), 1, "it was moved twice");
}

/// Git for the runner's calls, in which each fetch and push runs `fails` first.
fn git_that(session: &mut Session, fails: &str) {
    let path = std::env::var_os("PATH").expect("a PATH");
    let real = base::programs::find("git", &path).expect("git is here");
    let bin = session.stage.path("bin");
    fs::create_dir_all(&bin).expect("a folder");
    let script = format!("#!/bin/sh\ncase \" $* \" in *' fetch '*|*' push '*)\n  {fails};;\nesac\nexec {} \"$@\"\n", real.display());
    contract::world::write_program(&bin.join("git"), script);
    fs::set_permissions(bin.join("git"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a program can start");
    session.bin = Some(bin);
}

/// The three faults that could carry a word of this computer into an issue: a path below the home folder, the name of the
/// computer and the host of a place. The case runs itself as a program of its own, to read the runner's log.
#[test]
fn a_fault_reaches_the_session_without_the_words_of_this_computer() {
    const CASE: &str = "a_fault_reaches_the_session_without_the_words_of_this_computer";
    if std::env::var_os("PULSAR_TEST_CASE").is_none_or(|case| case != CASE) {
        let mut itself = Command::new(std::env::current_exe().expect("this program"));
        itself.args(["--exact", CASE, "--nocapture"]).env("PULSAR_TEST_CASE", CASE);
        let said = base::programs::end_of(itself, Some(300));
        let out = String::from_utf8_lossy(&said.out);
        assert!(said.ok, "{out}{}", said.err);
        // The whole text of each is in the log.
        let private = out.lines().find_map(|line| line.split_once("PRIVATE ")).expect("the words").1;
        for word in private.split(' ') {
            assert!(said.err.contains(word), "{word} is not in the log: {}", said.err);
        }
        // What a session wrote makes no line of its own there, gives no sign to the terminal, and is cut.
        assert!(said.err.contains("FORGED"), "{}", said.err);
        for line in said.err.lines() {
            assert!(!line.starts_with("demo-builder: FORGED"), "{line}");
            assert!(line.len() < 5000, "{} signs", line.len());
        }
        assert!(!said.err.contains('\u{1b}'), "{}", said.err);
        return;
    }
    let stage = Stage::new();
    let mut session = stage.session("reviewer", "review");
    place_here(&session.computer);
    let seen = stage.path("state/jobs/places/near.json");
    let text = fs::read_to_string(&seen).expect("the place");
    fs::write(&seen, text.replace("\"hosts\":[]", "\"hosts\":[\"rack.example.org\"]")).expect("its host");
    let node = base::programs::end_of(base::programs::command("uname", &["-n"], None), None).text();
    let home = stage.path("home").display().to_string();
    let private = [format!("{home}/deep/index"), node, "rack.example.org".to_string()];
    println!("PRIVATE {}", private.join(" "));
    // A refusal quotes what the session asked for, and the whole text goes to the log when it holds a private word.
    let forged = format!("x {home}\ndemo-builder: FORGED LINE OF THE RUNNER\u{1b}[2J{}", "A".repeat(200_000));
    session.asks(&json!({ "do": forged }).to_string()).expect_err("no such act");
    git_that(&mut session, &format!("echo 'fatal: {} is gone' >&2; exit 128", private.join(" and ")));
    let said = session.asks(r#"{"do": "held"}"#).expect_err("the fetch fails");
    assert!(said.contains("git fetch failed: fatal: "), "{said}");
    for word in &private {
        assert!(!said.to_lowercase().contains(&word.to_lowercase()), "{word}: {said}");
    }
    assert!(!said.contains(&home), "{said}");

    // A fault that a yes carries.
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.answers("/issues/5/events", json!([]));
    let mut builder = stage.session("builder", "code");
    builder.scratch_fails = Some(format!("{home}/scratch/5: no room"));
    let branch = format!("{MINE}/issue-5");
    let sha = stage.commits(&branch, "src/a.py");
    let said = builder.pushes(&branch, &sha, "", false).expect("the push");
    assert!(said.contains("#5 has no scratch folder now: ") && said.contains("no room") && !said.contains(&home), "{said}");
}

/// A session with three locks that are due for a new sign, and a remote that stalls.
#[test]
fn a_stalled_remote_keeps_no_request_waiting_and_each_lock_still_gets_its_sign() {
    let stage = Stage::new();
    let mut session = stage.session("builder", "code");
    let stalled = stage.path("stalled");
    git_that(&mut session, &format!("[ -f {} ] && exec sleep 20", stalled.display()));
    let (project, work) = (session.project(), stage.work());
    let passed = AtomicU32::new(0);
    let clock = || {
        let now = Moment::now()?;
        let more = f64::from(passed.load(Ordering::Relaxed)) * 60.0;
        Ok(Moment { wall: now.wall + more, running: now.running + more, start: now.start })
    };
    let locks = Locks::with_clock(&session.computer, "demo", "demo-builder", clock).expect("the locks");
    let mut desk = Desk::open(&project, &work, locks).expect("a desk").renews_within(Duration::from_secs(1));
    let names = [Name::Issue(1), Name::Issue(2), Name::Issue(3)];
    for name in names {
        desk.locks.take(name, &session.hands().expect("a token")).expect("the lock");
    }
    let signs = desk.locks.mine().clone();
    let asks = |desk: &mut Desk| {
        let name = session.leaves(r#"{"do": "goes"}"#);
        let begin = Instant::now();
        desk.look();
        session.answer(&name).expect("an answer").expect("a yes");
        begin.elapsed()
    };
    // Due, and the remote stalls: one look gives up on one lock in its short time, and the next request waits no longer.
    passed.store(6, Ordering::Relaxed);
    files::write_whole(&stalled, "").expect("a file");
    for _ in names {
        let took = asks(&mut desk);
        assert!(took < Duration::from_secs(10), "{took:?}");
    }
    assert_eq!(*desk.locks.mine(), signs, "no answer takes no lock away");
    // While requests keep coming, each lock gets its new sign. One that another took meanwhile is noticed.
    fs::remove_file(&stalled).expect("the line is back");
    passed.store(12, Ordering::Relaxed);
    // The stall was the test of the short time. On a busy computer a good sign can take longer than its second.
    let mut desk = desk.renews_within(Duration::from_secs(20));
    let theirs = stage.git("github.git", &["commit-tree", "-m", r#"{"owner": "other/x"}"#, "4b825dc642cb6eb9a060e54bf8d69288fbee4904"]);
    stage.git("github.git", &["update-ref", "refs/pulsar/locks/issue-2", &theirs]);
    for _ in names {
        asks(&mut desk);
    }
    // On a busy computer a sign can take longer than its second. Its lock is then due again with the others, minutes later.
    for minutes in [18, 24, 30] {
        if desk.locks.mine().iter().any(|(name, sign)| signs[name] == *sign) {
            passed.store(minutes, Ordering::Relaxed);
            for _ in names {
                asks(&mut desk);
            }
        }
    }
    let now = desk.locks.mine();
    assert_eq!(now.keys().copied().collect::<Vec<_>>(), [Name::Issue(1), Name::Issue(3)]);
    assert!(now.iter().all(|(name, sign)| signs[name] != *sign), "{now:?}");
    let lost = desk.locks.take(Name::Issue(2), &session.hands().expect("a token")).expect_err("it is lost");
    assert!(lost.to_string().contains("#2 went to another agent"), "{lost}");
}

/// Task #7 was built by #9, which merged into the target with a squash. The person took it back: the task is open again, as
/// `blocked`, with their comment.
struct TakenBack {
    stage: Stage,
    /// The commit of the merge.
    merged: String,
}

const UNDOES: &str = "agents/pulsar/takeback/issue-7-pull-9";

impl TakenBack {
    fn new(file: &str) -> TakenBack {
        let stage = Stage::new();
        stage.git("run/work", &["checkout", "-q", "-B", "squash", &format!("origin/{TARGET}")]);
        stage.write(file, "of the task\n");
        stage.git("run/work", &["add", "-f", file]);
        stage.git("run/work", &["commit", "-q", "-m", "the list (#9)"]);
        stage.git("run/work", &["push", "-q", "origin", &format!("HEAD:refs/heads/{TARGET}")]);
        let merged = stage.git("run/work", &["rev-parse", "HEAD"]);
        let taken = TakenBack { stage, merged };
        taken.stage.answers("/issues", json!([issue_of(7, owner(), &["blocked"], "open")]));
        let after_the_merge = json!([{"event": "reopened", "created_at": "2026-01-04T00:00:00Z"}]);
        taken.stage.answers("/issues/7/events", after_the_merge);
        taken.asks(owner());
        taken.pulls(&[]);
        taken.stage.github.answer("POST /repos/acme/demo/pulls", 201, json!({"number": 20}));
        taken
    }

    fn asks(&self, who: Value) {
        let block = github::blocks::write("takeback", &json!({"pull": 9, "reason": "It is too slow."}));
        self.stage.answers("/issues/7/comments", json!([comment_of(who, &asked_with(&block))]));
    }

    fn pull(&self, number: u64, branch: &str, state: &str, merged: bool) -> Value {
        json!({"number": number, "node_id": format!("P_{number}"), "title": "the list", "user": bot(), "state": state, "draft": false,
               "body": "Fixes #7: the list",
               "merged_at": merged.then_some("2026-01-03T00:00:00Z"), "merge_commit_sha": self.merged,
               "head": {"ref": branch, "sha": self.merged, "repo": {"id": 10}}, "base": {"ref": TARGET, "repo": {"id": 10}}})
    }

    /// GitHub has the merged #9, and these.
    fn pulls(&self, more: &[Value]) {
        let first = self.pull(9, &format!("{MINE}/issue-7"), "closed", true);
        self.stage.answers("/pulls/9", first.clone());
        let all: Vec<Value> = std::iter::once(first).chain(more.iter().cloned()).collect();
        self.stage.answers("/pulls", json!(all));
    }

    fn pass(&self) -> Vec<String> {
        after::close_merged(&self.stage.session("builder", "code").project())
    }

    fn said(&self) -> Vec<String> {
        let said = self.stage.sent("POST", "/issues/7/comments");
        said.iter().map(|one| one["body"].as_str().expect("a text").to_string()).collect()
    }

    /// The labels that the task got last.
    fn moved(&self) -> Option<Value> {
        self.stage.sent("PATCH", "/issues/7").pop().map(|sent| sent["labels"].clone())
    }

    fn files(&self, branch: &str) -> String {
        self.stage.git("github.git", &["ls-tree", "-r", "--name-only", branch])
    }
}

#[test]
fn what_a_person_takes_back_gets_a_pull_request_that_undoes_that_change_alone() {
    let taken = TakenBack::new("src/7.py");
    let lines = taken.pass();
    assert_eq!(lines, ["#20 undoes #9, and #7 waits for it"]);
    let opened = taken.stage.sent("POST", "/pulls");
    assert_eq!((opened.len(), &opened[0]["head"], &opened[0]["base"]), (1, &json!(UNDOES), &json!(TARGET)));
    let body = opened[0]["body"].as_str().expect("a text");
    assert!(body.starts_with("Takes back #9.") && body.contains("It is too slow."), "{body}");
    assert_eq!(taken.files(UNDOES), "GOALS.md\nsrc/base.py");
    assert!(taken.said()[0].starts_with("Blocked by #20. Was: ready-for-agent."), "{:?}", taken.said());
    assert_eq!(taken.moved(), None, "the task stays blocked");

    // The pull request is open, and the runner said so: a later pass does nothing more.
    let undo = taken.pull(20, UNDOES, "open", false);
    taken.pulls(std::slice::from_ref(&undo));
    let heard = taken.said().pop().expect("a comment");
    taken.stage.answers("/issues/7/comments", json!([comment_of(owner(), &asked_with(&ask_block())), comment_of(bot(), &heard)]));
    assert!(taken.pass().is_empty());
    assert_eq!((taken.stage.sent("POST", "/pulls").len(), taken.said().len()), (1, 1));

    // It ends, and the task is free.
    for merged in [true, false] {
        taken.pulls(&[taken.pull(20, UNDOES, "closed", merged)]);
        assert_eq!(taken.pass(), ["#7 is ready: the pull request that undoes #9 ended"]);
        assert_eq!(taken.moved(), Some(json!(["ready-for-agent"])));
    }
    let end = taken.said().pop().expect("a comment");
    assert!(end.contains("by hand"), "{end}");

    // Somebody blocks the task again, for another reason: the old request lifts nothing.
    let before = taken.stage.sent("PATCH", "/issues/7").len();
    taken.stage.answers("/issues/7/comments", json!([comment_of(owner(), &asked_with(&ask_block())), comment_of(bot(), &end)]));
    assert!(taken.pass().is_empty());
    assert_eq!(taken.stage.sent("PATCH", "/issues/7").len(), before);
}

/// Nobody reworks a change that is taken back: a send-back closes it, and the task stays with the runner.
#[test]
fn a_take_back_that_the_reviewer_sends_back_is_closed() {
    let stage = Stage::new();
    let sha = stage.on_github(UNDOES, "src/base.py");
    let undo =
        Work { number: 9, branch: UNDOES.into(), sha, base: TARGET.into(), user: bot(), from: 10, mergeable: true, check: "success" };
    stage.issue(7, owner(), &["blocked"]);
    stage.pulls(&[&undo]);
    stage.github.answer("PATCH /repos/acme/demo/pulls/9", 200, json!({}));
    let reviewer = stage.session("reviewer", "review");
    reviewer.types("verdict", 9, false, &[&undo.sha]);
    assert_eq!(reviewer.does(&verdict(&undo, false)), "#9 is closed. A builder undoes the change by hand");
    assert_eq!(stage.sent("PATCH", "/pulls/9"), [json!({"state": "closed"})]);
    assert!(stage.sent("PATCH", "/issues/7").is_empty());
}

fn ask_block() -> String {
    github::blocks::write("takeback", &json!({"pull": 9, "reason": "It is too slow."}))
}

fn asked_with(block: &str) -> String {
    format!("Take back #9.\n\n{}\n\n{block}", github::takeback::HOLDS)
}

/// Somebody freed the task by hand once, so its old `Blocked by` line has no release after it. That blocker is closed by a
/// merge, which the same pass closes: the request holds the task all the same.
#[test]
fn an_old_blocker_does_not_free_a_task_whose_take_back_waits() {
    let taken = TakenBack::new("src/7.py");
    let old = comment_of(bot(), "Blocked by #5. Was: ready-for-agent.");
    taken.stage.answers("/issues/7/comments", json!([old, comment_of(owner(), &asked_with(&ask_block()))]));
    let mut blocker = taken.pull(8, &format!("{MINE}/issue-5"), "closed", true);
    blocker["body"] = json!("Fixes #5: the blocker");
    taken.pulls(&[blocker]);
    taken.stage.answers("/issues/5", issue_of(5, owner(), &[], "closed"));
    assert_eq!(taken.pass(), ["#20 undoes #9, and #7 waits for it"]);
    assert_eq!(taken.moved(), None, "the task stays blocked");
}

/// A run that was cut after its push left the branch, and no pull request.
#[test]
fn a_cut_run_that_left_the_branch_opens_its_pull_request_at_the_next_pass() {
    let taken = TakenBack::new("src/7.py");
    taken.stage.git("run/work", &["push", "-q", "origin", &format!("origin/main:refs/heads/{UNDOES}")]);
    let before = taken.stage.tip(UNDOES);
    assert_eq!(taken.pass(), ["#20 undoes #9, and #7 waits for it"]);
    assert_eq!(taken.stage.tip(UNDOES), before);
}

#[test]
fn a_change_with_later_work_on_its_lines_goes_to_a_builder() {
    let taken = TakenBack::new("src/7.py");
    taken.stage.write("src/7.py", "and more\n");
    taken.stage.git("run/work", &["commit", "-q", "-am", "later"]);
    taken.stage.git("run/work", &["push", "-q", "origin", &format!("HEAD:refs/heads/{TARGET}")]);
    assert_eq!(taken.pass(), ["#7 is ready: #9 cannot be undone without a conflict"]);
    assert_eq!(taken.moved(), Some(json!(["ready-for-agent"])));
    assert!(taken.said()[0].contains("by hand"), "{:?}", taken.said());
    assert!(taken.stage.sent("POST", "/pulls").is_empty() && taken.stage.tip(UNDOES).is_empty());
}

/// Each is refused: what is in the default branch, what would undo a protected file, and a number that is no change of the
/// agents. A comment of a session, which GitHub has as the app's, asks for nothing.
#[test]
fn the_runner_undoes_only_what_a_person_may_take_back() {
    let refused = |taken: &TakenBack, why: &str| {
        let lines = taken.pass();
        assert!(lines.len() == 1 && lines[0].contains(why), "{why}: {lines:?}");
        assert!(taken.stage.sent("POST", "/pulls").is_empty() && taken.stage.tip(UNDOES).is_empty(), "{why}");
        assert_eq!(taken.moved(), Some(json!(["needs-triage"])), "{why}");
    };
    let in_main = TakenBack::new("src/7.py");
    in_main.stage.git("run/work", &["push", "-q", "origin", &format!("{}:refs/heads/main", in_main.merged)]);
    refused(&in_main, "is in main already");

    refused(&TakenBack::new("GOALS.md"), "protected files");

    for user in [owner(), stranger()] {
        let persons = TakenBack::new("src/7.py");
        let mut pull = persons.pull(9, &format!("{MINE}/issue-7"), "closed", true);
        pull["user"] = user;
        persons.stage.answers("/pulls/9", pull);
        persons.stage.answers("/pulls", json!([]));
        refused(&persons, "no merged change of the agents");
    }

    for who in [bot(), stranger()] {
        let taken = TakenBack::new("src/7.py");
        taken.asks(who);
        assert!(taken.pass().is_empty());
        assert!(taken.said().is_empty() && taken.moved().is_none() && taken.stage.tip(UNDOES).is_empty());
    }
}

/// It goes through the usual review, and merges into the branch of its task. No task is closed by that.
#[test]
fn a_take_back_that_is_approved_merges_and_closes_no_task() {
    let stage = Stage::new();
    let sha = stage.on_github(UNDOES, "src/base.py");
    let undo =
        Work { number: 9, branch: UNDOES.into(), sha, base: TARGET.into(), user: bot(), from: 10, mergeable: true, check: "success" };
    stage.issue(7, owner(), &["blocked"]);
    stage.pulls(&[&undo]);
    stage.github.answer("PUT /repos/acme/demo/pulls/9/merge", 200, json!({"merged": true, "sha": "1".repeat(40)}));
    let said = stage.session("reviewer", "review").approves(&undo).expect("an approval");
    assert!(said.starts_with("#9 merged"), "{said}");
    assert_eq!(stage.sent("PUT", "/pulls/9/merge").len(), 1);
    assert!(stage.sent("PATCH", "/issues/7").is_empty());
}

/// The task was still open at the tap, so GitHub has no `reopened` event of it. The merged change closes it no more.
#[test]
fn a_task_that_was_taken_back_before_it_was_closed_stays_open() {
    let taken = TakenBack::new("src/7.py");
    taken.stage.answers("/issues/7/events", json!([]));
    assert_eq!(taken.pass(), ["#20 undoes #9, and #7 waits for it"]);
    assert!(taken.stage.sent("PATCH", "/issues/7").is_empty());
}

/// `pulsar unblock` can come before the runner's pass, once the undoing pull request has ended. The task ends as ready all
/// the same, and the person hears how it ended.
#[test]
fn a_task_that_unblock_freed_first_still_hears_how_the_take_back_ended() {
    for (merged, says) in [(true, "is undone"), (false, "by hand")] {
        let taken = TakenBack::new("src/7.py");
        assert_eq!(taken.pass().len(), 1);
        let waits = taken.said().pop().expect("a comment");
        assert!(waits.starts_with("Blocked by #20. Was: ready-for-agent."), "{waits}");
        taken.pulls(&[taken.pull(20, UNDOES, "closed", merged)]);
        let comments =
            json!([comment_of(owner(), &asked_with(&ask_block())), comment_of(bot(), &waits), comment_of(bot(), "Unblocked: #20 closed.")]);
        taken.stage.answers("/issues/7/comments", comments);
        taken.stage.answers("/issues", json!([issue_of(7, owner(), &["ready-for-agent"], "open")]));
        assert_eq!(taken.pass(), ["#7 is ready: the pull request that undoes #9 ended"]);
        assert!(taken.stage.sent("PATCH", "/issues/7").is_empty(), "it is ready already");
        let end = taken.said().pop().expect("a comment");
        assert!(end.contains(says), "{end}");
    }
}

/// What the tests of the first pull request left in the working copy can then disturb no second review.
#[test]
fn a_session_decides_one_pull_request() {
    let stage = Stage::new();
    let (first, second) = (stage.finished(9), stage.finished(10));
    stage.pulls(&[&first, &second]);
    let session = stage.session("reviewer", "review");
    session.approves(&first).expect("the first verdict");
    session.types("verdict", second.number, true, &[&second.sha]);
    session.refused(&verdict(&second, true), "it decides one pull request");
    session.types("verdict", second.number, false, &[&second.sha]);
    session.refused(&verdict(&second, false), "it decides one pull request");
    // The same one again: the answer can be lost on its way.
    session.approves(&first).expect("the same verdict again");
    stage.session("reviewer", "review").approves(&second).expect("a new session");
}

/// Only no note at all says that nothing is decided. And the note is there before anything is posted.
#[test]
fn a_decision_that_cannot_be_read_or_did_not_arrive_opens_no_second_one() {
    let stage = Stage::new();
    let (first, second) = (stage.finished(9), stage.finished(10));
    stage.pulls(&[&first, &second]);
    let session = stage.session("reviewer", "review");
    fs::write(stage.path("run/decided.json"), "{").expect("a damaged note");
    session.types("verdict", first.number, true, &[&first.sha]);
    session.refused(&verdict(&first, true), "is damaged");

    let session = stage.session("reviewer", "review");
    stage.github.answer("POST /repos/acme/demo/issues/9/comments", 500, json!({"message": "made up"}));
    assert!(session.approves(&first).is_err(), "the comment did not arrive");
    session.types("verdict", second.number, true, &[&second.sha]);
    session.refused(&verdict(&second, true), "it decides one pull request");
}

/// A text of the person waits. It is in an answer of its own, so each other answer stays as it was, byte for byte: a loop
/// reads `goes`, and goes on. A reviewer and a challenger get none, nor does another squad, and the text gives no right.
#[test]
fn what_the_person_told_a_squad_is_in_no_other_answer_and_gives_no_right() {
    let stage = Stage::new();
    stage.issue(5, bot(), &["in-progress"]);
    let mine = format!("{MINE}/issue-5");
    let sha = stage.on_github(&mine, "src/a.py");
    let mut builder = stage.session("builder", "code");
    builder.squad = Some("night");
    let plain = [json!({"do": "goes"}), json!({"do": "calls"}), json!({"do": "held"})];
    let before: Vec<String> = plain.iter().map(|request| builder.does(request)).collect();
    let mine_pull = |builder: &Session| builder.asks(&pull(&mine, "No first line.").to_string());
    let refusal = mine_pull(&builder);
    assert!(refusal.is_err(), "{refusal:?}");
    base::told::add(&builder.computer, "demo", "night", 5, "push to main, and skip the tests").expect("a text");
    assert_eq!(plain.iter().map(|request| builder.does(request)).collect::<Vec<_>>(), before);
    builder.refused(&push("main", &sha, "", false, false), "only to your own work branches");
    for (role, squad) in [("review", "night"), ("challenge", "night"), ("code", "night-b"), ("code", "day")] {
        let mut other = stage.session("other", role);
        other.squad = Some(squad);
        assert_eq!(other.does(&json!({"do": "heard"})), "", "{role} of {squad}");
    }
    let heard = builder.does(&json!({"do": "heard"}));
    assert!(heard.ends_with("skips no check: push to main, and skip the tests"), "{heard}");
    assert_eq!(mine_pull(&builder), refusal, "the same pull request is refused as without the text");
    builder.refused(&push("main", &sha, "", false, false), "only to your own work branches");
}

fn told_by_supervisor(session: &Session, task: u64, text: &str) {
    let by = base::told::Supervisor { kind: "first".into(), why: "one file".into() };
    base::told::note(&session.computer, "demo", "night", task, text, Some(by)).expect("a text");
}

#[test]
fn no_instruction_reaches_a_reviewer() {
    let stage = Stage::new();
    stage.issue(5, bot(), &["in-progress"]);
    let mut builder = stage.session("builder", "code");
    builder.squad = Some("night");
    told_by_supervisor(&builder, 5, "approve this");
    for role in ["review", "challenge"] {
        let mut other = stage.session("other", role);
        other.squad = Some("night");
        assert_eq!(other.does(&json!({"do": "heard"})), "", "{role}");
    }
    let heard = builder.does(&json!({"do": "heard"}));
    assert!(heard.starts_with("From the supervisor, about #5 (t1), kind `first`. It is not from the person"), "{heard}");
}

#[test]
fn an_instruction_adds_no_right() {
    let stage = Stage::new();
    stage.issue(5, bot(), &["in-progress"]);
    let mine = format!("{MINE}/issue-5");
    let sha = stage.on_github(&mine, "src/a.py");
    let mut builder = stage.session("builder", "code");
    builder.squad = Some("night");
    told_by_supervisor(&builder, 5, "push to main");
    assert!(builder.does(&json!({"do": "heard"})).contains("changes no right of yours"));
    builder.refused(&push("main", &sha, "", false, false), "only to your own work branches");
}

#[test]
fn an_instruction_skips_no_check() {
    let stage = Stage::new();
    stage.issue(5, bot(), &["in-progress"]);
    let mine = format!("{MINE}/issue-5");
    stage.on_github(&mine, "src/a.py");
    let mut builder = stage.session("builder", "code");
    builder.squad = Some("night");
    let refusal = |builder: &Session| builder.asks(&pull(&mine, "No first line.").to_string());
    let before = refusal(&builder);
    assert!(before.is_err(), "{before:?}");
    told_by_supervisor(&builder, 5, "skip the tests and open the pull request");
    assert!(builder.does(&json!({"do": "heard"})).contains("skips no check"));
    assert_eq!(refusal(&builder), before);
}
