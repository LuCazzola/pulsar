//! What the runner does by itself after a pass. No model takes part, and nothing happens in a pause.
use std::collections::BTreeSet;

use base::lines::labels;
use base::local::STRICT;
use base::repository::collection;
use base::supervisor::Acted;
use base::text::{cut, pattern};
use base::{Fault, Result};
use github::data::{Comment, Issue, Pull};
use github::labels::Labels;
use github::takeback::{self, Asked};
use github::trust::Whose;
use github::unblock::{Waiting, release_with};
use github::{Asks, Policy};
use github::{blocks, chores};
use guard::session::{Goal, HOW_TO_ADD_A_CHORE, Lack};
use guard::strict::{self, Chosen};
use guard::trust::Standing;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::commits::Commits;
use crate::project::{Now, PREFIX, not_pushed, whole_task};
use crate::review::{Merging, merge_one};
use crate::{Locks, Project};

/// Merge what the reviewer approved and GitHub did not merge then: no reviewer looks at an approved commit again. One line for
/// each pull request that it touched.
pub fn merge_approved(project: &Project) -> Vec<String> {
    let mut lines = Vec::new();
    if project.is_paused() {
        return lines;
    }
    let mut each = || -> Result<()> {
        let now = project.open()?;
        if now.target().is_err() {
            return Ok(());
        }
        for pull in now.open_pulls()?.iter() {
            if project.is_paused() {
                return Ok(());
            }
            match merge_one(&now, pull.number) {
                Ok(Merging::Merged(line) | Merging::Waits(line)) => lines.push(line),
                Ok(Merging::Left) => {}
                Err(fault) => lines.push(format!(
                    "#{} is approved or could be, and did not merge: {}. `pulsar doctor` checks the branch protection",
                    pull.number,
                    cut(fault.first_line(), 200)
                )),
            }
        }
        Ok(())
    };
    if let Err(fault) = each() {
        lines.push(format!("approved pull requests were not looked at: {}", cut(fault.first_line(), 160)));
    }
    lines
}

/// Put each new chore into the chores task of its milestone. The caller holds the lock of the planning round, so that no
/// other computer does the same at once. `red`: the target branch is red.
pub fn collect_chores(project: &Project, red: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if project.is_paused() {
        return lines;
    }
    let mut each = || -> Result<()> {
        let now = project.open()?;
        let azimuth = now.clone.text(".skills/azimuth/azimuth.toml")?;
        let labels = Labels::noted(&labels(azimuth.as_deref()));
        // The chores task has no `Proves:` line of its own, so only a chore that its milestone takes can be a part of it. A
        // milestone with a line that cannot be read takes none.
        let constellation = constellation(&now);
        let takes = |chore: &Issue| {
            let body = chore.body.as_deref().unwrap_or("");
            goal_of(chore).is_none_or(|goal| goal.takes(body, &constellation) == Ok(true))
        };
        chores::collect(now.hands.github(), &now.policy, &labels, red, takes, |chore, into| {
            lines.push(format!("#{chore} is part of the chores task #{into}"));
        })
    };
    if let Err(fault) = each() {
        lines.push(format!("chores were not collected: {}", cut(fault.first_line(), 160)));
    }
    lines
}

/// How often a verdict sent a pull request back, in all.
pub fn sent_back(github: &impl Asks, policy: &Policy, number: u64) -> Result<usize> {
    // No commit is left out: no head has an empty name.
    Ok(github::reviews::rounds(github, policy, number, "")?.real)
}

/// Close the task of each pull request of the agents that merged into the target, and free what waited for it. This finds
/// what the owner merged by hand, and what GitHub did not answer at the merge.
pub fn close_merged(project: &Project) -> Vec<String> {
    let mut lines = Vec::new();
    if project.is_paused() {
        return lines;
    }
    let mut each = || -> Result<()> {
        let now = project.open()?;
        if now.target().is_err() {
            return Ok(());
        }
        let mut closed: Vec<Pull> = now.hands.github().get("/pulls?state=closed&sort=updated&direction=desc&per_page=100")?;
        closed.retain(|pull| pull.merged_at.is_some());
        lines = close(&now, &closed, false)?;
        if let Err(fault) = free_ordered(&now, &mut lines) {
            lines.push(format!("ordered tasks were not looked at: {}", cut(fault.first_line(), 160)));
        }
        // A fault here is told as its own: the merged tasks are closed by then.
        if let Err(fault) = unqueue_unjudged(&now, &mut lines) {
            lines.push(format!("the queue was not checked: {}", cut(fault.first_line(), 160)));
        }
        if let Err(fault) = take_back(&now, &mut lines) {
            lines.push(format!("changes to take back were not looked at: {}", cut(fault.first_line(), 160)));
        }
        Ok(())
    };
    if let Err(fault) = each() {
        lines.push(format!("merged tasks were not closed: {}", cut(fault.first_line(), 160)));
    }
    lines
}

