//! What pulsar asks of a place, and what it remembers of one: the facts that the place told, whether it answers, and whether
//! its box passed the test. Each answer has a fixed form and is read as data; all other text leaves here without private words.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

use base::places::{KEY_FILES, KEYS};
use base::text::{ascii_json, pattern, plain_line};
use base::{Computer, Fault, Result, files, routines};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::launcher::{self, Boxed};
use crate::names::{Names, words_of};
use crate::place::{Engine, Kind, Nickname, Place, at_home};
use crate::reach::{Answer, Away, Question, Trouble, Way, wrong_form};
use crate::store::{self, Gpu, Job};

/// Seconds for a question, for the code or the results, and for the end of a folder.
const LOOK: u64 = 90;
const MOVE: u64 = 4 * 3600;
const REMOVE: u64 = 600;
/// What looks for the processes of a job after its stop. It has a text of its own: `far.sh` stays as version 0.3.22 has it.
const LEFT: &str = include_str!("left.sh");
/// The longest answer to a question, in bytes.
const ANSWER: u64 = 2_000_000;
/// Of the log of a job that runs, for one look, and of one that ended.
const LOG_BYTES: u64 = 200_000;
const LOG_WHOLE: u64 = 5_000_000;
/// What a tar may be longer than the files in it.
const TAR_BYTES: u64 = 50_000_000;
/// How a cluster says that a job waits, or runs.
const WAITS: &[&str] = &["PENDING", "CONFIGURING", "REQUEUED", "SUSPENDED", "RESIZING"];
const RUNS: &[&str] = &["RUNNING", "COMPLETING", "STAGE_OUT", "SIGNALING"];

/// What a place said of itself at the last look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    at: String,
    pub home: String,
    /// Where the home folder, the folder of the jobs and those of the file lead.
    real: Vec<String>,
    pub user: String,
    pub uid: u32,
    pub gid: u32,
    pub free_kb: u64,
    /// The programs there.
    has: Vec<String>,
    pub hosts: Vec<String>,
    pub gpus: Vec<Gpu>,
}

/// Since when a place does not answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Absent {
    pub since: String,
    pub why: String,
    pub login: bool,
}

/// What this computer remembers of a place. A note that cannot be read is none, and such a place is not ready.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    #[serde(flatten)]
    pub seen: Option<Seen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub away: Option<Absent>,
    /// The digest of the place whose box held, "" when it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tested: Option<String>,
    /// The digest of the place whose network the person opened with its nickname.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<String>,
    /// What the last test found: whether each thing held.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verdict: Vec<(bool, String)>,
}

fn facts_file(computer: &Computer, name: &Nickname) -> PathBuf {
    store::folder(computer).join("places").join(format!("{name}.json"))
}

/// Forget what is known of a place.
pub fn forget(computer: &Computer, name: &Nickname) -> Result<()> {
    files::remove(&facts_file(computer, name))
}

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Is {
    /// It was never started there.
    None,
    Waits,
    Runs,
    Ended,
    /// It was started, and the place knows it no more.
    Gone,
}

#[derive(Debug)]
pub struct Found {
    pub is: Is,
    pub code: Option<i64>,
    /// Why a cluster ended it, "" when it did not say.
    pub why: String,
    /// The number that a cluster gave it.
    pub number: String,
    /// The end of its log, without private words.
    pub log: String,
    /// Seconds since the last line of its log.
    pub silent: u64,
    /// What its folder holds.
    pub kb: u64,
}

/// A place, as pulsar speaks with it.
pub struct There<'a> {
    way: Way<'a>,
}

/// The right to send one job to a place and to start it there: its box passed the test as its file is now, and the file lets
/// this job in. Only [`There::clear`] gives it.
pub struct Cleared<'a> {
    there: &'a There<'a>,
    seen: Seen,
}

