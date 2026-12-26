//! The owner's milestones around one session. GitHub does not say who changed one, so the runner compares them before and after
//! the session. It puts nothing back, because the person can have made the change: it keeps the old text, and tells them.
use std::path::Path;

use base::repository::Clone;
use base::text::{cut, plain_line};
use base::{Computer, Fault, Result, Routine, files, trouble};
use github::data::Milestone;
use github::milestones::{file_of, fill_the_bucket, left_by_the_person, ranking, words_in};
use github::way::{self, Collection, Watching};
use github::{Gh, Policy};
use guard::strict::{self, Chosen};
use guard::trust::Standing;
use serde_json::json;

/// How many days the control page shows a change.
const NOTE_DAYS: i64 = 3;
/// How much of a title a line has, in signs.
const TITLE: usize = 60;
const ALL: &str = "/milestones?state=all";

/// A line about a milestone, as the control page keeps it.
enum Told {
    /// It happened and it is over.
    News(String),
    /// The person still has to do something.
    Stop(String),
}

/// The milestones as they were before the session, or why GitHub did not say.
pub(crate) struct Goals(Result<Vec<Milestone>>, Option<Watching>);

impl Goals {
    /// `plans`: before a planner, each open issue with no open milestone goes to `Issueless`. No fault of that holds the
    /// session. A list that GitHub did not give is kept, and [`Goals::watch`] refuses the session for it.
    pub fn before(computer: &Computer, clone: &Clone, plans: bool) -> Goals {
        let gh = Gh::at(&clone.folder);
        if plans && let Err(fault) = fill_the_bucket(&gh) {
            computer.warn(format!("not each issue without a milestone is in `Issueless`, the next planner's run tries again: {fault}"));
        }
        Goals(gh.all(ALL), None)
    }

    /// Note the choices of branches, just before a session that can change them. No session may start without that note:
    /// a choice that it writes would count.
    pub fn watch(&mut self, computer: &Computer, routine: &Routine) -> Result<()> {
        let all = self.0.as_ref().map_err(Fault::clone)?;
        self.1 = Some(Watching::start(computer, routine.repo(), all)?);
        Ok(())
    }

    /// The owner's order, "" when it is not known or there is none.
    pub fn ranking(&self) -> String {
        self.0.as_deref().map(ranking).unwrap_or_default()
    }

    /// How strict the work is, in the words of a prompt: each value and who set it. `own` is what the constellation sets. A
    /// milestone that sets others is named for its tasks.
    pub fn strictness(&self, own: &Chosen) -> String {
        let usual: Vec<String> = strict::RULES
            .iter()
            .map(|rule| {
                let (value, by) = rule.holds(&Chosen::new(), own);
                format!("{}: {value} (from {by})", rule.name)
            })
            .collect();
        let mut said = vec![format!("How strict the work is: {}.", usual.join(", "))];
        for one in self.0.iter().flatten().filter(|one| !is_closed(one)) {
            let by = one.creator.as_ref();
            let (kind, login) = by.map_or(("", ""), |by| (by.kind.as_str(), by.login.as_str()));
            let title = title_of(one);
            match strict::set_by(kind, login, one.description.as_deref().unwrap_or("")) {
                Ok(chosen) if chosen.is_empty() => {}
                Ok(chosen) => {
                    let theirs: Vec<String> = strict::RULES
                        .iter()
                        .filter(|rule| chosen.contains_key(rule.key))
                        .map(|rule| format!("{}: {}", rule.name, rule.holds(&chosen, own).0))
                        .collect();
                    said.push(format!("For a task of the milestone \"{title}\", the milestone sets {}.", theirs.join(", ")));
                }
                Err(fault) => said.push(format!("The text of the milestone \"{title}\" has a line that cannot be read: {fault}.")),
            }
        }
        said.join(" ")
    }

    /// The goals that collect on a branch of their own, in the words of a prompt, "" without one. With `keeps` each such
    /// branch is made when its first task needs it, and takes in the branch where it goes next.
    pub fn branches(&self, computer: &Computer, clone: &Clone, routine: &Routine, keeps: bool) -> String {
        let usual = routine.text("target");
        if usual.is_empty() {
            return String::new(); // a session without a constellation merges nowhere
        }
        let mut said = Vec::new();
        for one in self.0.iter().flatten().filter(|one| !is_closed(one) && one.open_issues > 0) {
            let title = title_of(one);
            let way = match way::trusted(computer, routine.repo(), one, &clone.default) {
                Ok(way) => way,
                Err(fault) => {
                    let why = fault.first_line();
                    computer.warn(format!("the tasks of the milestone \"{title}\" wait: {why}"));
                    said.push(format!("Take no task of the milestone \"{title}\": its choice of a branch cannot be read."));
                    continue;
                }
            };
            let Some(branch) = way.collect.as_ref().map(Collection::branch).filter(|branch| *branch != usual) else { continue };
            let next = way.next.as_ref().map_or(usual, Collection::branch);
            if keeps && let Err(fault) = clone.follow(computer, branch, next) {
                computer.warn(format!("the branch of the milestone \"{title}\" is not up to date: {}", fault.first_line()));
            }
            said.push(format!(
                "A task of the milestone \"{title}\" starts from `origin/{branch}`, and its pull request goes there. This takes \
                 the place of your target branch for it."
            ));
        }
        said.join(" ")
    }

