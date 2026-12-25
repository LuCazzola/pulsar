//! Tables of settings: TOML as JSON has it, and what a key of one holds.
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use toml::de::{DeTable, DeValue};

use crate::{Fault, Result};

/// Name to value. The names are sorted.
pub type Table = serde_json::Map<String, Value>;

/// The table in a TOML text.
pub fn parse(text: &str) -> Result<Table, toml::de::Error> {
    Ok(toml::from_str::<toml::Table>(text)?.into_iter().map(|(name, value)| (name, json(value))).collect())
}

/// JSON has no dates: one is its text, in the form that Python gives it, because both programs compare these values.
fn json(value: toml::Value) -> Value {
    match value {
        toml::Value::String(text) => text.into(),
        toml::Value::Integer(number) => number.into(),
        toml::Value::Float(number) => serde_json::Number::from_f64(number).map_or_else(|| number.to_string().into(), Value::Number),
        toml::Value::Boolean(on) => on.into(),
        toml::Value::Datetime(when) => when.to_string().replacen('T', " ", 1).replace('Z', "+00:00").into(),
        toml::Value::Array(all) => all.into_iter().map(json).collect(),
        toml::Value::Table(table) => Value::Object(table.into_iter().map(|(name, value)| (name, json(value))).collect()),
    }
}

/// The names in the table `at` of a TOML text, in the order in which the person wrote them.
pub fn written_order(text: &str, at: &str) -> Vec<String> {
    let Ok(whole) = DeTable::parse(text) else { return Vec::new() };
    let Some(DeValue::Table(table)) = whole.get_ref().get(at).map(|value| value.get_ref()) else { return Vec::new() };
    let mut names: Vec<_> = table.keys().map(|name| (name.span().start, name.get_ref().to_string())).collect();
    names.sort();
    names.into_iter().map(|(_, name)| name).collect()
}

/// The name of each value in a TOML text, such as `sandbox.verified`, in the order of the text.
pub fn flat_names(text: &str) -> Result<Vec<String>, toml::de::Error> {
    fn below(table: &DeTable, before: &str, out: &mut Vec<(usize, String)>) {
        for (name, value) in table {
            let full = format!("{before}{}", name.get_ref());
            match value.get_ref() {
                DeValue::Table(table) => below(table, &format!("{full}."), out),
                _ => out.push((name.span().start, full)),
            }
        }
    }
    let mut out = Vec::new();
    below(DeTable::parse(text)?.get_ref(), "", &mut out);
    out.sort();
    Ok(out.into_iter().map(|(_, name)| name).collect())
}

/// A table in a table. One that is not there, or is something else, is empty.
pub fn table<'a>(of: &'a Table, name: &str) -> &'a Table {
    static EMPTY: std::sync::LazyLock<Table> = std::sync::LazyLock::new(Table::new);
    of.get(name).and_then(Value::as_object).unwrap_or(&EMPTY)
}

pub fn text<'a>(of: &'a Table, name: &str) -> &'a str {
    of.get(name).and_then(Value::as_str).unwrap_or("")
}

/// A value in the form that the program needs, or the usual one.
pub fn get<T: DeserializeOwned + Default>(of: &Table, name: &str) -> T {
    of.get(name).and_then(|value| T::deserialize(value).ok()).unwrap_or_default()
}

/// The list of texts at `[section] key`, empty when it is not there. A fault when it is anything else: a list of what a
/// person keeps from the agents that is read as empty keeps nothing.
pub fn texts(settings: &Table, section: &str, key: &str) -> Result<Vec<String>> {
    let wrong = || Fault::new(format!("`[{section}] {key}` in config.toml must be a list of texts"));
    let found = match settings.get(section) {
        Some(Value::Object(table)) => table.get(key),
        Some(_) => return Err(wrong()),
        None => None,
    };
    let mut all: Vec<String> = found.map(Vec::deserialize).transpose().map_err(|_| wrong())?.unwrap_or_default();
    all.retain(|one| !one.is_empty());
    Ok(all)
}

/// `[merge] owner_merges`: rules that name files of the repository. A fault for a rule that none of them can fit, such as
/// `/src` or `src/**`: it would keep nothing, and the person would not know.
pub fn owner_merges(settings: &Table) -> Result<Vec<String>> {
    fitting(settings, "merge", "owner_merges", |rule| is_outside(rule) || fits_nothing(rule))
}

/// `[merge] owner_branches`: the whole names of branches. A fault for a rule that can be no name, such as `agents/*`, or for
/// `refs/heads/` in front: it would keep no branch.
pub fn owner_branches(settings: &Table) -> Result<Vec<String>> {
    let all = texts(settings, "merge", "owner_branches")?;
    match all.iter().find(|rule| !is_branch(rule)) {
        None => Ok(all),
        Some(rule) => Err(Fault::new(format!(
            "`[merge] owner_branches` in config.toml has the rule `{}`, which names no branch. Write the whole name of one \
             branch (`release`, `agents/pulsar/main`), with no `*` and no `refs/heads/` in front",
            rule.escape_debug()
        ))),
    }
}

