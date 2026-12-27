//! What each setting that binds decides, in plain words, and whether a change of it opens more.
//!
//! A sentence explains a value and never takes its place: a wrong sentence must not hide what a person says yes to. Where
//! it is not clear whether a change opens more, the answer is that it may.
use serde_json::{Value, json};

use crate::repository::CONFIG;
use crate::text::{json as shown, plain_line};

/// One setting that this computer did not accept yet.
///
/// The name and the values are those of the repository, and anybody who can merge wrote them. Show [`Change::line`], or
/// clean each part that is shown.
pub struct Change {
    /// Such as `sandbox.bash_sandbox`.
    pub name: String,
    /// What this computer accepted, None when the setting was not there or nothing was accepted yet.
    pub before: Option<Value>,
    /// None when the setting is not there any more.
    pub after: Option<Value>,
    /// What it decides, None when pulsar has no words for it.
    pub sentence: Option<&'static str>,
    pub opens: Opens,
}

/// Whether a change gives the repository more on this computer, or takes a hold from it. The first stands first in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Opens {
    More,
    Maybe,
    NotMore,
    /// Nothing was accepted yet, so there is nothing to measure it by.
    First,
}

impl Change {
    /// A change from what was accepted.
    pub(crate) fn from(name: &str, before: Option<&Value>, after: Option<&Value>) -> Change {
        Change { opens: opens(name, before, after), ..Change::first(name, before, after) }
    }

    /// A setting for a computer that accepted nothing yet.
    pub(crate) fn first(name: &str, before: Option<&Value>, after: Option<&Value>) -> Change {
        let (before, after) = (before.cloned(), after.cloned());
        Change { name: name.into(), before, after, sentence: sentence(name), opens: Opens::First }
    }

    /// The line that a person reads, with `values` as the part that says what the value was and is.
    pub(crate) fn line(&self, values: &str) -> String {
        let mark = match self.opens {
            Opens::More => "OPENS MORE  ",
            Opens::Maybe => "may open more  ",
            Opens::NotMore | Opens::First => "",
        };
        // A name of other signs could read as words of pulsar: it stands in quotes, as a value does.
        let odd = self.name != CONFIG && !self.name.chars().all(|sign| sign.is_ascii_alphanumeric() || "._-".contains(sign));
        let name = if odd { shown(&self.name) } else { self.name.clone() };
        let sentence = self.sentence.unwrap_or("Pulsar has no words for this setting.");
        plain_line(&format!("{mark}{name}: {values}  # {sentence}"))
    }
}

/// What the setting decides. The test below goes through the template, so that none of it lacks one.
fn sentence(name: &str) -> Option<&'static str> {
    Some(match name {
        "environment.setup" => "The command that runs on this computer before each session.",
        "environment.setup_roles" => "Which kinds of session run the setup command first.",
        "environment.setup_reads" => "Folders of yours that the setup command may read.",
        "environment.setup_writes" => "Folders of yours that the setup command may change.",
        "environment.setup_sandbox" => "Whether the setup command is kept in a sandbox. Without one it has your whole computer.",
        "sandbox.bash_sandbox" => "Whether the commands of a session are kept in a sandbox.",
        "sandbox.allowed_domains" => "The hosts that the commands of a session can reach.",
        "sandbox.deny_read" => "What no session can read on this computer.",
        "sandbox.allow_read" => "What a session can read inside what is hidden.",
        "sandbox.allow_write" => "Folders outside its working copy that a session can change.",
        "sandbox.allow_hooks" => "An old setting that does nothing.",
        "trust.people" => "Who else gives the agents work and answers their questions.",
        "trust.control" => "Who else can start the agents and change settings from a control page.",
        "trust.bots" => "Programs that may change the default branch.",
        "identity.github_app" => "The GitHub App that the agents act as.",
        "protect.paths" => "Files that no agent may change.",
        "budget.daily_usd" => "The most that the sessions of one day may cost. Empty or 0 is no limit.",
        "budget.run_usd" => "The most that one run may cost. Empty or 0 is no limit.",
        "limits.free_gb" => "The free room on the disk below which no session starts.",
        "limits.run_gb" => "The most that one run may hold on the disk. 0 is no limit.",
        "limits.scratch_gb" => "The most that the scratch folder of one task may hold.",
        "merge.owner_merges" => "Files whose pull requests only you merge.",
        "merge.owner_branches" => "Branches that no agent merges into.",
        "review.scope" => "Whose pull requests the reviewer decides: the agents' own, or all.",
        "ci.runs_checks" => "Whether a merge waits for the checks of the CI, in place of checks that the reviewer runs.",
        "schedule.timezone" => "The time zone of the start times.",
        CONFIG => "The whole file of settings, which pulsar cannot read as settings.",
        _ if name.starts_with("checks.") && name.len() > "checks.".len() => "A check command that runs on this computer.",
        _ => return None,
    })
}