impl<'a> There<'a> {
    pub fn new(computer: &'a Computer, place: &'a Place) -> There<'a> {
        There { way: Way::to(computer, place) }
    }

    #[cfg(test)]
    pub(crate) fn through(way: Way<'a>) -> There<'a> {
        There { way }
    }

    pub fn way(&self) -> &Way<'a> {
        &self.way
    }

    pub fn place(&self) -> &'a Place {
        self.way.place
    }

    pub fn computer(&self) -> &'a Computer {
        self.way.computer
    }

    pub fn facts(&self) -> Facts {
        let kept = files::note(&facts_file(self.computer(), self.place().name()));
        serde_json::from_value(Value::Object(kept)).unwrap_or_default()
    }

    pub fn note(&self, change: impl FnOnce(&mut Facts)) -> Result<()> {
        static ALONE: Mutex<()> = Mutex::new(()); // one pass can ask several places at once
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let before = self.facts();
        let mut now = before.clone();
        change(&mut now);
        if now == before {
            return Ok(());
        }
        files::write_whole(&facts_file(self.computer(), self.place().name()), &ascii_json(&now))
    }

    /// Whether the box of this place held, as its file is now.
    pub fn is_ready(&self) -> bool {
        self.facts().tested.as_deref() == Some(self.place().digest())
    }

    /// What keeps each job of an agent away from this place, whatever it asks for, and the command that ends it.
    pub fn closed_because(&self) -> Option<String> {
        let (place, name) = (self.place(), self.place().name());
        let test = format!("run `pulsar place test {name}`");
        if !self.is_ready() {
            return Some(format!("its box did not pass the test as its file is now: {test}"));
        }
        if !place.lacks().is_empty() {
            return Some(format!("it has no limit `{}`: run `pulsar place allow {name} <owner/name>`", place.lacks().join("`, `")));
        }
        if place.network() && self.facts().shared.as_deref() != Some(place.digest()) {
            return Some(format!("its network is open, and nobody allowed that: {test}"));
        }
        let damaged = !store::all(self.computer()).1.is_empty();
        damaged.then(|| "a record of a job is damaged: `pulsar place list` says which".into())
    }

    /// The private words of the place. `more`: other computers of it.
    pub fn names(&self, more: &[String]) -> Result<Names> {
        Names::new(&words_of(self.computer(), self.place(), self.facts().seen.as_ref(), more))
    }

    /// [`Way::ask`], with a note whether the place answers. A refusal comes without private words.
    fn ask_into(&self, question: Question, out: &mut dyn std::io::Write) -> Answer<()> {
        match self.way.ask(question, out) {
            Ok(()) => Ok(self.note(|facts| facts.away = None)?),
            Err(Trouble::Away(away)) => {
                let (why, login) = (away.why.clone(), away.login);
                self.note(|facts| {
                    let since = facts.away.take().map_or_else(store::now, |before| before.since);
                    facts.away = Some(Absent { since, why, login });
                })?;
                Err(Trouble::Away(away))
            }
            Err(Trouble::Refused(why)) => Err(Trouble::Refused(self.names(&[])?.clean(&plain_line(&why)).chars().take(400).collect())),
            Err(here) => Err(here),
        }
    }

    fn ask(&self, act: &str, values: &[&str], most: u64, seconds: u64) -> Answer<Vec<u8>> {
        let mut out = Vec::new();
        self.ask_into(Question { act, values, data: None, most, seconds }, &mut out)?;
        Ok(out)
    }

    /// Where the jobs lie, as the file of the place names it.
    pub fn top(&self) -> String {
        let folder = &self.place().private().folder;
        if folder.is_empty() { store::folder(self.computer()).join("here").display().to_string() } else { folder.clone() }
    }

    /// The folders that pulsar or a job uses there: that of the jobs first, then what a job can read.
    fn opened(&self) -> Vec<String> {
        [self.top()].into_iter().chain(self.place().data().values().cloned()).chain(self.place().programs().iter().cloned()).collect()
    }

    /// Ask the place what it is and what is free there.
    pub fn look(&self) -> Answer<Seen> {
        let opened = self.opened();
        let said = self.ask("look", &opened.iter().map(String::as_str).collect::<Vec<_>>(), ANSWER, LOOK)?;
        let Some(mut seen) = seen_in(&said) else {
            return Err(Trouble::Refused("the place did not say its user, its home folder and its free room".into()));
        };
        for name in self.way.own_names() {
            if !seen.hosts.contains(&name) {
                seen.hosts.push(name);
            }
        }
        self.note(|facts| facts.seen = Some(seen.clone()))?;
        Ok(seen)
    }

    /// Why no job may go to a place, whatever the job is. None when jobs may.
    pub fn unfit(&self, seen: &Seen) -> Result<Option<String>> {
        let place = self.place();
        if seen.uid == 0 {
            return Ok(Some("the user there is root, and a job of root is not closed in: use another user".into()));
        }
        let name = place.name().as_str();
        if Names::new(&words_of(self.computer(), place, Some(seen), &[]))?.clean(name) != name {
            return Ok(Some("its nickname holds a private word, such as the name of the computer: give the file another name".into()));
        }
        let has = |program: &str| seen.has.iter().any(|one| one == program);
        let engine = place.engine().name();
        let boxed = has(engine) || place.engine() == Engine::Apptainer && has("singularity");
        if !boxed && place.kind() != Kind::Slurm {
            // On a cluster, the computer that people log in to can lack it.
            return Ok(Some(format!("`{engine}` is not installed there, and no job runs without a box")));
        }
        let of_kind: &[&str] = if place.kind() == Kind::Slurm { &["sbatch", "squeue", "scancel"] } else { &["flock", "setsid"] };
        let missing: BTreeSet<&str> =
            ["tar", "timeout", "du", "sha256sum"].iter().chain(of_kind).copied().filter(|program| !has(program)).collect();
        if !missing.is_empty() {
            return Ok(Some(format!("these programs are missing there: {}", missing.into_iter().collect::<Vec<_>>().join(", "))));
        }
        Ok(self.opens_too_much(seen))
    }

    /// Why a folder of the file gives a job more than it says. Each is compared as it is written, and as the place has it
    /// after its links.
    fn opens_too_much(&self, seen: &Seen) -> Option<String> {
        let opened = self.opened();
        if seen.real.len() != opened.len() + 1 || !seen.real.iter().all(|path| path.starts_with('/')) {
            return Some("the place did not say where the folders of its file lead".into());
        }
        let forms = |at: usize| [PathBuf::from(at_home(&opened[at], &seen.home)), PathBuf::from(&seen.real[at + 1])];
        let over = |inner: &[PathBuf], outer: &[PathBuf]| inner.iter().any(|inner| outer.iter().any(|outer| inner.starts_with(outer)));
        let homes = [PathBuf::from(&seen.home), PathBuf::from(&seen.real[0])];
        let closed = KEYS.iter().chain(KEY_FILES).chain(&["~/.config/pulsar", "~/.local/share/pulsar"]);
        let mut held: Vec<PathBuf> =
            closed.flat_map(|path| homes.iter().map(move |home| home.join(path.trim_start_matches("~/")))).collect();
        if self.place().kind() == Kind::Here {
            for at in [&self.computer().state, &self.computer().config] {
                held.extend([at.clone(), at.canonicalize().unwrap_or_else(|_| at.clone())]);
            }
        }
        let own = forms(0);
        if over(&homes, &own) {
            return Some("`private.folder` holds the home folder: name a folder for pulsar alone".into());
        }
        (1..opened.len()).find_map(|at| {
            let (path, forms) = (&opened[at], forms(at));
            if over(&homes, &forms) || over(&forms, &held) || over(&held, &forms) {
                return Some(format!(
                    "`{path}` opens a home folder or a login to a job. Name the folder with the data or the programs alone"
                ));
            }
            (over(&forms, &own) || over(&own, &forms))
                .then(|| format!("`{path}` opens the folder of the jobs to a job. Name another folder"))
        })
    }

    /// The right to send and start this job here, or why it has none. Asked again just before the start: the person can have
    /// changed the file since.
    pub fn clear(&self, job: &Job) -> Result<std::result::Result<Cleared<'_>, String>> {
        let (facts, digest) = (self.facts(), self.place().digest());
        let Some(seen) = facts.seen else { return Ok(Err("is not ready: `pulsar place test` tells the person why".into())) };
        if self.unfit(&seen)?.is_some() {
            return Ok(Err("is not ready: `pulsar place test` tells the person why".into()));
        }
        let is_test = !job.test.is_empty();
        if (if is_test { Some(job.test.as_str()) } else { facts.tested.as_deref() }) != Some(digest) {
            return Ok(Err("was not tested since its file changed: the person runs `pulsar place test`".into()));
        }
        // A test of the box needs no limit and no share: it is a short job of pulsar.
        let (place, lacks) = (self.place(), self.place().lacks());
        let (name, project) = (place.name(), &job.project);
        if !is_test && !lacks.is_empty() {
            let who = if project.is_empty() { "<owner/name>" } else { project };
            let lacks = lacks.join("`, `");
            return Ok(Err(format!("has no limit `{lacks}`: the person runs `pulsar place allow {name} {who}`")));
        }
        if !is_test && !job.real && !place.serves(project) {
            return Ok(Err(format!("is not for this project: the person runs `pulsar place allow {name} {project}`")));
        }
        if !is_test && place.network() && facts.shared.as_deref() != Some(digest) {
            return Ok(Err(format!("has its network open, and nobody allowed that: the person runs `pulsar place test {name}`")));
        }
        Ok(Ok(Cleared { there: self, seen }))
    }

    /// Where the job lies there.
    pub fn folder_of(&self, job: &Job, seen: &Seen) -> String {
        format!("{}/{}", at_home(&self.top(), &seen.home), job.id)
    }

    /// Half as much again as the estimate, and never more than the person's limit. `timeout 0` would be no limit. A job that
    /// began keeps what it was given then.
    pub fn allowed_seconds(&self, job: &Job) -> u64 {
        if let Some(granted) = job.granted_seconds {
            return granted;
        }
        let limit = self.place().limits().hours;
        let hours = if limit > 0.0 { limit.min(1.5 * job.hours) } else { 1.5 * job.hours };
        ((3600.0 * hours) as u64).max(1)
    }

    /// The disk that the job may use, in GB.
    pub fn allowed_disk_gb(&self, job: &Job) -> f64 {
        job.granted_disk_gb.unwrap_or(self.place().limits().disk_gb)
    }

    /// The word of the cluster on each of these jobs, by the number that it gave them. One question for all of them.
    pub fn words_of(&self, jobs: &[Job]) -> Answer<BTreeMap<String, String>> {
        static WORD: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Z_]*"));
        let numbers: Vec<&str> = jobs.iter().map(|job| job.number.as_str()).filter(|number| !number.is_empty()).collect();
        let mut words = BTreeMap::new();
        if self.place().kind() != Kind::Slurm || numbers.is_empty() {
            return Ok(words);
        }
        // This question is about all jobs at once. A no to it, such as a scheduler that is down, says nothing about one of them.
        let said = self.ask("queue", &[&numbers.join(",")], ANSWER, LOOK).map_err(|trouble| match trouble {
            Trouble::Refused(why) => Trouble::Away(Away { why, login: false, said: String::new() }),
            other => other,
        })?;
        let said = String::from_utf8_lossy(&said);
        let rows: Vec<Vec<&str>> = said.lines().filter(|line| !line.is_empty()).map(|line| line.split('|').collect()).collect();
        if !rows.iter().all(|row| row.len() == 3 && ["past", "queue"].contains(&row[0])) {
            return wrong_form();
        }
        for kind in ["past", "queue"] {
            // What waits or runs now is newer than the records.
            for row in rows.iter().filter(|row| row[0] == kind && numbers.contains(&row[1])) {
                words.insert(row[1].to_string(), WORD.find(row[2]).map_or("", |word| word.as_str()).to_string());
            }
        }
        Ok(words)
    }

    /// What the job does. `word`: what the cluster says of it. `whole`: all of its log that is kept.
    pub fn state(&self, job: &Job, word: &str, whole: bool) -> Answer<Found> {
        static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern(r"^([0-9]{1,12})(?:;[A-Za-z0-9_.-]{1,64})?$")); // `sbatch` can add its cluster
        let most = if whole { LOG_WHOLE } else { LOG_BYTES };
        let measure = if self.allowed_disk_gb(job) > 0.0 { "measure" } else { "" };
        let said = self.ask("state", &[&job.folder, measure, &most.to_string()], most + 300_000, LOOK)?;
        let sign = b"\ntail\n";
        let Some(at) = said.windows(sign.len()).position(|part| part == sign) else { return wrong_form() };
        let (head, tail) = (&said[..at], &said[at + sign.len()..]);
        let lines = lines_of(head);
        let one = |key: &str| lines.iter().rfind(|(name, _)| name == key).map_or("", |(_, value)| value.as_str());
        let number = |key: &str| one(key).parse::<u64>().ok();
        let mut found = Found {
            is: match one("state") {
                "none" => Is::None,
                "alive" => Is::Runs,
                "ended" => Is::Ended,
                "gone" => Is::Gone,
                _ => return wrong_form(), // to take it for gone would make a job that runs a lost one
            },
            code: number("code").and_then(|code| code.try_into().ok()),
            why: String::new(),
            number: NUMBER.captures(one("number")).map_or_else(String::new, |found| found[1].to_string()),
            log: String::new(),
            silent: number("silent").unwrap_or(0),
            kb: number("kb").unwrap_or(0),
        };
        if self.place().kind() == Kind::Slurm && found.is == Is::Gone && !word.is_empty() {
            found.is = match word {
                _ if WAITS.contains(&word) => Is::Waits,
                _ if RUNS.contains(&word) => Is::Runs,
                "COMPLETED" => Is::Gone,
                _ => Is::Ended,
            };
            if found.is == Is::Ended {
                found.why = why_ended(word).into();
            }
        }
        let names = self.names(&[one("where").to_string()])?;
        found.log = names.of_log(tail, number("log").unwrap_or(0) <= most, !matches!(found.is, Is::Runs | Is::Waits));
        Ok(found)
    }

    pub fn stop(&self, job: &Job) -> Answer<()> {
        self.ask("stop", &[&job.folder], ANSWER, LOOK).map(drop)
    }

    /// The results as a tar, into `file`.
    pub fn fetch(&self, job: &Job, file: &mut File) -> Answer<()> {
        let most = self.place().result_bytes();
        let kb = (most / 1000).to_string();
        let question = Question { act: "out", values: &[&job.folder, &kb], data: None, most: most + TAR_BYTES, seconds: MOVE };
        self.ask_into(question, file)
    }

    /// How much of a job of the real test goes on at the place: its processes, or on a cluster what its queue has of it.
    pub fn left(&self, job: &Job) -> Answer<u64> {
        let mut out = Vec::new();
        let question = Question { act: "left", values: &[&job.id], data: None, most: ANSWER, seconds: LOOK };
        self.way.ask_with(LEFT, question, &mut out)?;
        String::from_utf8_lossy(&out).trim().parse().or_else(|_| wrong_form())
    }

    pub fn remove(&self, job: &Job) -> Answer<()> {
        self.ask("remove", &[&job.folder], ANSWER, REMOVE).map(drop)
    }
}

