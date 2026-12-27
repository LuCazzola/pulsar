//! What a session gets when it asks for a job, and what it is refused. The place is this computer, GitHub is the stand-in of the
//! outside suite, and no job runs.
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Command;

use base::repository::Clone;
use base::systemd::Systemd;
use base::{Computer, Result, fail};
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use github::Runner;
use github::api::Api;
use github::app::App;
use jobs::asked::{self, Act, Asker, Queued, Wanted};
use jobs::place::{Nickname, Place};
use jobs::store::{self, Job, State};
use serde_json::{Value, json};
use tempfile::TempDir;

const URL: &str = "https://github.com/acme/demo.git";
const ISSUE: &str = "/repos/acme/demo/issues/5";
const OWN: &str = "agents/pulsar/builder/";
const PLACE: &str = "kind = \"here\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\nabout = \"near secretword\"\n[private]\nhide = [\"secretword\"]\n\
                     [box]\nkind = \"bwrap\"\n[limits]\nhours = 5\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n";

/// Set in a test that runs again in a process of its own.
const CHILD: &str = "PULSAR_TEST_CHILD";

/// The file of a place, and what this computer noted when its box passed the test.
fn connect(computer: &Computer, name: &str, text: &str) {
    let file = computer.config.join(format!("places/{name}.toml"));
    fs::write(&file, text).expect("a file");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a private file");
    let place = Place::read(computer, &Nickname::new(name).expect("a name")).expect("the place");
    let has = ["bwrap", "flock", "setsid", "tar", "timeout", "du", "sha256sum", "sbatch", "squeue", "scancel"];
    let seen = json!({"at": store::now(), "home": "/home/zofia", "real": ["/home/zofia", "/srv/jobs"], "user": "zofia", "uid": 1001, "gid": 1001,
                      "free_kb": 900, "has": has, "hosts": [], "gpus": [], "tested": place.digest()});
    fs::create_dir_all(computer.state.join("jobs/places")).expect("a folder");
    fs::write(computer.state.join(format!("jobs/places/{name}.json")), seen.to_string()).expect("what is known of the place");
}

struct Session {
    folder: TempDir,
    computer: Computer,
    github: GitHub,
    clone: Clone,
    /// The pushed commit of the session.
    sha: String,
}

