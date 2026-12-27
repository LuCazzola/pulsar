//! The runner's side of a session's requests about jobs. A request is data. It becomes a [`Wanted`] or an [`Act`] before anything
//! is done with it, the code comes from the runner's own clone, and what the session gets back lies where it can read and not
//! write.
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::sync::LazyLock;

use base::programs::{command, end_of};
use base::repository::Clone;
use base::text::{last_line, pattern, plain_line, printable};
use base::{Computer, Fault, Result, fail, routines};
use github::runner::Runner;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::launcher::HOME;
use crate::names::Leaving;
use crate::store::{self, Job};
use crate::there::There;
use crate::{choose, issue, view};

/// Jobs of one repository that wait for a place.
const QUEUED_MOST: usize = 20;
/// The longest job that a session waits for, in hours.
const WAIT_HOURS: f64 = 0.5;
const HOURS_LEAST: f64 = 0.01;
/// Of the words of a command.
const COMMAND_SIGNS: usize = 20_000;
const LISTED: usize = 30;
/// All that a request for a job may say. `do` is the word for the desk.
const KEYS: [&str; 16] = [
    "do",
    "sha",
    "name",
    "run",
    "issue",
    "hours",
    "gpus",
    "gpu_gb",
    "cpus",
    "memory_gb",
    "image",
    "data",
    "results",
    "progress",
    "wanted",
    "short",
];

/// A job as a session may want it. Only [`Wanted::read`] makes one, and each value in it was checked. There is no field for an
/// option of `ssh`, of `sbatch` or of a box, for a path outside the code, or for an address.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    sha: String,
    name: String,
    /// The command inside the box.
    run: Vec<String>,
    /// 0 for a short job that has none.
    issue: u64,
    hours: f64,
    gpus: usize,
    gpu_gb: f64,
    cpus: f64,
    memory_gb: f64,
    /// Names that the file of a place gives. "" is no image.
    image: String,
    data: Vec<String>,
    /// A nickname, or `any`.
    place: String,
    results: String,
    form: String,
    /// The session waits for its end.
    waits: bool,
}

/// The words of a request, by their keys.
struct Given<'a>(&'a Map<String, Value>);

impl Given<'_> {
    /// A number from 0 to `most`, and 0 when it is not there.
    fn number(&self, key: &str, most: f64) -> Result<f64> {
        let value = self.0.get(key).filter(|value| !value.is_null()).map_or(Some(0.0), Value::as_f64);
        let value = value.filter(|value| (0.0..=most).contains(value));
        value.ok_or_else(|| Fault::new(format!("`--{}` is a number from 0 to {most}", key.replace('_', "-"))))
    }

    fn whole(&self, key: &str, most: u32) -> Result<u32> {
        let value = self.number(key, most.into())?;
        if value.fract() == 0.0 { Ok(value as u32) } else { fail(format!("`--{key}` is a whole number from 0 to {most}")) }
    }

    /// A text, "" when it is not there.
    fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key).filter(|value| !value.is_null()).map_or(Some(""), Value::as_str)
    }

    fn texts(&self, key: &str) -> Option<Vec<String>> {
        let Some(value) = self.0.get(key).filter(|value| !value.is_null()) else { return Some(Vec::new()) };
        value.as_array()?.iter().map(|one| one.as_str().map(str::to_string)).collect()
    }
}

