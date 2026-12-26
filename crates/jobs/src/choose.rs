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
        named && place.serves(&job.project) && !(job.waited_for && place.kind() == Kind::Slurm)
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
    // For GPUs, 0 says none. For the others it says no limit.
    if job.gpus as f64 > limits.gpus {
        return Ok(Some(format!("allows {} GPUs for a job", limits.gpus)));
    }
    for (limit, asked, what) in
        [(limits.cpus, job.cpus, "CPUs"), (limits.memory_gb, job.memory_gb, "GB of memory"), (limits.hours, job.hours, "hours")]
    {
        if limit > 0.0 && asked > limit {
            return Ok(Some(format!("allows {limit} {what} for a job")));
        }
    }
    if place.kind() != Kind::Slurm && seen.gpus.iter().filter(|gpu| gpu.gb >= job.gpu_gb).count() < job.gpus {
        let largest = seen.gpus.iter().map(|gpu| gpu.gb).reduce(f64::max);
        return Ok(Some(format!("has {} GPUs{}", seen.gpus.len(), largest.map_or_else(String::new, |gb| format!(" of {gb} GB")))));
    }
    Ok(None)
}

/// What the jobs of a place used in the last 7 days. One that did not end counts with all the time that it may take, also
/// before it runs.
fn gpu_hours(there: &There, place: &Place) -> f64 {
    let jobs = store::every(there.computer()).into_iter().filter(|job| job.place == place.name().as_str());
    let hours = jobs.filter(|job| job.ended.is_empty() || hours_since(&job.ended) < WEEK_HOURS).map(|job| {
        let ran = job.ran_hours();
        job.gpus as f64 * if job.ended.is_empty() { ran.max(there.allowed_seconds(&job) as f64 / 3600.0) } else { ran }
    });
    hours.sum()
}

/// The GPUs for the job, or why there is no room for it now.
pub fn room(there: &There, job: &Job, seen: &Seen) -> std::result::Result<Vec<Gpu>, String> {
    let (place, limits) = (there.place(), there.place().limits());
    let busy = store::active_at(there.computer(), place.name().as_str());
    if limits.jobs > 0.0 && busy.len() as f64 >= limits.jobs {
        return Err(format!("runs {} jobs, its limit", busy.len()));
    }
    if job.gpus > 0 {
        let used = gpu_hours(there, place);
        if used + there.allowed_seconds(job) as f64 / 3600.0 * job.gpus as f64 > limits.gpu_hours_week {
            return Err(format!("has used {used:.0} of its {} GPU hours in 7 days", limits.gpu_hours_week));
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

    const HERE: &str = "kind = \"here\"\nprojects = [\"acme/demo\"]\n[box]\nkind = \"bwrap\"\n[limits]\n";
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
}
