//! The desk: a session asks here for what its own token may not do on GitHub, and the runner does it.
//!
//! A session's token writes no code, so no command of a session puts code on GitHub, however it is written. The runner takes
//! each request outside the sandbox, checks it against GitHub and its own clone, and acts with a token that lives for this one
//! request. Whatever goes wrong is an answer: a doubt does nothing.
mod file;
pub mod handover;
mod instruct;
mod supervise;
pub use supervise::{Order, Teams};

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base::messages::Messages;
use base::text::{cut, pattern, plain_line, slug};
use base::{Fault, Result, fail, pause, routines, runs};
use github::Asks;
use github::ask::MESSAGES;
use github::asking::{ANSWERS, runner};
use github::data::{Issue, Pull};
use github::milestones::{self, Only};
use guard::note::Role;
use guard::{Refused, session::runner as memory};
use jobs::asked;
use jobs::names::Leaving;
use serde_json::Value;

use crate::project::{Now, PREFIX, Project, whole_task};
use crate::request::Request;
use crate::{Locks, Name, NotTaken};

mod heard;

/// From one look for requests to the next.
const PAUSE: Duration = Duration::from_millis(100);
/// What one new sign of a lock may take, with its login. No git call to GitHub starts after it. A request can arrive
/// while it runs, and waits for it first: with the 187 seconds of its own fetch, that stays below the 240 seconds that its
/// session waits. The login is not cut: it asks GitHub's API twice, each for 30 seconds at most. So where GitHub's API is that
/// slow, a sign takes 60 seconds at most, and a request behind it can wait 247 seconds in all.
const RENEW: Duration = Duration::from_secs(40);
/// The most characters of one entry in the runner's log. It can quote a request, which may be long.
const LOGGED: usize = 4000;

/// The runner's side for one session.
pub struct Desk<'a> {
    pub(crate) project: &'a Project<'a>,
    /// The working copy, which the session can change at any moment. What the runner keeps of the session lies beside it.
    pub(crate) work: &'a Path,
    pub(crate) can: Role,
    /// `agents/pulsar/<agent>/`.
    pub(crate) mine: String,
    pub locks: Locks<'a>,
    /// The pull request for which a person started this session.
    asked_for: Option<u64>,
    /// The constellation that runs this session, whose texts of the person it hears.
    squad: Option<String>,
    /// What the run of this session is for alone. None: any task.
    only: Option<Only>,
    /// What starts and ends runs, for a supervisor.
    pub(crate) teams: Option<Box<dyn Teams + 'a>>,
    /// The login test of `pulsar verify`, and no session that works.
    trial: bool,
    seen: BTreeSet<String>,
    /// Brings the scratch folder of a task to the session, by the task and how often it was opened again.
    scratch: Option<Box<Bring<'a>>>,
    /// What the answer to the present request also says.
    also: Vec<String>,
    /// The tasks that the present request claimed.
    claimed: Vec<u64>,
    /// [`RENEW`], or what a test puts in its place.
    renewal: Duration,
}

/// It answers where the folder is, and how full.
pub type Bring<'a> = dyn FnMut(u64, u64) -> Result<String> + Send + 'a;

