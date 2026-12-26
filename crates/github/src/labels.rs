//! The labels that a repository uses for the states of a task.
use std::collections::BTreeMap;
use std::path::Path;

use base::lines::{AZIMUTH, WORK_STATES};
use base::{Result, Table, files, tables};

/// `[labels]` of the repository's `azimuth.toml`, None without that file.
pub struct Labels(Option<Table>);

impl Labels {
    pub fn of(checkout: &Path) -> Result<Labels> {
        let text = files::text(&checkout.join(".skills/azimuth/azimuth.toml"))?;
        Ok(Labels(text.map(|text| tables::table(&tables::parse(&text).unwrap_or_default(), "labels").clone())))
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
        let mut labels = self.cleared(now);
        labels.push(self.name(state));
        labels
    }

    /// The labels of an issue without those of its states.
    pub fn cleared(&self, now: &[&str]) -> Vec<String> {
        let states = WORK_STATES.iter().chain(&["needs-triage"]);
        let ours: Vec<String> = states.flat_map(|state| [(*state).to_string(), self.name(state)]).collect();
        now.iter().filter(|name| !ours.iter().any(|our| our == *name)).map(|name| (*name).to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_names_its_own_labels() {
        let noted =
            |all: &[(&str, &str)]| Labels::noted(&all.iter().map(|(state, label)| (state.to_string(), label.to_string())).collect());
        assert_eq!(noted(&[]).name("ready-for-human"), "ready-for-human");
        assert_eq!(noted(&[("blocked", "waits")]).moved(&["bug", "waits"], "in-progress"), ["bug", "in-progress"]);
        assert_eq!(Labels(None).moved(&["bug", "blocked"], "ready-for-human"), ["bug", "ready-for-human"]);
        let named = Labels(Some(tables::parse("blocked = 'waits'").expect("TOML")));
        assert_eq!(named.moved(&["waits", "blocked", "bug"], "ready-for-human"), ["bug", "needs-human"]);
        assert_eq!(named.moved(&["bug"], "blocked"), ["bug", "waits"]);
    }
}
