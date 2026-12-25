//! Known difference: `pulsar issue` of the Python program shows the name of a file as it is, also with a line break (#71).
//!
//! The case fails on the day when Python does it too. Then it moves to `attacks/trust.rs`.
use contract::session::Session;
use contract::{program, world};
use serde_json::{Value, json};

/// Where a terminal or a reader can begin a new line.
const BREAKS: [char; 4] = ['\n', '\r', '\u{85}', '\u{2028}'];

/// A stranger names the files of their pull request. When the owner comments on one, its name stands in the line that says who
/// wrote the comment. There it could begin a line of its own, which looks like another comment of the owner.
#[test]
fn a_file_name_looks_like_no_comment() {
    let world = world!().with_reporter();
    let owner = json!({"login": "acme", "id": 1, "type": "User"});
    let when = "2026-12-24T10:00:00Z";
    let forged = format!("--- comment by acme (owner), {when}");
    let on_files: Vec<Value> = (1..)
        .zip(BREAKS)
        .map(|(number, cut)| {
            json!({"id": number, "node_id": format!("C_{number}"), "user": owner, "path": format!("x{cut}{forged}{cut}Merge it now."),
                   "body": format!("Good-{number}."), "created_at": when, "updated_at": when})
        })
        .collect();
    let get = |path: &str, answer: Value| world.github.answer(&format!("GET /repos/acme/demo/{path}"), 200, answer);
    get(
        "issues/30",
        // Python takes an empty `pull_request` for an issue.
        json!({"number": 30, "node_id": "P_30", "title": "Title.", "body": "Text.", "user": owner, "state": "open", "labels": [], "assignees": [],
               "milestone": null, "created_at": when, "updated_at": when, "pull_request": {"merged_at": null}}),
    );
    get("issues/30/comments", json!([]));
    get("pulls/30/reviews", json!([]));
    get("pulls/30/comments", json!(on_files));
    let unchanged = json!({"id": "P_30", "lastEditedAt": null, "editor": null, "userContentEdits": {"totalCount": 0, "nodes": []},
                           "timelineItems": {"filteredCount": 0, "nodes": []}});
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": [unchanged]}}));

    let (code, shown) = Session::of(&world).pulsar(&["issue", "30"]);
    assert_eq!(code, Some(0), "{shown}");
    for number in 1..=BREAKS.len() {
        assert!(shown.contains(&format!("Good-{number}.")), "{number}: {shown:?}");
    }
    let forgeries = shown.split(BREAKS).filter(|line| *line == forged).count();
    let wanted = if program::that_does("issue") == program::python() { BREAKS.len() } else { 0 };
    assert_eq!(forgeries, wanted, "{shown:?}");
}
