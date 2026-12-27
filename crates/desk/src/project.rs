//! One repository, as the runner knows it: what it is given, and for one act, what GitHub says now.
use std::collections::BTreeMap;
use std::path::PathBuf;

use base::repository::Clone as Cached;
use base::text::pattern;
use base::{Computer, Fault, Result, Routine, Table, fail, files, pause};
use github::app::Bot;
use github::data::{Issue, Pull};
use github::reviews::MergeRules;
use github::trust::Whose;
use github::way;
use github::{Asks, Policy};
use jobs::asked::Asker;
use serde::Deserialize;

use crate::hands::NotPushed;
use crate::request::Target;
use crate::{Hands, commits};

/// Every branch of pulsar is under it.
pub(crate) const PREFIX: &str = "agents/pulsar/";
/// After it, work of another agent that nobody merged and that no pull request has stops nobody.
const BEGUN_SECONDS: i64 = 7 * 86400;

/// What the runner knows before it asks GitHub. Nothing in it comes from a session.
pub struct Project<'a> {
    pub computer: &'a Computer,
    /// The agent, or the constellation.
    pub routine: &'a Routine,
    /// `config.toml`, as this computer accepted it.
    pub settings: &'a Table,
    /// The patterns of the files that only a person changes, and of those from which a coding agent starts programs.
    pub protected: &'a [String],
    pub bot: Bot,
    /// The account of the person's own `gh`, 0 when GitHub did not say.
    pub me: u64,
    /// Makes the runner's token for one act.
    pub hands: Box<dyn Fn() -> Result<Hands> + Sync + 'a>,
}

impl<'a> Project<'a> {
    pub fn is_paused(&self) -> bool {
        pause::on(self.computer, self.routine.repo())
    }

    /// The session in the words of `jobs`. `branches`: how the names of its own branches begin.
    pub(crate) fn asker<'b>(&'b self, writes: bool, branches: &'b str) -> Asker<'b> {
        let routine = self.routine;
        let agent = routine.agent().unwrap_or(routine.id());
        Asker { computer: self.computer, repo: routine.repo(), url: routine.text("url"), agent, writes, labels: BTreeMap::new(), branches }
    }

    pub(crate) fn open(&'a self) -> Result<Now<'a>> {
        #[derive(Deserialize)]
        struct There {
            default_branch: String,
        }
        let clone = Cached::open(self.computer, self.routine.repo(), self.routine.text("url"))?;
        let hands = (self.hands)()?;
        let there: There = hands.github().get("")?;
        if there.default_branch != clone.default {
            return fail(format!(
                "GitHub's default branch is `{}` now, and this computer works with `{}`: the settings and the protection of the two \
                 differ. Look at who changed it, then run `pulsar accept` in a terminal",
                there.default_branch, clone.default
            ));
        }
        let policy = Policy::by_settings(hands.github(), self.settings, &self.bot.login, self.me)?;
        Ok(Now { project: self, clone, hands, policy, merges: MergeRules::of(self.settings)? })
    }
}

/// The same for one act: the clone was just fetched, and the token ends with this value.
pub(crate) struct Now<'a> {
    pub project: &'a Project<'a>,
    pub clone: Cached,
    pub hands: Hands,
    pub policy: Policy,
    pub merges: MergeRules,
}

