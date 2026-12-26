//! Where an agent, a constellation, a method or a text of pulsar comes from: never from a repository.
//!
//! Three places have them, and the nearest one wins: the person's folder for one project (`~/.config/pulsar/<repo>/`), the
//! person's folder for all projects (`~/.config/pulsar/`), and the program itself. So nobody who can merge into a repository
//! changes who runs here, with which model, rights or text.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::lines::{self, Line};
use crate::repository::Clone;
use crate::routines::agent_in;
use crate::text::{pattern, slug};
use crate::{Computer, Fault, Result, Table, fail, files, local, tables};

/// The kinds of files, each in a folder of its name, with their ending.
pub const AGENTS: (&str, &str) = ("agents", "md");
pub const CONSTELLATIONS: (&str, &str) = ("constellations", "toml");
pub const METHODS: (&str, &str) = ("methods", "md");
/// What an agent may be: `can` in its file.
pub const ROLES: [&str; 5] = ["code", "review", "plan", "research", "challenge"];

macro_rules! files_of_the_program {
    ($($kind:literal: $($name:literal)*;)*) => {
        &[$($(($kind, $name, include_str!(concat!("../../../templates/pulsar/", $kind, "/", $name)))),*),*]
    };
}

/// The program's own team. It is built in, so an install is one file.
const OWN: &[(&str, &str, &str)] = files_of_the_program! {
    "agents": "builder.md" "gardener.md" "planner.md" "reviewer-2.md" "reviewer.md" "scientist.md";
    "constellations": "bug-squad.toml" "code-gardeners.toml" "dev-squad.toml" "dream-team.toml" "research-lab.toml" "task-radar.toml";
    "methods": "elephant-goldfish.md" "lion.md" "loop.md";
};

/// What each session reads of pulsar. A person can have another form of the first three for one project.
const PROTOCOL: [(&str, &str); 3] = [
    ("PROTOCOL.md", include_str!("../../../templates/pulsar/PROTOCOL.md")),
    ("RECORD.md", include_str!("../../../templates/pulsar/RECORD.md")),
    ("WRITING.md", include_str!("../../../templates/pulsar/WRITING.md")),
];
const RULES: (&str, &str) = ("RULES.md", include_str!("../../../templates/pulsar/RULES.md"));
/// The most signs of a project's words for one agent.
const NOTES_MOST: usize = 20_000;

/// The name and the text of each file that tells a session how pulsar works.
pub fn protocol(computer: &Computer, repo: &str) -> Result<Vec<(&'static str, String)>> {
    let own = local::own_folder(computer, repo);
    let mut out = vec![(RULES.0, RULES.1.to_string())];
    for (name, usual) in PROTOCOL {
        out.push((name, files::text(&own.join(name))?.unwrap_or_else(|| usual.into())));
    }
    Ok(out)
}

/// What a project adds for one agent: its words in this commit. Until it has some, those that this computer took over from
/// the agent's file of before 0.3.19.
pub fn notes_for(computer: &Computer, clone: &Clone, agent: &str, commit: &str) -> Result<String> {
    let name = format!("{}.md", slug(agent));
    let text = match clone.show(commit, &format!(".skills/pulsar/notes/{name}")) {
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        None => files::text(&local::own_folder(computer, &clone.repo).join("notes").join(name))?.unwrap_or_default(),
    };
    Ok(text.trim().chars().take(NOTES_MOST).collect())
}

/// A file of the team: how a message names it, and its text.
pub struct Source {
    pub place: String,
    pub text: String,
}

