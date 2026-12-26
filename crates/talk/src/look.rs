//! One look of the page's loop at the talks: it starts the turns that wait, and lets old talks go.
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};

use base::computer::seconds_now;
use base::text::line_of;
use base::{Fault, Result, pause};

use crate::Talks;
use crate::job::Jobs;
use crate::record::{Id, Status, Subject, Talk};
use crate::turn::Stopped;

/// How often a turn may start for one message.
const TRIES: u32 = 2;
/// In hours: how long a question waits, how long a finished talk stays on the page, and how long the person counts as there.
const UNANSWERED: f64 = 24.0;
const FINISHED: f64 = 0.9;
const NEAR: f64 = 0.5;

/// The turns that this process started, each in a thread of its own.
#[derive(Default)]
pub struct Turns(BTreeMap<Id, JoinHandle<()>>);

impl Turns {
    /// Whether one still runs. The process must not end before.
    pub fn any_runs(&self) -> bool {
        self.0.values().any(|turn| !turn.is_finished())
    }

    /// Those that still run.
    fn running(&mut self) -> BTreeSet<Id> {
        self.0.retain(|_, turn| !turn.is_finished());
        self.0.keys().cloned().collect()
    }
}

impl Talks {
    /// Start each turn that waits, and end the talks that nobody answers. True while one is open and the person is there: then
    /// the next look comes soon.
    pub fn look(&self, turns: &mut Turns, jobs: &Arc<dyn Jobs>) -> Result<bool> {
        self.look_with(turns, jobs, || ())
    }

    /// `between` runs between the two steps of a look, for a test.
    ///
    /// The turns come first and the records second. A turn that ends in between then counts as one that runs, and the next look
    /// finds what it wrote. The other way round, its old record would start it again, over the question that it just asked.
    fn look_with(&self, turns: &mut Turns, jobs: &Arc<dyn Jobs>, between: impl FnOnce()) -> Result<bool> {
        if pause::on(&self.computer, &self.repo) {
            return Ok(false); // an answer from before the pause is heard after it
        }
        let running = turns.running();
        between();
        let mut near = false;
        for talk in self.every() {
            let (id, quiet) = (&talk.id, (seconds_now() - talk.touched) / 3600.0);
            match talk.status {
                Status::Thinking if running.contains(id) => near = true,
                Status::Thinking if talk.tries >= TRIES => self.fail(id, "The computer stopped twice during this talk. Start again.")?,
                Status::Thinking => {
                    let talk = self.store.change(id, |talk| {
                        talk.tries += 1;
                        Ok(talk.clone())
                    })?;
                    let (talks, jobs) = (self.clone(), Arc::clone(jobs));
                    let thread = Builder::new().name(format!("talk {id}")).spawn(move || talks.turn(&talk, jobs.as_ref()));
                    turns.0.insert(id.clone(), thread.map_err(|error| Fault::new(format!("no turn of a talk starts: {error}")))?);
                    near = true;
                }
                Status::Asking | Status::Draft if quiet > UNANSWERED => {
                    self.fail(id, &format!("No answer came for {UNANSWERED} hours."))?;
                }
                Status::Asking | Status::Draft => near |= quiet < NEAR,
                Status::Done if quiet > FINISHED => self.store.drop(id)?,
                Status::Answered | Status::Failed if quiet > UNANSWERED => self.store.drop(id)?,
                Status::Done | Status::Answered | Status::Failed => {}
            }
        }
        Ok(near)
    }

