//! A run for one task: what its start refuses, what the program looks at before each pass, and the one line at its end.
use std::collections::BTreeSet;

use base::lines;
use base::repository::Clone;
use base::routines::agent_in;
use base::runs;
use base::text::slug;
use base::{Computer, Result, Routine, consent, copies, fail};
use desk::hands::Hands;
use desk::locks::{Locks, Name};
use github::data::{Issue, Pull};
use github::milestones::{Only, Preference};
use github::reviews::{Checks, MergeRules, review_of};
use github::{Gh, Policy};
use serde_json::Value;

use crate::look::Wake;
use crate::passes;
use crate::waiting::AZIMUTH;

/// What comes next in the run.
pub(super) enum Next {
    /// The run is over, with the reason.
    End(String),
    /// Nothing for an agent now: what it waits for, in words.
    Wait(String),
    /// Sessions for the task, and how it stands. The same words again say that nothing changed.
    Start(Wake, String),
}

pub(super) fn is_a_number(task: u64) -> Result<()> {
    if (1..1_000_000_000).contains(&task) {
        return Ok(());
    }
    fail(format!("--task is the number of an issue, not {task}"))
}

/// What the sessions of the run hear. The runner holds them to it, and not these words.
pub(super) fn preference(task: u64) -> Preference {
    let words = format!(
        "This run is for task #{task} alone. Take no other task, and decide no other pull request: the runner refuses each one. \
         A red target branch is not yours in this run. When #{task} needs nothing from you, report `nothing to do`."
    );
    Preference { words, only: Some(Only::Task(task)), ..Preference::default() }
}

struct Seen<'a> {
    gh: Gh,
    policy: Policy,
    clone: &'a Clone,
}

