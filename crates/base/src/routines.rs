//! The routines on this computer: a named, scheduled prompt for one repository. Their files, their timers, the name of a
//! repository here, and the agents of a constellation.
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::lines::Line;
use crate::programs::{self, ASK, end_of};
use crate::text::{last_line, pattern, slug};
use crate::{Computer, Fault, Result, Table, claude_code, fail, files, local, tables};

/// An agent or a constellation as its file has it. Keys that this version does not know stay.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Routine(pub Table);

impl Routine {
    pub fn text(&self, key: &str) -> &str {
        tables::text(&self.0, key)
    }

    pub fn id(&self) -> &str {
        self.text("id")
    }

    pub fn repo(&self) -> &str {
        self.text("repo")
    }

    /// Its name, when it is a constellation.
    pub fn constellation(&self) -> Option<&str> {
        Some(self.text("constellation")).filter(|name| !name.is_empty())
    }

    /// Its name, when it is an agent.
    pub fn agent(&self) -> Option<&str> {
        self.0.get("agent").and_then(Value::as_str)
    }

    /// The letter of a copy that runs beside its original.
    pub fn copy(&self) -> Option<&str> {
        Some(self.text("copy")).filter(|letter| !letter.is_empty())
    }

    /// The name by which the team's files and this computer's settings know it: a copy's is that of its original.
    pub fn original(&self) -> &str {
        let of = Some(self.text("of")).filter(|name| !name.is_empty());
        of.or_else(|| self.agent().or(self.constellation())).unwrap_or_else(|| self.id())
    }

    pub fn enabled(&self) -> bool {
        self.0.get("enabled").and_then(Value::as_bool).unwrap_or(true)
    }

    pub fn names(&self, key: &str) -> Vec<String> {
        tables::get(&self.0, key)
    }

    pub fn lines(&self) -> Vec<Line> {
        tables::get(&self.0, "lines")
    }

    /// The values of the team, where this computer has others.
    pub fn local(&self) -> &Table {
        tables::table(&self.0, "local")
    }

    /// Whether each key has the form that the program reads.
    fn well_formed(&self) -> bool {
        self.0.iter().all(|(key, value)| match key.as_str() {
            "id" | "repo" | "url" => value.as_str().is_some_and(|text| !text.is_empty()),
            "agent" | "can" | "method" | "schedule" | "model" | "effort" | "harness" | "about" | "constellation" | "description"
            | "target" | "finish_line" | "task_size" | "security" => value.is_string(),
            "max_minutes" | "max_tasks" | "max_tries" | "max_rounds" | "runs" => value.is_i64(),
            "enabled" => value.is_boolean(),
            "agents" | "loop" | "prefer" | "first" => value.as_array().is_some_and(|all| all.iter().all(Value::is_string)),
            "lines" => serde_json::from_value::<Vec<Line>>(value.clone()).is_ok(),
            "local" => value.is_object(),
            _ => true,
        }) && ["id", "repo", "url"].iter().all(|key| self.0.contains_key(*key))
            && self.agent().is_some() != self.constellation().is_some()
    }
}

/// (owner, name) of an address on GitHub.
pub fn github_name(url: &str) -> Option<(String, String)> {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| pattern(r"github\.com[:/]+([^/]+)/([^/]+?)(?:\.git)?/*$"));
    ADDRESS.captures(url).map(|found| (found[1].to_string(), found[2].to_string()))
}

/// `owner/name` of an address on GitHub, "" for another host.
pub fn full_name(url: &str) -> String {
    github_name(url).map_or_else(String::new, |(owner, name)| format!("{owner}/{name}"))
}

// The name of a repository here: its folder, its timers and its key files are under it. It is the repository's own name. A
// second one with that name and another owner is `<owner>-<name>`.
fn name_file(computer: &Computer, repo: &str) -> PathBuf {
    computer.state.join("names").join(repo)
}

/// The GitHub repository that has the name `repo` here, as `owner/name`, or "" when it is free.
pub fn owner_of(computer: &Computer, repo: &str) -> Result<String> {
    if let Some(noted) = files::text(&name_file(computer, repo))? {
        return Ok(noted.trim().to_string());
    }
    Ok(of(computer, repo).iter().map(|routine| full_name(routine.text("url"))).find(|name| !name.is_empty()).unwrap_or_default())
}

