//! What a session asks about its own work: the lock of a task, a push, a pull request, and the end of a branch.
use std::collections::BTreeMap;

use base::supervisor::Acted;
use base::tables::Table;
use base::text::{one_spaced, pattern};
use base::{Fault, Result, fail, files};
use github::writing::calls_nobody;
use guard::note::Role;
use guard::role::touches;
use guard::session::{FILES, runner as memory, settle};
use serde_json::{Value, json};

use github::order::closed_by;

use crate::commits::{Commits, is_whole, protected};
use crate::hands::NotPushed;
use crate::project::{Now, PREFIX, issue_of, not_pushed, whole_task};
use crate::request::Request;
use crate::{Desk, Name};

/// What the CI is made of: a workflow runs both.
const CI: [&str; 2] = [".github/workflows/", ".github/actions/"];

/// What a session pushed, `{branch: commit}`, in the folder of its run.
const SENT: &str = "sent.json";

impl Desk<'_> {
    /// The lock of what the session starts on: an issue, or a pull request by its number, its branch or a commit of it. A
    /// reviewer checks out a commit by its whole number: a branch in the working copy can be old, and the code under review can
    /// move it.
    pub(crate) fn take(&mut self, now: &Now, what: &str) -> Result<String> {
        let number = |text: &str| text.parse().ok().filter(|_| text.len() < 10 && text.bytes().all(|sign| sign.is_ascii_digit()));
        if self.can != Role::Review {
            let (files, what) = what.strip_prefix(FILES).map_or((false, what), |rest| (true, rest));
            let Some(issue) = number(what) else { return Ok(String::new()) };
            self.in_run(Some(issue))?; // first, so that the refusal says which task the run is for
            // Its branch holds nobody's work any more: no lock, and no task of this session.
            if files && now.is_over(&self.mine, issue)? {
                return Ok(String::new());
            }
            if self.can.writes() {
                now.not_begun(&self.mine, issue)?;
                now.not_ordered_behind(issue)?;
            }
            self.lock(now, Name::Issue(issue))?;
            // A rework reads what the last session left, before its first push.
            if self.can.writes() {
                self.scratch_of(now, issue);
            }
            return Ok(String::new());
        }
        let names = |pull: &&github::data::Pull| {
            number(what) == Some(pull.number) || pull.head.branch == what || what.len() > 6 && pull.head.sha.starts_with(what)
        };
        let pulls = now.open_pulls()?;
        let Some(pull) = pulls.iter().find(names) else { return Ok(String::new()) };
        if number(what).is_none() && !is_whole(what) {
            return fail(format!(
                "check #{} out by its commit, so that your verdict is about what you read: git fetch origin && git checkout --detach {}",
                pull.number, pull.head.sha
            ));
        }
        self.lock(now, Name::Pull(pull.number))?;
        // The reviewer reads what the builder put there.
        if let Some(issue) = whole_task(&pull.head.branch) {
            self.scratch_of(now, issue);
        }
        Ok(String::new())
    }

    /// What other agents work on, here and on other computers, as `{"issue-5": "who"}`.
    pub(crate) fn held(&mut self, now: &Now) -> Result<String> {
        let mut found: BTreeMap<String, String> = BTreeMap::new();
        if self.can.writes() {
            let begun = now.begun(&self.mine)?.into_iter();
            found.extend(begun.filter_map(|(issue, work)| Some((Name::Issue(issue).to_string(), work.into_iter().next()?.0))));
        }
        found.extend(self.locks.held(&now.hands)?.into_iter().filter_map(|held| Some((held.name?.to_string(), held.said))));
        // The supervisor's orders are in the runner's record alone, so a session hears them here: `pulsar pulls` needs them.
        let supervised = Acted::of(self.project.computer, self.project.routine.repo())?;
        let orders = supervised.orders.iter().filter(|one| one.holds());
        found.extend(orders.map(|one| (format!("after-{}-{}", one.task, one.first), "the supervisor's order".to_string())));
        Ok(json!(found).to_string())
    }

    pub(crate) fn push(&mut self, now: &Now, name: &str, request: &Request) -> Result<String> {
        let Request::Push { branch, sha, was, new, force, dry } = request else { return fail("this is no push") };
        self.is_for(&[Role::Code, Role::Research])?;
        self.own_branch(now, branch)?;
        if !*dry {
            self.in_run(issue_of(branch)?)?;
        }
        let commits = Commits::with(now.hands.tray()?, &now.clone)?;
        let sha = if sha.is_empty() && *dry { commits.tip(&now.clone.default) } else { sha.clone() };
        if !is_whole(&sha) || !was.is_empty() && !is_whole(was) {
            return fail("a push names whole commit ids");
        }
        let (there, short, issue) = (commits.tip(branch), &sha[..10], issue_of(branch)?.filter(|_| !dry));
        // What this session sent itself. Its commit alone says nothing: a claim has no commit of its own, so the claim of
        // another computer is the same one. The note lies where no session writes.
        let note = self.beside().join(SENT);
        let sent = |all: &Table| all.get(branch).and_then(Value::as_str) == Some(sha.as_str());
        if there == sha && !dry && (*was == sha || sent(&files::note(&note))) {
            // An answer that the session did not hear: it asks again, and nothing is left to do.
            let counted = issue.map(|issue| self.claim(now, issue).map(|new| (issue, new))).transpose()?;
            self.settled(counted, true)?;
            return Ok(format!("{branch} is at {short} on GitHub"));
        }
        if *new {
            commits.take(self.work, name, &sha)?;
        } else if !commits.has(&sha) {
            return fail("GitHub does not have this commit. Run `git fetch origin`, then try again");
        }
        commits.are_ours(&sha, &self.project.bot.email)?;
        if there != *was {
            return fail(if was.is_empty() {
                format!("`{branch}` exists already: another session has this task. Take the next one")
            } else {
                format!("`{branch}` changed on GitHub since you read it. Run `git fetch origin`, and bring its commits into yours")
            });
        }
        if !was.is_empty() && !force && !commits.contains(&sha, was) {
            return fail("this push would drop commits that are on GitHub. After a rebase of your own branch, use `pulsar push --force`");
        }
        // Before the push: a milestone that cannot be read holds its task, and nothing of it goes to GitHub.
        let task = issue.map(|issue| now.target_of(Some(issue)).map(|target| (issue, target))).transpose()?;
        let into = task.as_ref().map_or_else(|| self.project.routine.text("target"), |(_, target)| target.branch());
        let changed = commits.changed(&sha, into)?;
        let touched = protected(&changed, self.project.protected);
        if !touched.is_empty() {
            return fail(format!(
                "this branch changes protected files, which only the human changes: {}. Take that change out: `git checkout origin/HEAD -- \
                 <file>`, then commit. To propose it, ask with `pulsar ask`",
                shown(&touched, 8)
            ));
        }
        let to = format!("refs/heads/{branch}");
        if *dry {
            commits.tray.try_push(&sha, &to, was).map_err(|why| not_pushed(branch, why))?;
            return Ok(format!("{branch} could go to GitHub"));
        }
        let counted = issue.map(|issue| self.claim(now, issue).map(|new| (issue, new))).transpose()?;
        // Noted before the push: a runner that stops right after it knows its own work.
        let mut all = files::note(&note);
        let before = all.insert(branch.clone(), sha.clone().into());
        files::write_private(&note, &Value::Object(all.clone()).to_string())?;
        let done = commits.tray.push(&sha, &to, was);
        if matches!(done, Err(NotPushed::Moved | NotPushed::Declined(_))) {
            match before {
                Some(before) => all.insert(branch.clone(), before),
                None => all.remove(branch),
            };
            files::write_private(&note, &Value::Object(all).to_string())?;
        }
        // Without a clear answer the task counts: the branch can be there.
        self.settled(counted, !matches!(done, Err(NotPushed::Moved | NotPushed::Declined(_))))?;
        done.map_err(|why| not_pushed(branch, why))?;
        if let Some((issue, target)) = &task {
            now.start(*issue, target)?;
            // A rework goes on with an open pull request, and opens none: the next task counts it as this one's.
            if let Some(pull) = now.open_pulls().ok().into_iter().flatten().find(|pull| pull.head.branch == *branch) {
                memory::opened(self.work, pull.number, *issue).map_err(crate::desk::no)?;
            }
        }
        Ok(format!("{branch} is at {short} on GitHub"))
    }

    /// Note whether the session has the task that a push counted.
    pub(crate) fn settled(&self, counted: Option<(u64, bool)>, has: bool) -> Result<()> {
        match counted {
            Some((issue, true)) => settle(self.work, &[(&issue.to_string(), has)]).map_err(crate::desk::no),
            _ => Ok(()),
        }
    }

    /// Open the pull request of a pushed branch, into the target, or give an open one its new text.
    pub(crate) fn pull(&mut self, now: &Now, branch: &str, title: &str, body: &str) -> Result<String> {
        self.is_for(&[Role::Code])?;
        self.own_branch(now, branch)?;
        self.in_run(issue_of(branch)?)?;
        let (title, body) = (one_spaced(title), body.trim());
        let target = now.target_of(issue_of(branch)?)?;
        let sha = now.tip(branch);
        if sha.is_empty() {
            return fail(format!("`{branch}` is not on GitHub: `pulsar push` first"));
        }
        if title.is_empty() {
            return fail("the pull request has no title");
        }
        calls_nobody(&format!("{title}\n{body}"))?;
        let issue = issue_of(branch)?;
        let closes = closed_by(body);
        if let Some(issue) = issue
            && (!pattern(&format!(r"^Fixes #{issue}: \S")).is_match(body) || closes.iter().any(|one| *one != issue.to_string()))
        {
            return fail(format!(
                "one pull request is for one issue. The text starts with `Fixes #{issue}: <what fixed it>`, and closes no other issue"
            ));
        }
        shows_its_effect(body)?;
        for number in &closes {
            let number = number.parse().map_err(|_| Fault::new(format!("there is no issue #{number}")))?;
            memory::trusted_issue(self.work, now.hands.github(), number, true).map_err(crate::desk::no)?;
        }
        let changed = Commits::with(now.hands.tray()?, &now.clone)?.changed(&sha, target.branch())?;
        let touched = protected(&changed, self.project.protected);
        if !touched.is_empty() {
            return fail(format!("this branch changes protected files: {}", shown(&touched, 8)));
        }
        if changed.is_empty() {
            return fail("this branch changes nothing yet");
        }
        let of_the_ci: Vec<&str> =
            changed.iter().map(String::as_str).filter(|name| CI.iter().any(|folder| touches(name, folder))).collect();
        if !of_the_ci.is_empty() && of_the_ci.len() < changed.len() {
            return fail(format!("a change of the CI goes alone in its own pull request. Take {} out of this one", shown(&of_the_ci, 5)));
        }
        memory::well_written(self.work, "pull request", body).map_err(crate::desk::no)?;
        let github = now.hands.github();
        let there = now.open_pulls()?.into_iter().find(|pull| pull.head.branch == branch && pull.base.branch == target.branch());
        let (number, address, what) = if let Some(pull) = there {
            github.patch(&format!("/pulls/{}", pull.number), &json!({"title": title, "body": body}))?;
            (pull.number, pull.html_url, "has the new text")
        } else {
            let made = github.post("/pulls", &json!({"title": title, "body": body, "head": branch, "base": target.branch()}))?;
            let number =
                made["number"].as_u64().ok_or_else(|| Fault::new("GitHub did not say the number of the pull request: look there"))?;
            (number, made["html_url"].as_str().unwrap_or("").to_string(), "is open")
        };
        if !of_the_ci.is_empty() {
            github.post(&format!("/issues/{number}/labels"), &json!({"labels": ["ci"]}))?;
        }
        if let Some(issue) = issue {
            memory::opened(self.work, number, issue).map_err(crate::desk::no)?;
        }
        Ok(format!("#{number} {what}: {address}"))
    }

    /// Delete a work branch: this agent's own, or one that is finished or was never used.
    pub(crate) fn drop_branch(&mut self, now: &Now, branch: &str) -> Result<String> {
        let word = r"[A-Za-z0-9_][A-Za-z0-9_.-]*";
        if !pattern(&format!("^{PREFIX}{word}/{word}$")).is_match(branch) || branch.ends_with('\n') || now.is_shut(branch) {
            return fail(format!("only a work branch, `{PREFIX}<agent>/<name>`, can be deleted"));
        }
        self.in_run(issue_of(branch)?)?;
        let sha = now.tip(branch);
        if sha.is_empty() {
            return Ok(format!("{branch} is not on GitHub"));
        }
        if !(self.can.writes() && branch.starts_with(&self.mine)) && !now.is_finished(branch, &sha)? {
            return fail(format!("`{branch}` has work that is merged nowhere, or somebody touched its issue in the last hour. Leave it"));
        }
        now.delete(branch, &sha)?;
        Ok(format!("{branch} is deleted"))
    }
}