/// The same for these merged pull requests. GitHub closes nothing itself: `Fixes #<n>` counts on the default branch only.
/// `just_now`: the runner merged them in this act, so nobody can have opened their issues again since.
pub(crate) fn close(now: &Now, merged: &[Pull], just_now: bool) -> Result<Vec<String>> {
    let usual = now.target()?;
    // Only a branch that can collect work ends a task. Whether it is the task's own is asked below.
    let tasks: Vec<(&Pull, u64)> = merged
        .iter()
        .filter(|pull| now.policy.whose(pull) == Whose::Agent)
        // What takes a change back ends no task: `take_back` frees it.
        .filter(|pull| !takeback::is_one(&pull.head.branch))
        .filter(|pull| collection(&pull.base.branch) || pull.base.branch == usual.branch())
        .filter_map(|pull| Some((pull, whole_task(&pull.head.branch)?)))
        .collect();
    let mut lines = Vec::new();
    if tasks.is_empty() || now.project.is_paused() {
        return Ok(lines);
    }
    let github = now.hands.github();
    let azimuth = now.clone.text(".skills/azimuth/azimuth.toml")?;
    let labels = Labels::noted(&labels(azimuth.as_deref()));
    let open: Vec<Issue> = github.all("/issues?state=open")?;
    let mut ended = BTreeSet::new();
    for (pull, number) in tasks {
        let Some(issue) = open.iter().find(|issue| issue.number == number) else {
            // Closed already. What waits for it is freed, when this is where it went.
            if pull.base.branch == now.started_at(number)?.as_ref().unwrap_or(&usual).branch() {
                ended.insert(number);
            }
            continue;
        };
        if issue.pull_request.is_some() || !now.policy.trusts(issue.user.as_ref()) || ended.contains(&number) {
            continue;
        }
        match now.target_for(issue) {
            Ok(target) if target.branch() == pull.base.branch => {}
            Ok(_) => continue,
            Err(fault) => {
                lines.push(format!("#{number} was not closed: {}", cut(fault.first_line(), 160)));
                continue;
            }
        }
        if !pattern(&format!(r"^Fixes #{number}: \S")).is_match(pull.body.as_deref().unwrap_or("")) {
            let (by, branch) = (pull.number, &pull.head.branch);
            lines.push(format!("#{number} stays open: #{by} merged from `{branch}`, and its text does not start with `Fixes #{number}:`"));
            continue;
        }
        match close_one(now, pull, issue, &labels, just_now) {
            Ok(true) => {
                lines.push(format!("#{number} closed: #{} merged", pull.number));
                ended.insert(number);
            }
            Ok(false) => {}
            Err(fault) => lines.push(format!("#{number} was not closed: {}", cut(fault.first_line(), 160))),
        }
    }
    // A supervisor's order gives the very state back here too, so the record is read.
    let supervised = Acted::of(now.project.computer, now.project.routine.repo())?;
    let freed = release_with(github, &now.policy, &labels, &Waiting::For(&ended), &supervised, |number, back, by| {
        let by: Vec<String> = by.iter().map(|one| format!("#{one}")).collect();
        let is = if back == "ready-for-agent" { "ready" } else { back };
        lines.push(format!("#{number} is {is}: {} closed", by.join(", ")));
    });
    match freed {
        // Only now: the next pass needs the note to know a goal's task again, and to try once more.
        // What cannot be read is told where `pulsar unblock` runs, and on the page.
        Ok(_) => ended.iter().for_each(|number| now.end(*number)),
        Err(fault) => lines.push(format!("waiting tasks were not looked at: {}", cut(fault.first_line(), 160))),
    }
    Ok(lines)
}

