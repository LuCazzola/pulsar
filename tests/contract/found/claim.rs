//! Two ways for a name on GitHub to pass for another's: a claim that another computer made, and a tag of an old clone.
use contract::github::bot;
use contract::stage::{Stage, TARGET, config, does, refused};
use contract::world;

const BRANCH: &str = "agents/pulsar/builder/issue-5";

/// A claim has no commit of its own. So the claim of another computer is the same commit as this session's.
#[test]
fn a_claim_of_another_computer_is_not_taken_for_ones_own() {
    let stage = Stage::new(world!(&config()));
    stage.issue(5, bot(), &["ready-for-agent"]);
    stage.world.github.answer("GET /repos/acme/demo/issues", 200, serde_json::json!([]));
    let github = stage.world.path("demo.git");
    // The other computer claims while this session runs, after its copy was made. The stand-in for that is the session's script.
    let start = format!(
        "set -e\ngit switch -q -c {BRANCH} origin/{TARGET}\ngit -C '{}' update-ref refs/heads/{BRANCH} refs/heads/{TARGET}\n",
        github.display()
    );
    stage.session("builder", vec![does(stage.script(&start)), refused("pulsar push"), refused("pulsar push --force")]);
}

/// A tag stands in for a branch of the same name. A clone from before 0.3.17 can hold tags of GitHub's.
#[test]
fn a_tag_of_an_old_clone_is_gone_before_a_session() {
    let stage = Stage::new(world!(&config()));
    stage.session("builder", vec![does("true")]);
    let clone = stage.world.path("state/repos/demo/base");
    let clone = clone.to_str().expect("a path in UTF-8");
    stage.world.git(&["-C", clone, "tag", "main", "HEAD"], "");
    stage.session("builder", vec![does("true")]);
    assert_eq!(stage.world.git(&["-C", clone, "tag", "--list"], ""), "");
}
