//! The files that pulsar gives a repository, and what earlier versions of them looked like.
use std::collections::BTreeMap;
use std::sync::LazyLock;

use ring::digest::{SHA256, digest};
use serde::Deserialize;

pub struct Template {
    /// Its name in `templates/`.
    pub name: &'static str,
    /// Its place in a repository.
    pub target: &'static str,
    pub text: &'static str,
    /// Whether the file is the repository's own content, which a template only starts.
    pub own: bool,
}

/// It holds `version = "<version of pulsar>"`.
pub const CONFIG: &Template = &Template {
    name: "pulsar/config.toml",
    target: base::repository::CONFIG,
    text: include_str!("../../../templates/pulsar/config.toml"),
    own: true,
};
pub const RULES: &Template = &Template {
    name: "PROJECT_RULES.md",
    target: ".skills/pulsar/RULES.md",
    text: include_str!("../../../templates/PROJECT_RULES.md"),
    own: true,
};
/// It passes the owner's own pull requests, and only the copy on the default branch runs.
pub const WORKFLOW: &Template = &Template {
    name: "github/workflows/pulsar-owner.yml",
    target: ".github/workflows/pulsar-owner.yml",
    text: include_str!("../../../templates/github/workflows/pulsar-owner.yml"),
    own: false,
};
/// The files that are pulsar's as a whole.
pub const FILES: [&Template; 3] = [CONFIG, RULES, WORKFLOW];

/// A section of a file that is shared with other tools, by its heading.
pub const SECTION: &Template =
    &Template { name: "CLAUDE.section.md", target: "CLAUDE.md", text: include_str!("../../../templates/CLAUDE.section.md"), own: false };
pub const HEADING: &str = "## pulsar";

/// What earlier versions wrote, by hash.
#[derive(Deserialize)]
struct Lock {
    /// The name of a template to its texts.
    files: BTreeMap<String, Vec<String>>,
    /// The number of a rule to its rows in the `RULES.md` of before 0.3.19.
    rows: BTreeMap<String, Vec<String>>,
}

static LOCK: LazyLock<Lock> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../templates.lock.json")).expect("the program's own templates.lock.json"));

pub fn mark(text: &str) -> String {
    digest(&SHA256, text.as_bytes()).as_ref().iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

fn knows(known: &BTreeMap<String, Vec<String>>, name: &str, text: &str) -> bool {
    known.get(name).is_some_and(|marks| marks.contains(&mark(text)))
}

/// Whether some version of pulsar wrote this text of a template, so that nobody changed it.
pub fn untouched(template: &Template, text: &str) -> bool {
    knows(&LOCK.files, template.name, text)
}

/// Whether some version of pulsar wrote this row of the rule with this number.
pub fn known_rule(number: &str, row: &str) -> bool {
    knows(&LOCK.rows, number, row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_knows_the_templates_of_today() {
        for template in [WORKFLOW, SECTION] {
            let (name, today) = (template.name, mark(template.text));
            let why = "or the next version takes an untouched file for a changed one";
            assert!(untouched(template, template.text), "{name} changed: add \"{today}\" to it in templates.lock.json, {why}");
        }
    }
}
