//! Found by the attack on the desk (#181): a rule of the person that says who merges, read as no rule at all.
//!
//! The Rust program refuses the list, and reads the files of the very commit that merges. Where Python does otherwise, a case
//! says so, and it fails on the day when Python does it too.
use contract::stage::{Pull, Stage, Step, config, does, refused};
use contract::{program, world};
use serde_json::json;

fn stage(rules: &str) -> Stage {
    Stage::new(world!(&format!("{}{rules}", config())))
}

/// The reviewer reads the commit and approves it.
fn approves(stage: &Stage, pull: &Pull, step: fn(String) -> Step) -> Vec<Step> {
    let say = stage.file(".pulsar-run/say.md", "I ran the checks: 41 tests pass.");
    vec![say, stage.reads(&pull.sha), step(format!("pulsar verdict {} --approve --text .pulsar-run/say.md", pull.number))]
}

fn merges(stage: &Stage) -> usize {
    stage.sent("PUT", "/pulls/9/merge").len()
}

fn in_python() -> bool {
    program::that_does("verdict") == program::python()
}

/// The list of the files of the pull request, which Python asks GitHub for.
fn files(stage: &Stage, name: &str) {
    stage.world.github.answer("GET /repos/acme/demo/pulls/9/files", 200, json!([{"filename": name}]));
}

#[test]
fn a_rule_that_can_keep_nothing_starts_no_session_in_rust_only() {
    let python = in_python();
    std::thread::scope(|scope| {
        for rule in [r#""src/""#, r#"["/src/"]"#, r#"["src/**"]"#] {
            scope.spawn(move || {
                let stage = stage(&format!("[merge]\nowner_merges = {rule}\n"));
                let good = stage.work(9);
                stage.pulls(&[&good]);
                files(&stage, "src/9.py");
                if python {
                    stage.session("reviewer", approves(&stage, &good, does));
                } else {
                    let ran = stage.world.pulsar(&["run", "demo-reviewer"]);
                    let why = stage.world.pulsar(&["logs", "demo-reviewer"]).out;
                    assert!(ran.code == Some(1) && why.contains("owner_merges"), "{ran:?} {why}");
                    assert!(stage.world.sessions().is_empty(), "{rule}");
                }
                assert_eq!(merges(&stage), usize::from(python), "{rule}");
            });
        }
    });
    // The same rule written so that it fits: the approval counts, and the owner merges.
    let stage = stage("[merge]\nowner_merges = [\"src/\"]\n");
    let good = stage.work(9);
    stage.pulls(&[&good]);
    files(&stage, "src/9.py");
    stage.session("reviewer", approves(&stage, &good, does));
    assert_eq!(merges(&stage), 0);
}

/// GitHub lists the files of a branch as it is when it is asked. Its author can push another commit just then, and put the
/// approved one back before the merge.
#[test]
fn the_files_of_another_commit_decide_no_merge_in_rust() {
    let stage = stage("[merge]\nowner_merges = [\"src/\"]\n");
    let good = stage.work(9);
    stage.pulls(&[&good]);
    files(&stage, "docs/other.md");
    stage.session("reviewer", approves(&stage, &good, does));
    assert_eq!(merges(&stage), usize::from(in_python()));
}

/// `runs_checks` in quotes still says that a check must have run. Python read it so before.
#[test]
fn runs_checks_in_quotes_waits_for_a_check() {
    let stage = stage("[ci]\nruns_checks = \"true\"\n");
    let good = stage.work(9);
    stage.pulls(&[&good]);
    let none = json!({"total_count": 0, "check_runs": []});
    stage.world.github.answer(&format!("GET /repos/acme/demo/commits/{}/check-runs", good.sha), 200, none);
    stage.session("reviewer", approves(&stage, &good, refused));
    assert_eq!(merges(&stage), 0);
}
