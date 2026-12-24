//! Who is trusted, and whose a pull request is. Every other part of pulsar asks here.
//!
//! On a public repository anyone can open an issue, write a comment or send a pull request from a fork. Who wrote a text comes
//! from GitHub's own author data, never from the text. Whoever cannot be determined is not trusted.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::note::Note;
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
    fn in_graphql(who: &Value) -> Account {
        let kind = who["__typename"].as_str().unwrap_or("");
        let login = who["login"].as_str().unwrap_or("somebody");
        let login = if kind == "Bot" { format!("{}[bot]", login.trim_end_matches("[bot]")) } else { login.to_string() };
        Account { login, id: who["databaseId"].as_u64(), kind: kind.into() }
    }

    fn is_program(&self) -> bool {
        self.kind == "Bot" || self.login.ends_with("[bot]")
    }

    /// Whether both are one account, by login: an answer in GraphQL has no id of a program.
    fn is(&self, other: &Account) -> bool {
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
        let entry = pattern!(r"^[a-z0-9-]+(:[1-9][0-9]{0,18})?$");
        let people = people.into_iter().map(str::to_lowercase).filter(|one| entry.is_match(one)).collect();
        Policy { owner, app: app.to_lowercase(), people, me: me.filter(|id| *id != 0) }
    }

    /// That of a session. The owner comes from GitHub.
    pub fn of(note: &Note, owner: Account) -> Policy {
        Policy::new(owner, &note.app, note.people.iter().chain(&note.control).map(String::as_str), Some(note.me))
    }

    /// Why this account is trusted, or None. An organization writes nothing itself, so there only the people named are.
    pub fn standing(&self, who: &Account) -> Option<Standing> {
        let login = who.login.to_lowercase();
        // A login can be given up, and somebody else can take it. An id cannot: an entry with one holds for that account alone.
        let named = |entry: &String| match entry.split_once(':') {
            None => *entry == login,
            Some((name, number)) => name == login && who.id.is_some_and(|id| id.to_string() == number),
        };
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
        let (here, there) = (pull["base"]["repo"]["id"].as_u64(), pull["head"]["repo"]["id"].as_u64());
        if here.is_none() || here != there {
            return Some("comes from a fork or another repository, whatever its branch is called");
        }
        // In a public repository everybody can open one between two branches that are there already.
        let author = Account::of(&pull["user"]);
        let mine = author.id.is_some() && author.id == self.me;
        (!mine && self.standing(&author).is_none()).then_some("was opened by somebody who is not trusted here")
    }

    /// Who wrote in an issue or a pull request besides its author. GitHub goes on to name the author after somebody else
    /// changed the text. A later change of a trusted person can be one box: it does not make the rest theirs.
    pub fn changed_by(&self, github: &dyn GitHub, found: &Value) -> Result<Changed> {
        let hands = hands_in(github, found)?;
        Ok(Changed {
            stranger: hands.iter().find(|hand| self.standing(&hand.who).is_none()).map(|hand| hand.who.login.clone()),
            proposal: hands.iter().any(|hand| hand.last && self.standing(&hand.who) == Some(Standing::Agents)),
        })
    }
}

/// `agents/pulsar/<agent>/<name>`. One level up is a collection branch, which nobody pushes to. `claude/` is the prefix of
/// installs from before.
pub fn is_work(branch: &str) -> bool {
    branch.starts_with("claude/") || branch.strip_prefix(PREFIX).is_some_and(|name| name.contains('/'))
}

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

// `filteredCount`: for a pull request, `totalCount` counts the items of every type.
const WRITERS: &str = "query($ids: [ID!]!) {nodes(ids: $ids) {... on Issue {id lastEditedAt editor {login __typename ... on User {databaseId}} \
    userContentEdits(first: 100) {totalCount nodes {editor {login __typename ... on User {databaseId}}}} \
    timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {filteredCount nodes {... on RenamedTitleEvent {actor {login __typename ... on User {databaseId}}}}}} \
    ... on PullRequest {id lastEditedAt editor {login __typename ... on User {databaseId}} \
    userContentEdits(first: 100) {totalCount nodes {editor {login __typename ... on User {databaseId}}}} \
    timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {filteredCount nodes {... on RenamedTitleEvent {actor {login __typename ... on User {databaseId}}}}}}}}";

fn hands_in(github: &dyn GitHub, found: &Value) -> Result<Vec<Hand>> {
    let unknown = || Refused::unchecked(format!("GitHub did not say who wrote #{}", found["number"]));
    let id = found["node_id"].as_str().ok_or_else(unknown)?;
    let said = github.about(WRITERS, &[id]).map_err(Refused::unchecked)?;
    let one = said["data"]["nodes"].as_array().into_iter().flatten().find(|node| node["id"] == id).ok_or_else(unknown)?;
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
    let author = Account::of(&found["user"]);
    hands.retain(|hand| !hand.who.is(&author));
    Ok(hands)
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
    }
}
