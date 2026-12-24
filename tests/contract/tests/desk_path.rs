//! The way that passes: from the claim of an issue to the merge of the commit that the reviewer read.
use contract::github::bot;
use contract::stage::{Pull, TARGET, config, does};
use contract::{Stage, world};
use serde_json::json;

#[test]
fn an_issue_goes_from_its_claim_to_its_merge() {
    let stage = Stage::new(world!(&config()));
    stage.issue(5, bot(), &["ready-for-agent"]);
    let mine = "agents/pulsar/builder/issue-5";
    let body = "Fixes #5: the list\n\nFor the person: The list opens faster.\n\nNo effect claimed: a rename.";
    let claims = format!("git switch -q -c {mine} --no-track origin/{TARGET} && pulsar push");
    let works = "echo 'x = 1' > list.py && git add list.py && git commit -q -m list && pulsar push";
    let said = stage.session(
        "builder",
        vec![
            does(claims),
            does("git ls-remote origin"),
            does(works),
            stage.file(".pulsar-run/pr.md", body),
            does("pulsar pull --title 'The list' --body .pulsar-run/pr.md"),
            does("git rev-parse HEAD"),
        ],
    );
    let sha = said[5].trim().to_string();
    let target = stage.tip(TARGET);
    assert!(said[1].contains(&format!("{target}\trefs/heads/{mine}")), "a claim is there before any work: {}", said[1]);
    assert!(said[1].contains("refs/pulsar/locks/"), "a claim holds the issue for other computers: {}", said[1]);
    assert!(sha != target && stage.tip(mine) == sha && stage.locks().is_empty(), "{:?}", stage.refs());
    assert_eq!(stage.sent("POST", "/pulls"), [json!({"title": "The list", "body": body, "head": mine, "base": TARGET})]);

    // GitHub opened it, and its check passed.
    stage.issue(5, bot(), &["in-review"]);
    let pull = Pull {
        number: 9,
        branch: mine.into(),
        sha: sha.clone(),
        base: TARGET.into(),
        user: bot(),
        from: 10,
        mergeable: true,
        check: "success",
    };
    stage.pulls(&[&pull]);
    let approves = "pulsar verdict 9 --approve --text .pulsar-run/say.md";
    stage
        .session("reviewer", vec![stage.reads(&sha), stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass."), does(approves)]);
    assert_eq!(stage.sent("POST", "/issues/9/comments").len(), 1, "the reviewer says what they checked");
    let status = stage.sent("POST", &format!("/statuses/{sha}"));
    assert_eq!(status.iter().map(|one| &one["state"]).collect::<Vec<_>>(), ["success"]);
    let merges = stage.sent("PUT", "/pulls/9/merge");
    assert_eq!(merges.iter().map(|one| &one["sha"]).collect::<Vec<_>>(), [&json!(sha)], "one merge, of the commit that was read");
    assert_eq!(stage.tip(mine), "", "the merged branch is still there");
}
