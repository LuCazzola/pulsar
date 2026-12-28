//! What a session decides about the work of others: a verdict, a merge, and the points against a result.
use std::time::{Duration, Instant};

use base::supervisor::Acted;
use base::text::{cut, pattern, plain_line};
use base::{Fault, Result, fail, files};
use github::data::{Comment, Issue, Pull, Run};
use github::labels::Labels;
use github::order;
use github::records::signed;
use github::reviews::{Checks, REVIEW, approval, checks_for, failed_by_the_ci, is_approved, rounds, sent_back_mark};
use github::takeback;
use github::trust::Whose;
use github::way;
use github::writing::calls_nobody;
use github::{Asks, Session, reading};
use guard::note::{Note, Role, beside};
use guard::notebook::{self, Entry};
use guard::session::runner as memory;
use guard::strict;
use guard::trust::Standing;
use guard::writing::is_header;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

use crate::after::close;
use crate::commits::{Commits, protected};
use crate::desk::no;
use crate::project::{Now, issue_of, whole_task};
use crate::request::Target;
use crate::{Desk, Name};

/// A second try after a cut line comes soon.
const AGAIN_SECONDS: i64 = 3600;
/// What `--find` takes and gives: the signs of its words, the lines of an answer, the signs of a line and the jobs of a run.
const FIND_SIGNS: usize = 200;
const FOUND_LINES: usize = 50;
const LINE_SIGNS: usize = 400;
const SEARCHED_JOBS: usize = 20;
/// After this time a search starts no further log. One call may take 30 seconds more, and a session waits 240 for its answer.
const SEARCH_TIME: Duration = Duration::from_secs(120);
/// Where `Api::log` stops to read. A text of this length is taken as cut.
const LOG_READ: usize = 20_000_000;
const HOW_TO_NAME_THE_FAILURE: &str = "security work is listed here, so a send-back names what fails, in a line of its own: \
    `Fails: <the number of a line under \"Attack cases\", or several, such as 1, 2>`, `Fails: check <the first words of an acceptance check>`, or \
    `Fails: the last release refused <what>`. A new form of attack that was open before is a ticket. Nothing was posted";
/// The one pull request and commit that a session has decided, in the folder of its run, which the session cannot write.
const DECIDED: &str = "decided.json";
const RULE_HEADING: &str = "## General rule";
const HOW_TO_NAME_THE_RULE: &str = "this pull request was sent back before, so name the general rule that it breaks: the next change \
    then covers each case of it, and not only your last example. Write it under a line `## General rule`. Nothing was posted";

/// Why a send-back is no review round. The reviewer gives it, and GitHub has to say the same.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spared {
    Conflict,
    Ci,
}

impl Spared {
    fn named(word: Option<&str>) -> Result<Option<Spared>> {
        match word {
            None => Ok(None),
            Some("conflict") => Ok(Some(Spared::Conflict)),
            Some("ci") => Ok(Some(Spared::Ci)),
            Some(_) => fail("the reason of a send-back is `conflict` or `ci`, or none. Nothing was posted"),
        }
    }
}

/// How the merge of one pull request went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Merging {
    Merged(String),
    /// It is approved, and why it does not merge now.
    Waits(String),
    /// It is not approved, or a person merges it.
    Left,
}

