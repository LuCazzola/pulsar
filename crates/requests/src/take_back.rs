//! The request to take one merged change back. The task opens again with the person's reason, and the runner makes the pull
//! request that undoes the change at its next pass. Until that one ends the task is blocked, so no builder takes it.
use base::repository::Clone as Cached;
use base::{Computer, consent, routines, tables};
use github::data::{Issue, Pull};
use github::labels::Labels;
use github::takeback::{self, Asked};
use github::writers::comments_of;
use github::writing::quiet;
use github::{Gh, Policy, blocks};
use guard::role::PROTECTED;
use serde_json::json;

use crate::No;
use crate::shape::Number;

pub(crate) struct Back<'a> {
    pub computer: &'a Computer,
    pub repo: &'a str,
    pub policy: &'a Policy,
    pub gh: Gh,
    pub login: &'a str,
}

impl Back<'_> {
    pub fn take(&self, number: Number, reason: &str) -> Result<String, No> {
        let url = routines::address_of(self.computer, self.repo)?;
        // Fetched now: the change may have reached the default branch after the page was drawn.
        let clone = Cached::open(self.computer, self.repo, &url)?;
        let pull: Pull = self.gh.get(&format!("/pulls/{number}"))?;
        let theirs = tables::protect_paths(&consent::accepted_config(self.computer, &clone)?)?;
        let protected: Vec<String> = PROTECTED.iter().map(ToString::to_string).chain(theirs).collect();
        let (_, task) = takeback::of(&pull, self.policy, &clone, &protected).map_err(No)?;
        let issue: Issue = self.gh.get(&format!("/issues/{task}"))?;
        if !self.policy.trusts(issue.user.as_ref()) {
            return No::because(format!("Somebody who is not trusted opened #{task}. Read it on GitHub."));
        }
        let asked_before = comments_of(&self.gh, task)?.iter().any(|one| {
            self.policy.may_answer(one.user.as_ref())
                && blocks::read::<Asked>(takeback::ASKED, one.text()).is_some_and(|asked| asked.pull == number.get())
        });
        if asked_before {
            return Ok(format!("#{number} is taken back already: see #{task}."));
        }
        // Before anything is written: a comment of another login is no word of the person.
        let me = self.gh.me()?;
        if !self.policy.may_answer(Some(&me)) {
            return No::because(format!(
                "The `gh` login of this computer, {}, is not trusted in this repository, so the agents do not take its comment as the \
                 person's. Name it in `[trust] people` of config.toml.",
                me.login
            ));
        }
        let labels = Labels::of(&clone.folder)?.moved(&issue.label_names(), "blocked");
        self.gh.patch(&format!("/issues/{task}"), &json!({"state": "open", "labels": labels}))?;
        let reason = plain(reason);
        let body = format!(
            "Take back #{number}. The reason:\n\n~~~text\n{reason}\n~~~\n\n<sub>Asked by `{}` on pulsar's control page.</sub>\n\n{}\n\n{}",
            self.login,
            takeback::HOLDS,
            blocks::write(takeback::ASKED, &Asked { pull: number.get(), reason: reason.clone() })
        );
        self.gh.post(&format!("/issues/{task}/comments"), &json!({"body": body}))?;
        Ok(format!("#{task} is open again with your reason. The pull request that undoes #{number} opens at the next pass."))
    }
}

/// A reason as plain text: it calls nobody, closes and blocks no issue, holds no block of pulsar and ends no fence.
fn plain(text: &str) -> String {
    let text = quiet(text.trim()).replace("<!--", "<\u{200b}!--").replace("-->", "--\u{200b}>");
    text.replace('#', "#\u{200b}").replace("~~~", "~ ~ ~")
}
