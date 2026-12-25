//! One pass over all jobs: send what waits, look at what runs, bring back what ended, and say so on the issue. The timer starts
//! it each minute, and it costs no tokens. Each step can be done again after a crash: the record and the job's folder at the
//! place say what was done.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base::text::plain_line;
use base::{Computer, Fault, Result, pause, trouble};

use crate::place::{Nickname, Place};
use crate::store::{self, Job};
use crate::there::There;
use crate::{issue, step};

/// Between two passes over all jobs, while a session waits for a short one. A cluster is asked no more often.
const WHOLE: Duration = Duration::from_secs(55);
/// Between two looks at the short ones, from the first to the longest.
const QUICK: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(3)];
/// How often GitHub is told of a job, once a minute, before the person hears that it was not.
const TRIES: u32 = 60;

/// What the timer starts. It ends after one pass, or when no session waits for a short job any more. While another pass runs,
/// it does nothing: the timer comes back.
pub fn watch(computer: &Computer) -> Result<()> {
    let Some(_pass) = store::lock(computer)? else { return Ok(()) };
    let program = || computer.installed().canonicalize().ok();
    let (began, [mut pause, longest]) = (program(), QUICK);
    let mut last = None;
    loop {
        let whole = last.is_none_or(|last: Instant| last.elapsed() > WHOLE);
        if whole {
            last = Some(Instant::now());
        }
        look(computer, whole)?;
        // After an update the new program goes on.
        if program() != began || !store::active(computer).iter().any(|job| job.waited_for) {
            return Ok(());
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(longest);
    }
}

/// `whole`: all jobs, and not only the short ones that a session waits for.
fn look(computer: &Computer, whole: bool) -> Result<()> {
    let (jobs, damaged) = store::all(computer);
    if whole {
        damaged.iter().for_each(|fault| computer.warn(format!("pulsar: {fault}")));
    }
    let mut at_places: BTreeMap<String, Vec<Job>> = BTreeMap::new();
    for mut job in jobs.into_iter().filter(|job| job.state.is_active() && (whole || job.waited_for)) {
        if job.place.is_empty()
            && let Err(fault) = step::find_place(computer, &mut job)
        {
            broke(computer, &job, fault);
        }
        if job.state.is_active() && !job.place.is_empty() {
            at_places.entry(job.place.clone()).or_default().push(job);
        }
    }
    // One slow place does not hold up the others.
    std::thread::scope(|all| {
        let looks: Vec<_> = at_places.iter_mut().map(|(name, jobs)| (name, all.spawn(|| at_place(computer, name, jobs)))).collect();
        for (name, look) in looks {
            if look.join().is_err() {
                computer.warn(format!("pulsar: the look at the place {name} broke off. The next pass tries again"));
            }
        }
    });
    for mut job in store::every(computer).into_iter().filter(|job| !job.told) {
        if let Err(fault) = tell(computer, &mut job) {
            broke(computer, &job, fault);
        }
    }
    store::tidy(computer)?;
    store::keep_timer(computer)
}

/// Everything about the jobs of one place.
fn at_place(computer: &Computer, name: &str, jobs: &mut [Job]) {
    match Nickname::new(name).and_then(|name| Place::read(computer, &name)) {
        Ok(place) => step::at_place(&There::new(computer, &place), jobs, &|job, fault| broke(computer, job, fault)),
        Err(fault) => {
            computer.warn(format!("pulsar: the place {}: {}", plain_line(name), plain_line(fault.first_line())));
            for job in jobs {
                let why = "its file has a fault: the person runs `pulsar place list`";
                if let Err(fault) = step::unseen(computer, None, job, why, false) {
                    broke(computer, job, fault);
                }
            }
        }
    }
}

/// What goes wrong with one job holds up no other, and the person hears of it.
fn broke(computer: &Computer, job: &Job, fault: Fault) {
    let said = step::fault(computer, job, &fault);
    if !job.repo.is_empty()
        && let Err(second) = trouble::note(computer, &job.repo, &note_of(job), &format!("The job {}: {said}", job.id), Some(1))
    {
        computer.warn(format!("{}: {}", job.id, second.first_line()));
    }
}

/// The key of what the page says about a job.
fn note_of(job: &Job) -> String {
    format!("job-{}", job.id)
}

/// Say it on the issue. What GitHub does not take is tried again at the next pass.
fn tell(computer: &Computer, job: &mut Job) -> Result<()> {
    if pause::on(computer, &job.repo) {
        return Ok(()); // then nothing goes to GitHub
    }
    match issue::open(computer, job).and_then(|github| issue::tell(computer, &github, job)) {
        Ok(()) => job.told = true,
        Err(fault) => {
            job.tries += 1;
            computer.warn(format!("{}: GitHub was not told: {}", job.id, plain_line(fault.first_line())));
            if job.tries >= TRIES {
                job.told = true;
                let said = format!("The issue #{} was not told that its job {} ended", job.issue, job.id);
                trouble::note(computer, &job.repo, &note_of(job), &said, Some(3))?;
            }
        }
    }
    store::save(computer, job)
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    /// A job whose place cannot even be read is named to the person, with no path, and the next one is still looked at.
    #[test]
    fn one_bad_job_holds_up_no_other_job() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let bad = Job {
            id: "j00000001".into(),
            asked: store::now(),
            repo: "demo".into(),
            test: "x".into(),
            wanted: "gone".into(),
            ..Job::default()
        };
        let good = Job { id: "j00000002".into(), asked: store::now(), wanted: "any".into(), ..Job::default() };
        for job in [&bad, &good] {
            std::fs::create_dir_all(job.folder(&computer)).expect("a folder");
            store::save(&computer, job).expect("saved");
        }
        watch(&computer).expect("the pass goes on");
        let next = store::read(&computer, &good.id).expect("whole").expect("there");
        assert_eq!(next.note, "no place is there for it now");
        let said: String = trouble::noted(&computer, "demo").into_iter().map(|(text, _)| text).collect();
        assert!(said.starts_with("The job j00000001: this computer had a fault") && !said.contains('/'), "{said}");
    }
}
