//! What is on this computer: the installed program, the programs that it starts, the accounts, the timers and the places for jobs.
use std::collections::BTreeSet;
use std::path::Path;

use base::programs::{ASK, command, end_of, find, git, must};
use base::text::plain_line;
use base::{Computer, Fault, Result, claude_code, install, routines};
use github::login::act_as_the_app;
use session::Environment;
use session::agent::{self, CodingAgent, Fit};

use super::{Found, Install, Report};

pub fn look(install: &Install, plugin: Option<&Path>, report: &mut Report) {
    let (computer, repo) = (install.computer, install.repo);
    match install::whole(computer) {
        Ok(program) => report.good("runner installed", program.display().to_string()),
        Err(fault) => report.wrong("runner installed", fault.to_string()),
    }
    if let Some(plugin) = plugin.filter(|_| computer.installed().exists()) {
        report.done("runner is the plugin's", install::is_the_plugins(computer, plugin));
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for program in ["git", "gh"] {
        let there = find(program, &path).is_some();
        report.check(format!("`{program}` on the PATH"), there, format!("install `{program}`, or put its folder on the PATH"));
    }
    coding_agents(computer, repo, report);
    match install::in_terminal(computer) {
        Some(link) => report.good("`pulsar` in a terminal", link.display().to_string()),
        None => report.note("`pulsar` in a terminal", format!("not linked: in a terminal, run {}", computer.installed().display())),
    }
    if let Some(may) = pushes_workflows() {
        let repair = "GitHub refuses a push of .github/workflows/ without the scope `workflow`: run `gh auth refresh -h github.com -s \
                      workflow` in a terminal";
        report.check("the gh login can push a workflow file", may, repair);
    }
    let (places, bad) = jobs::place::every(computer);
    for (name, fault) in bad {
        report.wrong(format!("the place {}", plain_line(&name)), fault.to_string());
    }
    for place in &places {
        let name = place.name();
        let unallowed = place.unallowed().map(|project| (project.to_string(), format!("{project} has no share of it")));
        let lacks = place.lacks().join("`, `");
        let lacking = (!lacks.is_empty()).then(|| ("<owner/name>".to_string(), format!("it has no limit `{lacks}`, so it takes no job")));
        for (project, what) in lacking.into_iter().chain(unallowed) {
            report.note(format!("the place {name}"), format!("{what}: run `pulsar place allow {name} {project}`"));
        }
    }
    let timer = computer.timer.state();
    report.check("timers outlive the login", timer.ready(), timer.reason());
}

/// Each coding agent that the repository's agents use, else the usual one.
fn coding_agents(computer: &Computer, repo: &str, report: &mut Report) {
    let agents = routines::of(computer, repo).into_iter().filter(|routine| routine.agent().is_some());
    let mut used: BTreeSet<String> = agents.map(|routine| routine.text("harness").to_string()).collect();
    if used.is_empty() {
        used.insert(String::new());
    }
    let mut seen = BTreeSet::new();
    for id in used {
        match agent::named(&id) {
            Err(fault) => report.wrong(format!("the coding agent {}", plain_line(&id)), fault.to_string()),
            Ok(agent) if seen.insert(agent.id()) => {
                let found = account(computer, repo, agent.as_ref()).unwrap_or_else(|fault| Found::person(fault.to_string()));
                report.say(format!("{} is ready", agent.name()), found);
                report.done(format!("{} holds every rule that pulsar needs", agent.name()), Fit::of(agent.as_ref()).map(drop));
            }
            Ok(_) => {} // "" and its id are one
        }
    }
    if let Ok(Some(other)) = claude_code::account_mismatch(computer, repo) {
        report.note("this session's Claude account", other);
    }
}

/// Whether the coding agent can start a session with the account of the repository's agents.
fn account(computer: &Computer, repo: &str, agent: &dyn CodingAgent) -> Result<Found> {
    let account = agent.account(computer, repo)?;
    let state = agent.state(computer, &Environment::here(), &account);
    Ok(if state.ready() {
        Found::Good(format!("its account is {}; `pulsar account <folder>` changes it", account.display()))
    } else {
        Found::person(state.reason())
    })
}

/// Whether the person's `gh` login may push a workflow file. None when `gh` lists no scopes, as for a fine-grained token.
pub(crate) fn pushes_workflows() -> Option<bool> {
    let said = end_of(command("gh", &["auth", "status", "-h", "github.com"], None), Some(ASK));
    let text = format!("{}\n{}", said.text(), said.err);
    let scopes = text.lines().find_map(|line| line.split_once("Token scopes:"))?.1;
    Some(scopes.split(',').any(|scope| scope.trim().trim_matches('\'') == "workflow"))
}

/// A fault when the person's git settings send a push of the agents elsewhere. It reaches nobody.
pub fn pushes_as_the_app(url: &str) -> Result<()> {
    let folder = tempfile::tempdir().map_err(|error| Fault::new(format!("no temporary folder could be made: {error}")))?;
    must(git(folder.path(), &["init", "-q"]), "git init")?;
    must(git(folder.path(), &["remote", "add", "origin", url]), "git remote add")?;
    act_as_the_app(folder.path(), url)
}
