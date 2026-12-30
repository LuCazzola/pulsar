//! A person gives a stuck task to another squad, with its branch, its pull request and its review rounds.
//!
//! No branch changes its name. A new one of the new builder begins where the old one ended, and gets a pull request of its
//! own. The verdicts that sent the work back move there, so the rounds go on: the commits are the same, and so is what a
//! verdict posted on them.
//!
//! An approval names its pull request, so it cannot move. The new branch gets a commit that changes no file, which no
//! verdict was posted on: the new pull request gets a review of its own.
//!
//! Each step looks at GitHub first, and the old branch goes last. So a stop anywhere loses nothing, and the same act again
//! finishes it.
use base::{Fault, Result, fail};
use github::Asks;
use github::data::{Comment, Issue, Pull};
use github::reviews::{is_approved, sent_back_mark};
use github::trust::Whose;
use github::writing::calls_nobody;
use guard::trust::Standing;
use serde_json::{Value, json};

use crate::commits::Commits;
use crate::project::{Now, PREFIX, not_pushed};
use crate::{Locks, Name, NotTaken, Project};

/// In the comment that tells of a move, in front of the two branches and the commit.
const MOVED: &str = "<!-- pulsar-handover ";
/// In front of a verdict that moved to the new pull request.
const CARRIED: &str = "Carried over from #";

/// What the person asked for. The builder is the agent of the project's routine.
pub struct Handover<'a> {
    pub issue: u64,
    pub squad: &'a str,
    /// Why, in the person's words.
    pub why: &'a str,
}

/// Give the task to the builder of the routine of `project`. The answer says what was done, for the person.
pub fn hand_over(project: &Project, task: &Handover) -> Result<Vec<String>> {
    if project.is_paused() {
        return fail("the repository is paused: `pulsar resume` first, then give the same command again");
    }
    calls_nobody(task.why)?;
    let now = project.open()?;
    let mut locks = Locks::of(project.computer, project.routine.repo(), "handover")?;
    let moved = locked(&now, &mut locks, Name::Issue(task.issue)).and_then(|()| moved(&now, &mut locks, task));
    let freed = locks.free(|| (project.hands)());
    let lines = moved?;
    freed?;
    Ok(lines)
}

fn locked(now: &Now, locks: &mut Locks, name: Name) -> Result<()> {
    locks.take(name, &now.hands).map_err(|why| match why {
        NotTaken::Taken(why) => Fault::new(format!("nothing was moved, because a session works on it: {why}")),
        NotTaken::Unknown(fault) => Fault::new(format!("nothing was moved: it is not known who works on it. {fault}")),
    })
}

