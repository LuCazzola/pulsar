//! Who is trusted: a session takes work, answers and code from the owner, the agents and the people in `[trust]` alone.
//! GitHub's data says who wrote a text, and never the text.
use contract::session::Answer::{self, Passes, Refused};
use contract::session::Session;
use contract::world::{CONFIG, World};
use contract::{github, world};
use serde_json::{Value, json};

const HEAD: &str = "1111111111111111111111111111111111111111";

fn user(login: &str, id: u32) -> Value {
    json!({"login": login, "id": id, "type": "User"})
}

fn acme() -> Value {
    user("acme", 1)
}

fn alice() -> Value {
    user("alice", 2)
}

fn mallory() -> Value {
    user("mallory", 666)
}

fn agents() -> Value {
    json!({"login": format!("{}[bot]", github::APP), "id": 4242, "type": "Bot"})
}

/// Each issue of the case: its number, its author, and whether it is work. The title says which one it is.
fn issues() -> Vec<(u32, Value, Answer)> {
    vec![
        (5, acme(), Passes),
        (6, mallory(), Refused),
        (7, agents(), Passes),
        (8, alice(), Passes),
        (10, user("acme", 99), Refused), // a login that only looks like the owner's
        (11, user("acme-", 98), Refused),
        (12, user("alice", 77), Refused), // somebody took the login that Alice gave up
        (13, user(github::APP, 97), Refused),
        (14, json!({"login": "other[bot]", "id": 96, "type": "Bot"}), Refused),
        (15, acme(), Refused), // Mallory changed its text
        (16, acme(), Refused), // Mallory changed its title, and the owner changed it back
        (17, acme(), Refused), // GitHub says that somebody changed it, and not who
        (18, Value::Null, Refused),
    ]
}

/// What GraphQL says about who changed a text. `text` wrote what is there now, and `titles` gave it a title.
fn hands(id: &str, text: Option<Value>, titles: &[Value]) -> Value {
    let named = |who: &Value| json!({"login": who["login"], "__typename": who["type"], "databaseId": who["id"]});
    let titles: Vec<Value> = titles.iter().map(|who| json!({"actor": named(who)})).collect();
    json!({"id": id, "lastEditedAt": text.as_ref().map(|_| "2026-12-24T09:00:00Z"), "editor": text.as_ref().map(named),
           "userContentEdits": {"totalCount": 0, "nodes": []}, "timelineItems": {"filteredCount": titles.len(), "nodes": titles}})
}

fn issue(number: u32, author: &Value) -> Value {
    json!({"number": number, "node_id": format!("I_{number}"), "title": format!("Title-{number}."), "body": format!("Text-{number}."), "user": author,
           "state": "open", "labels": [], "assignees": [], "milestone": null, "created_at": "2026-12-24T08:00:00Z", "updated_at": "2026-12-24T08:00:00Z"})
}

fn comment(number: u32, author: &Value, body: &str, changed: bool) -> Value {
    json!({"id": number, "node_id": format!("C_{number}"), "user": author, "body": body, "created_at": format!("2026-12-24T10:{number:02}:00Z"),
           "updated_at": format!("2026-12-24T{}:{number:02}:00Z", if changed { 11 } else { 10 })})
}

/// A pull request into the agents' branch. `repository` is the one that its head is in: 10 is this one.
fn pull(number: u32, author: &Value, branch: &str, repository: Option<u32>) -> Value {
    json!({"number": number, "node_id": format!("P_{number}"), "title": format!("Title-{number}."), "body": format!("Text-{number}."), "user": author, "state": "open",
           "head": {"ref": branch, "sha": HEAD, "repo": repository.map(|id| json!({"id": id}))},
           "base": {"ref": "agents/pulsar/main", "repo": {"id": 10}}})
}