impl Session {
    fn new() -> Session {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path().canonicalize().expect("it is there");
        for name in ["config/places", "state", "answers", "clone"] {
            fs::create_dir_all(at.join(name)).expect("a folder");
        }
        fs::set_permissions(at.join("config/places"), fs::Permissions::from_mode(0o700)).expect("a private folder");
        for (name, text) in [("demo.app.env", &format!("CLIENT_ID={CLIENT_ID}\n")), ("demo.app.pem", &key().0)] {
            let file = at.join("config").join(name);
            fs::write(&file, text).expect("a file");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a private file");
        }
        let timer = Systemd { units: at.join("units"), live: false };
        let computer = Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new());
        connect(&computer, "near", PLACE);
        let clone = Clone { repo: "demo".into(), folder: at.join("clone"), default: "main".into() };
        let mut session = Session { folder, computer, github: GitHub::start(), clone, sha: String::new() };
        session.git(&["init", "-q", "-b", "main"]);
        fs::write(at.join("clone/main.py"), "the code\n").expect("a file");
        session.sha = session.commit("agents/pulsar/builder/issue-5");
        session.is_private(true);
        session.issue(&["in-progress", "bug"]);
        session
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("it is there").join(name)
    }

    fn git(&self, args: &[&str]) -> String {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=x", "-c", "user.email=x@example.com"]).args(args).current_dir(&self.clone.folder);
        let done = git.output().expect("git starts");
        assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).trim().to_string()
    }

    /// A commit of all files, which the runner knows as this branch of GitHub. "" is a commit that nobody pushed.
    fn commit(&self, branch: &str) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
        if !branch.is_empty() {
            self.git(&["update-ref", &format!("refs/remotes/origin/{branch}"), "HEAD"]);
        }
        self.git(&["rev-parse", "HEAD"])
    }

    fn is_private(&self, private: bool) {
        self.github.answer("GET /repos/acme/demo", 200, json!({"id": 10, "full_name": "acme/demo", "private": private}));
    }

    fn issue(&self, labels: &[&str]) {
        let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
        self.github.answer(&format!("GET {ISSUE}"), 200, json!({"number": 5, "labels": labels}));
        self.github.answer(&format!("PATCH {ISSUE}"), 200, json!({}));
        self.github.answer(&format!("POST {ISSUE}/comments"), 201, json!({}));
    }

    /// Bodies of what was written: the labels, and the comments.
    fn written(&self, method: &str) -> Vec<Value> {
        self.github
            .requests()
            .into_iter()
            .filter(|call| call.method == method && call.path.starts_with(ISSUE))
            .map(|call| call.body)
            .collect()
    }

    fn good(&self) -> Value {
        json!({"do": "job", "sha": self.sha, "name": "x", "run": ["true"], "hours": 1, "issue": 5})
    }

    fn with(&self, change: Value) -> Value {
        let mut request = self.good();
        change.as_object().expect("a table").iter().for_each(|(key, value)| request[key] = value.clone());
        request
    }

    fn asker(&self, writes: bool) -> Asker<'_> {
        Asker { computer: &self.computer, repo: "demo", url: URL, agent: "builder", writes, labels: BTreeMap::new(), branches: OWN }
    }

    fn start_as(&self, asker: &Asker, request: &Value, claim: impl FnOnce(u64) -> Result<()>) -> Result<Queued> {
        let github = Runner::new(&App::of(&self.computer, "demo")?, Api::at(&self.github.url()), URL)?;
        asked::start(asker, Wanted::read(request)?, &self.clone, &github, claim)
    }

    fn start(&self, request: &Value) -> Result<Queued> {
        self.start_as(&self.asker(true), request, |_| Ok(()))
    }

    fn look(&self, writes: bool, act: &str, id: &str) -> Result<String> {
        asked::look(&self.asker(writes), &Act::read(&json!({"do": "jobs", "act": act, "id": id}))?, &self.path("answers"))
    }

    fn nothing_was_done(&self) {
        let folders = fs::read_dir(self.path("state/jobs")).expect("the jobs").flatten();
        let left: Vec<_> = folders.map(|entry| entry.file_name()).filter(|name| name != "places").collect();
        assert!(left.is_empty(), "{left:?}");
        assert_eq!((self.written("PATCH"), self.written("POST")), (vec![], vec![]));
    }
}

#[test]
fn a_job_waits_with_the_files_of_its_commit_and_its_issue_waits_for_it() {
    let session = Session::new();
    fs::write(session.path("clone/secret"), "no part of the commit").expect("a file");
    let claimed = std::cell::Cell::new(0);
    let claim = |issue| {
        claimed.set(issue);
        Ok(())
    };
    let queued = session.start_as(&session.asker(true), &session.good(), claim).expect("a job");
    assert!(queued.text.contains(&queued.id) && queued.text.contains("#5"), "{}", queued.text);
    let job = store::read(&session.computer, &queued.id).expect("a record").expect("a job");
    assert_eq!((job.state, &job.sha, job.was.as_str(), claimed.get()), (State::Queued, &session.sha, "in-progress", 5));
    assert_eq!(
        (job.project.as_str(), job.agent.as_str(), job.wanted.as_str(), job.results.as_str()),
        ("acme/demo", "builder", "any", "out")
    );
    let listed = Command::new("tar").arg("-tf").arg(job.folder(&session.computer).join("code.tar")).output().expect("tar starts");
    assert_eq!(String::from_utf8_lossy(&listed.stdout), "main.py\n");
    assert_eq!(session.written("PATCH"), [json!({"labels": ["bug", "blocked"]})]);
    let said = session.written("POST")[0]["body"].as_str().expect("a comment").to_string();
    assert!(said.contains(&format!("Blocked by job {}.", queued.id)), "{said}");
    assert!(session.look(false, "list", "").expect("a list").contains(&queued.id));
    assert!(session.look(true, "stop", &queued.id).expect("a stop").contains("is being stopped"));
    assert_eq!(store::stopping(&session.computer, &job).as_deref(), Some("the builder stopped it"));
}