fn moved(now: &Now, locks: &mut Locks, task: &Handover) -> Result<Vec<String>> {
    let (issue, github) = (task.issue, now.hands.github());
    let found: Issue = github.get(&format!("/issues/{issue}"))?;
    if !now.policy.trusts(found.user.as_ref()) {
        return fail(format!("#{issue} is a stranger's: nothing of it goes to an agent"));
    }
    if found.state != "open" || found.pull_request.is_some() {
        return fail(format!("#{issue} is no open task"));
    }
    let agent = now.project.routine.agent().unwrap_or(now.project.routine.id());
    let new = format!("{PREFIX}{agent}/issue-{issue}");
    let (holders, there): (Vec<String>, bool) = {
        let said = now.clone.git(&["for-each-ref", "--format=%(refname:lstrip=3)", &format!("refs/remotes/origin/{PREFIX}")]);
        if !said.ok {
            return fail(format!("the branches of the agents are not known: {}", said.err));
        }
        let ending = format!("/issue-{issue}");
        let of_task = |branch: &&str| {
            let holder = branch.strip_prefix(PREFIX).and_then(|rest| rest.strip_suffix(&ending));
            holder.is_some_and(|holder| !holder.is_empty() && !holder.contains('/'))
        };
        let all: Vec<String> = said.text().lines().filter(of_task).map(str::to_string).collect();
        (all.iter().filter(|branch| **branch != new).cloned().collect(), all.contains(&new))
    };
    let old = match holders.as_slice() {
        [] if there => return Ok(vec![format!("{agent} has #{issue} already, on `{new}`: nothing to hand over")]),
        [] => return fail(format!("no branch of an agent holds #{issue}: each builder can take it, so there is nothing to hand over")),
        [old] => old,
        more => return fail(format!("more than one agent has a branch for #{issue}: `{}`. Look at them first", more.join("`, `"))),
    };
    if now.is_shut(old) || now.is_shut(&new) {
        return fail(format!("`{old}` or `{new}` is no work branch: nothing is made or deleted"));
    }

    // A fork can give its branch any name, and its pull request says nothing about ours.
    let mut open: Vec<Pull> = github.all("/pulls?state=open")?;
    open.retain(|pull| {
        let [here, from] = [&pull.base, &pull.head].map(|side| side.repo.as_ref().map(|repo| repo.id));
        here == from && (pull.head.branch == *old || pull.head.branch == new)
    });
    if let Some(pull) = open.iter().find(|pull| matches!(now.policy.whose(pull), Whose::Strangers(_))) {
        return fail(format!("#{} on the branch of this task is a stranger's: leave it to yourself, nothing was moved", pull.number));
    }
    let of = |branch: &str| open.iter().filter(|pull| pull.head.branch == branch).collect::<Vec<_>>();
    let (theirs, ours) = (of(old), of(&new));
    if theirs.len() > 1 {
        return fail(format!("`{old}` has more than one open pull request: close all but one, then try again"));
    }
    let (before, after) = (theirs.first().copied(), ours.first().copied());
    for pull in [before, after].into_iter().flatten() {
        locked(now, locks, Name::Pull(pull.number))?;
    }

    let commits = Commits::with(now.hands.tray()?, &now.clone)?;
    let (sha, at) = (now.tip(old), commits.tip(&new));
    let approved = match before {
        Some(pull) => is_approved(github, &now.policy, &sha, pull.number, &pull.base.branch)?,
        None => false,
    };
    let mut head = at.clone();
    if at.is_empty() || !commits.contains(&at, &sha) {
        // An earlier try's empty commit on an older one of `old` holds no work, so it gives way.
        if !at.is_empty() && !commits.contains(&sha, &at) && !is_empty_of(&commits, &at, &sha, issue, agent) {
            return fail(format!("`{new}` and `{old}` each have commits that the other one lacks: nothing was moved"));
        }
        head.clone_from(&sha); // the branch is new, or the old squad went on after a stop
    }
    // A branch without a pull request stops others only while its last commit is young, so it gets a young one. An
    // approved commit gets one too: it has the status of the old pull request, so no reviewer would read the new one.
    if head == sha && (approved || (at.is_empty() && before.is_none())) {
        head = emptied(now, &commits, &sha, task, agent)?;
    }
    if head != at {
        commits.tray.push(&head, &format!("refs/heads/{new}"), &at).map_err(|why| not_pushed(&new, why))?;
    }

    let mut lines = Vec::new();
    if let Some(before) = before {
        let number = match after {
            Some(after) => after.number,
            None => opened(now, before, &new)?,
        };
        labelled(now, before.number, number)?;
        carried(now, before.number, number)?;
        lines.push(format!("#{number} takes the place of #{}", before.number));
        if approved {
            let why = format!("the approval of #{} counts for that pull request alone", before.number);
            lines.push(format!("the approved work is reviewed again, because {why}"));
        }
    }
    told(now, task, old, &new, &sha, agent)?;
    if let Some(before) = before {
        github.patch(&format!("/pulls/{}", before.number), &json!({"state": "closed"}))?;
    }
    now.delete(old, &sha)?;

    lines.insert(0, format!("#{issue} is with {agent} of {} now, on `{new}`", task.squad));
    let kept = now.project.computer.state.join("scratch").join(now.project.routine.repo()).join(issue.to_string());
    lines.push(if kept.is_dir() {
        format!("the scratch folder of #{issue} is on this computer, and stays with the task")
    } else {
        format!("no scratch folder of #{issue} is on this computer: what another computer kept stays there")
    });
    Ok(lines)
}

/// The message of the commit that [`emptied`] makes.
fn handing(issue: u64, agent: &str) -> String {
    format!("chore: hand #{issue} over to {agent}")
}

/// Whether `commit` is one that [`emptied`] made for this task, on a commit that `sha` has.
fn is_empty_of(commits: &Commits, commit: &str, sha: &str, issue: u64, agent: &str) -> bool {
    let read = |args: &[&str]| commits.tray.said(args).text();
    let tree = |of: &str| read(&["rev-parse", "-q", "--verify", &format!("{of}^{{tree}}")]);
    let parent = format!("{commit}^");
    read(&["log", "-1", "--format=%s", commit]) == handing(issue, agent) && tree(commit) == tree(&parent) && commits.contains(sha, &parent)
}

