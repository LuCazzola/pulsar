//! The words of a person, and the planner that takes them: the answer to a question, a question about something in the report, and
//! "not now" or "later" to the question about a merge. A comment goes out with the login of this computer's `gh`, never with the app's, so
//! GitHub's author data says who wrote it, and the agents decide by it as for any comment.
use base::repository::Clone as Cached;
use base::text::json;
use base::{Computer, Result, consent, files, pause, routines};
use github::data::{self, Issue, Pull};
use github::due::{About, changes_in};
use github::labels::Labels;
use github::trust::Whose;
use github::writers::comments_of;
use github::writing::quiet;
use github::{Gh, Policy, blocks, milestones, waiting};
use jiff::Timestamp;
use run::spend::{Budget, Ledger};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::No;
use crate::shape::{Item, Number, Question};

/// Several answers in a row start one planner: so many seconds after the last one.
const QUIET: f64 = 60.0;

#[derive(Deserialize)]
struct Commit {
    sha: String,
}

/// The repository, as one request of a person finds it.
pub(crate) struct Person<'a> {
    pub computer: &'a Computer,
    pub repo: &'a str,
    pub policy: &'a Policy,
    pub gh: Gh,
    /// Who sent the request.
    pub login: &'a str,
}

impl Person<'_> {
    /// `head` is what the person saw. `checkout` has the names of the labels.
    pub fn answer(&self, checkout: &std::path::Path, ask: &Question, value: &str, head: &str) -> Result<String, No> {
        let number = match ask {
            Question::Merge(number) => return self.about_a_merge(checkout, *number, value, head),
            Question::Issue(number) => *number,
        };
        let found: Value = self.gh.get(&format!("/issues/{number}"))?;
        let mut issue: Issue = data::read(found.clone(), "an issue")?;
        if issue.state != "open" || !issue.label_names().contains(&&*Labels::of(checkout)?.name("ready-for-human")) {
            return No::because(format!("#{number} does not wait for an answer any more."));
        }
        let unknown = |_| No(format!("GitHub did not say who wrote #{number}, so your answer was not given. Send it again."));
        let changed = self.policy.trust.changed_by(&self.gh, &found).map_err(unknown)?;
        if changed.stranger.is_some() {
            return No::because(format!("Somebody who is not trusted changed #{number}. Read it on GitHub."));
        }
        // The page showed it so, and the sum is of what it showed.
        if !self.policy.trusts(issue.user.as_ref()) {
            issue.title = "(opened by somebody who is not trusted)".into();
            issue.body = Some(String::new());
        }
        let Some(now) = waiting::question(&issue, &comments_of(&self.gh, number.get())?, self.policy) else {
            return No::because(format!("#{number} has an answer already."));
        };
        if now.question.sum() != head {
            return No::because(format!(
                "The question on #{number} changed after you saw it, so your answer was not given. Read it again."
            ));
        }
        let body = format!("Answer: {}\n\n<sub>Answered by `{}` on pulsar's control page.</sub>", harmless(value.trim()), self.login);
        self.post(number, &body)?;
        Ok(format!("Your answer is on #{number}. {}", self.planner_takes_it()?))
    }

    /// "Not now" counts until there is new work, and "later" until the goal is done. A yes is never taken from the page: what
    /// reaches the default branch is merged by the person, on GitHub, with the person's own login there.
    fn about_a_merge(&self, checkout: &std::path::Path, number: Number, value: &str, head: &str) -> Result<String, No> {
        if value != "no" && value != "later" {
            return No::because(format!("Pulsar never merges into the default branch. Open #{number} on GitHub and merge it there."));
        }
        let pull: Pull = self.gh.get(&format!("/pulls/{number}"))?;
        if pull.head.sha != head {
            return No::because(format!("#{number} has newer work than you saw. Look at it again."));
        }
        if value == "later" {
            return self.until_done(checkout, &pull);
        }
        let file = self.computer.state.join("page").join(self.repo).join("declined.json");
        let mut declined = files::note(&file);
        declined.insert(number.to_string(), pull.head.sha.into());
        files::write_whole(&file, &json(&declined))?;
        Ok(format!("#{number} stays open. Pulsar asks again when it has new work."))
    }

    /// Write into each unfinished goal that asks at each change that it asks when it is done.
    fn until_done(&self, checkout: &std::path::Path, pull: &Pull) -> Result<String, No> {
        if self.policy.whose(pull) != Whose::Collection {
            return No::because(format!("#{} is not the agents' collected work.", pull.number));
        }
        let inside: Vec<Commit> = self.gh.all(&format!("/pulls/{}/commits", pull.number))?;
        let inside = inside.into_iter().map(|commit| commit.sha).collect();
        let about = About {
            computer: self.computer,
            repo: self.repo,
            gh: &self.gh,
            default: &pull.base.branch,
            target: &pull.head.branch,
            waits: &Labels::of(checkout)?.name("ready-for-human"),
        };
        let due = about.due(&changes_in(&self.gh, self.policy, &inside)?)?;
        // Not due any more: another computer wrote it first, as the page sends it to each one.
        if due.later.is_empty() && due.now {
            return No::because("No open goal here asks at each change, so there is nothing to put off.".to_string());
        }
        for (milestone, _) in &due.later {
            milestones::ask_when_done(self.computer, &self.gh, *milestone)?;
        }
        Ok("Pulsar asks again when the goal is done.".to_string())
    }

    /// The person's question about something in the report, as a comment there. An agent replies. `at` is a second of a clip.
    pub fn ask_about(&self, item: &Item, text: &str, at: Option<f64>) -> Result<String, No> {
        let (number, ours) = match item {
            Item::Pull(number) => {
                let pull: Pull = self.gh.get(&format!("/pulls/{number}"))?;
                (*number, self.policy.whose(&pull) == Whose::Agent)
            }
            Item::Issue(number) => {
                let issue: Issue = self.gh.get(&format!("/issues/{number}"))?;
                (*number, self.policy.trusts(issue.user.as_ref()))
            }
        };
        if !ours {
            return No::because(format!("#{number} is not the agents' work."));
        }
        let text = text.trim();
        let whole = at.map_or_else(|| text.to_string(), |at| format!("At {at:.1} s: {text}"));
        let body = format!(
            "Question: {}\n\n<sub>Asked by `{}` on pulsar's control page.</sub>\n\n{}",
            harmless(&whole),
            self.login,
            blocks::write(blocks::ABOUT, &json!({"text": whole}))
        );
        self.post(number, &body)?;
        page::note_question(self.computer, self.repo, number.get())?;
        Ok(format!("Your question is on #{number}. {}", self.planner_takes_it()?))
    }

    fn post(&self, number: Number, body: &str) -> Result<(), No> {
        let me = self.gh.me()?;
        // Before the comment: afterwards it would stay as noise.
        if !self.policy.may_answer(Some(&me)) {
            return No::because(format!(
                "The `gh` login of this computer, {}, is not trusted in this repository, so the agents do not take its comment as the \
                 person's. Name it in `[trust] people` of config.toml.",
                me.login
            ));
        }
        self.gh.post(&format!("/issues/{number}/comments"), &json!({"body": body}))?;
        Ok(())
    }

    /// The note for [`planner_soon`].
    fn planner_takes_it(&self) -> Result<&'static str> {
        let note = json!({"since": Timestamp::now().as_microsecond() as f64 / 1e6});
        files::write_whole(&self.computer.state.join("page").join(self.repo).join("planner.json"), &json(&note))?;
        Ok(if pause::on(self.computer, self.repo) {
            "The planner takes it when you resume pulsar."
        } else {
            "The planner takes it in a few minutes."
        })
    }
}

