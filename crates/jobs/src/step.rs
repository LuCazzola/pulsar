//! One job from its start to its end, one step at a time. Each step can be done again after a crash: the job's folder at the
//! place says what was done. Who calls these holds [`store::lock`].
//!
//! The word on the issue of a job is not here: [`crate::watcher`] brings it.
use std::fs;

use base::text::plain_line;
use base::{Computer, Fault, Result, files, pause, trouble};
use regex::Regex;

use crate::place::{Kind, Nickname, Place};
use crate::reach::{Answer, Trouble};
use crate::results::{self, Unsafe};
use crate::store::{self, Ending, Job, State, hours_since, now};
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
/// For a silent place to answer once more, when only the folder of a job that ended still has to go.
const CLEAR_HOURS: f64 = 1.0;
const QUEUE_DAYS: f64 = 7.0;
/// Of the log, in the record of the job.
const TAIL_SIGNS: usize = 8000;
/// What stays free on the disk of this computer.
const ROOM_BYTES: u64 = 5_000_000_000;

/// One pass over the test of a place, and the job as it is then. When another pass runs at this moment, that one does the work.
pub fn pass_over_test(computer: &Computer, id: &str) -> Result<Job> {
    let load = || store::read(computer, id)?.ok_or_else(|| Fault::new(format!("the record of the test {id} is gone")));
    let Some(_pass) = store::lock(computer)? else { return load() };
    let mut job = load()?;
    if job.state.is_active() {
        if job.place.is_empty() {
            find_place(computer, &mut job)?;
        }
        if !job.place.is_empty() && job.state.is_active() {
            let place = Place::read(computer, &Nickname::new(&job.place)?)?;
            at_place(&There::new(computer, &place), std::slice::from_mut(&mut job), &|_, _| {});
        }
        store::keep_timer(computer)?;
    }
    Ok(job)
}

/// The one way of a job's texts out of here: agents, issues and the page read this record. Without its place nothing new comes
/// from there, only sentences of ours.
fn save(computer: &Computer, there: Option<&There>, job: &mut Job) -> Result<()> {
    if let Some(there) = there {
        let names = there.names(&[])?;
        job.note = names.clean(&job.note);
        job.missing.iter_mut().for_each(|why| *why = names.clean(why));
    }
    store::save(computer, job)
}

/// `note`: a sentence of ours, or words that the private ones were taken out of.
fn end(computer: &Computer, there: Option<&There>, job: &mut Job, state: State, note: impl Into<String>) -> Result<()> {
    (job.state, job.note, job.ended, job.tries) = (state, note.into(), now(), 0);
    job.told = job.issue == 0 || job.waited_for;
    job.ran = job.ran_hours();
    files::remove(&job.folder(computer).join("code.tar"))?;
    save(computer, there, job)?;
    match there {
        Some(there) if !job.test.is_empty() => trial::judge(there, job),
        _ => Ok(()),
    }
}

/// The words of an error can hold paths and names of this computer, so only the person's own log has them.
pub fn fault(computer: &Computer, job: &Job, error: &dyn std::fmt::Display) -> &'static str {
    computer.warn(format!("{}: {}", job.id, plain_line(Fault::new(error.to_string()).first_line())));
    FAULT
}