impl Wanted {
    /// The agent's choices, or a refusal that says how to do it right.
    pub fn read(request: &Value) -> Result<Wanted> {
        static NAME: LazyLock<Regex> = LazyLock::new(|| pattern("^[^`<>@]{1,80}$"));
        static SHA: LazyLock<Regex> = LazyLock::new(|| pattern("^[0-9a-f]{40}$"));
        static FOLDER: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)*/?$"));
        static FORM: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[^{}\n]{0,60}\{n\}[^{}\n\d]{1,20}\{of\}[^{}\n]{0,60}$"));
        static WORD: LazyLock<Regex> = LazyLock::new(|| pattern("^[A-Za-z0-9_-]{0,40}$"));
        let given = Given(request.as_object().ok_or_else(|| Fault::new("this is no request for a job"))?);
        if let Some(key) = given.0.keys().find(|key| !KEYS.contains(&key.as_str())) {
            return fail(format!("`{}` is nothing that a job can have: `pulsar job start --help` lists all", plain_line(key)));
        }
        let hours = given.number("hours", 1000.0)?;
        if hours < HOURS_LEAST {
            return fail(format!(
                "give `--hours`, {HOURS_LEAST} or more, your estimate: measure one step in a short run with `--wait` first"
            ));
        }
        let Some(name) = given.text("name").filter(|name| printable(name) && NAME.is_match(name)) else {
            return fail("give `--name`, a few plain words, 80 signs at most");
        };
        let good_run = |run: &Vec<String>| {
            let signs: usize = run.iter().map(|word| word.chars().count()).sum();
            !run.is_empty() && signs <= COMMAND_SIGNS && !run.iter().any(|word| word.contains('\0'))
        };
        let Some(run) = given.texts("run").filter(good_run) else {
            return fail("write the command after `--`: `pulsar job start ... -- python train.py`");
        };
        let results = given.text("results").map(|folder| if folder.is_empty() { "out" } else { folder });
        let inside = |folder: &&str| FOLDER.is_match(folder) && !folder.split('/').any(|part| [".", "..", ".git", HOME].contains(&part));
        let Some(results) = results.filter(inside) else {
            return fail("`--results` is a folder inside the code, such as `out/`");
        };
        let Some(form) = given.text("progress").filter(|form| form.is_empty() || FORM.is_match(form)) else {
            return fail("`--progress` is the form of a line of the log, such as `step {n}/{of}`");
        };
        let (image, place, data) = (given.text("image"), given.text("wanted"), given.texts("data"));
        let (Some(image), Some(place), Some(mut data)) = (image, place, data) else { return Wanted::names() };
        if ![image, place].into_iter().chain(data.iter().map(String::as_str)).all(|word| WORD.is_match(word)) {
            return Wanted::names();
        }
        data.sort();
        data.dedup();
        let waits = given.0.get("short") == Some(&Value::Bool(true));
        if waits && hours > WAIT_HOURS {
            return fail(format!("a session waits for a job of {WAIT_HOURS} hours at most: start this one without `--wait`"));
        }
        let issue = given.whole("issue", 1_000_000_000)?.into();
        if !waits && issue == 0 {
            return fail("give `--issue <n>`: the issue waits for the job, and gets its result");
        }
        let Some(sha) = given.text("sha").filter(|sha| SHA.is_match(sha)) else { return not_yours() };
        Ok(Wanted {
            sha: sha.into(),
            name: name.into(),
            run,
            issue,
            hours,
            gpus: given.whole("gpus", 64)? as usize,
            gpu_gb: given.number("gpu_gb", 1000.0)?,
            cpus: given.number("cpus", 1024.0)?,
            memory_gb: given.number("memory_gb", 10_000.0)?,
            image: image.into(),
            data,
            place: if place.is_empty() { "any" } else { place }.into(),
            results: results.trim_end_matches('/').into(),
            form: form.into(),
            waits,
        })
    }

    fn names<T>() -> Result<T> {
        fail("`--image`, `--data` and `--place` are names that `pulsar places` lists")
    }
}

fn not_yours<T>() -> Result<T> {
    fail("a job runs a commit of your own work branch that is on GitHub. Commit, `pulsar push`, then start it")
}

/// The session that asks, in the words of its runner.
pub struct Asker<'a> {
    pub computer: &'a Computer,
    pub repo: &'a str,
    pub url: &'a str,
    pub agent: &'a str,
    /// Whether its role writes code. Others only look.
    pub writes: bool,
    /// The label of each work state in its repository.
    pub labels: BTreeMap<String, String>,
    /// How the names of its own branches begin, such as `agents/pulsar/builder/`.
    pub branches: &'a str,
}

/// The answer to a request for a job.
#[derive(Debug, Serialize)]
pub struct Queued {
    pub id: String,
    pub text: String,
    /// Why no place has room for it now, such as a share that is used up.
    pub waits: Option<String>,
}

impl Asker<'_> {
    fn may_write(&self) -> Result<()> {
        if self.writes { Ok(()) } else { fail("only a session that writes code starts or stops a job") }
    }
}

