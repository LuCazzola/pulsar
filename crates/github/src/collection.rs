//! The agents' collected work on its way to the default branch. One pull request is open for each collection branch, and only
//! the owner merges it. The runner gives its word on it when each part was approved already, so the owner needs no command.
//!
//! All of it goes through the person's own `gh`. Nothing here merges into the default branch. A finished goal's branch goes
//! into another collection branch, by [`Collected::carry`].
use std::collections::BTreeSet;

use base::lines::labels;
use base::repository::{Clone as Cached, collection};
use base::text::plain_line;
use base::{Computer, Fault, Result, Table, consent, fail, github, pause, routines, tables};
use guard::role::{PROTECTED, touches};
use guard::trust::{Account, Standing};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::data::{self, Issue, Pull};
use crate::due::{About, changes_in};
use crate::gh::quoted;
use crate::labels::Labels;
use crate::reviews::{Checks, MergeRules, REVIEW, checks_of, is_approved, last_review};
use crate::trust::Whose;
use crate::way::Collection;
use crate::{Gh, Policy};

/// The runner's word on a pull request: the owner can merge it as it is, or why they should look first.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum Word {
    Given,
    Withheld(String),
}

/// How the way of a finished goal's branch into the next one went.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum Carried {
    /// The next branch has all of it.
    Nothing,
    Merged,
    Held(String),
    /// Both changed the same lines, so it is a task for a builder.
    Conflict,
}

fn withheld(why: impl Into<String>) -> Result<Word> {
    Ok(Word::Withheld(why.into()))
}

/// The whole name of a commit. Nothing else goes into a command of git or an address.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
struct Commit(String);

impl TryFrom<String> for Commit {
    type Error = Fault;

    fn try_from(name: String) -> Result<Commit> {
        let whole = name.len() == 40 && name.bytes().all(|sign| sign.is_ascii_hexdigit());
        if whole { Ok(Commit(name)) } else { fail("this is no whole name of a commit") }
    }
}

/// A commit of a collection branch, as git has it.
struct Made {
    commit: Commit,
    tree: String,
    parents: Vec<String>,
}

/// An entry of GitHub's record of a branch.
#[derive(Deserialize)]
struct Push {
    activity_type: String,
    actor: Option<Account>,
    before: Commit,
    after: Commit,
}

/// Keep one pull request open for each collection branch of this repository that is ahead of the default branch, and give the
/// word on it. In a pause it does nothing. The answer has each such branch with its word, or with the fault that stopped it.
pub fn keep_open(computer: &Computer, repo: &str) -> Result<Vec<(String, Result<Word>)>> {
    let ours = |routine: &base::Routine| routine.constellation().is_some() && collection(routine.text("target"));
    let routines: Vec<_> = routines::of(computer, repo).into_iter().filter(ours).collect();
    let Some(first) = routines.first().filter(|_| !pause::on(computer, repo)) else { return Ok(Vec::new()) };
    let clone = Cached::open(computer, repo, first.text("url"))?;
    let work = Collected::of(computer, &clone)?;
    let targets: BTreeSet<&str> = routines.iter().map(|routine| routine.text("target")).collect();
    let kept = |target: &str| Some((target.to_string(), work.keep_one(target).transpose()?));
    Ok(targets.into_iter().filter_map(kept).collect())
}

/// The collected work of one repository, with whom it trusts.
pub struct Collected<'a> {
    computer: &'a Computer,
    clone: &'a Cached,
    gh: Gh,
    policy: Policy,
}

