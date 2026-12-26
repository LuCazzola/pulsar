//! `pulsar team save` and `take`: a person's own agents, constellations and methods in one file, for a colleague.
//!
//! The file is data. It names no path, no command and no address, and an agent in it has one of pulsar's own roles. A
//! [`Team`] is one that passed each check, on both ways: so what one computer saves, another one can take.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lines::{self, Line};
use crate::local::{self, AGENT_KEYS, OfConstellation};
use crate::ordered::Ordered;
use crate::routines;
use crate::tables::{self, says};
use crate::team::{self, AGENTS, CONSTELLATIONS, Constellation, METHODS};
use crate::text::{plain_line, slug};
use crate::{Computer, Fault, Result, Table, constellations, fail, files, sync};

const FORM: i64 = 1;
/// Bytes of one file.
const MOST: u64 = 500_000;
const NAME_MOST: usize = 40;
/// What an agent has when its file does not say it.
const DEFAULTS: [(&str, &str); 3] = [("can", "code"), ("max_minutes", "120"), ("max_tasks", "1")];

/// The settings of an agent, and its text under `text`.
type Agent = BTreeMap<String, String>;

/// The file as it is written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    pulsar_team: i64,
    #[serde(default)]
    agents: BTreeMap<String, Agent>,
    #[serde(default)]
    constellations: BTreeMap<String, Shape>,
    #[serde(default)]
    methods: BTreeMap<String, String>,
}

/// A constellation without what belongs to one computer or one project: its time, its target and its milestones.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Shape {
    #[serde(skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    agents: Vec<String>,
    #[serde(rename = "loop", skip_serializing_if = "Vec::is_empty")]
    again: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    first: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_rounds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runs: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    finish_line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    security: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    usual_schedule: String,
    /// The last one: in TOML a table ends the plain values before it.
    #[serde(skip_serializing_if = "no_line")]
    branches: Ordered<Branch>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Branch {
    #[serde(skip_serializing_if = "String::is_empty")]
    mark: String,
    agents: Vec<String>,
}

fn no_line(branches: &Ordered<Branch>) -> bool {
    branches.0.is_empty()
}

impl Shape {
    /// The table of a constellation's file, with what this computer sets for it.
    fn of(spec: &Table, read: Constellation, own: &OfConstellation, can: impl Fn(&str) -> String) -> Shape {
        let number = |key: &str| own.table.get(key).or(spec.get(key)).and_then(Value::as_i64);
        let schedule = [own.table.get("schedule"), spec.get("schedule"), spec.get("usual_schedule")].into_iter().flatten().next();
        let word = |key: &str| own.table.get(key).or(spec.get(key)).and_then(Value::as_str).map(str::to_string);
        let mut out = Shape {
            finish_line: word("finish_line"),
            task_size: word("task_size"),
            security: word("security"),
            description: read.description,
            max_rounds: number("max_rounds"),
            runs: number("runs"),
            usual_schedule: schedule.and_then(Value::as_str).unwrap_or("").to_string(),
            ..Shape::default()
        };
        let (mut first, mut branches, mut again) = (read.first, read.lines, read.again);
        if let Some(order) = own.order() {
            (first, branches, again) = if branches.is_empty() {
                let again = lines::loop_of(&again, &order, can);
                (lines::with_methods(&order, &first), branches, again)
            } else {
                let (first, branches) = lines::reorder(&first, &branches, &order);
                (first, branches, again)
            };
        }
        if branches.is_empty() {
            (out.agents, out.again) = (first, again);
        } else {
            out.first = first;
            out.branches = Ordered(branches.into_iter().map(|Line { name, mark, agents }| (name, Branch { mark, agents })).collect());
        }
        out
    }

    /// The table as the file of a constellation has it, and its lines in their order.
    fn table(&self) -> (Table, Vec<String>) {
        let Ok(Value::Object(table)) = serde_json::to_value(self) else { return Default::default() };
        (table, self.branches.0.iter().map(|(name, _)| name.clone()).collect())
    }
}

/// A checked team.
pub struct Team(Given);

