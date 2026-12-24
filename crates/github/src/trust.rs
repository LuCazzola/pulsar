//! Who is trusted, and whose a pull request is, from GitHub's own author data and never from a text. Whoever cannot be
//! determined is not trusted.
//!
//! This is the least that the commands need. The crate of the guards decides it for all, once it is there (#34).
use std::path::Path;
use std::sync::LazyLock;

use base::repository::{Clone as Cached, collection};
use base::text::pattern;
use base::{Computer, Result, consent, tables};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::data::{Comment, Pull, User};
use crate::{Gh, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Owner,
    /// A person whom `[trust]` names.
    Person,
    /// The agents' app. It is trusted with work, and never answers for a person.
    Agents,
}

impl Standing {
    pub fn word(self) -> &'static str {
        match self {
            Standing::Owner => "owner",
            Standing::Person => "person",
            Standing::Agents => "agents",
        }
    }
}

/// `[trust]` and the app, as the runner noted them for a session, or as the accepted settings have them.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Named {
    people: Vec<String>,
    control: Vec<String>,
    /// The login of the app, with `[bot]`.
    app: String,
    /// The account of this computer's own `gh` login, 0 when GitHub did not say.
    me: u64,
    scope: String,
}

pub struct Policy {
    /// The owner of the repository, as GitHub says it.
    pub owner: User,
    named: Named,
}

impl Policy {
    /// The one of this command: the session's, which the runner wrote, else that of the settings that this computer accepted.
    pub fn here(computer: &Computer, gh: &Gh, session: Option<&Session>) -> Result<Policy> {
        match session {
            Some(session) => Policy::of(gh, session.read()?),
            None => Policy::accepted(computer, gh, &Cached::of_checkout(computer, Path::new("."))?),
        }
    }

    /// From the settings that this computer accepted. When these cannot be read, they name nobody.
    pub fn accepted(computer: &Computer, gh: &Gh, clone: &Cached) -> Result<Policy> {
        let config = consent::accepted_config(computer, clone).unwrap_or_default();
        let list = |key: &str| -> Vec<String> {
            let found = tables::table(&config, "trust").get(key).and_then(Value::as_array);
            found.into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
        };
        let app = tables::text(tables::table(&config, "identity"), "github_app");
        let named = Named {
            people: list("people"),
            control: list("control"),
            app: if app.is_empty() { String::new() } else { format!("{app}[bot]") },
            me: gh.me().ok().and_then(|me| me.id).unwrap_or(0),
            scope: tables::text(tables::table(&config, "review"), "scope").into(),
        };
        Policy::of(gh, named)
    }

    fn of(gh: &Gh, mut named: Named) -> Result<Policy> {
        #[derive(Deserialize)]
        struct Owned {
            owner: User,
        }
        static ENTRY: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[A-Za-z0-9-]+(:[1-9][0-9]{0,18})?$"));
        for list in [&mut named.people, &mut named.control] {
            list.retain(|entry| ENTRY.is_match(entry));
        }
        Ok(Policy { owner: gh.get::<Owned>("")?.owner, named })
    }

    /// What this account is here, None for everybody else. An organization writes nothing itself.
    pub fn standing(&self, user: Option<&User>) -> Option<Standing> {
        let user = user.filter(|user| !user.login.is_empty())?;
        if user.kind == "Bot" {
            let ours = !self.named.app.is_empty() && user.login.eq_ignore_ascii_case(&self.named.app);
            return ours.then_some(Standing::Agents);
        }
        if user.kind != "User" {
            return None;
        }
        if self.owner.kind == "User" && user.id.is_some() && user.id == self.owner.id {
            return Some(Standing::Owner);
        }
        // A login can go to somebody else, and an id cannot: an entry with an id holds for that account alone.
        let is = |entry: &String| match entry.split_once(':') {
            None => user.login.eq_ignore_ascii_case(entry),
            Some((login, id)) => user.login.eq_ignore_ascii_case(login) && user.id.is_some_and(|its| its.to_string() == id),
        };
        self.named.people.iter().chain(&self.named.control).any(is).then_some(Standing::Person)
    }

    /// Whether an issue of this account is work for the agents.
    pub fn trusts(&self, user: Option<&User>) -> bool {
        self.standing(user).is_some()
    }

    /// Whether a comment of this account answers a question of the agents.
    pub fn may_answer(&self, user: Option<&User>) -> bool {
        matches!(self.standing(user), Some(Standing::Owner | Standing::Person))
    }

