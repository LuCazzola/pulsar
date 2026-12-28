//! Each blocked issue whose blockers are closed goes back into the queue.
use std::collections::BTreeSet;
use std::path::Path;

use base::{Computer, Fault, Result};
use guard::trust::{Account, Written};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::data::{Comment, Issue};
use crate::labels::Labels;
use crate::order::{KEPT, is_ordered_wait};
use crate::records::{blockers, ends_a_block};
use crate::writers::comments_of;
use crate::{Asks, Gh, Policy, Runner};
use base::supervisor::Acted;

/// The states that make an issue the agents' work.
const QUEUE: [&str; 2] = ["ready-for-agent", "in-progress"];

/// Who can release a blocked issue: a session's or a person's `gh`, and the runner.
pub trait Frees: Asks + guard::GitHub {
    /// The comments of an issue that may say what blocks it, oldest first.
    fn comments_to_believe(&self, policy: &Policy, number: u64) -> Result<Vec<Comment>>;
    fn post(&self, path: &str, body: &Value) -> Result<Value>;
    fn patch(&self, path: &str, body: &Value) -> Result<Value>;
}

impl Frees for Gh {
    fn comments_to_believe(&self, _: &Policy, number: u64) -> Result<Vec<Comment>> {
        comments_of(self, number)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value> {
        Gh::post(self, path, body)
    }

    fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        Gh::patch(self, path, body)
    }
}

impl Frees for Runner {
    fn comments_to_believe(&self, policy: &Policy, number: u64) -> Result<Vec<Comment>> {
        self.believed_comments(policy, number)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value> {
        Runner::post(self, path, body)
    }

    fn patch(&self, path: &str, body: &Value) -> Result<Value> {
        Runner::patch(self, path, body)
    }
}

/// Which issues a release looks at.
pub enum Waiting<'a> {
    All,
    /// Those that waited for one of these, which are closed: a merge just ended them, so GitHub is not asked again.
    For(&'a BTreeSet<u64>),
    /// Those that a person ordered: the runner frees them after each pass, also when somebody closed the first one by hand.
    Ordered,
}

pub fn unblock(computer: &Computer, gh: &Gh, policy: &Policy) -> Result<()> {
    let labels = Labels::of(Path::new("."))?;
    let unread = release(gh, policy, &labels, &Waiting::All, |number, back, _| computer.tell(format!("#{number} {back}")))?;
    for (number, why) in unread {
        computer.tell(format!("#{number} stays blocked: {}", why.why()));
    }
    Ok(())
}

/// Why no release can read what a blocked issue waits for. Such an issue stays blocked until somebody acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// No comment that counts has a `Blocked by` line.
    NoLine,
    /// Somebody blocked it again after a release, with no new line.
    HeldAgain,
    /// Somebody who is not trusted changed the issue.
    Changed,
    /// A blocker is a stranger's issue, and nobody who is trusted closed it.
    Stranger,
}

impl Unread {
    /// The reason, and what to do. No word of the issue or of a comment is in it.
    pub fn why(self) -> &'static str {
        match self {
            Unread::NoLine => concat!(
                "no comment of the agents or of a trusted person names its blocker. ",
                "A comment with this line frees it: Blocked by #<n>. Was: ready-for-agent."
            ),
            Unread::HeldAgain => concat!(
                "somebody blocked it again after it was unblocked, and named no blocker. ",
                "A comment with this line frees it: Blocked by #<n>. Was: ready-for-agent."
            ),
            // No line frees it, so the form is not offered.
            Unread::Changed => "somebody who is not trusted changed it. Check its text, and file it again as a new issue.",
            Unread::Stranger => concat!(
                "its blocker is a stranger's issue, and only a stranger closed it. ",
                "Look at the blocker, and set this task's state by hand when it can go on."
            ),
        }
    }
}

/// The comment that says what an issue waits for, and what it names.
pub fn waits_for<'a>(comments: &'a [Comment], policy: &Policy) -> std::result::Result<(&'a Comment, Named), Unread> {
    match last_word(comments, policy) {
        // A number too large to read leaves an empty list.
        Some((comment, Some(named))) if named.0.as_ref().is_none_or(|by| !by.is_empty()) => Ok((comment, named)),
        Some((_, None)) => Err(Unread::HeldAgain),
        _ => Err(Unread::NoLine),
    }
}

/// What blocks an issue says the newest such comment of the agents or of a trusted person. A stranger's says nothing. A
/// newer one that ended a block leaves none.
/// `freed` hears of each one: its number, its new state and what had blocked it. The answer has each blocked issue whose
/// blocker cannot be read.
pub fn release(
    github: &impl Frees,
    policy: &Policy,
    labels: &Labels,
    waiting: &Waiting,
    freed: impl FnMut(u64, &str, &[u64]),
) -> Result<Vec<(u64, Unread)>> {
    release_with(github, policy, labels, waiting, &Acted::default(), freed)
}

