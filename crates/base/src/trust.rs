//! Who is trusted, from GitHub's own author data and never from a text. Whoever cannot be determined is not trusted.
//!
//! Here is only what `pulsar status` asks. The rest comes with the crate of the guards, and this moves there.
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::repository::Clone;
use crate::text::pattern;
use crate::{Computer, Result, Table, consent, github, tables};

#[derive(Default)]
pub struct Policy {
    /// The owner of the repository, as GitHub says it.
    owner: Value,
    /// The account of this computer's own `gh` login. It opens the pull request of the collection branch.
    me: Option<u64>,
    app: String,
    /// `login` or `login:id` of each person that `[trust]` names.
    named: Vec<String>,
}

impl Policy {
    /// From the settings that this computer accepted. When these cannot be read, they name nobody.
    pub fn of(computer: &Computer, clone: &Clone) -> Result<Policy> {
        static ENTRY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9-]+(:[1-9][0-9]{0,18})?$"));
        let config: Table = consent::accepted_config(computer, clone).unwrap_or_default();
        let trust = tables::table(&config, "trust");
        let entries = ["people", "control"].iter().filter_map(|key| trust.get(*key)?.as_array()).flatten();
        let named = entries.filter_map(Value::as_str).filter(|entry| ENTRY.is_match(entry)).map(str::to_lowercase).collect();
        let app = Some(tables::text(tables::table(&config, "identity"), "github_app")).filter(|app| !app.is_empty());
        Ok(Policy {
            owner: github::ask(&clone.folder, "repos/{owner}/{repo}")?["owner"].take(),
            me: github::ask(&clone.folder, "user").ok().and_then(|me| me["id"].as_u64()),
            app: app.map(|app| format!("{app}[bot]")).unwrap_or_default(),
            named,
        })
    }

    /// Whether this account is the owner, the agents' app, or a person that `[trust]` names. An organization writes nothing itself.
    fn trusts(&self, user: &Value) -> bool {
        let Some(login) = user["login"].as_str().filter(|login| !login.is_empty()).map(str::to_lowercase) else { return false };
        match user["type"].as_str() {
            Some("Bot") => !self.app.is_empty() && login == self.app.to_lowercase(),
            Some("User") => {
                let id = user["id"].as_u64();
                let owns = self.owner["type"] == "User" && id.is_some() && id == self.owner["id"].as_u64();
                // A login can go to somebody else, and an id cannot: an entry with an id holds for that account alone.
                let is = |entry: &String| match entry.split_once(':') {
                    None => *entry == login,
                    Some((name, number)) => name == login && id.is_some_and(|id| id.to_string() == number),
                };
                owns || self.named.iter().any(is)
            }
            _ => false,
        }
    }

    /// Whether a pull request is of nobody here: its branch lies in another repository, or somebody who is not trusted opened it.
    pub fn is_strangers(&self, pull: &Value) -> bool {
        let (here, there) = (&pull["base"]["repo"]["id"], &pull["head"]["repo"]["id"]);
        let mine = self.me.is_some() && pull["user"]["id"].as_u64() == self.me;
        here.as_u64().is_none() || here != there || !mine && !self.trusts(&pull["user"])
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_pull_request_is_a_strangers_unless_github_says_otherwise() {
        let policy = Policy {
            owner: json!({"id": 1, "type": "User"}),
            me: Some(5),
            app: "pulsar-x[bot]".into(),
            named: vec!["ann".into(), "bob:2".into()],
        };
        let pull = |login: &str, id: u64, kind: &str, from: u64| {
            policy.is_strangers(&json!({"user": {"login": login, "id": id, "type": kind},
                                        "base": {"repo": {"id": 10}}, "head": {"repo": {"id": from}}}))
        };
        for (login, id, kind) in
            [("own", 1, "User"), ("Ann", 9, "User"), ("bob", 2, "User"), ("pulsar-x[bot]", 7, "Bot"), ("me", 5, "User")]
        {
            assert!(!pull(login, id, kind, 10), "{login}");
            assert!(pull(login, id, kind, 11), "{login} from a fork");
        }
        for (login, id, kind) in
            [("eve", 3, "User"), ("bob", 3, "User"), ("pulsar-x[bot]", 7, "User"), ("ann", 9, "Bot"), ("org", 1, "Organization")]
        {
            assert!(pull(login, id, kind, 10), "{login}");
        }
        assert!(policy.is_strangers(&json!({})));
    }
}