    /// Whether the agents wrote this comment. One from before the app has the owner's login, and so has one of azimuth's
    /// scripts that the owner ran: there its first line tells.
    pub fn is_record(&self, comment: &Comment) -> bool {
        static LINE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*(\*\*[\w .-]+\*\* · |\*\*Verified:\*\*|Blocked by #\d)"));
        match self.standing(comment.user.as_ref()) {
            Some(Standing::Agents) => true,
            Some(Standing::Owner) => LINE.is_match(comment.text()),
            _ => false,
        }
    }

    pub fn whose(&self, pull: &Pull) -> Whose {
        let [here, there] = [&pull.base, &pull.head].map(|side| side.repo.as_ref().map(|repo| repo.id));
        if here.is_none() || here != there {
            return Whose::Fork;
        }
        let user = pull.user.as_ref();
        let (standing, mine) = (self.standing(user), self.named.me != 0 && user.and_then(|user| user.id) == Some(self.named.me));
        match standing {
            None if !mine => Whose::Stranger,
            _ if collection(&pull.head.branch) && (mine || standing == Some(Standing::Owner)) => Whose::Collection,
            Some(Standing::Agents) if is_work_branch(&pull.head.branch) => Whose::Agent,
            Some(Standing::Agents) => Whose::Stray,
            _ => Whose::Person,
        }
    }

    /// Whether the reviewer decides this pull request.
    pub fn is_reviewed(&self, whose: Whose) -> bool {
        whose == Whose::Agent || whose == Whose::Person && self.named.scope == "all"
    }
}

/// An agent's own branch: `agents/pulsar/<agent>/<name>`, or one that a coding agent names by itself.
fn is_work_branch(name: &str) -> bool {
    name.starts_with(base::claude_code::BRANCHES) || name.strip_prefix("agents/pulsar/").is_some_and(|rest| rest.contains('/'))
}

/// Whose a pull request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Agent,
    /// The agents' work on its way to the default branch. The owner or this computer's own login opened it: everybody who
    /// can push can make such a branch.
    Collection,
    Person,
    /// The app's, on a branch where no agent works.
    Stray,
    /// Its branch lies in another repository, whatever its name, or cannot be read.
    Fork,
    /// Somebody who is not trusted opened it, between two branches that were there.
    Stranger,
}

impl Whose {
    /// Why nothing of pulsar takes it, None for all others.
    pub fn strange(self) -> Option<&'static str> {
        match self {
            Whose::Fork => Some("comes from a fork or another repository, whatever its branch is called"),
            Whose::Stranger => Some("was opened by somebody who is not trusted here"),
            _ => None,
        }
    }
}

/// A policy for the tests of this crate.
#[cfg(test)]
pub(crate) fn sample() -> Policy {
    let named = serde_json::json!({"people": ["ann", "bob:2"], "control": ["Cay"], "app": "pulsar-x[bot]", "me": 5});
    let owner = User { login: "own".into(), id: Some(1), kind: "User".into() };
    Policy { owner, named: crate::data::read(named, "a test").expect("a policy") }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::data;

    fn user(login: &str, id: u64, kind: &str) -> User {
        User { login: login.into(), id: Some(id), kind: kind.into() }
    }

    #[test]
    fn an_account_is_known_by_its_number_and_its_kind() {
        let mut policy = sample();
        let table = [
            (user("renamed", 1, "User"), Some(Standing::Owner)),
            (user("own", 9, "User"), None),
            (user("Ann", 9, "User"), Some(Standing::Person)),
            (user("ann", 9, "Bot"), None),
            (user("bob", 2, "User"), Some(Standing::Person)),
            (user("bob", 3, "User"), None),
            (user("cay", 4, "User"), Some(Standing::Person)),
            (user("pulsar-x[bot]", 7, "Bot"), Some(Standing::Agents)),
            (user("pulsar-x[bot]", 7, "User"), None),
            (user("own", 1, "Organization"), None),
            (user("own", 1, ""), None),
        ];
        for (who, standing) in table {
            assert_eq!(policy.standing(Some(&who)), standing, "{who:?}");
        }
        assert_eq!(policy.standing(None), None);
        assert!(!policy.may_answer(Some(&user("pulsar-x[bot]", 7, "Bot"))));
        policy.owner.kind = "Organization".into();
        assert_eq!(policy.standing(Some(&user("own", 1, "User"))), None);
    }

    #[test]
    fn a_pull_request_is_known_by_its_repository_its_author_and_its_branch() {
        let policy = sample();
        let whose = |who: (&str, u64, &str), branch: &str, from: Value| {
            let pull = json!({"number": 1, "node_id": "P", "title": "x", "user": {"login": who.0, "id": who.1, "type": who.2},
                              "head": {"ref": branch, "sha": "a", "repo": from}, "base": {"ref": "main", "repo": {"id": 10}}});
            policy.whose(&data::read(pull, "a test").expect("a pull request"))
        };
        let (app, owner, eve, me) = (("pulsar-x[bot]", 7, "Bot"), ("own", 1, "User"), ("eve", 3, "User"), ("me", 5, "User"));
        let (work, here) = ("agents/pulsar/builder/issue-1", || json!({"id": 10}));
        assert_eq!(whose(app, work, here()), Whose::Agent);
        assert_eq!(whose(app, work, json!({"id": 11})), Whose::Fork);
        assert_eq!(whose(app, work, Value::Null), Whose::Fork);
        assert_eq!(whose(app, "agents/pulsar/main", here()), Whose::Stray);
        assert_eq!(whose(eve, work, here()), Whose::Stranger);
        assert_eq!(whose(eve, "agents/pulsar/main", here()), Whose::Stranger);
        assert_eq!(whose(me, "agents/pulsar/main", here()), Whose::Collection);
        assert_eq!(whose(owner, "agents/pulsar/main", here()), Whose::Collection);
        assert_eq!(whose(owner, "topic", here()), Whose::Person);
    }
}
