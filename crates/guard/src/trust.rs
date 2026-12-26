//! Who is trusted, and whose a pull request is. Every other part of pulsar asks here.
//!
//! On a public repository anyone can open an issue, write a comment or send a pull request from a fork. Who wrote a text comes
//! from GitHub's own author data, never from the text. Whoever cannot be determined is not trusted.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::note::Note;
use crate::writing::is_header;
use crate::{GitHub, Refused, Result, pattern};

/// Every branch of pulsar is under it.
const PREFIX: &str = "agents/pulsar/";

/// An account, as GitHub names it. A field that GitHub left out is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    #[serde(default, deserialize_with = "or_empty")]
    pub login: String,
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default, rename = "type", deserialize_with = "or_empty")]
    pub kind: String,
}

fn or_empty<'de, D: serde::Deserializer<'de>>(from: D) -> std::result::Result<String, D::Error> {
    Ok(Option::deserialize(from)?.unwrap_or_default())
}

impl Account {
    /// The `user` object of an answer.
    pub fn of(user: &Value) -> Account {
        let text = |key: &str| user[key].as_str().unwrap_or("").to_string();
        Account { login: text("login"), id: user["id"].as_u64(), kind: text("type") }
    }

    /// The same from an answer in GraphQL, which writes the login of a program without `[bot]`. A person can have that very name.
    pub fn in_graphql(who: &Value) -> Account {
        let kind = who["__typename"].as_str().unwrap_or("");
        let login = who["login"].as_str().unwrap_or("somebody");
        let login = if kind == "Bot" { format!("{}[bot]", login.trim_end_matches("[bot]")) } else { login.to_string() };
        Account { login, id: who["databaseId"].as_u64(), kind: kind.into() }
    }

    fn is_program(&self) -> bool {
        self.kind == "Bot" || self.login.ends_with("[bot]")
    }

    /// Whether both are one account, by login: an answer in GraphQL has no id of a program.
    pub fn is(&self, other: &Account) -> bool {
        let name = |account: &Account| account.login.to_lowercase().trim_end_matches("[bot]").to_string();
        name(self) == name(other) && self.is_program() == other.is_program()
    }
}

/// Why an account is trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Owner,
    Agents,
    /// Named in `[trust]`.
    Person,
}

/// Whom a repository trusts.
#[derive(Debug, Default)]
pub struct Policy {
    owner: Account,
    app: String,
    people: Vec<String>,
    me: Option<u64>,
}