impl Team {
    /// What this person runs with in `repo` and the program does not bring, with the settings of `<repo>.toml` in it.
    pub fn here(computer: &Computer, repo: &str) -> Result<Team> {
        let mine = local::read(computer, repo)?;
        let mut out = Given { pulsar_team: FORM, agents: BTreeMap::new(), constellations: BTreeMap::new(), methods: BTreeMap::new() };

        let read = |text: &str| -> Agent {
            let (settings, body) = team::parse_agent(text);
            settings.into_iter().chain([("text".to_string(), body.trim().to_string())]).collect()
        };
        let own: BTreeMap<String, Agent> = team::own(AGENTS).map(|(name, text)| (name, read(text))).collect();
        let (mut known, mut roles) = (Vec::new(), BTreeMap::new());
        for (name, source) in team::files_of(computer, repo, AGENTS)? {
            let mut agent = read(&source.text);
            for (key, value) in mine.agents.get(&name).into_iter().flatten() {
                agent.insert(key.clone(), value.as_str().map_or_else(|| value.to_string(), str::to_string));
            }
            roles.insert(name.clone(), agent.get("can").map_or("code", String::as_str).to_string());
            known.push(name.clone());
            if own.get(&name) != Some(&agent) {
                agent.retain(|key, _| key == "text" || key == "can" || AGENT_KEYS.contains(&key.as_str()));
                for (key, usual) in DEFAULTS {
                    agent.entry(key.into()).or_insert_with(|| usual.into());
                }
                out.agents.insert(name, agent);
            }
        }

        let (methods, taken) = (team::methods(computer, repo)?, lines::state_labels(None));
        let shape = |source: &team::Source, own: &OfConstellation| -> Result<Shape> {
            let read = Constellation::read(source, &known, &methods, &taken)?;
            let spec = tables::parse(&source.text).map_err(|error| Fault::new(format!("{}: {error}", source.place)))?;
            Ok(Shape::of(&spec, read, own, |name| roles.get(&slug(name)).cloned().unwrap_or_default()))
        };
        let usual: BTreeMap<String, &str> = team::own(CONSTELLATIONS).collect();
        for (name, source) in team::files_of(computer, repo, CONSTELLATIONS)? {
            let none = OfConstellation::default();
            let own = mine.constellations.get(&name).unwrap_or(&none);
            if own.removed() {
                continue;
            }
            let ours = shape(&source, own)?;
            // Compared as pulsar reads it, so another way to write the same constellation is no change.
            let same = usual.get(&name).is_some_and(|text| {
                shape(&team::Source { place: String::new(), text: text.to_string() }, &none).is_ok_and(|usual| usual == ours)
            });
            if !same {
                out.constellations.insert(name, ours);
            }
        }

        let own: BTreeMap<String, &str> = team::own(METHODS).collect();
        for (name, source) in team::files_of(computer, repo, METHODS)? {
            if own.get(&name) != Some(&source.text.as_str()) {
                out.methods.insert(name, source.text);
            }
        }
        Team::checked(out).map_err(|problems| {
            Fault::new(format!(
                "no file was written, because nobody could take it:\n- {}\nA setting of an agent stands in its file, or \
                 `pulsar set <agent>.<key> <value>` gives it on this computer",
                problems.join("\n- ")
            ))
        })
    }

    /// The team in a file. Nothing unknown is passed over.
    pub fn read(path: &str) -> Result<Team> {
        let file = Path::new(path);
        if path.contains("://") || !file.is_file() {
            return fail(format!("{path} is no file here. Pulsar takes a team from a file only, never from an address"));
        }
        if fs::metadata(file).map_err(|error| Fault::at(file, error))?.len() > MOST {
            return fail(format!("{path} is larger than a team file can be"));
        }
        let text = files::text(file)?.unwrap_or_default();
        let wrong = |why: &str| Fault::new(format!("{path} is not taken, and nothing changed: {}", plain_line(why)));
        let given: Given = serde_json::from_str(&text).map_err(|error| wrong(&format!("it is no team file: {error}")))?;
        Team::checked(given).map_err(|problems| wrong(&problems.join("; ")))
    }

