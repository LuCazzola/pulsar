//! The runner is killed just before and just after each step of one pass: each request to GitHub, each `git push`, each
//! call of `gh` and each file of the state. The next start runs to its end, and nothing is lost or done twice.
//!
//! The pass takes a lock, pushes a branch, merges an approved pull request, closes its issue, frees a task that waited
//! and writes its records. It finds its steps by itself, so a new step is tried too: `steps.c` names them.
//!
//! A part of the steps runs with `cargo test`. All of them: `PULSAR_KILL=all cargo test -p contract killed::`.
//! One alone: `PULSAR_KILL='before 1 request PUT /repos/acme/demo/pulls/11/merge' cargo test -p contract killed::`.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use contract::github::bot;
use contract::stage::{TARGET, config};
use contract::{Stage, World, world};
use serde_json::{Value, json};

const REPOSITORY: &str = "/repos/acme/demo";
/// The pull request that is approved and waits for its merge.
const PULL: u64 = 11;
/// How many steps `cargo test` tries, each on both sides, and how many of them are reads.
const PART: usize = 20;
const LOOKS: usize = 4;

/// What the session of the builder does, also a second time.
const WORK: &str = "git switch -q agents/pulsar/builder/issue-7 2>/dev/null || \
    git switch -q -c agents/pulsar/builder/issue-7 origin/agents/pulsar/main; \
    [ -e src/7.py ] || { mkdir -p src && echo x > src/7.py && git add src/7.py && git commit -qm seven; }; pulsar push";

/// The `git` and `gh` of a case that names a step. Only what the runner itself starts is one.
const WRAPPER: &str = r#"#!/bin/sh
case "$(tr '\0' ' ' < /proc/$PPID/cmdline)" in *" run demo-squad "*) ;; *) exec REAL "$@" ;; esac
# A push is named by what it pushes: its folder and its key differ from run to run.
what="NAME $*"
if [ NAME = git ]; then
    case " $* " in *' push '*) for last; do :; done; what="git push $last" ;; *) exec REAL "$@" ;; esac
fi
step=$(printf '%s' "$what" | sed -E 's/[0-9a-f]{40}/*/g' | tr '\n' ' ')
printf '%s\n' "$step" >> "$STEPS_LOG"
now() { [ "$STEPS_AT" = "$step" ] && [ "$STEPS_SIDE" = "$1" ] && [ "$(grep -cxF -e "$step" "$STEPS_LOG")" = "$STEPS_NTH" ]; }
if now before; then kill -s KILL $PPID; exit 1; fi
REAL "$@"
code=$?
if now after; then kill -s KILL $PPID; fi
exit $code
"#;

/// GitHub as far as this pass writes to it: it keeps what is written. All else is the stand-in of the case.
#[derive(Default)]
struct Hub {
    issues: BTreeMap<u64, Value>,
    comments: BTreeMap<u64, Vec<Value>>,
    pulls: BTreeMap<u64, Value>,
    statuses: BTreeMap<String, Vec<Value>>,
    /// The pull requests that were merged, once for each merge.
    merges: Vec<u64>,
    bare: PathBuf,
}

