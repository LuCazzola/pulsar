//! What the agents' app needs, and what it must not have. Nothing changes on GitHub.
use base::{Computer, Fault, Result, routines};
use serde_json::{Value, json};
use ureq::http::Method;

use crate::api::Api;
use crate::app::{App, Role, files_of, permissions};

const WRITE_CODE: &str = "write code";

/// One thing that was looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub what: String,
    pub end: End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// With what was found, or nothing.
    Passed(String),
    /// With the repair.
    Wrong(String),
    /// GitHub gave no answer that says it. This is never a pass.
    NotKnown(String),
}

impl Check {
    pub fn passed(&self) -> bool {
        matches!(self.end, End::Passed(_))
    }
}

/// Every check, in order. A fault ends them where the next ones need its answer. `api` makes a line to GitHub for each token.
pub fn of(computer: &Computer, repo: &str, url: &str, api: &dyn Fn() -> Api) -> Vec<Check> {
    let mut found = Vec::new();
    look(computer, repo, url, api, &mut |what, end| found.push(Check { what: what.into(), end }));
    found
}

/// Whether these checks showed that no session of any role can write code.
pub fn no_session_writes_code(checks: &[Check]) -> bool {
    Role::ALL.iter().all(|role| checks.iter().any(|check| check.passed() && check.what == cannot_write_code(*role)))
}

fn of_session(role: Role) -> String {
    format!("a token for {} sessions", role.name())
}

fn cannot_write_code(role: Role) -> String {
    format!("{} cannot {WRITE_CODE}", of_session(role))
}

fn look(computer: &Computer, repo: &str, url: &str, api: &dyn Fn() -> Api, say: &mut dyn FnMut(&str, End)) {
    let Some((owner, name)) = routines::github_name(url) else {
        return say("the repository is on GitHub", End::Wrong(format!("the agents' app needs that, and this one is at {url}")));
    };
    let (app, proof) = match App::of(computer, repo).and_then(|app| app.proof().map(|proof| (app, proof))) {
        Ok(both) => both,
        Err(fault) => return say("the key signs", End::Wrong(fault.to_string())),
    };
    say("the key signs", End::Passed(files_of(computer, repo)[1].display().to_string()));

    let line = api();
    let about = match line.answer(Method::GET, "/app", &proof, None) {
        Ok((status, about)) if status.is_success() => about,
        Ok((status, _)) if [401, 404].contains(&status.as_u16()) => {
            let repair = "GitHub does not take this key for this app. Make a new key on the app's page, and run `pulsar app --key <file>`";
            return say("the app answers", End::Wrong(repair.into()));
        }
        Ok((status, _)) => return say("the app answers", End::NotKnown(format!("GitHub answered {}", status.as_u16()))),
        Err(fault) => return say("the app answers", End::NotKnown(Fault::from(fault).to_string())),
    };
    let Some(slug) = about["slug"].as_str().filter(|slug| !slug.is_empty()) else {
        return say("the app answers", End::NotKnown("GitHub did not say its name".into()));
    };
    let slug = base::text::plain_line(slug);
    say("the app", End::Passed(format!("{slug}, id {}, acting as {slug}[bot]", about["id"])));
    say("the app cannot change workflow files or settings", not_too_much(&about["permissions"]));

    let on = format!("installed on {owner}/{name}");
    let there = match line.answer(Method::GET, &format!("/repos/{owner}/{name}/installation"), &proof, None) {
        Ok((status, there)) if status.is_success() => there,
        Ok((status, _)) if status.as_u16() == 404 => {
            let repair =
                "not yet. On the app's page on GitHub press \"Install App\", then \"Install\", choose \"Only select repositories\" and";
            return say(&on, End::Wrong(format!("{repair} {owner}/{name}. Then run `pulsar app` again")));
        }
        Ok((status, _)) => return say(&on, End::NotKnown(format!("GitHub answered {}", status.as_u16()))),
        Err(fault) => return say(&on, End::NotKnown(Fault::from(fault).to_string())),
    };
    let chosen = match there["repository_selection"].as_str() {
        Some("selected") => End::Passed(String::new()),
        Some("all") => End::Wrong(format!(
            "the app is on all repositories of the account, so its key opens each of them. On the app's page press \"Configure\", then \
             \"Only select repositories\" and {owner}/{name}"
        )),
        _ => End::NotKnown("GitHub did not say on which repositories the app is".into()),
    };
    say(&format!("{on} alone or with others that you chose"), chosen);

    // When GitHub names none, the tokens show it below.
    let missing = missing(&there["permissions"]);
    if !missing.is_empty() {
        let repair = "Give it these in its settings, then accept them where it is installed";
        return say("the app has the permissions that it needs", End::Wrong(format!("it needs {}. {repair}", missing.join(", "))));
    }
    for role in Role::ALL {
        let who = of_session(role);
        match app.token(api(), url, role) {
            Ok(token) => probes(&who, false, &|path, body| token.may_post(path, body), &owner, &name, say),
            Err(fault) => say(&who, End::NotKnown(fault.to_string())),
        }
    }
    let who = "the runner's own token";
    match app.runner_token(api(), url) {
        Ok(token) => probes(who, true, &|path, body| token.may_post(path, body), &owner, &name, say),
        Err(fault) => say(who, End::NotKnown(fault.to_string())),
    }
}

/// Each of these would let who has the key change what checks the agents' work.
fn not_too_much(given: &Value) -> End {
    let Some(given) = given.as_object() else { return End::NotKnown("GitHub did not say what the app may do".into()) };
    let extra: Vec<&str> = ["administration", "workflows"].into_iter().filter(|name| given.contains_key(*name)).collect();
    if extra.is_empty() {
        End::Passed(String::new())
    } else {
        End::Wrong(format!("it has {}: take them away in the app's settings", extra.join(", ")))
    }
}

/// The permissions that are less in `given` than the app needs. Empty when `given` is no list of permissions.
fn missing(given: &Value) -> Vec<String> {
    let Some(given) = given.as_object() else { return vec![] };
    let less = |(name, right): (&String, &Value)| {
        let enough = given.get(name).is_some_and(|has| has == "write" || has == right);
        (!enough).then(|| format!("{}: {}", name.replace('_', " "), if right == "write" { "Read and write" } else { "Read-only" }))
    };
    permissions().as_object().into_iter().flatten().filter_map(less).collect()
}

/// Whether a token writes code, and whether it posts the status that lets a pull request merge.
fn probes(
    who: &str,
    wanted: bool,
    may_post: &dyn Fn(&str, &Value) -> Result<bool>,
    owner: &str,
    name: &str,
    say: &mut dyn FnMut(&str, End),
) {
    let nothing = "0".repeat(40);
    let code = json!({"ref": "refs/heads/agents/pulsar/probe/none", "sha": nothing});
    let status = json!({"state": "success", "context": "pulsar/probe"});
    for (path, body, act, needs) in [
        ("git/refs".to_string(), code, WRITE_CODE, "Contents"),
        (format!("statuses/{nothing}"), status, "post a commit status", "Commit statuses"),
    ] {
        let end = match may_post(&format!("/repos/{owner}/{name}/{path}"), &body) {
            Err(fault) => End::NotKnown(fault.to_string()),
            Ok(may) if may == wanted => End::Passed(String::new()),
            Ok(false) => End::Wrong(format!("the app needs {needs}: Read and write")),
            Ok(true) => End::Wrong("GitHub let it: report this as a fault of pulsar".into()),
        };
        say(&format!("{who} {} {act}", if wanted { "may" } else { "cannot" }), end);
    }
}