#[test]
fn a_short_job_leaves_the_issue_alone() {
    let session = Session::new();
    let queued = session.start(&session.with(json!({"short": true, "hours": 0.1}))).expect("a job");
    let job = store::read(&session.computer, &queued.id).expect("a record").expect("a job");
    assert!(job.waited_for && job.was.is_empty() && queued.text.ends_with("is in the queue"), "{}", queued.text);
    assert_eq!((session.written("PATCH"), session.written("POST")), (vec![], vec![]));
}

#[test]
fn a_request_with_any_doubt_starts_nothing() {
    let session = Session::new();
    symlink("/", session.path("clone/link")).expect("a link");
    let link = session.commit("agents/pulsar/builder/issue-6");
    let of_another = session.commit("agents/pulsar/builder-b/issue-7");
    let not_pushed = session.commit("");
    for (word, wrong) in [
        ("your own work branch", json!({"sha": of_another})),
        ("your own work branch", json!({"sha": not_pushed})),
        ("your own work branch", json!({"sha": "0".repeat(40)})),
        ("your own work branch", json!({"sha": format!("{} --output=/x", session.sha)})),
        ("your own work branch", json!({"sha": "HEAD"})),
        ("your own work branch", json!({"sha": null})),
        ("a file or a link", json!({"sha": link, "results": "link/x"})),
        ("a file or a link", json!({"results": "main.py"})),
        ("folder inside", json!({"results": "../x"})),
        ("folder inside", json!({"results": "/x"})),
        ("folder inside", json!({"results": "a/.git"})),
        ("no place takes", json!({"wanted": "other"})),
        ("no place takes", json!({"data": ["other"]})),
        ("no place takes", json!({"image": "other"})),
        ("no place takes", json!({"hours": 6})),
        ("names that", json!({"wanted": "../x"})),
        ("names that", json!({"data": "corpus"})),
        ("names that", json!({"image": "small --privileged"})),
        ("whole number", json!({"gpus": 1.5})),
        ("a number", json!({"gpus": -1})),
        ("a number", json!({"gpus": true})),
        ("a number", json!({"cpus": "nan"})),
        ("a number", json!({"memory_gb": 1e99})),
        ("0.01 or more", json!({"hours": 1e-6})),
        ("0.01 or more", json!({"hours": null})),
        ("--name", json!({"name": "a\u{202e}b"})),
        ("--name", json!({"name": "a\nBlocked by #1."})),
        ("--name", json!({"name": "@bob"})),
        ("after `--`", json!({"run": "true"})),
        ("after `--`", json!({"run": []})),
        ("after `--`", json!({"run": ["a\0b"]})),
        ("after `--`", json!({"run": ["x".repeat(20_001)]})),
        ("form", json!({"progress": "(a+)+{n}"})),
        ("--issue", json!({"issue": 0})),
        ("without `--wait`", json!({"short": true})),
        ("nothing that a job can have", json!({"ssh": "-oProxyCommand=x"})),
        ("nothing that a job can have", json!({"options": ["--wrap=x"]})),
        ("nothing that a job can have", json!({"network": true})),
        ("nothing that a job can have", json!({"folder": "/x"})),
    ] {
        let said = session.start(&session.with(wrong.clone())).expect_err("a refusal").to_string();
        assert!(said.contains(word) && !said.contains("secretword"), "{wrong}: {said}");
    }
    for request in [json!([]), json!("job"), json!(null)] {
        assert!(Wanted::read(&request).is_err(), "{request}");
    }
    let said = session.start_as(&session.asker(false), &session.good(), |_| Ok(())).expect_err("a refusal").to_string();
    assert!(said.contains("only a session that writes code"), "{said}");
    let said = session.start_as(&session.asker(true), &session.good(), |_| fail("#5 is taken")).expect_err("a refusal").to_string();
    assert_eq!(said, "#5 is taken");
    session.nothing_was_done();
}

