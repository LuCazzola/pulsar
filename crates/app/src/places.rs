//! The screen Places: what it shows, and what a person does there. Each act is the function that `pulsar place` and
//! `pulsar job stop` call, with the words that they say. The app brings only its questions.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Scope;

use base::computer::in_session_of_an_agent;
use base::{Computer, Fault, Result, fail};
use jobs::place::{self, Connect, Engine, Nickname, Person, Place, Private};
use jobs::reach::Way;
use jobs::there::There;
use jobs::{asked, choose, store, trial};
use serde::Deserialize;
use serde_json::{Value, json};

/// Ended jobs of a place that are still shown, the newest first.
const ENDED_SHOWN: usize = 5;

/// All that the screen can ask for. A request with another word, or with one key more, is refused.
#[derive(Deserialize)]
#[serde(tag = "act", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum Act {
    Add(Box<Add>),
    Test {
        name: String,
        #[serde(default)]
        gpus: String,
        /// What the person typed for a place with the network.
        #[serde(default)]
        typed: String,
    },
    Limit {
        name: String,
        /// `<limit>=<number>`, as `pulsar place limit` takes them.
        limits: Vec<String>,
    },
    Share {
        name: String,
        project: String,
        jobs: String,
        gpu_hours_week: String,
    },
    Remove {
        name: String,
    },
    Stop {
        job: String,
    },
}

/// The form of a new place, as the person filled it in.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Add {
    name: String,
    ssh: String,
    slurm: bool,
    folder: String,
    account: String,
    partition: String,
    qos: String,
    hide: Vec<String>,
    engine: String,
    network: bool,
    images: Vec<String>,
    data: Vec<String>,
    programs: Vec<String>,
    about: String,
    projects: Vec<String>,
    jobs: String,
    hours: String,
    gpus: String,
    typed: String,
}

/// The careful values of the terminal, which the form offers.
impl Default for Add {
    fn default() -> Add {
        let text = String::new;
        Add {
            name: text(),
            ssh: text(),
            slurm: false,
            folder: text(),
            account: text(),
            partition: text(),
            qos: text(),
            hide: Vec::new(),
            engine: text(),
            network: false,
            images: Vec::new(),
            data: Vec::new(),
            programs: Vec::new(),
            about: text(),
            projects: Vec::new(),
            jobs: "1".into(),
            hours: "24".into(),
            gpus: "0".into(),
            typed: text(),
        }
    }
}

impl Act {
    /// Whether it can take as long as a test of a box, which waits in the queue of a cluster.
    fn is_long(&self) -> bool {
        matches!(self, Act::Add(_) | Act::Test { .. })
    }

    /// What the screen calls it while it runs.
    fn title(&self) -> String {
        match self {
            Act::Add(new) => format!("Add {}", new.name),
            Act::Test { name, .. } => format!("Test {name}"),
            _ => String::new(),
        }
    }
}

/// What an act says, line by line. The screen reads it while the act runs.
pub(crate) type Lines = Arc<Mutex<Vec<String>>>;