/// Free what waited by a person's order, once the first task is closed. No merge has to close it, and no agent's turn.
fn free_ordered(now: &Now, lines: &mut Vec<String>) -> Result<()> {
    let azimuth = now.clone.text(".skills/azimuth/azimuth.toml")?;
    let labels = Labels::noted(&labels(azimuth.as_deref()));
    let supervised = Acted::of(now.project.computer, now.project.routine.repo())?;
    release_with(now.hands.github(), &now.policy, &labels, &Waiting::Ordered, &supervised, |number, back, by| {
        lines.push(format!("#{number} is {back} again: {} closed", github::order::numbers(by)));
    })?;
    github::order::close_supervised(now.hands.github(), now.project.computer, now.project.routine.repo())
}

/// What a comment asks to take back. Only a person asks: a session comments as the agents' app.
fn asked_in(now: &Now, comment: &Comment) -> Option<Asked> {
    blocks::read(takeback::ASKED, comment.text()).filter(|_| now.policy.may_answer(comment.user.as_ref()))
}

/// Make the pull request that undoes each change that a person took back. The request opened the task again, as `blocked`,
/// with their comment. Each step here is looked up before it is done, so a run that is cut goes on at the next pass.
fn take_back(now: &Now, lines: &mut Vec<String>) -> Result<()> {
    if now.project.is_paused() {
        return Ok(());
    }
    let github = now.hands.github();
    let azimuth = now.clone.text(".skills/azimuth/azimuth.toml")?;
    let labels = Labels::noted(&labels(azimuth.as_deref()));
    let blocked = labels.name("blocked");
    let open: Vec<Issue> = github.all("/issues?state=open")?;
    let mut made: Vec<Pull> = now.ours("/pulls?state=all&sort=created&direction=desc&per_page=100")?;
    made.retain(|pull| takeback::is_one(&pull.head.branch) && now.policy.whose(pull) == Whose::Agent);
    // `pulsar unblock` can free a task before this pass, so also the tasks of an ended pull request are looked at.
    let ended: BTreeSet<u64> =
        made.iter().filter(|pull| pull.state == "closed").filter_map(|pull| takeback::task(&pull.head.branch)).collect();
    let waiting = open.iter().filter(|issue| {
        let looked = issue.label_names().contains(&&*blocked) || ended.contains(&issue.number);
        issue.pull_request.is_none() && looked && now.policy.trusts(issue.user.as_ref())
    });
    for issue in waiting {
        let comments: Vec<Comment> = github.all(&format!("/issues/{}/comments", issue.number))?;
        let Some(asked) = comments.iter().rev().find_map(|one| asked_in(now, one)) else { continue };
        if let Err(fault) = take_one(now, issue, &asked, &comments, &made, &labels, lines) {
            lines.push(format!("#{} was not taken back: {}", asked.pull, cut(fault.first_line(), 160)));
        }
    }
    Ok(())
}