impl<'a> Desk<'a> {
    /// Open it before the session starts: what one that was cut left behind is not done now.
    pub fn open(project: &'a Project<'a>, work: &'a Path, locks: Locks<'a>) -> Result<Desk<'a>> {
        let routine = project.routine;
        let can = Some(routine.text("can")).filter(|can| !can.is_empty()).unwrap_or("code");
        let can = serde_json::from_value(Value::from(can)).map_err(|_| Fault::new(format!("`{can}` is no role of an agent")))?;
        runner::open(work.parent().ok_or_else(|| Fault::at(work, "has no folder above it"))?)?;
        let mine = format!("{PREFIX}{}/", slug(routine.agent().unwrap_or(routine.id())));
        let seen = runner::waiting(work).into_iter().collect();
        Ok(Desk {
            project,
            work,
            can,
            mine,
            locks,
            asked_for: None,
            squad: None,
            only: None,
            teams: None,
            trial: false,
            seen,
            scratch: None,
            also: Vec::new(),
            claimed: Vec::new(),
            renewal: RENEW,
        })
    }

    /// `pulsar review <n>`: it works in the person's own pause too, but it merges nothing then.
    pub fn asked_for(mut self, pull: u64) -> Desk<'a> {
        self.asked_for = Some(pull);
        self
    }

    /// A supervisor sends its teams through this.
    pub fn with_teams(mut self, teams: Box<dyn Teams + 'a>) -> Desk<'a> {
        self.teams = Some(teams);
        self
    }

    /// The session is one of a run for this task or goal alone.
    pub fn only(mut self, only: Only) -> Desk<'a> {
        self.only = Some(only);
        self
    }

    /// Refuse what is not of the one task or goal of this run. `issue` is the task that the request is about, None for none.
    /// The goal of a task is what GitHub says at this moment, and never what the session says.
    pub(crate) fn in_run(&self, issue: Option<u64>) -> Result<()> {
        match self.only {
            None => Ok(()),
            Some(Only::Task(task)) if issue == Some(task) => Ok(()),
            Some(Only::Task(task)) => fail(format!(
                "this run is for task #{task} alone, so nothing of another one is done. Go on with #{task}, or write your report and end"
            )),
            Some(Only::Goal(goal)) => {
                if let Some(number) = issue {
                    let found: Issue = (self.project.hands)()?.github().get(&format!("/issues/{number}"))?;
                    if milestones::of_goal(&found, goal) {
                        return Ok(());
                    }
                }
                fail(format!(
                    "this run is for goal #{goal} alone, so nothing of another goal is done, and nothing with `{}`. Take a task that \
                     `pulsar issues` lists for this goal, or write your report and end",
                    milestones::CRITICAL
                ))
            }
        }
    }

    /// The same for a pull request, by its number. Without a task of its own, GitHub is not asked.
    pub(crate) fn pull_in_run(&self, now: &Now, number: u64) -> Result<()> {
        if self.only.is_none() {
            return Ok(());
        }
        let pull: Pull = now.hands.github().get(&format!("/pulls/{number}"))?;
        self.in_run(whole_task(&pull.head.branch))
    }

    /// The session has a scratch folder for each task.
    pub fn with_scratch(mut self, bring: Box<Bring<'a>>) -> Desk<'a> {
        self.scratch = Some(bring);
        self
    }

    /// The same with a shorter time for a new sign of a lock, for a test.
    pub fn renews_within(mut self, time: Duration) -> Desk<'a> {
        self.renewal = time;
        self
    }

    /// Bring the folder of a task that the session has now. A task of a stranger gets none. A fault is said, and ends nothing.
    pub(crate) fn scratch_of(&mut self, now: &Now, task: u64) {
        let Some(bring) = self.scratch.as_mut() else { return };
        let mut come = || {
            let github = now.hands.github();
            let issue: Issue = github.get(&format!("/issues/{task}"))?;
            if issue.pull_request.is_some() || !now.policy.trusts(issue.user.as_ref()) {
                return Ok(None);
            }
            let events: Vec<Value> = github.all(&format!("/issues/{task}/events"))?;
            bring(task, events.iter().filter(|one| one["event"] == "reopened").count() as u64).map(Some)
        };
        match come() {
            Ok(said) => self.also.extend(said),
            Err(fault) => {
                let why = self.fit(&fault.to_string());
                self.also.push(format!("#{task} has no scratch folder now: {}", why.lines().next().unwrap_or("")));
            }
        }
    }

    /// The login test of `pulsar verify`: it asks what others hold, and for one push that changes nothing.
    pub fn trial(mut self) -> Desk<'a> {
        self.trial = true;
        self
    }

    /// Serve the session until `over`. A request that runs is ended first: a push is not left half done.
    pub fn serve(&mut self, over: &AtomicBool) {
        while !over.load(Ordering::Relaxed) {
            self.look();
            std::thread::sleep(PAUSE);
        }
    }

    /// The lock of the planning round: one planner works at a time, on all computers together.
    pub fn plan(&mut self) -> Result<(), NotTaken> {
        let hands = (self.project.hands)()?;
        self.locks.take(Name::PlanRound, &hands)
    }

    /// The lock of the supervisor: one watches a repository at a time, on all computers together.
    pub fn supervise(&mut self) -> Result<(), NotTaken> {
        let hands = (self.project.hands)()?;
        self.locks.take(Name::Supervisor, &hands)
    }

    /// The lock of the repair of a red target branch: one agent repairs it, on all computers together.
    pub fn repair(&mut self) -> Result<(), NotTaken> {
        let hands = (self.project.hands)()?;
        self.locks.take(Name::Repair, &hands)
    }

    /// The session is over. Its locks are free, and the results of jobs that it read go from the disk. One that was cut keeps its
    /// locks: the agent comes back for its work.
    pub fn end(mut self, was_cut: bool) -> Result<()> {
        let session = self.beside().display().to_string();
        let freed = if was_cut {
            Ok(())
        } else {
            let forgot = base::told::forget(self.project.computer, self.project.routine.repo(), &session);
            self.locks.free(&self.project.hands).and(forgot)
        };
        freed.and(asked::put_away(&self.beside().join(ANSWERS)))
    }

    /// The folder of the runner's own around the working copy.
    pub(crate) fn beside(&self) -> &'a Path {
        self.work.parent().unwrap_or(self.work)
    }

    /// One look: an answer to each new request, and then one new sign of a lock when one is due. So a request waits for one
    /// sign at most, however many locks there are. A panic in one is a fault of the runner, and stops neither the next one
    /// nor the signs.
    pub fn look(&mut self) {
        for name in runner::waiting(self.work) {
            if !self.seen.insert(name.clone()) {
                continue;
            }
            self.also.clear();
            self.claimed.clear();
            let done = catch_unwind(AssertUnwindSafe(|| self.answer(&name)));
            let done =
                done.unwrap_or_else(|_| fail("the runner has a fault of its own. Look at GitHub before you try again: it may be done"));
            let (ok, mut text) = done.map_or_else(|fault| (false, self.fit(&fault.to_string())), |text| (true, text));
            for task in std::mem::take(&mut self.claimed) {
                if ok && let Ok(now) = self.project.open() {
                    self.scratch_of(&now, task);
                }
            }
            // The answer to a job is data that the program reads: nothing is added to it.
            if runner::words(self.work, &name).and_then(|words| Request::read(&words).ok()).is_some_and(|one| one.is_job()) {
                self.also.clear();
            }
            for more in self.also.drain(..).filter(|_| ok) {
                text = if text.is_empty() { more } else { format!("{text}\n{more}") };
            }
            // A full disk ends no later request.
            if let Err(fault) = runner::answer(self.beside(), &name, ok, &text) {
                self.warn(&fault.to_string());
            }
        }
        let (hands, time) = (&self.project.hands, self.renewal);
        let signed = catch_unwind(AssertUnwindSafe(|| self.locks.renew_one(hands, time)));
        if let Ok(Err(why)) = signed {
            self.warn(&format!("the locks: {why}"));
        }
    }

    /// Words about a fault as a session may read them: it can copy them into a public issue. Where they name this computer
    /// or a place, the whole text goes to the runner's log instead.
    pub(crate) fn fit(&self, words: &str) -> String {
        let repository = routines::full_name(self.project.routine.text("url"));
        let said = Leaving::here(self.project.computer, &repository).fit(words);
        if said != words {
            self.warn(words);
        }
        said
    }

    /// An entry of the runner's log. It can quote a session, so a terminal obeys no sign of it, and none of its further
    /// lines begins like one of the runner.
    fn warn(&self, what: &str) {
        let lines: Vec<String> = what.lines().map(plain_line).collect();
        self.project.computer.warn(format!("{}: {}", self.project.routine.id(), cut(&lines.join("\n    "), LOGGED)));
    }

    fn answer(&mut self, name: &str) -> Result<String> {
        let words = runner::words(self.work, name).ok_or_else(|| Fault::new("the request is no plain file, or it is too large"))?;
        let request = Request::read(&words)?;
        if self.trial && !is_trial(&request) {
            return fail("this is the login test of `pulsar verify`, which changes nothing");
        }
        // First of all, because some requests below pass for each role. A supervisor has a list of its own, and nothing else.
        if self.can == Role::Supervise {
            return self.supervises(&request);
        }
        if matches!(
            request,
            Request::Look {}
                | Request::Wait {}
                | Request::Advise { .. }
                | Request::Reply { .. }
                | Request::Note { .. }
                | Request::Report { .. }
                | Request::File { .. }
                | Request::Send { .. }
                | Request::CallBack { .. }
                | Request::Start { .. }
                | Request::Instruct { .. }
                | Request::Order { .. }
        ) {
            return fail("only a `supervise` session does this");
        }
        // It asks nothing of GitHub, so each role may ask it, and in a pause too.
        if let Request::Jobs { act, id } = &request {
            return self.jobs(act, id);
        }
        // The same for this one, whose answer is about the pause.
        if let Request::Goes {} = request {
            return self.goes();
        }
        if let Request::Calls {} = request {
            return self.calls();
        }
        // It reads the runner's own note, so each role may ask it, and in a pause too: who hears a text is decided there.
        if let Request::Heard {} = request {
            return self.heard(false);
        }
        let challenges = matches!(request, Request::Challenge { .. });
        if (self.can == Role::Challenge) != challenges && !request.is_for_all() {
            return fail(if challenges {
                "only a `challenge` session does this"
            } else {
                "a `challenge` session writes one thing: its points, with `pulsar challenge <n> --text <file>`"
            });
        }
        if self.project.is_paused() && !self.works_in_a_pause(&request)? {
            return fail("pulsar is paused here, so nothing goes to GitHub: commit, write your report and end");
        }
        let project = self.project;
        let now = project.open()?;
        match request {
            Request::Push { .. } => self.push(&now, name, &request),
            Request::Pull { branch, title, body } => self.pull(&now, &branch, &title, &body),
            Request::Verdict { number, sha, approve, reason, body } => {
                self.verdict(&now, number, sha.as_deref(), approve, reason.as_deref(), &body)
            }
            Request::Merge { number } => self.merge(&now, number),
            Request::Drop { branch } => self.drop_branch(&now, &branch),
            Request::Comment { number, body } => self.comment(&now, number, &body),
            Request::Challenge { number, body } => self.challenge(&now, number, &body),
            Request::Take { what } => self.take(&now, &what),
            Request::Held {} => self.held(&now),
            Request::Log { run, find } => self.log(&now, run, find.as_deref()),
            Request::Job(words) => self.job(&now, &words),
            Request::Jobs { act, id } => self.jobs(&act, &id),
            Request::Goes {} => self.goes(),
            Request::Calls {} => self.calls(),
            Request::Look {}
            | Request::Wait {}
            | Request::Advise { .. }
            | Request::Reply { .. }
            | Request::Note { .. }
            | Request::Report { .. }
            | Request::File { .. }
            | Request::Send { .. }
            | Request::CallBack { .. }
            | Request::Start { .. }
            | Request::Instruct { .. }
            | Request::Order { .. } => fail("only a `supervise` session does this"),
            Request::Heard {} => self.heard(false),
        }
    }

    /// [`MESSAGES`] or "".
    fn calls(&self) -> Result<String> {
        let messages = Messages::of(self.project.computer, self.project.routine.repo())?;
        Ok(if messages.on { MESSAGES.into() } else { String::new() })
    }

    /// "paused", "stops" or "": what a loop asks before each of its tries. A stop is planned for the run of a whole
    /// constellation, under the id of one of its steps.
    fn goes(&self) -> Result<String> {
        let (computer, routine) = (self.project.computer, self.project.routine);
        if self.project.is_paused() {
            return Ok("paused".into());
        }
        let run = routine.constellation();
        let others = routines::of(computer, routine.repo());
        let same = others.iter().filter(|other| run.is_some() && other.constellation() == run);
        let planned = |id: &str| runs::wish_path(computer, id).exists() || runs::taken_path(computer, id).exists();
        let stops = std::iter::once(routine).chain(same).any(|one| planned(one.id()));
        Ok(if stops { "stops".into() } else { String::new() })
    }

    /// What goes on in a pause. A person who starts a review in their own pause gets its verdict and its comments, and no merge.
    fn works_in_a_pause(&self, request: &Request) -> Result<bool> {
        if self.trial {
            return Ok(is_trial(request));
        }
        let Some(asked) = self.asked_for else { return Ok(false) };
        if !pause::why(self.project.computer, self.project.routine.repo())?.is_empty() {
            return Ok(false);
        }
        Ok(match request {
            Request::Verdict { number, .. } | Request::Comment { number, .. } => *number == asked,
            other => other.is_for_all(),
        })
    }

    // --- what each request must be ---

    pub(crate) fn is_for(&self, roles: &[Role]) -> Result<()> {
        if roles.contains(&self.can) {
            return Ok(());
        }
        let names: Vec<String> = roles.iter().map(|role| format!("`{}`", format!("{role:?}").to_lowercase())).collect();
        fail(format!(
            "a `{}` session does not do this: it is for {} sessions",
            format!("{:?}", self.can).to_lowercase(),
            names.join(" and ")
        ))
    }

    /// Refuse a branch that is no work branch of this very agent, by its whole name.
    pub(crate) fn own_branch(&self, now: &Now, branch: &str) -> Result<()> {
        let name = branch.strip_prefix(&self.mine).unwrap_or("");
        let plain = pattern(r"^[A-Za-z0-9_][A-Za-z0-9_.-]*$").is_match(name) && !name.contains("..") && !name.ends_with(['.', '\n']);
        if plain && !name.ends_with(".lock") && !now.is_shut(branch) {
            return Ok(());
        }
        let (mine, shown) = (&self.mine, branch.escape_debug().take(100).collect::<String>());
        fail(format!(
            "you push only to your own work branches, `{mine}<name>`, not to `{shown}`. Make one: `git switch -c {mine}issue-<n>`"
        ))
    }

    /// Take the lock. Another one has it, or nobody knows: both are a no.
    pub(crate) fn lock(&mut self, now: &Now, name: Name) -> Result<()> {
        match name {
            Name::Issue(issue) => self.in_run(Some(issue))?,
            Name::Pull(number) => self.pull_in_run(now, number)?,
            _ => {}
        }
        self.locks.take(name, &now.hands).map_err(|why| match why {
            NotTaken::Taken(why) => Fault::new(why),
            NotTaken::Unknown(fault) => Fault::new(format!("it is not known who works on it, so leave it for now. {fault}")),
        })
    }

    /// An issue that this session may change: of a trusted person, free or its own, and within `max_tasks`. True when it is a new
    /// task of the session.
    pub(crate) fn claim(&mut self, now: &Now, issue: u64) -> Result<bool> {
        memory::trusted_issue(self.work, now.hands.github(), issue, true).map_err(no)?;
        now.not_begun(&self.mine, issue)?;
        now.not_ordered_behind(issue)?;
        self.lock(now, Name::Issue(issue))?;
        let new = memory::count_task(self.work, now.hands.github(), issue).map_err(no)?;
        self.claimed.push(issue);
        Ok(new)
    }
}

impl Now<'_> {
    /// Refuse a task that waits by a person's order.
    pub(crate) fn not_ordered_behind(&self, issue: u64) -> Result<()> {
        let supervised = base::supervisor::Acted::of(self.project.computer, self.project.routine.repo())?;
        let first = github::order::held_behind(self.hands.github(), &self.policy, issue, &supervised.before(issue))?;
        if first.is_empty() {
            return Ok(());
        }
        let (first, whose) = (github::order::numbers(&first), github::order::whose(&supervised, [issue]));
        fail(format!("#{issue} waits: {first} goes first by {whose}. Take another one"))
    }
}

pub(crate) fn no(why: Refused) -> Fault {
    Fault::new(why.to_string())
}

fn is_trial(request: &Request) -> bool {
    match request {
        Request::Held {} => true,
        Request::Push { sha, dry, .. } => *dry && sha.is_empty(),
        _ => false,
    }
}