pub(crate) fn said(lines: &Lines) -> Vec<String> {
    lines.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The lines of an act that ended, with its fault at the end.
pub(crate) fn ended(lines: &Lines, done: Result<()>) -> Vec<String> {
    if let Err(fault) = done {
        lines.lock().unwrap_or_else(PoisonError::into_inner).push(fault.to_string());
    }
    said(lines)
}

/// The long act that runs, or the last one that ran.
struct Work {
    title: String,
    lines: Lines,
    /// None while it runs, then whether it went well.
    ok: Option<bool>,
}

/// The acts of one window. One long act runs at a time.
#[derive(Clone, Default)]
pub(crate) struct Acts(Arc<Mutex<Option<Work>>>);

impl Acts {
    fn held(&self) -> MutexGuard<'_, Option<Work>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether something runs that the end of the app would cut off.
    pub(crate) fn busy(&self) -> bool {
        self.held().as_ref().is_some_and(|work| work.ok.is_none())
    }

    /// A quick act is done at once. A long one starts, and the screen asks for its lines with the state.
    pub(crate) fn begin<'s>(&self, scope: &'s Scope<'s, '_>, computer: &'s Computer, asked: Act) -> Value {
        let lines = Lines::default();
        if !asked.is_long() {
            let done = act(computer, asked, &lines);
            return json!({"ok": done.is_ok(), "lines": ended(&lines, done)});
        }
        {
            // The look and the start are one step: two questions can come at once.
            let mut work = self.held();
            if work.as_ref().is_some_and(|work| work.ok.is_none()) {
                return json!({"ok": false, "lines": ["another test runs: wait for its end"]});
            }
            *work = Some(Work { title: asked.title(), lines: lines.clone(), ok: None });
        }
        let slot = self.clone();
        scope.spawn(move || {
            let done = act(computer, asked, &lines);
            let ok = done.is_ok();
            ended(&lines, done);
            if let Some(work) = slot.held().as_mut() {
                work.ok = Some(ok);
            }
        });
        json!({"ok": true, "started": true})
    }

    /// The screen, with the lines of the act that runs or ran last.
    pub(crate) fn view(&self, computer: &Computer) -> Value {
        // What runs is read first: an act that ended is seen with the places that it left.
        let work = self.held().as_ref().map(|work| json!({"title": work.title, "lines": said(&work.lines), "ok": work.ok}));
        let mut shown = view(computer);
        shown["work"] = json!(work);
        shown
    }
}

/// The person at the screen. Their answers came with the request.
struct AtScreen {
    lines: Lines,
    answers: Mutex<VecDeque<String>>,
}

impl Person for AtScreen {
    fn tell(&self, line: String) {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner).push(line);
    }

    fn ask(&self, _question: &str) -> Option<String> {
        self.answers.lock().unwrap_or_else(PoisonError::into_inner).pop_front()
    }

    /// The app asks for no passphrase, so it starts no sign-in. A place that needs one says so at the next look, with the
    /// command for a terminal.
    fn sign_in(&self, _way: &Way) -> Result<bool> {
        Ok(true)
    }
}

/// Do one act. What it says goes to `lines`, and its fault is the last word of it.
fn act(computer: &Computer, act: Act, lines: &Lines) -> Result<()> {
    if in_session_of_an_agent() {
        return fail("this is for a person: an agent's session changes no place and stops no job");
    }
    let person = |answers: Vec<String>| AtScreen { lines: lines.clone(), answers: Mutex::new(answers.into()) };
    let read = |name: &str| Place::read(computer, &Nickname::new(name)?);
    match act {
        Act::Add(new) => add(computer, *new, lines),
        Act::Test { name, gpus, typed } => trial::run(computer, &person(vec![typed]), &read(&name)?, count(&gpus)?, ""),
        Act::Limit { name, limits } => {
            if limits.is_empty() {
                return fail("no limit was changed");
            }
            place::limit(computer, &person(Vec::new()), &name, &limits)
        }
        Act::Share { name, project, jobs, gpu_hours_week } => {
            let place = read(&name)?;
            // `allow` asks for the limits that are missing before the two of a share, so these must be there.
            if !place.lacks().is_empty() {
                return fail(format!("set the limits `{}` of {name} first", place.lacks().join("`, `")));
            }
            // An empty answer would take the offered number, which this screen did not ask with.
            if jobs.trim().is_empty() || gpu_hours_week.trim().is_empty() {
                return fail("give both numbers: nothing changed");
            }
            let answers = vec![jobs.trim().into(), gpu_hours_week.trim().into()];
            place::allow(computer, &person(answers), &place, project.trim())
        }
        Act::Remove { name } => place::remove(computer, &person(Vec::new()), &name),
        Act::Stop { job } => {
            let found = store::every(computer).into_iter().find(|one| one.id == job);
            let Some(found) = found else { return fail("this computer has no such job") };
            let said = asked::stop(computer, &found, "the person stopped it in the app")?;
            person(Vec::new()).tell(said);
            Ok(())
        }
    }
}

/// A number of GPUs that a test asks for.
fn count(text: &str) -> Result<usize> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(0);
    }
    text.parse().map_err(|_| Fault::new("the GPUs of a test are a whole number, 0 or more"))
}

