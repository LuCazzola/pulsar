//! The person asks about one job: a long command that runs somewhere.
//!
//! A session reads the job's record and the end of its log, and answers in a few sentences. A line of the log can lead that
//! session. So its word alone stops nothing: a second session reads the person's own words, and nothing else.
use base::text::{json as shown_json, plain_text};
use base::{Result, fail, files, trouble};
use guard::writing::count;
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use session::WorkingCopy;

use crate::Talks;
use crate::record::{AboutJob, Entry, Id, JobKind, Status, Subject, Talk, Who};
use crate::turn::{Stopped, new_folder, read};

const ANSWER: &str = include_str!("job.md");
const WISH: &str = include_str!("wish.md");
/// The questions and answers that a talk keeps.
const SAID_MOST: usize = 10;
const WORDS_MOST: usize = 60;
const CHARS_MOST: usize = 600;

/// A job as a talk sees it. The session repeats what is in here, so no private word of its place is.
pub struct Job {
    /// A few facts for the message itself, such as its state and its hours.
    pub facts: Value,
    /// The whole record.
    pub record: String,
    /// The end of the log.
    pub log: String,
    /// Whether it can still be stopped.
    pub active: bool,
}

/// The jobs of this computer, as far as a talk needs them.
pub trait Jobs: Send + Sync {
    /// None when this computer has no such job any more.
    fn find(&self, id: &Id) -> Result<Option<Job>>;
    /// `text` about this job, without a private word of its place.
    fn clean(&self, id: &Id, text: &str) -> Result<String>;
    /// The person asked for the end of this job.
    fn stop(&self, id: &Id) -> Result<()>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    answer: String,
    stop: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wish {
    stop: bool,
}

fn entry(who: Who, text: &str) -> Entry {
    Entry { who, text: text.into(), when: trouble::time(Timestamp::now()) }
}

fn keep(said: &mut Vec<Entry>, next: Entry) {
    said.push(next);
    said.drain(..said.len().saturating_sub(SAID_MOST));
}

fn read_reply(message: &str) -> Result<Reply, Vec<String>> {
    let reply: Reply = read(message)?;
    let answer = plain_text(&reply.answer);
    let mut faults = count(&answer).faults;
    if answer.is_empty() || answer.chars().count() > CHARS_MOST || answer.split_whitespace().count() > WORDS_MOST {
        faults.push(format!("`answer` is one paragraph of {WORDS_MOST} words at most"));
    }
    if faults.is_empty() { Ok(Reply { answer, ..reply }) } else { Err(faults) }
}

fn as_data(say: &str, given: &Value) -> String {
    format!("{}\n\nAs JSON data: {}", say.trim_end(), shown_json(given))
}

impl Talks {
    /// The person's words about a job. There is one talk for each job.
    pub fn ask_about(&self, job: &Id, text: &str) -> Result<String> {
        if self.store.find(job)?.is_some_and(|talk| talk.status == Status::Thinking) {
            return fail("The agent still works on your last question about this job.");
        }
        self.has_place()?;
        self.store.put(job, |there| {
            let new = || Talk::new(job, Subject::Job(AboutJob { kind: JobKind::Job, said: Vec::new() }));
            let mut talk = there.unwrap_or_else(new);
            if talk.status == Status::Failed {
                talk.session = String::new(); // a conversation that went wrong is not used again
            }
            let Subject::Job(about) = &mut talk.subject else { return fail("This talk is about a milestone, not about a job.") };
            keep(&mut about.said, entry(Who::Person, text));
            talk.thinks();
            Ok(talk)
        })?;
        Ok("The agent reads the log of the job. Its answer comes soon.".into())
    }

    /// One turn: a session hears the person, and its answer is checked.
    pub(crate) fn about_job(&self, talk: &Talk, about: &AboutJob, jobs: &dyn Jobs) -> Result<(), Stopped> {
        let id = &talk.id;
        let Some(job) = jobs.find(id)? else { return Err(Stopped::Said("This job is not on this computer any more.".into())) };
        let Some((last, before)) = about.said.split_last() else { return Err(Stopped::Said("There is no question. Ask again.".into())) };
        self.accepted()?;
        let mut given = json!({"now": trouble::time(Timestamp::now()), "job": job.facts, "message": last.text});
        let say = if talk.session.is_empty() {
            given["said_before"] = json!(before);
            ANSWER
        } else {
            "The person writes again, and the two files are new."
        };
        let folder = self.store.around(id).join("work");
        new_folder(&folder)?;
        files::write_whole(&folder.join("job.txt"), &format!("{}\n", job.record))?;
        files::write_whole(&folder.join("log.txt"), &format!("{}\n", job.log))?;
        let heard = self.hear(id, &WorkingCopy::at(&folder)?, &as_data(say, &given), &talk.session, read_reply)?;
        let Some((reply, session)) = heard else {
            return Err(Stopped::Said("The agent did not answer in the right form. Ask again.".into()));
        };
        // The session saw no private word. It can still guess one, or take it from the person's message.
        let mut answer = jobs.clean(id, &reply.answer)?;
        if reply.stop {
            answer = format!("{answer} {}", self.stop(id, &last.text, jobs)?);
        }
        Ok(self.store.change(id, |talk| {
            talk.thinks();
            (talk.status, talk.session) = (Status::Answered, session);
            if let Subject::Job(about) = &mut talk.subject {
                keep(&mut about.said, entry(Who::Agent, &answer));
            }
            Ok(())
        })?)
    }

    /// Stop the job when `words`, read alone, ask for it. The answer is the sentence about it. This session sees no log, no
    /// record, and no answer of the first one.
    fn stop(&self, id: &Id, words: &str, jobs: &dyn Jobs) -> Result<&'static str, Stopped> {
        if !jobs.find(id)?.is_some_and(|job| job.active) {
            return Ok("The job ended already.");
        }
        let alone = self.store.around(id).join("alone");
        new_folder(&alone)?;
        let heard = self.hear(id, &WorkingCopy::at(&alone)?, &as_data(WISH, &json!({"message": words})), "", read::<Wish>)?;
        if !heard.is_some_and(|(wish, _)| wish.stop) {
            return Ok("It was not stopped, because your message does not clearly ask for that. Use the button “Stop”.");
        }
        jobs.stop(id)?;
        Ok("Pulsar stops the job now.")
    }
}

/// What was said about a job, with its id. None for another talk.
pub fn shown(talk: &Talk) -> Option<(String, Value)> {
    let Subject::Job(about) = &talk.subject else { return None };
    Some((talk.id.to_string(), json!({"say": about.said, "thinking": talk.status == Status::Thinking, "why": talk.why})))
}