impl Cleared<'_> {
    /// Bring the code of the job there.
    pub fn send(&self, job: &Job) -> Answer<()> {
        let file = job.folder(self.there.computer()).join("code.tar");
        let code = File::open(&file).map_err(|error| Fault::at(&file, error))?;
        let values = [job.folder.as_str(), &job.results, launcher::HOME];
        self.there.ask_into(Question { act: "take", values: &values, data: Some(code), most: ANSWER, seconds: MOVE }, &mut Vec::new())
    }

    /// Start it in its box. Asked again, the place starts nothing twice.
    pub fn start(&self, job: &Job) -> Answer<()> {
        let (there, place, seconds) = (self.there, self.there.place(), self.there.allowed_seconds(job));
        let mut job = job.clone();
        // The agent named none: the person's limit holds.
        job.cpus = if job.cpus > 0.0 { job.cpus } else { place.limits().cpus };
        job.memory_gb = if job.memory_gb > 0.0 { job.memory_gb } else { place.limits().memory_gb };
        let text = Boxed { job: &job, place, seen: &self.seen }.launcher(seconds)?;
        let how = match place.kind() {
            Kind::Here => "own",
            Kind::Ssh => "apart",
            Kind::Slurm => "cluster",
        };
        let options = if place.kind() == Kind::Slurm { batch_options(&job, place, seconds) } else { Vec::new() };
        let mut values = vec![job.folder.as_str(), how, &text];
        values.extend(options.iter().map(String::as_str));
        let said = there.ask("start", &values, ANSWER, LOOK)?;
        let is_new = match said.trim_ascii() {
            b"new" => true,
            b"old" => false,
            _ => return wrong_form(),
        };
        if is_new && place.kind() == Kind::Here {
            let env = [("PATH".to_string(), routines::unit_path(there.computer()))];
            there.computer().timer.start_detached(&format!("job-{}", job.id), "/bin/sh", &[&format!("{}/run", job.folder)], &env)?;
        }
        Ok(())
    }
}