fn shown(names: &[&str], most: usize) -> String {
    names.iter().take(most).copied().collect::<Vec<_>>().join(", ")
}

/// A pull request shows what it changed, and says it in one plain sentence for the person.
fn shows_its_effect(body: &str) -> Result<()> {
    if !pattern(r"(?i)#+ *before and after|no effect claimed").is_match(body) {
        return fail(
            "the pull request does not show its effect. Add a section `## Before and after`, with both values or files and the commands \
             (PROTOCOL.md says how), or the line `No effect claimed: <why>`",
        );
    }
    let line = pattern(r"(?im)^[ \t]*(?:[-*+][ \t]+)?[*_]{0,2}For the person:[*_]{0,2}[ \t]*(.*?)[ \t]*\r?$");
    let said = line.captures_iter(body).map(|found| found[1].to_string()).find(|line| !line.is_empty()).unwrap_or_default();
    let faults = sentence_faults(&said);
    if faults.is_empty() {
        return Ok(());
    }
    fail(format!(
        "add the line `For the person: <what changes for them>`. The person reads it in the report and when they merge, and did not follow \
         the work. Now the line {}",
        faults.join("; it ")
    ))
}

/// What is wrong with one plain sentence for a person who did not follow the work.
fn sentence_faults(text: &str) -> Vec<String> {
    let (text, words) = (text.trim(), text.split_whitespace().count());
    if text.is_empty() {
        return vec!["is missing".into()];
    }
    let mut faults = Vec::new();
    if text.chars().count() > 200 || text.chars().any(|sign| sign.is_ascii_control()) {
        faults.push("is one line of 200 characters at most".into());
    }
    if words > 20 {
        faults.push(format!("has {words} words, 20 at most"));
    }
    if pattern(r"[.!?]\s+\S").is_match(text) {
        faults.push("is one sentence, not more".into());
    }
    if pattern(r"`|https?://|#[0-9]|\w\(\)|[^\W_]_[^\W_]|\w/[\w./-]*\.\w").is_match(text) {
        faults.push("holds no code, path, link or number of an issue: say what changes for the person".into());
    }
    faults
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_form_that_closes_an_issue_is_seen() {
        let body = "Fixes #5: x\ncloses: #6, Resolved acme/demo#7 and FIX https://github.com/acme/demo/issues/8. It prefixes #9";
        assert_eq!(closed_by(body), ["5", "6", "7", "8"]);
    }

    #[test]
    fn the_line_for_the_person_is_short_and_holds_no_code() {
        let of = |line: &str| shows_its_effect(&format!("Fixes #5: x\n\n{line}\n\nNo effect claimed: docs."));
        let long = format!("For the person:{}.", " word".repeat(21));
        for (line, why) in [
            (long.as_str(), "21 words"),
            ("For the person: See src/app/list.py for it.", "no code"),
            ("For the person: Closes #5.", "no code"),
        ] {
            let said = of(line);
            assert!(said.as_ref().is_err_and(|fault| fault.to_string().contains(why)), "{line}: {said:?}");
        }
        assert_eq!(of("for the person: Search and/or filter in 1.5 s, not 4."), Ok(()));
    }

    #[test]
    fn a_pull_request_says_what_it_changes() {
        let good = "Fixes #5: x\n\n- **For the person:** The list opens faster.\r\n\n## Before and after";
        assert_eq!(shows_its_effect(good), Ok(()));
        for bad in [
            "For the person: The list opens faster.",
            "No effect claimed: x",
            "No effect claimed: x\nFor the person:",
            "No effect claimed: x\nFor the person: See `a`.",
            "No effect claimed: x\nFor the person: It is fast. It is good.",
        ] {
            assert!(shows_its_effect(bad).is_err(), "{bad}");
        }
    }
}