impl Policy {
    /// `people` are the entries of `[trust] people` and `control`: `login` or `login:id`. One of another form trusts nobody.
    /// `me` is the account of this computer's own `gh` login, which opens the pull request of the collection branch.
    pub fn new<'a>(owner: Account, app: &str, people: impl IntoIterator<Item = &'a str>, me: Option<u64>) -> Policy {
        let people = people.into_iter().map(str::to_lowercase).filter(|one| names_a_person(one)).collect();
        Policy { owner, app: app.to_lowercase(), people, me: me.filter(|id| *id != 0) }
    }

    /// That of a session. The owner comes from GitHub.
    pub fn of(note: &Note, owner: Account) -> Policy {
        Policy::new(owner, &note.app, note.people.iter().chain(&note.control).map(String::as_str), Some(note.me))
    }

    /// Why this account is trusted, or None. An organization writes nothing itself, so there only the people named are.
    pub fn standing(&self, who: &Account) -> Option<Standing> {
        let login = who.login.to_lowercase();
        let named = |entry: &String| is_named(entry, &login, who.id);
        match who.kind.as_str() {
            _ if login.is_empty() => None,
            "Bot" => (!self.app.is_empty() && login == self.app).then_some(Standing::Agents),
            "User" if self.owner.kind == "User" && who.id.is_some() && who.id == self.owner.id => Some(Standing::Owner),
            "User" => self.people.iter().any(named).then_some(Standing::Person),
            _ => None,
        }
    }

    /// Why a pull request is of nobody here, or None. GitHub's data tells it, and never the name of its branch.
    pub fn strange(&self, pull: &Value) -> Option<&'static str> {
        let repository = |side: &str| pull[side]["repo"]["id"].as_u64();
        self.strange_between(repository("base"), repository("head"), &Account::of(&pull["user"]))
    }

    /// The same from what was read already: the repository it goes to, the one it comes from, and its author.
    pub fn strange_between(&self, here: Option<u64>, there: Option<u64>, author: &Account) -> Option<&'static str> {
        if here.is_none() || here != there {
            return Some("comes from a fork or another repository, whatever its branch is called");
        }
        // In a public repository everybody can open one between two branches that are there already.
        (!self.is_me(author) && self.standing(author).is_none()).then_some("was opened by somebody who is not trusted here")
    }

    /// The owner of the repository, as GitHub says it.
    pub fn owner(&self) -> &Account {
        &self.owner
    }

    /// Whether this is the account of this computer's own `gh` login.
    pub fn is_me(&self, who: &Account) -> bool {
        who.id.is_some() && who.id == self.me
    }

    /// Whether the agents wrote this comment. A script of azimuth that the owner ran writes under the owner's login: there the
    /// first line tells.
    pub fn is_record(&self, who: &Account, text: &str) -> bool {
        match self.standing(who) {
            Some(Standing::Agents) => true,
            Some(Standing::Owner) => is_header(text.trim_start()) || pattern!(r"^\s*(\*\*Verified:\*\*|Blocked by #\d)").is_match(text),
            _ => false,
        }
    }

    /// Who wrote in an issue or a pull request besides its author.
    pub fn changed_by(&self, github: &dyn GitHub, found: &Value) -> Result<Changed> {
        let author = Account::of(&found["user"]);
        let one = Written { number: found["number"].as_u64().unwrap_or(0), id: found["node_id"].as_str().unwrap_or(""), author: &author };
        let mut changed = self.each_changed_by(github, &[one]).map_err(Refused::unchecked)?;
        changed.pop().ok_or_else(|| Refused::unchecked("GitHub did not say who wrote it"))
    }

    /// The same for many, in their order, with few questions to GitHub. The fault is a reason, and then nothing is known of any.
    ///
    /// GitHub goes on to name the author after somebody else changed the text. A later change of a trusted person can be one box:
    /// it does not make the rest theirs.
    pub fn each_changed_by(&self, github: &dyn GitHub, all: &[Written]) -> Result<Vec<Changed>, String> {
        let mut out = Vec::new();
        for part in all.chunks(AT_ONCE) {
            let said = github.about(WRITERS, &part.iter().map(|one| one.id).collect::<Vec<_>>())?;
            let nodes = said["data"]["nodes"].as_array().map_or(&[][..], Vec::as_slice);
            for one in part {
                let node = nodes.iter().find(|node| !one.id.is_empty() && node["id"] == one.id);
                let node = node.ok_or_else(|| format!("GitHub did not say who wrote #{}", one.number))?;
                out.push(self.changed(&hands_in(node, one.author)));
            }
        }
        Ok(out)
    }

    fn changed(&self, hands: &[Hand]) -> Changed {
        Changed {
            stranger: hands.iter().find(|hand| self.standing(&hand.who).is_none()).map(|hand| hand.who.login.clone()),
            proposal: hands.iter().any(|hand| hand.last && self.standing(&hand.who) == Some(Standing::Agents)),
        }
    }
}

/// Who may change the default branch: people, and the programs that the person named. Never the agents' app.
#[derive(Debug)]
pub struct Changers {
    app: String,
    programs: Vec<String>,
}

impl Changers {
    /// `app` is the login of the agents' app. `programs` are the entries of `[trust] bots`: `name[bot]` or `name[bot]:id`.
    /// One of another form lets nobody.
    pub fn new<'a>(app: &str, programs: impl IntoIterator<Item = &'a str>) -> Changers {
        Changers {
            app: app.to_lowercase(),
            programs: programs.into_iter().map(str::to_lowercase).filter(|one| names_a_program(one)).collect(),
        }
    }

    pub fn is_app(&self, who: &Account) -> bool {
        !self.app.is_empty() && who.login.to_lowercase() == self.app
    }

    /// Whether this account may change the default branch. One that GitHub names as no person needs an entry, and so does one
    /// that it does not name at all.
    pub fn may(&self, who: &Account) -> bool {
        let login = who.login.to_lowercase();
        if login.is_empty() || self.is_app(who) {
            return false;
        }
        (who.kind == "User" && !who.is_program()) || self.programs.iter().any(|entry| is_named(entry, &login, who.id))
    }
}

/// Whether an entry of `[trust] people` or `control` has the form that counts: `login` or `login:id`.
pub fn names_a_person(entry: &str) -> bool {
    pattern!(r"^[A-Za-z0-9-]+(:[1-9][0-9]{0,18})?$").is_match(entry)
}

