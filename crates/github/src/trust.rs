//! Who is trusted here: the policy of this command. `guard` decides by it, for this crate as for the guards. Here is whose
//! each pull request is, as far as the lists show it.
use std::path::Path;

use base::repository::{Clone as Cached, collection};
use base::{Computer, Result, Table, consent, fail, tables};
use guard::trust::{self as guards, Account, Standing, is_work};
use serde::Deserialize;
use serde_json::Value;

use crate::data::{Comment, Pull};
use crate::{Asks, Gh, Session};

/// How a list names it.
pub fn word(standing: Standing) -> &'static str {
    match standing {
        Standing::Owner => "owner",
        Standing::Person => "person",
        Standing::Agents => "agents",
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

#[derive(Default)]
pub struct Policy {
    /// The part that decides who is trusted.
    pub trust: guards::Policy,
    /// The same with those people alone who may control pulsar.
    control: guards::Policy,
    /// The reviewer decides the pull requests of people too.
    reviews_all: bool,
}

impl Policy {
    /// The one of this command: the session's, which the runner wrote, else that of the settings that this computer accepted.
    pub fn here(computer: &Computer, gh: &Gh, session: Option<&Session>) -> Result<Policy> {
        match session {
            Some(session) => Policy::of(gh, &session.read()?),
            None => Policy::accepted(computer, gh, &Cached::of_checkout(computer, Path::new("."))?),
        }
    }

    /// From the settings that this computer accepted. When these cannot be read, they name nobody.
    pub fn accepted(computer: &Computer, gh: &Gh, clone: &Cached) -> Result<Policy> {
        let config = consent::accepted_config(computer, clone).unwrap_or_default();
        let app = tables::text(tables::table(&config, "identity"), "github_app");
        let app = if app.is_empty() { String::new() } else { format!("{app}[bot]") };
        Policy::by_settings(gh, &config, &app, gh.me().ok().and_then(|me| me.id).unwrap_or(0))
    }

    /// From these settings. `app` is the login of the agents' app, and `me` the account of this computer's own `gh` login, 0 when
    /// GitHub did not say.
    pub fn by_settings(github: &impl Asks, config: &Table, app: &str, me: u64) -> Result<Policy> {
        let list = |key: &str| -> Vec<String> {
            let found = tables::table(config, "trust").get(key).and_then(Value::as_array);
            found.into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
        };
        let scope = tables::text(tables::table(config, "review"), "scope").into();
        Policy::of(github, &Named { people: list("people"), control: list("control"), app: app.into(), me, scope })
    }

    fn of(github: &impl Asks, named: &Named) -> Result<Policy> {
        #[derive(Deserialize)]
        struct Owned {
            owner: Account,
        }
        let owner = github.get::<Owned>("")?.owner;
        if owner.login.is_empty() {
            return fail("GitHub did not say who owns the repository");
        }
        Ok(Policy::by(named, owner))
    }

    fn by(named: &Named, owner: Account) -> Policy {
        let people = named.people.iter().chain(&named.control).map(String::as_str);
        Policy {
            control: guards::Policy::new(owner.clone(), "", named.control.iter().map(String::as_str), None),
            trust: guards::Policy::new(owner, &named.app, people, Some(named.me)),
            reviews_all: named.scope == "all",
        }
    }

    /// What this account is here, None for everybody else.
    pub fn standing(&self, user: Option<&Account>) -> Option<Standing> {
        self.trust.standing(user?)
    }

    /// Whether an issue of this account is work for the agents.
    pub fn trusts(&self, user: Option<&Account>) -> bool {
        self.standing(user).is_some()
    }

    /// Whether a comment of this account answers a question of the agents.
    pub fn may_answer(&self, user: Option<&Account>) -> bool {
        matches!(self.standing(user), Some(Standing::Owner | Standing::Person))
    }

    /// Whether pulsar does what this account asks for on the control page: a start, a pause, a setting, a milestone.
    pub fn may_control(&self, user: &Account) -> bool {
        self.control.standing(user).is_some()
    }

    /// Whether the agents wrote this comment.
    pub fn is_record(&self, comment: &Comment) -> bool {
        comment.user.as_ref().is_some_and(|user| self.trust.is_record(user, comment.text()))
    }

    pub fn whose(&self, pull: &Pull) -> Whose {
        let [here, there] = [&pull.base, &pull.head].map(|side| side.repo.as_ref().map(|repo| repo.id));
        let nobody = Account::default();
        let author = pull.user.as_ref().unwrap_or(&nobody);
        if let Some(why) = self.trust.strange_between(here, there, author) {
            return Whose::Strangers(why);
        }
        let standing = self.trust.standing(author);
        match standing {
            _ if collection(&pull.head.branch) && (self.trust.is_me(author) || standing == Some(Standing::Owner)) => Whose::Collection,
            Some(Standing::Agents) if is_work(&pull.head.branch) => Whose::Agent,
            Some(Standing::Agents) => Whose::Stray,
            _ => Whose::Person,
        }
    }

    /// Whether the reviewer decides this pull request.
    pub fn is_reviewed(&self, whose: Whose) -> bool {
        whose == Whose::Agent || whose == Whose::Person && self.reviews_all
    }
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
    /// Nobody's here, and why: nothing of pulsar takes it.
    Strangers(&'static str),
}

impl Whose {
    /// Why nothing of pulsar takes it, None for all others.
    pub fn strange(self) -> Option<&'static str> {
        if let Whose::Strangers(why) = self { Some(why) } else { None }
    }
}

/// A policy for the tests of this crate.
#[cfg(test)]
pub(crate) fn sample() -> Policy {
    let named = serde_json::json!({"people": ["ann", "bob:2"], "control": ["Cay"], "app": "pulsar-x[bot]", "me": 5});
    let owner = Account { login: "own".into(), id: Some(1), kind: "User".into() };
    Policy::by(&crate::data::read(named, "a test").expect("the names"), owner)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::data;

    #[test]
    fn the_names_of_both_lists_count_and_only_a_person_answers() {
        let policy = sample();
        let user = |login: &str, id: u64, kind: &str| Account { login: login.into(), id: Some(id), kind: kind.into() };
        for (who, answers) in [
            (user("own", 1, "User"), true),
            (user("Ann", 9, "User"), true),
            (user("bob", 2, "User"), true),
            (user("cay", 4, "User"), true),
            (user("pulsar-x[bot]", 7, "Bot"), false),
        ] {
            assert_eq!((policy.trusts(Some(&who)), policy.may_answer(Some(&who))), (true, answers), "{who:?}");
        }
        let controls = [("own", 1, "User", true), ("cay", 4, "User", true), ("ann", 9, "User", false), ("pulsar-x[bot]", 7, "Bot", false)];
        for (login, id, kind, may) in controls {
            assert_eq!(policy.may_control(&user(login, id, kind)), may, "{login}");
        }
        assert!(!policy.may_control(&user("own", 3, "User")) && !policy.may_control(&Account::default()));
        for who in [Some(user("bob", 3, "User")), Some(user("eve", 3, "User")), Some(Account::default()), None] {
            assert!(!policy.trusts(who.as_ref()) && !policy.may_answer(who.as_ref()), "{who:?}");
        }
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
        let strange = |whose: Whose| whose.strange().unwrap_or("");
        assert!(
            strange(whose(app, work, json!({"id": 11}))).contains("a fork") && strange(whose(app, work, Value::Null)).contains("a fork")
        );
        assert_eq!(whose(app, "agents/pulsar/main", here()), Whose::Stray);
        for branch in [work, "agents/pulsar/main"] {
            assert!(strange(whose(eve, branch, here())).contains("not trusted"), "{branch}");
        }
        assert_eq!(whose(me, "agents/pulsar/main", here()), Whose::Collection);
        assert_eq!(whose(owner, "agents/pulsar/main", here()), Whose::Collection);
        assert_eq!(whose(owner, "topic", here()), Whose::Person);
    }

    /// Anybody who may write to the repository can make a branch of the collected work. A person who is trusted to write issues
    /// is not the owner.
    #[test]
    fn a_trusted_persons_branch_of_the_collected_work_is_no_collection() {
        let policy = sample();
        for branch in ["agents/pulsar/main", "agents/pulsar/next"] {
            for (login, id, kind, is) in [("ann", 9, "User", Whose::Person), ("pulsar-x[bot]", 7, "Bot", Whose::Stray)] {
                let pull = json!({"number": 1, "node_id": "P", "title": "x", "user": {"login": login, "id": id, "type": kind},
                                  "head": {"ref": branch, "sha": "a", "repo": {"id": 10}}, "base": {"ref": "main", "repo": {"id": 10}}});
                assert_eq!(policy.whose(&data::read(pull, "a test").expect("a pull request")), is, "{login} {branch}");
            }
        }
    }
}
