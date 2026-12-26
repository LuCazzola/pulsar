//! The end of a job by the runner: a place that did not end it at its time is told to, 5 minutes later. The place is this
//! computer, and the job a program that sleeps. The test moves the clock: it sets the start that is noted of the job.
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command};

use base::Computer;
use base::systemd::Systemd;
use jobs::store::{self, Job, State};
use jobs::watcher;

const PLACE: &str = "kind = \"here\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\n[box]\nkind = \"bwrap\"\n[limits]\nhours = 5\njobs = 100\ngpus = 8\ngpu_hours_week = 10000\ndisk_gb = 1\n";

/// A job that runs at the place: what the far program looks at, and a program in the place of its box.
struct Runs {
    program: Child,
    /// Held while the job lives, as the launcher does.
    _alive: File,
}

fn job(computer: &Computer, at: &Path, id: &str, started: String) -> Runs {
    let folder = at.join(id);
    fs::create_dir_all(folder.join("started")).expect("a folder");
    let alive = File::create(folder.join("alive")).expect("a file");
    alive.lock().expect("a lock");
    let program = Command::new("sleep").arg("60").spawn().expect("sleep starts");
    fs::write(folder.join("pid"), program.id().to_string()).expect("a file");
    let job = Job {
        id: id.into(),
        repo: "demo".into(),
        place: "near".into(),
        folder: folder.display().to_string(),
        state: State::Running,
        hours: 0.1,
        begun: true,
        told: true,
        asked: store::now(),
        started,
        ..Job::default()
    };
    fs::create_dir_all(job.folder(computer)).expect("its record");
    store::save(computer, &job).expect("it is noted");
    Runs { program, _alive: alive }
}

#[test]
fn a_job_that_its_place_did_not_end_is_ended_by_the_runner() {
    let folder = tempfile::tempdir().expect("a folder");
    let at = folder.path().canonicalize().expect("it is there");
    for name in ["config/places", "state", "far"] {
        fs::create_dir_all(at.join(name)).expect("a folder");
    }
    fs::set_permissions(at.join("config/places"), fs::Permissions::from_mode(0o700)).expect("a private folder");
    fs::write(at.join("config/places/near.toml"), PLACE).expect("a file");
    fs::set_permissions(at.join("config/places/near.toml"), fs::Permissions::from_mode(0o600)).expect("a private file");
    let timer = Systemd { units: at.join("units"), live: false };
    let computer = Computer::at(&at.join("home"), at.join("state"), at.join("config"), timer, Vec::new());

    let mut late = job(&computer, &at.join("far"), "j0000000a", "2026-01-01T00:00:00+00:00".into());
    let mut in_time = job(&computer, &at.join("far"), "j0000000b", store::now());
    watcher::watch(&computer).expect("one pass");

    let ended = late.program.wait().expect("it ends");
    assert!(!ended.success(), "it was told to stop, and did not sleep to its end");
    assert!(in_time.program.try_wait().expect("it is looked at").is_none(), "a job within its time was stopped");
    let note = |id: &str| store::read(&computer, id).expect("a record").expect("the job").note;
    assert_eq!((note("j0000000a").as_str(), note("j0000000b").as_str()), ("is being stopped", ""));
    in_time.program.kill().expect("it goes");
    in_time.program.wait().expect("it ends");
}