/// Words of a person, for a comment under their name: they call nobody, and they open and end no HTML comment. So they hold no
/// block that a program would read, and the comment stays the answer or the question that it is.
fn harmless(text: &str) -> String {
    quiet(text).replace("<!--", "<\u{200b}!--").replace("-->", "--\u{200b}>")
}

/// Start a planner for what came from the page: not in a pause, not while that agent works, not over the budget, and not within
/// [`QUIET`] of the last word. Then it waits, and is not forgotten. True when one started. The page's loop asks at each look.
pub fn planner_soon(computer: &Computer, repo: &str) -> Result<bool> {
    let note = computer.state.join("page").join(repo).join("planner.json");
    let Some(since) = files::note(&note).get("since").and_then(Value::as_f64) else { return Ok(false) };
    let quiet = std::env::var("PULSAR_PLANNER_QUIET").ok().and_then(|seconds| seconds.parse().ok()).unwrap_or(QUIET);
    if (Timestamp::now().as_microsecond() as f64 / 1e6) - since < quiet || pause::on(computer, repo) {
        return Ok(false);
    }
    let Some(planner) = routines::planner_of(computer, repo) else { return Ok(false) };
    let clone = Cached::of_checkout(computer, &computer.state.join("repos").join(repo).join("base"))?;
    if Budget::of(&consent::accepted_config(computer, &clone)?)?.allows(&Ledger::of(computer, repo), None).is_err() {
        return Ok(false);
    }
    let id = planner.id();
    if files::lock(computer, &format!("{id}.lock"), false)?.is_none() {
        return Ok(false);
    }
    routines::start_apart(computer, &format!("answered-{id}"), &["run", id])?;
    files::remove(&note)?; // only now: a start that failed is tried again at the next look
    Ok(true)
}
