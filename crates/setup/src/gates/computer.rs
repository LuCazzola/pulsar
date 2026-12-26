//! The gates of this computer.
use std::path::{Path, PathBuf};

use base::ordered::Ordered;
use base::programs::{ASK, command, end_of, find};
use base::version::Version;
use base::{claude_code, github, install as installs};
use serde_json::Value;
use session::Environment;
use session::agent::{self, CodingAgent};

use super::{Gate, Person, Setup, Stop};
use crate::facts;
use crate::protection::Found;

/// The program that runs, also after its file was replaced.
const MYSELF: &str = "/proc/self/exe";
/// What Ubuntu needs, so that bubblewrap alone may make a sandbox.
const APPARMOR: &str = "sudo tee /etc/apparmor.d/bwrap > /dev/null <<'END'
abi <abi/4.0>,
include <tunables/global>

profile bwrap /usr/bin/bwrap flags=(unconfined) {
  userns,
  include if exists <local/bwrap>
}
END
sudo systemctl reload apparmor";

/// The coding agent that a new setup uses. `pulsar set <constellation>.<agent>.harness` changes it later.
fn coding_agent() -> Result<Box<dyn CodingAgent>, Stop> {
    Ok(agent::named("")?)
}

fn here(program: &str) -> bool {
    find(program, &std::env::var_os("PATH").unwrap_or_default()).is_some()
}

/// The programs that a setup needs, with the package of each.
fn needed(agent: &dyn CodingAgent) -> Vec<(&'static str, &'static str)> {
    [("git", "git"), ("gh", "gh")].into_iter().chain(agent.sandbox_tools().iter().copied()).collect()
}

/// Why a setup cannot go on for a program that is not here, with the command that brings it.
pub fn lacks_packages() -> Option<Stop> {
    let agent = coding_agent().ok()?;
    let missing: Vec<&str> = needed(agent.as_ref()).iter().filter(|(tool, _)| !here(tool)).map(|(_, package)| *package).collect();
    if missing.is_empty() {
        return None;
    }
    let stop = Stop::yours(format!("this computer lacks {}", missing.join(", ")));
    let apt = [&["sudo", "apt", "install", "-y"][..], &missing].concat();
    Some(if here("apt") { stop.run(&apt) } else { stop })
}

pub fn lacks_login() -> Option<Stop> {
    const LOGIN: [&str; 10] = ["gh", "auth", "login", "-h", "github.com", "-p", "https", "-w", "-s", "workflow"];
    let status = here("gh").then(|| end_of(command("gh", &["auth", "status", "-h", "github.com"], None), Some(ASK)))?;
    (!status.ok).then(|| Stop::yours("this computer has no login for GitHub").run(&LOGIN))
}

pub fn tools(setup: &mut Setup) -> Gate {
    let agent = coding_agent()?;
    if let Some(stop) = lacks_packages() {
        return Err(stop);
    }
    let tools = needed(agent.as_ref());
    if !here(agent.program()) {
        return Err(Stop::yours(format!("{} is not installed", agent.name())).run(agent.install_command()));
    }
    if !setup.installed()? {
        let computer = setup.computer;
        let answers = setup.record.get("answers");
        let text = |value: &Value| value.as_str().map(str::to_string);
        let checks = answers["checks"].as_object().into_iter().flatten();
        let checks = Ordered(checks.filter_map(|(name, value)| Some((name.clone(), text(value)?))).collect());
        let denied: Vec<String> = answers["sandbox"]["deny_read"].as_array().into_iter().flatten().filter_map(text).collect();
        let hidden = facts::hidden_tools(computer, &checks, &denied);
        if !hidden.is_empty() {
            let full: Vec<String> = hidden.iter().map(|tool| computer.full(tool).display().to_string()).collect();
            let full: Vec<&str> = full.iter().map(String::as_str).collect();
            let copy = [&["sudo", "install", "-m", "755"][..], &full, &["/usr/local/bin/"]].concat();
            return Err(Stop::yours(format!("the sandbox hides {}, which a check needs", hidden.join(", "))).run(&copy));
        }
    }
    let names = std::iter::once(agent.program()).chain(tools.iter().map(|(tool, _)| *tool));
    Ok(names.collect::<Vec<_>>().join(", "))
}

