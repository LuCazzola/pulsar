//! Whether a place takes a job: it may, it is large enough, and it has room now.
use base::{Computer, Result};

use crate::place::{self, Kind, Nickname, Place};
use crate::store::{self, Gpu, Job, hours_since};
use crate::there::{Seen, There};

/// A GPU with less of its memory in use is free, when the agent did not say how much it needs.
const FREE_SHARE: f64 = 0.1;
/// The days of the limit `gpu_hours_week`.
const WEEK_HOURS: f64 = 7.0 * 24.0;

/// The places that the agent's word allows, in the person's order. A cluster has a queue, so no session waits for one.
pub fn candidates(computer: &Computer, job: &Job) -> Result<Vec<Place>> {
    if !job.test.is_empty() || job.real {
        return Ok(vec![Place::read(computer, &Nickname::new(&job.wanted)?)?]);
    }
    let (mut found, _) = place::every(computer);
    found.retain(|place| {
        let named = job.wanted == "any" || job.wanted == place.name().as_str();
        // One that names the project without a share stays: `clear` refuses it, and names the command.
        named && place.names_project(&job.project) && !(job.waited_for && place.kind() == Kind::Slurm)
    });
    Ok(found)
}

/// Each place that the job could go to, with the reason why it never fits there, from what is known without a question.
pub fn reasons(computer: &Computer, job: &Job) -> Result<Vec<(Nickname, Option<String>)>> {
    let reason = |place: Place| {
        let there = There::new(computer, &place);
        let why = match there.facts().seen {
            Some(seen) => too_small(&there, job, &seen)?,
            None => there.clear(job)?.err(),
        };
        Ok((place.name().clone(), why))
    };
    candidates(computer, job)?.into_iter().map(reason).collect()
}

/// Why this job never fits there. None when it does. Agents read it.
pub fn too_small(there: &There, job: &Job, seen: &Seen) -> Result<Option<String>> {
    if let Err(why) = there.clear(job)? {
        return Ok(Some(why));
    }
    let place = there.place();
    let names: Vec<&str> = place.images().keys().map(String::as_str).collect();
    if names.is_empty() && !job.image.is_empty() {
        return Ok(Some("has no images: leave `--image` out".into()));
    }
    if !names.is_empty() && !names.contains(&job.image.as_str()) {
        return Ok(Some(format!("needs `--image`, one of {}", names.join(", "))));
    }
    let missing: Vec<&str> = job.data.iter().filter(|name| !place.data().contains_key(*name)).map(String::as_str).collect();
    if !missing.is_empty() {
        return Ok(Some(format!("does not have the data {}", missing.join(", "))));
    }
    let limits = place.limits();
    // For GPUs, 0 says none. For the others it says no limit. A test of the box needs none of the limits.
    if job.test.is_empty() && job.gpus as f64 > limits.gpus {
        return Ok(Some(format!("allows {} GPUs for a job", limits.gpus)));
    }
    for (limit, asked, what) in
        [(limits.cpus, job.cpus, "CPUs"), (limits.memory_gb, job.memory_gb, "GB of memory"), (limits.hours, job.hours, "hours")]
    {
        if limit > 0.0 && asked > limit {
            return Ok(Some(format!("allows {limit} {what} for a job")));
        }
    }
    // Used hours come back after 7 days, but more than a whole week gives never comes. So such a job does not wait.
    if job.test.is_empty() && job.gpus > 0 {
        let asked = there.allowed_seconds(job) as f64 / 3600.0 * job.gpus as f64;
        let never = |who: &str, week: f64| format!("{who} {week} GPU hours in 7 days, and the job asks for {asked}");
        if asked > limits.gpu_hours_week {
            return Ok(Some(never("gives", limits.gpu_hours_week)));
        }
        if let Some(share) = place.share(&job.project).filter(|share| !job.real && asked > share.gpu_hours_week) {
            return Ok(Some(never("gives this repository", share.gpu_hours_week)));
        }
    }
    if place.kind() != Kind::Slurm && seen.gpus.iter().filter(|gpu| gpu.gb >= job.gpu_gb).count() < job.gpus {
        let largest = seen.gpus.iter().map(|gpu| gpu.gb).reduce(f64::max);
        return Ok(Some(format!("has {} GPUs{}", seen.gpus.len(), largest.map_or_else(String::new, |gb| format!(" of {gb} GB")))));
    }
    Ok(None)
}