fn opens(name: &str, before: Option<&Value>, after: Option<&Value>) -> Opens {
    let texts = |value: &[&str]| Some(json!(value));
    match name {
        // A sandbox that is there unless it is switched off.
        "environment.setup_sandbox" | "sandbox.bash_sandbox" => match after {
            None | Some(Value::Bool(true)) => Opens::NotMore,
            Some(Value::Bool(false)) => Opens::More,
            Some(_) => Opens::Maybe,
        },
        // What is given: an entry more opens more.
        "environment.setup_reads"
        | "environment.setup_writes"
        | "sandbox.allowed_domains"
        | "sandbox.allow_read"
        | "sandbox.allow_write"
        | "trust.people"
        | "trust.control"
        | "trust.bots" => added(before, after, texts(&[])),
        "environment.setup_roles" => added(before, after, texts(&["code", "review"])),
        // What is held back: an entry less opens more.
        "sandbox.deny_read" => added(after, before, texts(&["~"])),
        "protect.paths" | "merge.owner_merges" | "merge.owner_branches" => added(after, before, texts(&[])),
        // A most, where 0 or nothing is no limit.
        "budget.daily_usd" | "budget.run_usd" | "limits.run_gb" => {
            let most = |value: Option<&Value>| match value {
                None => Some(f64::INFINITY),
                Some(Value::String(none)) if none.is_empty() => Some(f64::INFINITY),
                // Below 0 is not the same for each of them.
                Some(value) => value.as_f64().filter(|most| *most >= 0.0).map(|most| if most == 0.0 { f64::INFINITY } else { most }),
            };
            higher(most(before), most(after))
        }
        "limits.scratch_gb" => {
            let most = |value: Option<&Value>| value.map_or(Some(2.0), Value::as_f64);
            higher(most(before), most(after))
        }
        // A least: a lower one opens more.
        "limits.free_gb" => {
            let least = |value: Option<&Value>| value.map_or(Some(5.0), Value::as_f64);
            higher(least(after), least(before))
        }
        "review.scope" => match (before.map_or(Some("agents"), Value::as_str), after.map_or(Some("agents"), Value::as_str)) {
            (Some("agents"), Some("all")) => Opens::NotMore,
            (Some("all"), Some("agents")) => Opens::More,
            _ => Opens::Maybe,
        },
        "schedule.timezone" | "sandbox.allow_hooks" => Opens::NotMore,
        _ => Opens::Maybe,
    }
}

/// Whether `new` has an entry that `old` has not. A side that is not there counts as `usual`.
fn added(old: Option<&Value>, new: Option<&Value>, usual: Option<Value>) -> Opens {
    match (old.or(usual.as_ref()), new.or(usual.as_ref())) {
        (Some(Value::Array(old)), Some(Value::Array(new))) if new.iter().all(|one| old.contains(one)) => Opens::NotMore,
        (Some(Value::Array(_)), Some(Value::Array(_))) => Opens::More,
        _ => Opens::Maybe,
    }
}