/// The same for `[trust] bots`: `name[bot]` or `name[bot]:id`.
pub fn names_a_program(entry: &str) -> bool {
    pattern!(r"^[A-Za-z0-9-]+\[bot\](:[1-9][0-9]{0,18})?$").is_match(entry)
}

/// Whether an entry of `[trust]` is this account. A login can be given up, and somebody else can take it. An id cannot: an entry
/// with one holds for that account alone.
fn is_named(entry: &str, login: &str, id: Option<u64>) -> bool {
    match entry.split_once(':') {
        None => entry == login,
        Some((name, number)) => name == login && id.is_some_and(|id| id.to_string() == number),
    }
}

/// `agents/pulsar/<agent>/<name>`. One level up is a collection branch, which nobody pushes to. `claude/` is the prefix of
/// installs from before.
pub fn is_work(branch: &str) -> bool {
    branch.starts_with("claude/") || branch.strip_prefix(PREFIX).is_some_and(|name| name.contains('/'))
}

/// An issue or a pull request, for the question who wrote in it.
pub struct Written<'a> {
    pub number: u64,
    /// Its `node_id`.
    pub id: &'a str,
    pub author: &'a Account,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// Somebody who is not trusted wrote in it.
    pub stranger: Option<String>,
    /// The agents wrote what is there now.
    pub proposal: bool,
}

struct Hand {
    who: Account,
    /// They wrote what is there now.
    last: bool,
}

/// How many issues one question to GitHub names.
const AT_ONCE: usize = 50;

// `filteredCount`: for a pull request, `totalCount` counts the items of every type.
const WRITERS: &str = "query($ids: [ID!]!) {nodes(ids: $ids) {... on Issue {id lastEditedAt editor {login __typename ... on User {databaseId}} \
    userContentEdits(first: 100) {totalCount nodes {editor {login __typename ... on User {databaseId}}}} \
    timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {filteredCount nodes {... on RenamedTitleEvent {actor {login __typename ... on User {databaseId}}}}}} \
    ... on PullRequest {id lastEditedAt editor {login __typename ... on User {databaseId}} \
    userContentEdits(first: 100) {totalCount nodes {editor {login __typename ... on User {databaseId}}}} \
    timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {filteredCount nodes {... on RenamedTitleEvent {actor {login __typename ... on User {databaseId}}}}}}}}";

