//! `pulsar page-look`, which a timer starts each minute: one look at the state repository for each repository of this computer
//! that is on the page. While somebody waits, it looks each few seconds and stays, because the turns of the talks are threads
//! in it.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base::messages::Messages;
use base::repository::Clone as Cached;
use base::text::json;
use base::{Computer, Fault, Result, computer, fail, files, pause, routines, trouble};
use github::{Gh, Policy};
use jobs::{asked, store, view};
use page::setup::Setup;
use page::statebox::{StateBox, Tree};
use page::{PageLock, PageLoop, keep};
use serde_json::json;
use talk::{Talks, Turns};

use crate::in_state::InState;
use crate::{Desk, Offer, planner_soon};

/// Between two looks while somebody waits, in seconds.
const TALK_SECONDS: f64 = 5.0;

/// Between two looks for a message to the person.
const TELL_EVERY: Duration = Duration::from_secs(50);

/// For how long a look stays for a planner that does not start: a pause or a budget can hold it for longer than a process
/// should wait. The answer keeps waiting, and a later look starts its planner.
const PLANNER_STAYS: Duration = Duration::from_secs(3600);

/// One look, or many while a talk is open. Nothing to do when the page is not set up here and nothing was asked for at this
/// computer, or when another look runs.
pub fn page_look(computer: &Arc<Computer>) -> Result<()> {
    let mut setup = read_setup(computer)?;
    let shown = |setup: &Option<Setup>| setup.as_ref().map_or_else(Vec::new, Setup::repos);
    if shown(&setup).is_empty() && apart_from(computer, &shown(&setup)).is_empty() && messaged(computer).is_empty() {
        return Ok(());
    }
    let Some(alone) = PageLock::hold(computer, false)? else { return Ok(()) };
    let began = installed(computer);
    let seconds = computer::variable("PULSAR_TALK_LOOK").and_then(|seconds| seconds.parse().ok()).unwrap_or(TALK_SECONDS);
    let mut tended = Tended { computer: Arc::clone(computer), alone: &alone, turns: Turns::default() };
    let mut page = None;
    let stays = Instant::now();
    let mut told: Option<Instant> = None;
    loop {
        if told.is_none_or(|last| last.elapsed() >= TELL_EVERY) {
            told = Some(Instant::now());
            for repo in messaged(computer) {
                let sent = page::messages::tend(computer, &repo);
                tended.apart(&repo, "messages", "The message to your phone did not go", sent);
            }
        }
        // First the repositories with no phone page: GitHub holds none of this up.
        let mut here = false;
        for repo in apart_from(computer, &shown(&setup)) {
            let planner = planner_waits(computer, &repo) && stays.elapsed() < PLANNER_STAYS;
            here |= page::Work::tend(&mut tended, &repo) | planner;
        }
        let mut look = |tended: &mut Tended| -> Result<bool> {
            let Some(setup) = setup.as_ref().filter(|setup| !setup.repos().is_empty()) else { return Ok(false) };
            if page.is_none() {
                page = Some(PageLoop::of(computer, setup, &alone)?);
            }
            let near = match &mut page {
                Some(page) => page.once(setup, tended)?,
                None => false,
            };
            keep::renew_site(computer)?;
            keep::check_page(computer)?;
            files::remove(&outage(computer))?;
            Ok(near)
        };
        // A turn that ends while the look runs may not be in the state yet, so one more look comes.
        let ran = tended.turns.any_runs();
        let near = match look(&mut tended) {
            Ok(near) => near,
            // GitHub does not answer, most often. The page cannot say why it gets old: `pulsar doctor` does.
            Err(fault) => {
                files::write_whole(&outage(computer), &json(&json!({"why": fault.first_line()})))?;
                if !tended.turns.any_runs() {
                    return fail(format!("the control page: {}", fault.first_line()));
                }
                // The session of the talk runs in this process: an end here would end it too.
                computer.warn(format!("the control page: {}. It tries again, because an interview runs", fault.first_line()));
                true
            }
        };
        // An update replaced this program: the timer starts the new one, once no turn of a talk would end with this one.
        if !tended.turns.any_runs() && (!(near || here) || (!ran && installed(computer) != began)) {
            return Ok(());
        }
        std::thread::sleep(Duration::try_from_secs_f64(seconds).unwrap_or(Duration::from_secs(5)));
        setup = read_setup(computer)?.or(setup);
    }
}

/// The linked repositories whose switch for messages is on.
fn messaged(computer: &Computer) -> Vec<String> {
    let mut repos = linked(computer);
    repos.retain(|repo| Messages::of(computer, repo).is_ok_and(|messages| messages.on));
    repos
}

fn linked(computer: &Computer) -> Vec<String> {
    let mut repos: Vec<String> = routines::all(computer).iter().map(|routine| routine.repo().to_string()).collect();
    repos.sort();
    repos.dedup();
    repos
}

/// The linked repositories that the phone page does not show, and in which something waits for this computer.
fn apart_from(computer: &Computer, shown: &[String]) -> Vec<String> {
    let mut repos = linked(computer);
    repos.retain(|repo| !shown.contains(repo) && waits(computer, repo));
    repos
}

/// Whether a talk or a planner waits in this repository, so that a look has something to do.
pub(crate) fn waits(computer: &Computer, repo: &str) -> bool {
    let talks = computer.state.join("page").join(repo).join("talks");
    !files::with_ending(&talks, "json").is_empty() || planner_waits(computer, repo)
}

