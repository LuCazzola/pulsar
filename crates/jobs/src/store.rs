//! The jobs of this computer: one folder for each in the state of pulsar, with `job.json`, written whole. After its creation
//! only who holds [`lock`] writes that file. Who wants a job stopped leaves the file `stop` beside it.
use std::fs::{self, DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::LazyLock;

use base::text::{ascii_json, pattern};
use base::{Computer, Fault, Result, Table, files, routines};
use jiff::Timestamp;
use regex::Regex;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The timer of the watcher, which does the work of each job.
const TIMER: &str = "jobs";
/// How long one pass of the watcher may take: it can bring large results.
const PASS_HOURS: u32 = 12;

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
    pub project: String,
    #[serde(default)]
    pub issue: u64,
    /// The digest of the place that this job tests, "" for each other job.
    #[serde(default)]
    pub test: String,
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

/// The job of this name. None also for a name that is none, and for a record that is not whole.
pub fn load(computer: &Computer, id: &str) -> Option<Job> {
    static ID: LazyLock<Regex> = LazyLock::new(|| pattern("^j[0-9a-f]{8}$"));
    let file = folder(computer).join(ID.is_match(id).then_some(id)?).join("job.json");
    serde_json::from_value(Value::Object(files::object(&file).ok()??)).ok()
}

/// The jobs, the oldest first.
pub fn every(computer: &Computer) -> Vec<Job> {
    let there = fs::read_dir(folder(computer)).into_iter().flatten().flatten();
    let mut found: Vec<Job> = there.filter_map(|entry| load(computer, entry.file_name().to_str()?)).collect();
    found.sort_by(|one, other| one.asked.cmp(&other.asked));
    found
}

/// Those at a place that have not ended.
pub fn active_at(computer: &Computer, place: &str) -> Vec<Job> {
    every(computer).into_iter().filter(|job| job.state.is_active() && job.place == place).collect()
}

/// The right to write the records, for one pass. None when another pass has it.
pub fn lock(computer: &Computer) -> Result<Option<File>> {
    files::lock(computer, "jobs.lock", false)
}

pub fn save(computer: &Computer, job: &Job) -> Result<()> {
    files::write_whole(&job.folder(computer).join("job.json"), &ascii_json(job))
}

/// Put a new job with this code, a tar, in the queue: from here on the watcher has it.
pub fn queue(computer: &Computer, job: &Job, code: &[u8]) -> Result<()> {
    let folder = job.folder(computer);
    DirBuilder::new().recursive(true).mode(0o700).create(&folder).map_err(|error| Fault::at(&folder, error))?;
    let file = folder.join("code.tar");
    fs::write(&file, code).map_err(|error| Fault::at(&file, error))?;
    save(computer, job)?;
    keep_timer(computer)
}

/// The name of a new job.
pub fn new_id() -> Result<String> {
    Ok(format!("j{}", random::<4>()?))
}

/// That many random bytes, as hexadecimal digits.
pub fn random<const BYTES: usize>() -> Result<String> {
    let mut bytes = [0; BYTES];
    SystemRandom::new().fill(&mut bytes).map_err(|_| Fault::new("this computer gives no random numbers"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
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
    use serde_json::json;

    use super::*;

    #[test]
    fn a_record_of_python_keeps_each_key() {
        // As `store.new` of 0.3.22 writes it, with whole numbers where Python has them.
        let theirs: Value = serde_json::from_str(r#"{"id": "j0123abcd", "asked": "2026-12-24T07:00:00.000001+00:00", "repo": "demo", "url": "", "project": "acme/demo", "issue": 5,
            "agent": "zoe", "sha": "", "labels": {"5": ["bug"]}, "was": "", "test": "", "waited_for": false, "wanted": "any", "gpus": 1, "gpu_gb": 0,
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
}