fn take_one(
    now: &Now,
    issue: &Issue,
    asked: &Asked,
    comments: &[Comment],
    made: &[Pull],
    labels: &Labels,
    lines: &mut Vec<String>,
) -> Result<()> {
    let (github, task, number) = (now.hands.github(), issue.number, asked.pull);
    // One mark while the task waits, and one for the end: a task that is blocked again later has nothing to do with this.
    let [waits, over] = [false, true].map(|over| blocks::write(takeback::HEARD, &json!({"pull": number, "over": over})));
    let ours = |mark: &str| {
        comments.iter().any(|one| now.policy.standing(one.user.as_ref()) == Some(Standing::Agents) && one.text().ends_with(mark))
    };
    if ours(&over) {
        return Ok(());
    }
    // Once for each step: a second try after a cut line finds the comment.
    let say = |text: &str, mark: &str| -> Result<()> {
        let body = format!("{text}\n\n{mark}");
        if !comments.iter().any(|one| one.text() == body) {
            github.post(&format!("/issues/{task}/comments"), &json!({"body": body}))?;
        }
        Ok(())
    };
    let free = |state: &str| -> Result<()> {
        github.patch(&format!("/issues/{task}"), &json!({"labels": labels.moved(&issue.label_names(), state)})).map(drop)
    };
    let branch = takeback::branch(task, number);
    let held = issue.label_names().contains(&&*labels.name("blocked"));
    // `Was:` tells `pulsar unblock` where the task goes, when it comes first.
    let blocked_by = |pull: u64| say(&format!("Blocked by #{pull}. Was: ready-for-agent."), &waits);
    if let Some(made) = made.iter().find(|pull| pull.head.branch == branch) {
        if made.state != "closed" {
            return if ours(&waits) { Ok(()) } else { blocked_by(made.number) };
        }
        // One that is free already, and whose pull request the runner never named, is another matter.
        if !held && !ours(&waits) {
            return Ok(());
        }
        // The task first: a run that is cut after it loses a comment, and not the task.
        if held || issue.label_names().contains(&&*labels.name("needs-triage")) {
            free("ready-for-agent")?;
        }
        lines.push(format!("#{task} is ready: the pull request that undoes #{number} ended"));
        return if made.merged_at.is_some() {
            say(&format!("#{number} is undone: #{} merged. This task is free again, with the reason above.", made.number), &over)
        } else {
            say(&format!("#{} was closed with no merge. A builder undoes #{number} by hand, with the reason above.", made.number), &over)
        };
    }
    if !held {
        return Ok(()); // it was freed with no pull request: nothing waits
    }
    let pull: Pull = github.get(&format!("/pulls/{number}"))?;
    let (sha, of) = match takeback::of(&pull, &now.policy, &now.clone, now.project.protected) {
        Ok(found) => found,
        Err(why) => {
            free("needs-triage")?;
            lines.push(format!("#{number} is not taken back: {why}"));
            return say(&format!("Pulsar does not take this back. {why}"), &over);
        }
    };
    if of != task {
        return Ok(()); // the comment stands on another task than that of the change: it asks for nothing
    }
    let base = pull.base.branch.as_str();
    let commits = Commits::with(now.hands.tray()?, &now.clone)?;
    let tip = commits.tip(base);
    if tip.is_empty() {
        free("ready-for-agent")?;
        return say(
            &format!("The branch `{base}` of #{number} is gone. A builder undoes the change by hand, with the reason above."),
            &over,
        );
    }
    // A run that was cut after its push left the branch: it gets its pull request now.
    if commits.tip(&branch).is_empty() {
        let Some(tree) = takeback::undone(|args| commits.tray.said(args), &sha, &tip) else {
            free("ready-for-agent")?;
            lines.push(format!("#{task} is ready: #{number} cannot be undone without a conflict"));
            let text = format!(
                "#{number} cannot be undone without a conflict, so no pull request opens. A builder undoes it by hand, with the \
                 reason above."
            );
            return say(&text, &over);
        };
        let bot = &now.project.bot;
        let (name, email) = (format!("user.name={}", bot.login), format!("user.email={}", bot.email));
        let message = format!("Take back #{number}\n\nThe person asked for it. The reason is on issue {task}.");
        let commit = commits.tray.git(&["-c", &name, "-c", &email, "commit-tree", &tree, "-p", &tip, "-m", &message])?;
        commits.tray.push(&commit, &format!("refs/heads/{branch}"), "").map_err(|why| not_pushed(&branch, why))?;
    }
    let body = format!(
        "Takes back #{number}.\n\nFor the person: The change that you did not want is undone.\n\nThe reason:\n\n~~~text\n{}\n~~~\n\n\
         **For the reviewer:** check that this undoes #{number} and nothing else. The acceptance checks of the task are not its \
         measure.\n\nNo effect claimed: it undoes one change.",
        asked.reason
    );
    let title = format!("Take back #{number}: {}", cut(&pull.title, 80));
    let new = github.post("/pulls", &json!({"title": title, "body": body, "head": branch, "base": base}))?;
    let new = new["number"].as_u64().ok_or_else(|| Fault::new("GitHub did not say the number of the pull request"))?;
    blocked_by(new)?;
    lines.push(format!("#{new} undoes #{number}, and #{task} waits for it"));
    Ok(())
}

