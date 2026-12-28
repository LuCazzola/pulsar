//! The teams of a supervisor: what the runner does for `send`, `call-back` and `start`.
//!
//! It starts no run in a way of its own. A team is the person's `pulsar restless --task`, started apart, and a squad that
//! starts again is the person's `pulsar run`. So each passes what each run passes. What is checked here first is what the
//! supervisor has to hear at once.
use base::repository::Clone;
use base::supervisor::{Acted, Sent, Started, Team};
use base::text::{plain_line, slug};
use base::{Computer, Fault, Result, Routine, consent, fail, local, pause, routines, runs};
use desk::desk::handover::{Handover, hand_over};
use desk::desk::{Order, Teams};
use desk::{Hands, Project};
use github::api::Api;
use github::app::{App, Role};
use github::board;
use github::labels::Labels;
use github::milestones::Only;
use github::struggles::Here;
use github::{Gh, Policy};
use jiff::Timestamp;

use super::{goal, task, team};
use crate::preflight;

/// How many teams run at once, where the person set no other number.
const TEAMS: u64 = 2;

pub(crate) struct Sender<'a> {
    computer: &'a Computer,
    repo: String,
}

impl<'a> Sender<'a> {
    pub(crate) fn new(computer: &'a Computer, repo: &str) -> Sender<'a> {
        Sender { computer, repo: repo.into() }
    }

    fn constellation(&self, name: &str) -> Result<Routine> {
        let id = format!("{}-{}", self.repo, slug(name));
        let there = routines::of(self.computer, &self.repo).into_iter().find(|routine| routine.id() == id);
        match there.filter(|routine| routine.constellation().is_some() && routine.copy().is_none()) {
            Some(routine) => Ok(routine),
            None => fail(format!("there is no squad `{name}` here")),
        }
    }

    /// The routine by which a team is checked: the squad, or the first of its agents, which holds no task yet.
    fn routine_of(&self, order: &Order) -> Result<Routine> {
        if !order.squad.is_empty() {
            return self.constellation(&order.squad);
        }
        let all = routines::of(self.computer, &self.repo);
        let find = |name: &String| all.iter().find(|routine| routine.copy().is_none() && routine.agent() == Some(name));
        for name in &order.agents {
            if name == "supervisor" || find(name).is_none() {
                return fail(format!("there is no agent `{name}` for a team: a team holds no supervisor"));
            }
        }
        match order.agents.first().and_then(find) {
            Some(routine) => Ok(routine.clone()),
            None => fail("a team needs an agent"),
        }
    }

    fn not_paused(&self) -> Result<()> {
        if pause::on(self.computer, &self.repo) {
            return fail("pulsar is paused here, so nothing starts");
        }
        Ok(())
    }

    /// Refuse where #559 says that more hands do not help, with the cause.
    fn hands_help(&self, routine: &Routine, task: u64) -> Result<()> {
        let (computer, repo) = (self.computer, self.repo.as_str());
        let clone = Clone::open(computer, repo, routine.text("url"))?;
        let gh = Gh::at(&clone.folder);
        let policy = Policy::accepted(computer, &gh, &clone)?;
        let here = Here::of(computer, repo);
        let labels = Labels::of(&clone.folder)?;
        let found = board::read(&gh, &policy, &labels, &Default::default(), Some(&here), Timestamp::now())?;
        let asks = found.questions.iter().any(|one| one.number == task).then(|| "an open question".to_string());
        let cause = found.struggles.into_iter().filter(|one| one.task == Some(task)).find_map(|one| one.no_help);
        match asks.or(cause) {
            Some(cause) => fail(format!("more hands do not help #{task}: {cause}")),
            None => Ok(()),
        }
    }

    /// A task that another squad began goes to the builder of `squad` first: two squads never hold one task.
    fn take_over(&self, squad: &Routine, order: &Order) -> Result<()> {
        let (computer, repo) = (self.computer, self.repo.as_str());
        // A goal has no task to hand over: a team for it takes what is free.
        let Some(issue) = order.target.task() else { return Ok(()) };
        let members = routines::members(computer, squad)?;
        let clone = Clone::open(computer, repo, squad.text("url"))?;
        let branches = clone.git(&["for-each-ref", "--format=%(refname:lstrip=3)", "refs/remotes/origin/agents/pulsar/"]);
        if !branches.ok {
            return fail(format!("the branches of the agents are not known: {}", branches.err));
        }
        let ours = |agent: &str| members.iter().any(|member| member.agent().is_some_and(|one| slug(one) == agent));
        let ending = format!("/issue-{issue}");
        let held = branches.text().lines().any(|branch| {
            branch.strip_suffix(&ending).and_then(|rest| rest.strip_prefix("agents/pulsar/")).is_some_and(|agent| !ours(agent))
        });
        if !held {
            return Ok(());
        }
        let Some(builder) = members.iter().find(|member| member.text("can") == "code") else {
            return fail(format!("#{issue} was begun by another squad, and `{}` has no builder to take it over", order.squad));
        };
        let url = builder.text("url");
        let settings = consent::accepted_config(computer, &clone)?;
        let app = App::of(computer, repo)?;
        let bot = app.bot(computer, repo, &app.token(Api::here(), url, Role::Code)?)?;
        let hands = Box::new(|| Hands::open(computer, repo, url));
        let me = base::github::me(&clone.folder);
        let project = Project { computer, routine: builder, settings: &settings, protected: &[], bot, me, hands };
        hand_over(&project, &Handover { issue, squad: &order.squad, why: &order.why })?;
        Ok(())
    }

    /// The teams that the supervisor sent and that have not ended.
    fn going<'s>(&self, sent: &'s Sent) -> Result<Vec<&'s Team>> {
        let mut going = Vec::new();
        for one in &sent.teams {
            if one.goes(self.computer)? {
                going.push(one);
            }
        }
        Ok(going)
    }
}