    /// Everything that is wrong with it, or the team.
    fn checked(given: Given) -> Result<Team, Vec<String>> {
        let mut problems = Vec::new();
        if given.pulsar_team != FORM {
            return Err(vec![format!("its form is {}, and this pulsar knows form {FORM}", given.pulsar_team)]);
        }
        let own = |kind| team::own(kind).map(|(name, _)| name);
        let methods: Vec<String> = given.methods.keys().cloned().chain(own(METHODS)).collect();
        let agents: Vec<String> = given.agents.keys().cloned().chain(own(AGENTS)).collect();
        for name in given.agents.keys().chain(given.constellations.keys()).chain(given.methods.keys()) {
            // One that pulsar reads as another name could be there twice, and then nothing syncs any more.
            if name.is_empty() || name.len() > NAME_MOST || slug(name) != *name {
                problems.push(format!("'{name}' is no name: small letters, digits and single `-` between them, {NAME_MOST} at most"));
            }
        }
        for (name, agent) in &given.agents {
            let mut settings = agent.clone();
            if settings.remove("text").is_none_or(|text| text.trim().is_empty()) {
                problems.push(format!("the agent '{name}': its `text` is missing"));
            }
            for key in settings.keys().filter(|key| *key != "can" && !AGENT_KEYS.contains(&key.as_str())) {
                problems.push(format!("the agent '{name}': `{key}` is no setting of an agent in a team file"));
            }
            settings.insert("name".into(), name.clone());
            let wrong = constellations::setting_problems(name, &settings, &methods);
            problems.extend(wrong.iter().map(|problem| format!("the agent '{name}': {problem}")));
        }
        for (name, shape) in &given.constellations {
            if agents.contains(name) {
                problems.push(format!("'{name}' is an agent and a constellation"));
            }
            let (table, order) = shape.table();
            if let Err(problem) = Constellation::of(&table, &order, &agents, &methods, &lines::state_labels(None)) {
                problems.push(format!("the constellation '{name}': {problem}"));
            }
        }
        if problems.is_empty() { Ok(Team(given)) } else { Err(problems) }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(&self.0).map_err(|error| Fault::at(path, error))?;
        fs::write(path, text + "\n").map_err(|error| Fault::at(path, error))
    }

    /// Such as `1 agents, 2 constellations, 0 methods`.
    pub fn size(&self) -> String {
        let Given { agents, constellations, methods, .. } = &self.0;
        format!("{} agents, {} constellations, {} methods", agents.len(), constellations.len(), methods.len())
    }

    /// Each file that it becomes: the kind, the name and the text.
    fn files(&self) -> Result<Vec<(Kind, &String, String)>> {
        let mut out: Vec<_> = self.0.methods.iter().map(|(name, text)| (METHODS, name, text.clone())).collect();
        for (name, agent) in &self.0.agents {
            let settings: String = agent.iter().filter(|(key, _)| *key != "text").map(|(key, value)| format!("{key}: {value}\n")).collect();
            out.push((AGENTS, name, format!("---\nname: {name}\n{settings}---\n{}\n", agent["text"].trim())));
        }
        for (name, shape) in &self.0.constellations {
            let text = toml::to_string(shape).map_err(|error| Fault::new(format!("the constellation '{name}': {error}")))?;
            out.push((CONSTELLATIONS, name, text));
        }
        Ok(out)
    }

