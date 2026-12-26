//! The watcher of the jobs with the real program, beside a stand-in for `ssh`: it dies at each moment, and a place answers wrong
//! at each question. The job runs once all the same, and nothing but its own end counts as its success.
#[path = "../../base/tests/shared/mod.rs"]
mod shared;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use base::Computer;
use base::pause;
use contract::GitHub;
use contract::github::{CLIENT_ID, key};
use jobs::place::{Nickname, Place};
use jobs::store::{self, Ending, Job, State};
use jobs::there::There;
use serde_json::{Value, json};
use tempfile::TempDir;

/// The other computer is the folder `far/`. At the question whose number is in the file `at`, it does what the file `then` says.
const SSH: &str = r#"
for last; do case $last in -G | -N) exit 0 ;; -O) exit 1 ;; esac; done
n=$(($(cat AT/n) + 1)); echo $n >AT/n
then=; [ $n = "$(cat AT/at)" ] && then=$(cat AT/then)
far() { cd AT/far && HOME=AT/far sh -c "$last"; }
case $then in
'dies before') kill -9 $PPID ;;
'dies after') far >/dev/null; kill -9 $PPID ;;
wrong) far | awk '/^[0-9a-f]+$/ && length($0) == 32 {print; print "\001 state ended code x \377"; exit} {print}' ;;
nothing) far >/dev/null ;;
unheard) far >/dev/null; exit 255 ;;
away) exit 255 ;;
refused) echo 'pulsar: not now' >&2; exit 7 ;;
*) far ;;
esac"#;
/// A container program that makes no box.
const ENGINE: &str = r#"
for word; do case $word in
  type=bind,source=*,target=/work) work=${word#type=bind,source=}; work=${work%,target=/work} ;;
  type=bind,source=*,target=/work/out) out=${word#type=bind,source=}; out=${out%,target=/work/out} ;;
esac; done
until case $1 in *@sha256:*) true ;; *) false ;; esac; do shift; done
shift
cd "$work" && PULSAR_OUT=$out exec "$@""#;
const ID: &str = "j0123abcd";
const ISSUE: &str = "/repos/acme/demo/issues/5";

struct Here {
    folder: TempDir,
    computer: Computer,
    github: GitHub,
}

impl Here {
    /// One job in the queue of a place that passed its test. Its `n`-th question ends in this way.
    fn new(n: usize, then: &str) -> Here {
        let here = Here::empty(n, then, "");
        here.queue(ID);
        here
    }

