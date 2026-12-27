//! The jobs of this computer: one folder for each in the state of pulsar, with `job.json`, written whole. After its creation
//! only who holds [`lock`] writes that file. Who wants a job stopped leaves the file `stop` beside it.
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use base::text::{ascii_json, pattern, random};
use base::{Computer, Fault, Result, Table, files, routines};
use jiff::Timestamp;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The timer of the watcher, which does the work of each job.
const TIMER: &str = "jobs";
/// How long one pass of the watcher may take: it can bring large results.
const PASS_HOURS: u32 = 12;
/// How long the folder of a job that ended stays.
const KEEP_DAYS: f64 = 30.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Queued,
    Sending,
    Running,
    Done,
    Failed,
    Stopped,
    Lost,
}

impl State {
    /// Whether the job has not ended.
    pub fn is_active(self) -> bool {
        matches!(self, State::Queued | State::Sending | State::Running)
    }

    pub fn name(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Sending => "sending",
            State::Running => "running",
            State::Done => "done",
            State::Failed => "failed",
            State::Stopped => "stopped",
            State::Lost => "lost",
        }
    }
}

/// A GPU of a place, as it was at the last look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gpu {
    pub index: u32,
    pub uuid: String,
    pub minor: u32,
    pub gb: f64,
    pub used_gb: f64,
    pub name: String,
}

/// How a job ends whose log is here, while its folder at the place still has to go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ending {
    pub state: State,
    pub note: String,
    /// Whether its results are here too. Else they stay at the place.
    pub taken: bool,
}

/// A job as its file has it. Keys that this version does not know stay.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub asked: String,
    pub name: String,
    /// The command inside the box.
    pub run: Vec<String>,
    /// The estimate.
    pub hours: f64,
    /// The folder of the results, below that of the code.
    pub results: String,

    // What a job need not name.
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub issue: u64,
    #[serde(default)]
    pub agent: String,
    /// The commit whose files it runs on.
    #[serde(default)]
    pub sha: String,
    /// The label of each work state in its repository. With none, a state is its own label.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    /// The work state that its issue goes back to.
    #[serde(default)]
    pub was: String,
    /// The digest of the place that this job tests, "" for each other job.
    #[serde(default)]
    pub test: String,
    /// Whether the person at the terminal started it, for the real test of a place. It goes to the place it names, whatever
    /// projects that one serves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub real: bool,
    /// Whether a session or a person waits for its end.
    #[serde(default)]
    pub waited_for: bool,
    /// A nickname, or `any`.
    #[serde(default)]
    pub wanted: String,
    #[serde(default)]
    pub gpus: usize,
    #[serde(default)]
    pub gpu_gb: f64,
    #[serde(default)]
    pub cpus: f64,
    #[serde(default)]
    pub memory_gb: f64,
    #[serde(default)]
    pub image: String,
    #[serde(default)]
    pub data: Vec<String>,
    /// How a line of its log names its progress, such as `step {n}/{of}`.
    #[serde(default)]
    pub form: String,
    #[serde(default)]
    pub state: State,
    #[serde(default)]
    pub note: String,
    /// The nickname, "" until it has a place.
    #[serde(default)]
    pub place: String,
    /// Its folder there.
    #[serde(default)]
    pub folder: String,
    /// The number that a cluster gave it.
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub gpu: Vec<Gpu>,
    /// Whether the place was asked to start it: from then on it can run, whatever we hear.
    #[serde(default)]
    pub begun: bool,
    /// The time and the disk that its place allowed when it began. A limit that the person lowers later counts for the next
    /// job. A job from before has none, and the limits of today hold for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_disk_gb: Option<f64>,
    /// Whether its issue heard that its log stands still.
    #[serde(default)]
    pub stuck: bool,
    #[serde(default)]
    pub gone: String,
    #[serde(default)]
    pub unseen: String,
    #[serde(default)]
    pub started: String,
    #[serde(default)]
    pub ended: String,
    #[serde(default)]
    pub ran: f64,
    #[serde(default)]
    pub tail: String,
    #[serde(default)]
    pub progress: Option<[u64; 2]>,
    #[serde(default)]
    pub files: u64,
    #[serde(default)]
    pub missing: Vec<String>,
    /// Whether its issue heard of its end.
    #[serde(default)]
    pub told: bool,
    #[serde(default)]
    pub tries: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ending: Option<Ending>,
    #[serde(flatten)]
    pub more: Table,
}