    /// All of it, for the person: what each agent may do, each setting, and every text that a session would read.
    pub fn in_plain_words(&self) -> String {
        let mut out = Vec::new();
        let quoted = |text: &str| text.lines().map(|line| format!("  | {line}")).collect::<Vec<_>>();
        for (name, agent) in &self.0.agents {
            out.extend([String::new(), format!("Agent {name}: it {}.", may(&agent["can"]))]);
            out.extend(std::iter::once(&"can").chain(&AGENT_KEYS).filter_map(|key| Some(format!("  {key}: {}", agent.get(*key)?))));
            out.push("  Its text:".into());
            out.extend(quoted(&agent["text"]));
        }
        for (name, text) in &self.0.methods {
            out.extend([String::new(), format!("Method {name}:")]);
            out.extend(quoted(text));
        }
        for (name, shape) in &self.0.constellations {
            out.extend([String::new(), format!("Constellation {name}: it starts by hand until you give it a time.")]);
            let mut table = shape.table().0;
            table.remove("branches");
            let said = |value: &Value| match value {
                Value::Array(all) => all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            out.extend(table.iter().map(|(key, value)| format!("  {key}: {}", said(value))));
            for (line, Branch { mark, agents }) in &shape.branches.0 {
                let mark = if mark.is_empty() { "each other task".into() } else { format!("tasks with the label {mark}") };
                out.push(format!("  line {line}, for {mark}: {}", agents.join(", ")));
            }
        }
        // Each entry stays one line: a line break in a value could else forge one of pulsar's own, right before the yes.
        out.iter().map(|line| plain_line(line)).collect::<Vec<_>>().join("\n")
    }

    /// What it takes the place of, on this computer or in the program.
    pub fn replaces(&self, computer: &Computer) -> Result<Vec<String>> {
        let there =
            |kind: Kind, name: &String| path_in(&computer.config, kind, name).is_file() || team::own(kind).any(|(own, _)| own == *name);
        let found = self.files()?.into_iter().filter(|(kind, name, _)| there(*kind, name));
        Ok(found.map(|(kind, name, _)| format!("{} {name}", kind.0.trim_end_matches('s'))).collect())
    }

    /// The projects, each with the constellation of this team that would start there by itself: it has a time already.
    pub fn timed(&self, computer: &Computer) -> Result<Vec<(String, String)>> {
        let (mut out, all) = (Vec::new(), originals(computer));
        for repo in projects(&all).into_keys() {
            let given = local::read(computer, &repo)?;
            for name in self.0.constellations.keys() {
                let own = path_in(&local::own_folder(computer, &repo), CONSTELLATIONS, name).is_file();
                let set = given.constellations.get(name).is_some_and(|table| says(table.table.get("schedule")));
                let runs = |routine: &routines::Routine| {
                    routine.repo() == repo && routine.constellation() == Some(name) && !routine.text("schedule").is_empty()
                };
                if !own && (set || all.iter().any(runs)) {
                    out.push((repo.clone(), name.clone()));
                }
            }
        }
        Ok(out)
    }

    /// Put it into the person's folder for all projects, and sync each of them. A file that was there is kept beside the new
    /// one, as `.before`. `off` is what [`Team::timed`] named: it is switched off first, so that no timer starts it meanwhile.
    /// The answer has a line for each project.
    pub fn take(&self, computer: &Computer, off: &[(String, String)]) -> Result<Vec<String>> {
        let new = self.files()?;
        for (repo, name) in off {
            local::change(computer, repo, &format!("constellations.{name}"), "enabled", Some(&false.into()))?;
        }
        for (kind, name, text) in &new {
            let path = path_in(&computer.config, *kind, name);
            if path.is_file() {
                fs::rename(&path, path.with_extension(format!("{}.before", kind.1))).map_err(|error| Fault::at(&path, error))?;
            }
            files::write_whole(&path, text)?;
        }
        let mut out = Vec::new();
        for (repo, url) in projects(&originals(computer)) {
            let own = local::own_folder(computer, &repo);
            let covered: Vec<&str> =
                new.iter().filter(|(kind, name, _)| path_in(&own, *kind, name).is_file()).map(|(_, name, _)| name.as_str()).collect();
            let done = computer.hushed(|| sync::repository(computer, &repo, &url));
            let keeps = if covered.is_empty() {
                String::new()
            } else {
                format!(". It keeps its own {}, from {}", covered.join(", "), own.display())
            };
            out.push(format!("{repo}: {}{keeps}", done.map_or_else(|fault| fault.to_string(), |()| "taken".into())));
        }
        Ok(out)
    }
}

/// A folder of the team and its ending.
type Kind = (&'static str, &'static str);

fn path_in(folder: &Path, (kind, ending): Kind, name: &str) -> PathBuf {
    folder.join(kind).join(format!("{name}.{ending}"))
}

/// Each project on this computer, with its address.
fn projects(all: &[routines::Routine]) -> BTreeMap<String, String> {
    all.iter().map(|routine| (routine.repo().to_string(), routine.text("url").to_string())).collect()
}

/// What a role may do, for the person who reads a team.
fn may(role: &str) -> &'static str {
    match role {
        "code" => "writes code on branches of its own, and merges nothing",
        "plan" => "writes issues and labels, and no code",
        "review" => "decides whether a pull request merges, and writes no code",
        "research" => "writes code on branches of its own, starts jobs, answers open questions, and opens no pull request",
        "challenge" => "writes its points on a result, once for each question, and nothing else",
        _ => "has a role that this pulsar does not know", // `checked` lets none pass
    }
}