/// The options of `sbatch`. Each value is a number of pulsar or a word of the person's file.
fn batch_options(job: &Job, place: &Place, seconds: u64) -> Vec<String> {
    let private = place.private();
    let mut out: Vec<String> = ["--parsable", "--nodes=1", "--ntasks=1", "--no-requeue", "--export=NONE"].map(String::from).into();
    out.extend(["--output=/dev/null", "--error=/dev/null"].map(String::from));
    out.push(format!("--job-name=pulsar-{}", job.id));
    out.push(format!("--time={}", seconds / 60 + 2));
    out.push(format!("--chdir={}", job.folder));
    for (option, value) in [("account", &private.account), ("partition", &private.partition), ("qos", &private.qos)] {
        out.extend((!value.is_empty()).then(|| format!("--{option}={value}")));
    }
    out.extend((job.gpus > 0).then(|| format!("--gres=gpu:{}", job.gpus)));
    out.extend((job.cpus > 0.0).then(|| format!("--cpus-per-task={}", (job.cpus as u64).max(1))));
    out.extend((job.memory_gb > 0.0).then(|| format!("--mem={}M", ((job.memory_gb * 1000.0) as u64).max(1))));
    out
}

fn why_ended(word: &str) -> &'static str {
    match word {
        "TIMEOUT" | "DEADLINE" => "out of time",
        "OUT_OF_MEMORY" => "out of memory",
        "NODE_FAIL" | "BOOT_FAIL" => "a computer of the place failed",
        "PREEMPTED" => "the place gave its turn to another job",
        "CANCELLED" => "somebody or the place ended it",
        _ => "",
    }
}

