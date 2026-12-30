//! A request of the person at this computer. It has the same body as one of the phone page, is read by the same code and does
//! the same act. What differs is who says who asks: the phone's request passes the seal and GitHub's record of the push, and
//! here the caller is a program that the person started. No agent's session gets through, and nothing waits for GitHub, the
//! page's loop or a talk.
use std::fs::File;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use base::github::answered;
use base::programs::end_of;
use base::repository::Clone as Cached;
use base::{Computer, Fault, computer, files, routines};
use github::{Gh, Policy};
use jiff::Timestamp;
use serde_json::Value;
use talk::Talks;

use crate::book::Outcome;
use crate::handle::{Claim, HERE, STOPPED, outcome};
use crate::page_loop::{offer, waits};
use crate::shape::{Act, Id, Prefer};
use crate::{Desk, No, Request};

/// How long GitHub has to say who this computer's login is, and then how long the act may take, in seconds. So an act that
/// needs GitHub ends within their sum.
const HELLO_SECONDS: u64 = 10;
const ACT_SECONDS: f64 = 60.0;

/// Do a request of the person at this computer in the linked repository `repo`, and say what came of it. The result stands in
/// "Last requests" too. A request with the same id runs once: a later caller hears what came of the first.
pub fn local_request(computer: &Computer, repo: &str, body: &[u8]) -> Result<String, No> {
    if computer::in_session_of_an_agent() {
        return No::because("No agent's session can do this: it is for the person at this computer.");
    }
    if !routines::all(computer).iter().any(|routine| routine.repo() == repo) {
        return No::because("No repository of this name is linked on this computer.");
    }
    let given = serde_json::from_slice::<Value>(body).ok().and_then(|body| Id::of(body.get("id")?.as_str()?));
    let id = given.or_else(|| Id::of("00000000-0000-0000-0000-000000000000")); // then `read` says what is wrong
    let Some(id) = id else { return No::because("The request has no valid id.") };
    let now = Timestamp::now();
    let request = Request::read(body, &id, now, now)?;
    let here = Arc::new(computer.without_github());
    let at = At::of(&here, repo)?;
    let claim = at.on(&Policy::default(), |desk| {
        desk.sweep()?;
        desk.claim(&id, request.kind)
    })?;
    match claim {
        Claim::Done => before(&here, repo, &id),
        Claim::Running => No::because("This request runs already. Its result comes in Last requests."),
        Claim::Stopped(claim) => at.end(&id, request.kind, claim, HERE, No::because(STOPPED)),
        Claim::New(claim) if needs_github(&request.act) => at.with_github(id, request, claim),
        Claim::New(claim) => {
            let (end, _) = at.on(&Policy::default(), |desk| desk.run(&request, HERE));
            let end = at.go_on(&id, end);
            at.end(&id, request.kind, claim, HERE, end)
        }
    }
}

/// Whether the act reads or writes on GitHub. A new act does not compile until it stands here.
fn needs_github(act: &Act) -> bool {
    match act {
        Act::Answer { .. }
        | Act::AskAbout { .. }
        | Act::TaskLine { .. }
        | Act::Rank { .. }
        | Act::MilestoneClose { .. }
        | Act::MilestoneDue { .. }
        | Act::MilestoneWay { .. }
        | Act::TakeBack { .. }
        | Act::TalkCreate { .. }
        // A start for one task, or one that stays, is looked at before it begins.
        | Act::RestlessStay { .. }
        | Act::RestlessTask { .. }
        | Act::Team { .. }
        | Act::AdviceBack { .. } => true,
        // A text and a sent team or a start are of this computer alone. An order and a filed task are on GitHub.
        Act::LineBack { line } => line.starts_with(['o', 's', 'f']),
        Act::Restless { prefer, .. } | Act::Another { prefer, .. } => matches!(prefer, Prefer::Milestone(_)),
        Act::Pause
        | Act::Resume
        | Act::Set { .. }
        | Act::RunOnce { .. }
        | Act::Stop { .. }
        | Act::StopRound { .. }
        | Act::StopUndo { .. }
        | Act::Messages { .. }
        | Act::WriteToWatch { .. }
        | Act::CopyStop { .. }
        | Act::ConstellationAdd { .. }
        | Act::ConstellationAgents { .. }
        | Act::ConstellationRemove { .. }
        | Act::ConstellationBack { .. }
        | Act::TalkStart { .. }
        | Act::TalkAnswer { .. }
        | Act::TalkCancel { .. }
        | Act::JobStop { .. }
        | Act::JobAsk { .. }
        | Act::NewsClose { .. }
        | Act::SupervisorOff { .. } => false,
    }
}

