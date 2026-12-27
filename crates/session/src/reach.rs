//! What a session may reach: the one place that turns the settings of a repository into a [`Policy`].
//!
//! With the policy it writes what the guards of the session read, beside the working copy, where the session cannot write. So
//! no session has a policy without its guards, and a check has the same sandbox as a run.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base::lines::{Line, labels};
use base::local;
use base::places::{caches_here, hidden, in_a_cache, problems};
use base::routines::{self, agent_in, full_name};
use base::text::{pattern, slug};
use base::{Computer, Fault, Result, Routine, Table, fail, files, tables};
use serde_json::{Value, json};

use crate::WorkingCopy;
use crate::agent::{self, CodingAgent, Guard, Kind, Policy};
use crate::scratch::Scratch;

/// Beside the working copy: what the guards know of the session, and what its file tools may read.
pub const NOTE: &str = "session.json";
const READS: &str = "reads.json";
/// Also there: the login of the session on GitHub, the answers of the runner, the texts, and the package caches.
pub const LOGIN: &str = "gh";
pub const ANSWERS: &str = "answers";
const TEXTS: &str = "texts";
pub const CACHE: &str = "cache";
/// The room on the disk, in GB, without a setting.
const FREE_GB: f64 = 5.0;
/// The most bytes of an `azimuth.toml`.
const AZIMUTH: u64 = 1_000_000;

/// One session, and what decides over it.
pub struct Reach<'a> {
    pub agent: &'a dyn CodingAgent,
    /// `config.toml`, as this computer accepted it.
    pub settings: &'a Table,
    /// The patterns of the files that only a person changes, from [`protected`].
    pub protected: &'a [String],
    /// The program whose guards see each tool call.
    pub program: &'a Path,
    pub routine: &'a Routine,
    /// What marks the texts of this session on GitHub.
    pub tag: &'a str,
    /// The account of the person's own `gh`, 0 when GitHub did not say.
    pub me: u64,
    /// The issues about which the person asked something.
    pub questions: &'a [u64],
}

/// A table of the settings. Something else under its name is a fault: read as empty, it would open what the person closed.
fn section<'a>(settings: &'a Table, name: &str) -> Result<&'a Table> {
    match settings.get(name) {
        Some(other) if !other.is_object() => fail(format!("`{name}` in the settings must be a table")),
        _ => Ok(tables::table(settings, name)),
    }
}

/// The texts of a list in the settings. None when it is not there, and a fault when it is something else.
pub(crate) fn list(of: &Table, name: &str) -> Result<Option<Vec<String>>> {
    let texts = |value: &Value| serde_json::from_value(value.clone()).map_err(|_| Fault::new(format!("`{name}` must be a list of texts")));
    of.get(name).map(texts).transpose()
}

/// What `[sandbox] deny_read` hides. Settings that leave it out hide the home folder, as the template does: what is missing
/// opens nothing.
pub fn denied(sandbox: &Table) -> Result<Vec<String>> {
    Ok(list(sandbox, "deny_read")?.unwrap_or_else(|| vec!["~".into()]))
}

/// The files that only a person changes: `own`, the program's list, and `[protect] paths`.
pub fn protected(settings: &Table, own: &[&str]) -> Result<Vec<String>> {
    let theirs = tables::protect_paths(settings)?;
    Ok(own.iter().map(ToString::to_string).chain(theirs).collect())
}