impl Now<'_> {
    /// The branch of the constellation: where a task goes whose milestone chooses none.
    pub fn target(&self) -> Result<Target> {
        Target::of(self.project.routine.text("target"), &self.clone.default)
    }

    /// The branch that collects a task. A task keeps the one that it started with, which the runner noted. Else its
    /// milestone's choice wins over the constellation's. A branch that names no issue has no milestone.
    pub fn target_of(&self, issue: Option<u64>) -> Result<Target> {
        // A session without a constellation merges nowhere, also not by a choice of a milestone.
        let usual = self.target()?;
        let Some(issue) = issue else { return Ok(usual) };
        match self.started_at(issue)? {
            Some(noted) => Ok(noted),
            None => self.chosen_for(&self.hands.github().get(&format!("/issues/{issue}"))?),
        }
    }

    /// The same for an issue that is read already.
    pub fn target_for(&self, issue: &Issue) -> Result<Target> {
        match self.started_at(issue.number)? {
            Some(noted) => Ok(noted),
            None => self.chosen_for(issue),
        }
    }

    /// Where a task started, when it did.
    pub fn started_at(&self, issue: u64) -> Result<Option<Target>> {
        let noted = files::text(&self.started(issue))?;
        noted.map(|branch| Target::of(branch.trim(), &self.clone.default)).transpose()
    }

    fn chosen_for(&self, issue: &Issue) -> Result<Target> {
        let usual = self.target()?;
        let Some(milestone) = &issue.milestone else { return Ok(usual) };
        let way = way::trusted(self.project.computer, self.project.routine.repo(), milestone, &self.clone.default).map_err(|fault| {
            let number = issue.number;
            fault.after(format!(
                "the milestone of #{number} cannot be read, so its tasks wait. Only the human changes it: ask with `pulsar ask`"
            ))
        })?;
        way.collect.map_or(Ok(usual), |chosen| Target::of(chosen.branch(), &self.clone.default))
    }

    /// Note the branch of a task that starts, once. A later change of the milestone counts for later tasks only.
    pub fn start(&self, issue: u64, target: &Target) -> Result<()> {
        let note = self.started(issue);
        if files::text(&note)?.is_some() { Ok(()) } else { files::write_private(&note, target.branch()) }
    }

    /// Forget it, when the task is closed: one that is opened again starts anew.
    pub fn end(&self, issue: u64) {
        let _ = std::fs::remove_file(self.started(issue));
    }

    fn started(&self, issue: u64) -> PathBuf {
        way::started_note(self.project.computer, self.project.routine.repo(), issue)
    }

    /// The commit of a branch on GitHub, "" when it is not there.
    pub fn tip(&self, branch: &str) -> String {
        commits::tip(|args| self.clone.git(args), branch)
    }

    /// The branches that no request changes, whatever they are called.
    pub fn is_shut(&self, branch: &str) -> bool {
        [self.clone.default.as_str(), self.project.routine.text("target"), base::repository::COLLECT].contains(&branch)
            || self.merges.branches.iter().any(|shut| shut == branch)
    }

    /// Those of a list that somebody trusted opened from a branch of this repository. A stranger's fork can use the name of any
    /// branch, and a stranger can open one from any branch that is there.
    pub fn ours(&self, path: &str) -> Result<Vec<Pull>> {
        let mut pulls: Vec<Pull> = self.hands.github().all(path)?;
        pulls.retain(|pull| self.policy.whose(pull).strange().is_none());
        Ok(pulls)
    }

    pub fn open_pulls(&self) -> Result<Vec<Pull>> {
        self.ours("/pulls?state=open")
    }

    /// Delete a branch, only if it is still at this commit.
    pub fn delete(&self, branch: &str, sha: &str) -> Result<()> {
        self.hands.tray()?.push("", &format!("refs/heads/{branch}"), sha).map_err(|why| not_pushed(branch, why))
    }

    /// Whether nothing is lost with a branch: its pull request ended at this very commit, or it has no commit of its own and
    /// nobody touched its issue for an hour.
    pub fn is_finished(&self, branch: &str, sha: &str) -> Result<bool> {
        #[derive(Deserialize)]
        struct Touched {
            updated_at: String,
        }
        let owner = self.hands.github().repository().split('/').next().unwrap_or("");
        let mut pulls = self.ours(&format!("/pulls?state=all&head={owner}:{branch}"))?;
        pulls.retain(|pull| pull.head.branch == branch);
        if pulls.iter().any(|pull| pull.state != "closed") {
            return Ok(false);
        }
        if pulls.iter().any(|pull| pull.head.sha == sha) {
            return Ok(true);
        }
        let Some(issue) = issue_of(branch)? else { return Ok(false) };
        if self.has_own_work(sha, issue) {
            return Ok(false);
        }
        let issue: Touched = self.hands.github().get(&format!("/issues/{issue}"))?;
        let touched: jiff::Timestamp =
            issue.updated_at.parse().map_err(|_| Fault::new("GitHub did not say when somebody touched the issue"))?;
        Ok(jiff::Timestamp::now().as_second() - touched.as_second() > 3600)
    }

    /// Whether a commit of this task brings something that neither a target nor the default branch has. The task's target can
    /// be a goal's branch, which holds work before the others do. When git or GitHub cannot say, it does.
    fn has_own_work(&self, sha: &str, issue: u64) -> bool {
        let usual = [self.project.routine.text("target"), self.clone.default.as_str()];
        if !self.brings(sha, &usual) {
            return false;
        }
        let Ok(target) = self.target_of(Some(issue)) else { return true };
        self.brings(sha, &[usual[0], usual[1], target.branch()])
    }

    fn brings(&self, sha: &str, over: &[&str]) -> bool {
        let into: Vec<String> = over.iter().map(|branch| self.tip(branch)).collect();
        let known: Vec<&str> = into.iter().map(String::as_str).filter(|tip| !tip.is_empty()).collect();
        let said = self.clone.git(&[&["rev-list", "--max-count=1", sha, "--not"], &known[..]].concat());
        !said.ok || !said.text().is_empty()
    }

    /// The branches with work of the project's other agents that is on GitHub and not in the target yet, by their issue. A lock
    /// ends with its session, and the label can still say that the issue is free.
    pub fn begun(&self, mine: &str) -> Result<BTreeMap<u64, Vec<(String, String)>>> {
        let format = "--format=%(objectname) %(committerdate:unix) %(refname:lstrip=3)";
        let said = self.clone.git(&["for-each-ref", format, &format!("refs/remotes/origin/{PREFIX}")]);
        if !said.ok {
            return fail(format!("the branches of the agents are not known: {}", said.err));
        }
        let now = jiff::Timestamp::now().as_second();
        let mut found: BTreeMap<u64, Vec<(String, String)>> = BTreeMap::new();
        for line in said.text().lines() {
            let mut parts = line.splitn(3, ' ');
            let (Some(sha), Some(when), Some(branch)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let Some(issue) = whole_issue(branch).filter(|_| !branch.starts_with(mine)) else { continue };
            if when.parse().is_ok_and(|when: i64| now - when < BEGUN_SECONDS) && self.has_own_work(sha, issue) {
                found.entry(issue).or_default().push((branch.into(), sha.into()));
            }
        }
        Ok(found)
    }

    /// Whether nobody works on an issue any more: it is closed, and no other agent has a pull request open for it.
    pub fn is_over(&self, mine: &str, issue: u64) -> Result<bool> {
        let found: Issue = self.hands.github().get(&format!("/issues/{issue}"))?;
        let theirs = |pull: &Pull| whole_issue(&pull.head.branch) == Some(issue) && !pull.head.branch.starts_with(mine);
        Ok(found.state == "closed" && !self.open_pulls()?.iter().any(theirs))
    }

    /// Refuse an issue that another agent has under way. Its branch stays that agent's, which goes on with it.
    pub fn not_begun(&self, mine: &str, issue: u64) -> Result<()> {
        let opened = self.open_pulls()?;
        let mut there = self.begun(mine)?.remove(&issue).unwrap_or_default();
        let theirs = opened.iter().filter(|pull| whole_issue(&pull.head.branch) == Some(issue) && !pull.head.branch.starts_with(mine));
        there.extend(theirs.map(|pull| (pull.head.branch.clone(), pull.head.sha.clone())));
        for (branch, sha) in there {
            let open = opened.iter().any(|pull| pull.head.branch == branch);
            if open || !self.is_finished(&branch, &sha)? {
                let who = branch.split('/').nth(2).unwrap_or("other agent");
                let until = if open { String::new() } else { self.held_until(&sha) };
                return fail(format!("#{issue} is under way: the {who} has work for it on `{branch}`{until}. Take the next one"));
            }
        }
        Ok(())
    }

    /// Until when a branch without a pull request stops others, for a refusal. "" when git does not say.
    fn held_until(&self, sha: &str) -> String {
        let said = self.clone.git(&["log", "-1", "--format=%ct", sha]);
        let when = said.text().parse().ok().filter(|_| said.ok);
        let ends = when.and_then(|when: i64| jiff::Timestamp::from_second(when + BEGUN_SECONDS).ok());
        ends.map_or_else(String::new, |ends| format!(", which holds until {} UTC without a new commit", ends.strftime("%Y-%m-%d %H:%M")))
    }

    /// Refuse a pull request that the reviewer does not decide.
    pub fn is_decided_here(&self, pull: &Pull, doing: &str) -> Result<()> {
        let (number, whose) = (pull.number, self.policy.whose(pull));
        self.is_no_strangers(pull, doing)?;
        if !self.policy.is_reviewed(whose) {
            return fail(format!(
                "#{number} is not an agent's pull request here: {doing} is not yours. `pulsar pulls` lists the ones you decide"
            ));
        }
        // The status lets a pull request merge wherever it goes, and the default branch takes it too. So it counts for the
        // agents' own target only. A person's pull request may go anywhere, but nothing merges it there.
        let target = self.target_of(whole_task(&pull.head.branch).filter(|_| whose == Whose::Agent))?;
        if (whose == Whose::Agent || doing == "merging it") && pull.base.branch != target.branch() {
            return fail(format!(
                "#{number} goes into another branch, and this session merges into `{}` only: {doing} is refused. Leave it open, and name it \
                 in your report",
                target.branch()
            ));
        }
        Ok(())
    }

    pub fn is_no_strangers(&self, pull: &Pull, doing: &str) -> Result<()> {
        match self.policy.whose(pull).strange() {
            Some(why) => fail(format!(
                "#{} {why}: {doing} is not for an agent. Leave it to the human: no checkout, no review, no comment",
                pull.number
            )),
            None => Ok(()),
        }
    }
}