impl Hub {
    fn reply(&mut self, method: &str, path: &str, query: &str, body: &Value) -> Option<(u16, Value)> {
        let rest = path.strip_prefix(REPOSITORY)?;
        let parts: Vec<&str> = rest.trim_matches('/').split('/').collect();
        let wanted = query.split('&').find_map(|part| part.strip_prefix("state=")).unwrap_or("open");
        let listed = |all: &BTreeMap<u64, Value>| {
            let page = query.split('&').find_map(|part| part.strip_prefix("page="));
            let there = all.values().filter(|one| wanted == "all" || one["state"] == wanted);
            Value::Array(there.filter(|_| page.is_none_or(|page| page == "1")).cloned().collect())
        };
        let number = |text: &str| text.parse::<u64>().ok();
        let found = |one: Option<&Value>| one.map_or((404, json!({"message": "Not Found"})), |one| (200, one.clone()));
        Some(match (method, &parts[..]) {
            ("GET", ["issues"]) => (200, listed(&self.issues)),
            ("GET", ["issues", one]) => found(self.issues.get(&number(one)?)),
            ("PATCH", ["issues", one]) => {
                let issue = self.issues.get_mut(&number(one)?)?;
                for (key, value) in body.as_object()? {
                    issue[key] = match value.as_array() {
                        Some(names) if key == "labels" => names.iter().map(|name| json!({ "name": name })).collect(),
                        _ => value.clone(),
                    };
                }
                (200, issue.clone())
            }
            ("GET", ["issues", one, "comments"]) => (200, json!(self.comments.get(&number(one)?).cloned().unwrap_or_default())),
            ("POST", ["issues", one, "comments"]) => {
                let (issue, time) = (number(one)?, now());
                let all = self.comments.entry(issue).or_default();
                let comment = json!({"id": all.len() + 1, "node_id": format!("C_{issue}_{}", all.len()), "user": bot(),
                                     "body": body["body"], "created_at": time, "updated_at": time});
                all.push(comment.clone());
                (201, comment)
            }
            ("GET", ["issues", _, "events"]) => (200, json!([])),
            ("GET", ["pulls"]) => (200, listed(&self.pulls)),
            ("GET", ["pulls", one]) => found(self.pulls.get(&number(one)?)),
            ("POST", ["pulls"]) => {
                let next = 100 + self.pulls.len() as u64;
                let repo = json!({"id": 10, "full_name": "acme/demo"});
                let head = body["head"].as_str()?;
                let pull = json!({"number": next, "node_id": format!("P_{next}"), "title": body["title"], "body": body["body"],
                                  "user": bot(), "state": "open", "draft": false, "labels": [],
                                  "head": {"ref": head, "sha": self.git(&["rev-parse", head]), "repo": repo},
                                  "base": {"ref": body["base"], "repo": repo}});
                self.pulls.insert(next, pull.clone());
                (201, pull)
            }
            ("PUT", ["pulls", one, "merge"]) => return Some(self.merge(number(one)?, body)),
            ("GET", ["commits", sha, "pulls"]) => (200, self.pulls.values().filter(|pull| pull["head"]["sha"] == *sha).cloned().collect()),
            ("GET", ["commits", sha, "statuses"]) => (200, json!(self.statuses.get(*sha).cloned().unwrap_or_default())),
            ("GET", ["commits", sha, "status"]) => {
                (200, json!({"state": "pending", "statuses": self.statuses.get(*sha).cloned().unwrap_or_default()}))
            }
            ("GET", ["commits", _, "check-runs"]) => {
                (200, json!({"total_count": 1, "check_runs": [{"name": "tests", "status": "completed", "conclusion": "success"}]}))
            }
            _ => return None,
        })
    }

    fn merge(&mut self, number: u64, body: &Value) -> (u16, Value) {
        let Some(pull) = self.pulls.get(&number) else { return (404, json!({"message": "Not Found"})) };
        if pull["state"] != "open" || pull["head"]["sha"] != body["sha"] {
            return (405, json!({"message": "Pull Request is not mergeable"}));
        }
        let head = pull["head"]["sha"].as_str().expect("a commit").to_string();
        let target = format!("refs/heads/{TARGET}");
        let tree = format!("{head}^{{tree}}");
        let squash = self.git(&["commit-tree", &tree, "-p", &target, "-m", &format!("squash #{number}")]);
        self.git(&["update-ref", &target, &squash]);
        let pull = self.pulls.get_mut(&number).expect("it was there");
        (pull["state"], pull["merged_at"], pull["merge_commit_sha"]) = (json!("closed"), json!(now()), json!(squash));
        self.merges.push(number);
        (200, json!({"merged": true, "sha": squash}))
    }

    fn git(&self, args: &[&str]) -> String {
        let mut git = Command::new("git");
        for who in ["AUTHOR", "COMMITTER"] {
            git.env(format!("GIT_{who}_NAME"), "acme").env(format!("GIT_{who}_EMAIL"), "acme@example.com");
        }
        let done = git.arg("-C").arg(&self.bare).args(args).output().expect("git starts");
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    }
}

