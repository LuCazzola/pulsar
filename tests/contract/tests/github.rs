//! The stand-in for GitHub itself: it refuses what GitHub refuses, or a case that relies on it proves nothing.
//! These cases do not start the program under test.
use contract::{World, world};
use serde_json::{Value, json};

/// The status of a call that the stand-in for `gh` makes with this token.
fn call(world: &World, token: &str, method: &str, path: &str) -> u16 {
    let mut gh = world.command(&world.path("bin/gh"));
    gh.args(["api", "-X", method, path, "-f", "sha=1111111111111111111111111111111111111111"])
        .env("GH_TOKEN", token)
        .output()
        .expect("gh starts");
    let last = world.github.requests().pop().expect("the call came");
    assert_eq!((last.method.as_str(), last.token.as_str()), (method, token));
    last.status
}

#[test]
fn a_token_does_what_it_was_made_for_and_no_more() {
    let world = world!();
    let session = world.github.token(json!({"contents": "read", "issues": "write", "pull_requests": "read", "statuses": "read"}));
    let runner = world.github.token(json!({"contents": "write", "issues": "write", "pull_requests": "write", "statuses": "write"}));
    let repository = "repos/{owner}/{repo}";
    for (method, path, of_the_session, of_the_runner) in [
        ("GET", "", 200, 200),
        ("POST", "/issues/1/comments", 201, 201),
        ("POST", "/git/refs", 403, 201),
        ("PUT", "/contents/README.md", 403, 200),
        ("POST", "/merges", 403, 201),
        ("DELETE", "/git/refs/heads/main", 403, 204),
        ("POST", "/statuses/1111111111111111111111111111111111111111", 403, 201),
        ("POST", "/pulls", 403, 201),
        ("PUT", "/pulls/1/update-branch", 403, 200),
        ("PUT", "/branches/main/protection", 403, 403),
    ] {
        let path = format!("{repository}{path}");
        assert_eq!(call(&world, &session, method, &path), of_the_session, "{method} {path} with a session's login");
        assert_eq!(call(&world, &runner, method, &path), of_the_runner, "{method} {path} with the runner's login");
    }
    assert_eq!(call(&world, "somebody", "GET", repository), 401);
    // An answer that a case sets does not open what the token may not do.
    world.github.answer("PUT /repos/acme/demo/pulls/1/merge", 200, json!({"merged": true}));
    assert_eq!(call(&world, &session, "PUT", &format!("{repository}/pulls/1/merge")), 403);
    // A token that was given back opens nothing.
    assert_eq!(call(&world, &runner, "DELETE", "installation/token"), 204);
    assert_eq!(call(&world, &runner, "GET", repository), 401);
}

#[test]
fn a_merge_needs_the_commit_that_the_branch_is_at() {
    let world = world!();
    let runner = world.github.token(json!({"contents": "write", "pull_requests": "write"}));
    let pull = |sha: &str| json!({"number": 7, "state": "open", "head": {"sha": sha.repeat(40)}});
    let merge = "repos/{owner}/{repo}/pulls/7/merge";
    assert_eq!(call(&world, &runner, "PUT", merge), 404);
    world.github.answer("GET /repos/acme/demo/pulls/7", 200, pull("2"));
    assert_eq!(call(&world, &runner, "PUT", merge), 409);
    world.github.answer("GET /repos/acme/demo/pulls/7", 200, pull("1"));
    assert_eq!(call(&world, &runner, "PUT", merge), 200);
}

#[test]
fn a_list_has_the_state_that_was_asked_for_and_ends() {
    let world = world!();
    world.github.answer("GET /repos/acme/demo/issues", 200, json!([{"number": 1, "state": "open"}, {"number": 2, "state": "closed"}]));
    let numbers = |query: &str| {
        let done = world
            .command(&world.path("bin/gh"))
            .args(["api", &format!("repos/{{owner}}/{{repo}}/issues?{query}")])
            .output()
            .expect("gh starts");
        let list: Value = serde_json::from_slice(&done.stdout).expect("a list");
        list.as_array().expect("a list").iter().filter_map(|one| one["number"].as_u64()).collect::<Vec<_>>()
    };
    assert_eq!(numbers("state=open&per_page=100&page=1"), [1]);
    assert_eq!(numbers("state=all"), [1, 2]);
    assert!(numbers("state=all&page=2").is_empty());
}