/// Whether the runner itself noted this end. A session's words stand in the summary of a run too, each line of them behind
/// the name of its agent, so only a line that begins as the runner's own counts.
fn noted(summary: &str, end: &str) -> bool {
    summary.lines().any(|line| {
        let own = line.strip_prefix("the restless run").and_then(|rest| rest.split_once("ended: "));
        own.map_or(line, |(_, why)| why).starts_with(end)
    })
}

impl Teams for Sender<'_> {
    fn send(&self, order: &Order) -> Result<String> {
        let (computer, repo) = (self.computer, self.repo.as_str());
        let (number, goal) = match order.target {
            Only::Task(task) => (task, 0),
            Only::Goal(goal) => (0, goal),
        };
        if goal == 0 {
            task::is_a_number(number)?;
        }
        let who = if order.squad.is_empty() { order.agents.join(",") } else { order.squad.clone() };
        Sent::change(computer, repo, |sent| {
            let same = |one: &&Team| {
                let asked = one.watch == order.watch && (one.task, one.goal) == (number, goal) && one.who == who;
                asked && one.why == order.why && one.done == order.done && !one.never_started()
            };
            if let Some(one) = sent.teams.iter().find(same) {
                return Ok(format!("this was done already: it is team {}", one.id));
            }
            let most = local::read(computer, repo)?.supervisor_teams.unwrap_or(TEAMS);
            let going = self.going(sent)?;
            // Also one that has not said yet that it runs: GitHub and the locks know nothing of it.
            if let Some(one) = going.iter().find(|one| (one.task, one.goal) == (number, goal) || one.who == who) {
                return fail(format!("team {} is on {} with {}: wait for its end, or call it back", one.id, one.target(), one.who));
            }
            if going.len() as u64 >= most {
                return fail(format!("{most} teams of yours run at once at most: wait for one to end, or call one back"));
            }
            self.not_paused()?;
            let routine = self.routine_of(order)?;
            if goal == 0 {
                self.hands_help(&routine, number)?;
            }
            team::limits(computer, &routine, "no team")?;
            if order.squad.is_empty() {
                if goal == 0 {
                    task::may_start(computer, &routine, number)?;
                } else {
                    goal::may_send(computer, &routine, goal)?;
                }
            } else {
                if !preflight::may_start(computer, &routine)? {
                    return fail(format!("{who} cannot start: `pulsar logs` says why"));
                }
                if runs::active(computer, &routine)?.is_some() {
                    return fail(format!("{who} runs already: send agents with `--team`, or another squad"));
                }
                if goal == 0 {
                    task::is_fit(computer, &routine, number)?;
                    self.take_over(&routine, order)?;
                    task::may_start(computer, &routine, number)?;
                } else {
                    goal::may_send(computer, &routine, goal)?;
                }
            }
            let id = sent.teams.iter().map(|one| one.id).max().unwrap_or(0).saturating_add(1);
            let hours = order.hours.to_string();
            let only = if goal == 0 { format!("--task={number}") } else { format!("--only-goal={goal}") };
            let sent_as = format!("--sent={id}");
            let team = format!("--team={who}");
            let mut words = vec!["restless"];
            words.push(if order.squad.is_empty() { &team } else { routine.constellation().unwrap_or_default() });
            words.extend(["--repo", repo, "--hours", &hours, &only, &sent_as]);
            // Written before the start: after a cut the same act finds it, and no team runs that nobody knows.
            sent.teams.push(Team {
                id,
                task: number,
                goal,
                who: who.clone(),
                why: order.why.clone(),
                done: order.done.clone(),
                hours: order.hours,
                watch: order.watch,
                sent: Timestamp::now().as_second(),
                ..Team::default()
            });
            sent.keep(computer, repo)?;
            if let Err(fault) = routines::start_apart(computer, &format!("sent-{repo}-{id}"), &words) {
                sent.teams.retain(|one| one.id != id);
                sent.keep(computer, repo)?;
                return Err(fault);
            }
            let target = sent.teams.last().map(Team::target).unwrap_or_default();
            Ok(format!("team {id} goes to {target} for {hours} hours: {who}"))
        })
    }

    fn call_back(&self, id: u64) -> Result<String> {
        let computer = self.computer;
        Sent::change(computer, &self.repo, |sent| {
            let Some(team) = sent.team(id) else {
                return fail(format!("you sent no team {id}: you end no run of the person"));
            };
            if team.ended.is_some() {
                return Ok(format!("team {id} has ended already"));
            }
            if team.never_started() {
                return Ok(format!("team {id} never started"));
            }
            if team.run.is_empty() {
                team.called_back = true;
                team.called = Some(Timestamp::now().as_second());
                return Ok(format!("team {id} ends as soon as it starts"));
            }
            let Some(routine) = team.running(computer)? else { return Ok(format!("team {id} has ended already")) };
            // A stop that the person planned stays theirs.
            let run = routine.id();
            if runs::wish(computer, run)?.is_some() || runs::taken_path(computer, run).exists() {
                return Ok(format!("team {id} ends already"));
            }
            runs::call_back(computer, run)?;
            team.called = Some(Timestamp::now().as_second());
            Ok(format!("team {id} {}", runs::planned_end(computer, run, &runs::active(computer, &routine)?.unwrap_or_default())?))
        })
    }

    fn start(&self, squad: &str) -> Result<String> {
        let (computer, repo) = (self.computer, self.repo.as_str());
        Sent::change(computer, repo, |sent| {
            self.not_paused()?;
            let routine = self.constellation(squad)?;
            let name = plain_line(routine.constellation().unwrap_or_default());
            if runs::active(computer, &routine)?.is_some() {
                return fail(format!("{name} runs already"));
            }
            if !routine.enabled() {
                return fail(format!("the person switched {name} off"));
            }
            let Some(last) = runs::last(computer, routine.id())? else { return fail(format!("{name} never ran here")) };
            let key = format!("{} {}", routine.id(), last.text("started"));
            if sent.started.contains(&key) {
                return Ok(format!("this was done already: {name} was started"));
            }
            let summary = last.text("summary");
            if noted(summary, "stopped by the person") {
                return fail(format!("the person stopped {name}, so only the person starts it again"));
            }
            // These refuse while the reason still holds.
            team::limits(computer, &routine, "nothing")?;
            if !preflight::may_start(computer, &routine)? {
                return fail(format!("{name} cannot start: `pulsar logs` says why"));
            }
            let gone = match last.text("outcome") {
                "budget" => "its budget has room again",
                "preflight-failed" => "what held its start back is gone",
                _ if noted(summary, "the usage limit of its account holds until") => "the usage limit is over",
                _ if noted(summary, "the repository is paused") => "the pause is over",
                _ => {
                    return fail(format!(
                        "{name} did not stop for a reason that is gone: {}",
                        plain_line(summary.lines().next().unwrap_or(""))
                    ));
                }
            };
            sent.started.push(key.clone());
            sent.keep(computer, repo)?;
            // The record comes before the start: the run says in it when it began.
            let number = Acted::change(computer, repo, |acted| {
                let id = acted.starts.iter().map(|one| one.id).max().unwrap_or(0).saturating_add(1);
                let (run, squad, why) = (routine.id().to_string(), name.clone(), gone.to_string());
                let at = Timestamp::now().as_second();
                acted.starts.push(Started { id, run, squad, why, at, since: String::new(), back: None });
                Ok(id)
            })?;
            let words = ["run", routine.id(), &format!("--again={number}")];
            if let Err(fault) = routines::start_apart(computer, &format!("again-{}", routine.id()), &words) {
                sent.started.retain(|one| *one != key);
                sent.keep(computer, repo)?;
                Acted::change(computer, repo, |acted| {
                    acted.starts.retain(|one| one.id != number);
                    Ok(())
                })?;
                return Err(fault);
            }
            Ok(format!("{name} starts again: {gone}"))
        })
    }
}