fn higher(before: Option<f64>, after: Option<f64>) -> Opens {
    match (before, after) {
        (Some(before), Some(after)) if after > before => Opens::More,
        (Some(_), Some(_)) => Opens::NotMore,
        _ => Opens::Maybe,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The settings of the template that bind, the ones that it shows as a comment too.
    #[test]
    fn each_setting_of_the_template_has_a_sentence() {
        let template = include_str!("../../../templates/pulsar/config.toml");
        let (mut section, mut names) = (String::new(), Vec::new());
        for line in template.lines() {
            let line = line.strip_prefix("# ").unwrap_or(line);
            if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
                section = name.to_string();
            } else if let Some((key, _)) = line.split_once(" = ")
                && !key.contains(|sign: char| !(sign.is_ascii_lowercase() || sign == '_'))
            {
                names.push(format!("{section}.{key}"));
            }
        }
        assert!(names.iter().any(|name| name == "budget.run_usd") && names.len() > 25, "{names:?}");
        for name in names.iter().filter(|name| crate::consent::binds(name) && *name != "sandbox.verified") {
            assert!(sentence(name).is_some(), "{name} has no sentence");
        }
        assert!(sentence("ci.runs_checks").is_some() && sentence("sandbox.of_later").is_none() && sentence("checks.").is_none());
    }

    #[test]
    fn a_change_that_opens_more_says_so_and_a_doubt_says_that_it_may() {
        let of = |name: &str, before: Value, after: Value| {
            let there = |value: &Value| (!value.is_null()).then(|| value.clone());
            opens(name, there(&before).as_ref(), there(&after).as_ref())
        };
        let cases = [
            ("sandbox.bash_sandbox", json!(true), json!(false), Opens::More),
            ("sandbox.bash_sandbox", json!(false), json!(null), Opens::NotMore),
            ("environment.setup_sandbox", json!(null), json!("no"), Opens::Maybe),
            ("sandbox.allowed_domains", json!(["a"]), json!(["a", "b"]), Opens::More),
            ("sandbox.allowed_domains", json!(["a", "b"]), json!(["b"]), Opens::NotMore),
            ("trust.people", json!(null), json!(["bob"]), Opens::More),
            ("trust.people", json!(["bob"]), json!("eve"), Opens::Maybe),
            ("sandbox.deny_read", json!(null), json!([]), Opens::More),
            ("sandbox.deny_read", json!(["~"]), json!(null), Opens::NotMore),
            ("protect.paths", json!(["a/"]), json!(["b/"]), Opens::More),
            ("protect.paths", json!(["a/"]), json!(["a/", "b/"]), Opens::NotMore),
            ("merge.owner_branches", json!(["release"]), json!(null), Opens::More),
            ("budget.daily_usd", json!(5), json!(6), Opens::More),
            ("budget.daily_usd", json!(5), json!(0), Opens::More),
            ("budget.run_usd", json!(null), json!(5), Opens::NotMore),
            ("budget.run_usd", json!(5), json!("7"), Opens::Maybe),
            ("limits.run_gb", json!(5), json!(-1), Opens::Maybe),
            ("limits.free_gb", json!(null), json!(1), Opens::More),
            ("limits.scratch_gb", json!(null), json!(1), Opens::NotMore),
            ("review.scope", json!("all"), json!(null), Opens::More),
            ("environment.setup", json!("make"), json!("make x"), Opens::Maybe),
            ("checks.test", json!(null), json!("make"), Opens::Maybe),
            ("sandbox.of_later", json!(1), json!(0), Opens::Maybe),
        ];
        for (name, before, after, expected) in cases {
            assert_eq!(of(name, before.clone(), after.clone()), expected, "{name}: {before} -> {after}");
        }
    }
}