/// Name to file of each agent, constellation or method.
pub fn files_of(computer: &Computer, repo: &str, (kind, ending): (&str, &str)) -> Result<BTreeMap<String, Source>> {
    let stem = |name: &str| slug(name.strip_suffix(ending).unwrap_or(name));
    let own = OWN.iter().filter(|(its, ..)| *its == kind);
    let mut found: BTreeMap<String, Source> =
        own.map(|(_, name, text)| (stem(name), Source { place: format!("pulsar's own {kind}/{name}"), text: text.to_string() })).collect();
    for folder in [computer.config.clone(), local::own_folder(computer, repo)] {
        let mut here: BTreeMap<String, PathBuf> = BTreeMap::new();
        for path in files::with_ending(&folder.join(kind), ending) {
            let name = stem(&path.file_name().unwrap_or_default().to_string_lossy());
            if let Some(other) = here.insert(name, path.clone()) {
                return fail(format!("{} and {} are one name to pulsar: rename one of them", other.display(), path.display()));
            }
        }
        for (name, path) in here {
            let text = files::text(&path)?.ok_or_else(|| Fault::at(&path, "cannot be read"))?;
            found.insert(name, Source { place: path.display().to_string(), text });
        }
    }
    Ok(found)
}

/// The names of the methods that there are.
pub fn methods(computer: &Computer, repo: &str) -> Result<Vec<String>> {
    Ok(files_of(computer, repo, METHODS)?.into_keys().collect())
}

/// The names of the program's own methods.
pub fn own_methods() -> Vec<String> {
    own(METHODS).map(|(name, _)| name).collect()
}

/// The program's own files of a kind: the name and the text of each.
pub fn own((kind, ending): (&'static str, &'static str)) -> impl Iterator<Item = (String, &'static str)> {
    let stem = move |name: &str| name.strip_suffix(ending).and_then(|name| name.strip_suffix('.')).unwrap_or(name).to_string();
    OWN.iter().filter(move |(its, ..)| *its == kind).map(move |(_, name, text)| (stem(name), *text))
}

/// An agent's file: its settings, flat `key: value` lines between two `---`, and its text.
pub fn parse_agent(text: &str) -> (BTreeMap<String, String>, &str) {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?s)^---\n(.*?)\n---\n?(.*)"));
    let Some(found) = HEAD.captures(text) else { return (BTreeMap::new(), text) };
    let (head, body) = found.extract::<2>().1.into();
    let lines = head.lines().filter(|line| !line.trim_start().starts_with('#')).filter_map(|line| line.split_once(':'));
    let value = |value: &str| value.split(" #").next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string();
    (lines.map(|(key, its)| (key.trim().to_string(), value(its))).collect(), body)
}

/// A constellation as its file has it.
#[derive(Debug)]
pub struct Constellation {
    pub description: String,
    pub schedule: String,
    pub target: String,
    pub first: Vec<String>,
    pub lines: Vec<Line>,
    pub again: Vec<String>,
    pub max_rounds: i64,
    pub runs: i64,
    pub prefer: Vec<String>,
    /// What its file sets of [`local::STRICT`], by key.
    pub strict: BTreeMap<String, String>,
}

impl Constellation {
    pub fn agents(&self) -> Vec<String> {
        lines::everyone(&self.first, &self.lines)
    }

    /// `known`: the names of the agents that there are. `taken`: labels of the repository that are no mark.
    pub fn read(source: &Source, known: &[String], methods: &[String], taken: &[String]) -> Result<Constellation> {
        let Source { place, text } = source;
        let spec = tables::parse(text).map_err(|error| Fault::new(format!("{place} is not valid TOML: {error}")))?;
        Constellation::of(&spec, &tables::written_order(text, "branches"), known, methods, taken)
            .map_err(|problem| Fault::new(format!("{place}: {problem}")))
    }