/// What the jobs of a place used in the last 7 days, or those of one repository. One that did not end counts with all the
/// time that it may take, also before it runs.
pub fn gpu_hours(there: &There, project: Option<&str>) -> f64 {
    let (place, own) = (there.place(), |job: &Job| project.is_none_or(|one| job.project.eq_ignore_ascii_case(one)));
    let jobs = store::every(there.computer()).into_iter().filter(|job| job.place == place.name().as_str() && own(job));
    let hours = jobs.filter(|job| job.ended.is_empty() || hours_since(&job.ended) < WEEK_HOURS).map(|job| {
        let ran = job.ran_hours();
        job.gpus as f64 * if job.ended.is_empty() { ran.max(there.allowed_seconds(&job) as f64 / 3600.0) } else { ran }
    });
    hours.fold(0.0, |all, one| all + one) // `sum` of none is -0.0
}

/// The GPUs for the job, or why there is no room for it now.
pub fn room(there: &There, job: &Job, seen: &Seen) -> std::result::Result<Vec<Gpu>, String> {
    let (place, limits) = (there.place(), there.place().limits());
    // A record that cannot be read may hold GPU hours or a job at work, so it never makes room.
    if job.test.is_empty()
        && let Some(damaged) = store::all(there.computer()).1.first()
    {
        return Err(format!("takes no job while a record is damaged: {damaged}"));
    }
    let busy = store::active_at(there.computer(), place.name().as_str());
    if limits.jobs > 0.0 && busy.len() as f64 >= limits.jobs {
        return Err(format!("runs {} jobs, its limit", busy.len()));
    }
    let asked = there.allowed_seconds(job) as f64 / 3600.0 * job.gpus as f64;
    if job.gpus > 0 && job.test.is_empty() {
        let used = gpu_hours(there, None);
        if used + asked > limits.gpu_hours_week {
            return Err(format!("has used {used:.0} of its {} GPU hours in 7 days", limits.gpu_hours_week));
        }
    }
    // A job of the person, a test or a real one, takes of no repository's share.
    if let Some(share) = place.share(&job.project).filter(|_| job.test.is_empty() && !job.real) {
        let own = busy.iter().filter(|other| other.project.eq_ignore_ascii_case(&job.project)).count();
        if own as f64 >= share.jobs {
            return Err(format!("runs {own} jobs of this repository, its share"));
        }
        let used = gpu_hours(there, Some(&job.project));
        if job.gpus > 0 && used + asked > share.gpu_hours_week {
            return Err(format!("has used {used:.0} of the {} GPU hours that this repository has in 7 days", share.gpu_hours_week));
        }
    }
    if limits.disk_gb > 0.0 && place.kind() != Kind::Slurm && (seen.free_kb as f64) / 1e6 < limits.disk_gb {
        return Err("has too little room on its disk".into());
    }
    if place.kind() == Kind::Slurm || job.gpus == 0 {
        return Ok(Vec::new());
    }
    let taken = |gpu: &Gpu| busy.iter().any(|other| other.gpu.iter().any(|its| its.uuid == gpu.uuid));
    let room = |gpu: &Gpu| if job.gpu_gb > 0.0 { gpu.gb - gpu.used_gb >= job.gpu_gb } else { gpu.used_gb <= FREE_SHARE * gpu.gb };
    let mut free: Vec<Gpu> = seen.gpus.iter().filter(|gpu| !taken(gpu) && room(gpu)).cloned().collect();
    if free.len() < job.gpus {
        return Err(format!("has {} free GPUs of {}", free.len(), seen.gpus.len()));
    }
    free.truncate(job.gpus);
    Ok(free)
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;
    use crate::place::tests::place;
    use crate::reach::Way;

    const HERE: &str = "kind = \"here\"\n[shares.\"acme/demo\"]\njobs = 1\ngpu_hours_week = 4\n[box]\nkind = \"bwrap\"\n[limits]\n";
    const FIVE: [&str; 5] = ["jobs = 1", "hours = 1", "gpus = 0", "gpu_hours_week = 0", "disk_gb = 1"];

    /// A missing limit stops each job of an agent.
    #[test]
    fn a_place_without_a_limit_takes_no_job() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let job = Job { project: "acme/demo".into(), hours: 0.5, ..Job::default() };
        let why = |limits: &[&str]| {
            let held = place("near", &format!("{HERE}{}\n", limits.join("\n"))).expect("a place");
            let there = There::through(Way::through(&computer, &held, &["false"]));
            there.note(|facts| facts.tested = Some(held.digest().into())).expect("noted");
            (held.lacks().to_vec(), there.clear(&job).expect("a pattern").err().unwrap_or_default())
        };
        for one in 0..FIVE.len() {
            let mut four = FIVE.to_vec();
            let name = four.remove(one).split(' ').next().expect("a name");
            assert_eq!(why(&four).0, [name]);
        }
        assert_eq!(why(&["jobs = 0", "hours = 0", "gpus = 0", "gpu_hours_week = 0", "disk_gb = 0"]).0, ["jobs", "hours", "disk_gb"]);
    }

    /// The share of one repository holds it back, and no other one. The limits of the place hold for both.
    #[test]
    fn a_repository_that_used_its_share_waits_alone() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let text = "kind = \"slurm\"\n[private]\nssh = \"zofia@big\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n\
                    [shares.\"acme/demo\"]\njobs = 2\ngpu_hours_week = 4\n[shares.\"acme/other\"]\njobs = 1\ngpu_hours_week = 100\n\
                    [limits]\njobs = 3\nhours = 10\ngpus = 8\ngpu_hours_week = 20\ndisk_gb = 1\n";
        let held = place("big", text).expect("a place");
        let there = There::through(Way::through(&computer, &held, &["false"]));
        let seen: Seen = serde_json::from_value(serde_json::json!({"at": "", "home": "/h", "real": [], "user": "u", "uid": 1, "gid": 1,
            "free_kb": 100_000_000, "has": [], "hosts": [], "gpus": []}))
        .expect("what a place says");
        let job = |id: &str, project: &str, gpus: usize, hours: f64| Job {
            id: id.into(),
            project: project.into(),
            place: "big".into(),
            state: store::State::Running,
            gpus,
            hours,
            ..Job::default()
        };
        let keep = |job: Job| {
            std::fs::create_dir_all(job.folder(&computer)).expect("a folder");
            store::save(&computer, &job).expect("a record");
        };
        let why = |project: &str, gpus, hours| room(&there, &job("j0000000f", project, gpus, hours), &seen).err().unwrap_or_default();
        assert_eq!((why("acme/demo", 1, 2.0), why("acme/other", 1, 2.0)), (String::new(), String::new()));
        keep(job("j00000001", "acme/demo", 1, 2.0)); // 3 GPU hours with the half on top
        assert!(why("acme/demo", 1, 2.0).contains("of the 4 GPU hours that this repository has"));
        assert_eq!(why("acme/other", 1, 2.0), "");
        keep(job("j00000002", "acme/demo", 0, 2.0));
        assert!(why("ACME/Demo", 0, 2.0).contains("its share"));
        assert_eq!(why("acme/other", 1, 2.0), "");
        assert!(why("acme/other", 2, 6.0).contains("of its 20 GPU hours"), "the place holds them all");
        keep(job("j00000003", "acme/other", 0, 2.0));
        assert!(why("acme/other", 0, 2.0).contains("runs 3 jobs, its limit"));
    }

    /// Used hours come back after 7 days. More than a whole week gives never comes, so such a job does not wait.
    #[test]
    fn more_gpu_hours_than_a_week_gives_is_refused_and_does_not_wait() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let text = "kind = \"slurm\"\n[private]\nssh = \"zofia@cluster\"\nfolder = \"~/jobs\"\n[box]\nkind = \"bwrap\"\n\
                    [shares.\"acme/demo\"]\njobs = 2\ngpu_hours_week = 4\n[shares.\"acme/other\"]\njobs = 1\ngpu_hours_week = 100\n\
                    [limits]\njobs = 3\nhours = 10\ngpus = 8\ngpu_hours_week = 20\ndisk_gb = 1\n";
        let held = place("big", text).expect("a place");
        let there = There::through(Way::through(&computer, &held, &["false"]));
        let seen: Seen =
            serde_json::from_value(serde_json::json!({"at": "", "home": "/h", "real": ["/h", "/h/jobs"], "user": "u", "uid": 1, "gid": 1,
            "free_kb": 100_000_000, "has": ["tar", "timeout", "du", "sha256sum", "sbatch", "squeue", "scancel"], "hosts": [], "gpus": []}))
            .expect("what a place says");
        there.note(|facts| (facts.tested, facts.seen) = (Some(held.digest().into()), Some(seen.clone()))).expect("noted");
        let why = |project: &str, gpus, hours, real| {
            let job = Job { project: project.into(), gpus, hours, real, ..Job::default() };
            too_small(&there, &job, &seen).expect("a pattern").unwrap_or_default()
        };
        assert_eq!(why("acme/demo", 1, 2.0, false), "");
        let share = why("acme/demo", 1, 4.0, false); // 6 GPU hours with the half on top
        assert!(share.contains("gives this repository 4 GPU hours in 7 days"), "{share}");
        assert_eq!(why("acme/demo", 1, 4.0, true), "", "a job of the person takes of no share");
        let whole = why("acme/other", 3, 8.0, false);
        assert!(whole.contains("gives 20 GPU hours in 7 days"), "{whole}");
    }
}