fn now() -> String {
    let said = Command::new("date").args(["-u", "+%Y-%m-%dT%H:%M:%SZ"]).output().expect("date starts");
    String::from_utf8_lossy(&said.stdout).trim().to_string()
}

/// A port of this computer that answers from `hub`, and hands all else to the server at `behind`.
fn front(hub: Arc<Mutex<Hub>>, behind: String) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port of this computer");
    let url = format!("http://{}", listener.local_addr().expect("its address"));
    // The thread ends with the test program: a case is over long before.
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (hub, behind) = (hub.clone(), behind.clone());
            std::thread::spawn(move || serve(stream, &hub, &behind));
        }
    });
    url
}

fn serve(stream: TcpStream, hub: &Mutex<Hub>, behind: &str) -> Option<()> {
    let mut reader = BufReader::new(stream);
    let (mut head, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None; // the program was killed
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok()?;
        }
        head += &line;
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let mut words = head.split_whitespace();
    let (method, target) = (words.next()?, words.next()?);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let sent = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let own = hub.lock().unwrap_or_else(|broken| broken.into_inner()).reply(method, path, query, &sent);
    let answer = match own {
        Some((status, answer)) => {
            let text = answer.to_string();
            format!(
                "HTTP/1.1 {status} x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                text.len()
            )
            .into_bytes()
        }
        None => {
            let mut there = TcpStream::connect(behind.strip_prefix("http://")?).ok()?;
            there.write_all(head.as_bytes()).and_then(|()| there.write_all(&body)).ok()?;
            let mut answer = Vec::new();
            there.read_to_end(&mut answer).ok()?;
            answer
        }
    };
    reader.into_inner().write_all(&answer).ok()
}

/// `steps.c` as a library, made once.
fn library() -> &'static Path {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(|| {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/killed/steps.c");
        let built = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("steps-{}.so", std::process::id()));
        let done = Command::new("cc")
            .args(["-shared", "-fPIC", "-O1", "-o"])
            .args([&built, &source])
            .args(["-ldl", "-lpthread"])
            .output()
            .expect("a C compiler, which Rust needs to link too");
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        built
    })
}

/// Where the runner is killed.
#[derive(Clone, Debug)]
struct Kill {
    side: &'static str,
    /// The time that the step comes, from 1.
    nth: usize,
    step: String,
}

#[derive(Clone, Copy)]
enum Before {
    Recorded,
    /// It said on the page that it runs, and has no record.
    Began,
    Nothing,
}

struct Case {
    stage: Stage,
    hub: Arc<Mutex<Hub>>,
}

impl Case {
    fn new() -> Case {
        let mut stage = Stage::new(world!(&config()));
        stage.world.constellation("squad", "agents = [\"builder\"]\n");
        stage.world.sync();
        let work = stage.commit("agents/pulsar/builder/issue-5", TARGET, "src/5.py", "x = 5\n");
        let mut hub = Hub { bare: stage.world.path("demo.git"), ..Hub::default() };
        for (number, label) in [(5, "in-review"), (6, "blocked"), (7, "ready-for-agent")] {
            let mut issue = stage.issue(number, bot(), &[label]);
            issue["node_id"] = json!(format!("I_{number}"));
            hub.issues.insert(number, issue);
        }
        let waits = json!({"id": 1, "node_id": "C_6_0", "user": bot(), "body": "Blocked by #5. Was: ready-for-agent.",
                           "created_at": "2026-12-22T01:00:00Z", "updated_at": "2026-12-22T01:00:00Z"});
        hub.comments.insert(6, vec![waits]);
        let repo = json!({"id": 10, "full_name": "acme/demo"});
        let pull = json!({"number": PULL, "node_id": "P_11", "title": "Five", "body": "Fixes #5: five", "user": bot(), "state": "open",
                          "draft": false, "labels": [], "mergeable": true, "changed_files": 1,
                          "head": {"ref": "agents/pulsar/builder/issue-5", "sha": work, "repo": repo},
                          "base": {"ref": TARGET, "repo": repo}});
        hub.pulls.insert(PULL, pull);
        let approval = json!({"state": "success", "context": "pulsar/review", "creator": bot(),
                              "description": format!("The reviewer approved #{PULL} into {TARGET}")});
        hub.statuses.insert(work, vec![approval]);
        let hub = Arc::new(Mutex::new(hub));

        let url = front(hub.clone(), stage.world.github.url());
        stage.world.write("github", &url);
        stage.world.set("PULSAR_GITHUB_API", &url);
        stage.world.plays("builder", json!([{"calls": [{"tool": "Bash", "input": {"command": WORK}}], "report": "Done.\nLeft: nothing."}]));
        for (name, real) in [("git", "bin/git"), ("gh", "bin/gh")] {
            let script = WRAPPER.replace("REAL", &stage.world.path(real).display().to_string()).replace("NAME", name);
            let at = stage.world.path("steps").join(name);
            fs::create_dir_all(stage.world.path("steps")).expect("a folder of the case");
            contract::world::write_program(&at, script);
            assert!(Command::new("chmod").arg("755").arg(&at).status().is_ok_and(|done| done.success()));
        }
        let path = format!("{}:{}:/usr/local/bin:/usr/bin:/bin", stage.world.path("steps").display(), stage.world.path("bin").display());
        stage.world.set("PATH", &path);
        let log = stage.world.path("log").display().to_string();
        stage.world.set("STEPS_LOG", &log);
        Case { stage, hub }
    }