/// Take each ready task of the agents out of the queue whose text the guard would not have queued. The guard judges a call
/// before it runs, and the same command can write the file of a new issue after that. So the text that GitHub has counts.
/// `lines` hears of each one as it leaves.
fn unqueue_unjudged(now: &Now, lines: &mut Vec<String>) -> Result<()> {
    if now.project.is_paused() {
        return Ok(());
    }
    let github = now.hands.github();
    let azimuth = now.clone.text(".skills/azimuth/azimuth.toml")?;
    let labels = Labels::noted(&labels(azimuth.as_deref()));
    let ready = labels.name("ready-for-agent");
    let open: Vec<Issue> = github.all("/issues?state=open")?;
    let queued = open.iter().filter(|issue| {
        issue.pull_request.is_none()
            && issue.label_names().contains(&&*ready)
            && now.policy.standing(issue.user.as_ref()) == Some(Standing::Agents)
    });
    let constellation = constellation(now);
    let part = |number: u64| github.get::<Value>(&format!("/issues/{number}")).map_err(|fault| fault.to_string());
    for issue in queued {
        let number = issue.number;
        let (why, way) = match lacks(issue, &constellation, &now.policy, &part) {
            Ok(Some(found)) => found,
            Ok(None) => continue,
            // Without an answer nothing moves: the next look asks again.
            Err(fault) => {
                lines.push(format!("#{number} was not judged, and stays in the queue: {}", cut(&fault, 160)));
                continue;
            }
        };
        let body = format!("This task left the queue, because {why}. {way}, then queue it again.");
        // The comment comes first: a second try after a cut line finds it.
        let comments: Vec<Comment> = github.all(&format!("/issues/{number}/comments"))?;
        if comments.last().is_none_or(|last| last.text() != body) {
            github.post(&format!("/issues/{number}/comments"), &json!({"body": body}))?;
        }
        github.patch(&format!("/issues/{number}"), &json!({"labels": labels.moved(&issue.label_names(), "needs-triage")}))?;
        lines.push(format!("#{number} left the queue: {why}"));
    }
    Ok(())
}

/// What the constellation sets of the rules that a milestone can set too.
fn constellation(now: &Now) -> Chosen {
    STRICT.iter().filter_map(|(key, _)| Some((key.to_string(), now.project.routine.0.get(*key)?.as_str()?.to_string()))).collect()
}

/// The milestone of an issue, as the rules of a task read it.
fn goal_of(issue: &Issue) -> Option<Goal<'_>> {
    issue.milestone.as_ref().map(|one| {
        let (kind, login) = one.creator.as_ref().map_or(("", ""), |by| (by.kind.as_str(), by.login.as_str()));
        Goal { title: &one.title, kind, login, description: one.description.as_deref().unwrap_or("") }
    })
}

/// What a queued task of the agents lacks, and what to do, by the rules that the guard has for a claim. Err: GitHub did not
/// answer.
fn lacks(
    issue: &Issue,
    constellation: &Chosen,
    policy: &Policy,
    part: impl FnMut(u64) -> std::result::Result<Value, String>,
) -> std::result::Result<Option<(String, String)>, String> {
    let body = issue.body.as_deref().unwrap_or("").replace("\r\n", "\n");
    let found = |why: &str, way: &str| Ok(Some((why.to_string(), way.to_string())));
    // GitHub does not tell a text that was emptied from one that was never there, and nobody can build either.
    if body.trim().is_empty() {
        return found("it has no text", "Write its text");
    }
    let goal = goal_of(issue);
    let unread = |fault: String| found(&format!("the text of its milestone has a line that cannot be read: {fault}"), "Correct that line");
    if let Some(goal) = &goal {
        let chores = issue.label_names().contains(&chores::CHORES);
        match goal.lacks(&body, chores, constellation, &policy.trust, part)? {
            None => {}
            Some(Lack::Unproven) => {
                let why = "the finish line of its milestone is closed, and its text proves no \"Done when\" line of it";
                return found(why, "Write a line `Proves: <the first words of that line>` into its text");
            }
            Some(Lack::Part(why)) => return found(&why, &format!("Take that out of its text ({HOW_TO_ADD_A_CHORE})")),
            Some(Lack::Unread(fault)) => return unread(fault),
        }
    }
    if !strict::has_attacks(&body) || !strict::attack_numbers(&body).is_empty() {
        return Ok(None);
    }
    let chosen = match goal.map(|goal| goal.chosen()).transpose() {
        Ok(chosen) => chosen.unwrap_or_default(),
        Err(fault) => return unread(fault),
    };
    if strict::SECURITY.holds(&chosen, constellation).0 != "listed" {
        return Ok(None);
    }
    let why = "it has attack cases, security work is listed here, and they are no numbered list (`1. ...`)";
    found(why, "Write that list into its text")
}

