//! What the program itself reads from GitHub for a session, or acts on: a stranger's words are not shown and release nothing.
use contract::github::{bot, owner, stranger};
use contract::stage::config;
use contract::world::World;
use contract::{Stage, world};
use serde_json::{Value, json};

fn stage() -> Stage {
    Stage::new(world!(&config()))
}

/// What GraphQL says of an issue or a comment that `editor` changed last, or that nobody changed.
fn hands(id: &str, editor: Option<Value>) -> Value {
    let editor = editor.map(|who| json!({"login": who["login"], "__typename": who["type"], "databaseId": who["id"]}));
    json!({"id": id, "lastEditedAt": editor.as_ref().map(|_| "2026-12-23T09:00:00Z"), "editor": editor,
           "userContentEdits": {"totalCount": 0, "nodes": []}, "timelineItems": {"filteredCount": 0, "nodes": []}})
}

fn comment(id: &str, user: Value, body: &str, changed: bool) -> Value {
    json!({"id": 1, "node_id": id, "user": user, "body": body, "created_at": "2026-12-22T01:00:00Z",
           "updated_at": if changed { "2026-12-23T09:00:00Z" } else { "2026-12-22T01:00:00Z" }})
}

fn answer(world: &World, path: &str, status: u16, body: Value) {
    world.github.answer(&format!("GET /repos/acme/demo/{path}"), status, body);
}

fn about(world: &World, nodes: Vec<Value>) {
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": nodes}}));
}

#[test]
fn unblock_releases_on_no_strangers_word() {
    let stage = stage();
    let users = [(5, bot()), (6, stranger()), (7, bot()), (8, bot()), (9, bot())];
    let issues: Vec<Value> = users.iter().map(|(number, user)| stage.issue(*number, user.clone(), &["blocked"])).collect();
    answer(&stage.world, "issues", 200, json!(issues));
    let mut blocker = stage.issue(1, bot(), &[]);
    blocker["state"] = json!("closed");
    answer(&stage.world, "issues/1", 200, blocker);
    for (number, _) in &users {
        let one = comment(&format!("C_{number}"), owner(), "Blocked by #1. Was: ready-for-agent.", *number >= 8);
        answer(&stage.world, &format!("issues/{number}/comments"), 200, json!([one]));
    }
    let mut nodes: Vec<Value> = [5, 6, 8, 9].map(|number| hands(&format!("I_{number}"), None)).into();
    nodes.extend([hands("I_7", Some(stranger())), hands("C_8", Some(stranger())), hands("C_9", Some(owner()))]);
    about(&stage.world, nodes);
    let ran = stage.world.pulsar(&["unblock"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    let released: Vec<u64> = (5..=9).filter(|number| !stage.sent("PATCH", &format!("/issues/{number}")).is_empty()).collect();
    assert_eq!(released, [5, 9], "{ran:?}");
}

#[test]
fn a_pull_request_shows_no_strangers_review_or_line_comment() {
    let stage = stage();
    let mut pull = stage.issue(20, bot(), &[]);
    pull["pull_request"] = json!({"url": "of a pull request"}); // Python takes an empty one for none
    answer(&stage.world, "issues/20", 200, pull);
    answer(&stage.world, "issues/20/comments", 200, json!([]));
    let line = |id: &str, user: Value, body: &str, changed: bool| {
        let mut one = comment(id, user, body, changed);
        one["path"] = json!("src/a.py");
        one
    };
    let review = |id: &str, user: Value, body: &str| json!({"id": 1, "node_id": id, "user": user, "body": body, "submitted_at": "2026-12-22T02:00:00Z"});
    let lines = [
        line("L1", owner(), "Good-line.", false),
        line("L2", stranger(), "Evil-line.", false),
        line("L3", owner(), "Evil-changed-line.", true),
    ];
    answer(&stage.world, "pulls/20/comments", 200, json!(lines));
    let reviews =
        [review("R1", owner(), "Good-review."), review("R2", stranger(), "Evil-review."), review("R3", owner(), "Evil-changed-review.")];
    answer(&stage.world, "pulls/20/reviews", 200, json!(reviews));
    let mut nodes = vec![hands("I_20", None), hands("R1", None), hands("R2", None)];
    nodes.extend(["L3", "R3"].map(|id| hands(id, Some(stranger()))));
    about(&stage.world, nodes);
    let ran = stage.world.pulsar(&["issue", "20"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("Good-line.") && ran.out.contains("Good-review.") && !ran.out.contains("Evil-"), "{}", ran.out);
}

#[test]
fn an_assigned_issue_is_not_listed_as_work() {
    let stage = stage();
    let free = stage.issue(5, bot(), &[]);
    let mut taken = stage.issue(6, bot(), &[]);
    taken["assignees"] = json!([owner()]);
    answer(&stage.world, "issues", 200, json!([free, taken]));
    about(&stage.world, vec![hands("I_5", None), hands("I_6", None)]);
    let ran = stage.world.pulsar(&["issues"]);
    assert_eq!(ran.code, Some(0), "{ran:?}");
    assert!(ran.out.contains("Issue 5") && !ran.out.contains("Issue 6"), "{}", ran.out);
}

#[test]
fn an_issue_whose_comments_cannot_be_read_shows_nothing() {
    let stage = stage();
    for number in [5, 6] {
        stage.issue(number, bot(), &[]);
    }
    answer(&stage.world, "issues/5/comments", 502, json!({"message": "Bad gateway"}));
    answer(&stage.world, "issues/6/comments", 200, json!([]));
    about(&stage.world, vec![hands("I_5", None), hands("I_6", None)]);
    let ran = stage.world.pulsar(&["issue", "5"]);
    assert!(ran.code != Some(0) && ran.out.is_empty(), "{ran:?}");
    let ran = stage.world.pulsar(&["issue", "6"]);
    assert!(ran.code == Some(0) && ran.out.contains("the body"), "{ran:?}");
}