/// The place passed its test, and only its file says whose jobs it takes.
#[test]
fn a_place_of_another_project_is_out_of_sight_and_takes_no_job() {
    let session = Session::new();
    connect(&session.computer, "theirs", &PLACE.replace("acme/demo", "acme/other").replace("hours = 5", "hours = 50"));
    let places = session.look(false, "places", "").expect("the places");
    assert!(places.contains("near: ") && !places.contains("theirs"), "{places}");
    // Only the place of the other project would let 6 hours in.
    for wanted in ["theirs", "any"] {
        let said = session.start(&session.with(json!({"hours": 6, "wanted": wanted}))).expect_err("a refusal").to_string();
        assert!(said.contains("no place takes") && !said.contains("theirs"), "{wanted}: {said}");
    }
    // A request that says it is of the other project, or that names a share, is still of this one and has none.
    let lies = json!({"wanted": "theirs", "project": "acme/other", "repo": "other", "url": "https://github.com/acme/other.git",
                      "share": {"jobs": 9, "gpu_hours_week": 9}, "shares": {"acme/demo": {"jobs": 9, "gpu_hours_week": 9}}});
    let said = session.start(&session.with(lies)).expect_err("a refusal").to_string();
    assert!(!said.contains("theirs: "), "{said}");
    session.nothing_was_done();
    connect(&session.computer, "theirs", &PLACE.replace("hours = 5", "hours = 50"));
    session.start(&session.with(json!({"hours": 6, "wanted": "theirs"}))).expect("a job, when its file names this project");
}

/// A cluster has a queue, and nobody knows how long a session would wait.
#[test]
fn a_session_waits_for_no_job_of_a_cluster() {
    let session = Session::new();
    let cluster = "kind = \"slurm\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 24\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n";
    connect(&session.computer, "cluster", cluster);
    let short = json!({"short": true, "hours": 0.1, "wanted": "cluster"});
    let said = session.start(&session.with(short)).expect_err("a refusal").to_string();
    assert!(said.contains("no place takes this job"), "{said}");
    session.nothing_was_done();
    session.start(&session.with(json!({"hours": 0.1, "wanted": "cluster"}))).expect("a job that nobody waits for");
}

#[test]
fn twenty_jobs_of_a_project_wait_and_no_more() {
    let session = Session::new();
    let waiting = |n: usize, repo: &str, place: &str| {
        let job = Job { id: format!("j{n:08}"), asked: store::now(), repo: repo.into(), place: place.into(), told: true, ..Job::default() };
        store::save(&session.computer, &job).expect("a record");
    };
    (0..19).for_each(|n| waiting(n, "demo", ""));
    waiting(19, "other", "");
    waiting(20, "demo", "near");
    session.start(&session.good()).expect("the twentieth");
    let said = session.start(&session.good()).expect_err("a refusal").to_string();
    assert!(said.contains("20 jobs of this project wait already"), "{said}");
}