    /// A line for each milestone that changed since. The old text goes into `folder`. One that the agents' app made is closed.
    pub fn changed(self, computer: &Computer, clone: &Clone, routine: &Routine, folder: &Path) -> Vec<String> {
        let Ok(before) = &self.0 else { return Vec::new() };
        let gh = Gh::at(&clone.folder);
        let agent = routine.agent().unwrap_or(routine.id());
        let after: Vec<Milestone> = match gh.all(ALL) {
            Ok(after) => after,
            Err(fault) => {
                computer.warn(format!("it is not known whether a milestone changed while the {agent} worked: {fault}"));
                return Vec::new();
            }
        };
        let mut lines: Vec<(u64, Told)> = Vec::new();
        for old in before {
            let new = after.iter().find(|new| new.number == old.number);
            if let Some(what) = change(old, new, left_by_the_person(computer, old).as_ref()) {
                let end = if what.rewritten { put_back(old, folder) } else { "undo it on GitHub.".into() };
                let title = title_of(old);
                let words = what.words;
                lines.push((
                    old.number,
                    Told::News(format!(
                        "The milestone \"{title}\" {words} while the {agent} worked. GitHub does not say who did it. If it was not you, {end}"
                    )),
                ));
            }
            if let Some(new) = new {
                match way::disown(computer, old, new) {
                    Ok(true) => lines.push((
                        old.number,
                        Told::News(format!(
                            "The choice of a branch in the milestone \"{}\" changed while the {agent} worked, so it counts for \
                             nothing. If it was you, set it with `pulsar milestone edit`.",
                            title_of(old)
                        )),
                    )),
                    Ok(false) => {}
                    Err(fault) => computer.warn(format!("a changed choice of a branch could not be noted: {fault}")),
                }
            }
        }
        if let Some(watching) = self.1
            && let Err(fault) = watching.end(computer, &after)
        {
            computer.warn(format!("a changed choice of a branch could not be noted: {fault}"));
        }
        let made: Vec<&Milestone> =
            after.iter().filter(|new| !is_closed(new) && before.iter().all(|old| old.number != new.number)).collect();
        if !made.is_empty() {
            match Policy::accepted(computer, &gh, clone) {
                Ok(policy) => {
                    let ours = made.into_iter().filter(|new| policy.standing(new.creator.as_ref()) == Some(Standing::Agents));
                    lines.extend(ours.map(|new| (new.number, close(&gh, new, agent))));
                }
                Err(fault) => computer.warn(format!("it is not known who made a new milestone, so it stays open: {fault}")),
            }
        }
        keep(computer, routine.repo(), lines)
    }
}

/// Note each line for the control page, and give its words.
fn keep(computer: &Computer, repo: &str, lines: Vec<(u64, Told)>) -> Vec<String> {
    let note = |(number, told): (u64, Told)| {
        let key = format!("milestone-{number}");
        let (noted, line) = match told {
            Told::News(line) => (trouble::news(computer, repo, &key, &line, NOTE_DAYS), line),
            Told::Stop(line) => (trouble::note(computer, repo, &key, &line, Some(NOTE_DAYS)), line),
        };
        if let Err(fault) = noted {
            computer.warn(format!("the page does not show this: {line} {fault}"));
        }
        line
    };
    lines.into_iter().map(note).collect()
}

struct Change {
    words: &'static str,
    /// Its text or its day is another one, so the person needs the old one.
    rewritten: bool,
}

/// What happened to a milestone. None for nothing, and for what the person did with pulsar: `theirs` is how they left it.
fn change(old: &Milestone, new: Option<&Milestone>, theirs: Option<&[String; 4]>) -> Option<Change> {
    let before = words_in(old);
    let Some(new) = new else { return (!is_closed(old)).then_some(Change { words: "was deleted", rewritten: true }) };
    let now = words_in(new);
    if is_closed(old) && is_closed(new) || now == before || Some(&now) == theirs {
        return None;
    }
    Some(match (now[..3] == before[..3], is_closed(new)) {
        (false, _) => Change { words: "changed", rewritten: true },
        (true, true) => Change { words: "was closed", rewritten: false },
        (true, false) => Change { words: "was opened again", rewritten: false },
    })
}

