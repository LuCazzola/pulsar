//! The labels that a repository uses for the states of a task.
use std::collections::BTreeMap;
use std::path::Path;

use base::lines::{AZIMUTH, WORK_STATES};
use base::repository::Clone as Cached;
use base::{Result, Table, files, tables};

const FILE: &str = ".skills/azimuth/azimuth.toml";

/// `[labels]` of the repository's `azimuth.toml`, None without that file.
pub struct Labels(Option<Table>);

impl Labels {
    pub fn of(checkout: &Path) -> Result<Labels> {
        Ok(Labels::in_text(files::text(&checkout.join(FILE))?))
    }

    /// As the default branch has them. The files of the cache clone can be old.
    pub fn at_default(clone: &Cached) -> Result<Labels> {
        Ok(Labels::in_text(clone.text(FILE)?))
    }

    fn in_text(text: Option<String>) -> Labels {
        Labels(text.map(|text| tables::table(&tables::parse(&text).unwrap_or_default(), "labels").clone()))
    }

    /// As the runner noted them for a session. A repository without names of its own has none there.
    pub fn noted(names: &BTreeMap<String, String>) -> Labels {
        Labels((!names.is_empty()).then(|| names.iter().map(|(state, label)| (state.clone(), label.clone().into())).collect()))
    }

    /// The label of a state: the name that the repository gives it, else that of azimuth, else that of the state.
    pub fn name(&self, state: &str) -> String {
        let Some(table) = &self.0 else { return state.into() };
        match tables::text(table, state) {
            "" if state == AZIMUTH.0 => AZIMUTH.1.into(),
            "" => state.into(),
            named => named.into(),
        }
    }

    /// The labels of an issue with those of its states taken out, and the one of `state` put in.
    pub fn moved(&self, now: &[&str], state: &str) -> Vec<String> {
        let states = WORK_STATES.iter().chain(&["needs-triage"]);
        let ours: Vec<String> = states.flat_map(|state| [(*state).to_string(), self.name(state)]).collect();
        let others = now.iter().filter(|name| !ours.iter().any(|our| our == *name)).map(|name| (*name).to_string());
        others.chain([self.name(state)]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_names_its_own_labels() {
        assert_eq!(Labels(None).moved(&["bug", "blocked"], "ready-for-human"), ["bug", "ready-for-human"]);
        let named = Labels(Some(tables::parse("blocked = 'waits'").expect("TOML")));
        assert_eq!(named.moved(&["waits", "blocked", "bug"], "ready-for-human"), ["bug", "needs-human"]);
        assert_eq!(named.moved(&["bug"], "blocked"), ["bug", "waits"]);
    }
}