impl Collected<'_> {
    /// From a clone that was just fetched.
    pub fn of<'a>(computer: &'a Computer, clone: &'a Cached) -> Result<Collected<'a>> {
        let gh = Gh::at(&clone.folder);
        let policy = Policy::accepted(computer, &gh, clone)?;
        if !policy.trust.is_me(&gh.me()?) {
            // The runner would take its own pull request for a stranger's.
            return fail("GitHub did not say whose login this computer has");
        }
        Ok(Collected { computer, clone, gh, policy })
    }

    /// Write on GitHub. All that this module writes goes through here, and nothing in a pause.
    fn write(&self, what: impl FnOnce(&Gh) -> Result<Value>) -> Result<Value> {
        if pause::on(self.computer, &self.clone.repo) { fail("pulsar is paused") } else { what(&self.gh) }
    }

    /// None when the branch has nothing that the default branch lacks, and while no pull request is open and no question is due.
    fn keep_one(&self, target: &str) -> Result<Option<Word>> {
        let (branch, default) = (format!("refs/remotes/origin/{target}"), &self.clone.default);
        if !self.clone.has(&branch) || self.git(&["rev-list", "-n1", &format!("{}..{branch}", self.clone.main())])?.is_empty() {
            return Ok(None);
        }
        let owner = quoted(&self.policy.trust.owner().login);
        let asked = format!("/pulls?state=open&head={owner}:{}&base={}", quoted(target), quoted(default));
        let mut opened: Vec<Pull> = self.gh.all(&asked)?;
        // GitHub takes no notice of a filter that it cannot read, and what is not ours is closed below.
        let here = |pull: &Pull| pull.base.repo.as_ref().zip(pull.head.repo.as_ref()).is_some_and(|(to, from)| to.id == from.id);
        opened.retain(|pull| pull.head.branch == target && pull.base.branch == *default && here(pull));
        let (ours, others): (Vec<Pull>, Vec<Pull>) = opened.into_iter().partition(|pull| self.policy.whose(pull) == Whose::Collection);
        for pull in others {
            // GitHub allows one for two branches. Somebody else's would carry the runner's word, and its text is theirs.
            self.write(|gh| gh.patch(&format!("/pulls/{}", pull.number), &json!({"state": "closed"})))?;
        }
        let pull = match ours.into_iter().next() {
            Some(pull) => pull,
            None if !self.is_due(target)? => return Ok(None),
            None => data::read(self.write(|gh| gh.post("/pulls", &self.request(target)))?, "/pulls")?,
        };
        self.vouch(&pull).map(Some)
    }

    /// Whether a goal asks now for the work on this branch.
    fn is_due(&self, target: &str) -> Result<bool> {
        let range = format!("{}..refs/remotes/origin/{target}", self.clone.main());
        let inside = self.git(&["rev-list", &range])?.lines().map(str::to_string).collect();
        let azimuth = self.clone.text(".skills/azimuth/azimuth.toml")?;
        let waits = Labels::noted(&labels(azimuth.as_deref())).name("ready-for-human").to_string();
        let (repo, default) = (&self.clone.repo, &self.clone.default);
        let about = About { computer: self.computer, repo, gh: &self.gh, default, target, waits: &waits };
        Ok(about.due(&changes_in(&self.gh, &self.policy, &inside)?)?.now)
    }

    fn request(&self, target: &str) -> Value {
        let default = &self.clone.default;
        json!({
            "title": format!("Agents' work: {target} into {default}"),
            "head": target,
            "base": default,
            "body": format!(
                "The work the agents merged into `{target}` and that `{default}` does not have yet. \
                 Pulsar's reviewer approved each change on its own pull request.\n\n\
                 This pull request is yours. Merge it with a merge commit, so the two branches keep one history. \
                 It stays open and grows until you do. The control page says when GitHub needs \
                 your approval first: `pulsar approve <this number>`."
            )
        })
    }

    /// The word on the head of this pull request. When it is new, `pulsar/review` is posted there.
    pub fn vouch(&self, pull: &Pull) -> Result<Word> {
        if self.policy.whose(pull) != Whose::Collection {
            return withheld("it is not the agents' collected work");
        }
        let head = Commit::try_from(pull.head.sha.clone())?;
        let last = last_review(&self.gh, &head.0)?.unwrap_or_default();
        let by = self.policy.standing(last.creator.as_ref());
        let runners = by == Some(Standing::Agents) || last.creator.as_ref().is_some_and(|who| self.policy.trust.is_me(who));
        match last.state.as_str() {
            "success" if by == Some(Standing::Owner) => return Ok(Word::Given),
            // It is there, and is not believed for that: the record is looked at each time.
            "success" if runners => return self.judge(&pull.head.branch, &head),
            _ if pause::on(self.computer, &self.clone.repo) => return withheld("pulsar is paused"),
            "failure" if by == Some(Standing::Owner) || runners => return withheld("the review refused it"),
            _ => {}
        }
        let checks = checks_of(&self.gh, &head.0)?;
        if matches!(checks, Checks::Failure | Checks::Pending) {
            return withheld(format!("its checks: {}", checks.word()));
        }
        let word = self.judge(&pull.head.branch, &head)?;
        if word == Word::Given {
            let status = json!({"state": "success", "context": REVIEW, "description": "The reviewer approved each change in it"});
            self.write(|gh| gh.post(&format!("/statuses/{}", head.0), &status))?;
        }
        Ok(word)
    }

    /// Whether `head` of `target` holds nothing that the owner did not push and the reviewer did not read. GitHub's record says
    /// who pushed, and never the author line.
    fn judge(&self, target: &str, head: &Commit) -> Result<Word> {
        let settings = consent::accepted_config(self.computer, self.clone)?;
        if tables::text(tables::table(&settings, "identity"), "github_app").is_empty() {
            return withheld("`[identity] github_app` in config.toml names no app, so GitHub cannot tell the agents' work from yours");
        }
        if !self.clone.has(&format!("{}^{{commit}}", head.0)) {
            return withheld("this computer does not have its last commit yet");
        }
        if let Some(file) = self.protected_file(&settings, head)? {
            return withheld(format!("it changes the protected file {}", plain_line(&file)));
        }
        match self.unread(target, &self.clone.main(), head, true)?.first() {
            None => Ok(Word::Given),
            Some(made) => withheld(format!("the reviewer did not approve commit {}", &made.commit.0[..7])),
        }
    }

    /// The one task for a builder that settles a conflict of a goal's branch with the next one. None when it is there.
    pub fn ask_for_merge(&self, goal: &Collection, next: &Collection, milestone: u64, label: &str) -> Result<Option<u64>> {
        let (from, into) = (goal.branch(), next.branch());
        let title = format!("Merge `{into}` into `{from}`");
        let open: Vec<Issue> = self.gh.all(&format!("/issues?state=open&milestone={milestone}"))?;
        // A stranger's issue of the same name holds no task back.
        if open.iter().any(|one| one.title == title && self.policy.trusts(one.user.as_ref())) {
            return Ok(None);
        }
        let body = format!(
            "The goal is reached, and `{from}` cannot go into `{into}`: both changed the same lines.\n\n## Acceptance checks\n\n\
             - Your branch starts at `origin/{from}` and has `git merge origin/{into}` with each conflict settled.\n\
             - The merge commit stays: no rebase and no squash of it.\n\
             - The checks pass."
        );
        let task = json!({"title": title, "body": body, "milestone": milestone, "labels": [label]});
        let made = self.write(|gh| gh.post("/issues", &task))?;
        made["number"].as_u64().map(Some).ok_or_else(|| Fault::new("GitHub did not say the number of the task: look there"))
    }

    /// The commits that `head` of `target` has and `base` lacks, which nobody approved and the owner did not push. With
    /// `goals` a merge of a goal's branch counts by the commits of that branch.
    fn unread(&self, target: &str, base: &str, head: &Commit, goals: bool) -> Result<Vec<Made>> {
        let mut open = self.commits(base, head)?;
        open.retain(|made| !self.brings_only(made, base));
        self.without_approved(&mut open, target)?;
        self.without_pushed(&mut open, target)?;
        if goals {
            self.without_goals(&mut open, target)?;
        }
        Ok(open)
    }

    /// Take out each merge of a goal's branch that holds what git makes of the two, and nothing that nobody read. The
    /// message only says against which branch the approvals are looked up: a false name finds none.
    fn without_goals(&self, open: &mut Vec<Made>, target: &str) -> Result<()> {
        let mut left = Vec::new();
        for made in open.drain(..) {
            let [ours, brought] = &made.parents[..] else {
                left.push(made);
                continue;
            };
            let said = self.git(&["log", "-1", "--format=%s", &made.commit.0])?;
            let named = said.strip_prefix("Merge ").and_then(|said| said.strip_suffix(&format!(" into {target}")));
            let goal = named.and_then(|name| Collection::of(name, &self.clone.default).ok());
            let read = match goal.filter(|goal| goal.branch() != target) {
                Some(goal) if self.is_merge_of(&made, ours, brought) => {
                    self.unread(goal.branch(), ours, &Commit::try_from(brought.clone())?, false)?.is_empty()
                }
                _ => false,
            };
            if !read {
                left.push(made);
            }
        }
        *open = left;
        Ok(())
    }

    /// Put a finished goal's branch into the branch where it goes next. Only when nobody has to read it first: each commit
    /// was approved, it changes no protected file, and the checks passed on the merged result, which is its own head.
    /// `waits`: the title of a milestone that still has open tasks on this branch.
    pub fn carry(&self, goal: &Collection, next: &Collection, waits: Option<&str>) -> Result<Carried> {
        let held = |why: String| Ok(Carried::Held(why));
        let (from, into) = (format!("refs/remotes/origin/{}", goal.branch()), format!("refs/remotes/origin/{}", next.branch()));
        if !self.clone.has(&from) || self.git(&["rev-list", "-n1", &format!("{into}..{from}")])?.is_empty() {
            return Ok(Carried::Nothing);
        }
        if let Some(title) = waits {
            return held(format!("the milestone \"{}\" still has open tasks there", plain_line(title)));
        }
        let settings = consent::accepted_config(self.computer, self.clone)?;
        if MergeRules::of(&settings)?.branches.iter().any(|branch| branch == next.branch()) {
            return held(format!("you merge into `{}` yourself", next.branch()));
        }
        if self.clone.conflicts(goal.branch(), next.branch()) {
            return Ok(Carried::Conflict);
        }
        // What the next branch has and this one lacks comes in first: the checks then run on what merges.
        self.clone.follow(self.computer, goal.branch(), next.branch())?;
        let head = Commit::try_from(self.git(&["rev-parse", "--verify", &from])?)?;
        match checks_of(&self.gh, &head.0)? {
            Checks::Success => {}
            other => return held(format!("the checks of its merged result: {}", other.word())),
        }
        if let Some(file) = self.protected_file(&settings, &head)? {
            return held(format!("it changes the protected file {}", plain_line(&file)));
        }
        if let Some(made) = self.unread(goal.branch(), &into, &head, false)?.first() {
            return held(format!("the reviewer did not approve commit {}", &made.commit.0[..7]));
        }
        self.clone.take_goal(self.computer, next.branch(), goal.branch(), &head.0)?;
        Ok(Carried::Merged)
    }

    fn git(&self, args: &[&str]) -> Result<String> {
        let said = self.clone.git(args);
        if said.ok { Ok(said.text()) } else { fail(format!("git {} failed: {}", args[0], plain_line(&said.err))) }
    }

    /// A protected file that `head` has otherwise than the default branch, and that changed on this side of the two.
    fn protected_file(&self, settings: &Table, head: &Commit) -> Result<Option<String>> {
        let mut rules = PROTECTED.map(str::to_string).to_vec();
        // Those of the default branch too: a list that somebody shortened there counts only after the person's yes.
        for settings in [settings, &self.clone.config()?.unwrap_or_default()] {
            rules.extend(tables::protect_paths(settings)?);
        }
        // Several, when the two branches were merged crosswise. One alone could hide a change that the other shows.
        let forks = self.git(&["merge-base", "--all", &self.clone.main(), &head.0])?;
        let mut since = BTreeSet::new();
        for fork in forks.lines() {
            since.extend(self.differs(fork, head)?);
        }
        let mut here = self.differs(&self.clone.main(), head)?;
        here.retain(|file| since.contains(file) && rules.iter().any(|rule| touches(file, rule)));
        Ok(here.pop_first())
    }

    /// The files that are not the same in both. No setting of the person's git changes this list.
    fn differs(&self, from: &str, to: &Commit) -> Result<BTreeSet<String>> {
        let how = ["diff-tree", "-r", "-z", "--name-only", "--no-renames", "--no-ext-diff", "--ignore-submodules=none"];
        let said = self.clone.git(&[&how[..], &[from, &to.0]].concat());
        if !said.ok {
            return fail(format!("git diff-tree failed: {}", plain_line(&said.err)));
        }
        Ok(String::from_utf8_lossy(&said.out).split('\0').filter(|file| !file.is_empty()).map(str::to_string).collect())
    }

    /// The commits of a collection branch itself that `base` does not have, the newest first.
    fn commits(&self, base: &str, head: &Commit) -> Result<Vec<Made>> {
        let range = format!("{base}..{}", head.0);
        let listed = self.git(&["rev-list", "--first-parent", "--no-commit-header", "--format=%H %T %P", &range])?;
        let read = |line: &str| {
            let mut names = line.split_whitespace().map(str::to_string);
            let (commit, tree) = names.next().zip(names.next()).ok_or_else(|| Fault::new("git did not name a commit"))?;
            Ok(Made { commit: commit.try_into()?, tree, parents: names.collect() })
        };
        listed.lines().map(read).collect()
    }

    /// Whether it is a merge of the default branch, or of `base`, that holds exactly what git makes of the two.
    fn brings_only(&self, made: &Made, base: &str) -> bool {
        let [ours, brought] = &made.parents[..] else { return false };
        let there = |branch: &str| self.clone.git(&["merge-base", "--is-ancestor", brought, branch]).ok;
        (there(&self.clone.main()) || there(base)) && self.is_merge_of(made, ours, brought)
    }

    fn is_merge_of(&self, made: &Made, ours: &str, brought: &str) -> bool {
        self.git(&["merge-tree", "--write-tree", "--no-messages", ours, brought]).is_ok_and(|tree| tree == made.tree)
    }

    /// Take out each commit that GitHub made of a pull request which the reviewer approved, for this target and at its last commit.
    fn without_approved(&self, open: &mut Vec<Made>, target: &str) -> Result<()> {
        if open.is_empty() {
            return Ok(());
        }
        let closed: Vec<Pull> = self.gh.all(&format!("/pulls?state=closed&base={}", quoted(target)))?;
        let mut left = Vec::new();
        for made in open.drain(..) {
            // The runner squashes. A merge commit can hold more than was reviewed, so it counts only when its tree is that
            // of the reviewed commit, which settles a conflict between two collection branches.
            let its = |one: &&Pull| {
                // One that nobody merged has a commit too.
                one.merged_at.is_some()
                    && one.merge_commit_sha.as_deref() == Some(made.commit.0.as_str())
                    && (made.parents.len() == 1 || self.holds_only(&made, &one.head.sha))
            };
            let approved = match closed.iter().find(its) {
                Some(one) => self.is_approved(one, target)?,
                None => false,
            };
            if !approved {
                left.push(made);
            }
        }
        *open = left;
        Ok(())
    }

    fn holds_only(&self, made: &Made, head: &str) -> bool {
        let tree =
            Commit::try_from(head.to_string()).and_then(|head| self.git(&["rev-parse", "--verify", &format!("{}^{{tree}}", head.0)]));
        matches!(&made.parents[..], [_, brought] if brought == head) && tree.is_ok_and(|tree| tree == made.tree)
    }

    fn is_approved(&self, pull: &Pull, target: &str) -> Result<bool> {
        if pull.base.branch != target || self.policy.whose(pull) != Whose::Agent {
            return Ok(false);
        }
        is_approved(&self.gh, &self.policy, &Commit::try_from(pull.head.sha.clone())?.0, pull.number, target)
    }

    /// Take out each commit that the owner pushed.
    fn without_pushed(&self, open: &mut Vec<Made>, target: &str) -> Result<()> {
        if open.is_empty() {
            return Ok(());
        }
        let only = format!("&activity_type=push&actor={}", quoted(&self.policy.trust.owner().login));
        for page in github::record(&self.clone.folder, "{owner}/{repo}", target, &only) {
            for push in data::read::<Vec<Push>>(page?.into(), "the record of the collection branch")? {
                if push.activity_type != "push" || self.policy.standing(push.actor.as_ref()) != Some(Standing::Owner) {
                    continue;
                }
                // Git may not have a commit any more that a later push took away. Then this entry tells of nothing here.
                let range = format!("{}..{}", push.before.0, push.after.0);
                let theirs = self.clone.git(&["rev-list", "--first-parent", &range]).text();
                open.retain(|made| !theirs.lines().any(|commit| commit == made.commit.0));
                if open.is_empty() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}