/// Note that `repo` is the name of this repository here.
pub fn take_name(computer: &Computer, repo: &str, url: &str) -> Result<()> {
    let (full, file) = (full_name(url), name_file(computer, repo));
    if !full.is_empty() && (!file.is_file() || !owner_of(computer, repo)?.eq_ignore_ascii_case(&full)) {
        files::write_whole(&file, &format!("{full}\n"))?;
    }
    Ok(())
}

/// Where GitHub has a repository now: it follows a new name or a new owner. "" when it is gone.
fn moved_to(old: &str) -> Result<String> {
    let said = end_of(crate::github::gh(None, &[&format!("repos/{old}")]), Some(ASK));
    if said.ok {
        let answer: Value = serde_json::from_slice(&said.out).unwrap_or_default();
        return Ok(answer["full_name"].as_str().unwrap_or("").to_string());
    }
    if said.err.contains("HTTP 404") {
        return Ok(String::new());
    }
    fail(format!("it is not known whether this is {old} under a new name: {}", last_line(&said.err)))
}

/// The name here of the repository at this address.
pub fn short_name(computer: &Computer, url: &str) -> Result<String> {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let short = slug(last.strip_suffix(".git").unwrap_or(last));
    let Some((owner, name)) = github_name(url) else { return Ok(short) };
    let (full, long) = (format!("{owner}/{name}"), slug(&format!("{owner}-{name}")));
    let second = owner_of(computer, &long)?;
    if second.eq_ignore_ascii_case(&full) {
        return Ok(long);
    }
    let first = owner_of(computer, &short)?;
    if first.is_empty() || first.eq_ignore_ascii_case(&full) {
        return Ok(short);
    }
    if moved_to(&first)?.eq_ignore_ascii_case(&full) {
        take_name(computer, &short, url)?; // the same repository: it was renamed or given to another owner
        return Ok(short);
    }
    if !second.is_empty() {
        return fail(format!("{owner}/{name} finds no name here: {first} is `{short}`, and {second} is `{long}`"));
    }
    Ok(long)
}

/// The address of the repository in a folder.
pub fn address_in(folder: &Path) -> Option<String> {
    Some(programs::git(folder, &["remote", "get-url", "origin"]).text()).filter(|url| !url.is_empty())
}

/// The address of a repository that this computer knows by this name: that of the present folder, else that of its routines.
pub fn address_of(computer: &Computer, repo: &str) -> Result<String> {
    if let Some(here) = address_in(Path::new("."))
        && short_name(computer, &here)? == repo
    {
        return Ok(here);
    }
    let known = of(computer, repo).first().map(|routine| routine.text("url").to_string());
    // A setup whose checks failed has no routine yet, and the page shows why.
    let known = known.or_else(|| {
        let note = crate::files::note(&computer.state.join("setup").join(format!("{repo}.json")));
        note.get("url").and_then(serde_json::Value::as_str).map(str::to_string)
    });
    known.ok_or_else(|| Fault::new(format!("this computer does not know '{repo}': run this in the folder of the repository")))
}

/// The repository that a command is for: the one that is named, else that of the present folder.
pub fn named_or_here(computer: &Computer, named: &str) -> Result<String> {
    if !named.is_empty() {
        return Ok(named.to_string());
    }
    let url = address_in(Path::new(".")).ok_or_else(|| Fault::new("not inside a git repository with an origin; name the repository"))?;
    short_name(computer, &url)
}

pub fn path_of(computer: &Computer, id: &str) -> PathBuf {
    computer.state.join("routines").join(format!("{id}.json"))
}

fn read(path: &Path) -> Option<Routine> {
    files::object(path).ok().flatten().map(Routine).filter(Routine::well_formed)
}

/// The routine with this id.
pub fn load(computer: &Computer, id: &str) -> Result<Routine> {
    let path = path_of(computer, id);
    if id.contains('/') || !path.exists() {
        return fail(format!("no routine named '{id}' (see `pulsar list`)"));
    }
    read(&path).ok_or_else(|| Fault::new(format!("{} is damaged: `pulsar sync` in the repository writes it again", path.display())))
}