/// Give a job that waits to the first place that has room for it.
pub fn find_place(computer: &Computer, job: &mut Job) -> Result<()> {
    let over = if let Some(why) = store::stopping(computer, job) {
        Some((State::Stopped, why))
    } else if hours_since(&job.asked) > QUEUE_DAYS * 24.0 {
        Some((State::Failed, format!("no place had room for it in {QUEUE_DAYS} days: {}", job.note)))
    } else {
        None
    };
    if let Some((state, note)) = over {
        // A test ends with a verdict on its place. One whose file is gone takes no job.
        let place = Nickname::new(&job.wanted).and_then(|name| Place::read(computer, &name)).ok().filter(|_| !job.test.is_empty());
        let there = place.as_ref().map(|place| There::new(computer, place));
        return end(computer, there.as_ref(), job, state, note);
    }
    if !job.repo.is_empty() && pause::on(computer, &job.repo) {
        return waits(computer, job, "pulsar is paused here".into());
    }
    let mut said = Vec::new();
    for place in choose::candidates(computer, job)? {
        let there = There::new(computer, &place);
        let why = match there.look() {
            Err(Trouble::Here(error)) => fault(computer, job, &error).to_string(), // another place can still take it
            Err(trouble) => format!("cannot be used now: {trouble}"),
            Ok(seen) => match choose::too_small(&there, job, &seen)? {
                Some(why) => why,
                None => match choose::room(&there, job, &seen) {
                    Err(why) => why,
                    Ok(gpu) => {
                        (job.state, job.place, job.gpu) = (State::Sending, place.name().to_string(), gpu);
                        (job.folder, job.note) = (there.folder_of(job, &seen), "the code goes there".into());
                        return save(computer, Some(&there), job);
                    }
                },
            },
        };
        said.push(there.names(&[])?.clean(&format!("{} {why}", place.name())));
    }
    waits(computer, job, if said.is_empty() { "no place is there for it now".into() } else { said.join("; ") })
}

fn waits(computer: &Computer, job: &mut Job, note: String) -> Result<()> {
    if job.note == note {
        return Ok(());
    }
    job.note = note;
    store::save(computer, job)
}

/// One step of each job of a place. `broke` hears what went wrong with the record of one: it holds up no other.
pub fn at_place(there: &There, jobs: &mut [Job], broke: &dyn Fn(&Job, Fault)) {
    let words = there.words_of(jobs);
    for job in jobs {
        let word = words.as_ref().map(|words| words.get(&job.number).map_or("", String::as_str)).map_err(Trouble::clone);
        if let Err(fault) = at_work(there, job, word) {
            broke(job, fault);
        }
    }
}

/// One step of a job at its place, and what is noted when it fails. `word`: what its cluster says of it.
fn at_work(there: &There, job: &mut Job, word: Answer<&str>) -> Result<()> {
    let computer = there.computer();
    let not_begun = |job: &Job| job.state == State::Sending && !job.begun;
    match word.and_then(|word| step(there, job, word)) {
        Ok(()) => {
            if !job.unseen.is_empty() {
                job.unseen.clear();
                tell_of_place(computer, job, "")?;
            }
        }
        // Nothing was started there, so another place can have it.
        Err(Trouble::Away(away)) if not_begun(job) => back(there, job, &format!("cannot be used now: {}", away.why)),
        Err(Trouble::Here(error)) if not_begun(job) => {
            let note = fault(computer, job, &error);
            end(computer, Some(there), job, State::Failed, note)?;
        }
        // Its end is known, and a place that does not clear up changes nothing about it.
        Err(Trouble::Refused(_)) if job.ending.is_some() => close(computer, Some(there), job, false)?,
        Err(Trouble::Refused(why)) => {
            end(computer, Some(there), job, State::Failed, why)?;
            let _ = there.remove(job); // it said already why it does not do what it is asked
        }
        Err(trouble) => {
            let login = matches!(&trouble, Trouble::Away(away) if away.login);
            let why = match &trouble {
                Trouble::Here(error) => fault(computer, job, error).to_string(),
                said => said.to_string(),
            };
            unseen(computer, Some(there), job, &why, login)?;
        }
    }
    save(computer, Some(there), job)
}

fn back(there: &There, job: &mut Job, why: &str) {
    (job.state, job.note) = (State::Queued, format!("{} {why}", there.place().name()));
    job.place.clear();
    job.gpu.clear();
    job.folder.clear();
}