/// A fault of this computer can name a folder of the person, and a session reads it.
fn told(asker: &Asker, fault: Fault) -> Fault {
    Fault::new(Leaving::here(asker.computer, &routines::full_name(asker.url)).fit(&fault.to_string()))
}

/// Take a job into the queue. `claim` takes its issue for the session, or refuses it.
pub fn start(asker: &Asker, wanted: Wanted, clone: &Clone, github: &Runner, claim: impl FnOnce(u64) -> Result<()>) -> Result<Queued> {
    queue(asker, wanted, clone, github, claim).map_err(|fault| told(asker, fault))
}

fn queue(asker: &Asker, wanted: Wanted, clone: &Clone, github: &Runner, claim: impl FnOnce(u64) -> Result<()>) -> Result<Queued> {
    asker.may_write()?;
    let computer = asker.computer;
    let project = routines::full_name(asker.url);
    if store::active(computer).iter().filter(|job| job.repo == asker.repo && job.place.is_empty()).count() >= QUEUED_MOST {
        return fail(format!("{QUEUED_MOST} jobs of this project wait already: let some end first"));
    }
    is_own_work(clone, &wanted, asker.branches)?;
    let mut job = Job {
        id: store::new_id()?,
        asked: store::now(),
        name: wanted.name,
        run: wanted.run,
        hours: wanted.hours,
        results: wanted.results,
        repo: asker.repo.into(),
        url: asker.url.into(),
        project,
        issue: wanted.issue,
        agent: asker.agent.into(),
        sha: wanted.sha,
        labels: asker.labels.clone(),
        waited_for: wanted.waits,
        wanted: wanted.place,
        gpus: wanted.gpus,
        gpu_gb: wanted.gpu_gb,
        cpus: wanted.cpus,
        memory_gb: wanted.memory_gb,
        image: wanted.image,
        data: wanted.data,
        form: wanted.form,
        note: "waits to be sent".into(),
        told: true,
        ..Job::default()
    };
    let whys = choose::reasons(computer, &job)?;
    if whys.iter().all(|(_, why)| why.is_some()) {
        let whys: Vec<String> = whys.into_iter().filter_map(|(name, why)| Some(format!("{name} {}", why?))).collect();
        let none = || view::places(computer, &job.project).map(|text| text.lines().next().unwrap_or_default().to_string());
        let why = if whys.is_empty() { none()? } else { whys.join(". ") };
        return fail(format!("no place takes this job. {why}"));
    }
    if job.issue != 0 {
        claim(job.issue)?;
    }
    let queued = store::prepare(computer, &job, |file| pack(clone, &job.sha, file))
        .and_then(|()| if job.waited_for { Ok(()) } else { issue::wait_for(github, &mut job) })
        .and_then(|()| store::queue(computer, &job));
    if let Err(fault) = queued {
        store::forget(computer, &job)?;
        if !job.was.is_empty() {
            issue::put_back(github, &job)?; // no job is there that would do it later
        }
        return Err(fault);
    }
    store::look_now(computer);
    let full = no_room(computer, &job).map_err(|fault| told(asker, fault));
    Ok(queued_as(job, full))
}

/// The answer for a job that is in the queue. A fault of `no_room` says nothing against that: a caller that took it for "not
/// started" would take back what the job runs.
fn queued_as(job: Job, full: Result<Option<String>>) -> Queued {
    let waits = format!(", and #{} waits for it. Your work on that issue ends here: record it", job.issue);
    let full = full.unwrap_or_else(|fault| Some(format!("the reason for its wait is not known: {fault}")));
    Queued { text: format!("{} is in the queue{}", job.id, if job.waited_for { "" } else { &waits }), id: job.id, waits: full }
}

/// Why the job waits: no place that could take it has room now. From what is known without a question to a place.
fn no_room(computer: &Computer, job: &Job) -> Result<Option<String>> {
    let mut said = Vec::new();
    for place in choose::candidates(computer, job)? {
        let there = There::new(computer, &place);
        let Some(seen) = there.facts().seen else { return Ok(None) };
        match choose::room(&there, job, &seen) {
            Ok(_) => return Ok(None),
            Err(why) => said.push(there.names(&[])?.clean(&format!("{} {why}", place.name()))),
        }
    }
    Ok((!said.is_empty()).then(|| said.join("; ")))
}