    pub(crate) fn of(
        spec: &Table,
        order: &[String],
        known: &[String],
        methods: &[String],
        taken: &[String],
    ) -> Result<Constellation, String> {
        let (first, lines) = lines::read(spec, order, taken)?;
        let words = |key: &str| match spec.get(key) {
            None => Ok(String::new()),
            Some(value) => value.as_str().map(str::to_string).ok_or(format!("`{key}` is a text")),
        };
        let number = |key: &str, usual: i64| match spec.get(key).map(Value::as_i64) {
            None => Ok(usual),
            Some(Some(number)) if number >= 1 => Ok(number),
            Some(_) => Err(format!("`{key}` must be 1 or more")),
        };
        let list = |key: &str, what: &str| match spec.get(key) {
            None => Ok(Vec::new()),
            Some(value) => serde_json::from_value::<Vec<String>>(value.clone()).map_err(|_| format!("`{key}` is a list of {what}")),
        };
        let mut strict = BTreeMap::new();
        for (key, _) in local::STRICT {
            if let Some(value) = spec.get(key) {
                if let Some(problem) = local::problem(&local::CONSTELLATION_KEYS, key, value) {
                    return Err(problem);
                }
                strict.insert(key.to_string(), words(key)?);
            }
        }
        let out = Constellation {
            strict,
            description: words("description")?,
            schedule: words("schedule")?,
            target: words("target")?,
            again: list("loop", "agents")?,
            max_rounds: number("max_rounds", 3)?,
            runs: number("runs", 1)?,
            prefer: list("prefer", "milestone titles")?,
            first,
            lines,
        };
        let members = out.agents();
        if members.is_empty() {
            return Err("`agents` is empty".into());
        }
        if let Some(unknown) = members.iter().find(|member| !known.contains(&slug(agent_in(member)))) {
            return Err(format!("there is no agent '{}'", agent_in(unknown)));
        }
        for member in &members {
            if let Some((_, method)) = member.split_once(':')
                && !methods.iter().any(|known| known == method)
            {
                let there = if methods.is_empty() { "none".into() } else { methods.join(", ") };
                return Err(format!("there is no method '{method}' for `{member}`, only {there}"));
            }
        }
        // A loop: agents of this constellation that run again, round after round, while one of them still finds work.
        let plain: Vec<&str> = members.iter().map(|member| agent_in(member)).collect();
        if !out.again.is_empty() && !plain.windows(out.again.len()).any(|part| part == out.again) {
            return Err("`loop` must name agents of `agents`, next to each other and in the same order".into());
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_has_each_file_of_its_team() {
        let top = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/pulsar");
        let mut there = Vec::new();
        for (kind, ending) in [AGENTS, CONSTELLATIONS, METHODS] {
            let names = files::with_ending(&top.join(kind), ending);
            there.extend(names.iter().map(|path| (kind, path.file_name().unwrap_or_default().to_string_lossy().into_owned())));
        }
        let mut own: Vec<_> = OWN.iter().map(|(kind, name, _)| (*kind, name.to_string())).collect();
        own.sort();
        there.sort();
        assert_eq!(own, there);
    }

    #[test]
    fn an_agents_file_has_flat_settings_and_a_text() {
        let (settings, text) = parse_agent("---\nname: a # me\n# no\nmodel: \"opus\"\n---\nYou work.\n");
        assert_eq!(settings, [("model", "opus"), ("name", "a")].map(|(key, value)| (key.to_string(), value.to_string())).into());
        assert_eq!(text, "You work.\n");
    }

    #[test]
    fn a_constellation_with_a_wrong_form_is_refused_with_its_file() {
        let read = |text: &str| {
            let names = ["a", "b"].map(str::to_string);
            let source = Source { place: "night.toml".into(), text: text.into() };
            Constellation::read(&source, &names, &["lion".into()], &lines::state_labels(None))
        };
        let good = read("first = [\"a\"]\n[branches.z]\nagents = [\"b:lion\"]\n[branches.c]\nmark = \"deep\"\nagents = [\"a\"]\n")
            .expect("a good one");
        assert_eq!((good.agents(), good.lines[0].name.as_str()), (vec!["a".to_string(), "b:lion".into()], "z"));
        for wrong in [
            "agents = 5",
            "agents = [",
            "agents = []",
            "agents = [\"c\"]",
            "agents = [\"a:tiger\"]",
            "agents = [\"a\"]\nruns = 0",
            "agents = [\"a\"]\nschedule = 7",
            "agents = [\"a\"]\nfinish_line = \"ajar\"",
            "agents = [\"a\", \"b\"]\nloop = [\"b\", \"a\"]",
            "first = [\"a\"]",
            "branches = 3",
            "[branches.x]\nagents = [\"a\"]\n[branches.y]\nagents = [\"b\"]",
            "[branches.x]\nagents = [\"a\"]\nmark = \"in-review\"",
        ] {
            assert!(read(wrong).is_err_and(|fault| fault.to_string().contains("night.toml")), "{wrong}");
        }
    }
}