/// No word of the job. It may well go on, so it is not started again, and it is lost only after a long time. A `login` that
/// ended says nothing about the job. One whose end is noted is never lost, and its issue does not wait long for the clean-up.
pub fn unseen(computer: &Computer, there: Option<&There>, job: &mut Job, why: &str, login: bool) -> Result<()> {
    if job.unseen.is_empty() {
        job.unseen = now();
    }
    if job.ending.is_some() && hours_since(&job.unseen) > CLEAR_HOURS {
        return close(computer, there, job, false);
    }
    if hours_since(&job.unseen) > LOST_HOURS && !login {
        return end(computer, there, job, State::Lost, format!("no sign of it in {LOST_HOURS} hours"));
    }
    let since: String = job.unseen.chars().take(16).collect();
    job.note = format!("not seen since {since}: {why}");
    save(computer, there, job)?;
    let name = &job.place;
    let next = if login { format!("Run `pulsar place login {name}`") } else { "Its jobs may still run".into() };
    tell_of_place(computer, job, &format!("No word from the place {name}. Not seen since {since}: {why}. {next}"))
}

/// The person reads on the page that a place is silent. "" takes the note away.
fn tell_of_place(computer: &Computer, job: &Job, said: &str) -> Result<()> {
    if job.repo.is_empty() {
        return Ok(()); // a test: its person sits at the terminal
    }
    trouble::note(computer, &job.repo, &format!("place-{}", job.place), said, (!said.is_empty()).then_some(1))
}

fn step(there: &There, job: &mut Job, word: &str) -> Answer<()> {
    if job.state == State::Sending {
        return send(there, job);
    }
    if job.ending.is_some() {
        return finish(there, job);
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
            Some(why) => end(computer, Some(there), job, State::Stopped, why),
            None => end(computer, Some(there), job, State::Lost, lost),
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
    let computer = there.computer();
    let why = store::stopping(computer, job);
    if !job.begun
        && let Some(why) = why
    {
        return Ok(end(computer, Some(there), job, State::Stopped, why)?);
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
            store::stop(computer, job, &why.or(bar).unwrap_or_default())?;
            there.stop(job)?;
            (job.state, job.note) = (State::Running, "is being stopped".into());
            return Ok(());
        }
    };
    if !job.begun {
        cleared.send(job)?;
        job.begun = true; // noted first: from here on the job can run, whatever we hear
        save(computer, Some(there), job)?;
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

/// The log and the results come here. How it ends is noted before its folder at the place goes: after a crash between the two, a
/// place that knows the job no more would else make a finished one a lost one.
fn bring_back(there: &There, job: &mut Job, found: &Found) -> Answer<()> {
    let computer = there.computer();
    let whole = there.state(job, "", true)?;
    files::write_whole(&job.folder(computer).join("log"), &whole.log)?;
    heard(job, &whole);
    let left = results_of(there, job)?;
    let taken = left.is_none();
    job.missing.extend(left);
    if job.started.is_empty() {
        job.started = now();
    }
    let (state, note) = if found.code == Some(0) {
        (State::Done, String::new())
    } else if let Some(why) = store::stopping(computer, job) {
        (State::Stopped, why)
    } else {
        (State::Failed, if found.why.is_empty() { why_of(found.code) } else { found.why.clone() })
    };
    job.ending = Some(Ending { state, note, taken });
    save(computer, Some(there), job)?;
    finish(there, job)
}

/// Clear the place, when it has nothing more for us, and close the job.
fn finish(there: &There, job: &mut Job) -> Answer<()> {
    if job.ending.as_ref().is_some_and(|ending| ending.taken) {
        there.remove(job)?;
    }
    Ok(close(there.computer(), Some(there), job, true)?)
}

/// Close a job with the end that its record notes. `cleared`: nothing of it is left at the place that should not be.
fn close(computer: &Computer, there: Option<&There>, job: &mut Job, cleared: bool) -> Result<()> {
    let Some(Ending { state, mut note, taken }) = job.ending.take() else { return Ok(()) };
    if taken && !cleared {
        let left = "its folder stays at the place, which did not clear it";
        note = if note.is_empty() { left.into() } else { format!("{note}; {left}") };
    }
    end(computer, there, job, state, note)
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
                Unsafe::Here(error) => fault(there.computer(), job, &error).to_string(),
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