/// [`release`] with what the runner's record says of the supervisor's orders: one gives the state back as a person's does.
pub fn release_with(
    github: &impl Frees,
    policy: &Policy,
    labels: &Labels,
    waiting: &Waiting,
    supervised: &Acted,
    mut freed: impl FnMut(u64, &str, &[u64]),
) -> Result<Vec<(u64, Unread)>> {
    let blocked = [labels.name("blocked"), "blocked".into()];
    let mut issues: Vec<Issue> = Asks::all(github, "/issues?state=open")?;
    issues.retain(|issue| {
        issue.pull_request.is_none() && policy.trusts(issue.user.as_ref()) && issue.labels.iter().any(|label| blocked.contains(&label.name))
    });
    let nobody = Account::default();
    let asked: Vec<Written> = issues
        .iter()
        .map(|issue| Written { number: issue.number, id: &issue.node_id, author: issue.user.as_ref().unwrap_or(&nobody) })
        .collect();
    let changed = policy.trust.each_changed_by(github, &asked).map_err(Fault::new)?;
    let mut unread = Vec::new();
    for (issue, changed) in issues.iter().zip(changed) {
        if changed.stranger.is_some() {
            unread.push((issue.number, Unread::Changed));
            continue;
        }
        let comments = github.comments_to_believe(policy, issue.number)?;
        // Blocked by hand with no blocker named, a person releases it. The watcher of a job releases one of a job.
        let (by, was, ordered) = match waits_for(&comments, policy) {
            Ok((comment, (Some(by), was))) => {
                let supervised = supervised.before(issue.number).iter().any(|first| by.contains(first));
                (by, was, supervised || is_ordered_wait(comment, policy))
            }
            Ok((_, (None, _))) => continue,
            Err(why) => {
                unread.push((issue.number, why));
                continue;
            }
        };
        let ended = match waiting {
            Waiting::All => None,
            Waiting::For(ended) if by.iter().any(|one| ended.contains(one)) => Some(*ended),
            Waiting::For(_) => continue,
            Waiting::Ordered if ordered => None,
            Waiting::Ordered => continue,
        };
        match blockers_are(github, policy, &by, ended)? {
            Blockers::Ended => {}
            Blockers::Open => continue,
            Blockers::Strangers => {
                unread.push((issue.number, Unread::Stranger));
                continue;
            }
        }
        // A person's order gives back the very state. Each other wait ends as it did before.
        let back = match KEPT.iter().find(|state| ordered && **state == was) {
            Some(state) => *state,
            None if QUEUE.contains(&was.as_str()) => "ready-for-agent",
            None => "needs-triage",
        };
        let path = format!("/issues/{}", issue.number);
        github.patch(&path, &json!({"labels": labels.moved(&issue.label_names(), back)}))?;
        let named: Vec<String> = by.iter().map(|number| format!("#{number}")).collect();
        github.post(&format!("{path}/comments"), &json!({"body": format!("Unblocked: {} closed.", named.join(", "))}))?;
        freed(issue.number, back, &by);
    }
    Ok(unread)
}

/// Whether this task still holds what waits for it: it is open, or only a stranger closed it.
pub(crate) fn stands_open(github: &impl Frees, policy: &Policy, number: u64) -> Result<bool> {
    Ok(!matches!(blockers_are(github, policy, &[number], None)?, Blockers::Ended))
}

/// What `records::blockers` reads out of a comment: the issues, or None for a job, and the state from before.
pub type Named = (Option<Vec<u64>>, String);

/// The newest comment of the agents or of a trusted person that names blockers or ends a block, and what it names: None when
/// it ended one. A stranger's says nothing.
pub fn last_word<'a>(comments: &'a [Comment], policy: &Policy) -> Option<(&'a Comment, Option<Named>)> {
    let trusted = comments.iter().rev().filter(|comment| policy.trusts(comment.user.as_ref()));
    trusted
        .map(|one| (one, one.text()))
        .find_map(|(one, text)| blockers(text).map(|named| (one, Some(named))).or_else(|| ends_a_block(text).then_some((one, None))))
}

/// Where the blockers of one task stand.
enum Blockers {
    Open,
    Ended,
    /// All are closed, but one only by a stranger's act: they close their own issue when they like.
    Strangers,
}

fn blockers_are(github: &impl Frees, policy: &Policy, issues: &[u64], ended: Option<&BTreeSet<u64>>) -> Result<Blockers> {
    #[derive(Deserialize)]
    struct Blocker {
        state: String,
        user: Option<Account>,
        closed_by: Option<Account>,
    }
    let mut found = Blockers::Ended;
    for number in issues.iter().filter(|number| ended.is_none_or(|ended| !ended.contains(number))) {
        let one: Blocker = Asks::get(github, &format!("/issues/{number}"))?;
        if one.state != "closed" {
            return Ok(Blockers::Open);
        }
        // Who may close an issue: its author, and whoever may write here.
        if !policy.trusts(one.user.as_ref()) && !policy.trusts(one.closed_by.as_ref()) {
            found = Blockers::Strangers;
        }
    }
    Ok(if issues.is_empty() { Blockers::Open } else { found })
}