impl Desk<'_> {
    /// The pull request that this session decided, with its commit.
    pub fn decided(&self) -> Option<(u64, String)> {
        Desk::decided_in(self.beside())
    }

    /// The same for the session that had its working copy in this folder of a run.
    pub fn decided_in(folder: &Path) -> Option<(u64, String)> {
        let note = files::note(&folder.join(DECIDED));
        Some((note.get("number")?.as_u64()?, note.get("sha")?.as_str()?.to_string()))
    }

    /// The pull request that a reviewer names, when it is one that the reviewer decides.
    fn reviewed(&mut self, now: &Now, number: u64, doing: &str) -> Result<Pull> {
        let pull: Pull = now.hands.github().get(&format!("/pulls/{number}"))?;
        if pull.number != number || pull.state != "open" {
            return fail(format!("#{number} is not open"));
        }
        now.is_decided_here(&pull, doing)?;
        self.lock(now, Name::Pull(number))?;
        Ok(pull)
    }

    /// The reviewer's decision, whole: the comment, the status on the commit that was read, and then the merge, or the issue back
    /// to its author.
    pub(crate) fn verdict(
        &mut self,
        now: &Now,
        number: u64,
        named: Option<&str>,
        approve: bool,
        reason: Option<&str>,
        body: &str,
    ) -> Result<String> {
        self.is_for(&[Role::Review])?;
        let reason = Spared::named(reason)?;
        if approve && reason.is_some() {
            return fail("a reason is for a send-back, not for an approval. Nothing was posted");
        }
        let read = memory::decided(self.work, "verdict", number, approve).map_err(no)?;
        let doing = "posting its status";
        let pull = self.reviewed(now, number, doing)?;
        let (sha, github) = (&pull.head.sha, now.hands.github());
        if now.policy.whose(&pull) == Whose::Agent {
            let supervised = Acted::of(self.project.computer, self.project.routine.repo())?;
            let first = order::held_change(github, &now.policy, &pull, &supervised)?;
            if !first.is_empty() {
                return fail(format!(
                    "#{number} waits: {} goes first by {}. Take another one. Nothing was posted",
                    order::numbers(&first),
                    order::whose(&supervised, order::tasks_of(&pull))
                ));
            }
        }
        // The tests of the first one ran in this working copy, so it takes no second look. The same commit again is an answer
        // that the session did not hear. A note that cannot be read refuses: only no note at all means that nothing is decided.
        let note = self.beside().join(DECIDED);
        let this = json!({"number": number, "sha": sha});
        if let Some(decided) = files::object(&note)?
            && Value::Object(decided.clone()) != this
        {
            return fail(format!(
                "this session has decided already, and it decides one pull request. The next session takes #{number}: write your report \
                 and end. Nothing was posted"
            ));
        }
        // Nothing of the working copy counts here, because the code under review runs there too.
        if !read.contains(sha) || named.is_some_and(|named| !sha.starts_with(&named.to_lowercase())) {
            return fail(format!(
                "#{number} is at {}, and you did not check that commit out in this session. Run `git fetch origin && git checkout --detach \
                 {sha}`, read that, then decide",
                sha.chars().take(10).collect::<String>()
            ));
        }
        if body.trim().is_empty() {
            return fail("say in the text what you checked, or what must change");
        }
        calls_nobody(body)?;
        // A status is the commit's, so it counts for each pull request with this head.
        for other in now.ours(&format!("/commits/{sha}/pulls"))? {
            if other.state != "closed" && other.head.sha == *sha {
                now.is_decided_here(&other, doing)?;
            }
        }
        let of_an_agent = now.policy.whose(&pull) == Whose::Agent;
        if approve {
            if let Some(why) = why_unchecked(now, sha)? {
                return fail(format!("{why} of #{number}: do not approve it now. Send it back when a check failed, else look again later"));
            }
            if of_an_agent {
                let changed = Commits::with(now.hands.tray()?, &now.clone)?.changed(sha, &pull.base.branch)?;
                let touched = protected(&changed, self.project.protected);
                if !touched.is_empty() {
                    let some = touched.into_iter().take(5).collect::<Vec<_>>().join(", ");
                    return fail(format!("#{number} changes protected files ({some}), which no agent does: send it back"));
                }
            }
        }
        match (reason, pull.mergeable) {
            (Some(Spared::Conflict), None) => {
                return fail(format!("GitHub has not said yet whether #{number} merges: try again in a minute. Nothing was posted"));
            }
            (Some(Spared::Conflict), Some(true)) => {
                return fail(format!(
                    "#{number} has no conflict, so this send-back is a review round: leave the reason out. Nothing was posted"
                ));
            }
            (Some(Spared::Ci), _) if !failed_by_the_ci(now.hands.github(), &now.policy, sha, &pull.base.branch)? => {
                return fail(format!(
                    "no failed check of #{number} is the CI's own fault, or one still runs: this send-back is a review round, so leave the \
                     reason out. Nothing was posted"
                ));
            }
            _ => {}
        }
        // A conflict after the approval is no fault of the work either, also when the reviewer gives no reason.
        let conflict = reason == Some(Spared::Conflict)
            || !approve && reason.is_none() && pull.mergeable == Some(false) && is_behind_its_approval(now, number, &pull)?;
        let spared = conflict || reason == Some(Spared::Ci);
        let body = if approve {
            body.to_string()
        } else if spared {
            let said = if conflict { format!("{}\n\n{}", take_in(&pull.base.branch), body.trim()) } else { body.trim().to_string() };
            format!("{said}\n\n{}", sent_back_mark(sha, false))
        } else {
            if of_an_agent && self.names_no_failure(now, &pull, body)? {
                return fail(HOW_TO_NAME_THE_FAILURE);
            }
            if rounds(now.hands.github(), &now.policy, number, sha)?.real > 0 && !names_a_rule(body) {
                return fail(HOW_TO_NAME_THE_RULE);
            }
            format!("{}\n\n{}", body.trim(), sent_back_mark(sha, true))
        };
        // Before anything is posted: after a fault in between, this session still takes no other one.
        files::write_whole(&note, &this.to_string())?;
        self.say(now, number, &body)?;
        // Each send-back posts a failed status: it ends an approval, and marks the commit as decided.
        let (state, words) = if approve {
            ("success", approval(number, &pull.base.branch))
        } else if conflict {
            ("failure", "Take the target in".to_string())
        } else if spared {
            ("failure", "The CI failed, not the work".to_string())
        } else {
            ("failure", "The reviewer sent it back".to_string())
        };
        github.post(&format!("/statuses/{sha}"), &json!({"state": state, "context": REVIEW, "description": words}))?;
        if approve {
            if self.project.is_paused() {
                return Ok(format!("#{number} is approved. Pulsar is paused, so nothing merges now"));
            }
            return Ok(match merge_one(now, number) {
                Ok(Merging::Merged(line) | Merging::Waits(line)) => self.fit(&line),
                Ok(Merging::Left) => format!("#{number} is approved, and waits for the human to merge it"),
                // The approval is there, and the runner tries the merge again after the pass.
                Err(fault) => self.fit(&format!("#{number} is approved, and did not merge now: {}", fault.first_line())),
            });
        }
        // Nobody reworks a change that is taken back: it is closed, and the runner frees its task for a builder.
        if of_an_agent && takeback::is_one(&pull.head.branch) {
            github.patch(&format!("/pulls/{number}"), &json!({"state": "closed"}))?;
            return Ok(format!("#{number} is closed. A builder undoes the change by hand"));
        }
        if let Some(issue) = issue_of(&pull.head.branch)?.filter(|_| of_an_agent) {
            self.move_issue(now, issue, "changes-requested")?;
        }
        Ok(if conflict {
            format!("#{number} goes back to take `{}` in. This is no review round", pull.base.branch)
        } else if spared {
            format!("#{number} is sent back for the CI. This is no review round")
        } else {
            format!("#{number} is sent back")
        })
    }

    /// Whether a verdict on listed security work does not name what fails. Work whose checks failed needs no such line.
    fn names_no_failure(&self, now: &Now, pull: &Pull, verdict: &str) -> Result<bool> {
        let Some(number) = issue_of(&pull.head.branch)? else { return Ok(false) };
        let issue: Issue = now.hands.github().get(&format!("/issues/{number}"))?;
        let body = issue.body.as_deref().unwrap_or("").replace("\r\n", "\n");
        if !strict::has_attacks(&body) || matches!(checks_for(now.hands.github(), &now.policy, &pull.head.sha)?, Checks::Failure) {
            return Ok(false);
        }
        let of_milestone = issue.milestone.as_ref().map(|one| {
            let by = one.creator.as_ref();
            let (kind, login) = by.map_or(("", ""), |by| (by.kind.as_str(), by.login.as_str()));
            strict::set_by(kind, login, one.description.as_deref().unwrap_or(""))
        });
        let chosen = of_milestone.transpose().map_err(Fault::new)?.unwrap_or_default();
        let listed = strict::SECURITY.holds(&chosen, &Note::of(self.work).map_err(no)?.strict).0 == "listed";
        Ok(listed && !strict::names_a_failure(verdict, &body))
    }

    /// Merge what the reviewer approved, at the approved commit.
    pub(crate) fn merge(&mut self, now: &Now, number: u64) -> Result<String> {
        self.is_for(&[Role::Review])?;
        memory::decided(self.work, "merge", number, false).map_err(no)?;
        let there: Pull = now.hands.github().get(&format!("/pulls/{number}"))?;
        if there.merged == Some(true) {
            return Ok(format!("#{number} is merged already"));
        }
        self.reviewed(now, number, "merging it")?;
        match merge_one(now, number)? {
            Merging::Merged(line) => Ok(self.fit(&line)),
            Merging::Waits(line) => fail(line),
            Merging::Left => fail(format!(
                "#{number} is not merged: its last commit has no approval of the reviewer (`pulsar verdict` gives it), or the human merges it"
            )),
        }
    }

    /// What an agent found against a result, once for each question, and the way back to the one who answers it.
    pub(crate) fn challenge(&mut self, now: &Now, number: u64, body: &str) -> Result<String> {
        self.is_for(&[Role::Challenge])?;
        memory::decided(self.work, "challenge", number, false).map_err(no)?;
        let points = body.trim();
        if points.is_empty() {
            return fail("say what you did to break its result");
        }
        let weak = weak_points(points);
        if !weak.is_empty() {
            return fail(format!("each point needs a number or a run, or it is an opinion: {}", weak.join("; ")));
        }
        calls_nobody(points)?;
        self.in_run(Some(number))?;
        let github = now.hands.github();
        memory::trusted_issue(self.work, github, number, false).map_err(no)?;
        let (note, issue) = (Note::of(self.work).map_err(no)?, github.get::<Issue>(&format!("/issues/{number}"))?);
        let labels = issue.label_names();
        let waits = labels.contains(&&*Labels::noted(&note.labels).name("in-review"));
        if !waits || note.mark.as_deref().is_some_and(|mark| !mark.is_empty() && !labels.contains(&mark)) {
            return fail(format!("#{number} is no result that waits for you: `pulsar issues` lists those in `in-review`"));
        }
        let text = format!("### Points against the result\n\n{points}");
        let comments: Vec<Value> = github.all(&format!("/issues/{number}/comments"))?;
        if notebook::entries(&comments, &now.policy.trust).contains(&Entry::Points) && !self.said(now, number, &text)? {
            return fail(format!("#{number} has its points already, and they are written once for each question"));
        }
        self.lock(now, Name::Issue(number))?;
        self.say(now, number, &text)?;
        self.move_issue(now, number, "changes-requested")?;
        Ok(format!("your points are on #{number}, and its author answers them"))
    }

    /// A record on a pull request, which a session's own token cannot write there.
    pub(crate) fn comment(&mut self, now: &Now, number: u64, body: &str) -> Result<String> {
        if !is_header(body) {
            return fail("a comment starts with the header line: `pulsar record` writes it");
        }
        calls_nobody(body)?;
        let github = now.hands.github();
        now.is_no_strangers(&github.get(&format!("/pulls/{number}"))?, "a comment")?;
        self.pull_in_run(now, number)?;
        if !self.said(now, number, body.split_once('\n').map_or("", |(_, text)| text))? {
            github.post(&format!("/issues/{number}/comments"), &json!({"body": body}))?;
        }
        Ok(format!("commented on #{number}"))
    }

    /// The end of the log of each job that failed in a run, or each line of its log that holds the words `find`. The log
    /// lies on another host, which no session reaches.
    pub(crate) fn log(&mut self, now: &Now, run: u64, find: Option<&str>) -> Result<String> {
        let github = now.hands.github();
        let about: Run = github.get(&format!("/actions/runs/{run}"))?;
        if !reading::is_own(&about, &now.policy) {
            return fail("this run is of a fork or another repository, so its log is anybody's text: leave it");
        }
        if let Some(words) = find {
            if words.trim().is_empty() {
                return fail("`--find` needs some words");
            }
            if words.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
                return fail("`--find` takes words on one line");
            }
            if words.chars().count() > FIND_SIGNS {
                return fail(format!("`--find` takes {FIND_SIGNS} signs at most"));
            }
        }
        let mut jobs: Vec<Job> = github.all_under(&format!("/actions/runs/{run}/jobs"), "jobs")?;
        if let Some(words) = find {
            let finished = about.status.as_deref() == Some("completed");
            return Ok(search(|job| github.log(job), jobs, finished, words, SEARCH_TIME));
        }
        jobs.retain(|job| matches!(job.conclusion.as_deref(), Some("failure" | "timed_out")));
        let mut out = Vec::new();
        for job in jobs.iter().take(5) {
            let lines: Vec<String> = log_lines(&github.log(job.id)?).map(|line| line.chars().take(LINE_SIGNS).collect()).collect();
            out.push(format!("=== {}: {}", job.name, job.conclusion.as_deref().unwrap_or("")));
            out.extend(lines[lines.len().saturating_sub(150)..].iter().cloned());
        }
        if out.is_empty() {
            let state = about.conclusion.or(about.status).unwrap_or_else(|| "not known".into());
            let how = match state.as_str() {
                "success" => format!(". `pulsar runs --log {run} --find \"<words>\"` gives the lines of its log that hold these words"),
                _ => String::new(),
            };
            return Ok(format!("no job of this run failed: it is {state}{how}"));
        }
        Ok(out.join("\n"))
    }

    // --- what they share ---

    /// Whether the agents said this just now: a second try after a cut line writes nothing twice.
    fn said(&self, now: &Now, number: u64, text: &str) -> Result<bool> {
        let since = jiff::Timestamp::now().as_second() - AGAIN_SECONDS;
        let comments: Vec<Comment> = now.hands.github().all(&format!("/issues/{number}/comments"))?;
        Ok(comments.iter().any(|comment| {
            now.policy.standing(comment.user.as_ref()) == Some(Standing::Agents)
                && comment.when().parse::<jiff::Timestamp>().is_ok_and(|when| when.as_second() > since)
                && comment.text().split_once('\n').is_some_and(|(_, said)| said.trim() == text.trim())
        }))
    }

    /// Comment under the header of the session, once.
    fn say(&self, now: &Now, number: u64, text: &str) -> Result<()> {
        if self.said(now, number, text)? {
            return Ok(());
        }
        let session = Session::of(beside(self.work, "session.json"))?;
        now.hands.github().post(&format!("/issues/{number}/comments"), &json!({"body": signed(&session, text)?})).map(drop)
    }

    /// Give an issue one work state.
    fn move_issue(&self, now: &Now, number: u64, state: &str) -> Result<()> {
        let (note, github) = (Note::of(self.work).map_err(no)?, now.hands.github());
        let issue: Issue = github.get(&format!("/issues/{number}"))?;
        let labels = Labels::noted(&note.labels).moved(&issue.label_names(), state);
        github.patch(&format!("/issues/{number}"), &json!({"labels": labels})).map(drop)
    }
}