impl Reach<'_> {
    /// The policy of the session in `work`, once its guards have what they read. A fault names each folder that the settings may
    /// not open: a session without it would fail later, and nobody would know why.
    pub fn grant(&self, computer: &Computer, work: &WorkingCopy) -> Result<Policy> {
        let sandbox = section(self.settings, "sandbox")?;
        if sandbox.get("bash_sandbox").is_some_and(|on| *on != Value::Bool(true)) {
            return fail("`[sandbox] bash_sandbox` is not `true`, and no session starts without its sandbox");
        }
        let refused = problems(computer, sandbox);
        if !refused.is_empty() {
            return fail(format!("no session starts, because the settings open what none may get:\n  {}", refused.join("\n  ")));
        }
        let given = |name: &str| list(sandbox, name).map(Option::unwrap_or_default);
        work.hold_git()?; // a sandbox can protect a file only when it is there
        let around = work.folder().parent().ok_or_else(|| Fault::at(work.folder(), "has no folder above it"))?;
        let named = |paths: &[PathBuf]| paths.iter().map(|path| path.display().to_string()).collect::<Vec<_>>();
        let cache = around.join(CACHE);

        // No setting names these, and a session could sign in with each of them.
        let logins: Vec<PathBuf> = agent::all().iter().flat_map(|agent| agent.login_files(computer)).collect();
        let closed = denied(sandbox)?;
        let hidden = once([closed, hidden(computer), named(&logins)].concat());
        // All of the state is hidden, so what the session needs of it is opened again. The program lies there too.
        let mut own = vec![work.folder().to_path_buf()];
        own.extend([LOGIN, NOTE, ANSWERS, TEXTS].map(|name| around.join(name)));
        own.push(cache.clone());
        let tasks = Scratch::make(around)?;
        own.push(tasks.clone());
        own.extend(self.program.parent().map(Path::to_path_buf));
        let shown = once([given("allow_read")?, named(&own)].concat());

        // Settings from before 0.2 open the person's own package caches. Each session has caches of its own instead.
        let mut writes = given("allow_write")?;
        writes.retain(|path| !in_a_cache(computer, path));
        writes.extend([&cache, &tasks].map(|path| path.display().to_string()));
        // The guards refuse an edit of these files, and this refuses it to a command.
        let mut closed: Vec<PathBuf> =
            self.protected.iter().filter(|name| one_place(name)).map(|name| work.folder().join(name.trim_end_matches('/'))).collect();
        closed.retain(|path| path.exists());
        closed.push(work.folder().join(".git/commondir"));
        closed.extend(caches_here(computer));

        let mut private = [&computer.config, &computer.state.join("repos")].map(|path| format!("{}/", path.display())).to_vec();
        private.extend(["~/.config/gh/", "~/.git-credentials", "~/.ssh/"].map(str::to_string));
        private.extend(named(&logins));

        // The sandbox holds commands and no file tool. The login guard holds those to the same lists.
        let of_agent = (named(&self.agent.shared_temp()), named(&self.agent.own_files(computer, work.folder())));
        let reads = json!({"hidden": ([&hidden[..], &of_agent.0].concat()), "opened": ([&shown[..], &of_agent.1].concat())});
        let (note, domains) = (self.note(computer, work)?, given("allowed_domains")?); // the last that can be wrong in the settings
        files::write_whole(&around.join(READS), &reads.to_string())?;
        files::write_whole(&around.join(NOTE), &note.to_string())?;
        Ok(Policy {
            domains,
            allow_write: writes,
            deny_read: hidden,
            allow_read: shown,
            deny_write: named(&closed),
            private,
            guards: self.guards(work),
            reads_only: false,
        })
    }

    fn guards(&self, work: &WorkingCopy) -> Vec<Guard> {
        let guard = |name: &str, kinds: &[Kind]| Guard {
            command: vec![self.program.display().to_string(), name.into(), work.folder().display().to_string()],
            kinds: kinds.to_vec(),
        };
        vec![
            guard("role-guard", &[Kind::Edit, Kind::Command]),
            guard("login-guard", &[Kind::Read, Kind::Edit, Kind::Search, Kind::Command, Kind::Other]),
            guard("session-guard", &[Kind::Command, Kind::Write, Kind::Subagent]),
        ]
    }

    /// What the guards need to know of the session. Python's note also has `runner`, the file to go on as after an update. Its
    /// guards would start this program with the Python interpreter, and nothing in Rust reads it. So it is not here.
    fn note(&self, computer: &Computer, work: &WorkingCopy) -> Result<Value> {
        let (settings, routine) = (self.settings, self.routine);
        let name = |key: &str, usual: &str| Some(routine.text(key)).filter(|text| !text.is_empty()).unwrap_or(usual).to_string();
        let azimuth = work.read(".skills/azimuth/azimuth.toml", AZIMUTH).map(|text| String::from_utf8_lossy(&text).into_owned());
        let (trust, limits) = (section(settings, "trust")?, section(settings, "limits")?);
        // An entry of another form trusts nobody.
        let trusted = |key: &str, form: &str| {
            let form = pattern(form);
            let given = trust.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            given.filter(|entry| form.is_match(entry)).map(str::to_lowercase).collect::<Vec<_>>()
        };
        let person = "^[A-Za-z0-9-]+(:[1-9][0-9]{0,18})?$";
        let limit = |key: &str, usual: f64| limits.get(key).and_then(Value::as_f64).unwrap_or(usual).max(0.0);
        let app = tables::text(section(settings, "identity")?, "github_app");
        let lines: Vec<Line> = routines::of(computer, routine.repo()).iter().flat_map(Routine::lines).collect();
        let mut marks: Vec<&str> = lines.iter().map(|line| line.mark.as_str()).filter(|mark| !mark.is_empty()).collect();
        marks.sort_unstable();
        marks.dedup();
        let mut note = json!({
            "agent": name("agent", routine.id()), "can": name("can", "code"), "tag": self.tag,
            "target": routine.text("target"), "repository": full_name(routine.text("url")),
            "people": trusted("people", person), "control": trusted("control", person),
            "bots": trusted("bots", r"^[A-Za-z0-9-]+\[bot\](:[1-9][0-9]*)?$"),
            "app": if app.is_empty() { String::new() } else { format!("{app}[bot]") }, "me": self.me,
            "scope": Some(tables::text(section(settings, "review")?, "scope")).filter(|scope| !scope.is_empty()).unwrap_or("agents"),
            "labels": labels(azimuth.as_deref()), "azimuth": azimuth.is_some(), "protect": protected(settings, &[])?,
            "max_tasks": routine.0.get("max_tasks"), "max_tries": routine.0.get("max_tries"), "effort": routine.text("effort"),
            "questions": self.questions, "mark": mark_of(routine, &lines), "marks": marks,
            "free_gb": limit("free_gb", FREE_GB), "run_gb": limit("run_gb", 0.0),
        });
        // What the constellation sets of how strict the work is. The guard knows the usual values itself.
        let strict: BTreeMap<_, _> = local::STRICT.iter().filter_map(|(key, _)| Some((*key, routine.0.get(*key)?.as_str()?))).collect();
        if !strict.is_empty() {
            note["strict"] = json!(strict);
        }
        // `pulsar issues` lists the tasks of these milestones first.
        if let Some(first) = routine.0.get("first_milestones").filter(|first| first.as_array().is_some_and(|names| !names.is_empty())) {
            note["first_milestones"] = first.clone();
        }
        // The guard reads the times of a session from here. A routine that has none leaves them out.
        for key in ["started", "ends"] {
            if let Some(time) = routine.0.get(key) {
                note[key] = time.clone();
            }
        }
        Ok(note)
    }
}

/// The label of the tasks that an agent takes, "" for those with none. A run names its line, and an agent that starts alone has
/// that of its own.
pub fn mark_of(routine: &Routine, lines: &[Line]) -> String {
    if let Some(mark) = routine.0.get("mark").and_then(Value::as_str) {
        return mark.into();
    }
    let name = slug(routine.agent().unwrap_or(""));
    let own = lines.iter().filter(|line| line.agents.iter().any(|member| slug(agent_in(member)) == name));
    own.map(|line| line.mark.clone()).min().unwrap_or_default()
}

/// Whether a pattern names one path from the top. A file name alone stays out: git could not check out a commit with another
/// such file, and the runner refuses to push a change of one at any depth.
pub(crate) fn one_place(pattern: &str) -> bool {
    pattern.contains('/') && !pattern.starts_with(['/', '~']) && !pattern.split('/').any(|part| part == "..")
}

/// Each path once, in its order.
pub(crate) fn once(paths: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in paths {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}