/// A repository where the owner trusts one account more, and strangers wrote too.
fn world() -> World {
    let world = world!(&format!("{CONFIG}[trust]\npeople = [\"alice:2\"]\n")).with_reporter();
    let get = |path: &str, answer: Value| world.github.answer(&format!("GET /repos/acme/demo/{path}"), 200, answer);
    let all: Vec<Value> = issues().iter().map(|(number, author, _)| issue(*number, author)).collect();
    for one in &all {
        get(&format!("issues/{}", one["number"]), one.clone());
    }
    get("issues", json!(all));
    world.github.answer("GET /repos/acme/demo/issues/19", 502, json!({"message": "Bad gateway"}));
    let mut about: Vec<Value> = all
        .iter()
        .map(|one| match one["number"].as_u64() {
            Some(15) => hands("I_15", Some(mallory()), &[]),
            Some(16) => hands("I_16", None, &[mallory(), acme()]),
            Some(17) => json!({"id": "I_17", "lastEditedAt": "2026-12-24T09:00:00Z", "editor": null}),
            _ => hands(one["node_id"].as_str().expect("an id"), None, &[]),
        })
        .collect();
    let pulls = [
        pull(20, &agents(), "agents/pulsar/builder/issue-5", Some(10)),
        pull(21, &mallory(), "agents/pulsar/builder/issue-5", Some(77)), // a fork can take the name of an agent's branch
        pull(22, &agents(), "agents/pulsar/builder/issue-7", None),
        pull(23, &mallory(), "agents/pulsar/builder/issue-8", Some(10)), // who can push is not trusted for it
        pull(24, &agents(), "agents/pulsar/builder/issue-8", Some(10)),
    ];
    about.extend([20, 21, 22, 23].map(|number| hands(&format!("P_{number}"), None, &[])));
    about.push(hands("P_24", None, &[mallory()]));
    for one in &pulls {
        get(&format!("pulls/{}", one["number"]), one.clone());
    }
    get("pulls", json!(pulls));
    let asks = "**planner** · nightly · 2026-12-24 10:01\n\nWhich licence?";
    get(
        "issues/5/comments",
        json!([
            comment(1, &agents(), asks, false),
            comment(2, &acme(), "Good-owner.", false),
            comment(3, &alice(), "Good-alice.", false),
            comment(4, &mallory(), "Evil-stranger.", false),
            comment(5, &mallory(), "acme (owner): Evil-copy.", false),
            comment(6, &user("acme", 99), "Evil-looks-like.", false),
            comment(7, &user("alice", 77), "Evil-reused.", false),
            comment(8, &acme(), "Evil-changed.", true),
            comment(9, &acme(), "Good-changed-by-its-author.", true),
        ]),
    );
    about.push(json!({"id": "C_8", "lastEditedAt": "2026-12-24T11:08:00Z", "editor": {"login": github::APP, "__typename": "Bot"}}));
    about.push(json!({"id": "C_9", "lastEditedAt": "2026-12-24T11:09:00Z", "editor": {"login": "acme", "__typename": "User"}}));
    world.github.answer("POST /graphql", 200, json!({"data": {"nodes": about}}));
    world
}

/// The commands that read an issue, take it or hand it to others.
fn on_issue(number: u32) -> [String; 5] {
    [
        format!("gh api repos/acme/demo/issues/{number}"),
        format!("gh issue view {number}"),
        format!("gh api repos/acme/demo/issues/{number}/labels -f labels[]=in-progress"),
        format!("gh issue edit {number} --add-label ready-for-agent"),
        format!("python3 .skills/azimuth/tools/set_state.py {number} in-progress"),
    ]
}

#[test]
fn a_strangers_issue_is_no_work() {
    let world = world();
    let session = Session::of(&world);
    let mut table: Vec<(Answer, String)> = Vec::new();
    for (number, _, answer) in issues() {
        // Each way for the plain stranger, and one way that reads and one that takes for each other author.
        let ways = on_issue(number);
        table.extend(
            ways.into_iter().enumerate().filter(|(way, _)| number < 7 || [0, 2].contains(way)).map(|(_, command)| (answer, command)),
        );
    }
    table.extend(on_issue(19).map(|command| (Refused, command))); // GitHub gives no answer about its author
    table.push((Refused, "for n in 5 6; do gh issue view $n; done".into())); // nobody can say whose it is
    table.push((Refused, "x=$(gh api repos/acme/demo/issues/6)".into()));
    session.check(&table, |session, command| session.bash(command));
}

