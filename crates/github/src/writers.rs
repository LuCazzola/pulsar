//! Who wrote the text that is there now. GitHub goes on to name the author of an issue or a comment after somebody else
//! changed it, so GraphQL is asked who did. `guard` decides it for an issue, and here for a whole list at once.
use crate::Asks;
use std::collections::HashMap;

use base::{Fault, Result};
use guard::trust::{Account, Changed, Written};
use serde::Deserialize;
use serde_json::Value;

use crate::data::{self, Comment, Issue, Pull};
use crate::{Gh, Policy};

const COMMENTS: &str = "query($ids: [ID!]!) {nodes(ids: $ids) {... on Comment {... on Node {id} lastEditedAt editor {login __typename ... on User {databaseId}}}}}";

/// What GitHub says of one comment.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    #[serde(default)]
    id: String,
    last_edited_at: Option<String>,
    #[serde(default)]
    editor: Value,
}

/// Who changed some issues or pull requests besides their authors.
pub struct Writers(HashMap<u64, Changed>);

impl Writers {
    pub fn of_issues<'a>(gh: &Gh, policy: &Policy, issues: impl IntoIterator<Item = &'a Issue>) -> Result<Writers> {
        Writers::ask(gh, policy, issues.into_iter().map(|issue| (issue.number, issue.node_id.as_str(), issue.user.as_ref())))
    }

    pub fn of_pulls<'a>(gh: &Gh, policy: &Policy, pulls: impl IntoIterator<Item = &'a Pull>) -> Result<Writers> {
        Writers::ask(gh, policy, pulls.into_iter().map(|pull| (pull.number, pull.node_id.as_str(), pull.user.as_ref())))
    }

    fn ask<'a>(gh: &Gh, policy: &Policy, asked: impl Iterator<Item = (u64, &'a str, Option<&'a Account>)>) -> Result<Writers> {
        let nobody = Account::default();
        let asked: Vec<Written> = asked.map(|(number, id, author)| Written { number, id, author: author.unwrap_or(&nobody) }).collect();
        let changed = policy.trust.each_changed_by(gh, &asked).map_err(Fault::new)?;
        Ok(Writers(asked.iter().map(|one| one.number).zip(changed).collect()))
    }

    /// A stranger who ever changed it. One that nobody asked about counts as changed.
    pub fn stranger(&self, number: u64) -> Option<&str> {
        self.0.get(&number).map_or(Some("somebody"), |changed| changed.stranger.as_deref())
    }

    /// Whether the agents wrote the title or the text that is there now.
    pub fn agents_last(&self, number: u64) -> bool {
        self.0.get(&number).is_some_and(|changed| changed.proposal)
    }
}

/// Who changed the text of each of these comments after it was written, by its node. One that nobody changed is not there.
/// Where GitHub does not say who, it is an account that nobody trusts.
pub(crate) fn editors(github: &impl guard::GitHub, comments: &[&Comment]) -> Result<HashMap<String, Account>> {
    let mut editors = HashMap::new();
    for part in comments.chunks(100) {
        let ids: Vec<&str> = part.iter().map(|comment| comment.node_id.as_str()).collect();
        let mut answer = github.about(COMMENTS, &ids).map_err(Fault::new)?;
        let nodes = answer.pointer_mut("/data/nodes").map(Value::take).unwrap_or_default();
        let nodes = data::read::<Vec<Option<Node>>>(nodes, "graphql")?;
        let mut about: HashMap<String, Node> = nodes.into_iter().flatten().map(|node| (node.id.clone(), node)).collect();
        for id in ids {
            let editor = match about.remove(id) {
                Some(Node { last_edited_at: None, .. }) => continue,
                Some(node) => Account::in_graphql(&node.editor),
                None => Account::in_graphql(&Value::Null),
            };
            editors.insert(id.to_string(), editor);
        }
    }
    Ok(editors)
}

/// Whether GitHub is asked who changed this comment.
pub(crate) fn may_be_changed(comment: &Comment) -> bool {
    // A review has no time of its last change, so GitHub is asked about each.
    let later = comment.updated_at.is_some() && comment.updated_at != comment.created_at;
    (comment.submitted_at.is_some() || later) && comment.user.as_ref().is_some_and(|user| matches!(&*user.kind, "User" | "Bot"))
}

/// These comments, each with the one who wrote its present text as its `user`. One that somebody else changed is nobody's:
/// its text is left out, and it answers nothing.
pub fn as_written(gh: &impl guard::GitHub, mut comments: Vec<Comment>) -> Result<Vec<Comment>> {
    let asked: Vec<&Comment> = comments.iter().filter(|comment| may_be_changed(comment)).collect();
    let editors = editors(gh, &asked)?;
    for comment in comments.iter_mut().filter(|comment| may_be_changed(comment)) {
        let Some(editor) = editors.get(&comment.node_id) else { continue };
        if let Some(author) = comment.user.as_mut().filter(|author| !author.is(editor)) {
            *author = Account { login: format!("{}, who changed a comment of {}", editor.login, author.login), ..Account::default() };
        }
    }
    Ok(comments)
}

/// The comments of an issue or a pull request, oldest first.
pub fn comments_of(gh: &(impl Asks + guard::GitHub), number: u64) -> Result<Vec<Comment>> {
    let mut comments = as_written(gh, gh.all(&format!("/issues/{number}/comments"))?)?;
    comments.sort_by(|one, other| one.when().cmp(other.when()));
    Ok(comments)
}