/// Why a branch did not change on GitHub, for the session.
pub(crate) fn not_pushed(branch: &str, why: NotPushed) -> Fault {
    match why {
        NotPushed::Moved => {
            Fault::new(format!("`{branch}` changed on GitHub at the same moment. Run `git fetch origin`, look at it, then try again"))
        }
        NotPushed::Declined(why) => Fault::new(why),
        NotPushed::Failed(fault) => {
            Fault::new(format!("it may be done, because GitHub gave no clear answer. Run `git fetch origin`, then try again. {fault}"))
        }
    }
}

/// The issue that a branch names, such as `.../issue-5-again`.
pub(crate) fn issue_of(branch: &str) -> Result<Option<u64>> {
    let number = pattern(r"/issue-([0-9]+)").captures(branch).map(|found| found[1].to_string());
    number.map(|number| number.parse().map_err(|_| Fault::new(format!("there is no issue #{number}")))).transpose()
}

/// The issue whose branch decides where a pull request of this branch goes.
pub(crate) fn whole_task(branch: &str) -> Option<u64> {
    issue_of(branch).ok().flatten()
}

/// The issue of a branch that has no other words: `agents/pulsar/<agent>/issue-<n>`.
fn whole_issue(branch: &str) -> Option<u64> {
    let (agent, name) = branch.strip_prefix(PREFIX)?.split_once('/')?;
    name.strip_prefix("issue-").filter(|_| !agent.is_empty())?.parse().ok()
}
