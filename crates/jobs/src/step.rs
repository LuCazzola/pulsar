//! One job from its start to its end, one step at a time. Each step can be done again after a crash: the job's folder at the
//! place says what was done. Who calls these holds [`store::lock`].
//!
//! What a job of an agent needs on top is not here: the choice among several places, and the word on its issue.
use std::fs;

use base::text::plain_line;
use base::{Computer, Fault, Result, files, trouble};
use regex::Regex;

use crate::place::{Kind, Nickname, Place};
use crate::reach::{Answer, Trouble};
use crate::results::{self, Unsafe};
use crate::store::{self, Job, State, hours_since, now};
use crate::there::{Found, Is, There};
use crate::{choose, trial};

const FAULT: &str = "this computer had a fault with it. The person finds the words in the system's log of the timer `pulsar-jobs`";
const OUT_OF_TIME: &str =
    "out of time: it reached 1.5 times its estimate, or the limit of the place. Save checkpoints, and estimate from a measured step";
/// After its time and these seconds, pulsar ends a job that its place did not end.
const LATE_SECONDS: f64 = 300.0;
/// Without a sign of a place, or of a job at a place that answers.
const LOST_HOURS: f64 = 72.0;
/// Without a new line in the log: a sign that it may be stuck.
const SILENT_SECONDS: u64 = 3600;
/// A job that its place does not know for so long: a start or an end can take a moment.
const GONE_HOURS: f64 = 0.1;
const QUEUE_DAYS: f64 = 7.0;
/// Of the log, in the record of the job.
const TAIL_SIGNS: usize = 8000;
/// What stays free on the disk of this computer.
const ROOM_BYTES: u64 = 5_000_000_000;

/// One pass over the test of a place, and the job as it is then. When another pass runs at this moment, that one does the work.
pub fn pass_over_test(computer: &Computer, id: &str) -> Result<Job> {
    let load = || store::load(computer, id).ok_or_else(|| Fault::new(format!("the record of the test {id} is gone")));
    let Some(_pass) = store::lock(computer)? else { return load() };
    let mut job = load()?;
    if job.state.is_active() {
        let place = Place::read(computer, &Nickname::new(&job.wanted)?)?;
        let there = There::new(computer, &place);
        if job.place.is_empty() {
            find_room(&there, &mut job)?;
        }
        if !job.place.is_empty() && job.state.is_active() {
            at_work(&there, &mut job)?;
        }
        store::keep_timer(computer)?;
    }
    Ok(job)
}

/// The one way of a job's texts out of here: agents, issues and the page read this record.
fn save(there: &There, job: &mut Job) -> Result<()> {
    let names = there.names(&[])?;
    job.note = names.clean(&job.note);
    job.missing.iter_mut().for_each(|why| *why = names.clean(why));
    store::save(there.computer(), job)
}

/// `note`: a sentence of ours, or words that the private ones were taken out of.
fn end(there: &There, job: &mut Job, state: State, note: impl Into<String>) -> Result<()> {
    (job.state, job.note, job.ended, job.tries) = (state, note.into(), now(), 0);
    job.told = job.issue == 0 || job.waited_for;
    job.ran = job.ran_hours();
    files::remove(&job.folder(there.computer()).join("code.tar"))?;
    save(there, job)?;
    if job.test.is_empty() { Ok(()) } else { trial::judge(there, job) }
}

/// The words of an error can hold paths and names of this computer, so only the person's own log has them.
fn fault(there: &There, job: &Job, error: &dyn std::fmt::Display) -> &'static str {
    there.computer().warn(format!("{}: {}", job.id, plain_line(Fault::new(error.to_string()).first_line())));
    FAULT
}