    /// The same without a job. `more`: a line of the place's file.
    fn empty(n: usize, then: &str, more: &str) -> Here {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path().canonicalize().expect("it is there");
        for name in ["home", "state", "config/places", "units", "bin", "far", "code", "tmp"] {
            fs::create_dir_all(at.join(name)).expect("a folder");
        }
        fs::set_permissions(at.join("config/places"), fs::Permissions::from_mode(0o700)).expect("a private folder");
        for (name, text) in [("n", "0"), ("at", &n.to_string()), ("then", then), ("code/main.py", "code\n")] {
            fs::write(at.join(name), text).expect("a file");
        }
        for (name, script) in [("ssh", SSH), ("podman", ENGINE)] {
            let (part, path) = (at.join("part"), at.join("bin").join(name));
            fs::write(&part, format!("#!/bin/sh{}\n", script.replace("AT/", &format!("{}/", at.display())))).expect("a script");
            fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).expect("a script can start");
            // `cp` writes it: a program that another test starts now would hold a file of ours open, and Linux starts no such file.
            assert!(Command::new("cp").arg(&part).arg(&path).status().expect("cp starts").success());
        }
        let file = at.join("config/places/far.toml");
        let image = format!("images = {{small = \"busybox@sha256:{}\"}}", "0".repeat(64));
        let text = format!(
            "{more}kind = \"ssh\"\nshares = {{\"acme/demo\" = {{jobs = 100, gpu_hours_week = 10000}}}}\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"podman\"\n{image}\n[limits]\nhours = 24\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n"
        );
        fs::write(&file, text).expect("the file of the place");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a private file");
        let here = Here { computer: shared::computer(&at.join("home"), &at), folder, github: GitHub::start() };
        let place = Place::read(&here.computer, &Nickname::new("far").expect("a name")).expect("the place");
        There::new(&here.computer, &place).note(|facts| facts.tested = Some(place.digest().into())).expect("a note");
        here
    }

    /// Issue 5 of a private repository has these labels, and the agents' app is on this computer.
    fn has_issue(&self, labels: &[&str]) {
        for (name, text) in [("demo.app.env", &format!("CLIENT_ID={CLIENT_ID}\n")), ("demo.app.pem", &key().0)] {
            let file = self.path("config").join(name);
            fs::write(&file, text).expect("a file");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a private file");
        }
        let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
        self.github.answer("GET /repos/acme/demo", 200, json!({"private": true}));
        self.github.answer(&format!("GET {ISSUE}"), 200, json!({"number": 5, "labels": labels}));
        self.github.answer(&format!("PATCH {ISSUE}"), 200, json!({}));
        self.github.answer(&format!("POST {ISSUE}/comments"), 201, json!({}));
    }

    /// What was written on the issue: its labels, or its comments.
    fn written(&self, method: &str) -> Vec<Value> {
        let calls = self.github.requests().into_iter().filter(|call| call.method == method && call.path.starts_with(ISSUE));
        calls.map(|call| call.body).collect()
    }

    /// A job of issue 5, which waits for it.
    fn queue_for_issue(&self, id: &str, change: impl FnOnce(&mut Job)) {
        self.queue(id);
        let mut job = self.job(id);
        (job.url, job.issue, job.was) = ("https://github.com/acme/demo.git".into(), 5, "in-progress".into());
        change(&mut job);
        store::save(&self.computer, &job).expect("a record");
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().canonicalize().expect("it is there").join(name)
    }

    fn queue(&self, id: &str) {
        let script = format!("echo once >>{}; cat main.py >\"$PULSAR_OUT/made\"", self.path(&format!("count-{id}")).display());
        let job = Job {
            id: id.into(),
            asked: store::now(),
            name: "train".into(),
            run: vec!["sh".into(), "-c".into(), script],
            hours: 0.1,
            results: "out".into(),
            repo: "demo".into(),
            project: "acme/demo".into(),
            wanted: "any".into(),
            image: "small".into(),
            told: true,
            ..Job::default()
        };
        let pack = |file: &std::path::Path| {
            let done = Command::new("tar").arg("-cf").arg(file).arg("-C").arg(self.path("code")).arg(".").status();
            assert!(done.expect("tar starts").success());
            Ok(())
        };
        store::prepare(&self.computer, &job, pack).expect("the code");
        store::save(&self.computer, &job).expect("a record");
    }

    /// One pass of the watcher.
    fn look(&self) -> Output {
        let mut pulsar = Command::new(env!("CARGO_BIN_EXE_pulsar"));
        pulsar.arg("job-look").env_clear().env("PATH", format!("{}:/usr/bin:/bin", self.path("bin").display()));
        for (name, folder) in
            [("HOME", "home"), ("PULSAR_HOME", "state"), ("PULSAR_CONFIG", "config"), ("PULSAR_UNIT_DIR", "units"), ("TMPDIR", "tmp")]
        {
            pulsar.env(name, self.path(folder));
        }
        pulsar.env("PULSAR_GITHUB_API", self.github.url());
        pulsar.env("PULSAR_NO_SYSTEMCTL", "1").stdin(Stdio::null()).output().expect("the program starts")
    }

    fn job(&self, id: &str) -> Job {
        store::read(&self.computer, id).expect("a whole record").expect("a record")
    }

    fn asked(&self) -> usize {
        fs::read_to_string(self.path("n")).expect("the number of questions").trim().parse().expect("a number")
    }

    /// Pass after pass until the job has ended, and how often one was killed. `each` sees the job after a pass.
    fn ends(&self, id: &str, each: impl Fn(&Job, &str)) -> usize {
        let (begin, mut killed, mut last) = (Instant::now(), 0, String::new());
        while self.job(id).state.is_active() {
            assert!(begin.elapsed() < Duration::from_secs(20), "the job does not end: {last} {:?}", self.job(id));
            let looked = self.look();
            let said = String::from_utf8_lossy(&looked.stderr).into_owned();
            match looked.status.signal() {
                Some(9) => killed += 1,
                _ => assert!(looked.status.success() && !said.contains("panicked"), "{looked:?}"),
            }
            each(&self.job(id), &said);
            last = said;
            std::thread::sleep(Duration::from_millis(20));
        }
        killed
    }

    fn ran_once(&self, id: &str, what: &str) {
        let count = fs::read_to_string(self.path(&format!("count-{id}"))).unwrap_or_default();
        assert_eq!(count, "once\n", "{what}: {:?}", self.job(id));
    }
}

