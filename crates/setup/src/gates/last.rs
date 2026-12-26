//! The last gates: the checks in a real session, the settings that bind this computer, the timers, `pulsar doctor`.
use std::path::Path;
use std::sync::LazyLock;

use ::github::rights;
use base::consent::{self, Shown};
use base::ordered::Json;
use base::programs::{command, end_of, must};
use base::repository::{CONFIG, Clone};
use base::text::{pattern, plain_line};
use base::{Fault, Result, Table, local, routines, sync, tables};
use jiff::Zoned;
use regex::Regex;
use serde_json::{Value, json};

use super::{Gate, Person, Setup, Stop, files};
use crate::doctor::{self, Found};
use crate::project::{AZIMUTH, BRANCH};
use crate::record::kept;

/// The program that runs, also after its file was replaced.
const MYSELF: &str = "/proc/self/exe";

/// What a passed test of the checks is a proof of.
fn proof_of(setup: &mut Setup, config: &Table) -> Result<String> {
    let azimuth = if setup.installed()? {
        let clone = setup.clone()?;
        clone.has(&format!("{}:{AZIMUTH}", clone.main()))
    } else {
        setup.project.has_azimuth()
    };
    Ok(doctor::proof_of(config, azimuth))
}

pub fn verify(setup: &mut Setup) -> Gate {
    let config = setup.config()?;
    let of = proof_of(setup, &config)?;
    let proof = setup.record.get("proof");
    if proof["of"].as_str() != Some(&of) || !tables::says(tables::table(&config, "sandbox").get("verified")) {
        return Err(Stop::missing("the checks and the login did not run in a session yet, or the settings changed since"));
    }
    Ok(format!("checks and login passed in a session on {}, {} min", proof["on"].as_str().unwrap_or("?"), proof["minutes"]))
}

/// Longer sessions for checks over 10 minutes: each task pays for the checks at least twice.
fn limits_for(minutes: u64, ci_runs: bool) -> Value {
    if minutes <= 10 {
        return json!({});
    }
    json!({
        "builder": {"max_minutes": 60 + 3 * minutes, "max_tasks": if minutes > 30 { 1 } else { 2 }},
        "reviewer": {"max_minutes": if ci_runs { 60 } else { 30 + 2 * minutes }},
    })
}

/// Reached only when every gate before it passes: the one place that writes the date. Of a repository that has pulsar
/// already it runs the accepted commit only, and not what the person has open.
pub fn run_verify(setup: &mut Setup, person: &dyn Person) -> Result<(), Stop> {
    let installed = setup.installed()?;
    let config = setup.config()?;
    let before = proof_of(setup, &config)?;
    let folder = tempfile::Builder::new().prefix("pulsar-setup-").tempdir();
    let folder = folder.map_err(|error| Fault::new(format!("no temporary folder could be made: {error}")))?;
    let place = if installed {
        keep_settings(setup, person)?;
        settings(setup)?;
        let copy = folder.path().join("copy");
        let clone = setup.clone()?;
        let accepted = consent::head_of(clone)?;
        must(clone.git(&["worktree", "add", "-q", "--detach", &copy.display().to_string(), &accepted]), "git worktree add")?;
        copy
    } else {
        files::checked_out(setup)?;
        setup.project.root().to_path_buf()
    };
    setup.computer.warn("      the checks and the login run in real sessions now; this takes as long as the checks take");
    let program = setup.computer.installed().display().to_string();
    let mut verify = command(&program, &["verify"], None);
    verify.arg(&place);
    // The person's yes to the plan covers what this setup wrote and nobody merged yet.
    if !installed {
        verify.args(["--plan", setup.record.get("accepted").as_str().unwrap_or("")]);
    }
    let done = end_of(verify, None);
    if installed {
        setup.clone()?.git(&["worktree", "prune"]);
    }
    let out = String::from_utf8_lossy(&done.out).into_owned();
    if !done.ok {
        let said: Vec<&str> = out.lines().chain(done.err.lines()).filter(|line| !line.trim().is_empty()).collect();
        let fails: Vec<&str> = said.iter().copied().filter(|line| line.starts_with("FAIL")).collect();
        let fails = if fails.is_empty() { &said[said.len().saturating_sub(6)..] } else { &fails[..fails.len().min(12)] };
        let fails: Vec<String> = fails.iter().map(|line| plain_line(line)).collect();
        return Err(Stop::missing(format!("`pulsar verify` failed:\n{}", fails.join("\n"))));
    }
    static TOOK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?m)^the checks take .*check_minutes = (\d+)"));
    let minutes: u64 = TOOK.captures(&out).and_then(|found| found[1].parse().ok()).unwrap_or(0);
    let today = Zoned::now().date().to_string();
    if !installed {
        let file = setup.project.root().join(CONFIG);
        let text = base::files::text(&file)?.unwrap_or_default();
        let text = local::edited(&text, "ci", "check_minutes", Some(&json!(minutes)));
        let text = local::edited(&text, "sandbox", "verified", Some(&json!(today)));
        base::files::write_whole(&file, &text)?;
    }
    let ci_runs = setup.answer("ci")["runs_checks"] == true;
    let proof = json!({"of": before, "on": today, "minutes": minutes});
    setup.record.save([("proof", kept(&proof)), ("limits", kept(&limits_for(minutes, ci_runs)))])?;
    Ok(())
}