/// Who wrote in this one besides its author, from GitHub's answer to `WRITERS`.
fn hands_in(one: &Value, author: &Account) -> Vec<Hand> {
    let mut hands = Vec::new();
    if !one["lastEditedAt"].is_null() {
        hands.push(Hand { who: Account::in_graphql(&one["editor"]), last: true });
    }
    let nodes = |list: &str| one[list]["nodes"].as_array().into_iter().flatten().filter(|node| !node.is_null()).collect::<Vec<_>>();
    let (edits, titles) = (nodes("userContentEdits"), nodes("timelineItems"));
    hands.extend(edits.iter().map(|edit| Hand { who: Account::in_graphql(&edit["editor"]), last: false }));
    hands.extend(
        titles.iter().enumerate().map(|(at, title)| Hand { who: Account::in_graphql(&title["actor"]), last: at + 1 == titles.len() }),
    );
    let all =
        |list: &str, count: &str| one[list][count].as_u64() == Some(one[list]["nodes"].as_array().map_or(0, |nodes| nodes.len() as u64));
    if !all("userContentEdits", "totalCount") || !all("timelineItems", "filteredCount") {
        // More changes than GitHub lists at once, or no count: one can be anybody's.
        hands.push(Hand { who: Account { login: "somebody".into(), ..Account::default() }, last: false });
    }
    hands.retain(|hand| !hand.who.is(author));
    hands
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn policy() -> Policy {
        Policy::new(Account::of(&user("own", 1, "User")), "pulsar-x[bot]", ["ann", "Bob:2", "no one", "x:0"], Some(5))
    }

    fn user(login: &str, id: u64, kind: &str) -> Value {
        json!({"login": login, "id": id, "type": kind})
    }

    #[test]
    fn an_account_is_trusted_by_what_github_says_of_it() {
        let standing = |login: &str, id: u64, kind: &str| policy().standing(&Account::of(&user(login, id, kind)));
        assert_eq!(standing("renamed", 1, "User"), Some(Standing::Owner));
        assert_eq!(standing("Pulsar-X[bot]", 7, "Bot"), Some(Standing::Agents));
        assert_eq!((standing("Ann", 9, "User"), standing("bob", 2, "User")), (Some(Standing::Person), Some(Standing::Person)));
        for (login, id, kind) in [
            ("own", 99, "User"),
            ("own", 1, "Organization"),
            ("bob", 3, "User"),
            ("pulsar-x[bot]", 7, "User"),
            ("pulsar-x", 7, "User"),
            ("ann", 9, "Bot"),
            ("x", 0, "User"),
            ("no one", 4, "User"),
            ("", 1, "User"),
        ] {
            assert_eq!(standing(login, id, kind), None, "{login} {id} {kind}");
        }
        assert_eq!(policy().standing(&Account::of(&Value::Null)), None);
        assert_eq!(Policy::default().standing(&Account::of(&user("", 0, "Bot"))), None, "with no app named, no program is it");
        let organization = Policy::new(Account::of(&user("own", 1, "Organization")), "", [], None);
        assert_eq!(organization.standing(&Account::of(&user("own", 1, "User"))), None);
    }

    #[test]
    fn an_entry_of_another_form_trusts_nobody() {
        let trusts = |entry: &str| {
            let policy = Policy::new(Account::default(), "", [entry], None);
            policy.standing(&Account::of(&user("alice", 2, "User"))).is_some()
        };
        for (entry, trusted) in [
            ("alice", true),
            ("alice:2", true),
            ("alice:", false),
            ("alice:x", false),
            ("alice:02", false),
            ("alice:2:3", false),
            (":2", false),
        ] {
            assert_eq!(trusts(entry), trusted, "{entry}");
        }
    }

    #[test]
    fn only_people_and_named_programs_change_the_default_branch() {
        let may = |login: &str, id: u64, kind: &str, programs: &[&str]| {
            Changers::new("pulsar-x[bot]", programs.iter().copied()).may(&Account::of(&user(login, id, kind)))
        };
        assert!(may("own", 1, "User", &[]) && may("eve", 3, "User", &[]), "a person needs no entry");
        for entry in ["merge-queue[bot]", "Merge-Queue[bot]", "merge-queue[bot]:9"] {
            assert!(may("Merge-Queue[bot]", 9, "Bot", &[entry]), "{entry}");
        }
        for entry in ["merge-queue", "merge-queue[bot]:8", "merge-queue[bot]:", "merge-queue[bot]:0", "*", "other[bot]"] {
            assert!(!may("merge-queue[bot]", 9, "Bot", &[entry]), "{entry}");
        }
        for (login, kind) in [("pulsar-x[bot]", "Bot"), ("Pulsar-X[bot]", "User")] {
            assert!(!may(login, 7, kind, &["pulsar-x[bot]", "pulsar-x[bot]:7"]), "never the agents' app");
        }
        for (login, kind) in [("x[bot]", "User"), ("x", "Bot"), ("x", "Organization"), ("x", ""), ("", "User")] {
            assert!(!may(login, 5, kind, &[]), "{login} {kind}");
        }
        assert!(!Changers::new("", []).may(&Account::of(&Value::Null)), "somebody whom GitHub does not name");
    }

    #[test]
    fn a_pull_request_is_a_strangers_unless_github_says_otherwise() {
        let strange = |who: Value, from: u64| {
            policy().strange(&json!({"user": who, "base": {"repo": {"id": 10}}, "head": {"repo": {"id": from}}})).is_some()
        };
        for (login, id, kind) in
            [("own", 1, "User"), ("Ann", 9, "User"), ("bob", 2, "User"), ("pulsar-x[bot]", 7, "Bot"), ("me", 5, "User")]
        {
            assert!(!strange(user(login, id, kind), 10), "{login}");
            assert!(strange(user(login, id, kind), 11), "{login} from a fork");
        }
        assert!(strange(user("eve", 3, "User"), 10) && strange(Value::Null, 10));
        assert!(policy().strange(&json!({})).is_some());
    }

    struct Says(Value);

    impl GitHub for Says {
        fn get(&self, _: &str) -> Result<Value, String> {
            Err("not asked here".into())
        }

        fn about(&self, _: &str, _: &[&str]) -> Result<Value, String> {
            Ok(json!({"data": {"nodes": [self.0]}}))
        }
    }

    #[test]
    fn each_hand_in_a_text_counts() {
        let named = |login: &str, id: u64| json!({"login": login, "__typename": "User", "databaseId": id});
        let bot = json!({"login": "pulsar-x", "__typename": "Bot"});
        let whole = |last: Value, edits: Vec<Value>, titles: Vec<Value>| {
            json!({"id": "I", "lastEditedAt": if last.is_null() { Value::Null } else { json!("now") }, "editor": last,
                   "userContentEdits": {"totalCount": edits.len(), "nodes": edits.iter().map(|who| json!({"editor": who})).collect::<Vec<_>>()},
                   "timelineItems": {"filteredCount": titles.len(), "nodes": titles.iter().map(|who| json!({"actor": who})).collect::<Vec<_>>()}})
        };
        let asked = |says: Value| {
            let issue = json!({"number": 5, "node_id": "I", "user": user("own", 1, "User")});
            policy().changed_by(&Says(says), &issue).map(|changed| (changed.stranger, changed.proposal))
        };
        assert_eq!(asked(whole(Value::Null, vec![], vec![])), Ok((None, false)));
        assert_eq!(asked(whole(named("own", 1), vec![], vec![])), Ok((None, false)));
        assert_eq!(asked(whole(bot.clone(), vec![], vec![])), Ok((None, true)));
        assert_eq!(asked(whole(named("own", 1), vec![named("eve", 3)], vec![])), Ok((Some("eve".into()), false)));
        assert_eq!(asked(whole(Value::Null, vec![], vec![named("eve", 3), named("own", 1)])), Ok((Some("eve".into()), false)));
        assert_eq!(
            asked(whole(Value::Null, vec![], vec![bot.clone(), named("ann", 9)])),
            Ok((None, false)),
            "a person wrote the last title"
        );
        let mut more = whole(Value::Null, vec![bot], vec![]);
        more["userContentEdits"]["totalCount"] = json!(101);
        assert_eq!(asked(more), Ok((Some("somebody".into()), false)), "GitHub lists 100");
        assert_eq!(asked(json!({"id": "I", "lastEditedAt": null})), Ok((Some("somebody".into()), false)), "an answer with no count");
        assert!(asked(json!({"id": "another"})).is_err());
        let own = named("own", 1);
        assert_eq!(asked(whole(json!({"login": "own", "__typename": "Bot"}), vec![own], vec![])), Ok((Some("own[bot]".into()), false)));
    }

    #[test]
    fn many_are_asked_about_at_once_and_each_keeps_its_own_answer() {
        struct Counts(std::cell::Cell<usize>);
        impl GitHub for Counts {
            fn get(&self, _: &str) -> Result<Value, String> {
                Err("not asked here".into())
            }

            fn about(&self, _: &str, ids: &[&str]) -> Result<Value, String> {
                self.0.set(self.0.get() + 1);
                let none = json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
                let eve = json!({"login": "eve", "__typename": "User", "databaseId": 3});
                let node = |id: &&str| {
                    let changed = id.ends_with('7');
                    json!({"id": id, "lastEditedAt": changed.then_some("now"), "editor": changed.then_some(&eve), "userContentEdits": none, "timelineItems": none})
                };
                let known = ids.iter().filter(|id| **id != "gone").rev().map(node).collect::<Vec<_>>(); // in another order
                Ok(json!({"data": {"nodes": known}}))
            }
        }
        let (github, author) = (Counts(0.into()), Account::of(&user("own", 1, "User")));
        let ids: Vec<String> = (1..=60).map(|number| format!("I{number}")).collect();
        let all: Vec<Written> = ids.iter().zip(1..).map(|(id, number)| Written { number, id, author: &author }).collect();
        let changed = policy().each_changed_by(&github, &all).expect("an answer");
        let strange: Vec<usize> = (1..=60).filter(|at| changed[at - 1].stranger.is_some()).collect();
        assert_eq!((changed.len(), strange, github.0.get()), (60, vec![7, 17, 27, 37, 47, 57], 2));
        for id in ["gone", ""] {
            let said = policy().each_changed_by(&github, &[Written { number: 5, id, author: &author }]);
            assert_eq!(said, Err("GitHub did not say who wrote #5".into()));
        }
    }

    #[test]
    fn a_record_is_the_agents_by_its_author_or_the_owners_by_its_first_line() {
        let record = |login: &str, id: u64, kind: &str, text: &str| policy().is_record(&Account::of(&user(login, id, kind)), text);
        assert!(record("pulsar-x[bot]", 7, "Bot", "any words"));
        for text in ["**x** · y", " **Verified:** yes", "Blocked by #4."] {
            assert!(record("own", 1, "User", text), "{text}");
            assert!(!record("ann", 9, "User", text) && !record("eve", 3, "User", text), "{text}");
        }
        assert!(!record("own", 1, "User", "Go on.\n**x** · y"));
    }
}