pub fn github(setup: &mut Setup) -> Gate {
    if let Some(stop) = lacks_login() {
        return Err(stop);
    }
    let project = &setup.project;
    let (owner, name) = (&project.owner, &project.name);
    let about = project.ask("").map_err(|fault| Stop::yours(format!("{}. Run: gh auth login", fault.first_line())))?;
    if about["permissions"]["admin"] != true {
        return Err(Stop::yours(format!(
            "your GitHub login is no administrator of {owner}/{name}, so it cannot protect a branch. Log in as one: gh auth login"
        )));
    }
    if crate::doctor::pushes_workflows() == Some(false) {
        let refresh = ["gh", "auth", "refresh", "-h", "github.com", "-s", "workflow"];
        return Err(Stop::yours("your GitHub login cannot push a workflow file").run(&refresh));
    }
    crate::doctor::pushes_as_the_app(&format!("https://github.com/{owner}/{name}.git")).map_err(|fault| Stop::yours(fault.to_string()))?;
    let branch = &project.default;
    Found::of(branch, project.ask(&format!("branches/{}/protection", github::in_address(branch))))?;
    Ok(format!("administrator of {owner}/{name}"))
}

pub fn sandbox(_: &mut Setup) -> Gate {
    let Some(problem) = coding_agent()?.sandbox_problem(&Environment::here()) else { return Ok("bubblewrap makes one".into()) };
    let why = format!("bubblewrap cannot make a sandbox: {problem}");
    if !Path::new("/etc/apparmor.d").is_dir() {
        return Err(Stop::yours(why));
    }
    Err(Stop::yours(format!("{why}. This allows it, for bubblewrap alone")).run(&["bash", "-c", APPARMOR]))
}

pub fn runner(setup: &mut Setup) -> Gate {
    let installed = setup.computer.installed();
    if !installed.is_file() {
        return Err(Stop::missing("the runner is not installed"));
    }
    installs::is_the_plugins(setup.computer, Path::new(MYSELF)).map_err(|fault| Stop::missing(fault.to_string()))?;
    Ok(format!("{}, {}", Version::mine(), installed.display()))
}

pub fn install(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    let installed = setup.computer.installed();
    match installs::installed_version(setup.computer) {
        Some(have) if have > Version::mine() => Err(Stop::yours(format!(
            "the runner on this computer is {have}, newer than this plugin ({}). Update the plugin",
            Version::mine()
        ))),
        Some(have) if have == Version::mine() => Err(Stop::yours(format!(
            "{} has the plugin's version and other content: somebody changed it. To replace it, run `pulsar install` from the \
             plugin in a terminal",
            installed.display()
        ))),
        // A person or another program put this file there, so it is not the setup's to replace.
        None if installed.exists() => Err(Stop::yours(format!(
            "{} is no version of an install: `pulsar install` did not put it there. To replace it, run `pulsar install` from the \
             plugin in a terminal",
            installed.display()
        ))),
        _ => Ok(setup.computer.hushed(|| installs::install(setup.computer))?),
    }
}

/// The folder of the account that the person said yes to.
fn wanted(setup: &Setup) -> PathBuf {
    setup.computer.full(setup.record.get("answers")["account"].as_str().unwrap_or(""))
}

pub fn account(setup: &mut Setup) -> Gate {
    let (computer, repo) = (setup.computer, setup.project.repo.clone());
    let agent = coding_agent()?;
    let want = wanted(setup);
    // Later the person may move it with `pulsar account`.
    if !setup.record.says("ready") {
        let chosen = claude_code::chosen_account(computer, &repo)?;
        if !chosen.is_some_and(|folder| claude_code::same(&folder, &want)) {
            return Err(Stop::missing(format!("the sessions do not use {} yet", want.display())));
        }
    }
    let folder = agent.account(computer, &repo)?;
    if !agent.logged_in(&folder) {
        let login = agent.login_command(computer, &folder);
        let login: Vec<&str> = login.iter().map(String::as_str).collect();
        return Err(Stop::yours(format!("no login in {}", folder.display())).run(&login));
    }
    let state = agent.state(computer, &Environment::here(), &folder);
    if !state.ready() {
        return Err(Stop::yours(state.reason()));
    }
    Ok(folder.display().to_string())
}

pub fn set_account(setup: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    if !setup.record.says("ready") {
        coding_agent()?.set_account(setup.computer, &setup.project.repo, &wanted(setup))?;
    }
    Ok(())
}

pub fn linger(setup: &mut Setup) -> Gate {
    match setup.computer.timer.state().missing {
        Some(missing) => Err(Stop::yours(format!("{}. {}", missing.why, missing.fix))),
        None => Ok("the timers run while you are logged out".into()),
    }
}

pub fn outlive_login(_: &mut Setup, _: &dyn Person) -> Result<(), Stop> {
    // The check says what is still missing after it.
    end_of(command("loginctl", &["enable-linger"], None), Some(ASK));
    Ok(())
}