/// An answer that no planner took yet, however old it is. A pause holds it.
fn planner_waits(computer: &Computer, repo: &str) -> bool {
    let note = files::note(&computer.state.join("page").join(repo).join("planner.json"));
    note.get("since").is_some_and(serde_json::Value::is_number) && !pause::on(computer, repo)
}

fn read_setup(computer: &Computer) -> Result<Option<Setup>> {
    Setup::read(computer).map_err(|fault| Fault::new(format!("the control page: {fault}")))
}

/// What the link of the installed program names now.
fn installed(computer: &Computer) -> Option<PathBuf> {
    computer.installed().canonicalize().ok()
}

fn outage(computer: &Computer) -> PathBuf {
    computer.state.join("page/outage.json")
}

/// What the loop does for each repository, beside its state.
struct Tended<'a> {
    computer: Arc<Computer>,
    alone: &'a PageLock,
    turns: Turns,
}

impl Tended<'_> {
    fn talks(&self, repo: &str) -> Result<Talks> {
        Ok(Talks::of(&self.computer, repo, &routines::address_of(&self.computer, repo)?))
    }

    /// Do one step for a repository. A fault becomes a line on its page, and the others go on.
    fn apart<T>(&self, repo: &str, key: &str, what: &str, step: Result<T>) -> Option<T> {
        let said = step.as_ref().err().map_or_else(String::new, |fault| format!("{what}: {}", fault.first_line()));
        if let Err(fault) = trouble::note(&self.computer, repo, key, &said, None) {
            self.computer.warn(format!("pulsar: {repo}: the page cannot tell of a trouble: {fault}"));
        }
        step.ok()
    }
}

impl page::Work for Tended<'_> {
    fn requests(&mut self, repo: &str, state: &StateBox, tree: &Tree, folder: &str) -> Result<(Vec<String>, bool)> {
        let computer = &*self.computer;
        let url = routines::address_of(computer, repo)?;
        let clone = Cached::open(computer, repo, &url)?;
        let policy = Policy::accepted(computer, &Gh::at(&clone.folder), &clone)?;
        let offers = |harness: &str| offer(computer, repo, harness);
        let talks = self.talks(repo)?;
        let desk = Desk { computer, repo, policy: &policy, offers: &offers, talks: &talks };
        let handled = desk.handle(self.alone, &InState { state, tree }, folder)?;
        Ok((handled.gone, handled.github))
    }

    fn tend(&mut self, repo: &str) -> bool {
        let jobs: Arc<dyn talk::Jobs> = Arc::new(JobsHere { computer: Arc::clone(&self.computer), repo: repo.into() });
        let looked = self.talks(repo).and_then(|talks| talks.look(&mut self.turns, &jobs));
        let near = self.apart(repo, "talks", "A talk with an agent does not go on", looked) == Some(true);
        let planned = planner_soon(&self.computer, repo);
        self.apart(repo, "planner", "Your answer waits, because the planner did not start", planned);
        near
    }
}

/// What a coding agent offers here now, or why it is not ready.
pub(crate) fn offer(computer: &Computer, repo: &str, harness: &str) -> Result<Offer> {
    let found = page::available(computer, repo)?;
    let texts = |of: &serde_json::Value, key: Option<&str>| {
        let all = of.as_array().into_iter().flatten();
        all.filter_map(|one| key.map_or(one, |key| &one[key]).as_str().map(str::to_string)).collect()
    };
    let agent = found["agents"].as_array().into_iter().flatten().find(|agent| agent["id"] == harness);
    match agent {
        Some(agent) if agent["ready"] == true => {
            Ok(Offer { models: texts(&agent["models"], Some("id")), efforts: texts(&agent["efforts"], None) })
        }
        _ => {
            let why = agent.and_then(|agent| agent["why_not"].as_str()).filter(|why| !why.is_empty());
            fail(format!("{harness} is not ready on this computer{}.", why.map_or_else(String::new, |why| format!(": {why}"))))
        }
    }
}

/// The jobs of one project on this computer, for a talk about one of them.
struct JobsHere {
    computer: Arc<Computer>,
    repo: String,
}

impl JobsHere {
    fn job(&self, id: &talk::Id) -> Result<Option<store::Job>> {
        store::of_repo(&self.computer, &self.repo, &id.to_string())
    }
}

impl talk::Jobs for JobsHere {
    fn find(&self, id: &talk::Id) -> Result<Option<talk::Job>> {
        let Some(job) = self.job(id)? else { return Ok(None) };
        Ok(Some(talk::Job {
            facts: page::job_facts(&self.computer, &job)?,
            record: view::whole(&job),
            log: view::log(&self.computer, &job)?,
            active: job.state.is_active(),
        }))
    }

    fn clean(&self, id: &talk::Id, text: &str) -> Result<String> {
        let Some(job) = self.job(id)? else { return fail("This job is not on this computer any more.") };
        page::job_text(&self.computer, &job, text)
    }

    fn stop(&self, id: &talk::Id) -> Result<()> {
        let Some(job) = self.job(id)? else { return fail("This job is not on this computer any more.") };
        asked::stop(&self.computer, &job, "the person asked for it on the page").map(drop)
    }
}