/// False when a person opened it again after the merge, or took the change back: it stays theirs.
fn close_one(now: &Now, pull: &Pull, issue: &Issue, labels: &Labels, just_now: bool) -> Result<bool> {
    let (github, number) = (now.hands.github(), issue.number);
    if !just_now && opened_after(now, number, pull.merged_at.as_deref().unwrap_or(""))? {
        return Ok(false);
    }
    // The comment comes first: a second try after a cut line finds it, and finds the issue still open.
    let start = format!("#{} is merged", pull.number);
    let comments: Vec<Comment> = github.all(&format!("/issues/{number}/comments"))?;
    // A task that was still open at the tap has no `reopened` event: the request is what keeps it open.
    if comments.iter().any(|one| asked_in(now, one).is_some_and(|asked| asked.pull == pull.number)) {
        return Ok(false);
    }
    let said = |one: &Comment| now.policy.standing(one.user.as_ref()) == Some(Standing::Agents) && one.text().starts_with(&start);
    if !comments.iter().any(said) {
        let commit = pull.merge_commit_sha.as_deref().unwrap_or(&pull.head.sha);
        let body = format!("{start} as `{}`, so this task is closed.", commit.chars().take(10).collect::<String>());
        github.post(&format!("/issues/{number}/comments"), &json!({"body": body}))?;
    }
    let left = labels.cleared(&issue.label_names());
    github.patch(&format!("/issues/{number}"), &json!({"state": "closed", "state_reason": "completed", "labels": left}))?;
    Ok(true)
}

/// Whether somebody opened the issue again after this time. Both times are GitHub's.
fn opened_after(now: &Now, number: u64, merged_at: &str) -> Result<bool> {
    #[derive(Deserialize)]
    struct Event {
        event: Option<String>,
        created_at: Option<String>,
    }
    let time =
        |text: &str| text.parse::<jiff::Timestamp>().map_err(|_| Fault::new(format!("GitHub gave no time of an event of #{number}")));
    let merged = time(merged_at)?;
    let events: Vec<Event> = now.hands.github().all(&format!("/issues/{number}/events"))?;
    for one in events.iter().filter(|one| one.event.as_deref() == Some("reopened")) {
        if time(one.created_at.as_deref().unwrap_or(""))? >= merged {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Delete each work branch whose pull request ended at its last commit. No session has to remember it.
pub fn delete_ended(project: &Project) -> Vec<String> {
    let mut lines = Vec::new();
    if project.is_paused() {
        return lines;
    }
    let mut each = || -> Result<()> {
        let now = project.open()?;
        let mut closed: Vec<Pull> = now.hands.github().get("/pulls?state=closed&sort=updated&direction=desc&per_page=100")?;
        closed.retain(|pull| pull.state == "closed" && now.policy.whose(pull).strange().is_none());
        let opened: BTreeSet<String> = now.open_pulls()?.into_iter().map(|pull| pull.head.branch).collect();
        let is_work = |branch: &str| branch.strip_prefix(PREFIX).is_some_and(|name| name.contains('/')) && !now.is_shut(branch);
        let mut done = BTreeSet::new();
        for pull in closed.iter().filter(|pull| is_work(&pull.head.branch) && !opened.contains(&pull.head.branch)) {
            let (branch, sha) = (&pull.head.branch, &pull.head.sha);
            if !sha.is_empty() && now.tip(branch) == *sha && done.insert(branch) {
                lines.push(match now.delete(branch, sha) {
                    Ok(()) => format!("{branch} deleted: its pull request ended"),
                    Err(fault) => format!("{branch} was not deleted: {}", cut(fault.first_line(), 160)),
                });
            }
        }
        Ok(())
    };
    if let Err(fault) = each() {
        lines.push(format!("leftover branches were not looked at: {}", cut(fault.first_line(), 160)));
    }
    lines
}

/// Take away the locks that a computer that never came back left.
pub fn delete_old_locks(project: &Project) -> Vec<String> {
    if project.is_paused() {
        return Vec::new();
    }
    let swept = || Locks::of(project.computer, project.routine.repo(), project.routine.id())?.sweep(&(project.hands)()?);
    let told = |fault: base::Fault| format!("old locks were not looked at: {}", cut(fault.first_line(), 160));
    swept().err().map(told).into_iter().collect()
}