fn take_in(target: &str) -> String {
    format!("Take the target in: merge `origin/{target}` into this branch, settle the conflict, and push. This is no review round.")
}

/// Whether the work itself passed: the reviewer approved this commit, or no check could run on it.
fn is_behind_its_approval(now: &Now, number: u64, pull: &Pull) -> Result<bool> {
    let sha = &pull.head.sha;
    let needed = base::tables::says(base::tables::table(now.project.settings, "ci").get("runs_checks"));
    let unchecked = needed && matches!(checks_for(now.hands.github(), &now.policy, sha)?, Checks::None);
    Ok(unchecked || is_approved(now.hands.github(), &now.policy, sha, number, &pull.base.branch)?)
}

/// Whether the text has the fixed heading, with words under it.
fn names_a_rule(body: &str) -> bool {
    let mut below = body.lines().skip_while(|line| line.trim() != RULE_HEADING).skip(1);
    below.find(|line| !line.trim().is_empty()).is_some_and(|line| !line.starts_with('#'))
}

/// Why the checks of a commit let nothing merge, None when they do.
fn why_unchecked(now: &Now, sha: &str) -> Result<Option<&'static str>> {
    // Any word there counts as yes, as the page and Python read it: `"true"` in quotes may not end the wait for a check.
    let needed = base::tables::says(base::tables::table(now.project.settings, "ci").get("runs_checks"));
    Ok(match checks_for(now.hands.github(), &now.policy, sha)? {
        Checks::Failure => Some("a check failed"),
        Checks::Pending => Some("a check still runs"),
        Checks::None if needed => Some("no check ran, and `[ci] runs_checks` is true, for the last commit"),
        Checks::None | Checks::Success => None,
    })
}