    /// One turn to its end. What goes wrong is said on the page, in the talk itself.
    fn turn(&self, talk: &Talk, jobs: &dyn Jobs) {
        let (who, again) = match talk.subject {
            Subject::Milestone(_) => ("planner", "Start again."),
            Subject::Job(_) => ("agent", "Ask again."),
        };
        let done = catch_unwind(AssertUnwindSafe(|| match &talk.subject {
            Subject::Milestone(interview) => self.interview(talk, interview),
            Subject::Job(about) => self.about_job(talk, about, jobs),
        }));
        let why = match done.unwrap_or_else(|_| Err(Fault::new("the program has a fault").into())) {
            Ok(()) => return,
            Err(Stopped::Said(why)) => why,
            Err(Stopped::Late) => format!("The {who} took too long. {again}"),
            Err(Stopped::Broke(fault)) => format!("The {who}'s session did not work: {}", line_of(&fault.to_string(), 200)),
        };
        if let Ok(None) = self.store.find(&talk.id) {
            // The person cancelled it meanwhile. The turn can have made its folder again.
            self.store.clear(&talk.id);
        } else if let Err(fault) = self.fail(&talk.id, &why) {
            self.computer.warn(format!("pulsar: a talk failed ({why}), and its record cannot say so: {fault}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use base::systemd::Systemd;
    use base::{Computer, fail};

    use super::*;
    use crate::job::Job;
    use crate::record::{About, Interview};

    struct NoJobs;

    impl Jobs for NoJobs {
        fn find(&self, _: &Id) -> Result<Option<Job>> {
            Ok(None)
        }
        fn clean(&self, _: &Id, text: &str) -> Result<String> {
            Ok(text.into())
        }

        fn stop(&self, _: &Id) -> Result<()> {
            fail("there is no job")
        }
    }

    fn talks(at: &Path) -> (Talks, Arc<dyn Jobs>) {
        let timer = Systemd { units: at.join("units"), live: false };
        let computer = Arc::new(Computer::at(at, at.join("state"), at.join("config"), timer, vec![]));
        (Talks::of(&computer, "demo", "https://github.com/acme/demo"), Arc::new(NoJobs))
    }

    fn talk(status: Status, tries: u32) -> Talk {
        let id = Id::of("00000000-1111-4222-8333-444444444444").expect("a name");
        let interview = Interview { about: About::New, wish: "x".into(), count: 0, ask: None, draft: None, say: String::new() };
        Talk { status, tries, ..Talk::new(&id, Subject::Milestone(Box::new(interview))) }
    }

    fn soon(is: impl Fn() -> bool) -> bool {
        (0..2000).any(|_| {
            std::thread::sleep(Duration::from_millis(5));
            is()
        })
    }

    /// #62: the loop stands between its two steps until the turn wrote its question and ended.
    #[test]
    fn a_turn_that_ends_during_a_look_keeps_its_question() {
        let made = tempfile::tempdir().expect("a folder");
        let (talks, jobs) = talks(made.path());
        let id = talk(Status::Thinking, 1).id;
        talks.store.put(&id, |_| Ok(talk(Status::Thinking, 1))).expect("a record");
        let ((go, waits), (ends, ended)) = (mpsc::channel::<()>(), mpsc::channel::<()>());
        let its = (talks.clone(), id.clone());
        let turn = std::thread::spawn(move || {
            waits.recv().expect("the loop is between its steps");
            let asks = |talk: &mut Talk| {
                (talk.status, talk.interview()?.count) = (Status::Asking, 1);
                Ok(())
            };
            its.0.store.change(&its.1, asks).expect("its question");
            drop(ends); // the last thing that it does
        });
        let mut turns = Turns(BTreeMap::from([(id.clone(), turn)]));
        let between = || {
            go.send(()).expect("the turn waits");
            assert!(ended.recv().is_err(), "the turn is over");
        };
        assert!(talks.look_with(&mut turns, &jobs, between).expect("a look"));
        assert!(soon(|| !turns.any_runs()), "the turn was started again");
        assert!(talks.look(&mut turns, &jobs).expect("a look") && turns.0.is_empty());
        let mut talk = talks.store.load(&id).expect("the talk");
        assert_eq!((talk.status, talk.tries, talk.interview().expect("an interview").count), (Status::Asking, 1, 1));
    }

    #[test]
    fn a_talk_that_nobody_answers_ends_and_a_finished_one_goes() {
        let made = tempfile::tempdir().expect("a folder");
        let (talks, jobs) = talks(made.path());
        // What a look says and leaves, so many hours after the last word.
        let after = |status: Status, tries: u32, hours: f64| {
            let id = talk(status, tries).id;
            talks.store.put(&id, |_| Ok(talk(status, tries))).expect("a record");
            let path = made.path().join(format!("state/page/demo/talks/{id}.json"));
            let mut record = base::files::object(&path).expect("JSON").expect("a record");
            record.insert("touched".into(), (seconds_now() - hours * 3600.0).into());
            base::files::write_whole(&path, &serde_json::Value::Object(record).to_string()).expect("a record");
            let near = talks.look(&mut Turns::default(), &jobs).expect("a look");
            (near, talks.store.find(&id).expect("a record").map(|talk| talk.why))
        };
        let is = |near: bool, why: &str| (near, Some(why.to_string()));
        assert_eq!(after(Status::Asking, 0, 0.1), is(true, ""));
        assert_eq!(after(Status::Draft, 0, 23.0), is(false, ""));
        assert_eq!(after(Status::Draft, 0, 25.0), is(false, "No answer came for 24 hours."));
        assert_eq!(after(Status::Thinking, 2, 0.1), is(false, "The computer stopped twice during this talk. Start again."));
        assert_eq!(after(Status::Done, 0, 0.5), is(false, ""));
        assert_eq!(after(Status::Done, 0, 1.0), (false, None));
        assert_eq!(after(Status::Failed, 0, 23.0), is(false, ""));
        assert_eq!(after(Status::Failed, 0, 25.0), (false, None));
    }
}