/// What came of a request that was done before, as the notes for the page have it.
fn before(computer: &Computer, repo: &str, id: &Id) -> Result<String, No> {
    let text = files::text(&computer.state.join("page").join(repo).join("results.json"))?.unwrap_or_default();
    let rows = serde_json::from_str::<Vec<Value>>(&text).unwrap_or_default();
    match rows.iter().rev().find(|row| row["id"] == **id) {
        Some(row) => {
            let said = row["text"].as_str().unwrap_or_default().to_string();
            if row["ok"] == true { Ok(said) } else { Err(No(said)) }
        }
        None => No::because("This request was done before."),
    }
}

/// Where a request at this computer is done.
struct At {
    computer: Arc<Computer>,
    repo: String,
    talks: Talks,
}

impl At {
    fn of(computer: &Arc<Computer>, repo: &str) -> Result<At, No> {
        let talks = Talks::of(computer, repo, &routines::address_of(computer, repo)?);
        Ok(At { computer: Arc::clone(computer), repo: repo.into(), talks })
    }

    /// `policy` names nobody for an act that asks nobody.
    fn on<T>(&self, policy: &Policy, work: impl FnOnce(&Desk) -> T) -> T {
        let offers = |harness: &str| offer(&self.computer, &self.repo, harness);
        work(&Desk { computer: &self.computer, repo: &self.repo, policy, offers: &offers, talks: &self.talks })
    }

    fn end(&self, id: &Id, kind: &str, claim: File, login: &str, end: Result<String, No>) -> Result<String, No> {
        let outcome: Outcome = outcome(id, None, end.clone(), login, kind);
        self.on(&Policy::default(), |desk| desk.finish(id, Some(outcome), Some(claim)))?;
        end
    }

    /// Start a look for what the act left to do: a turn of a talk, or a planner. A repository with no phone page has no timer
    /// that would.
    fn go_on(&self, id: &Id, end: Result<String, No>) -> Result<String, No> {
        if !waits(&self.computer, &self.repo) {
            return end;
        }
        match (end, routines::start_apart(&self.computer, &format!("look-{id}"), &["page-look"])) {
            (Ok(said), Err(fault)) => Ok(format!("{said} What follows from it did not start: {}", fault.first_line())),
            (end, _) => end,
        }
    }

    /// GitHub is asked first, so that a silent one changes nothing. A stall after that leaves the act going on in a thread, and
    /// the person hears so in a fixed time.
    fn with_github(self, id: Id, request: Request, claim: File) -> Result<String, No> {
        let login = match self.login() {
            Ok(login) => login,
            Err(fault) => {
                let why = format!("GitHub does not answer, so nothing was done. Send it again. ({})", fault.first_line());
                return self.end(&id, request.kind, claim, HERE, No::because(why));
            }
        };
        let (to, from) = mpsc::channel();
        let act = move || {
            let base = self.computer.state.join("repos").join(&self.repo).join("base");
            let policy =
                Cached::as_fetched(&self.computer, &self.repo).and_then(|clone| Policy::accepted(&self.computer, &Gh::at(base), &clone));
            let end = match policy {
                Ok(policy) => self.on(&policy, |desk| desk.run(&request, &login).0),
                Err(fault) => Err(fault.into()),
            };
            let end = self.go_on(&id, end);
            let _ = to.send(self.end(&id, request.kind, claim, &login, end)); // nobody waits after the time is over
        };
        std::thread::Builder::new().spawn(act).map_err(|error| Fault::new(format!("the request did not start: {error}")))?;
        let wait = computer::variable("PULSAR_GITHUB_WAIT").and_then(|seconds| seconds.parse().ok()).unwrap_or(ACT_SECONDS);
        from.recv_timeout(Duration::try_from_secs_f64(wait).unwrap_or(Duration::from_secs(60)))
            .unwrap_or_else(|_| No::because("GitHub answers too slowly. Pulsar goes on with it, and its result comes in Last requests."))
    }

    /// The login of this computer's `gh`, which its words on GitHub go out with.
    fn login(&self) -> base::Result<String> {
        let base = self.computer.state.join("repos").join(&self.repo).join("base");
        let said = answered(end_of(base::github::gh(Some(&base), &["user"]), Some(HELLO_SECONDS)))?;
        let user: Value = serde_json::from_slice(&said.out).unwrap_or_default();
        user["login"].as_str().map(str::to_string).ok_or_else(|| Fault::new("GitHub named no login"))
    }
}