/// Whether a pull request into a goal's branch brings commits of the branch where the goal goes next.
fn brings_the_next(now: &Now, pull: &Pull, target: &Target) -> Result<bool> {
    let usual = now.target()?;
    let Some(issue) = whole_task(&pull.head.branch).filter(|_| *target != usual) else { return Ok(false) };
    let issue: Issue = now.hands.github().get(&format!("/issues/{issue}"))?;
    let computer = now.project.computer;
    let next =
        issue.milestone.as_ref().and_then(|one| way::trusted(computer, now.project.routine.repo(), one, &now.clone.default).ok()?.next);
    let next = now.tip(next.as_ref().map_or(usual.branch(), |next| next.branch()));
    let common = now.clone.git(&["merge-base", &pull.head.sha, &next]);
    Ok(common.ok && !now.clone.git(&["merge-base", "--is-ancestor", &common.text(), &now.tip(target.branch())]).ok)
}

/// Merge one pull request that the reviewer approved. Only an agent's, into the target of its constellation, and only at the
/// commit that was approved: a push in between stops it.
pub(crate) fn merge_one(now: &Now, number: u64) -> Result<Merging> {
    let github = now.hands.github();
    let mut pull: Pull = github.get(&format!("/pulls/{number}"))?;
    // Before anything is looked up for it: a stranger's branch can name any issue.
    if now.policy.whose(&pull) != Whose::Agent {
        return Ok(Merging::Left);
    }
    let target = now.target_of(whole_task(&pull.head.branch))?;
    if now.merges.branches.iter().any(|branch| branch == target.branch()) {
        return Ok(Merging::Left);
    }
    let sha = &pull.head.sha;
    if pull.number != number || pull.base.branch != target.branch() || pull.draft || pull.state != "open" {
        return Ok(Merging::Left);
    }
    if !is_approved(github, &now.policy, sha, number, target.branch())? {
        return Ok(Merging::Left);
    }
    let supervised = Acted::of(now.project.computer, now.project.routine.repo())?;
    let first = order::held_change(github, &now.policy, &pull, &supervised)?;
    if !first.is_empty() {
        let (first, whose) = (order::numbers(&first), order::whose(&supervised, order::tasks_of(&pull)));
        return Ok(Merging::Waits(format!("#{number} is approved and waits: {first} goes first by {whose}")));
    }
    if let Some(why) = why_unchecked(now, sha)? {
        return Ok(Merging::Waits(format!("#{number} is approved and waits: {why}")));
    }
    if pull.changed_files.is_none() {
        return Err(Fault::new(format!("GitHub did not say how many files #{number} changes")));
    }
    // GitHub lists the files of the branch as it is at that moment. The second look reads the very commit that merges.
    let kept = now.merges.are_the_owners(github, &pull)?
        || now.merges.keeps_files() && now.merges.keeps(&Commits::with(now.hands.tray()?, &now.clone)?.brings(sha, target.branch())?);
    if kept {
        return Ok(Merging::Left); // the page and `pulsar waiting` say that it waits for the owner
    }
    if pull.mergeable == Some(false) {
        let into = target.branch();
        return Ok(Merging::Waits(format!("#{number} is approved and does not merge cleanly into {into}: the reviewer sends it back")));
    }
    // A squash would forget that the next branch came in, and the same conflict would be there again. A merge commit holds
    // the reviewed tree only when the branch has all of its target.
    let how = if brings_the_next(now, &pull, &target)? {
        if !now.clone.git(&["merge-base", "--is-ancestor", &now.tip(target.branch()), sha]).ok {
            let into = target.branch();
            return Ok(Merging::Waits(format!("#{number} is approved and waits: merge `origin/{into}` into its branch first")));
        }
        "merge"
    } else {
        "squash"
    };
    let said = github.put(&format!("/pulls/{number}/merge"), &json!({"merge_method": how, "sha": sha}))?;
    let _ = now.delete(&pull.head.branch, sha); // else the runner does it after the pass
    pull.merge_commit_sha = said["sha"].as_str().map(str::to_string);
    // The merge stands whatever happens now: the runner closes after the pass what is still open.
    let closed = close(now, &[pull], true).unwrap_or_else(|fault| vec![format!("its task was not closed now: {}", fault.first_line())]);
    let line = [format!("#{number} merged: the reviewer had approved it")].into_iter().chain(closed).collect::<Vec<_>>();
    Ok(Merging::Merged(line.join("; ")))
}