/// All routines here. One damaged file holds up nothing but itself: it is named, and the next sync writes it again.
pub fn all(computer: &Computer) -> Vec<Routine> {
    let (found, damaged) = all_and_damaged(computer);
    for path in damaged {
        computer.warn(format!("pulsar: {} is damaged and was left out: `pulsar sync` in its repository writes it again", path.display()));
    }
    found
}

/// The same with the files that are no routine, for whoever shows them instead of a warning.
pub fn all_and_damaged(computer: &Computer) -> (Vec<Routine>, Vec<PathBuf>) {
    let (mut found, mut damaged) = (Vec::new(), Vec::new());
    for path in files::with_ending(&computer.state.join("routines"), "json") {
        match read(&path) {
            Some(routine) => found.push(routine),
            None => damaged.push(path),
        }
    }
    (found, damaged)
}

/// Those of one repository.
pub fn of(computer: &Computer, repo: &str) -> Vec<Routine> {
    all(computer).into_iter().filter(|routine| routine.repo() == repo).collect()
}

/// The one planner of a repository, which hears what the person asked: the agent `planner`, else the first that may plan.
pub fn planner_of(computer: &Computer, repo: &str) -> Option<Routine> {
    let mut plans = of(computer, repo);
    plans.retain(|routine| routine.agent().is_some() && routine.text("can") == "plan" && routine.copy().is_none());
    let named = plans.iter().position(|routine| routine.agent() == Some("planner"));
    plans.into_iter().nth(named.unwrap_or(0))
}

/// The same by their ids. A fault when there are none.
pub fn by_id(computer: &Computer, repo: &str) -> Result<BTreeMap<String, Routine>> {
    let found: BTreeMap<String, Routine> = of(computer, repo).into_iter().map(|routine| (routine.id().to_string(), routine)).collect();
    if found.is_empty() { fail(format!("no routines for '{repo}'")) } else { Ok(found) }
}

/// The PATH that a timer gets: the folder of the program, then the present PATH without the folders that belong to one
/// session or one version of a program. An update or a cleanup removes those. A folder that is not named from the top would
/// be one of the working copy of a session, and one that every user can write holds anybody's programs: neither is kept.
pub fn unit_path(computer: &Computer) -> String {
    let real = |path: PathBuf| path.canonicalize().unwrap_or(path);
    let run = std::env::var_os("XDG_RUNTIME_DIR").filter(|folder| !folder.is_empty()).map(PathBuf::from);
    let temporary: Vec<PathBuf> =
        [Some(std::env::temp_dir()), Some("/tmp".into()), Some("/var/tmp".into()), run].into_iter().flatten().map(real).collect();
    let mut kept = vec![computer.state.join("bin")];
    for entry in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|entry| entry.is_absolute()) {
        let folder = real(entry.clone());
        let open = fs::metadata(&folder).map_or(true, |about| !about.is_dir() || about.permissions().mode() & 0o002 != 0);
        let goes = temporary.iter().any(|at| folder.starts_with(at)) || claude_code::own_folder(computer, &folder);
        if !open && !goes && !kept.contains(&folder) && !kept.contains(&entry) {
            kept.push(entry);
        }
    }
    kept.iter().map(|folder| folder.display().to_string()).collect::<Vec<_>>().join(":")
}

/// Write the file of a routine and what starts it, then start its timer again.
pub fn save(computer: &Computer, routine: &Routine) -> Result<()> {
    let id = routine.id();
    let text = serde_json::to_string_pretty(&routine.0).map_err(|error| Fault::new(error.to_string()))?;
    files::write_whole(&path_of(computer, id), &format!("{text}\n"))?;
    let mut env = vec![("PATH".to_string(), unit_path(computer))];
    env.extend(claude_code::account_env(computer, &claude_code::account(computer, routine.repo())?));
    computer.timer.install(id, &computer.installed(), &["run", id], &env, routine.text("schedule"), routine.enabled())
}

