//! The watcher of the jobs with the real program, beside a stand-in for `ssh`: it dies at each moment, and a place answers wrong
//! at each question. The job runs once all the same, and nothing but its own end counts as its success.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use base::Computer;
use base::systemd::Systemd;
use jobs::place::{Nickname, Place};
use jobs::store::{self, Job, State};
use jobs::there::There;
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

struct Here {
    folder: TempDir,
    computer: Computer,
}

impl Here {
    /// One job in the queue of a place that passed its test. Its `n`-th question ends in this way.
    fn new(n: usize, then: &str) -> Here {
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
            "kind = \"ssh\"\nprojects = [\"acme/demo\"]\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"podman\"\n{image}\n"
        );
        fs::write(&file, text).expect("the file of the place");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a private file");
        let timer = Systemd { units: at.join("units"), live: false };
        let here = Here { computer: Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new()), folder };
        let place = Place::read(&here.computer, &Nickname::new("far").expect("a name")).expect("the place");
        There::new(&here.computer, &place).note(|facts| facts.tested = Some(place.digest().into())).expect("a note");
        here.queue(ID);
        here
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
fn a_damaged_record_is_named_and_holds_up_no_other_job() {
    let here = Here::new(0, "");
    let other = "j00000001";
    here.queue(other);
    let good = fs::read_to_string(here.path("state/jobs").join(ID).join("job.json")).expect("the record");
    for text in ["", "{", "[]", "{\"id\": 3}", &good.replace("\"queued\"", "\"done?\""), &good.replace(ID, "j00000009")] {
        here.queue(other);
        let _ = fs::remove_file(here.path(&format!("count-{other}")));
        fs::write(here.path("state/jobs").join(ID).join("job.json"), text).expect("the record");
        here.ends(other, |_, said| assert!(said.contains(ID) && said.contains("damaged"), "{text}: {said}"));
        assert_eq!(here.job(other).state, State::Done, "{text}");
        here.ran_once(other, text);
        assert!(!here.path(&format!("count-{ID}")).exists() && !here.path("far/jobs").join(ID).exists(), "{text}: it was started");
    }
}