/// The run of the start with this number begins at `since`: None when it does not, because one runs already. No when the
/// person took the start back before that.
pub(crate) fn again(computer: &Computer, repo: &str, number: u64, since: Option<&str>) -> Result<bool> {
    Acted::change(computer, repo, |acted| {
        let Some(start) = acted.starts.iter_mut().find(|one| one.id == number) else { return Ok(true) };
        // A word that no run has: this start is over, and no other run counts as its.
        start.since = since.unwrap_or("never").into();
        Ok(start.back.is_none())
    })
}

/// The team with this number runs now. No when it was called back before that.
pub(super) fn began(computer: &Computer, repo: &str, id: u64, run: &str, since: &str) -> Result<bool> {
    Sent::change(computer, repo, |sent| {
        let Some(team) = sent.team(id) else { return Ok(true) };
        team.run = run.into();
        team.since = since.into();
        Ok(!team.called_back)
    })
}

pub(super) fn ended(computer: &Computer, repo: &str, id: u64, line: &str) -> Result<()> {
    Sent::change(computer, repo, |sent| {
        if let Some(team) = sent.team(id) {
            // One that the person took back before it began ran nothing, and it was not the supervisor that ended it.
            let line = if team.back.is_some() { line.replace("the supervisor called it back", "you took it back") } else { line.into() };
            team.ended = Some(plain_line(&line));
        }
        Ok(())
    })
}

/// Its command is over. One that noted no end never ran.
pub(super) fn never_began(computer: &Computer, repo: &str, id: u64, fault: Option<&Fault>) -> Result<()> {
    Sent::change(computer, repo, |sent| {
        if let Some(team) = sent.team(id).filter(|team| team.ended.is_none()) {
            let why = fault.map_or("`pulsar logs` says why", Fault::first_line);
            team.ended = Some(plain_line(&format!("it never started: {why}")));
        }
        Ok(())
    })
}