impl Job {
    /// How long it runs or ran, in hours.
    pub fn ran_hours(&self) -> f64 {
        if self.started.is_empty() {
            return 0.0;
        }
        let since_end = if self.ended.is_empty() { 0.0 } else { hours_since(&self.ended) };
        (hours_since(&self.started) - since_end).max(0.0)
    }

    pub fn folder(&self, computer: &Computer) -> PathBuf {
        folder(computer).join(&self.id)
    }
}

/// The folder of all jobs.
pub fn folder(computer: &Computer) -> PathBuf {
    computer.state.join("jobs")
}

/// The job of this name. None also for a name that is none. A record that is not whole is a fault, which names no private word.
pub fn read(computer: &Computer, id: &str) -> Result<Option<Job>> {
    static ID: LazyLock<Regex> = LazyLock::new(|| pattern("^j[0-9a-f]{8}$"));
    if !ID.is_match(id) {
        return Ok(None);
    }
    let damaged = |_| {
        Fault::new(format!(
            "the record of the job {id} is damaged, so nobody watches it. Its place ends it at its time. The person looks what runs there, then removes the folder jobs/{id} of the state of pulsar"
        ))
    };
    let Some(found) = files::object(&folder(computer).join(id).join("job.json")).map_err(damaged)? else { return Ok(None) };
    let job: Job = serde_json::from_value(Value::Object(found)).map_err(|error| damaged(Fault::new(error.to_string())))?;
    if job.id == id { Ok(Some(job)) } else { Err(damaged(Fault::new("it has the name of another job"))) }
}

/// The job of this name, when it is one of this project: a project sees none of another's.
pub fn of_repo(computer: &Computer, repo: &str, id: &str) -> Result<Option<Job>> {
    Ok(read(computer, id)?.filter(|job| job.repo == repo))
}

/// The jobs, the oldest first, and what is wrong with each record that cannot be read.
pub fn all(computer: &Computer) -> (Vec<Job>, Vec<Fault>) {
    let there = fs::read_dir(folder(computer)).into_iter().flatten().flatten();
    let (mut good, mut bad) = (Vec::new(), Vec::new());
    for id in there.filter_map(|entry| entry.file_name().into_string().ok()) {
        match read(computer, &id) {
            Ok(found) => good.extend(found),
            Err(fault) => bad.push(fault),
        }
    }
    good.sort_by(|one, other| one.asked.cmp(&other.asked));
    (good, bad)
}

/// Those whose record can be read.
pub fn every(computer: &Computer) -> Vec<Job> {
    all(computer).0
}

/// Those that have not ended.
pub fn active(computer: &Computer) -> Vec<Job> {
    every(computer).into_iter().filter(|job| job.state.is_active()).collect()
}

/// Those at a place that have not ended.
pub fn active_at(computer: &Computer, place: &str) -> Vec<Job> {
    active(computer).into_iter().filter(|job| job.place == place).collect()
}

/// The right to write the records, for one pass. None when another pass has it.
pub fn lock(computer: &Computer) -> Result<Option<File>> {
    files::lock(computer, "jobs.lock", false)
}

pub fn save(computer: &Computer, job: &Job) -> Result<()> {
    files::write_whole(&job.folder(computer).join("job.json"), &ascii_json(job))
}

/// Make the folder of a new job. `code` writes its files into this path, as a tar. The job is not in the queue yet.
pub fn prepare(computer: &Computer, job: &Job, code: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let folder = job.folder(computer);
    DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|error| Fault::at(&folder, error))?;
    code(&folder.join("code.tar"))
}

/// Put a job that is prepared in the queue: from here on the watcher has it.
pub fn queue(computer: &Computer, job: &Job) -> Result<()> {
    save(computer, job)?;
    keep_timer(computer)
}

/// Take away all that this computer has of a job.
pub fn forget(computer: &Computer, job: &Job) -> Result<()> {
    let folder = job.folder(computer);
    match fs::remove_dir_all(&folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Fault::at(&folder, error)),
        _ => Ok(()),
    }
}

/// Take away the jobs that ended long ago.
pub fn tidy(computer: &Computer) -> Result<()> {
    let old = |job: &Job| !job.state.is_active() && job.told && hours_since(&job.ended) > KEEP_DAYS * 24.0;
    every(computer).iter().filter(|job| old(job)).try_for_each(|job| forget(computer, job))
}

/// Start a pass of the watcher now, beside this process. Without it the job waits for the timer, a minute at most.
pub fn look_now(computer: &Computer) {
    let env = [("PATH".to_string(), routines::unit_path(computer))];
    let program = computer.installed().display().to_string();
    let started = random::<3>().and_then(|name| computer.timer.start_detached(&format!("jobs-{name}"), &program, &["job-look"], &env));
    if let Err(fault) = started {
        computer.warn(format!("pulsar: the jobs wait for their timer: {fault}"));
    }
}

