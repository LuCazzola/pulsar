//! What the page shows of jobs and places: nicknames, and no private word.
use base::{Computer, Result};
use jobs::names::{Names, words_here};
use jobs::place::{Place, every};
use jobs::store::{self, Job};
use jobs::there::There;
use serde_json::{Value, json};

const SHOWN: usize = 50;
const NOTE_CHARS: usize = 500;

/// The last jobs of a repository, the newest first. `said` has what the person and the agent said about each one.
pub fn jobs(computer: &Computer, repo: &str, said: impl Fn(&str) -> Value) -> Result<Vec<Value>> {
    let places = every(computer).0;
    let ours = store::every(computer).into_iter().rev().filter(|job| job.repo == repo).take(SHOWN);
    let shown = |job: Job| {
        let mut one = facts(computer, &job, places.iter().find(|place| place.name().as_str() == job.place))?;
        for (key, value) in said(&job.id).as_object().into_iter().flatten() {
            one[key] = value.clone();
        }
        Ok(one)
    };
    ours.map(shown).collect()
}

/// What takes the private words out of a text about a job: those of its place, else those of this computer.
fn names(computer: &Computer, there: Option<&There>) -> Result<Names> {
    there.map_or_else(|| Names::new(&words_here(computer)), |there| there.names(&[]))
}

/// `text` about a job, as the page may have it.
pub fn without_private(computer: &Computer, job: &Job, text: &str) -> Result<String> {
    let places = every(computer).0;
    let there = places.iter().find(|place| place.name().as_str() == job.place).map(|place| There::new(computer, place));
    Ok(names(computer, there.as_ref())?.clean(text))
}

fn facts(computer: &Computer, job: &Job, place: Option<&Place>) -> Result<Value> {
    let there = place.map(|place| There::new(computer, place));
    let names = names(computer, there.as_ref())?;
    // After so many hours it is stopped.
    let most = there.map_or(1.5 * job.hours, |there| there.allowed_seconds(job) as f64 / 3600.0);
    Ok(json!({
        "id": job.id, "issue": job.issue, "place": job.place, "state": job.state.name(), "gpus": job.gpus, "progress": job.progress,
        "asked": job.asked, "started": job.started, "ended": job.ended, "hours": job.hours, "files": job.files,
        "name": names.clean(&job.name), "note": names.clean(&job.note).chars().take(NOTE_CHARS).collect::<String>(),
        "stopping": store::stopping(computer, job).is_some(), "most": (100.0 * most).round() / 100.0,
        "say": [], "thinking": false, "why": "",
    }))
}

/// One job as the page has it, with no private word of its place and without what was said about it.
pub fn facts_of(computer: &Computer, job: &Job) -> Result<Value> {
    let places = every(computer).0;
    let mut one = facts(computer, job, places.iter().find(|place| place.name().as_str() == job.place))?;
    if let Some(one) = one.as_object_mut() {
        one.retain(|key, _| !["say", "thinking", "why"].contains(&key.as_str()));
    }
    Ok(one)
}

/// The places that the agents of a project, `owner/name`, may use.
pub fn places(computer: &Computer, project: &str) -> Result<Vec<Value>> {
    every(computer).0.iter().filter(|place| place.serves(project)).map(|place| about(computer, place)).collect()
}

fn about(computer: &Computer, place: &Place) -> Result<Value> {
    let there = There::new(computer, place);
    let (facts, names, busy) = (there.facts(), there.names(&[])?, store::active_at(computer, place.name().as_str()));
    let is_taken = |uuid: &str| busy.iter().flat_map(|job| &job.gpu).any(|gpu| gpu.uuid == uuid);
    let gpus = facts.seen.iter().flat_map(|seen| &seen.gpus);
    let gpus: Vec<Value> = gpus.map(|gpu| json!({"name": names.clean(&gpu.name), "gb": gpu.gb, "taken": is_taken(&gpu.uuid)})).collect();
    Ok(json!({
        "name": place.name().as_str(), "kind": place.kind().name(), "about": names.clean(place.about()), "jobs": busy.len(),
        "jobs_most": place.limits().jobs, "gpus": gpus, "away": facts.away.as_ref().map_or("", |away| &away.since),
        "needs_login": facts.away.as_ref().is_some_and(|away| away.login),
        // A place that takes no job is not free.
        "ready": there.closed_because().is_none(),
    }))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use base::systemd::Systemd;

    use super::*;

    /// `the_page_and_the_agent_read_no_private_word`, the page's side.
    #[test]
    fn the_page_reads_no_private_word_of_a_place() {
        let made = tempfile::tempdir().expect("a folder");
        let at = |name: &str| made.path().join(name);
        let timer = Systemd { units: at("units"), live: false };
        let computer = Computer::at(&at("home"), at("state"), at("config"), timer, Vec::new());
        fs::create_dir_all(at("config/places")).expect("a folder");
        let file = at("config/places/near.toml");
        let place = "kind = \"here\"\nshares = {\"acme/demo\" = {jobs = 100, gpu_hours_week = 10000}}\nabout = \"near secretword\"\n[private]\nhide = [\"secretword\"]\n\
                     [box]\nkind = \"bwrap\"\n[limits]\nhours = 5\n";
        fs::write(&file, place).expect("the place");
        fs::set_permissions(at("config/places"), fs::Permissions::from_mode(0o700)).expect("a private folder");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("a private file");
        let job = json!({"id": "j00000001", "asked": "", "name": "run secretword", "run": ["true"], "hours": 1.0, "results": "out",
                         "repo": "demo", "place": "near", "note": "died on SecretWord"});
        let job: Job = serde_json::from_value(job).expect("a job");
        let shown = [facts_of(&computer, &job).expect("the job"), json!(places(&computer, "acme/demo").expect("the places"))];
        let text = json!(shown).to_string();
        assert!(text.contains("near [hidden]") && !text.to_lowercase().contains("secretword"), "{text}");
    }
}
