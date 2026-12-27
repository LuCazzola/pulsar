//! The gates on GitHub.
use std::time::{Duration, Instant};

use ::github::api::Api;
use ::github::app::{self, App as AgentsApp};
use ::github::app_checks;
use ::github::gh::Gh;
use ::github::milestones::{BUCKET, ISSUELESS, is_bucket};
use base::computer::variable;
use base::programs::{FETCH, git_far};
use base::repository::COLLECT;
use base::text::{last_line, mark_of, plain_line};
use base::{Fault, github, tables};
use serde_json::{Value, json};

use super::{Gate, Person, Question, Setup, Step, Stop, files};
use crate::project::{BRANCH, Protection, wanted_labels};
use crate::protection::{App, EVENT, OWNERS, needs_policy, policy};

/// For the merge, and between two looks for it.
const WAIT: f64 = 12.0 * 3600.0;
const LOOK: f64 = 30.0;

fn gh(setup: &Setup) -> Gh {
    Gh::at(setup.project.root())
}

fn all(setup: &Setup, path: &str) -> base::Result<Vec<Value>> {
    let project = &setup.project;
    github::all(project.root(), &format!("repos/{}/{}/{path}", project.owner, project.name))
}

/// The labels of the work states, and `ci`, that are not among those of the repository.
pub(crate) fn missing_labels(there: &[Value], azimuth: bool) -> Vec<&'static str> {
    wanted_labels(azimuth).into_iter().filter(|name| !there.iter().any(|label| label["name"] == *name)).collect()
}

/// The milestone for what no other one holds, among those of the repository.
pub(crate) fn bucket(milestones: Vec<Value>) -> Option<Value> {
    milestones.into_iter().find(|one| one["title"].as_str().is_some_and(is_bucket))
}

pub fn labels(setup: &mut Setup) -> Gate {
    let azimuth = setup.project.has_azimuth();
    let missing = missing_labels(&all(setup, "labels?per_page=100")?, azimuth);
    let count = wanted_labels(azimuth).len();
    if !missing.is_empty() {
        return Err(Stop::missing(format!("labels are missing: {}", missing.join(", "))));
    }
    match bucket(all(setup, "milestones?state=all&per_page=100")?) {
        Some(bucket) if bucket["state"] != "closed" => Ok(format!("{count} labels, and the milestone {BUCKET}")),
        found => Err(Stop::missing(format!("the milestone {BUCKET} is {}", if found.is_some() { "closed" } else { "missing" }))),
    }
}

pub fn make_labels(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    create_labels(&gh(setup), setup.project.has_azimuth())?;
    create_bucket(&gh(setup))?;
    Ok(())
}

/// Make each label that is not there. The setup and `pulsar doctor --repair` both do.
pub(crate) fn create_labels(gh: &Gh, azimuth: bool) -> base::Result<()> {
    let there: Vec<Value> = gh.all("/labels?per_page=100")?;
    for name in missing_labels(&there, azimuth) {
        let color = if name == "ci" { "0e8a16" } else { "5319e7" };
        gh.post("/labels", &json!({"name": name, "color": color, "description": "pulsar"}))?;
    }
    Ok(())
}

/// Make the milestone for what no other one holds, or open it again.
pub(crate) fn create_bucket(gh: &Gh) -> base::Result<()> {
    let all: Vec<Value> = gh.all("/milestones?state=all&per_page=100")?;
    match bucket(all) {
        None => gh.post("/milestones", &json!({"title": BUCKET, "description": ISSUELESS}))?,
        Some(closed) if closed["state"] == "closed" => gh.patch(&format!("/milestones/{}", closed["number"]), &json!({"state": "open"}))?,
        Some(_) => Value::Null,
    };
    Ok(())
}

pub fn identity(setup: &mut Setup) -> Gate {
    let (computer, repo, url) = (setup.computer, setup.project.repo.clone(), setup.project.url.clone());
    if !app::is_here(computer, &repo) {
        return Err(Stop::yours("the agents have no GitHub App yet. `pulsar app` shows the steps: the browser, then your terminal"));
    }
    let checks = app_checks::of(computer, &repo, &url, &Api::here);
    let wrong: Vec<String> = checks
        .iter()
        .filter_map(|check| match &check.end {
            app_checks::End::Passed(_) => None,
            app_checks::End::Wrong(why) | app_checks::End::NotKnown(why) => Some(format!("{}: {why}", check.what)),
        })
        .collect();
    if !wrong.is_empty() {
        return Err(Stop::yours(format!("{}. Then run: pulsar app", wrong.join("; "))));
    }
    let login = AgentsApp::of(computer, &repo)?.login(computer, &repo, &Api::here())?;
    if !setup.installed()? {
        let config = setup.config()?;
        if tables::text(tables::table(&config, "identity"), "github_app") != login.trim_end_matches("[bot]") {
            return Err(Stop::missing("config.toml does not name the app yet. Run: pulsar setup apply"));
        }
    }
    Ok(login)
}

