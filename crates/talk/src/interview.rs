//! An interview about one milestone, from the person's wish to their yes.
use std::fs;
use std::path::Path;

use base::repository::Clone;
use base::text::{json as shown_json, plain_text};
use base::{Fault, Result, Table, fail, files};
use github::Gh;
use github::data;
use github::milestones::{self, BUCKET, is_bucket, today};
use serde::Deserialize;
use serde_json::{Value, json};
use session::WorkingCopy;

use crate::Talks;
use crate::draft::Draft;
use crate::question::{Asked, Question};
use crate::record::{About, Id, Interview, Status, Subject, Talk};
use crate::turn::{NOTES, Stopped, new_folder, read};

/// The interview is the one of `skills/milestone/SKILL.md`, word for word: a test compares them. The other text says what form an
/// answer has.
const INTERVIEW: &str = include_str!("interview.md");
const ANSWER: &str = include_str!("answer.md");
/// Then the planner writes the draft with what it knows.
const QUESTIONS_MOST: u32 = 40;

/// The last message of a session, as it writes it.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Message {
    Ask(Asked),
    Draft(Draft),
}

/// The same, checked.
enum Said {
    Ask(Question),
    Draft(Draft),
}

impl Talks {
    /// Begin an interview. Its first turn starts at the next look.
    pub fn start(&self, id: &Id, about: About, wish: &str) -> Result<String> {
        self.has_place()?;
        self.store.put(id, |there| {
            if there.is_some() {
                return fail("This talk exists already.");
            }
            let interview = Interview { about, wish: wish.into(), count: 0, ask: None, draft: None, say: String::new() };
            Ok(Talk::new(id, Subject::Milestone(Box::new(interview))))
        })?;
        Ok("The planner reads the project. Its first question comes soon.".into())
    }

    /// The person answers question number `count`, or wants another draft.
    pub fn answer(&self, id: &Id, count: u32, value: &str) -> Result<String> {
        self.store.change(id, |talk| {
            let status = talk.status;
            let interview = talk.interview()?;
            if !matches!(status, Status::Asking | Status::Draft) || interview.count != count {
                return fail("This question is not open any more. Look at the page again.");
            }
            self.may_pay()?;
            let what = if status == Status::Draft {
                "The person read the draft and wants a change. Ask one question if it opens a decision, else send the whole new draft."
            } else {
                "The person's answer to your question."
            };
            let enough = " There were enough questions: decide the rest, and send the draft now.";
            let more = if count >= QUESTIONS_MOST { enough } else { "" };
            interview.say = format!("{what}{more} As JSON data: {}", shown_json(&json!({"answer": value})));
            interview.ask = None;
            talk.thinks();
            Ok(())
        })?;
        Ok("The planner has your answer.".into())
    }

    /// The person's yes: write the milestone of the draft. A gap in it is one more question.
    pub fn create(&self, id: &Id) -> Result<String> {
        let mut talk = self.store.load(id)?;
        let is_draft = talk.status == Status::Draft;
        let interview = talk.interview()?;
        let Some(draft) = interview.draft.as_ref().filter(|_| is_draft) else { return fail("This talk has no draft yet.") };
        let milestone = match draft.milestone() {
            Ok(milestone) => milestone,
            Err(gaps) => {
                self.store.change(id, |talk| {
                    talk.interview()?.say = format!(
                        "The milestone was not created: it has gaps. {}. Close them with one question, or send the whole new draft.",
                        gaps.join(". ")
                    );
                    talk.thinks();
                    Ok(())
                })?;
                return fail("The milestone has a gap, so one more question comes.");
            }
        };
        let gh = Gh::at(Clone::as_fetched(&self.computer, &self.repo)?.folder);
        let (number, done) = match interview.about {
            About::New => (None, "created"),
            About::Milestone(number) => (Some(number), "changed"),
        };
        milestones::write(&self.computer, &gh, &milestone, number)?;
        self.store.change(id, |talk| {
            (talk.status, talk.why) = (Status::Done, String::new());
            Ok(())
        })?;
        self.store.clear(id);
        Ok(format!("The milestone \"{}\" is {done}.", plain_text(&milestone.title)))
    }

