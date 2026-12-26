//! What an agent and the person read of jobs and places: nicknames, and no private word.
use base::text::plain_line;
use base::{Computer, Result, files};

use crate::store::{self, Job};
use crate::there::There;
use crate::{choose, place};

/// Of a log, for one answer.
const LOG_SIGNS: usize = 100_000;
/// Of the command, and of the lines at the end of the log.
const COMMAND_SIGNS: usize = 500;
const LINES: usize = 20;

/// How an agent uses a place.
const METHOD: &str = "First a run of some seconds with `--wait`, to see that it works. Measure one step of it.
Estimate the hours from that, then start the long job. Write checkpoints and results into the folder of `--results`.
A job is stopped at 1.5 times its estimate. Its issue waits as `blocked`, and comes back when the job ended.
Then end your work on that issue: do not wait in the session.";

fn start_of(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// One job in one line.
pub fn line(job: &Job) -> String {
    let issue = if job.issue == 0 { String::new() } else { format!("#{}  ", job.issue) };
    let place = if job.place.is_empty() { "no place yet" } else { &job.place };
    let ran = if job.state.is_active() { job.ran_hours() } else { job.ran };
    let done = job.progress.map_or_else(String::new, |[done, of]| format!(", {done} of {of}"));
    let note = if job.note.is_empty() { String::new() } else { format!("  ({})", job.note) };
    let (state, name) = (job.state.name(), start_of(&job.name, 50));
    plain_line(&format!("{}  {state:<8} {name}  {issue}{place}  {ran:.1} of {} h{done}{note}", job.id, job.hours))
}

/// All that a person or an agent wants to know of one job at once.
pub fn whole(job: &Job) -> String {
    let mut out = vec![line(job), format!("command: {}", start_of(&job.run.join(" "), COMMAND_SIGNS))];
    out.extend((!job.sha.is_empty()).then(|| format!("commit: {}", job.sha)));
    out.extend((job.files > 0).then(|| format!("results: {} files, `pulsar job result {}`", job.files, job.id)));
    out.extend(job.missing.iter().map(|why| format!("not brought: {why}")));
    out.extend(["".into(), "the end of its log:".into()]);
    let tail: Vec<&str> = job.tail.lines().collect();
    out.extend(tail[tail.len().saturating_sub(LINES)..].iter().map(ToString::to_string));
    out.iter().map(|line| plain_line(line)).collect::<Vec<_>>().join("\n")
}

/// The log that came back, or its end while the job runs.
pub fn log(computer: &Computer, job: &Job) -> Result<String> {
    let text = files::text(&job.folder(computer).join("log"))?.unwrap_or_else(|| job.tail.clone());
    let end: String = text.chars().skip(text.chars().count().saturating_sub(LOG_SIGNS)).collect();
    let lines: Vec<String> = end.lines().map(plain_line).collect();
    Ok(if lines.is_empty() { "its log is empty".into() } else { lines.join("\n") })
}

/// What an agent needs to choose a place for a job of this project, and the method with it.
pub fn places(computer: &Computer, project: &str) -> Result<String> {
    let (mut good, bad) = place::every(computer);
    good.retain(|place| place.names_project(project));
    if let [only] = &good[..]
        && !only.serves(project)
    {
        return Ok(format!("{0} takes no job: the person runs `pulsar place allow {0} {project}`", only.name()));
    }
    if good.is_empty() {
        let fault = if bad.is_empty() { "" } else { " Some files of places have a fault: `pulsar place list` tells the person." };
        return Ok(format!("This project has no place for jobs. The person connects one with `pulsar place add`.{fault}"));
    }
    let mut out = Vec::new();
    for place in &good {
        let there = There::new(computer, place);
        let (facts, names) = (there.facts(), there.names(&[])?);
        let busy = store::active_at(computer, place.name().as_str());
        let about = names.clean(place.about());
        out.push(format!("{}: {}", place.name(), if about.is_empty() { place.kind().name() } else { &about }));
        if facts.away.is_some_and(|away| away.login) {
            out.push("  not usable: it needs a login of the person".into());
        } else if !there.is_ready() {
            out.push("  not usable: the person did not test it yet".into());
        }
        let limits = place.limits().named();
        let limits = if limits.is_empty() { String::new() } else { format!(". Limits: {}", limits.join(", ")) };
        out.push(format!("  jobs there now: {}{limits}", busy.len()));
        let allow = format!("the person runs `pulsar place allow {} {project}`", place.name());
        match place.share(project) {
            None => out.push(format!("  not usable: {allow}")),
            Some(share) => {
                let used = choose::gpu_hours(&there, Some(project));
                let left = (share.gpu_hours_week - used).max(0.0);
                out.push(format!(
                    "  your share: {} jobs at the same time, {} GPU hours a week, {left:.0} of them left",
                    share.jobs, share.gpu_hours_week
                ));
            }
        }
        if let Some(why) = there.closed_because().filter(|_| there.is_ready()) {
            out.push(format!("  not usable: {why}"));
        }
        for gpu in facts.seen.iter().flat_map(|seen| &seen.gpus) {
            let taken = busy.iter().any(|job| job.gpu.iter().any(|its| its.uuid == gpu.uuid));
            let use_ = if taken { "taken by a job".into() } else { format!("{} GB in use", gpu.used_gb) };
            out.push(format!("  GPU: {}, {} GB, {use_}", names.clean(&gpu.name), gpu.gb));
        }
        let listed = |all: Vec<String>, none: &str| if all.is_empty() { none.into() } else { all.join(", ") };
        let images = listed(place.images().keys().cloned().collect(), "none, a job uses the programs of the computer");
        let data = listed(place.data().keys().map(|name| format!("/data/{name}")).collect(), "none");
        let network = if place.network() { "yes. A job can send away what it reads" } else { "no" };
        out.extend([format!("  images: {images}"), format!("  data: {data}"), format!("  network inside a job: {network}")]);
    }
    Ok(format!("{}\n\n{METHOD}", out.join("\n")))
}

/// What a pause says of the jobs, which it does not end. None when none is at a place.
pub fn going_on(computer: &Computer, repo: &str) -> Option<String> {
    let there = store::active(computer).into_iter().filter(|job| job.repo == repo && !job.place.is_empty()).count();
    (there > 0).then(|| format!("{there} jobs go on: `pulsar job list`. `pulsar job stop --all` ends them"))
}

#[cfg(test)]
mod tests {
    use base::systemd::Systemd;

    use super::*;

    /// A terminal obeys nothing of what `job show` and `job log` print.
    #[test]
    fn no_sign_of_an_agent_changes_a_terminal() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let computer = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, Vec::new());
        let bad = "a\u{202e}b \u{1b}[2J".to_string();
        let job = Job {
            id: "j00000001".into(),
            name: bad.clone(),
            run: vec![bad.clone()],
            note: bad.clone(),
            tail: bad.clone(),
            ..Job::default()
        };
        std::fs::create_dir_all(job.folder(&computer)).expect("a folder");
        std::fs::write(job.folder(&computer).join("log"), &bad).expect("its log");
        for said in [line(&job), whole(&job), log(&computer, &job).expect("a log")] {
            assert!(said.contains("a?b") && !said.contains(['\u{1b}', '\u{202e}']), "{said:?}");
        }
    }
}