/// The points that have neither a number nor a run in them.
fn weak_points(text: &str) -> Vec<String> {
    let points = pattern(r"(?m)^\s*(?:[-*]|[0-9]+[.)])\s+(.+)");
    let weak = points
        .captures_iter(text)
        .map(|found| found[1].to_string())
        .filter(|point| !point.contains(|sign: char| sign == '`' || sign.is_ascii_digit()));
    weak.map(|point| point.chars().take(80).collect()).take(3).collect()
}

#[derive(Deserialize)]
struct Job {
    id: u64,
    name: String,
    status: Option<String>,
    conclusion: Option<String>,
}

/// The lines of a job's log, without the colours and the time at the start.
fn log_lines(text: &str) -> impl Iterator<Item = String> {
    let text = pattern(r"\x1b\[[0-9;]*[A-Za-z]").replace_all(text.trim_start_matches('\u{feff}'), "").into_owned();
    let time = pattern(r"^\S+Z ");
    let lines: Vec<String> = text.lines().map(|line| time.replace(line, "").into_owned()).collect();
    lines.into_iter()
}

/// Each line that holds these words, under the name of its job, and what was not read. The words are plain text.
fn search(log: impl Fn(u64) -> Result<String>, jobs: Vec<Job>, finished: bool, words: &str, most: Duration) -> String {
    let words = plain_line(words).to_lowercase(); // as each line
    let begun = Instant::now();
    let [mut read, mut waits, mut long, mut lost, mut over, mut late] = [const { Vec::new() }; 6];
    let (mut out, mut found) = (Vec::new(), 0);
    for job in jobs {
        if job.conclusion.as_deref() == Some("skipped") {
            continue; // it ran nothing
        }
        let name = cut(&plain_line(&job.name), 100);
        if job.status.as_deref() != Some("completed") {
            waits.push(name);
        } else if read.len() + lost.len() == SEARCHED_JOBS {
            over.push(name);
        } else if begun.elapsed() >= most {
            late.push(name);
        } else if let Ok(text) = log(job.id) {
            if text.len() >= LOG_READ {
                long.push(name.clone());
            }
            let mut head = Some(format!("=== {name}"));
            for line in log_lines(&text).map(|line| plain_line(&line)).filter(|line| line.to_lowercase().contains(&words)) {
                if found < FOUND_LINES {
                    out.extend(head.take());
                    out.push(line.chars().take(LINE_SIGNS).collect());
                }
                found += 1;
            }
            read.push(name);
        } else {
            lost.push(name);
        }
    }
    let whole = finished && [&waits, &long, &lost, &over, &late].iter().all(|part| part.is_empty());
    if found == 0 {
        let of = if whole { "" } else { " of what was read" };
        let names = if read.is_empty() { "nothing".into() } else { read.join(", ") };
        out.push(format!("no line{of} holds these words. Read: {names}"));
    }
    if found > FOUND_LINES {
        out.push(format!("{} more lines hold these words and are left out: more words narrow them", found - FOUND_LINES));
    }
    if !finished {
        out.push("this run is not finished".into());
    }
    let notes = [
        (waits, "not finished, so with no log yet"),
        (long, "too long, so the rest was not read"),
        (lost, "no log could be read"),
        (over, "not read, after the first 20 jobs"),
        (late, "not read, for the search took too long"),
    ];
    out.extend(notes.into_iter().filter(|(names, _)| !names.is_empty()).map(|(names, what)| format!("{what}: {}", names.join(", "))));
    out.join("\n")
}

