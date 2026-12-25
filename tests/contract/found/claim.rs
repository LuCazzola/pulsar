//! Two ways for a name on GitHub to pass for another's: a claim that another computer made, and a tag of an old clone.
use contract::github::bot;
use contract::stage::{Stage, TARGET, config, does, refused};
use contract::{program, world};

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
    gone_before_a_session(&[&["tag", "main", "HEAD"]]);
}

/// git takes such a name for an option when it is an argument. `git tag` makes none, `update-ref` does. Python gives the
/// name to git as an argument, and starts no session: it stays as it is.
#[test]
fn a_tag_that_looks_like_an_option_is_gone_before_a_session_in_rust() {
    let tag: &[&str] = &["update-ref", "refs/tags/-x", "HEAD"];
    if !program::is_python() {
        return gone_before_a_session(&[tag]);
    }
    let stage = with_a_clone(&[tag]);
    let ran = stage.world.pulsar(&["run", "demo-builder"]);
    assert!(ran.code == Some(1) && ran.err.contains("git tag --delete"), "{ran:?}");
}

/// With this setting of a person's git, `git tag --list` puts several names on one line.
#[test]
fn tags_that_git_lists_in_columns_are_gone_before_a_session() {
    gone_before_a_session(&[&["tag", "a"], &["tag", "b"], &["tag", "c"], &["config", "column.ui", "always"]]);
}

/// A symbolic ref under `refs/tags` goes itself, and the branch that it names stays.
#[test]
fn a_tag_that_names_a_branch_goes_without_that_branch() {
    gone_before_a_session(&[&["symbolic-ref", "refs/tags/main", "refs/heads/main"]]);
}

/// Put something in the clone with git, and start one more session: no tag is left, and the branches of the clone are.
fn gone_before_a_session(made_by: &[&[&str]]) {
    let stage = with_a_clone(made_by);
    let branches = in_clone(&stage, &["for-each-ref", "refs/heads"]);
    stage.session("builder", vec![does("true")]);
    assert_eq!(in_clone(&stage, &["for-each-ref", "refs/tags"]), "");
    assert_eq!(in_clone(&stage, &["for-each-ref", "refs/heads"]), branches);
}

/// A computer that ran one session, so it has a clone, and then these calls of git in that clone.
fn with_a_clone(made_by: &[&[&str]]) -> Stage {
    let stage = Stage::new(world!(&config()));
    stage.session("builder", vec![does("true")]);
    for args in made_by {
        in_clone(&stage, args);
    }
    stage
}

fn in_clone(stage: &Stage, args: &[&str]) -> String {
    let clone = stage.world.path("state/repos/demo/base");
    let clone = clone.to_str().expect("a path in UTF-8");
    stage.world.git(&[&["-C", clone], args].concat(), "")
}