/// Start the installed program with these words, so that it outlives this process.
pub fn start_apart(computer: &Computer, name: &str, words: &[&str]) -> Result<()> {
    let program = computer.installed();
    let program = program.to_str().ok_or_else(|| Fault::at(&program, "has a name that is no text"))?;
    computer.timer.start_detached(name, program, words, &[("PATH".into(), unit_path(computer))])
}

/// Where the file of a routine that is gone stays. One made by hand is nowhere else.
pub fn removed_path(computer: &Computer, id: &str) -> PathBuf {
    path_of(computer, id).with_extension("removed")
}

pub fn delete(computer: &Computer, id: &str) -> Result<()> {
    computer.timer.remove(id)?;
    let path = path_of(computer, id);
    if path.exists() {
        fs::rename(&path, removed_path(computer, id)).map_err(|error| Fault::at(&path, error))?;
    }
    Ok(())
}

/// The name of an agent in `builder:lion`, which also picks its method.
pub fn agent_in(member: &str) -> &str {
    member.split(':').next().unwrap_or(member)
}

/// The agents of a constellation, in order.
pub fn members(computer: &Computer, routine: &Routine) -> Result<Vec<Routine>> {
    let step = |member: String| {
        let mut step = load(computer, &format!("{}-{}", routine.repo(), slug(agent_in(&member))))?;
        if let Some((_, method)) = member.split_once(':').filter(|(_, method)| !method.is_empty()) {
            step.0.insert("method".into(), method.into());
            step.0.insert("named_method".into(), true.into());
        }
        step.0.insert("target".into(), routine.text("target").into());
        Ok(step)
    };
    routine.names("agents").into_iter().map(step).collect()
}

/// An agent as this constellation runs it now. The settings are read at each session, so a change holds from the next one on.
/// The more exact place wins: the agent in this constellation, then the agent, then the repository. An agent of a copy takes
/// those of its original, whatever name `constellation` has.
pub fn in_constellation(computer: &Computer, step: &Routine, constellation: &str) -> Routine {
    let given = match local::read(computer, step.repo()) {
        Ok(given) => given,
        Err(fault) => {
            computer.tell(format!("note: pulsar: {fault}; the settings of the last sync stay"));
            return step.clone();
        }
    };
    let name = slug(if step.agent().is_some() { step.original() } else { "" });
    let mut now = step.0.clone();
    now.extend(step.local().clone());
    if step.0.contains_key("named_method") {
        now.insert("method".into(), step.text("method").into()); // the method that the constellation's file names is the team's too
    }
    now.extend(given.agents.get(&name).cloned().unwrap_or_default());
    let constellation = if step.copy().is_some() { step.text("squad").to_string() } else { slug(constellation) };
    let here = given.constellations.get(&constellation).and_then(|table| table.agents.get(&name));
    now.extend(here.cloned().unwrap_or_default());
    // How strict the work is belongs to the constellation, so each of its agents gets it.
    let its = |one: &Routine| one.constellation().is_some_and(|its| slug(its) == slug(&constellation));
    if let Some(whole) = of(computer, step.repo()).into_iter().find(its) {
        now.extend(local::STRICT.iter().filter_map(|(key, _)| Some((key.to_string(), whole.0.get(*key)?.clone()))));
    }
    Routine(now)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::systemd::Systemd;

    #[test]
    fn the_planner_is_the_agent_of_that_name_else_the_first_that_may_plan() {
        let folder = tempfile::tempdir().expect("a folder");
        let at = folder.path();
        let here = Computer::at(at, at.join("state"), at.join("config"), Systemd { units: at.join("units"), live: false }, vec![]);
        let add = |agent: &str, can: &str| {
            let about = json!({"id": format!("demo-{agent}"), "repo": "demo", "url": "u", "agent": agent, "can": can});
            files::write_whole(&path_of(&here, &format!("demo-{agent}")), &about.to_string()).expect("a routine");
        };
        let found = || planner_of(&here, "demo").map(|routine| routine.id().to_string());
        add("abe", "code");
        assert_eq!(found(), None);
        add("zoe", "plan");
        add("max", "plan");
        assert_eq!(found().as_deref(), Some("demo-max"));
        add("planner", "plan");
        assert_eq!(found().as_deref(), Some("demo-planner"));
        assert!(planner_of(&here, "other").is_none());
    }
}