/// The branch of an agent names the filter, and the person's own git knows it. So it would run here, outside each box.
#[test]
fn no_filter_of_the_person_runs_when_a_commit_is_packed() {
    if std::env::var_os(CHILD).is_none() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path().display();
        for file in ["global", "system"] {
            let text = format!("[filter \"{file}\"]\n\tsmudge = echo {file} >>{at}/ran; cat\n");
            fs::write(folder.path().join(file), text).expect("the settings");
        }
        let done = Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "no_filter_of_the_person_runs_when_a_commit_is_packed", "--nocapture"])
            .env(CHILD, folder.path())
            .envs([("GIT_CONFIG_GLOBAL", format!("{at}/global")), ("GIT_CONFIG_SYSTEM", format!("{at}/system"))])
            .envs([("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "filter.count.smudge")])
            .env("GIT_CONFIG_VALUE_0", format!("echo count >>{at}/ran; cat"))
            .env_remove("GIT_CONFIG_NOSYSTEM")
            .output()
            .expect("the test starts");
        assert!(done.status.success(), "{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
        return;
    }
    let ran = PathBuf::from(std::env::var_os(CHILD).expect("the folder")).join("ran");
    let mut session = Session::new();
    let names = ["global", "system", "count"];
    let lines: String = names.iter().map(|name| format!("{name}.py filter={name}\n")).collect();
    fs::write(session.path("clone/.gitattributes"), lines).expect("a file");
    names.iter().for_each(|name| fs::write(session.path(&format!("clone/{name}.py")), "code\n").expect("a file"));
    session.sha = session.commit("agents/pulsar/builder/issue-5");
    // The settings are live: without care, each filter runs.
    session.git(&["archive", "--format=tar", "--output=/dev/null", "HEAD"]);
    let mut live: Vec<String> = fs::read_to_string(&ran).expect("they ran").lines().map(str::to_string).collect();
    live.sort();
    assert_eq!(live, ["count", "global", "system"]);
    fs::remove_file(&ran).expect("it is there");
    session.start(&session.good()).expect("a job");
    assert!(!ran.exists(), "a filter ran: {:?}", fs::read_to_string(&ran));
}

#[test]
fn only_an_issue_in_work_waits_for_a_job() {
    let session = Session::new();
    for labels in [&[][..], &["in-review"], &["blocked"], &["ready-for-human"], &["in-progress", "ready-for-human"]] {
        session.issue(labels);
        let said = session.start(&session.good()).expect_err("a refusal").to_string();
        assert!(said.contains("a job starts from an issue in"), "{labels:?}: {said}");
    }
    session.nothing_was_done();
    // The label that this project names.
    session.issue(&["afk"]);
    let mut asker = session.asker(true);
    asker.labels.insert("ready-for-agent".into(), "afk".into());
    session.start_as(&asker, &session.good(), |_| Ok(())).expect("a job");
}

/// GitHub took the comment and not the labels: no job is there, and nobody waits for one.
#[test]
fn a_fault_of_github_leaves_no_job() {
    let session = Session::new();
    session.github.answer(&format!("PATCH {ISSUE}"), 500, json!({"message": "x"}));
    assert!(session.start(&session.good()).is_err());
    assert_eq!(store::every(&session.computer).len(), 0);
}

/// A job that ended, with one result, as the watcher leaves it.
fn ended(session: &Session, id: &str, repo: &str) -> Job {
    let job = Job {
        id: id.into(),
        asked: store::now(),
        name: "theirs".into(),
        repo: repo.into(),
        state: State::Done,
        files: 1,
        told: true,
        ..Job::default()
    };
    let results = job.folder(&session.computer).join("results/deep");
    fs::create_dir_all(&results).expect("a folder");
    fs::write(results.join("made"), "made\n").expect("a result");
    store::save(&session.computer, &job).expect("a record");
    job
}

#[test]
fn the_jobs_of_another_project_are_out_of_sight() {
    let session = Session::new();
    ended(&session, "j00000001", "other");
    assert_eq!(session.look(true, "list", "").expect("a list"), "no job yet");
    for act in ["show", "state", "log", "result", "stop"] {
        for id in ["j00000001", "j00000002", "../places", ""] {
            let said = session.look(true, act, id).expect_err("a refusal").to_string();
            assert!(said.contains("no such job"), "{act} {id}: {said}");
        }
    }
    assert!(session.look(true, "remove", "j00000001").is_err());
    let places = session.look(false, "places", "").expect("the places");
    assert!(places.contains("near: near [hidden]") && !places.contains("secretword"), "{places}");
}

#[test]
fn the_results_lie_beside_the_session_and_go_with_it() {
    let session = Session::new();
    let job = ended(&session, "j00000001", "demo");
    let (kept, given) = (job.folder(&session.computer).join("results/deep/made"), session.path("answers/job-j00000001/deep/made"));
    fs::create_dir_all(session.path("answers/job-j00000001.part/old")).expect("what a stop left");
    for _ in 0..2 {
        let said = session.look(false, "result", &job.id).expect("the results");
        assert!(said.contains("1 files are in") && said.contains("answers/job-j00000001"), "{said}");
    }
    assert_eq!(fs::metadata(&given).expect("a result").ino(), fs::metadata(&kept).expect("a result").ino(), "a copy takes room twice");
    assert!(!session.path("answers/job-j00000001/old").exists());
    fs::write(session.path("answers/other.json"), "{}").expect("an answer");
    asked::put_away(&session.path("answers")).expect("no fault");
    assert!(!session.path("answers/job-j00000001").exists() && session.path("answers/other.json").exists() && kept.exists());
    assert!(session.look(false, "stop", &job.id).is_err(), "a session that only looks stops none");
}

/// A loop writes into its notebook why its job waits, and reads what came of it. Both answers name no private word.
#[test]
fn a_job_says_why_it_waits_and_what_came_of_it() {
    let session = Session::new();
    let one = PLACE.replace("jobs = 100\ngpus", "jobs = 1\ngpus").replace("disk_gb = 1", "disk_gb = 0.0001");
    connect(&session.computer, "near", &one);
    let first = session.start(&session.good()).expect("a job");
    assert_eq!(first.waits, None);
    let mut busy = store::read(&session.computer, &first.id).expect("a record").expect("a job");
    (busy.state, busy.place) = (State::Running, "near".into());
    store::save(&session.computer, &busy).expect("a record");
    let second = session.start(&session.good()).expect("a job in the queue");
    assert_eq!(second.waits.as_deref(), Some("near runs 1 jobs, its limit"));
    let done = ended(&session, "j00000009", "demo");
    let results = done.folder(&session.computer).join("results/number");
    for (text, number) in [("0.5\n".to_string(), "0.5\n"), ("1".repeat(201), "")] {
        fs::write(&results, text).expect("a result");
        let said: Value = serde_json::from_str(&session.look(false, "facts", "j00000009").expect("the facts")).expect("JSON");
        assert_eq!((&said["state"], &said["number"]), (&json!("done"), &json!(number)));
    }
}

#[test]
fn a_session_finds_the_jobs_of_one_name_and_none_of_another_project() {
    let session = Session::new();
    let named = |name: &str| session.look(false, "named", name).expect("the ids");
    ended(&session, "j00000001", "demo");
    ended(&session, "j00000002", "other");
    assert_eq!(named("theirs"), r#"["j00000001"]"#);
    for name in ["their", "theirs ", "", "x"] {
        assert_eq!(named(name), "[]", "{name:?}");
    }
}

#[test]
fn a_damaged_record_is_no_answer_that_there_is_no_job_of_a_name() {
    let session = Session::new();
    ended(&session, "j00000001", "demo");
    let damaged = ended(&session, "j00000002", "other");
    fs::write(damaged.folder(&session.computer).join("job.json"), "{").expect("a half record");
    // A job that has the name is found all the same.
    assert_eq!(session.look(false, "named", "theirs").expect("the ids"), r#"["j00000001"]"#);
    let why = session.look(false, "named", "mine").expect_err("nobody knows").to_string();
    for words in ["j00000002", "damaged", "The person looks what runs there", "removes the folder jobs/j00000002"] {
        assert!(why.contains(words), "{words}: {why}");
    }
    assert!(!why.contains("other") && !why.contains(session.path("state").to_str().expect("a path")), "{why}");
}