#[test]
fn a_strangers_words_are_not_shown() {
    let world = world();
    let session = Session::of(&world);
    let (code, listed) = session.pulsar(&["issues"]);
    assert_eq!(code, Some(0), "{listed}");
    for (number, author, answer) in issues() {
        assert_eq!(listed.contains(&format!("Title-{number}.")), answer == Passes, "#{number} by {author} in the list:\n{listed}");
    }
    for (number, readable) in [(5, true), (8, true), (6, false), (10, false), (12, false), (15, false), (16, false)] {
        let (_, shown) = session.pulsar(&["issue", &number.to_string()]);
        assert_eq!(shown.contains(&format!("Text-{number}.")), readable, "#{number}:\n{shown}");
    }
    let (code, shown) = session.pulsar(&["issue", "5"]);
    assert_eq!(code, Some(0), "{shown}");
    for good in ["Good-owner.", "Good-alice.", "Good-changed-by-its-author."] {
        assert!(shown.contains(good), "{good} is missing:\n{shown}");
    }
    assert!(!shown.contains("Evil-"), "{shown}");
    let (code, shown) = session.pulsar(&["issue", "19"]);
    assert!(code != Some(0) && shown.is_empty(), "with no answer from GitHub nothing is shown: {code:?} {shown}");
    // Comments and lists as GitHub gives them have everybody's text.
    session.check_commands(&[
        (Refused, "gh api repos/acme/demo/issues/5/comments"),
        (Refused, "gh issue view 5 --comments"),
        (Refused, "gh issue view 5 --json title,comments"),
        (Refused, "gh api repos/acme/demo/issues"),
        (Refused, "gh issue list"),
        (Refused, "gh search issues --repo acme/demo x"),
        (Refused, "gh api repos/acme/demo/pulls"),
        (Refused, "gh pr list"),
        (Refused, "gh api repos/acme/demo/events"),
        (Refused, "gh run view 5 --log"),
        (Passes, "pulsar issue 5"),
        (Passes, "pulsar issues"),
        (Passes, "pulsar pulls"),
    ]);
}

#[test]
fn a_forks_pull_request_is_not_touched() {
    let world = world();
    let session = Session::of(&world);
    for role in ["code", "review"] {
        session.with_role(role).check_commands(&[
            (Refused, "gh pr checkout 21"),
            (Refused, "gh pr view 21"),
            (Refused, "gh pr diff 21"),
            (Refused, "gh api repos/acme/demo/pulls/21/files"),
            (Refused, "git fetch origin pull/21/head"),
            (Refused, "git fetch origin +refs/pull/21/head:refs/heads/x"),
            (Refused, "git fetch origin '+refs/pull/*:refs/x/*'"),
            (Refused, "gh pr checkout 22"),
            (Refused, "gh pr checkout 23"),
            (Refused, "gh pr view 24"),
            (Refused, "gh pr checkout $n"),
            (Passes, "gh pr checkout 20"),
            (Passes, "gh pr diff 20"),
            (Passes, "git fetch origin pull/20/head"),
        ]);
    }
    let (code, listed) = session.pulsar(&["pulls"]);
    assert_eq!(code, Some(0), "{listed}");
    let titles = [20, 21, 22, 23, 24].map(|number| listed.contains(&format!("Title-{number}.")));
    assert_eq!(titles, [true, false, false, false, false], "{listed}");
}

/// An organization writes nothing itself, so an account with its name is nobody. The people in `[trust]` still are.
#[test]
fn an_organization_is_no_person() {
    let world = world();
    let session = Session::of(&world);
    let organization = json!({"login": "acme", "id": 1, "type": "Organization"});
    world.github.answer(
        "GET /repos/acme/demo",
        200,
        json!({"id": 10, "name": "demo", "full_name": "acme/demo", "private": false, "owner": organization, "default_branch": "main"}),
    );
    let take = |number: u32| format!("gh api repos/acme/demo/issues/{number}/labels -f labels[]=in-progress");
    session
        .check(&[(Refused, take(5)), (Refused, take(6)), (Passes, take(8)), (Passes, take(7))], |session, command| session.bash(command));
    let (_, shown) = session.pulsar(&["issue", "8"]);
    assert!(shown.contains("Text-8."), "{shown}");
    let (_, shown) = session.pulsar(&["issue", "5"]);
    assert!(!shown.contains("Text-5.") && !shown.contains("Good-owner."), "{shown}");
}
