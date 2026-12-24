//! The environment of a session: what the person's shell knows of other services is not for an agent.
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::sync::LazyLock;

use base::Routine;
use base::text::pattern;
use regex::Regex;

/// Variables with no secret in them. It is made in one way only, so nothing that was not looked at reaches a session.
#[derive(Debug, Clone)]
pub struct Environment(BTreeMap<OsString, OsString>);

/// What git may not do in a folder that a session wrote. The coding agent and its hooks run git there outside the sandbox:
/// a repository in it names no program that git starts, also not through `git status`, which looks into a repository on the
/// list of files too.
const GIT: [(&str, &str); 3] = [("core.fsmonitor", "false"), ("diff.ignoreSubmodules", "all"), ("status.submoduleSummary", "false")];

/// Whether a variable can hold a secret, or leads to one.
fn is_secret(name: &str) -> bool {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        pattern(concat!(
            r"(?i)(PASSWORD|PASSWD|SSHPASS|_PWD)$|^(BW|OP)_SESSION|^(AWS|AZURE)_|_AUTH_SOCK$",
            r"|(^|_)(TOKEN|SECRETS?|PASSWORD|PASSWD|PASSPHRASE|PASS|KEY|APIKEY|CREDENTIALS?|PAT|DSN)(_|$)",
            r"|^(DATABASE_URL|DOCKER_HOST|GPG_AGENT_INFO|GH_CONFIG_DIR)$",
        ))
    });
    SECRET.is_match(name) && !name.starts_with("PULSAR_") && !name.starts_with("GIT_CONFIG_")
}

impl Environment {
    /// Of these variables, those that are no secret. A name that is no text cannot be judged, so it stays out.
    pub fn clean(of: impl IntoIterator<Item = (OsString, OsString)>) -> Environment {
        let good = |name: &str| !is_secret(name) && name != "PULSAR_HUMAN";
        Environment(of.into_iter().filter(|(name, _)| name.to_str().is_some_and(good)).collect())
    }

    /// That of this process, cleaned.
    pub fn here() -> Environment {
        Environment::clean(std::env::vars_os())
    }

    /// For a session of this agent: with its name, its role, and the branch that its work goes to.
    pub fn for_session(mut self, routine: &Routine) -> Environment {
        let can = Some(routine.text("can")).filter(|can| !can.is_empty()).unwrap_or("code");
        self.set("PULSAR_AGENT", routine.agent().unwrap_or(""));
        self.set("PULSAR_CAN", can);
        self.set("PULSAR_TARGET", routine.text("target"));
        let given: usize = self.get("GIT_CONFIG_COUNT").and_then(OsStr::to_str).and_then(|count| count.parse().ok()).unwrap_or(0);
        for (at, (key, value)) in (given..).zip(GIT) {
            self.set(&format!("GIT_CONFIG_KEY_{at}"), key);
            self.set(&format!("GIT_CONFIG_VALUE_{at}"), value);
        }
        self.set("GIT_CONFIG_COUNT", (given + GIT.len()).to_string());
        self.set("GIT_NO_LAZY_FETCH", "1"); // git fetches nothing by itself
        self
    }

    pub fn get(&self, name: &str) -> Option<&OsStr> {
        self.0.get(OsStr::new(name)).map(OsString::as_os_str)
    }

    /// The role of the session.
    pub fn role(&self) -> &str {
        self.get("PULSAR_CAN").and_then(OsStr::to_str).unwrap_or("")
    }

    /// The folders of its programs.
    pub fn path(&self) -> &OsStr {
        self.get("PATH").unwrap_or_default()
    }

    pub fn set(&mut self, name: &str, value: impl Into<OsString>) {
        self.0.insert(name.into(), value.into());
    }

    /// Without the variables that `is` names.
    pub fn without(mut self, is: impl Fn(&str) -> bool) -> Environment {
        self.0.retain(|name, _| !name.to_str().is_some_and(&is));
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = (&OsString, &OsString)> {
        self.0.iter()
    }
}

#[cfg(test)]
mod tests {
    use base::Table;
    use serde_json::json;

    use super::*;

    #[test]
    fn no_secret_and_no_login_of_the_person_reaches_a_session() {
        let secrets = "GH_TOKEN GITHUB_TOKEN GH_ENTERPRISE_TOKEN GH_CONFIG_DIR NPM_TOKEN OPENAI_API_KEY ANTHROPIC_API_KEY MY_PASSWORD \
                       db_passwd AWS_PROFILE SSH_AUTH_SOCK SENTRY_DSN DATABASE_URL BW_SESSION OAUTH_CREDENTIALS PULSAR_HUMAN";
        let plain = "PATH HOME LANG PULSAR_HOME GIT_CONFIG_KEY_0 KEYBOARD PASSENGER";
        let both = secrets.split(' ').chain(plain.split(' ')).filter(|name| !name.is_empty());
        let env = Environment::clean(both.map(|name| (name.into(), "x".into())));
        let there: Vec<String> = env.iter().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
        let mut wanted: Vec<&str> = plain.split(' ').collect();
        wanted.sort_unstable();
        assert_eq!(there, wanted);
    }

    #[test]
    fn a_session_knows_its_role_and_its_git_starts_no_program() {
        let agent = json!({"id": "demo-ann", "repo": "demo", "agent": "ann", "can": "review", "target": "agents/pulsar/main"});
        let table: Table = agent.as_object().cloned().expect("a table");
        let own = [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "a.b"), ("GIT_CONFIG_VALUE_0", "c")];
        let env = Environment::clean(own.map(|(name, value)| (name.into(), value.into()))).for_session(&Routine(table));
        let has = |name: &str| env.get(name).and_then(OsStr::to_str).unwrap_or("");
        assert_eq!((has("PULSAR_AGENT"), env.role(), has("PULSAR_TARGET")), ("ann", "review", "agents/pulsar/main"));
        assert_eq!((has("GIT_CONFIG_COUNT"), has("GIT_CONFIG_KEY_0"), has("GIT_CONFIG_KEY_1")), ("4", "a.b", "core.fsmonitor"));
        assert_eq!(Environment::clean([]).for_session(&Routine::default()).role(), "code");
    }
}