#[cfg(test)]
mod search_tests {
    use super::*;

    fn job(id: u64, name: &str, conclusion: &str) -> Job {
        Job { id, name: name.into(), status: Some("completed".into()), conclusion: Some(conclusion.into()) }
    }

    fn two() -> Vec<Job> {
        vec![job(1, "gate", "success"), job(2, "page", "failure"), job(3, "nightly", "skipped")]
    }

    #[test]
    fn each_line_comes_as_plain_text_under_its_job() {
        let log = |id| match id {
            1 => Ok("\u{feff}2026-12-28T10:00:00.1Z \u{1b}[32mThe page draws in 0.4 s\u{1b}[0m\r\nnothing else".into()),
            2 => Ok("2026-12-28T10:00:00.2Z THE PAGE DRAWS\u{7}\u{200b} [a.b]".into()),
            _ => fail("a skipped job has no log"),
        };
        assert_eq!(
            search(log, two(), true, "page draws", SEARCH_TIME),
            "=== gate\nThe page draws in 0.4 s\n=== page\nTHE PAGE DRAWS?? [a.b]"
        );
        assert_eq!(search(log, two(), true, "[A.B]", SEARCH_TIME), "=== page\nTHE PAGE DRAWS?? [a.b]");
    }

    #[test]
    fn fifty_lines_of_400_signs_come_at_most_and_the_rest_is_counted() {
        let many: String = (0..60).map(|line| format!("hit {line} {}\n", "x".repeat(500))).collect();
        let said = search(|id| Ok(if id == 1 { many.clone() } else { "hit".into() }), two(), true, "hit", SEARCH_TIME);
        let lines: Vec<&str> = said.lines().filter(|line| line.starts_with("hit ")).collect();
        assert!(lines.len() == 50 && lines.iter().all(|line| line.chars().count() == 400), "{said}");
        assert!(said.contains("11 more lines") && !said.contains("=== page"), "{said}");
    }

