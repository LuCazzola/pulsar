//! Who wrote the text that is there now. GitHub goes on to name the author of an issue or a comment after somebody else
//! changed it, so GraphQL is asked who did.
use std::collections::HashMap;

use base::{Result, fail};
use serde::Deserialize;

use crate::data::{Comment, Issue, Pull, User};
use crate::trust::Standing;
use crate::{Gh, Policy};

const COMMENTS: &str = "query($ids: [ID!]!) {nodes(ids: $ids) {... on Comment {... on Node {id} lastEditedAt editor {login __typename}}}}";

/// `filteredCount`: for a pull request, `totalCount` counts the timeline items of every type.
fn issues() -> String {
    let who = "{login __typename ... on User {databaseId}}";
    let one = format!(
        "{{id lastEditedAt editor {who} userContentEdits(first: 100) {{totalCount nodes {{editor {who}}}}} \
         timelineItems(last: 100, itemTypes: [RENAMED_TITLE_EVENT]) {{filteredCount nodes {{... on RenamedTitleEvent {{actor {who}}}}}}}}}"
    );
    format!("query($ids: [ID!]!) {{nodes(ids: $ids) {{... on Issue {one} ... on PullRequest {one}}}}}")
}

#[derive(Deserialize)]
struct Actor {
    login: String,
    #[serde(rename = "__typename", default)]
    kind: String,
    #[serde(rename = "databaseId")]
    id: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    #[serde(default)]
    id: String,
    last_edited_at: Option<String>,
    editor: Option<Actor>,
    user_content_edits: Option<Edits>,
    timeline_items: Option<Titles>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edits {
    total_count: Option<usize>,
    nodes: Vec<Option<Edit>>,
}

#[derive(Deserialize)]
struct Edit {
    editor: Option<Actor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Titles {
    filtered_count: Option<usize>,
    nodes: Vec<Option<Title>>,
}

#[derive(Deserialize)]
struct Title {
    actor: Option<Actor>,
}

/// Somebody other than the author who changed a title or a text.
struct Hand {
    user: User,
    /// Whether what is there now is theirs.
    last: bool,
}

/// GraphQL writes the login of a program without `[bot]`, and a person can have that very name.
fn user(actor: Option<Actor>) -> User {
    let Some(Actor { login, kind, id }) = actor else { return User { login: "somebody".into(), ..User::default() } };
    User { login: if kind == "Bot" { format!("{}[bot]", login.trim_end_matches("[bot]")) } else { login }, id, kind }
}

fn same(one: &User, other: &User) -> bool {
    one.login.eq_ignore_ascii_case(&other.login) && (one.kind == "Bot") == (other.kind == "Bot")
}

impl Node {
    fn hands(self, author: Option<&User>) -> Vec<Hand> {
        let mut hands = Vec::new();
        if self.last_edited_at.is_some() {
            hands.push(Hand { user: user(self.editor), last: true });
        }
        let edits = self.user_content_edits.filter(|edits| edits.total_count == Some(edits.nodes.len()));
        let titles = self.timeline_items.filter(|titles| titles.filtered_count == Some(titles.nodes.len()));
        if edits.is_none() || titles.is_none() {
            hands.push(Hand { user: user(None), last: false }); // a change that GitHub did not list can be anybody's
        }
        hands.extend(edits.into_iter().flat_map(|edits| edits.nodes).flatten().map(|edit| Hand { user: user(edit.editor), last: false }));
        let named: Vec<Title> = titles.into_iter().flat_map(|titles| titles.nodes).flatten().collect();
        let newest = named.len();
        hands.extend(named.into_iter().zip(1..).map(|(title, at)| Hand { user: user(title.actor), last: at == newest }));
        hands.retain(|hand| author.is_none_or(|author| !same(&hand.user, author)));
        hands
    }
}

/// Who changed some issues or pull requests besides their authors.
pub struct Writers(HashMap<u64, Vec<Hand>>);

impl Writers {
    pub fn of_issues<'a>(gh: &Gh, issues: impl IntoIterator<Item = &'a Issue>) -> Result<Writers> {
        Writers::ask(gh, issues.into_iter().map(|issue| (issue.number, issue.node_id.as_str(), issue.user.as_ref())).collect())
    }

    pub fn of_pulls<'a>(gh: &Gh, pulls: impl IntoIterator<Item = &'a Pull>) -> Result<Writers> {
        Writers::ask(gh, pulls.into_iter().map(|pull| (pull.number, pull.node_id.as_str(), pull.user.as_ref())).collect())
    }

    fn ask(gh: &Gh, asked: Vec<(u64, &str, Option<&User>)>) -> Result<Writers> {
        let (query, mut found) = (issues(), HashMap::new());
        for part in asked.chunks(50) {
            let mut about = by_id(gh.nodes(&query, &part.iter().map(|(_, id, _)| *id).collect::<Vec<_>>())?);
            for (number, id, author) in part {
                let Some(node) = about.remove(*id) else { return fail(format!("GitHub did not say who wrote #{number}")) };
                found.insert(*number, node.hands(*author));
            }
        }
        Ok(Writers(found))
    }