fn add(computer: &Computer, new: Add, lines: &Lines) -> Result<()> {
    let engine = match new.engine.as_str() {
        "" => None,
        name => {
            let all = [Engine::Bwrap, Engine::Docker, Engine::Podman, Engine::Apptainer];
            Some(all.into_iter().find(|one| one.name() == name).ok_or_else(|| Fault::new("that is no kind of box"))?)
        }
    };
    let number = |text: &str, what: &str| text.trim().parse::<f64>().map_err(|_| Fault::new(format!("`{what}` needs a number above 0")));
    let jobs = new.jobs.trim().parse::<u32>().map_err(|_| Fault::new("`jobs` needs a whole number above 0"))?;
    let asked = Connect {
        name: new.name,
        projects: new.projects,
        slurm: new.slurm,
        private: Private { ssh: new.ssh, folder: new.folder, account: new.account, partition: new.partition, qos: new.qos, hide: new.hide },
        engine,
        network: new.network,
        programs: new.programs,
        images: place::pairs(new.images, "image")?,
        data: place::pairs(new.data, "data")?,
        about: new.about,
        jobs,
        hours: number(&new.hours, "hours")?,
    };
    let person = AtScreen { lines: lines.clone(), answers: Mutex::new(VecDeque::from([new.typed])) };
    place::add(computer, &person, asked, count(&new.gpus)?)
}

/// All that the screen shows. A file of a place holds names of the person's own computers. Only the person reads this,
/// and the screen shows no more of them than `pulsar place list`.
fn view(computer: &Computer) -> Value {
    let (good, bad) = place::every(computer);
    let (jobs, damaged) = store::all(computer);
    let places: Vec<Value> = good.iter().map(|place| one(computer, place, &jobs)).collect();
    let faults: Vec<Value> = bad.iter().map(|(name, why)| json!({"name": name, "why": why.to_string()})).collect();
    let damaged: Vec<String> = damaged.iter().map(Fault::to_string).collect();
    json!({"list": places, "faults": faults, "damaged": damaged})
}

fn one(computer: &Computer, place: &Place, jobs: &[store::Job]) -> Value {
    let there = There::new(computer, place);
    let (name, facts) = (place.name().as_str(), there.facts());
    let limits = place::limits_of(computer, place).unwrap_or_default();
    let limits: Vec<Value> =
        limits.into_iter().map(|one| json!({"name": one.name, "meaning": one.meaning, "value": one.value, "missing": one.lacks})).collect();
    let shares: Vec<Value> = place
        .shares()
        .iter()
        .map(|(project, share)| {
            json!({"project": project, "jobs": share.jobs, "gpu_hours_week": share.gpu_hours_week,
                   "used": choose::gpu_hours(&there, Some(project))})
        })
        .collect();
    let tested = match facts.tested.as_deref() {
        None => "never",
        Some("") => "failed",
        Some(digest) if digest == place.digest() => "passed",
        Some(_) => "changed",
    };
    let here: Vec<&store::Job> = jobs.iter().filter(|job| job.place == name).collect();
    let (active, ended): (Vec<&store::Job>, Vec<&store::Job>) = here.into_iter().partition(|job| job.state.is_active());
    let job = |job: &store::Job| {
        json!({"id": job.id, "name": job.name, "state": job.state.name(), "issue": job.issue, "repo": job.repo,
               "gpus": job.gpus, "asked": job.asked, "active": job.state.is_active(), "note": job.note,
               "stopping": store::stopping(computer, job).is_some()})
    };
    let jobs: Vec<Value> = active.iter().copied().chain(ended.iter().rev().copied().take(ENDED_SHOWN)).map(job).collect();
    let login = facts.away.as_ref().is_some_and(|away| away.login).then(|| format!("pulsar place login {name}"));
    json!({
        "name": name, "kind": place.kind().name(), "engine": place.engine().name(), "network": place.network(),
        "about": place.about(), "state": place::state_of(&there), "why": there.closed_because(), "login": login,
        "limits": limits, "shares": shares, "unallowed": place.unallowed().collect::<Vec<_>>(),
        "used": choose::gpu_hours(&there, None), "active": active.len(), "tested": tested, "verdict": facts.verdict,
        "jobs": jobs,
    })
}