/// The key and the value on each line of an answer.
fn lines_of(said: &[u8]) -> Vec<(String, String)> {
    let said = String::from_utf8_lossy(said);
    said.lines().filter_map(|line| line.split_once(' ')).map(|(key, value)| (key.into(), value.into())).collect()
}

/// The answer to `look`. None when it lacks something that each place says.
fn seen_in(said: &[u8]) -> Option<Seen> {
    static HOME: LazyLock<Regex> = LazyLock::new(|| pattern("^(?:/[A-Za-z0-9_.+-]+)+$"));
    static GPU: LazyLock<Regex> = LazyLock::new(|| pattern("^GPU-[A-Za-z0-9_-]+$"));
    let said = lines_of(said);
    let all = |key: &'static str| said.iter().filter(move |(name, _)| name == key).map(|(_, value)| value.as_str());
    let one = |key: &'static str| all(key).next_back().unwrap_or("");
    let minors: Vec<(&str, u32)> =
        all("minor").filter_map(|value| value.split_once(' ')).filter_map(|(gpu, minor)| Some((gpu, minor.parse().ok()?))).collect();
    let gb = |mb: &str| Some((mb.parse::<u32>().ok()? as f64 / 1024.0 * 10.0).round() / 10.0);
    let gpu = |line: &str| {
        let cells: Vec<&str> = line.splitn(5, ',').map(str::trim_start).collect();
        let [index, uuid, whole, used, name] = cells[..] else { return None };
        let index = index.parse().ok()?;
        let minor = minors.iter().rfind(|(gpu, _)| *gpu == uuid).map_or(index, |(_, minor)| *minor);
        let name = plain_line(name).chars().take(60).collect();
        GPU.is_match(uuid).then_some(Gpu { index, uuid: uuid.into(), minor, gb: gb(whole)?, used_gb: gb(used)?, name })
    };
    let mut hosts: Vec<String> = Vec::new();
    for host in all("host").filter(|host| !host.is_empty()) {
        if !hosts.iter().any(|one| one == host) {
            hosts.push(host.into());
        }
    }
    Some(Seen {
        at: store::now(),
        home: Some(one("home")).filter(|home| HOME.is_match(home) && !Path::new(home).iter().any(|part| part == ".."))?.into(),
        real: all("real").map(str::to_string).collect(),
        user: one("user").into(),
        uid: one("uid").parse().ok()?,
        gid: one("gid").parse().ok()?,
        free_kb: one("free_kb").parse().ok()?,
        has: all("has").map(str::to_string).collect(),
        hosts,
        gpus: all("gpu").filter_map(gpu).collect(),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, Instant};

    use base::systemd::Systemd;
    use rustix::process::{Pid, Signal, kill_process, test_kill_process};

    use super::*;

    const FAR: &str =
        "kind = \"ssh\"\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n[data]\ncorpus = \"/data/corpus\"\n";
    /// The answer of a good place to `look`.
    const GOOD: &str = "home /home/zofia\nreal /home/zofia\nreal /home/zofia/jobs\nreal /data/corpus\nuser zofia\nuid 1001\ngid 1001\n\
        host login7.example.org\nhost \nhas bwrap\nhas flock\nhas setsid\nhas timeout\nhas tar\nhas du\nhas sha256sum\nfree_kb 900\n\
        minor GPU-a 3\ngpu 0, GPU-a, 24576, 100, A card, of a kind\ngpu x, GPU-b, 1, 1, no number\ngpu 1, --privileged, 1, 1, no name\n";

    fn computer(at: &Path) -> Computer {
        Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new())
    }

    /// The far side is this script, in the place of `ssh`. `MARK` in it is what the answer comes after.
    fn with_ssh<T>(script: &str, ask: impl Fn(&There) -> T) -> T {
        let folder = tempfile::tempdir().expect("a folder");
        let (computer, place) = (computer(folder.path()), crate::place::tests::place("far", FAR).expect("a place"));
        // It asks for the names of the computer too. The mark is the first value of the program.
        let script = format!(
            "case $1 in -G) exit 0 ;; esac\nread -r line; MARK=$(echo \"$line\" | cut -d ' ' -f 3)\n{}",
            script.replace("MARK", "'$MARK'")
        );
        let ssh = ["sh", "-c", script.as_str(), "ssh"];
        ask(&There::through(Way::through(&computer, &place, &ssh)))
    }

    fn says(answer: &str) -> String {
        format!("printf 'Welcome!\\n\\nMARK\\n'; cat <<'END'\n{answer}\nEND\n")
    }

    #[test]
    fn a_good_answer_makes_no_place_ready_without_its_test() {
        with_ssh(&says(GOOD), |there| {
            let seen = there.look().expect("an answer");
            assert_eq!((seen.home.as_str(), seen.uid, &seen.hosts[..]), ("/home/zofia", 1001, &["login7.example.org".to_string()][..]));
            let gpu = Gpu { index: 0, uuid: "GPU-a".into(), minor: 3, gb: 24.0, used_gb: 0.1, name: "A card, of a kind".into() };
            assert_eq!(seen.gpus, [gpu]);
            assert_eq!(there.unfit(&seen).expect("a pattern"), None);
            assert_eq!(there.facts().seen, Some(seen));
            let job = Job { project: "acme/demo".into(), hours: 1.0, ..Job::default() };
            assert!(!there.is_ready() && there.clear(&job).expect("a pattern").is_err());
        });
    }

    #[test]
    fn an_answer_that_is_wrong_too_long_or_missing_ends_with_a_message() {
        let without = |line: &str| says(&GOOD.replacen(line, "", 1));
        for (why, script) in [
            ("did not say its user", says("")),
            ("did not say its user", says("\u{1}\u{1b}[2J home")),
            ("did not say its user", without("uid 1001\n")),
            ("did not say its user", without("free_kb 900\n")),
            ("did not say its user", says(&GOOD.replace("home /home/zofia\n", "home /home/$(id)\n"))),
            ("did not say its user", says(&GOOD.replace("home /home/zofia\n", "home /home/../etc\n"))),
            ("did not say its user", says(&GOOD.replace("uid 1001", "uid 99999999999999999999"))),
            ("did not say its user", "printf '\\nMARK\\n\\377\\376 \\200\\n'".into()),
            ("gave no answer", "true".into()),
            ("gave no answer", "echo home /home/zofia; echo uid 1".into()),
            ("larger than the limit", "printf '\\nMARK\\n'; yes | head -c 3000000".into()),
            ("larger than the limit", "printf '\\nMARK\\n'; yes".into()),
            ("too much before", "yes".into()),
            ("ended with code 3", "printf '\\nMARK\\n'; exit 3".into()),
            ("the connection failed", "echo 'no route to zofia' >&2; exit 255".into()),
            ("needs a login", "echo 'zofia@big: Permission denied (publickey).' >&2; exit 255".into()),
            ("host key", "echo 'Host key verification failed.' >&2; exit 255".into()),
            ("no room for [hidden]", "echo 'pulsar: no room for zofia' >&2; exit 7".into()),
        ] {
            with_ssh(&script, |there| {
                let said = there.look().expect_err(why).to_string();
                assert!(said.contains(why) && !said.contains("zofia"), "{why}: {said}");
                assert!(!there.is_ready() && there.facts().seen.is_none(), "{why}: the place counts");
            });
        }
    }

    /// What it says beside its answer goes to a file on this disk, and a question can take hours.
    #[test]
    fn a_place_that_floods_the_disk_beside_its_answer_is_stopped_at_once() {
        for script in ["exec yes >&2", "printf '\\nMARK\\n'; exec yes >&2", "yes >&2 & exec yes"] {
            with_ssh(script, |there| {
                let begin = std::time::Instant::now();
                let question = Question { act: "look", values: &[], data: None, most: u64::MAX, seconds: 60 };
                let said = there.ask_into(question, &mut std::io::sink()).expect_err(script).to_string();
                assert!(said.contains("says too much") && begin.elapsed().as_secs() < 20, "{script}: {said}");
            });
        }
        // A login that warns at length is no flood.
        let warns = format!("yes warning | head -c 100000 >&2; {}", says(GOOD));
        with_ssh(&warns, |there| drop(there.look().expect("an answer")));
    }

    /// Start `program` in the background of a question, then end the question's own program. Whether it goes on a while later.
    /// One that does is ended here, so that no test leaves it behind.
    fn goes_on(before: &str, program: &str) -> bool {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("pid");
        let script = format!("{before}{program} & echo $! >'{}'; sleep 0.05", file.display());
        with_ssh(&script, |there| drop(there.look()));
        let number = fs::read_to_string(&file).expect("its number").trim().parse().expect("a number");
        let pid = Pid::from_raw(number).expect("a process");
        let soon = Instant::now() + Duration::from_secs(1);
        while test_kill_process(pid).is_ok() && Instant::now() < soon {
            std::thread::sleep(Duration::from_millis(10));
        }
        let still = test_kill_process(pid).is_ok();
        if still {
            let _ = kill_process(pid, Signal::KILL);
        }
        still
    }

    /// What goes on would write into a file that no folder shows, and fill the disk.
    #[test]
    fn a_question_that_ended_leaves_no_program_running() {
        for program in ["yes >&2", "sleep 30 >/dev/null 2>&1"] {
            assert!(!goes_on("", program), "{program}");
        }
    }

    /// A shared connection outlives its question, and what carries it, such as a jump host, is in the question's group.
    #[test]
    fn what_serves_a_shared_connection_goes_on() {
        let socket = "for a; do case $a in ControlPath=*) : >\"${a#ControlPath=}\" ;; esac; done\n";
        assert!(goes_on(socket, "sleep 30 >/dev/null 2>&1"));
    }

    /// Also a program that goes on in the background, and holds the line open, holds up nobody.
    #[test]
    fn a_place_that_says_nothing_is_away_after_its_time() {
        for script in ["sleep 60", "printf '\\nMARK\\nhome'; sleep 60 & exit 0", "exec >&-; sleep 60"] {
            with_ssh(script, |there| {
                let begin = std::time::Instant::now();
                let question = Question { act: "look", values: &[], data: None, most: ANSWER, seconds: 1 };
                let said = there.ask_into(question, &mut Vec::new()).expect_err(script).to_string();
                assert!(said.contains("no answer in 1 seconds") && begin.elapsed().as_secs() < 10, "{script}: {said}");
                assert!(there.facts().away.is_some_and(|away| !away.login) && !there.is_ready());
            });
        }
    }

    /// Nothing that a job reads leads to a login, to the home folder or to other jobs, also through a link of the place.
    #[test]
    fn a_place_that_opens_too_much_is_unfit() {
        with_ssh("", |there| {
            let good = seen_in(GOOD.as_bytes()).expect("an answer");
            let why = |change: &dyn Fn(&mut Seen)| {
                let mut seen = good.clone();
                change(&mut seen);
                there.unfit(&seen).expect("a pattern").unwrap_or_default()
            };
            assert_eq!(why(&|_| {}), "");
            for to in ["/home/zofia/.ssh", "/home/zofia/.local", "/home", "/", "/home/zofia/.config/pulsar/places"] {
                assert!(why(&|seen| seen.real[2] = to.into()).contains("opens a home folder or a login"), "{to}");
            }
            assert!(why(&|seen| seen.real[2] = "/home/zofia/jobs/old".into()).contains("the folder of the jobs"));
            assert!(why(&|seen| seen.real[1] = "/home".into()).contains("holds the home folder"));
            assert!(why(&|seen| drop(seen.real.pop())).contains("did not say where"));
            assert!(why(&|seen| seen.real[2] = "x".into()).contains("did not say where"));
            assert!(why(&|seen| seen.uid = 0).contains("root"));
            assert!(why(&|seen| seen.has.retain(|one| one != "bwrap")).contains("`bwrap` is not installed"));
            assert!(why(&|seen| seen.has.retain(|one| one != "flock")).contains("missing there: flock"));
            assert!(why(&|seen| seen.user = "far".into()).contains("nickname holds a private word"));
        });
    }

    /// A job on this computer reads nothing of pulsar's own folders: the logins of the sessions are there.
    #[test]
    fn a_job_here_reads_no_folder_of_pulsar_itself() {
        let folder = tempfile::tempdir().expect("a folder");
        let text = "kind = \"here\"\n[private]\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n[data]\ncorpus = \"/data/corpus\"\n";
        let (computer, place) = (computer(folder.path()), crate::place::tests::place("own", text).expect("a place"));
        let there = There::through(Way::through(&computer, &place, &["false"]));
        let why = |data: &Path| {
            let mut seen = seen_in(GOOD.as_bytes()).expect("an answer");
            seen.real[2] = data.display().to_string();
            there.unfit(&seen).expect("a pattern").unwrap_or_default()
        };
        assert_eq!(why(Path::new("/data/other")), "");
        for data in [computer.state.join("sessions"), computer.config.clone()] {
            assert!(why(&data).contains("opens a home folder or a login"), "{data:?}");
        }
    }
}