    /// One turn: the planner hears the person, and its question or its draft is checked.
    pub(crate) fn interview(&self, talk: &Talk, interview: &Interview) -> Result<(), Stopped> {
        let id = &talk.id;
        // What the page knows of GitHub, from the runner's own look.
        let github = files::note(&self.computer.state.join("page").join(&self.repo).join("github.json"));
        let (clone, commit) = self.accepted()?;
        let work = self.copy(id, &clone, &commit, &github)?;
        let say = if talk.session.is_empty() { first_words(&clone, interview)? } else { interview.say.clone() };
        let there = lines_there(&github, interview.about);
        let checked = |message: &str| match read(message)? {
            Message::Ask(asked) => asked.check().map(Said::Ask),
            Message::Draft(draft) => {
                let faults = draft.faults(work.folder(), &there);
                if faults.is_empty() { Ok(Said::Draft(draft)) } else { Err(faults) }
            }
        };
        let Some((said, session)) = self.hear(id, &work, &say, &talk.session, checked)? else {
            return Err(Stopped::Said("The planner did not ask in the right form. Start again.".into()));
        };
        Ok(self.store.change(id, |talk| {
            talk.thinks();
            talk.session = session;
            let interview = talk.interview()?;
            interview.say = String::new();
            talk.status = match said {
                Said::Ask(question) => {
                    interview.ask = Some(question);
                    interview.count += 1;
                    Status::Asking
                }
                Said::Draft(draft) => {
                    interview.draft = Some(draft);
                    Status::Draft
                }
            };
            Ok(())
        })?)
    }

    /// The files of the accepted commit, with no data of git, and GitHub's milestones and tasks in a file.
    fn copy(&self, id: &Id, clone: &Clone, commit: &str, github: &Table) -> Result<WorkingCopy> {
        let around = self.store.around(id);
        let (part, whole) = (around.join("part"), around.join("work"));
        if !whole.is_dir() {
            new_folder(&part)?; // half a copy, after a stop, is no copy
            // The files are enough, and a search would list what git keeps.
            WorkingCopy::fresh(clone, &self.url, commit, &part)?.remove_folder(Path::new(".git"))?;
            fs::rename(&part, &whole).map_err(|error| Fault::at(&whole, error))?;
        }
        let list = |key: &str| github.get(key).cloned().unwrap_or_else(|| json!([]));
        let facts = json!({"milestones": list("milestones"), "open_tasks": list("tasks"), "today": today().to_string()});
        // The repository can have this name too, also as a link to a place on this computer. So the folder is new each time.
        new_folder(&whole.join(NOTES))?;
        files::write_inside(&whole, &format!("{NOTES}/github.json"), &format!("{facts:#}\n"))?;
        WorkingCopy::at(&whole)
    }
}

/// The first message: the interview, the form of an answer, and the person's wish as data.
fn first_words(clone: &Clone, interview: &Interview) -> Result<String, Stopped> {
    let (what, given) = match interview.about {
        About::New => ("The person wants a new milestone.", json!({"wish": interview.wish})),
        About::Milestone(number) => {
            let now: data::Milestone = Gh::at(&clone.folder).get(&format!("/milestones/{number}"))?;
            if is_bucket(&now.title) {
                return Err(Stopped::Said(format!("{BUCKET} is pulsar's own milestone: it is never changed.")));
            }
            let due: String = now.due_on.unwrap_or_default().chars().take(10).collect();
            (
                "The person wants to change this milestone. Keep all that they do not speak about. Ask only for what the change opens.",
                json!({"wish": interview.wish, "milestone_now": {"title": now.title, "due": due, "description": now.description}}),
            )
        }
    };
    Ok(format!("{INTERVIEW}\n{ANSWER}\n{what} As JSON data: {}", shown_json(&given)))
}

/// The lines of the milestone that the page shows already: a draft may repeat them.
fn lines_there(github: &Table, about: About) -> Vec<String> {
    let all = github.get("milestones").and_then(Value::as_array).into_iter().flatten();
    let its = |one: &&Value| matches!(about, About::Milestone(number) if one["number"].as_u64() == Some(number));
    let lines = |one: &Value| {
        let texts = ["title", "short", "plain"].map(|key| one[key].clone());
        texts.into_iter().chain(one["done_when"].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>()
    };
    all.filter(its).flat_map(lines).filter_map(|line| line.as_str().map(str::to_string)).collect()
}

/// An interview as `state.json` has it. None for another talk.
pub fn shown(talk: &Talk) -> Option<Value> {
    let Subject::Milestone(interview) = &talk.subject else { return None };
    let ask = interview.ask.as_ref().filter(|_| talk.status == Status::Asking);
    let draft = interview.draft.as_ref().filter(|_| matches!(talk.status, Status::Draft | Status::Done));
    Some(json!({
        "id": talk.id, "about": interview.about, "wish": interview.wish, "status": talk.status, "count": interview.count, "ask": ask,
        "draft": draft.map(Draft::shown), "why": talk.why,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interview_is_the_one_of_the_skill() {
        let skill = include_str!("../../../skills/milestone/SKILL.md");
        let (_, same) = INTERVIEW.split_once("Interview the person").expect("the part that both have");
        let lines: Vec<&str> = same.lines().filter(|line| !line.is_empty()).collect();
        assert!(lines.len() > 13, "{lines:?}");
        lines.iter().for_each(|line| assert!(skill.contains(line), "the skill does not say: {line}"));
    }
}