/// Give a job that waits to this place, when it has room for it.
pub fn find_room(there: &There, job: &mut Job) -> Result<()> {
    if let Some(why) = store::stopping(there.computer(), job) {
        return end(there, job, State::Stopped, why);
    }
    if hours_since(&job.asked) > QUEUE_DAYS * 24.0 {
        let note = format!("no place had room for it in {QUEUE_DAYS} days: {}", job.note);
        return end(there, job, State::Failed, note);
    }
    let why = match there.look() {
        Err(Trouble::Here(fault)) => return Err(fault),
        Err(trouble) => format!("cannot be used now: {trouble}"),
        Ok(seen) => match choose::too_small(there, job, &seen)? {
            Some(why) => why,
            None => match choose::room(there, job, &seen) {
                Err(why) => why,
                Ok(gpu) => {
                    (job.state, job.place, job.gpu) = (State::Sending, there.place().name().to_string(), gpu);
                    (job.folder, job.note) = (there.folder_of(job, &seen), "the code goes there".into());
                    return save(there, job);
                }
            },
        },
    };
    let note = format!("{} {why}", there.place().name());
    if job.note != note {
        job.note = note;
        save(there, job)?;
    }
    Ok(())
}

/// One step of a job at its place, and what is noted when it fails.
pub fn at_work(there: &There, job: &mut Job) -> Result<()> {
    let not_begun = |job: &Job| job.state == State::Sending && !job.begun;
    match there.word_of(job).and_then(|word| step(there, job, &word)) {
        Ok(()) => {
            if !job.unseen.is_empty() {
                job.unseen.clear();
                tell_of_place(there, job, "")?;
            }
        }
        // Nothing was started there, so another place can have it.
        Err(Trouble::Away(away)) if not_begun(job) => back(there, job, &format!("cannot be used now: {}", away.why)),
        Err(Trouble::Here(error)) if not_begun(job) => {
            let note = fault(there, job, &error);
            end(there, job, State::Failed, note)?;
        }
        Err(Trouble::Refused(why)) => {
            end(there, job, State::Failed, why)?;
            let _ = there.remove(job); // it said already why it does not do what it is asked
        }
        Err(trouble) => unseen(there, job, &trouble)?,
    }
    save(there, job)
}

fn back(there: &There, job: &mut Job, why: &str) {
    (job.state, job.note) = (State::Queued, format!("{} {why}", there.place().name()));
    job.place.clear();
    job.gpu.clear();
    job.folder.clear();
}

/// No word of the job. It may well go on, so it is not started again, and it is lost only after a long time. A login that
/// ended says nothing about the job.
fn unseen(there: &There, job: &mut Job, trouble: &Trouble) -> Result<()> {
    if job.unseen.is_empty() {
        job.unseen = now();
    }
    let login = matches!(trouble, Trouble::Away(away) if away.login);
    if hours_since(&job.unseen) > LOST_HOURS && !login {
        return end(there, job, State::Lost, format!("no sign of it in {LOST_HOURS} hours"));
    }
    let why = match trouble {
        Trouble::Here(error) => fault(there, job, error).to_string(),
        said => said.to_string(),
    };
    let since: String = job.unseen.chars().take(16).collect();
    job.note = format!("not seen since {since}: {why}");
    let name = &job.place;
    let next = if login { format!("Run `pulsar place login {name}`") } else { "Its jobs may still run".into() };
    tell_of_place(there, job, &format!("No word from the place {name}. Not seen since {since}: {why}. {next}"))
}

/// The person reads on the page that a place is silent. "" takes the note away.
fn tell_of_place(there: &There, job: &Job, said: &str) -> Result<()> {
    if job.repo.is_empty() {
        return Ok(()); // a test: its person sits at the terminal
    }
    trouble::note(there.computer(), &job.repo, &format!("place-{}", job.place), said, (!said.is_empty()).then_some(1))
}