/// Keep the old text. The answer is the end of a sentence.
fn put_back(old: &Milestone, folder: &Path) -> String {
    let kept = folder.join(format!("milestone-{}.md", old.number));
    match files::write_whole(&kept, &file_of(old)) {
        Ok(()) => format!("put the old text back. It is in {}", kept.display()),
        Err(fault) => format!("write it again. The old text could not be kept: {fault}"),
    }
}

fn close(gh: &Gh, new: &Milestone, agent: &str) -> Told {
    let closed = gh.patch(&format!("/milestones/{}", new.number), &json!({"state": "closed"}));
    closing(&title_of(new), agent, closed.map(drop))
}

/// What the person is told of a milestone that an agent made. One that stays open waits for them.
fn closing(title: &str, agent: &str, closed: Result<()>) -> Told {
    let made = format!("The {agent} made the milestone \"{title}\". Only you make milestones");
    match closed {
        Ok(()) => Told::News(format!("{made}, so pulsar closed it")),
        Err(fault) => Told::Stop(format!("{made}. Pulsar could not close it, so close it on GitHub: {}", fault.first_line())),
    }
}

fn title_of(milestone: &Milestone) -> String {
    cut(&plain_line(&milestone.title), TITLE)
}

fn is_closed(milestone: &Milestone) -> bool {
    milestone.state.as_deref() == Some("closed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_that_the_person_did_not_make_is_told() {
        let one = |text: &str, state: &str| Milestone {
            number: 2,
            title: "Export works".into(),
            description: Some(text.into()),
            due_on: Some("2099-03-01T12:00:00Z".into()),
            state: Some(state.into()),
            ..Milestone::default()
        };
        let (open, closed) = (one("Text.\nMore.", "open"), one("Text.\nMore.", "closed"));
        let told = |old: &Milestone, new: Option<&Milestone>| change(old, new, None).map(|change| (change.words, change.rewritten));
        assert_eq!(told(&open, Some(&one("Text.\r\nMore.", "open"))), None, "GitHub writes the ends of lines in two ways");
        assert_eq!(told(&open, Some(&one("Other.", "open"))), Some(("changed", true)));
        assert_eq!(told(&open, Some(&one("Other.", "closed"))), Some(("changed", true)));
        assert_eq!(told(&open, Some(&closed)), Some(("was closed", false)));
        assert_eq!(told(&open, None), Some(("was deleted", true)));
        assert_eq!(told(&closed, Some(&open)), Some(("was opened again", false)));
        assert_eq!((told(&closed, None), told(&closed, Some(&one("Other.", "closed")))), (None, None), "nobody works on a closed one");
        let theirs = words_in(&one("Other.", "open"));
        assert!(change(&open, Some(&one("Other.", "open")), Some(&theirs)).is_none(), "the person wrote it with pulsar");
        assert!(change(&open, Some(&one("Third.", "open")), Some(&theirs)).is_some(), "somebody wrote after the person");
    }

    #[test]
    fn a_milestone_that_could_not_be_closed_is_a_stop() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let systemd = base::systemd::Systemd { units: at.join("units"), live: false };
        let computer = Computer::at(at, at.join("state"), at.join("config"), systemd, vec![]);
        let lines = vec![(1, closing("Shut", "planner", Ok(()))), (2, closing("Open", "planner", Err(Fault::new("refused"))))];
        let said = keep(&computer, "demo", lines);
        let news: Vec<String> = trouble::news_of(&computer, "demo").into_keys().collect();
        assert_eq!(news, [trouble::as_kept(&said[0])]);
        assert_eq!(trouble::noted(&computer, "demo").len(), 2);
        assert!(said[1].ends_with("close it on GitHub: refused"), "{}", said[1]);
    }

    #[test]
    fn a_prompt_names_each_value_and_who_set_it() {
        let by = |kind: &str| Some(guard::trust::Account { kind: kind.into(), login: "sam".into(), ..Default::default() });
        let one = |title: &str, text: &str, kind: &str| Milestone {
            title: title.into(),
            description: Some(text.into()),
            creator: by(kind),
            ..Milestone::default()
        };
        let goals = Goals(
            Ok(vec![
                one("Export", "## How to work\n- Finish line: open. It grows.\n", "User"),
                one("Quiet", "Text.", "User"),
                one("Made by an app", "## How to work\n- Security: open\n", "Bot"),
            ]),
            None,
        );
        let said = goals.strictness(&Chosen::from([("security".into(), "open".into())]));
        assert_eq!(
            said,
            "How strict the work is: Finish line: closed (from pulsar), Task size: large (from pulsar), Security: open (from the \
             constellation). For a task of the milestone \"Export\", the milestone sets Finish line: open."
        );
    }

    /// `base` checks a constellation's file and `guard` a milestone's text, and neither imports the other.
    #[test]
    fn both_places_take_the_same_values() {
        let of_guard = strict::RULES.map(|rule| (rule.key, rule.values));
        assert_eq!(of_guard, base::local::STRICT);
    }
}