/// A commit of the agents' app on `sha` that changes no file.
fn emptied(now: &Now, commits: &Commits, sha: &str, task: &Handover, agent: &str) -> Result<String> {
    let bot = &now.project.bot;
    let (name, email) = (format!("user.name={}", bot.login), format!("user.email={}", bot.email));
    let message = handing(task.issue, agent);
    commits.tray.git(&["-c", &name, "-c", &email, "commit-tree", "-p", sha, "-m", &message, &format!("{sha}^{{tree}}")])
}

/// The pull request of the new branch, with the text of the old one. Its number.
fn opened(now: &Now, before: &Pull, new: &str) -> Result<u64> {
    let github = now.hands.github();
    let body = before.body.as_deref().unwrap_or("");
    let made = github.post("/pulls", &json!({"title": before.title, "body": body, "head": new, "base": before.base.branch}))?;
    made["number"].as_u64().ok_or_else(|| Fault::new("GitHub did not say the number of the new pull request"))
}

/// Give `new` the label `ci` of `old`. It is done on each run, also when `new` was there before: GitHub keeps a label
/// once, however often it is added.
fn labelled(now: &Now, old: u64, new: u64) -> Result<()> {
    let github = now.hands.github();
    let was: Value = github.get(&format!("/pulls/{old}"))?;
    if was["labels"].as_array().is_some_and(|labels| labels.iter().any(|label| label["name"] == "ci")) {
        github.post(&format!("/issues/{new}/labels"), &json!({"labels": ["ci"]}))?;
    }
    Ok(())
}

/// The comments of the agents on an issue or a pull request, in their order.
fn of_the_agents(now: &Now, number: u64) -> Result<Vec<String>> {
    let comments: Vec<Comment> = now.hands.github().all(&format!("/issues/{number}/comments"))?;
    let ours = comments.iter().filter(|one| now.policy.standing(one.user.as_ref()) == Some(Standing::Agents));
    Ok(ours.map(|one| one.text().to_string()).collect())
}

/// Post on `new` each verdict of `old` that sent the work back, once. The rounds are counted from these, and the new
/// builder reads there what is still open.
fn carried(now: &Now, old: u64, new: u64) -> Result<()> {
    // Each mark ends with a commit: without one it is how it begins.
    let marks = [true, false].map(|is_round| sent_back_mark("", is_round).replace(" -->", ""));
    let there = of_the_agents(now, new)?;
    for text in of_the_agents(now, old)?.into_iter().filter(|text| marks.iter().any(|mark| text.contains(mark))) {
        let body = if text.starts_with(CARRIED) { text } else { format!("{CARRIED}{old}.\n\n{text}") };
        if !there.contains(&body) {
            now.hands.github().post(&format!("/issues/{new}/comments"), &json!({"body": body}))?;
        }
    }
    Ok(())
}

/// Say on the task who had it, who has it and why, once.
fn told(now: &Now, task: &Handover, old: &str, new: &str, sha: &str, agent: &str) -> Result<()> {
    let mark = format!("{MOVED}{old} {new} {sha} -->");
    let said = of_the_agents(now, task.issue)?;
    if said.iter().rev().find(|text| text.contains(MOVED)).is_some_and(|last| last.contains(&mark)) {
        return Ok(());
    }
    let had = old.strip_prefix(PREFIX).and_then(|rest| rest.split('/').next()).unwrap_or(old);
    let body = format!(
        "**pulsar** · handed over\n\n- **Had it:** {had}, on `{old}`.\n- **Has it:** {agent} of the squad {}, on `{new}`.\n\
         - **Why:** {}\n\n{mark}",
        task.squad, task.why
    );
    now.hands.github().post(&format!("/issues/{}/comments", task.issue), &json!({ "body": body }))?;
    Ok(())
}

/// What a session holds of a task, in words: the task itself or one of its open changes. None where nobody works on it.
pub fn at_work(
    computer: &base::Computer,
    repo: &str,
    hands: &crate::Hands,
    github: &impl github::Asks,
    task: u64,
) -> Result<Option<String>> {
    let pulls: Vec<github::data::Pull> = github.all("/pulls?state=open")?;
    let of_the_task = |number: u64| pulls.iter().any(|pull| pull.number == number && github::order::tasks_of(pull).contains(&task));
    for held in Locks::of(computer, repo, "")?.held(hands)? {
        let at_work = match held.name {
            Some(crate::Name::Issue(number)) => number == task,
            Some(crate::Name::Pull(number)) => of_the_task(number),
            _ => false,
        };
        if at_work {
            return Ok(Some(held.said));
        }
    }
    Ok(None)
}