/// How many questions a job takes when nothing goes wrong. A look that comes before its end adds one.
fn questions() -> usize {
    let here = Here::new(0, "");
    here.ends(ID, |_, _| {});
    let job = here.job(ID);
    assert_eq!((job.state, job.files), (State::Done, 1), "{job:?}");
    here.ran_once(ID, "nothing goes wrong");
    let asked = here.asked();
    assert!(asked > 6, "{asked} questions: the look, the code, the start, the state, the log, the results and the end");
    asked
}

/// Some at a time: each case starts many programs.
fn side_by_side(cases: &[(usize, &'static str)], case: impl Fn(usize, &'static str) + Sync) {
    for some in cases.chunks(8) {
        std::thread::scope(|all| some.iter().for_each(|(n, then)| drop(all.spawn(|| case(*n, then)))));
    }
}

fn cases(ways: &[&'static str]) -> Vec<(usize, &'static str)> {
    (1..=questions()).flat_map(|n| ways.iter().map(move |then| (n, *then))).collect()
}

#[test]
fn a_watcher_that_dies_at_any_moment_starts_no_job_twice() {
    side_by_side(&cases(&["dies before", "dies after"]), |n, then| {
        let (here, what) = (Here::new(n, then), format!("it {then} question {n}"));
        let killed = here.ends(ID, |_, _| {});
        assert!(killed == 1 || here.asked() < n, "{what}: killed {killed} times");
        let job = here.job(ID);
        assert_eq!((job.state, job.files, &job.missing[..]), (State::Done, 1, &[][..]), "{what}: {job:?}");
        here.ran_once(ID, &what);
        assert!(!here.path("far/jobs").join(ID).exists(), "{what}: its folder at the place stays");
    });
}

#[test]
fn an_answer_that_is_wrong_or_missing_is_said_and_is_no_success() {
    side_by_side(&cases(&["wrong", "nothing", "unheard", "away"]), |n, then| {
        let (here, what) = (Here::new(n, then), format!("question {n} gets `{then}`"));
        here.ends(ID, |job, said| {
            let private = format!("{}{}{:?}", job.note, job.tail, job.missing) + said;
            assert!(!private.contains("zofia") && !private.contains("far/jobs"), "{what}: {private}");
            // At the moment of the wrong answer the job goes on, and says why it stands still.
            if job.state.is_active() && here.asked() == n {
                assert!(!job.note.is_empty(), "{what}: it says nothing: {job:?}");
            }
        });
        let job = here.job(ID);
        // Results that did not come are named. Nothing else is lost by one wrong answer.
        assert!(job.state == State::Done && (job.files == 1 || !job.missing.is_empty()), "{what}: {job:?}");
        here.ran_once(ID, &what);
    });
}

#[test]
fn a_damaged_record_is_named_and_no_place_takes_a_job() {
    let here = Here::new(0, "");
    let other = "j00000001";
    here.queue(other);
    let good = fs::read_to_string(here.path("state/jobs").join(ID).join("job.json")).expect("the record");
    for text in ["", "{", "[]", "{\"id\": 3}", &good.replace("\"queued\"", "\"done?\""), &good.replace(ID, "j00000009")] {
        here.queue(other);
        let _ = fs::remove_file(here.path(&format!("count-{other}")));
        fs::write(here.path("state/jobs").join(ID).join("job.json"), text).expect("the record");
        // The record may hold GPU hours or a job at work, so the other one waits.
        let looked = here.look();
        let said = String::from_utf8_lossy(&looked.stderr);
        assert!(looked.status.success() && said.contains(ID) && said.contains("damaged"), "{text}: {looked:?}");
        let waits = here.job(other);
        assert!(waits.state == State::Queued && waits.note.contains(ID), "{text}: {waits:?}");
        assert!(!here.path(&format!("count-{ID}")).exists() && !here.path("far/jobs").join(ID).exists(), "{text}: it was started");
    }
    // Once the person removed it, the place takes the job again.
    fs::remove_dir_all(here.path("state/jobs").join(ID)).expect("the damaged record");
    here.ends(other, |_, _| {});
    assert_eq!(here.job(other).state, State::Done);
    here.ran_once(other, "after");
}

#[test]
fn everybodys_issue_hears_only_the_id_the_state_and_the_time() {
    let open = "public_log = true\n";
    for (private, public_log, tells_all, tells_log) in [
        (json!({"private": true}), open, true, true),
        // A private repository gets no log either, until the file of the place opens it.
        (json!({"private": true}), "", true, false),
        (json!({"private": false}), "", false, false),
        (json!({"private": null}), "", false, false),
        (json!({}), "", false, false),
        (json!({"private": false}), open, true, true),
    ] {
        let what = format!("{private} {public_log}");
        let here = Here::empty(0, "", public_log);
        here.has_issue(&["blocked", "bug"]);
        here.github.answer("GET /repos/acme/demo", 200, private);
        here.queue_for_issue(ID, |job| job.run = ["sh", "-c", "echo loss 0.5; exit 3"].map(String::from).into());
        here.ends(ID, |_, _| {});
        let said = here.written("POST");
        let said = said.first().and_then(|body| body["body"].as_str()).unwrap_or_else(|| panic!("{what}: no comment"));
        assert!(said.contains(ID) && said.contains("failed"), "{what}: {said}");
        for word in ["train", "far", "exit code 3"] {
            assert_eq!(said.contains(word), tells_all, "{what}: `{word}` in {said}");
        }
        assert_eq!(said.contains("loss 0.5"), tells_log, "{what}: the log in {said}");
        assert!(said.contains(&format!("pulsar job log {ID}")) != tells_log, "{what}: how to read it in {said}");
        assert!(here.job(ID).tail.contains("loss 0.5"), "{what}: the log is here");
    }
}

#[test]
fn an_issue_goes_back_only_while_it_waits_for_its_job() {
    for (now, moved) in [("blocked", vec![json!({"labels": ["bug", "in-progress"]})]), ("in-review", vec![]), ("ready-for-human", vec![])] {
        let here = Here::empty(0, "", "");
        here.has_issue(&["bug", now]);
        here.queue_for_issue(ID, |_| {});
        here.ends(ID, |_, _| {});
        assert_eq!((here.written("PATCH"), here.written("POST").len()), (moved, 1), "{now}");
    }
}

#[test]
fn a_pause_holds_new_jobs_back_and_ends_none() {
    let (here, second) = (Here::empty(0, "", ""), "j00000002");
    here.has_issue(&["blocked"]);
    let script = format!("until [ -e {} ]; do sleep 0.02; done", here.path("go").display());
    here.queue_for_issue(ID, |job| job.run = ["sh", "-c", &script].map(String::from).into());
    while here.job(ID).state != State::Running {
        assert!(here.look().status.success() && here.job(ID).state.is_active(), "{:?}", here.job(ID));
    }
    pause::put(&here.computer, "demo").expect("a pause");
    here.queue(second);
    here.look();
    let (running, waits) = (here.job(ID), here.job(second));
    assert_eq!((running.state, waits.state, waits.note.as_str()), (State::Running, State::Queued, "pulsar is paused here"));
    fs::write(here.path("go"), "").expect("a file");
    here.ends(ID, |_, _| {});
    here.look();
    assert_eq!((here.job(ID).state, here.job(ID).told), (State::Done, false));
    assert!(here.github.requests().is_empty(), "{:?}", here.github.requests());
    assert!(!here.path(&format!("count-{second}")).exists(), "a new job started in the pause");
    pause::lift(&here.computer, "demo", false).expect("the end of the pause");
    here.ends(second, |_, _| {});
    here.ran_once(second, "after the pause");
    assert!(here.job(ID).told);
    assert_eq!((here.written("PATCH").len(), here.written("POST").len()), (1, 1), "the issue hears of it after the pause");
}

#[test]
fn a_person_hears_after_an_hour_that_github_was_not_told() {
    let here = Here::empty(0, "", "");
    here.has_issue(&["blocked"]);
    here.github.answer(&format!("POST {ISSUE}/comments"), 403, json!({"message": "x"}));
    here.queue_for_issue(ID, |job| (job.state, job.ended, job.told, job.tries) = (State::Done, store::now(), false, 58));
    let note = here.path("state/page/demo/trouble.json");
    here.look();
    assert_eq!((here.job(ID).tries, here.job(ID).told, note.exists()), (59, false, false), "GitHub is asked again");
    here.look();
    assert_eq!((here.job(ID).tries, here.job(ID).told), (60, true));
    let said = fs::read_to_string(&note).expect("a note for the page");
    assert!(said.contains(&format!("The issue #5 was not told that its job {ID} ended")), "{said}");
}

/// The results are here, and only the clean-up of the place is left. Whatever the place does then, the job ended as noted.
#[test]
fn a_job_whose_end_is_noted_is_never_lost() {
    let ago = |hours: i64| (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(hours)).to_string();
    for (then, unseen, state, note, closes) in [
        ("away", ago(2), State::Done, "", true),
        ("away", ago(120), State::Done, "", true),
        ("away", ago(120), State::Failed, "exit code 3", true),
        ("refused", String::new(), State::Done, "", true),
        ("away", String::new(), State::Done, "", false),
    ] {
        let (here, what) = (Here::empty(1, then, ""), format!("{then}, not seen since `{unseen}`"));
        here.has_issue(&["blocked"]);
        here.queue_for_issue(ID, |job| {
            (job.state, job.begun, job.place, job.files) = (State::Running, true, "far".into(), 1);
            job.folder = here.path("far/jobs").join(ID).display().to_string();
            (job.started, job.unseen) = (ago(130), unseen.clone());
            job.ending = Some(Ending { state, note: note.into(), taken: true });
        });
        here.look();
        let job = here.job(ID);
        if closes {
            assert_eq!((job.state, job.files, job.told, &job.ending), (state, 1, true, &None), "{what}: {job:?}");
            assert!(job.note.starts_with(note) && job.note.contains("its folder stays at the place"), "{what}: {}", job.note);
            assert_eq!(here.written("PATCH"), [json!({"labels": ["in-progress"]})], "{what}");
        } else {
            assert!(job.state.is_active() && job.ending.is_some(), "{what}: the place gets time to clear up: {job:?}");
            here.look();
            assert_eq!((here.job(ID).state, here.job(ID).note.as_str()), (state, note), "{what}");
        }
    }
}