fn step(there: &There, job: &mut Job, word: &str) -> Answer<()> {
    if job.state == State::Sending {
        return send(there, job);
    }
    let computer = there.computer();
    let found = there.state(job, word, false)?;
    if !found.number.is_empty() {
        job.number.clone_from(&found.number);
    }
    if matches!(found.is, Is::None | Is::Gone) {
        if job.gone.is_empty() {
            job.gone = now();
        }
        let why = store::stopping(computer, job);
        if why.is_some() {
            there.stop(job)?;
        }
        if hours_since(&job.gone) < GONE_HOURS {
            return Ok(());
        }
        let lost = "its place does not know it any more, such as after a new start of the computer";
        return Ok(match why {
            Some(why) => end(there, job, State::Stopped, why),
            None => end(there, job, State::Lost, lost),
        }?);
    }
    if found.is == Is::Ended {
        return bring_back(there, job, &found);
    }
    let late = job.ran_hours() * 3600.0 > there.allowed_seconds(job) as f64 + LATE_SECONDS;
    if late && store::stopping(computer, job).is_none() {
        store::stop(computer, job, OUT_OF_TIME)?; // its place did not end it at its time
    }
    let stopping = store::stopping(computer, job).is_some();
    if stopping {
        there.stop(job)?; // at each look: the first one can come before the job has begun to run
    }
    let disk = there.place().limits().disk_gb;
    if disk > 0.0 && found.kb as f64 > disk * 1e6 && !stopping {
        store::stop(computer, job, &format!("it used more than {disk} GB of the disk"))?;
    }
    job.gone.clear();
    heard(job, &found);
    if found.is == Is::Waits {
        (job.state, job.note) = (State::Queued, "waits in the queue of the place".into());
        return Ok(());
    }
    (job.state, job.note) = (State::Running, if stopping { "is being stopped" } else { "" }.into());
    if job.started.is_empty() {
        job.started = now();
    }
    job.ran = job.ran_hours();
    if found.silent > SILENT_SECONDS {
        job.note = format!("no new line in its log for {} hours", found.silent / 3600);
        if !job.stuck && job.issue != 0 {
            (job.stuck, job.told, job.tries) = (true, false, 0);
        }
    }
    Ok(())
}

/// Bring the code there and start the job.
fn send(there: &There, job: &mut Job) -> Answer<()> {
    let why = store::stopping(there.computer(), job);
    if !job.begun
        && let Some(why) = why
    {
        return Ok(end(there, job, State::Stopped, why)?);
    }
    let cleared = match (there.clear(job)?, why) {
        (Ok(cleared), None) => cleared,
        (Err(bar), None) if !job.begun => {
            back(there, job, &bar);
            return Ok(());
        }
        // It may run there or not: the place ends it, or notes that it never starts.
        (cleared, why) => {
            let bar = cleared.err().map(|bar| format!("{} {bar}", there.place().name()));
            store::stop(there.computer(), job, &why.or(bar).unwrap_or_default())?;
            there.stop(job)?;
            (job.state, job.note) = (State::Running, "is being stopped".into());
            return Ok(());
        }
    };
    if !job.begun {
        cleared.send(job)?;
        job.begun = true; // noted first: from here on the job can run, whatever we hear
        save(there, job)?;
    }
    cleared.start(job)?;
    job.state = if there.place().kind() == Kind::Slurm { State::Queued } else { State::Running };
    job.note.clear();
    Ok(())
}

/// Note the end of the log and how far the job is.
fn heard(job: &mut Job, found: &Found) {
    let signs = found.log.chars().count();
    job.tail = found.log.chars().skip(signs.saturating_sub(TAIL_SIGNS)).collect();
    job.progress = progress(&job.form, &found.log).or(job.progress);
}

/// Done and all, of the last line that has the form that the agent named. A form and no pattern: it is read with no work that
/// an agent could make endless.
fn progress(form: &str, log: &str) -> Option<[u64; 2]> {
    if form.matches("{n}").count() != 1 || form.matches("{of}").count() != 1 {
        return None;
    }
    let number = |name: &str| format!("(?P<{name}>[0-9]{{1,12}})");
    let form = regex::escape(form).replace(r"\{n\}", &number("n")).replace(r"\{of\}", &number("of"));
    let last = Regex::new(&form).ok()?.captures_iter(log).last()?;
    Some([last["n"].parse().ok()?, last["of"].parse().ok()?])
}