/// Whether the commit is of the session's own pushed work, and has nothing but a folder where the results go.
fn is_own_work(clone: &Clone, wanted: &Wanted, branches: &str) -> Result<()> {
    let tips = clone.git(&["for-each-ref", "--format=%(objectname)", &format!("refs/remotes/origin/{branches}")]).text();
    if !tips.lines().any(|tip| clone.git(&["merge-base", "--is-ancestor", &wanted.sha, tip]).ok) {
        return not_yours();
    }
    let ends = wanted.results.match_indices('/').map(|(at, _)| at).chain([wanted.results.len()]);
    for path in ends.map(|end| &wanted.results[..end]) {
        let there = clone.git(&["ls-tree", &wanted.sha, "--", path]);
        if !there.ok {
            return fail("git could not read this commit");
        }
        if !there.text().is_empty() && !there.text().starts_with("040000 ") {
            return fail(format!("`{path}` is a file or a link in this commit. Name another folder with `--results`"));
        }
    }
    Ok(())
}

/// Write the files of a commit as a tar: what git tracks, and no more. Git gets no settings of the person: a filter of theirs
/// would run here.
fn pack(clone: &Clone, sha: &str, file: &Path) -> Result<()> {
    let mut git = command("git", &["archive", "--format=tar", &format!("--output={}", file.display()), sha], Some(&clone.folder));
    git.envs([("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_CONFIG_NOSYSTEM", "1")]);
    git.env_remove("GIT_CONFIG_COUNT").env_remove("GIT_CONFIG_PARAMETERS");
    let said = end_of(git, None);
    if said.ok { Ok(()) } else { fail(format!("git could not pack this commit: {}", last_line(&said.err))) }
}

/// What a session asks about places and jobs. It asks nothing of GitHub, so it works in a pause too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Places,
    List,
    /// The ids of the jobs of this name, as JSON. A loop finds with it a job whose name it could not note.
    Named(String),
    /// What to do with the job of this name.
    Of(String, OfJob),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfJob {
    Show,
    State,
    Log,
    Result,
    Stop,
    /// What software reads of a job, as JSON.
    Facts,
}

impl Act {
    pub fn read(request: &Value) -> Result<Act> {
        let of_job = match request["act"].as_str() {
            Some("places") => return Ok(Act::Places),
            Some("list") => return Ok(Act::List),
            Some("named") => return Ok(Act::Named(request["id"].as_str().unwrap_or("").into())),
            Some("show") => OfJob::Show,
            Some("state") => OfJob::State,
            Some("log") => OfJob::Log,
            Some("result") => OfJob::Result,
            Some("stop") => OfJob::Stop,
            Some("facts") => OfJob::Facts,
            _ => return fail("a session asks for its places, and lists, shows, reads and stops its jobs"),
        };
        Ok(Act::Of(request["id"].as_str().unwrap_or("").into(), of_job))
    }
}

/// `answers`: the folder that the session reads and cannot write.
pub fn look(asker: &Asker, act: &Act, answers: &Path) -> Result<String> {
    answer(asker, act, answers).map_err(|fault| told(asker, fault))
}

fn answer(asker: &Asker, act: &Act, answers: &Path) -> Result<String> {
    let computer = asker.computer;
    let (id, act) = match act {
        Act::Places => return view::places(computer, &routines::full_name(asker.url)),
        Act::List => {
            let jobs: Vec<Job> = store::every(computer).into_iter().filter(|job| job.repo == asker.repo).collect();
            let lines: Vec<String> = jobs[jobs.len().saturating_sub(LISTED)..].iter().map(view::line).collect();
            return Ok(if lines.is_empty() { "no job yet".into() } else { lines.join("\n") });
        }
        Act::Named(name) => {
            let (jobs, damaged) = store::all(computer);
            let ids: Vec<String> = jobs.into_iter().filter(|job| job.repo == asker.repo && job.name == *name).map(|job| job.id).collect();
            // Nobody can read whose a damaged record is, so without a job that has the name, "none" is not known.
            if ids.is_empty() && !damaged.is_empty() {
                let each: Vec<String> = damaged.iter().map(ToString::to_string).collect();
                return fail(format!("whether a job has this name is not known. {}", each.join(". ")));
            }
            return Ok(serde_json::json!(ids).to_string());
        }
        Act::Of(id, act) => (id, act),
    };
    let Some(job) = store::of_repo(computer, asker.repo, id)? else {
        return fail("this project has no such job: `pulsar job list` shows them");
    };
    match act {
        OfJob::Show => Ok(view::whole(&job)),
        OfJob::State => Ok(job.state.name().into()),
        OfJob::Log => view::log(computer, &job),
        OfJob::Result => hand_over(computer, &job, answers),
        OfJob::Facts => Ok(facts(computer, &job)),
        OfJob::Stop => {
            asker.may_write()?;
            stop(computer, &job, &format!("the {} stopped it", asker.agent))
        }
    }
}