/// Whether git takes this as the name of a branch, as `git check-ref-format` does.
fn is_branch(name: &str) -> bool {
    let odd = |sign: char| sign.is_control() || " *?[~^:\\".contains(sign);
    !name.starts_with("refs/")
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(odd)
        && name.split('/').all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// `[protect] paths`. A rule that begins with `/` or `~`, or has `..`, names a place outside the repository and stays.
pub fn protect_paths(settings: &Table) -> Result<Vec<String>> {
    fitting(settings, "protect", "paths", |rule| !is_outside(rule) && fits_nothing(rule))
}

fn is_outside(rule: &str) -> bool {
    rule.starts_with(['/', '~']) || rule.split('/').any(|name| name == "..")
}

fn fits_nothing(rule: &str) -> bool {
    let mut names = rule.strip_suffix('/').unwrap_or(rule).split('/');
    rule.trim() != rule || rule.contains('*') || names.any(|name| matches!(name, "" | "."))
}

fn fitting(settings: &Table, section: &str, key: &str, is_wrong: impl Fn(&str) -> bool) -> Result<Vec<String>> {
    let all = texts(settings, section, key)?;
    match all.iter().find(|rule| is_wrong(rule)) {
        None => Ok(all),
        Some(rule) => Err(Fault::new(format!(
            "`[{section}] {key}` in config.toml has the rule `{}`, which fits no file. Write a name (`GOALS.md`), a folder \
             (`deploy/`) or a path from the top (`src/api`), with no `*`, `./` or `/` in front",
            rule.escape_debug()
        ))),
    }
}

/// Whether a value says something, as Python sees it: not nothing, not empty, not 0.
pub fn says(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(on)) => *on,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(all)) => !all.is_empty(),
        Some(Value::Object(table)) => !table.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_keeps_the_order_of_its_file_and_dates_are_those_of_python() {
        let text = "when = 2026-12-24T07:00:00Z\nday = 2026-12-24\n[branches.zulu]\na = 1\n[branches.alpha]\na = 2.0\n";
        assert_eq!(written_order(text, "branches"), ["zulu", "alpha"]);
        assert_eq!(flat_names(text).expect("TOML"), ["when", "day", "branches.zulu.a", "branches.alpha.a"]);
        let table = parse(text).expect("TOML");
        assert_eq!((&table["when"], &table["day"]), (&Value::from("2026-12-24 07:00:00+00:00"), &Value::from("2026-12-24")));
        assert_eq!(table["branches"]["alpha"]["a"].to_string(), "2.0");
    }

    #[test]
    fn a_rule_that_names_no_branch_is_a_fault() {
        let read = |value: &str| owner_branches(&parse(&format!("[merge]\nowner_branches = {value}")).expect("TOML"));
        let good = ["main", "release/1.0", "agents/pulsar/main", "fix#3", "a-b_c", "v1@x"];
        assert_eq!(read(&format!("{good:?}")).expect("the list"), good);
        let bad = [
            "agents/pulsar/*",
            "refs/heads/agents/pulsar/main",
            "refs/tags/v1",
            " main",
            "main ",
            "/main",
            "main/",
            "a//b",
            "a..b",
            "-x",
            "x.",
            ".x",
            "a/.b",
            "x.lock",
            "a@{1}",
            "a:b",
            "a~1",
            "a^",
            "a?",
            "a[1]",
            "a\\b",
            "a b",
        ];
        for rule in bad {
            assert!(read(&format!("[{rule:?}]")).is_err(), "{rule}");
        }
        assert!(read(r#""main""#).is_err(), "a text is no list");
    }

    #[test]
    fn a_rule_that_fits_no_file_is_a_fault() {
        type Read = fn(&Table) -> Result<Vec<String>>;
        let kinds: [(&str, Read); 2] = [("[merge]\nowner_merges", owner_merges), ("[protect]\npaths", protect_paths)];
        for (key, read) in kinds {
            let read = |value: &str| read(&parse(&format!("{key} = {value}")).expect("TOML"));
            let good = ["GOALS.md", "deploy/", "src/api", ".github/x.yml", "a b/[id].tsx"];
            assert_eq!(read(&format!("{good:?}")).expect("the list"), good);
            assert_eq!(read(r#"[""]"#).expect("an empty one"), Vec::<String>::new());
            for rule in ["./src", "src/**", "*.pem", "a//b", " src", "src "] {
                assert!(read(&format!("[{rule:?}]")).is_err(), "{key}: {rule}");
            }
            for wrong in [r#""src/""#, "[1]", "{}"] {
                assert!(read(wrong).is_err(), "{key}: {wrong}");
            }
        }
        // A place outside the repository is no file of a pull request, and a command can be kept from it.
        for rule in ["/src", "~/x", "../up/x", "/"] {
            let listed = |key: &str| parse(&format!("{key} = [{rule:?}]")).expect("TOML");
            assert!(owner_merges(&listed("[merge]\nowner_merges")).is_err(), "{rule}");
            assert!(protect_paths(&listed("[protect]\npaths")).is_ok(), "{rule}");
        }
        assert!(protect_paths(&parse(r#"protect = ["src/"]"#).expect("TOML")).is_err());
    }
}