pub fn workflows(setup: &mut Setup) -> Gate {
    let url = setup.project.url.clone();
    let (owner, name) = (setup.project.owner.clone(), setup.project.name.clone());
    if let Err(fault) = rights::no_workflow_writes(setup.clone()?, &url) {
        let said = fault.to_string();
        let path = format!("repos/{owner}/{name}/actions/permissions/workflow");
        let narrow = ["gh", "api", "-X", "PUT", &path, "-f", "default_workflow_permissions=read"];
        return Err(Stop::yours(said.split(" Run: ").next().unwrap_or_default()).run(&narrow));
    }
    Ok("no workflow changes the default branch by itself".into())
}

/// What binds this computer on the branch of the setup, None when it cannot be read.
fn written(setup: &Setup) -> Option<Table> {
    let checkout = Clone { repo: setup.project.repo.clone(), folder: setup.project.root().into(), default: String::new() };
    consent::binding(&checkout, &format!("refs/heads/{BRANCH}")).ok()
}

/// What the default branch has now is what the person said yes to: the merge can hold more than the plan.
pub fn settings(setup: &mut Setup) -> Gate {
    let (computer, repo) = (setup.computer, setup.project.repo.clone());
    let accept = |why: String| {
        let program = computer.installed().display().to_string();
        Stop::yours(why.trim_end_matches(" Look at them and say yes in a terminal: pulsar accept")).run(&[&program, "accept", &repo])
    };
    let kept = consent::kept(computer, &repo).map_err(|fault| accept(fault.to_string()))?;
    let written = written(setup);
    setup.clone = None;
    let clone = setup.clone()?;
    if kept.is_none() {
        let merged = Shown::of(computer, clone)?;
        if written.as_ref() == Some(merged.settings()) {
            return Err(Stop::missing("the merged settings are not marked as accepted here"));
        }
        return Err(accept("the merged settings are not those that this setup wrote, and they decide what runs here".into()));
    }
    consent::check(computer, clone).map_err(|fault| accept(fault.to_string()))?;
    Ok("what runs here is what you accepted".into())
}

pub fn keep_settings(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    let (computer, repo) = (setup.computer, setup.project.repo.clone());
    let written = written(setup);
    let clone = setup.clone()?;
    // What cannot be read is not kept: the gate then says why, and offers the command.
    if consent::kept(computer, &repo).is_ok_and(|kept| kept.is_none())
        && let Ok(merged) = Shown::of(computer, clone)
        && written.as_ref() == Some(merged.settings())
    {
        merged.accept(computer, clone)?;
    }
    Ok(())
}

pub fn timers(setup: &mut Setup) -> Gate {
    if !setup.record.says("ready") {
        return Err(Stop::missing("the setup is not marked as finished"));
    }
    let computer = setup.computer;
    let routines: Vec<_> = routines::of(computer, &setup.project.repo).into_iter().filter(|r| r.constellation().is_some()).collect();
    let have = |name: &str| routines.iter().any(|routine| routine.constellation() == Some(name));
    let mut missing: Vec<String> = setup.project.schedules()?.0.into_iter().map(|(name, _)| name).filter(|name| !have(name)).collect();
    let timed: Vec<_> = routines.iter().filter(|routine| !routine.text("schedule").is_empty()).collect();
    missing.extend(timed.iter().filter(|routine| !computer.timer.has(routine.id())).map(|routine| routine.id().to_string()));
    if !missing.is_empty() {
        return Err(Stop::missing(format!("no timer for {}", missing.join(", "))));
    }
    Ok(format!("{}. By hand only: {}", timed.len(), routines.len() - timed.len()))
}

/// Write what the person said yes to in the file of this computer: when each constellation starts, and longer sessions for
/// slow checks. A limit that is there already stays.
fn set_team(setup: &Setup) -> Result<()> {
    let (computer, repo) = (setup.computer, &setup.project.repo);
    let now = setup.project.schedules()?;
    let first = local::read(computer, repo)?.constellations.is_empty();
    for (name, schedule) in setup.answer("schedules").as_object().into_iter().flatten() {
        if first || now.get(name).map(String::as_str) != schedule.as_str() {
            local::change(computer, repo, &format!("constellations.{name}"), "schedule", Some(schedule))?;
        }
    }
    let file = local::path(computer, repo);
    let here = tables::parse(&base::files::text(&file)?.unwrap_or_default()).map_err(|error| Fault::at(&file, error))?;
    let limits = setup.record.get("limits");
    for (agent, values) in limits.as_object().into_iter().flatten() {
        for (key, value) in values.as_object().into_iter().flatten() {
            if !tables::table(tables::table(&here, "agents"), agent).contains_key(key) {
                local::change(computer, repo, &format!("agents.{agent}"), key, Some(value))?;
            }
        }
    }
    Ok(())
}

pub fn make_timers(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    // A yes is new: later, what the person set since then stays.
    if !setup.record.says("ready") {
        set_team(setup)?;
    }
    // The first timers are made only after this.
    let now = Zoned::now().strftime("%Y-%m-%dT%H:%M:%S").to_string();
    setup.record.save([("ready", Json::Text(now))])?;
    let computer = setup.computer;
    Ok(computer.hushed(|| sync::repository(computer, &setup.project.repo, &setup.project.url))?)
}

pub fn health(setup: &mut Setup) -> Gate {
    let mut wrong = Vec::new();
    doctor::look(setup.computer, setup.project.root(), Some(Path::new(MYSELF)), &mut |line| {
        if let Found::Wrong(why) = line.found {
            wrong.push(format!("FAIL  {}: {why}", line.item));
        }
    })?;
    if !wrong.is_empty() {
        return Err(Stop::missing(format!("`pulsar doctor`:\n{}", wrong.join("\n"))));
    }
    Ok("`pulsar doctor` finds no fault".into())
}