impl<'a> Seen<'a> {
    fn of(computer: &Computer, clone: &'a Clone) -> Result<Seen<'a>> {
        let gh = Gh::at(&clone.folder);
        let policy = Policy::accepted(computer, &gh, clone)?;
        Ok(Seen { gh, policy, clone })
    }

    fn fit(&self, task: u64) -> Result<()> {
        let seen = self;
        let issue = seen.issue(task)?;
        if issue.pull_request.is_some() {
            return fail(format!("#{task} is a pull request: name the issue that it is for"));
        }
        if issue.state == "closed" {
            return fail(format!("#{task} is closed: open it again on GitHub, or name another one"));
        }
        if !seen.policy.trusts(issue.user.as_ref()) {
            return fail(format!(
                "#{task} is a stranger's, so no agent works on it: open an issue of your own that says what you want done, and name that one"
            ));
        }
        if seen.is(&issue, "ready-for-human")? {
            return fail(format!("#{task} waits for your answer: answer the question on the issue first, then start again"));
        }
        Ok(())
    }

    fn issue(&self, task: u64) -> Result<Issue> {
        self.gh.get(&format!("/issues/{task}"))
    }

    /// Whether the task has the label of this work state.
    fn is(&self, issue: &Issue, state: &str) -> Result<bool> {
        let labels = lines::labels(self.clone.text(AZIMUTH)?.as_deref());
        let label = labels.get(state).map_or(state, String::as_str);
        Ok(issue.label_names().contains(&label))
    }

    /// The open pull requests of the task that the reviewer decides.
    fn pulls(&self, task: u64) -> Result<Vec<Pull>> {
        let mut pulls: Vec<Pull> = self.gh.all("/pulls?state=open")?;
        pulls.retain(|pull| self.policy.is_reviewed(self.policy.whose(pull)) && task_of(&pull.head.branch) == Some(task));
        Ok(pulls)
    }
}

/// The task of a work branch, `agents/pulsar/<agent>/issue-<n>`, also with words after the number.
fn task_of(branch: &str) -> Option<u64> {
    let name = branch.rsplit_once("/issue-")?.1;
    name.split(|sign: char| !sign.is_ascii_digit()).next()?.parse().ok()
}

/// Refuse what is no open task of a trusted person, or waits for the person.
pub(super) fn is_fit(computer: &Computer, routine: &Routine, task: u64) -> Result<()> {
    let clone = Clone::open(computer, routine.repo(), routine.text("url"))?;
    Seen::of(computer, &clone)?.fit(task)
}

/// Refuse a task that the run could not work on. Each refusal says what to do.
pub(super) fn may_start(computer: &Computer, routine: &Routine, task: u64) -> Result<()> {
    let (repo, url) = (routine.repo(), routine.text("url"));
    let clone = Clone::open(computer, repo, url)?;
    let seen = Seen::of(computer, &clone)?;
    seen.fit(task)?;

    // Another squad: one of its agents holds the task or its pull request now, or has a branch with work for it.
    let members: Vec<String> = routine.names("agents").iter().map(|member| slug(agent_in(member))).collect();
    let pulls = seen.pulls(task)?;
    let of_the_task = |name: Name| name == Name::Issue(task) || pulls.iter().any(|pull| name == Name::Pull(pull.number));
    let ours = |agent: &str| members.iter().any(|member| format!("{repo}-{member}") == agent);
    let hands = Hands::open(computer, repo, url)?;
    for held in Locks::of(computer, repo, "")?.held(&hands)? {
        if held.name.is_some_and(of_the_task) && !(held.here && ours(&held.agent)) {
            return fail(format!("{}: wait until it is free, or stop that run first", held.said));
        }
    }
    let format = "--format=%(refname:lstrip=3)";
    let branches = clone.git(&["for-each-ref", format, "refs/remotes/origin/agents/pulsar/"]);
    if !branches.ok {
        return fail(format!("the branches of the agents are not known: {}", branches.err));
    }
    let text = branches.text();
    let theirs: BTreeSet<&str> = text
        .lines()
        .chain(pulls.iter().map(|pull| pull.head.branch.as_str()))
        .filter(|branch| task_of(branch) == Some(task))
        .filter(|branch| !branch.split('/').nth(2).is_some_and(|agent| members.iter().any(|member| member == agent)))
        .collect();
    match theirs.first() {
        Some(branch) => fail(format!(
            "#{task} was begun by another squad, on `{branch}`: run that squad for it, or delete the branch when its work is not wanted"
        )),
        None => Ok(()),
    }
}

/// One look at the task. It asks GitHub and starts no session.
pub(super) fn look(computer: &Computer, clone: &Clone, routine: &Routine, task: u64) -> Result<Next> {
    let seen = Seen::of(computer, clone)?;
    let issue = seen.issue(task)?;
    if issue.state == "closed" {
        return Ok(Next::End("it is closed".into()));
    }
    if seen.is(&issue, "ready-for-human")? {
        return Ok(Next::End("it waits for the person".into()));
    }
    if seen.is(&issue, "blocked")? {
        return Ok(Next::End("it is blocked: it waits for another task, or for a job".into()));
    }
    let mark = routine.lines().into_iter().map(|line| line.mark).find(|mark| issue.label_names().contains(&mark.as_str()));
    let mark = mark.unwrap_or_default();
    // All that can end a wait is in these words: the labels, and of a pull request its commit, verdict and checks.
    let mut stands = issue.label_names().join(" ");
    // The roles that the task waits for. A pull request with no decision waits for the reviewer, one that was sent back or
    // failed a check for its builder. A result of a line with a mark has no pull request: in review, its challenger is next.
    let mut roles: &[&str] = &["code", "research"];
    let pulls = seen.pulls(task)?;
    if let Some(pull) = pulls.first() {
        let (verdict, checks) = review_of(&seen.gh, &pull.head.sha, &seen.policy)?;
        let number = pull.number;
        stands = format!("{stands} {} {verdict} {checks:?}", pull.head.sha);
        if verdict == "success" && checks != Checks::Failure {
            let rules = MergeRules::of(&consent::accepted_config(computer, clone)?)?;
            if pull.draft || rules.are_the_owners(&seen.gh, pull)? {
                return Ok(Next::End(format!("it waits for the person: #{number} is approved and is theirs to merge")));
            }
            // The list does not say whether it merges. The runner merges none with a conflict: the reviewer sends it back.
            let one: Pull = seen.gh.get(&format!("/pulls/{number}"))?;
            if one.mergeable != Some(false) {
                return Ok(Next::Wait(format!("the merge of #{number}, which is approved")));
            }
            stands.push_str(" conflict");
            roles = &["review"];
        } else if verdict.is_empty() {
            roles = &["review"];
        }
    } else if seen.is(&issue, "in-review")? {
        if mark.is_empty() {
            // A merge closes the task, also between the two looks above. Else no session of this run opens a pull request.
            let why = match seen.issue(task)?.state.as_str() {
                "closed" => "it is closed",
                _ => "it waits for the person: it is in review, and no pull request of it is open",
            };
            return Ok(Next::End(why.into()));
        }
        roles = &["challenge"];
    }

    let parts = passes::only(passes::parts(computer, routine)?, |step, line| {
        roles.contains(&step.text("can")) && line.is_none_or(|line| line.mark == mark)
    });
    if parts.iter().all(|part| part.steps.is_empty()) {
        let who = match roles {
            ["review"] => "review it",
            ["challenge"] => "try to break its result",
            _ => "build it",
        };
        return Ok(Next::End(format!("no agent of this squad can {who}")));
    }
    Ok(Next::Start(Wake { parts, ..Wake::default() }, stands))
}

/// The task, how the run ended, and what its passes cost, on one line. An update keeps `since`, so the cost is the whole run's.
pub(super) fn line(computer: &Computer, routine: &Routine, task: u64, since: &str, why: &str) -> String {
    line_of(computer, routine, &format!("task #{task}"), since, why, "")
}

/// The same for a run for `what`, with what else it says before the cost.
pub(super) fn line_of(computer: &Computer, routine: &Routine, what: &str, since: &str, why: &str, done: &str) -> String {
    let id = routine.id();
    let (mut usd, mut untold) = (0.0, 0);
    for record in runs::of(computer, id).iter().filter_map(|run| runs::record(run).ok().flatten()) {
        if record.text("started") < since {
            continue;
        }
        let sessions = record.table().get("sessions").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        untold += sessions.iter().filter(|session| session["cost_usd"].is_null()).count();
        usd += record.table().get("cost_usd").and_then(Value::as_f64).unwrap_or_default();
    }
    let more = if untold > 0 { format!(", and {untold} of its sessions told no cost") } else { String::new() };
    let who = if copies::is_team(routine) {
        let names: Vec<String> = routine.names("agents");
        let letter = format!("-{}", routine.copy().unwrap_or_default());
        let agents: Vec<&str> = names.iter().map(|name| name.strip_suffix(&letter).unwrap_or(name)).collect();
        format!("the team {} ({}) for {what}", routine.constellation().unwrap_or_default(), agents.join(", "))
    } else {
        format!("the restless run for {what}")
    };
    format!("{who} ended: {why}. {done}It cost ${:.2}{more}", runs::cents(usd))
}
