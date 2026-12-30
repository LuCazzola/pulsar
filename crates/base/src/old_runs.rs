//! The runs of the program in Python that work at this moment (#244). Their hooks start Python with the installed link.
//! A link that leads to this program then makes each later session of such a run useless: its guards refuse every call.
//!
//! A run holds `<state>/locks/<id>.lock` until its process ends, in Python as here. So a lock that is free is nobody's run,
//! also when its file is still there.
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::routines::{self, Routine};
use crate::{Computer, Result, fail, files, runs};

/// The locks of each run and talk, none of which works now. No new one of them starts while the caller keeps these.
/// A fault names each that works, and how to end it.
pub(crate) fn hold_off(computer: &Computer) -> Result<Vec<File>> {
    let routines = routines::all(computer);
    // A `sync` of 0.3 renames the file of a removed routine, also while it runs, and a file can be damaged. So the
    // files of the locks say which runs there can be, beside the routines.
    let locks = files::with_ending(&computer.state.join("locks"), "lock");
    let mut ids: BTreeSet<String> = locks.iter().filter_map(|file| run_of(file)).collect();
    ids.extend(routines.iter().map(|one| one.id().to_string()));
    let (mut held, mut working) = hold(computer, &routines, ids)?;
    // A talk of the control page is a thread of the page's loop, which holds `page.lock`.
    match files::lock(computer, "page.lock", false)? {
        Some(lock) => held.push(lock),
        None if talks(computer) => working.push(
            "a talk on the control page works: wait for its next question, or end it with `systemctl --user stop pulsar-page.service 'pulsar-look-*'`"
                .into(),
        ),
        None => {}
    }
    if working.is_empty() {
        return Ok(held);
    }
    fail(format!(
        "the installed pulsar is the one in Python, and it works now. Its later sessions could do nothing with this one in its \
         place. End what is below, or wait for its end, and run this again:\n  {}",
        working.join("\n  ")
    ))
}

/// The locks of each run of one repository, and what of it works, each with how to end it. While the caller keeps the
/// locks, no run of it starts, and no new copy.
pub fn hold_off_repo(computer: &Computer, repo: &str) -> Result<(Vec<File>, Vec<String>)> {
    let copies = files::lock(computer, &format!("copies-{repo}.lock"), true)?;
    let routines = routines::of(computer, repo);
    let mut ids: BTreeSet<String> = routines.iter().map(|one| one.id().to_string()).collect();
    // A routine that a `sync` took away while it ran has no other trace than its kept file.
    let removed = files::with_ending(&computer.state.join("routines"), "removed");
    ids.extend(removed.iter().map(|file| files::note(file)).filter_map(|table| {
        let its = Routine(table);
        (its.repo() == repo && !its.id().is_empty() && !its.id().contains('/')).then(|| its.id().to_string())
    }));
    // A restless run gives its lock back for a moment while it takes up a new program: its note says that it lives.
    let mut between = Vec::new();
    for routine in routines.iter().filter(|one| one.constellation().is_some()) {
        if runs::active(computer, routine)?.is_some() {
            between.push(routine.id().to_string());
        }
    }
    let (mut held, mut working) = hold(computer, &routines, ids.into_iter().filter(|id| !between.contains(id)).collect())?;
    working.extend(routines.iter().filter(|one| between.iter().any(|id| id == one.id())).map(|one| of_constellation(computer, one)));
    held.extend(copies);
    Ok((held, working))
}