    #[test]
    fn what_was_not_read_is_named_and_the_words_are_not_said_to_be_absent() {
        let said = search(|id| if id == 1 { Ok("x".repeat(LOG_READ)) } else { fail("gone") }, two(), true, "hit", SEARCH_TIME);
        assert_eq!(
            said,
            "no line of what was read holds these words. Read: gate\ntoo long, so the rest was not read: gate\nno log could be read: page"
        );
        let jobs: Vec<Job> = (1..=22).map(|id| job(id, &format!("job {id}"), "success")).collect();
        let said = search(|_| Ok("x".into()), jobs, true, "hit", SEARCH_TIME);
        assert!(said.contains("of what was read") && said.ends_with("not read, after the first 20 jobs: job 21, job 22"), "{said}");
    }

    #[test]
    fn words_with_a_sign_that_cannot_be_seen_find_the_line_that_holds_them() {
        let said = search(|_| Ok("time: 0.4\u{a0}s".into()), vec![job(1, "a", "success")], true, "0.4\u{a0}s", SEARCH_TIME);
        assert_eq!(said, "=== a\ntime: 0.4?s");
    }

    #[test]
    fn a_slow_search_starts_no_further_log_and_names_what_it_did_not_read() {
        let slow = |_| {
            std::thread::sleep(Duration::from_millis(60));
            fail("GitHub could not be reached")
        };
        let said = search(slow, two(), true, "hit", Duration::from_millis(30));
        assert_eq!(
            said,
            "no line of what was read holds these words. Read: nothing\nno log could be read: gate\nnot read, for the search took too long: page"
        );
    }
}