/// The log and the results come here, then the job's folder at the place goes.
fn bring_back(there: &There, job: &mut Job, found: &Found) -> Answer<()> {
    let whole = there.state(job, "", true)?;
    files::write_whole(&job.folder(there.computer()).join("log"), &whole.log)?;
    heard(job, &whole);
    match results_of(there, job)? {
        Some(why) => job.missing.push(why),
        None => there.remove(job)?,
    }
    if job.started.is_empty() {
        job.started = now();
    }
    if found.code == Some(0) {
        return Ok(end(there, job, State::Done, "")?);
    }
    if let Some(why) = store::stopping(there.computer(), job) {
        return Ok(end(there, job, State::Stopped, why)?);
    }
    let why = if found.why.is_empty() { why_of(found.code) } else { found.why.clone() };
    Ok(end(there, job, State::Failed, why)?)
}

fn why_of(code: Option<i64>) -> String {
    match code {
        Some(124) => OUT_OF_TIME.into(),
        Some(125) => "the box did not start".into(),
        Some(126) => "the box or the command cannot be run".into(),
        Some(127) => "the box or the command was not found".into(),
        Some(137) => "it was killed: most often it used too much memory".into(),
        Some(143) => "it was ended from outside".into(),
        Some(code) => format!("exit code {code}"),
        None => "it ended with no exit code".into(),
    }
}

/// Take the results. Some with the reason when they were not taken: then they stay at the place.
fn results_of(there: &There, job: &mut Job) -> Answer<Option<String>> {
    let (folder, most) = (job.folder(there.computer()), there.place().result_bytes());
    let disk = rustix::fs::statvfs(&folder).map_err(std::io::Error::from)?;
    if disk.f_bavail.saturating_mul(disk.f_frsize) < 2 * most + ROOM_BYTES {
        return Ok(Some("this computer has too little room on its disk for the results. They stay at the place".into()));
    }
    let mut archive = tempfile::tempfile_in(&folder)?;
    let names = there.names(&[])?;
    let taken = match there.fetch(job, &mut archive) {
        Err(Trouble::Refused(why)) => Err(why),
        Err(trouble) => return Err(trouble),
        Ok(()) => {
            std::io::Seek::rewind(&mut archive)?;
            results::unpack(archive, &folder.join("results"), &names, most).map_err(|why| match why {
                Unsafe::Here(error) => fault(there, job, &error).to_string(),
                ours => ours.to_string(),
            })
        }
    };
    let taken = match taken {
        Ok(taken) => taken,
        Err(why) => {
            let _ = fs::remove_dir_all(folder.join("results")); // nothing of it is kept, and often there is none
            return Ok(Some(format!("the results were not taken: {why}. They stay at the place")));
        }
    };
    job.files = taken.files;
    job.missing = Vec::new();
    if let Some(first) = taken.left.first() {
        job.missing.push(format!("{} entries that are no plain file with a plain name, such as {first}", taken.left.len()));
    }
    let held = taken.held.iter().take(10);
    job.missing.extend(held.map(|name| format!("{name} holds a private name of the place, so the person has it")));
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_line_with_the_form_names_the_progress() {
        let log = "step 1/20\nstep 2/20\nstep x/20\n";
        assert_eq!(progress("step {n}/{of}", log), Some([2, 20]));
        assert_eq!(progress("of {of}: {n}.", "of 9: 3. of 9: 4x"), Some([3, 9]));
        assert_eq!((progress("(.*)+{n}{n}", log), progress("", log), progress("{n} of {of}", log)), (None, None, None));
    }
}