/// The locks of these runs that are free, and for each other run a line that names it and how to end it.
fn hold(computer: &Computer, routines: &[Routine], ids: BTreeSet<String>) -> Result<(Vec<File>, Vec<String>)> {
    let (mut held, mut working, mut busy) = (Vec::new(), Vec::new(), Vec::new());
    for id in ids {
        match files::lock(computer, &format!("{id}.lock"), false)? {
            Some(lock) => held.push(lock),
            None => busy.push(id),
        }
    }
    // The constellations first: the agents of one that runs end with it, and have no stop of their own. The process of
    // its run holds their locks too.
    let mut named: BTreeSet<u32> = BTreeSet::new();
    let mut others: BTreeMap<(Option<u32>, Option<&str>), Vec<&str>> = BTreeMap::new();
    for id in &busy {
        if let Some(routine) = routines.iter().find(|one| one.id() == id && one.constellation().is_some()) {
            working.push(of_constellation(computer, routine));
            named.extend(holder(computer, id));
        }
    }
    for id in &busy {
        if routines.iter().any(|one| one.id() == id && one.constellation().is_some()) {
            continue;
        }
        match holder(computer, id) {
            Some(pid) if named.contains(&pid) => {}
            Some(pid) => others.entry((Some(pid), None)).or_default().push(id),
            None => others.entry((None, Some(id))).or_default().push(id),
        }
    }
    working.extend(others.into_iter().map(|((pid, _), ids)| {
        let ids = ids.join(", ");
        match pid {
            Some(pid) => format!("{ids} runs: `kill {pid}` ends it now"),
            None => format!("{ids} runs, and this computer does not say in which process: wait for its end"),
        }
    }));
    Ok((held, working))
}

/// The id of the run that this lock file is for, when it is for one. The other locks of 0.3 and of this program guard one
/// short step, the jobs or the page, and none of them runs a session.
fn run_of(file: &Path) -> Option<String> {
    const OTHERS: [&str; 5] = ["computer", "install", "page", "jobs", "jobs-timer"];
    const ENDS: [&str; 5] = [".crossing", ".pause", ".seen", ".settings", ".talks"];
    let id = file.file_stem()?.to_str()?;
    (!OTHERS.contains(&id) && !ENDS.iter().any(|end| id.ends_with(end))).then(|| id.to_string())
}

/// How often the list of locks is read before no process holds one. The system can leave a line out of one read while
/// other locks change (#324).
const READS: usize = 10;

/// The process that holds the lock of a run, as the system lists it. A line with `->` is one that waits for it.
fn holder(computer: &Computer, id: &str) -> Option<u32> {
    let file = std::fs::metadata(computer.state.join("locks").join(format!("{id}.lock"))).ok()?.ino().to_string();
    holder_in(&file, || std::fs::read_to_string("/proc/locks").ok())
}

/// The process that holds the lock on the file with this number, in the lists that `list` reads.
fn holder_in(file: &str, mut list: impl FnMut() -> Option<String>) -> Option<u32> {
    (0..READS).find_map(|_| {
        list()?.lines().find_map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
            // The device is left out: some file systems give `stat` another one than this list.
            [_, "FLOCK", _, _, pid, place, ..] if place.rsplit(':').next() == Some(file) => pid.parse().ok().filter(|pid| *pid > 0),
            _ => None,
        })
    })
}

fn of_constellation(computer: &Computer, routine: &Routine) -> String {
    let name = routine.constellation().unwrap_or_default();
    format!(
        "{name} of {repo} runs: `{program} stop {name} --repo {repo}` ends it after its present session",
        repo = routine.repo(),
        program = computer.installed().display()
    )
}

/// Whether a talk of some repository waits for its session.
fn talks(computer: &Computer) -> bool {
    let repos = std::fs::read_dir(computer.state.join("page")).into_iter().flatten().flatten();
    repos
        .flat_map(|repo| files::with_ending(&repo.path().join("talks"), "json"))
        .any(|talk| files::note(&talk).get("status").and_then(|status| status.as_str()) == Some("thinking"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: &str = "1: FLOCK  ADVISORY  WRITE 4242 08:01:77 0 EOF\n";

    #[test]
    fn a_holder_that_one_read_of_the_list_misses_is_found() {
        let mut lists = ["", HELD].into_iter().map(str::to_string);
        assert_eq!(holder_in("77", || lists.next()), Some(4242));
    }

    #[test]
    fn a_lock_that_no_read_shows_ends_after_a_fixed_number_of_reads() {
        let mut reads = 0;
        let found = holder_in("78", || {
            reads += 1;
            Some(HELD.to_string())
        });
        assert_eq!((found, reads), (None, READS));
    }
}