/// The name of a new job.
pub fn new_id() -> Result<String> {
    Ok(format!("j{}", random::<4>()?))
}

pub fn stop(computer: &Computer, job: &Job, why: &str) -> Result<()> {
    files::write_whole(&job.folder(computer).join("stop"), why)
}

/// Why somebody wants the job to end. None when nobody does.
pub fn stopping(computer: &Computer, job: &Job) -> Option<String> {
    let said = fs::read(job.folder(computer).join("stop")).ok()?;
    Some(String::from_utf8_lossy(&said).into_owned()).filter(|why| !why.is_empty())
}

/// In the form of Python's `isoformat`.
pub fn now() -> String {
    Timestamp::now().strftime("%Y-%m-%dT%H:%M:%S%.6f+00:00").to_string()
}

/// A moment that cannot be read counts as now: so no job is given up for a damaged note.
pub fn hours_since(moment: &str) -> f64 {
    moment.parse::<Timestamp>().map_or(0.0, |moment| Timestamp::now().duration_since(moment).as_secs_f64() / 3600.0)
}

/// The watcher's timer is there while a job needs it. A job is written before this looks, so none is missed.
pub fn keep_timer(computer: &Computer) -> Result<()> {
    let _alone = files::lock(computer, "jobs-timer.lock", true)?;
    let needed = every(computer).iter().any(|job| job.state.is_active() || !job.told);
    match (needed, computer.timer.has(TIMER)) {
        (true, false) => {
            let env = [("PATH".to_string(), routines::unit_path(computer))];
            computer.timer.install_each_minute(TIMER, &computer.installed(), &["job-look"], &env, PASS_HOURS)
        }
        (false, true) => computer.timer.remove(TIMER),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_record_of_python_keeps_each_key() {
        // As `store.new` of 0.3.22 writes it, with whole numbers where Python has them.
        let theirs: Value = serde_json::from_str(r#"{"id": "j0123abcd", "asked": "2026-12-24T07:00:00.000001+00:00", "repo": "demo", "url": "", "project": "acme/demo", "issue": 5,
            "agent": "zoe", "sha": "", "labels": {"blocked": "waits"}, "was": "", "test": "", "waited_for": false, "wanted": "any", "gpus": 1, "gpu_gb": 0,
            "cpus": 2, "memory_gb": 0, "image": "", "data": [], "form": "", "state": "running", "note": "", "place": "far", "folder": "/x", "number": "7",
            "gpu": [{"index": 0, "uuid": "GPU-1", "minor": 0, "gb": 24.0, "used_gb": 0.1, "name": "A"}], "begun": true, "stuck": false, "gone": "",
            "unseen": "", "started": "", "ended": "", "ran": 0.0, "tail": "é", "progress": [1, 2], "files": 0, "missing": [], "told": true, "tries": 0,
            "name": "train", "run": ["true"], "hours": 1, "results": "out"}"#)
            .expect("JSON");
        let job: Job = serde_json::from_value(theirs.clone()).expect("the form of 0.3.22");
        let ours = serde_json::to_value(&job).expect("JSON");
        let (ours, theirs) = (ours.as_object().expect("a table"), theirs.as_object().expect("a table"));
        assert_eq!(ours.keys().collect::<Vec<_>>(), theirs.keys().collect::<Vec<_>>());
        for (key, value) in theirs {
            let same = ours[key] == *value || value.is_number() && ours[key].as_f64() == value.as_f64();
            assert!(same, "{key}: {value} {}", ours[key]);
        }
        assert!(now().ends_with("+00:00") && now().len() == job.asked.len() && hours_since(&now()) < 0.01, "{}", now());
        assert!(serde_json::from_value::<Job>(json!({"id": "j0123abcd"})).is_err(), "a record that is not whole");
    }

    #[test]
    fn a_project_finds_none_of_another_ones_jobs() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let units = Systemd { units: at.join("units"), live: false };
        let computer = Computer::at(at, at.join("state"), at.join("config"), units, Vec::new());
        let job = Job { id: "j00000001".into(), repo: "demo".into(), ..Job::default() };
        std::fs::create_dir_all(job.folder(&computer)).expect("a folder");
        save(&computer, &job).expect("saved");
        let found = |repo| of_repo(&computer, repo, &job.id).expect("a whole record").is_some();
        assert!(found("demo") && !found("other"));
    }
}