    /// A stranger who ever changed it. A later change of a trusted person can be one box: it does not make the rest theirs.
    /// One that nobody asked about counts as changed.
    pub fn stranger(&self, number: u64, policy: &Policy) -> Option<&str> {
        let Some(hands) = self.0.get(&number) else { return Some("somebody") };
        hands.iter().find(|hand| !policy.trusts(Some(&hand.user))).map(|hand| hand.user.login.as_str())
    }

    /// Whether the agents wrote the title or the text that is there now.
    pub fn agents_last(&self, number: u64, policy: &Policy) -> bool {
        let agents = |hand: &Hand| hand.last && policy.standing(Some(&hand.user)) == Some(Standing::Agents);
        self.0.get(&number).is_some_and(|hands| hands.iter().any(agents))
    }
}

fn by_id(nodes: Vec<Node>) -> HashMap<String, Node> {
    nodes.into_iter().map(|node| (node.id.clone(), node)).collect()
}

/// These comments, each with the one who wrote its present text as its `user`. One that somebody else changed is nobody's:
/// its text is left out, and it answers nothing.
pub fn as_written(gh: &Gh, mut comments: Vec<Comment>) -> Result<Vec<Comment>> {
    let changed = |comment: &&mut Comment| {
        // A review has no time of its last change, so GitHub is asked about each.
        let later = comment.updated_at.is_some() && comment.updated_at != comment.created_at;
        (comment.submitted_at.is_some() || later) && comment.user.as_ref().is_some_and(|user| matches!(&*user.kind, "User" | "Bot"))
    };
    let mut asked: Vec<&mut Comment> = comments.iter_mut().filter(changed).collect();
    for part in asked.chunks_mut(100) {
        let mut about = by_id(gh.nodes(COMMENTS, &part.iter().map(|comment| comment.node_id.as_str()).collect::<Vec<_>>())?);
        for comment in part {
            let editor = match about.remove(&comment.node_id) {
                Some(Node { last_edited_at: None, .. }) => continue,
                Some(node) => user(node.editor),
                None => user(None),
            };
            if let Some(author) = comment.user.as_mut().filter(|author| !same(author, &editor)) {
                *author = User { login: format!("{}, who changed a comment of {}", editor.login, author.login), ..User::default() };
            }
        }
    }
    Ok(comments)
}

/// The comments of an issue or a pull request, oldest first.
pub fn comments_of(gh: &Gh, number: u64) -> Result<Vec<Comment>> {
    let mut comments = as_written(gh, gh.all(&format!("/issues/{number}/comments"))?)?;
    comments.sort_by(|one, other| one.when().cmp(other.when()));
    Ok(comments)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn hands(node: Value) -> Vec<(String, bool)> {
        let author = User { login: "own".into(), id: Some(1), kind: "User".into() };
        let node: Node = serde_json::from_value(node).expect("a node");
        node.hands(Some(&author)).into_iter().map(|hand| (hand.user.login, hand.last)).collect()
    }

    #[test]
    fn each_hand_counts_and_a_list_that_is_not_whole_is_a_strangers() {
        let who = |login: &str, kind: &str| json!({"login": login, "__typename": kind, "databaseId": 3});
        let none = || json!({"totalCount": 0, "filteredCount": 0, "nodes": []});
        let node = |text: Value, edits: Value, titles: Value| {
            json!({"id": "I", "lastEditedAt": if text.is_null() { Value::Null } else { json!("t") }, "editor": text,
                   "userContentEdits": edits, "timelineItems": titles})
        };
        let hand = |login: &str, last: bool| (login.to_string(), last);
        assert_eq!(hands(node(Value::Null, none(), none())), []);
        assert_eq!(hands(node(who("OWN", "User"), none(), none())), [], "the author's own change");
        assert_eq!(hands(node(who("own", "Bot"), none(), none())), [hand("own[bot]", true)], "a program with the name of the author");
        let titles = json!({"filteredCount": 2, "nodes": [{"actor": who("eve", "User")}, {"actor": who("ann", "User")}]});
        assert_eq!(hands(node(Value::Null, none(), titles)), [hand("eve", false), hand("ann", true)]);
        let edit = |count: u32| json!({"totalCount": count, "nodes": [{"editor": who("ann", "User")}]});
        assert_eq!(hands(node(Value::Null, edit(1), none())), [hand("ann", false)]);
        assert_eq!(hands(node(Value::Null, edit(101), none())), [hand("somebody", false)], "there are more than GitHub lists");
        let silent = json!({"id": "I", "lastEditedAt": "t", "editor": null});
        assert_eq!(hands(silent), [hand("somebody", true), hand("somebody", false)]);
    }
}