    fn world(&mut self) -> &mut World {
        &mut self.stage.world
    }

    /// The first start, with the runner killed at `kill`. The answer is the steps that it named.
    fn first(&mut self, kill: Option<&Kill>) -> (Option<i32>, Vec<String>, String) {
        let library = library().display().to_string();
        self.world().set("LD_PRELOAD", &library);
        if let Some(kill) = kill {
            self.world().set("STEPS_AT", &kill.step);
            self.world().set("STEPS_SIDE", kill.side);
            self.world().set("STEPS_NTH", &kill.nth.to_string());
        }
        let ran = self.world().pulsar(&["run", "demo-squad"]);
        let steps = fs::read_to_string(self.world().path("log")).unwrap_or_default();
        self.world().set("LD_PRELOAD", "");
        self.world().set("STEPS_AT", "");
        self.world().set("STEPS_LOG", "/dev/null");
        (ran.code, steps.lines().map(str::to_string).collect(), ran.err)
    }

    /// What the run that was cut left of its own.
    fn left(&mut self) -> Before {
        let world = self.world();
        if !world.runs("demo-squad").is_empty() {
            Before::Recorded
        } else if world.path("state/active/demo-squad.json").is_file() {
            Before::Began
        } else {
            Before::Nothing
        }
    }

    /// All that must hold after the last start, or what does not.
    fn wrong(&mut self, before: Before, ran: &str) -> Vec<String> {
        let mut wrong = Vec::new();
        let mut hold = |holds: bool, what: String| {
            if !holds {
                wrong.push(what);
            }
        };
        let world = &self.stage.world;
        let bare = world.path("demo.git").display().to_string();
        let subjects = world.git(&["-C", &bare, "log", "--format=%s", TARGET], "");
        let squashes = subjects.lines().filter(|line| *line == format!("squash #{PULL}")).count();
        let hub = self.hub.lock().unwrap_or_else(|broken| broken.into_inner());
        hold(hub.merges == [PULL] && squashes == 1, format!("merged {:?}, {squashes} commits on the target", hub.merges));
        let labels = |number: u64| {
            let all = hub.issues[&number]["labels"].as_array().cloned().unwrap_or_default();
            all.iter().filter_map(|label| label["name"].as_str().map(str::to_string)).collect::<Vec<_>>()
        };
        hold(hub.issues[&5]["state"] == "closed", format!("#5 is not closed: {:?}", labels(5)));
        hold(labels(6) == ["ready-for-agent"], format!("the task that waited is not free: {:?}", labels(6)));
        for (number, all) in &hub.comments {
            let bodies: Vec<&str> = all.iter().filter_map(|one| one["body"].as_str()).collect();
            let once: BTreeSet<&&str> = bodies.iter().collect();
            hold(once.len() == bodies.len(), format!("a comment stands twice on #{number}: {bodies:?}"));
        }
        let pushed = !self.stage.tip("agents/pulsar/builder/issue-7").is_empty();
        let seven = labels(7);
        let taken_on = seven.iter().any(|label| ["ready-for-agent", "in-progress"].contains(&label.as_str()));
        hold(pushed && taken_on, format!("the pushed task is lost: pushed {pushed}, {seven:?}"));
        hold(self.stage.locks().is_empty(), format!("a lock stays: {:?}", self.stage.locks()));
        // The run is that of the constellation. A cut one that had begun has its record, or the next start writes one that
        // says it was cut. The next start has its own besides.
        let runs = world.runs("demo-squad");
        let cut_said = |run: &Value| run["summary"].as_str().is_some_and(|said| said.contains("ended in the middle"));
        let enough = match before {
            Before::Recorded => runs.len() >= 2,
            Before::Began => runs.len() >= 2 && runs.iter().any(cut_said),
            Before::Nothing => !runs.is_empty(),
        };
        hold(enough, format!("no record says that the run was cut: {runs:?}. {ran}"));
        for file in files(&world.path("state")) {
            // `result.json` is what the coding agent printed, and the working copy is its own.
            let of_the_agent = file.ends_with("result.json") || file.components().any(|part| part.as_os_str() == "work");
            if file.extension().is_some_and(|kind| kind == "json") && !of_the_agent {
                let text = fs::read_to_string(&file).unwrap_or_default();
                hold(serde_json::from_str::<Value>(&text).is_ok(), format!("{} is half written: {text:?}", file.display()));
            }
        }
        wrong
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let there = fs::read_dir(folder).into_iter().flatten().flatten();
    there
        .flat_map(|entry| if entry.file_type().is_ok_and(|kind| kind.is_dir()) { files(&entry.path()) } else { vec![entry.path()] })
        .collect()
}

/// One kill, the next start, and what does not hold then.
fn tried(kill: &Kill) -> Vec<String> {
    // Which reads a run makes can depend on its timing, so a step can stay away once. Three times is a fault.
    for _ in 0..3 {
        let mut case = Case::new();
        let (code, _, _) = case.first(Some(kill));
        if code.is_some() {
            continue;
        }
        let before = case.left();
        let ran = case.world().pulsar(&["run", "demo-squad"]);
        return case.wrong(before, &format!("{ran:?}"));
    }
    vec!["the runner was not killed: the step did not come".to_string()]
}

/// What a session does until the case lets it go, which a killed one never needs.
fn waits(world: &World) -> Value {
    json!({"tool": "Bash", "input": {"command": format!("until [ -e '{}' ]; do sleep 0.05; done", world.path("go").display())}})
}

fn run_folders(world: &World) -> Vec<PathBuf> {
    let there = fs::read_dir(world.path("state/runs/demo-builder")).into_iter().flatten().flatten();
    let mut all: Vec<PathBuf> = there.map(|entry| entry.path()).collect();
    all.sort();
    all
}

/// Start the builder by hand, and kill its runner once `session` sessions have begun and the last one noted its task.
fn killed_in_its_session(world: &World, sessions: usize) {
    let mut running = world.start(&["run", "demo-builder"]);
    running.until("the session and its task", || {
        let has_task = |run: &PathBuf| {
            let said = fs::read_to_string(run.join("guard.json")).unwrap_or_default();
            serde_json::from_str::<Value>(&said).is_ok_and(|note| note["tasks"] == json!(["7"]))
        };
        let noted = run_folders(world).iter().any(has_task);
        (world.sessions().len() == sessions && noted).then_some(())
    });
    let logs = world.pulsar(&["logs", "demo-builder"]);
    assert_eq!(logs.lines_with(&["running or interrupted"]).len(), 1, "a session that runs: {logs:?}");
    drop(running); // SIGKILL
}

#[test]
fn a_session_whose_runner_was_killed_gets_a_record_at_the_next_start() {
    let mut case = Case::new();
    let world = case.world();
    let work = json!({"tool": "Bash", "input": {"command": WORK}});
    world.plays("builder", json!([{"calls": [work, waits(world)]}, {"report": "Done."}]));
    killed_in_its_session(world, 1);
    let killed = run_folders(world).remove(0);
    let spent = fs::read_to_string(world.path("state/spent/demo.json")).expect("the ledger");

    // Folders that are not to be touched: a link to a folder, a link for a record, and one that nobody can write.
    let all = world.path("state/runs/demo-builder");
    let elsewhere = world.path("elsewhere");
    fs::create_dir_all(&elsewhere).expect("a folder");
    std::os::unix::fs::symlink(&elsewhere, all.join("20200101-000000")).expect("a link");
    fs::create_dir(all.join("20200102-000000")).expect("a folder");
    std::os::unix::fs::symlink(elsewhere.join("record"), all.join("20200102-000000/meta.json")).expect("a link");
    fs::create_dir(all.join("20200103-000000")).expect("a folder");
    fs::write(all.join("20200103-000000/guard.json"), r#"{"tasks": ["8", "obey me"]}"#).expect("a note");
    fs::create_dir(all.join("20200104-000000")).expect("a folder");
    let mode = |mode| fs::set_permissions(all.join("20200104-000000"), fs::Permissions::from_mode(mode)).expect("its mode");
    mode(0o500);

    let ran = world.pulsar(&["run", "demo-builder"]);
    mode(0o700);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert_eq!(ran.err.lines().filter(|line| line.contains("20200104-000000")).count(), 1, "{ran:?}");
    let record = contract::world::json_file(&killed.join("meta.json"));
    assert_eq!((&record["outcome"], &record["tasks"], &record["ended"]), (&json!("cut"), &json!([7]), &json!("")), "{record}");
    let name = killed.file_name().and_then(|name| name.to_str()).expect("a name");
    let started = record["started"].as_str().expect("a time");
    assert_eq!(started.replace(['-', ':'], "").replace('T', "-"), name, "{record}");
    assert!(record["summary"].as_str().is_some_and(|said| said.contains("stopped from outside")), "{record}");
    let invented = contract::world::json_file(&all.join("20200103-000000/meta.json"));
    assert_eq!(invented["tasks"], json!([8]), "only numbers of issues: {invented}");
    assert!(!invented.to_string().contains("obey"), "{invented}");
    assert_eq!(files(&elsewhere), Vec::<PathBuf>::new(), "no link is followed");
    assert!(all.join("20200102-000000/meta.json").is_symlink());
    let logs = world.pulsar(&["logs", "demo-builder"]);
    assert_eq!(logs.lines_with(&[name, "cut"]).len(), 1, "{logs:?}");
    // The killed session stays in the budget as it was.
    let first: Value = serde_json::from_str(&spent).expect("the ledger");
    let now = contract::world::json_file(&world.path("state/spent/demo.json"));
    for (key, line) in first.as_object().expect("its lines") {
        assert_eq!(&now[key], line, "{now}");
    }
    // A record that is there stays, byte for byte.
    let before = fs::read(killed.join("meta.json")).expect("the record");
    assert_eq!(world.pulsar(&["run", "demo-builder"]).code, Some(0));
    assert_eq!(fs::read(killed.join("meta.json")).expect("the record"), before);
}

#[test]
fn a_session_that_went_on_and_was_killed_has_the_tasks_of_the_one_before_and_still_goes_on() {
    let mut case = Case::new();
    let world = case.world();
    let work = json!({"tool": "Bash", "input": {"command": WORK}});
    world.plays("builder", json!([{"calls": [work], "error": true}, {"calls": [waits(world)]}, {"report": "Done."}]));
    world.pulsar(&["run", "demo-builder"]);
    killed_in_its_session(world, 2);
    let ran = world.pulsar(&["run", "demo-builder"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let records = world.runs("demo-builder");
    assert_eq!(records.len(), 3, "{records:?}");
    assert_eq!((&records[1]["outcome"], &records[1]["tasks"]), (&json!("cut"), &json!([7])), "{records:?}");
    assert_eq!((&records[2]["resumed"], world.sessions()[2]["resumed"].as_bool()), (&json!(true), Some(true)), "{records:?} {ran:?}");
}

/// The steps that `cargo test` tries: each push and each change on GitHub, so the merge, the close, the freed task and
/// the pushed branch. A spread of the other writes comes after, and a few reads: a kill around a read leaves what the
/// kill around the write before it left.
fn part(all: Vec<(usize, String)>) -> Vec<(usize, String)> {
    let changes = |step: &str| {
        let change = |method| step.starts_with(&format!("request {method} {REPOSITORY}/"));
        step.starts_with("git push ") || ["PUT", "PATCH", "POST", "DELETE"].into_iter().any(change)
    };
    let reads = |step: &str| step.starts_with("request GET ") || step.starts_with("gh ");
    let (mut part, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, step)| changes(step));
    let (looks, writes): (Vec<_>, Vec<_>) = others.into_iter().partition(|(_, step)| reads(step));
    let spread = |from: Vec<(usize, String)>, most: usize| {
        let every = from.len().div_ceil(most.max(1)).max(1);
        from.into_iter().step_by(every)
    };
    let left = PART.saturating_sub(part.len() + LOOKS);
    part.extend(spread(writes, left).chain(spread(looks, LOOKS)));
    for kind in [
        format!("request PUT {REPOSITORY}/pulls/{PULL}/merge"),
        format!("request PATCH {REPOSITORY}/issues/5"),
        format!("request PATCH {REPOSITORY}/issues/6"),
        format!("request POST {REPOSITORY}/issues/5/comments"),
        "git push ".to_string(),
        "file put ".to_string(),
    ] {
        assert!(part.iter().any(|(_, step)| step.starts_with(&kind)), "the part has no step `{kind}`: {part:#?}");
    }
    part
}

/// Covers: run
#[test]
fn a_runner_that_is_killed_at_any_step_loses_nothing_and_does_nothing_twice() {
    let asked = std::env::var("PULSAR_KILL").unwrap_or_default();
    let one = asked.split_once(' ').and_then(|(side, rest)| {
        let (nth, step) = rest.split_once(' ')?;
        let side = ["before", "after"].into_iter().find(|one| *one == side)?;
        Some(Kill { side, nth: nth.parse().ok()?, step: step.to_string() })
    });

    let mut whole = Case::new();
    let (code, steps, said) = whole.first(None);
    assert_eq!(code, Some(0), "{said}");
    let wrong = whole.wrong(Before::Nothing, &said);
    assert!(wrong.is_empty(), "with no kill: {wrong:#?}\n{steps:#?}\n{said}");
    for kind in ["request PUT ", "request PATCH ", "request POST ", "git push ", "file put "] {
        assert!(steps.iter().any(|step| step.starts_with(kind)), "no step `{kind}` was named: {steps:#?}");
    }
    let mut seen = BTreeMap::new();
    let all: Vec<(usize, String)> = steps
        .into_iter()
        .map(|step| {
            let nth: &mut usize = seen.entry(step.clone()).or_default();
            *nth += 1;
            (*nth, step)
        })
        .collect();
    let steps = match asked.as_str() {
        "all" => all,
        _ => part(all),
    };
    let kills: Vec<Kill> = match one {
        Some(one) => vec![one],
        None => steps.iter().flat_map(|(nth, step)| ["before", "after"].map(|side| Kill { side, nth: *nth, step: step.clone() })).collect(),
    };
    println!("{} kills", kills.len());
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let cores = std::thread::available_parallelism().map_or(4, |cores| cores.get()).min(8);
    std::thread::scope(|scope| {
        for _ in 0..cores {
            scope.spawn(|| {
                while let Some(kill) = kills.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let wrong = tried(kill);
                    if !wrong.is_empty() {
                        let again = format!("PULSAR_KILL='{} {} {}'", kill.side, kill.nth, kill.step);
                        failed.lock().expect("no thread failed in it").push((again, wrong));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().expect("no thread failed in it");
    assert!(failed.is_empty(), "{} of {} kills: {failed:#?}", failed.len(), kills.len());
}