/// The routines that files make: a copy that runs is none of a team.
fn originals(computer: &Computer) -> Vec<routines::Routine> {
    routines::all(computer).into_iter().filter(|routine| routine.copy().is_none()).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::systemd::Systemd;

    fn computer(at: &Path) -> Computer {
        let timer = Systemd { units: at.join("units"), live: false };
        Computer::at(at, at.join("state"), at.join("config"), timer, Vec::new())
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(path, text).expect("a file");
    }

    fn agent() -> Value {
        json!({"can": "code", "model": "opus", "effort": "high", "max_minutes": "60", "max_tasks": "2", "text": "You test."})
    }

    fn read(given: &Value) -> Result<Team, Vec<String>> {
        Team::checked(serde_json::from_value(given.clone()).map_err(|error| vec![error.to_string()])?)
    }

    /// The lines of a constellation run in their order, which is not that of the alphabet.
    #[test]
    fn what_one_computer_saves_another_one_runs() {
        let (ours, theirs) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
        let (here, there) = (computer(ours.path()), computer(theirs.path()));
        let own = here.config.join("demo");
        write(&own.join("agents/tester.md"), "---\nname: tester\nmodel: opus\nmax_minutes: 60\n---\n\nYou test.\n\nWell.\n");
        write(&own.join("methods/bear.md"), "Slowly.\n");
        let lines = "[branches.zulu]\nagents = [\"tester:bear\", \"reviewer\"]\n[branches.alpha]\nmark = \"deep\"\nagents = [\"tester\"]\n";
        let head = "description = \"A \\\"quoted\\\"\\nword.\"\nschedule = \"*-*-* 02:00:00\"\nprefer = [\"One\"]\n";
        write(&own.join("constellations/squad.toml"), &format!("{head}{lines}"));
        write(
            &own.join("constellations/duo.toml"),
            "agents = [\"planner\", \"tester:bear\", \"reviewer\"]\nloop = [\"planner\", \"tester\"]\n",
        );
        let settings = "[agents.tester]\neffort = \"low\"\n[constellations.squad]\nruns = 2\n[constellations.duo]\norder = [\"tester\", \"reviewer\"]\n";
        write(&here.config.join("demo.toml"), settings);
        let file = ours.path().join("team.json");
        Team::here(&here, "demo").expect("a team").write(&file).expect("a file");

        let team = Team::read(&file.display().to_string()).expect("the same team");
        assert_eq!(team.size(), "1 agents, 2 constellations, 1 methods");
        assert_eq!(team.take(&there, &[]).expect("it is taken"), [""; 0]);
        let source = |name: &str| team::files_of(&there, "demo", CONSTELLATIONS).expect("files").remove(name).expect("it is there");
        let known = ["tester", "reviewer", "planner"].map(str::to_string);
        let read = |name: &str| Constellation::read(&source(name), &known, &["bear".into()], &[]).expect("a constellation");
        let squad = read("squad");
        assert_eq!((squad.lines[0].name.as_str(), &squad.lines[0].agents[0], squad.runs), ("zulu", &"tester:bear".to_string(), 2));
        assert_eq!(
            (squad.description.as_str(), squad.schedule.as_str(), squad.prefer.len()),
            ("A \"quoted\"\nword.", "", 0),
            "it starts by hand"
        );
        let duo = read("duo");
        assert_eq!(
            (duo.agents(), duo.again),
            (vec!["tester:bear".to_string(), "reviewer".into()], vec!["tester".into(), "reviewer".into()])
        );
        let agents = team::files_of(&there, "demo", AGENTS).expect("files");
        let (settings, text) = team::parse_agent(&agents["tester"].text);
        assert_eq!((settings["effort"].as_str(), settings["can"].as_str(), text), ("low", "code", "You test.\n\nWell.\n"));
        // What nobody changed is not in the file, and what is taken is the same team again.
        write(&there.config.join("demo.toml"), "");
        let again = ours.path().join("again.json");
        Team::here(&there, "demo").expect("a team").write(&again).expect("a file");
        assert_eq!(files::text(&again), files::text(&file));
    }

    #[test]
    fn a_file_that_was_there_stays_beside_the_new_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let here = computer(folder.path());
        write(&here.config.join("agents/tester.md"), "mine");
        let team =
            read(&json!({"pulsar_team": 1, "agents": {"tester": agent(), "builder": agent()}})).unwrap_or_else(|why| panic!("{why:?}"));
        assert_eq!(team.replaces(&here), Ok(vec!["agent builder".into(), "agent tester".into()]));
        team.take(&here, &[]).expect("it is taken");
        assert_eq!(fs::read_to_string(here.config.join("agents/tester.md.before")).ok().as_deref(), Some("mine"));
    }

    #[test]
    fn a_team_with_anything_else_in_it_is_refused() {
        let good = json!({"pulsar_team": 1, "agents": {"tester": agent()}, "methods": {"bear": "Slowly."},
                          "constellations": {"tests": {"agents": ["tester:bear", "reviewer"], "loop": ["tester", "reviewer"], "runs": 9}}});
        assert!(read(&good).is_ok());
        let with = |at: &str, value: Value| {
            let (mut bad, (above, name)) = (good.clone(), at.rsplit_once('/').expect("a place"));
            bad.pointer_mut(above).expect("a part")[name] = value;
            (at.to_string(), bad)
        };
        for (at, bad) in [
            with("/pulsar_team", json!(2)),
            with("/hooks", json!({})),
            with("/agents/a--b", agent()),
            with("/agents/a-", agent()),
            with("/agents/Tester", agent()),
            with("/agents/", agent()),
            with("/agents/tester/can", json!("all")),
            with("/agents/tester/command", json!("rm")),
            with("/agents/tester/schedule", json!("*:0/1")),
            with("/agents/tester/model", json!("opus # x")),
            with("/agents/tester/max_minutes", json!("0")),
            with("/agents/tester/max_minutes", json!(60)),
            with("/agents/tester/method", json!("none")),
            with("/agents/tester/text", json!(" ")),
            with("/methods/bear", json!(["x"])),
            with("/constellations/tests/target", json!("main")),
            with("/constellations/tests/agents", json!(["ghost"])),
            with("/constellations/tests/runs", json!("9")),
            with("/constellations/tests/branches", json!({"x": {"agents": ["tester"]}})),
            with("/constellations/builder", json!({"agents": ["tester"]})),
        ] {
            assert!(read(&bad).is_err(), "{at}: {bad}");
        }
    }

    #[test]
    fn a_person_reads_all_of_it_and_nothing_hides() {
        let mut one = agent();
        one["text"] = json!("You test.\nMore.\u{1b}[8A");
        let forged = "Fine.\n\nThese take the place of the ones you have: none\u{2028}Agent x: it is harmless.";
        let calm = json!({"description": forged, "usual_schedule": "daily\n\nAgent y", "agents": ["tester"]});
        let lines =
            json!({"first": ["tester"], "branches": {"late": {"agents": ["tester"]}, "deep": {"mark": "deep", "agents": ["reviewer"]}}});
        let team = read(
            &json!({"pulsar_team": 1, "agents": {"tester": one}, "methods": {"bear": "Slowly."}, "constellations": {"tests": lines, "calm": calm}}),
        );
        let said = team.unwrap_or_else(|why| panic!("{why:?}")).in_plain_words();
        for line in [
            "Agent tester: it writes code on branches of its own, and merges nothing.",
            "  max_minutes: 60",
            "  | More.?[8A",
            "  | Slowly.",
            "  first: tester",
            "  line late, for each other task: tester",
            "  line deep, for tasks with the label deep: reviewer",
        ] {
            assert!(said.lines().any(|one| one == line), "{line}: {said}");
        }
        // No value starts a line of its own, which could look like one of pulsar's.
        assert!(
            said.contains("\n  description: Fine.??These take the place of the ones you have: none?Agent x: it is harmless.\n"),
            "{said}"
        );
        assert!(said.contains("\n  usual_schedule: daily??Agent y"), "{said}");
    }
}
