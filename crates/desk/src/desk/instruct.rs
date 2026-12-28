//! `supervise instruct` and `supervise order`: what the supervisor tells one squad, and which of two tasks goes first.
//!
//! Both are kept in the runner's own state, where no session writes. A comment under the agents' login makes neither: a squad
//! writes under the same one. An instruction reaches no reviewer, as `heard` says, and it is text and no right.
use base::supervisor::{self, Acted, Ordered, PART, Watch};
use base::text::{one_spaced, plain_line};
use base::told::{self, KINDS, Noted, Supervisor};
use base::{Result, fail, pause, routines};
use github::data::Issue;
use github::labels::Labels;
use github::order;
use jiff::Timestamp;

use super::Desk;
use super::handover::at_work;

/// The reason of an act: one line that the person reads.
fn reason(why: &str) -> Result<String> {
    let why = one_spaced(why);
    if why.is_empty() || why.chars().count() > PART || supervisor::has_unseen_signs(&why) {
        return fail(format!("--why is one line of 1 to {PART} signs that a person sees"));
    }
    Ok(plain_line(&why))
}

impl Desk<'_> {
    pub(super) fn instruct(&mut self, watch: &mut Watch, squad: &str, task: u64, kind: &str, text: &str, why: &str) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        if !KINDS.contains(&kind) {
            return fail(format!("--kind is one of: {}", KINDS.join(", ")));
        }
        let why = reason(why)?;
        let text = one_spaced(text);
        if supervisor::has_unseen_signs(&text) {
            return fail("the text holds signs that nobody sees: write it in plain signs");
        }
        if let Some(one) = told::said(computer, repo, squad, task, kind, &text)? {
            return Ok(format!("this was done already: it is {}", one.id));
        }
        self.has_ears(squad)?;
        let now = self.project.open()?;
        order::task(now.hands.github(), &now.policy, task)?;
        if !watch.act(Timestamp::now().as_second()) {
            return self.too_many(watch);
        }
        watch.keep(computer, repo)?;
        let by = Supervisor { kind: kind.into(), why };
        Ok(match told::note(computer, repo, squad, task, &text, Some(by))? {
            Noted::New(id) => format!("{id}: {squad} hears it about #{task}, and the person reads it with your reason"),
            Noted::Again(id) => format!("this was done already: it is {id}"),
        })
    }

    /// The squad is one of this computer, and one of its agents hears a text: a reviewer and a challenger hear none.
    fn has_ears(&self, squad: &str) -> Result<()> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let all = routines::of(computer, repo);
        let Some(team) = all.iter().find(|one| one.constellation() == Some(squad)) else {
            let mut there: Vec<&str> = all.iter().filter_map(|one| one.constellation()).collect();
            there.sort_unstable();
            return fail(format!("`{}` is no squad here. The squads are: {}", plain_line(squad), there.join(", ")));
        };
        let hears = |member: &String| {
            let id = format!("{repo}-{}", routines::agent_in(member));
            all.iter().any(|one| one.id() == id && ["code", "plan", "research"].contains(&one.text("can")))
        };
        if !team.names("agents").iter().any(hears) {
            return fail(format!("{squad} has no agent that codes, plans or researches, so nobody would hear it"));
        }
        Ok(())
    }

    pub(super) fn order_tasks(&mut self, watch: &mut Watch, task: u64, first: u64, why: &str) -> Result<String> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        let why = reason(why)?;
        if pause::on(computer, repo) {
            return fail("pulsar is paused here, so nothing goes to GitHub");
        }
        let before = Acted::of(computer, repo)?.orders.into_iter().rfind(|one| one.task == task && one.first == first);
        if before.as_ref().is_some_and(|one| one.back.is_some()) {
            return fail(format!("the person took back that #{task} waits for #{first}, and their word holds. Nothing changed"));
        }
        let recorded = before.is_some_and(|one| one.holds());
        let now = self.project.open()?;
        let github = now.hands.github();
        if let Some(held) = at_work(computer, repo, &now.hands, github, task)? {
            return fail(format!("a session works on #{task} now, so nothing changed: {held}. Try again after it"));
        }
        let labels = Labels::of(self.work)?;
        let mut over = false;
        let mut counted = false;
        let done = order::supervised_order(github, &now.policy, &labels, task, first, recorded, |waited| {
            counted = true;
            let at = Timestamp::now().as_second();
            if !watch.act(at) {
                over = true;
                return fail("too many acts");
            }
            watch.keep(computer, repo)?;
            // Noted before GitHub hears of it: after a cut the same act finds it, and posts what is missing.
            Acted::change(computer, repo, |acted| {
                acted.orders.retain(|one| !(one.task == task && one.first == first && one.holds()));
                let one = Ordered { task, first, why: why.clone(), at, waited, back: None, closed: None };
                acted.orders.push(one);
                Ok(())
            })
        });
        if over {
            return self.too_many(watch);
        }
        done?;
        Ok(if counted {
            format!("#{task} waits for #{first}: nobody takes it, and its open change is neither reviewed nor merged")
        } else {
            format!("this was done already: #{task} waits for #{first}")
        })
    }

    /// An order ends when one of its two tasks is closed, and stays ended when that one is opened again.
    pub(super) fn end_orders(&self) -> Result<()> {
        let (computer, repo) = (self.project.computer, self.project.routine.repo());
        if Acted::of(computer, repo)?.orders.iter().all(|one| !one.holds()) {
            return Ok(());
        }
        let now = self.project.open()?;
        let closed = |number: u64| {
            use github::Asks;
            now.hands.github().get::<Issue>(&format!("/issues/{number}")).is_ok_and(|issue| issue.state == "closed")
        };
        Acted::change(computer, repo, |acted| {
            let at = Timestamp::now().as_second();
            for one in acted.orders.iter_mut().filter(|one| one.holds()) {
                if closed(one.task) || closed(one.first) {
                    one.closed = Some(at);
                }
            }
            Ok(())
        })
    }
}