pub fn make_identity(setup: &mut Setup, person: &dyn Person) -> Result<(), Stop> {
    if !app::is_here(setup.computer, &setup.project.repo) {
        person.ask(Question::App { repo: &setup.project.repo })?;
    }
    if app::is_here(setup.computer, &setup.project.repo) && !setup.installed()? {
        files::write_files(setup)?; // config.toml names the app
    }
    Ok(())
}

/// The commit of a branch on GitHub, "" without one.
fn remote_commit(setup: &Setup, branch: &str) -> Result<String, Stop> {
    let said = git_far(setup.project.root(), &["ls-remote", "origin", &format!("refs/heads/{branch}")], FETCH);
    if !said.ok {
        return Err(Stop::from(Fault::new(format!("git could not ask for `{branch}`: {}", last_line(&said.err)))));
    }
    Ok(said.text().split_whitespace().next().unwrap_or("").to_string())
}

/// Whether the branch of the setup is on GitHub as it is here.
fn pushed(setup: &Setup) -> Result<bool, Stop> {
    Ok(remote_commit(setup, BRANCH)? == setup.git(&["rev-parse", &format!("refs/heads/{BRANCH}")]).text())
}

/// The setup's pull request with this state.
fn setup_pull(setup: &Setup, state: &str) -> Result<Option<Value>, Stop> {
    let project = &setup.project;
    let path = format!("pulls?state={state}&head={}:{BRANCH}&base={}", project.owner, github::in_address(&project.default));
    Ok(project.ask(&path)?.as_array().and_then(|all| all.first().cloned()))
}

fn address(pull: &Value) -> String {
    pull["html_url"].as_str().map_or_else(|| format!("#{}", pull["number"]), str::to_string)
}

pub fn pull_request(setup: &mut Setup) -> Gate {
    if setup.installed()? {
        return Ok("merged".into());
    }
    if files::uncommitted(setup) {
        return Err(Stop::missing("pulsar's files are not committed"));
    }
    if !pushed(setup)? {
        return Err(Stop::missing(format!("`{BRANCH}` is not on GitHub as it is here")));
    }
    match setup_pull(setup, "open")? {
        Some(pull) => Ok(address(&pull)),
        None => Err(Stop::missing("no pull request is open")),
    }
}

pub fn open_pull_request(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    const BODY: &str = "Pulsar's files, made by `pulsar setup`.\n\n\
        - The agents start only after you merge this.\n\
        - `.skills/pulsar/config.toml` holds the settings. Change them here before you merge, or later in a pull request.\n\
        - You can merge at once: the checks run after the merge.\n\
        - After the merge, the setup goes on by itself: it protects the branches, runs your checks in a real session and makes \
        the timers. When it does not run any more, run `pulsar setup apply`.";
    if files::uncommitted(setup) {
        files::commit(setup)?;
    }
    if !pushed(setup)? {
        let spec = format!("refs/heads/{BRANCH}:refs/heads/{BRANCH}");
        // The push notes the branch in the checkout, so it writes there as the person.
        let done = files::as_the_person(setup, |setup| git_far(setup.project.root(), &["push", "-q", "origin", &spec], FETCH));
        if !done.ok {
            return Err(Stop::missing(format!("git could not send `{BRANCH}`: {}", last_line(&done.err))));
        }
    }
    if setup_pull(setup, "open")?.is_some() {
        return Ok(());
    }
    if let Some(last) = setup_pull(setup, "closed")?.filter(|last| !tables::says(last.get("merged_at"))) {
        return Err(Stop::yours(format!("you closed the pull request {}. Open it again there to go on", address(&last))));
    }
    let base = &setup.project.default;
    gh(setup).post("/pulls", &json!({"title": "Set up pulsar", "head": BRANCH, "base": base, "body": BODY}))?;
    Ok(())
}

pub fn merged(setup: &mut Setup) -> Gate {
    if setup.installed()? {
        return Ok(format!("on {}", setup.project.default));
    }
    let pull = setup_pull(setup, "open")?.map_or_else(|| format!("the one from {BRANCH}"), |pull| address(&pull));
    Err(Stop::yours(format!("merge the pull request: {pull}. Then run: pulsar setup apply")))
}

fn seconds(name: &str, usual: f64) -> Duration {
    let seconds = variable(name).and_then(|value| value.parse().ok()).unwrap_or(usual);
    Duration::try_from_secs_f64(seconds).unwrap_or_default()
}