/// Of the file that a job of a loop prints its number into. More is no number.
const NUMBER_BYTES: u64 = 200;

/// The state of a job, what it ran and for which issue, and the file `number` of its results, which went through the cleaning
/// of names like each result.
fn facts(computer: &Computer, job: &Job) -> String {
    let path = job.folder(computer).join("results/number");
    let number = match fs::symlink_metadata(&path) {
        Ok(about) if about.is_file() && about.len() <= NUMBER_BYTES => fs::read_to_string(&path).unwrap_or_default(),
        _ => String::new(),
    };
    let (state, note) = (job.state.name(), plain_line(&job.note));
    serde_json::json!({"state": state, "sha": job.sha, "issue": job.issue, "run": job.run, "number": number, "note": note}).to_string()
}

/// Ask the watcher to end a job.
pub fn stop(computer: &Computer, job: &Job, why: &str) -> Result<String> {
    if !job.state.is_active() {
        return Ok(format!("{} ended already: {}", job.id, job.state.name()));
    }
    store::stop(computer, job, why)?;
    store::look_now(computer);
    Ok(format!("{} is being stopped", job.id))
}

/// The results, beside the working copy: the session reads them there, and no link of the session is in the way.
fn hand_over(computer: &Computer, job: &Job, answers: &Path) -> Result<String> {
    let (from, to) = (job.folder(computer).join("results"), answers.join(format!("job-{}", job.id)));
    if !from.is_dir() || job.files == 0 {
        let runs = if job.state.is_active() { ": it still runs" } else { "" };
        let missing: String = job.missing.iter().map(|why| format!(". Not brought: {why}")).collect();
        return fail(format!("{} has no results here{runs}{missing}", job.id));
    }
    if !to.is_dir() {
        let part = answers.join(format!("job-{}.part", job.id)); // half of them, after a fault, are none
        if part.exists() {
            fs::remove_dir_all(&part).map_err(|error| Fault::at(&part, error))?;
        }
        link_all(&from, &part)
            .and_then(|()| fs::rename(&part, &to))
            .map_err(|error| Fault::new(format!("the results could not be put beside the working copy: {error}")))?;
    }
    let mut said = vec![format!("{} files are in {}. You can read them there: copy what you need.", job.files, to.display())];
    said.extend(job.missing.iter().map(|why| format!("not brought: {why}")));
    Ok(said.join("\n"))
}

/// The same files under a second name: no copy on the disk. `results.rs` lets in plain files and folders alone.
fn link_all(from: &Path, to: &Path) -> std::io::Result<()> {
    DirBuilder::new().mode(0o700).create(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() { link_all(&entry.path(), &to)? } else { fs::hard_link(entry.path(), &to)? }
    }
    Ok(())
}

/// At the end of a session: else the results would stay on the disk with its record.
pub fn put_away(answers: &Path) -> Result<()> {
    for entry in fs::read_dir(answers).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("job-") {
            fs::remove_dir_all(entry.path()).map_err(|error| Fault::at(&entry.path(), error))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_after_the_job_is_queued_leaves_it_queued() {
        let job = Job { id: "j00000001".into(), issue: 5, ..Job::default() };
        let queued = queued_as(job, Err(Fault::new("the words make no pattern")));
        assert!(queued.text.starts_with("j00000001 is in the queue, and #5 waits for it"), "{}", queued.text);
        assert_eq!(queued.waits.as_deref(), Some("the reason for its wait is not known: the words make no pattern"));
    }
}