/// Wait for the person's merge. It asks GitHub twice a minute, for some hours, then it stops with the next command.
pub fn wait_for_merge(setup: &mut Setup, person: &dyn Person) -> Result<(), Stop> {
    let pull = setup_pull(setup, "open")?;
    let (wait, look) = (seconds("PULSAR_SETUP_WAIT", WAIT), seconds("PULSAR_SETUP_LOOK", LOOK));
    if let Some(pull) = pull.as_ref().filter(|_| !wait.is_zero()) {
        let address = plain_line(&address(pull));
        person.tell(&Step::WaitsForMerge { address: address.clone() });
        person.ask(Question::Page { address: &address })?;
        setup.ask_last(person)?;
    }
    let start = Instant::now();
    while start.elapsed() < wait && person.waits() {
        std::thread::sleep(look.min(wait.saturating_sub(start.elapsed())));
        setup.clone = None; // fetched again
        // A line that is down for a moment ends no wait.
        if setup.installed().unwrap_or(false) {
            return Ok(());
        }
        let now = pull.as_ref().and_then(|pull| setup.project.ask(&format!("pulls/{}", pull["number"])).ok());
        if let Some(now) = now.filter(|now| now["state"] == "closed" && !tables::says(now.get("merged_at"))) {
            return Err(Stop::yours(format!(
                "you closed the pull request {}. Open it again there, then run: pulsar setup apply",
                address(&now)
            )));
        }
    }
    setup.clone = None;
    Ok(())
}

pub fn collection(setup: &mut Setup) -> Gate {
    if remote_commit(setup, COLLECT)?.is_empty() {
        return Err(Stop::missing(format!("the branch `{COLLECT}` is not there yet")));
    }
    Ok(COLLECT.into())
}

pub fn make_collection(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    let computer = setup.computer;
    setup.clone = None;
    Ok(setup.clone()?.follow_default(computer, COLLECT)?)
}

/// The protection of each branch that pulsar holds, with `app` to post the review on the agents' branches.
fn protections(setup: &Setup, app: App) -> Result<Option<Vec<Protection>>, Stop> {
    let second = setup.answer("second_person") == true;
    Ok(setup.project.protections(app, second)?)
}

fn app_id(setup: &Setup) -> Result<App, Stop> {
    Ok(App::Id(AgentsApp::of(setup.computer, &setup.project.repo)?.id(&Api::here())?))
}

pub fn protection(setup: &mut Setup) -> Gate {
    let Some(found) = protections(setup, app_id(setup)?)? else {
        let (computer, repo, url) = (setup.computer, &setup.project.repo, &setup.project.url);
        if app_checks::no_session_writes_code(&app_checks::of(computer, repo, url, &Api::here)) {
            return Ok("pulsar's lock: no session can write code on GitHub, and GitHub has no protection for this repository".into());
        }
        return Err(Stop::yours(
            "GitHub gives no branch protection to a private repository on a free plan. With their own GitHub App the agents cannot \
             write code by themselves, and pulsar holds the branches. Or make the repository public, or use a paid plan",
        ));
    };
    for one in &found {
        if one.now.is_empty() {
            return Err(Stop::missing(format!("{} has no protection", one.branch)));
        }
        if one.now != one.then {
            return Err(Stop::missing(format!("{} is not protected as pulsar needs", one.branch)));
        }
    }
    Ok(found.iter().map(|one| one.branch.as_str()).collect::<Vec<_>>().join(", "))
}

pub fn protect(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    let agreed = setup.record.get("protect").clone();
    // As the plan showed it, before the app had a number.
    let seen = protections(setup, App::Planned)?.unwrap_or_default();
    for one in protections(setup, app_id(setup)?)?.unwrap_or_default() {
        if one.now == one.then {
            continue;
        }
        let planned = seen.iter().find(|other| other.branch == one.branch).map(|other| mark_of(&other.then));
        if planned.is_none() || agreed[one.branch.as_str()].as_str() != planned.as_deref() {
            return Err(Stop::yours(format!(
                "the protection of {} is not what you saw when you said yes. Run `pulsar setup plan` again",
                one.branch
            )));
        }
        let body = serde_json::to_value(&one.then).map_err(|error| Fault::new(error.to_string()))?;
        gh(setup).put(&format!("/branches/{}/protection", github::in_address(&one.branch)), &body)?;
    }
    Ok(())
}

/// Whether GitHub starts the workflow that passes the owner's own pull requests.
fn starts(setup: &mut Setup) -> Result<bool, Stop> {
    let config = setup.merged_config()?;
    if !["", "agents"].contains(&tables::text(tables::table(&config, "review"), "scope")) {
        return Ok(true);
    }
    let project = &setup.project;
    Ok(!needs_policy(&project.ask("")?, |path| project.ask(path))?)
}

pub fn events(setup: &mut Setup) -> Gate {
    if !starts(setup)? {
        return Err(Stop::missing(format!("GitHub blocks {OWNERS} in a public repository, so your own pull requests cannot merge")));
    }
    Ok("GitHub starts what your own pull requests need".into())
}

pub fn allow_events(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    if setup.record.get("events") != Value::Bool(true) {
        return Err(Stop::yours(format!(
            "your yes did not hold the policy that lets GitHub start {OWNERS} on `{EVENT}`. Run `pulsar setup plan` again"
        )));
    }
    gh(setup).post("/actions/policies", &policy())?;
    Ok(())
}
